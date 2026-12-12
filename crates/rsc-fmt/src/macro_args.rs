//! Read comma-separated macro arguments whose boundary whitespace can change without affecting their tokens.

use rsc_syntax::{Doc, Element, Kind, NodeKind, SyntaxNode};

/// Return each row of a macro group and its indentation. Lines inside a literal or doc comment keep their prefix.
pub(super) fn rows(node: SyntaxNode<'_>) -> impl Iterator<Item = (Option<usize>, &[u8])> {
    let mut start = node.range().start;
    let mut protected = node
        .tokens()
        .filter(|(k, _)| {
            matches!(
                k,
                Kind::Literal(_)
                    | Kind::LineComment(Doc::Inner | Doc::Outer)
                    | Kind::BlockComment(Doc::Inner | Doc::Outer)
            )
        })
        .peekable();
    node.text().split(|&b| b == b'\n').map(move |row| {
        let end = start + row.len();
        while protected.next_if(|(_, r)| r.end <= start).is_some() {}
        let inside = protected.peek().is_some_and(|(_, r)| r.start < start);
        let trimmed = row.trim_ascii_end();
        while protected.next_if(|(_, r)| r.end <= start + trimmed.len()).is_some() {}
        let keep_end = protected.peek().is_some_and(|(_, r)| r.start < end);
        let row = if keep_end { row } else { trimmed };
        start = end + 1;
        if inside || row.is_empty() {
            return (None, row);
        }
        let body = row.trim_ascii_start();
        let indent = row[..row.len() - body.len()]
            .iter()
            .map(|&b| if b == b'\t' { 4 } else { 1 })
            .sum();
        (Some(indent), body)
    })
}

/// Only a separate closing row lets the formatter shift an opaque macro as a block.
pub(super) fn block_group(group: SyntaxNode<'_>) -> bool {
    let text = group.text();
    !text.starts_with(b"{")
        && text.iter().rposition(|&b| b == b'\n').is_some_and(|at| {
            text[at + 1..]
                .trim_ascii()
                .iter()
                .all(|b| matches!(b, b')' | b']' | b'}'))
        })
}

pub(super) struct Shape {
    pub(super) width: usize,
    pub(super) count: usize,
    pub(super) short_values: bool,
    pub(super) wraps_arguments: bool,
}

/// A format macro with one continued string can move the delimiters without changing the literal.
pub(super) fn continued_string(group: SyntaxNode<'_>) -> Option<(&[u8], usize)> {
    let text = group.text();
    if !text.contains(&b'\\') {
        return None;
    }
    let mut children = group
        .children()
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
    let (
        Some(Element::Token(Kind::Punct(b'('), _)),
        Some(Element::Token(Kind::Literal(_), r)),
        Some(Element::Token(Kind::Punct(b')'), _)),
        None,
    ) = (children.next(), children.next(), children.next(), children.next())
    else {
        return None;
    };
    let start = group.range().start;
    let literal = &text[r.start - start..r.end - start];
    let first = literal.iter().position(|&b| b == b'\n')?;
    (literal[..first].is_ascii() && literal[..first].trim_ascii_end().ends_with(b"\\")).then_some((literal, first))
}

pub(super) fn call_group(owner: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    if owner.kind() != NodeKind::Expression {
        return None;
    }
    let mut parts = owner.children();
    let Element::Node(path) = parts.next()? else {
        return None;
    };
    if path.kind() != NodeKind::Path || is_stringify(path.text()) {
        return None;
    }
    parts.find_map(|c| match c {
        Element::Node(n) if n.kind() == NodeKind::TokenTree => Some(n),
        _ => None,
    })
}

impl Shape {
    pub(super) fn call(owner: SyntaxNode<'_>) -> Option<(SyntaxNode<'_>, Self)> {
        let group = call_group(owner)?;
        Some((group, Self::read(group)?))
    }

    pub(super) fn read(node: SyntaxNode<'_>) -> Option<Self> {
        let mut width = 2;
        let mut count = 0;
        let mut short_values = true;
        let mut separated = false;
        let mut trailing_comma = false;
        arguments(node, |arg| {
            width += usize::from(arg.separated) + arg.text.len() + usize::from(arg.comma);
            separated |= arg.separated;
            trailing_comma = arg.comma;
            short_values &= arg.simple && arg.text.len() <= 10;
            count += 1;
        })?;
        Some(Self {
            width,
            count,
            short_values,
            wraps_arguments: separated && width - 2 - usize::from(trailing_comma) > 60,
        })
    }
}

pub(super) struct Argument<'s> {
    pub(super) text: &'s [u8],
    pub(super) comma: bool,
    pub(super) separated: bool,
    simple: bool,
}

