//! A blank line separates an attribute from the next attribute or its item.
//! Inspect only whitespace tokens. A paragraph inside a comment must survive the edit.

use super::{Change, Element, Kind, N, Range, SourceMatch, SyntaxNode};

pub(crate) const DOC_GAP: &str = "clippy::empty_line_after_doc_comments";
pub(crate) const ATTRIBUTE_GAP: &str = "clippy::empty_line_after_outer_attr";

pub(super) fn check(item: SyntaxNode<'_>, start: usize, keyword: usize, forwarded: bool) -> Option<SourceMatch<'_>> {
    let mut attr = None;
    let mut first = None;
    let mut gaps = Vec::new();
    let mut multiple = false;
    let source = item.source();
    let children: Vec<_> = item.children().collect();
    for (at, child) in children.iter().cloned().enumerate() {
        match child {
            Element::Node(n) if n.kind() == N::Attribute => attr = Some(n),
            Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) => {}
            Element::Token(Kind::Whitespace, span) => {
                let Some(owner) = attr else { continue };
                // Expansion removes a derive before the driver reads the gap, so the gap then holds its text and the
                // driver reports nothing (convert_case, slotmap, tokio-stream: a doc, a blank line, `#[derive(..)]`).
                let next = children.get(at + 1..).unwrap_or_default().iter().find_map(|c| match c {
                    Element::Node(n) if n.kind() == N::Attribute => Some(Some(*n)),
                    Element::Token(Kind::LineComment(_) | Kind::BlockComment(_) | Kind::Whitespace, _) => None,
                    _ => Some(None),
                });
                if next
                    .flatten()
                    .is_some_and(|n| !super::super::attributes::keeps_range(n))
                {
                    continue;
                }
                let text = &source[span.clone()];
                let mut newlines = text
                    .iter()
                    .enumerate()
                    .filter_map(|(at, &b)| (b == b'\n').then_some(at));
                let (Some(from), Some(end)) = (newlines.next(), newlines.next_back()) else {
                    continue;
                };
                if !super::super::attributes::keeps_range(owner) {
                    continue;
                }
                multiple |= !gaps.is_empty() || newlines.next().is_some();
                first.get_or_insert(owner);
                let boundary = |at| span.start + at - usize::from(at > 0 && text[at - 1] == b'\r');
                gaps.push(boundary(from)..boundary(end));
            }
            _ => break,
        }
    }
    let first = first?;
    let doc = !forwarded && first.single_token().is_some();
    let (rule, message) = match (doc, !multiple) {
        (true, true) => (DOC_GAP, "empty line after doc comment"),
        (true, false) => (DOC_GAP, "empty lines after doc comment"),
        (false, true) => (ATTRIBUTE_GAP, "empty line after outer attribute"),
        (false, false) => (ATTRIBUTE_GAP, "empty lines after outer attribute"),
    };
    let mut hit = SourceMatch::new(rule, first.range().start..gaps.last()?.end, message).advice(if multiple {
        "if the empty lines are unintentional, remove them"
    } else {
        "if the empty line is unintentional, remove it"
    });
    hit.site = start;
    hit.related = Some(label(item, start, keyword, doc)?);
    hit.change = Change::BlankLines(gaps);
    Some(hit)
}

fn label(item: SyntaxNode<'_>, start: usize, keyword: usize, doc: bool) -> Option<(Range<usize>, &'static str)> {
    macro_rules! label {
        ($noun:literal) => {
            if doc {
                concat!("the comment documents this ", $noun)
            } else {
                concat!("the attribute applies to this ", $noun)
            }
        };
    }
    let mut owner = None;
    for child in item.children() {
        let Element::Token(kind, range) = child else { continue };
        if range.start < keyword {
            continue;
        }
        if let Some(message) = owner
            && matches!(kind, Kind::Ident | Kind::RawIdent)
        {
            return Some((start..range.end, message));
        }
        let text = &item.source()[range];
        let message = match text {
            b"fn" => label!("function"),
            b"mod" => label!("module"),
            b"struct" => label!("struct"),
            b"enum" => label!("enum"),
            b"trait" => label!("trait"),
            b"union" => label!("union"),
            b"type" => label!("type alias"),
            b"static" => label!("static item"),
            b"const" => label!("constant item"),
            b"macro_rules" => label!("macro definition"),
            b"impl" => label!("implementation"),
            b"use" => label!("`use` import"),
            _ => continue,
        };
        if matches!(text, b"impl" | b"use") {
            return Some((start..start, message));
        }
        owner = Some(message);
    }
    None
}
