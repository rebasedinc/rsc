//! Lay out branches of cfg_select without rewriting the tokens a local macro can inspect.

use alloc::vec::Vec;
use core::ops::Range;
use rsc_syntax::{Doc, Element, Kind, NodeKind, SyntaxNode};

use crate::{StyleEdition, chains::block_tail};

/// A space or a line break relative to the invocation. The ranges never include a token.
pub(super) enum Spacing {
    Line(usize),
    Space,
    Tight,
}
use Spacing::{Line, Space, Tight};

type Gap = (Range<usize>, Spacing);

const MAX_NESTING: usize = 8;

/// A predicate, an arrow and its value share a row until a comment, attribute or width forces a break.
pub(super) fn gaps(lim: crate::Limits, group: SyntaxNode<'_>, depth: usize, style: StyleEdition) -> Option<Vec<Gap>> {
    let text = group.text();
    let base = group.range().start;
    let indent = (depth + 1) * 4;
    let mut out = Vec::new();
    let mut end = 1;
    let mut branch = true;
    let mut value = false;
    let mut after_arrow = false;
    let mut separate = false;
    let mut column = indent;
    let mut found = false;
    let mut keyword = false;
    for part in group.children().skip(1) {
        let (kind, range, node) = match part {
            Element::Token(Kind::Whitespace, _) => continue,
            Element::Token(Kind::Punct(b'$'), _) => return None,
            Element::Token(kind, range) => (Some(kind), range, None),
            Element::Node(n) => (None, n.range(), Some(n)),
        };
        let start = range.start - base;
        let word = &text[start..range.end - base];
        let gap = end..start;
        if word == b"}" {
            out.push((gap, Line(0)));
            // A final predicate without an arrow is opaque input to a caller-defined macro.
            return (found && (branch || value && !after_arrow)).then_some(out);
        }
        let comment = matches!(kind, Some(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)));
        let arrow = word == b"=" && text[start..].starts_with(b"=>");
        let brace = node.is_some() && word.starts_with(b"{");
        let parsed = if value && brace {
            Some(node?.parse_expression()?)
        } else {
            None
        };
        let attribute = word == b"#" || parsed.as_ref().is_some_and(|tree| {
            let body = word[1..].trim_ascii_start();
            body.starts_with(b"#!") || body.starts_with(b"#[") && crate::chains::tail_statement(tree.root()).is_some_and(|statement| {
                statement.children().any(|part| matches!(part, Element::Node(n)
                    if matches!(n.kind(), NodeKind::Block | NodeKind::Path | NodeKind::Literal) || crate::chains::is_closure(n)))
            })
        });
        if !value && matches!(kind, Some(Kind::LineComment(_))) && !branch {
            return None;
        }
        let trailing = comment && end != 1 && !text[gap.clone()].contains(&b'\n');
        let split = branch && word != b"," && !trailing
            || after_arrow && (comment || attribute || column + 2 > lim.max + usize::from(brace))
            || separate && !comment
            || comment && !value && column + word.len() + 1 > lim.max;
        if split && (end == 1 || !gap.is_empty()) {
            out.push((gap, Line(1)));
            column = indent;
        } else if !gap.is_empty() {
            if text[gap.clone()].contains(&b'\n') && !arrow && !after_arrow {
                column = indent;
            } else {
                if arrow || after_arrow {
                    out.push((gap, Space));
                }
                column += 1;
            }
        }
        end = range.end - base;
        if comment {
            separate |= after_arrow;
            after_arrow = false;
            column += word.len();
            continue;
        }
        let comma = text.get(end) == Some(&b',');
        if let Some(n) = node {
            if !value && let Some(list) = split_predicate(lim, n, column) {
                predicate(lim, list, base, &mut out, 1, indent)?;
                column = indent + 1 + (n.range().end - list.range().end);
                continue;
            } else if let Some(block) = parsed {
                let width = column + usize::from(comma);
                let force = separate
                    || text[..start].trim_ascii_end().ends_with(b":")
                    || attribute
                    || keyword
                        && style == StyleEdition::E2021
                        && block_tail(block.root()).is_some_and(|tail| tail.kind() == NodeKind::Block);
                block_gaps(lim, &mut out, block.root(), start, 1, style, force, width)?;
            }
        }
        keyword = after_arrow && matches!(word, b"unsafe" | b"const" | b"gen" | b"async" | b"try");
        branch = word == b"," || value && brace;
        separate = word.starts_with(b"[") && value;
        after_arrow = word == b">" && text[..end].ends_with(b"=>");
        found |= after_arrow;
        value = !branch && (value || after_arrow);
        column += word.len();
    }
    None
}