/// Visit the original spelling of each value. A comma belongs to the value before it.
pub(super) fn arguments(node: SyntaxNode<'_>, mut emit: impl FnMut(Argument<'_>)) -> Option<()> {
    let text = node.text();
    let start = node.range().start;
    let mut children = node
        .children()
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
    let Some(Element::Token(Kind::Punct(open @ (b'(' | b'[')), _)) = children.next() else {
        return None;
    };
    let close = if open == b'(' { b')' } else { b']' };
    let mut first = None;
    let mut previous_comma = None;
    let mut end = 0;
    let mut need_operand = true;
    let mut simple = true;
    while let Some(child) = children.next() {
        match child {
            Element::Token(Kind::Punct(p), range) if p == close || p == b',' => {
                if let Some(begin) = first.take() {
                    if need_operand {
                        return None;
                    }
                    let value = &text[begin - start..end - start];
                    if value.contains(&b'\n') {
                        return None;
                    }
                    emit(Argument {
                        text: value,
                        comma: p == b',',
                        separated: previous_comma.is_some_and(|end| end < begin),
                        simple,
                    });
                } else if p == b',' {
                    return None;
                }
                if p == close {
                    return Some(());
                }
                previous_comma = Some(range.end);
                need_operand = true;
                simple = true;
            }
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Literal(_), r) if need_operand => {
                first.get_or_insert(r.start);
                end = r.end;
                need_operand = false;
            }
            Element::Token(Kind::Punct(b'.'), _) if !need_operand => need_operand = true,
            Element::Token(Kind::Punct(b'-' | b'!' | b'&' | b'*'), r) if need_operand => {
                first.get_or_insert(r.start);
            }
            Element::Token(Kind::Punct(b'+' | b'-' | b'*' | b'/' | b'%'), _) if !need_operand => {
                need_operand = true;
                simple = false;
            }
            Element::Token(Kind::Punct(p @ (b'&' | b'|' | b'=' | b'!')), r) if !need_operand => {
                let second = if matches!(p, b'!' | b'=') { b'=' } else { p };
                let adjacent = r.end;
                if !matches!(children.next(), Some(Element::Token(Kind::Punct(b), r)) if b == second && r.start == adjacent)
                {
                    return None;
                }
                need_operand = true;
                simple = false;
            }
            Element::Node(group)
                if !need_operand && matches!(group.text().first(), Some(b'(' | b'[')) && group.text().is_ascii() =>
            {
                end = group.range().end;
                simple &= group.text().starts_with(b"[") && {
                    let mut index = group
                        .children()
                        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)))
                        .skip(1);
                    matches!(
                        index.next(),
                        Some(Element::Token(
                            Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Literal(_),
                            _
                        ))
                    ) && matches!(index.next(), Some(Element::Token(Kind::Punct(b']'), _)))
                };
            }
            Element::Token(Kind::Punct(b':'), r) if !need_operand => {
                if !matches!(children.next(), Some(Element::Token(Kind::Punct(b':'), s)) if r.end == s.start) {
                    return None;
                }
                simple = false;
                need_operand = true;
            }
            _ => return None,
        }
    }
    None
}

#[derive(Clone, Copy)]
pub(super) enum Layout {
    Separate,
    Verbatim,
    Array,
    Assertion,
    Format(u8),
}

fn is_stringify(path: &[u8]) -> bool {
    path.rsplit(|&b| b == b':')
        .next()
        .is_some_and(|s| matches!(s.trim_ascii(), b"stringify" | b"r#stringify"))
}

/// The default styles group short array elements and operands around a format string.
pub(super) fn layout(owner: SyntaxNode<'_>, style: crate::StyleEdition) -> Layout {
    let path = owner.children().find_map(|e| match e {
        Element::Node(n) if n.kind() == rsc_syntax::NodeKind::Path => Some(n.text()),
        _ => None,
    });
    let path = path.unwrap_or_default();
    if is_stringify(path) {
        return Layout::Verbatim;
    }
    match path {
        b"vec" => Layout::Array,
        b"format" | b"format_args" | b"print" | b"println" | b"eprint" | b"eprintln" | b"panic" | b"unreachable"
        | b"debug" | b"error" | b"info" | b"warn" => Layout::Format(0),
        b"trace" if style == crate::StyleEdition::E2024 => Layout::Format(0),
        b"assert" | b"debug_assert" => Layout::Assertion,
        b"write" | b"writeln" => Layout::Format(1),
        b"assert_eq" | b"assert_ne" | b"debug_assert_eq" | b"debug_assert_ne" => Layout::Format(2),
        _ => Layout::Separate,
    }
}

/// Split only at the outer dots and comments. A macro can observe joint punctuation such as `?.`.
fn links(node: SyntaxNode<'_>, receiver: usize) -> impl Iterator<Item = &[u8]> {
    let text = node.text();
    let start = node.range().start;
    let mut from = 1;
    node.children().filter_map(move |child| {
        let Element::Token(Kind::Punct(b'.' | b')') | Kind::LineComment(_), r) = child else {
            return None;
        };
        let to = r.start - start;
        if to < receiver || text[to] == b'.' && text[to - 1] == b'?' {
            return None;
        }
        let link = text[from..to].trim_ascii();
        from = to;
        Some(link)
    })
}

pub(super) struct Assertion {
    pub(super) separate: bool,
    receiver: usize,
    inline: usize,
    pub(super) indent: bool,
}

impl Assertion {
    pub(super) fn read(node: SyntaxNode<'_>, style: crate::StyleEdition, room: usize) -> Option<Self> {
        let text = node.text();
        let value = text.strip_prefix(b"(")?.strip_suffix(b")")?.trim_ascii();
        if !value.contains(&b'\n') {
            return None;
        }
        let start = node.range().start;
        let mut receiver = 1;
        let mut angles = 0usize;
        let mut dotted = false;
        let mut prior = None;
        let mut multiline = false;
        for child in node.children() {
            match &child {
                Element::Token(Kind::Whitespace, _) => continue,
                Element::Token(Kind::Punct(b'.'), r) => {
                    match prior {
                        Some((b'?', end)) => multiline |= end != r.start,
                        Some(_) => return None,
                        None if angles != 0 => return None,
                        _ => {}
                    }
                    dotted = true;
                }
                // A call of a returned function starts a new receiver.
                Element::Node(n) if n.text().starts_with(b"(") && text[..n.range().start - start].ends_with(b")") => {
                    if multiline || n.text().contains(&b'\n') {
                        return None;
                    }
                    receiver = n.range().end - start;
                    dotted = false;
                }
                Element::Token(Kind::Punct(b'<'), r) if text[..r.start - start].ends_with(b"::") || angles != 0 => {
                    angles += 1;
                }
                Element::Token(Kind::Punct(b'>'), _) if angles != 0 => angles -= 1,
                Element::Token(Kind::Punct(b','), r)
                    if angles == 0 && text[r.end - start..].trim_ascii_start() != b")" =>
                {
                    return None;
                }
                Element::Token(Kind::LineComment(Doc::None), r) => {
                    if text[r.end - start..].trim_ascii_start() == b")" {
                        return None;
                    }
                    multiline = true;
                }
                Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) => return None,
                Element::Token(_, r) if text[r.start - start..r.end - start].contains(&b'\n') => return None,
                Element::Node(n) if n.text().contains(&b'\n') => {
                    // Reindent only a receiver call. No line inside a token may move.
                    if dotted
                        || !n.text().starts_with(b"(")
                        || n.tokens().any(|(kind, r)| {
                            kind != Kind::Whitespace && text[r.start - start..r.end - start].contains(&b'\n')
                        })
                    {
                        return None;
                    }
                    multiline = true;
                }
                _ => {}
            }
            prior = match child {
                Element::Token(Kind::Punct(p), r) => Some((p, r.end)),
                _ => None,
            };
        }
        if !dotted || angles != 0 {
            return None;
        }
        let mut parts = links(node, receiver);
        let head = parts.next()?;
        if head.is_empty() || head.starts_with(b"//") {
            return None;
        }
        let root = head.split(|&b| b == b'\n').next()?.len();
        let mut width = head.len();
        let mut count = 0;
        for link in parts {
            if link.is_empty() || link.contains(&b'\n') {
                return None;
            }
            count += 1;
            width += link.len();
        }
        let flat = !multiline && width <= room && (count == 1 || width <= 60);
        let tail = value.strip_suffix(b",").unwrap_or(value).trim_ascii_end();
        let share = style == crate::StyleEdition::E2021
            && root <= 60
            && tail.strip_suffix(b"?").unwrap_or(tail).ends_with(b")");
        Some(Self {
            separate: !flat && !share,
            receiver,
            inline: if flat {
                count
            } else {
                usize::from(!share && root <= 4 && !head.ends_with(b"?"))
            },
            indent: !head.contains(&b'\n'),
        })
    }

    pub(super) fn rows<'s>(&self, node: SyntaxNode<'s>) -> impl Iterator<Item = (bool, &'s [u8])> {
        links(node, self.receiver).enumerate().map(move |(index, link)| {
            let new_line = index > self.inline || link.starts_with(b"//");
            (new_line, link)
        })
    }
}

pub(super) fn rows_fit(node: SyntaxNode<'_>, format: usize, available: usize) -> bool {
    let mut index = 0;
    let mut before = 0;
    let mut after = 0;
    let mut simple = true;
    arguments(node, |arg| {
        if index != format {
            simple &= arg.simple;
            let row = if index < format { &mut before } else { &mut after };
            *row += usize::from(*row != 0 && arg.separated) + arg.text.len() + usize::from(arg.comma);
        }
        index += 1;
    })
    .is_some()
        && simple
        && before <= available
        && after <= available
}