/// A list of predicates can use 70 columns between parentheses. A lone predicate can use the rest of the line.
fn split_predicate(lim: crate::Limits, mut node: SyntaxNode<'_>, column: usize) -> Option<SyntaxNode<'_>> {
    let start = node.range().start;
    for depth in 0..MAX_NESTING {
        let text = node.text();
        if !text.starts_with(b"(") {
            return None;
        }
        let used = column + (node.range().end - start) + 2 * depth;
        if text.len() <= lim.attr + 2 && used < lim.max - 1 {
            return None;
        }
        let mut single = None;
        for part in node.children() {
            match part {
                Element::Token(Kind::Punct(b','), _) => {
                    return (text.len() > lim.attr + 2 || used >= lim.max).then_some(node);
                }
                Element::Node(child) => single = Some(child),
                _ => {}
            }
        }
        let Some(inner) = single else {
            return (used >= lim.max).then_some(node);
        };
        node = inner;
    }
    None
}

/// A nested predicate can return to one line. Keep every comma, including the last one.
fn compact(lim: crate::Limits, node: SyntaxNode<'_>, base: usize, out: &mut Vec<Gap>, column: usize) -> bool {
    let text = node.text();
    if !text.contains(&b'\n') || !text.is_ascii() {
        return false;
    }
    let mark = out.len();
    let offset = node.range().start;
    let mut width = text.len();
    for child in node.children() {
        match child {
            Element::Token(Kind::Whitespace, r) => {
                let left = text[r.start - offset - 1];
                let right = text[r.end - offset];
                let tight = left == b'(' || right == b')';
                if !tight && left != b',' {
                    continue;
                }
                width -= r.len() - usize::from(!tight);
                out.push((r.start - base..r.end - base, if tight { Tight } else { Space }));
            }
            Element::Token(Kind::Ident | Kind::Punct(b'(' | b')' | b'=' | b','), _) => {}
            Element::Token(Kind::Literal(_), r) if !text[r.start - offset..r.end - offset].contains(&b'\n') => {}
            _ => {
                out.truncate(mark);
                return false;
            }
        }
    }
    if width <= lim.attr + 2 && column + width <= lim.max {
        return true;
    }
    out.truncate(mark);
    false
}

/// Keep each separator in its original token group.
fn predicate(
    lim: crate::Limits,
    node: SyntaxNode<'_>,
    base: usize,
    out: &mut Vec<Gap>,
    level: usize,
    indent: usize,
) -> Option<()> {
    if level >= MAX_NESTING {
        return None;
    }
    let mut from = Some(node.range().start + 1);
    let mut item = 0;
    for part in node.children().skip(1) {
        let start = match &part {
            Element::Token(Kind::Whitespace, _) => continue,
            Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) => return None,
            Element::Token(Kind::Punct(b','), r) => {
                from = Some(r.end);
                continue;
            }
            Element::Token(Kind::Punct(b')'), _) => break,
            Element::Token(_, r) => r.start,
            Element::Node(n) => n.range().start,
        };
        if let Some(begin) = from.take() {
            item = start;
            if begin == start && begin != node.range().start + 1 {
                return None;
            }
            out.push((begin - base..start - base, Line(level + 1)));
        }
        if let Element::Node(n) = part
            && !compact(lim, n, base, out, indent + 5 + (start - item))
            && let Some(child) = split_predicate(lim, n, indent + 5 + (start - item))
        {
            predicate(lim, child, base, out, level + 1, indent + 4)?;
        }
    }
    let end = node.range().end - base - 1;
    let body = &node.text()[1..node.text().len() - 1];
    out.push((end - (body.len() - body.trim_ascii_end().len())..end, Line(level)));
    Some(())
}

/// A second pair of adjacent braces shares the branch indentation. A separate block has its own level.
#[expect(clippy::too_many_arguments, reason = "the line limits travel with the measured node")]
fn block_gaps(
    lim: crate::Limits,
    out: &mut Vec<Gap>,
    block: SyntaxNode<'_>,
    offset: usize,
    level: usize,
    style: StyleEdition,
    force: bool,
    width: usize,
) -> Option<()> {
    let text = block.text();
    let begin = block.range().start;
    let tail = block_tail(block).or_else(|| {
        let statement = crate::chains::tail_statement(block)?;
        matches!(statement.children().next(), Some(Element::Token(Kind::Lifetime, _))).then_some(statement)
    });
    let nested = tail.filter(|n| n.kind() == NodeKind::Block && n.text().starts_with(b"{"));
    let adjacent = nested.is_some() && text.starts_with(b"{{") && text.ends_with(b"}}");
    let flat = !force
        && tail.is_some_and(|n| !n.text().contains(&b'\n') && width + n.range().len() + 4 <= lim.max)
        && !nested.is_some_and(|n| block_tail(n).is_none() && n.text() != b"{}");
    let mut end = begin + 1;
    let mut trailing = false;
    let mut empty_tail = false;
    for part in block.children().skip(1) {
        let (r, node, comment) = match part {
            Element::Token(Kind::Whitespace, _) => continue,
            Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), r) => (r, None, true),
            Element::Token(Kind::Punct(b'}'), r) => (r, None, false),
            Element::Node(n) => (n.range(), Some(n), false),
            _ => return None,
        };
        let closing = r.end == block.range().end;
        let gap = offset + end..offset + r.start;
        if !gap.is_empty() || comment || trailing || closing && empty_tail {
            let same_line = comment && end > begin + 1 && !text[end - begin..r.start - begin].contains(&b'\n');
            let indent = if closing { level } else { level + 1 };
            out.push((gap, if flat || same_line { Space } else { Line(indent) }));
        }
        if let Some(statement) = node.filter(|n| n.kind() == NodeKind::Statement) {
            let attrs = statement.text().starts_with(b"#[");
            let mut after_attribute = false;
            for item in statement.children() {
                let split = core::mem::take(&mut after_attribute);
                match item {
                    Element::Node(n) if n.kind() == NodeKind::Attribute => after_attribute = true,
                    Element::Token(Kind::Whitespace, gap) if split => {
                        out.push((offset + gap.start..offset + gap.end, Line(level + 1)));
                    }
                    Element::Node(n) if attrs && crate::chains::is_closure(n) => {
                        if let Some(Element::Node(body)) = n.children().last()
                            && body.kind() == NodeKind::Block
                            && body.text().starts_with(b"{")
                            && body.text()[1..body.text().len() - 1].trim_ascii().is_empty()
                        {
                            let r = body.range();
                            out.push((offset + r.start + 1..offset + r.end - 1, Tight));
                            empty_tail = true;
                        }
                    }
                    Element::Node(n) if n.kind() == NodeKind::Block && n.text().starts_with(b"{") => {
                        // Each nested block increases the indentation or consumes an adjacent opening brace.
                        if level >= MAX_NESTING || adjacent && begin >= MAX_NESTING {
                            return None;
                        }
                        let expand = attrs || !adjacent && !flat && style == StyleEdition::E2021;
                        let nested_width = if adjacent { width + 2 } else { 0 };
                        block_gaps(
                            lim,
                            out,
                            n,
                            offset,
                            level + usize::from(!adjacent),
                            style,
                            expand,
                            nested_width,
                        )?;
                    }
                    _ => {}
                }
            }
        }
        trailing = comment;
        end = r.end;
    }
    Some(())
}
