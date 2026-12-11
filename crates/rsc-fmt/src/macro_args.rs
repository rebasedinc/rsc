//! Read comma-separated macro arguments whose boundary whitespace can change without affecting their tokens.

use rsc_syntax::{Element, Kind, SyntaxNode};

pub(super) struct Shape {
    pub(super) width: usize,
    pub(super) count: usize,
}

impl Shape {
    pub(super) fn read(node: SyntaxNode<'_>) -> Option<Self> {
        let mut width = 2;
        let mut count = 0;
        arguments(node, |text, comma| {
            width += usize::from(count != 0) + text.len() + usize::from(comma);
            count += 1;
        })?;
        Some(Self { width, count })
    }
}

/// Visit the original spelling of each value. A comma belongs to the value before it.
pub(super) fn arguments(node: SyntaxNode<'_>, mut emit: impl FnMut(&[u8], bool)) -> Option<()> {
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
    let mut end = 0;
    let mut need_name = true;
    while let Some(child) = children.next() {
        match child {
            Element::Token(Kind::Punct(p), _) if p == close || p == b',' => {
                if let Some(begin) = first.take() {
                    if need_name {
                        return None;
                    }
                    let value = &text[begin - start..end - start];
                    if value.contains(&b'\n') {
                        return None;
                    }
                    emit(value, p == b',');
                } else if p == b',' {
                    return None;
                }
                if p == close {
                    return Some(());
                }
                need_name = true;
            }
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Literal(_), r) if need_name => {
                first.get_or_insert(r.start);
                end = r.end;
                need_name = false;
            }
            Element::Token(Kind::Punct(b'.'), _) if !need_name => need_name = true,
            Element::Token(Kind::Punct(b':'), r) if !need_name => {
                if !matches!(children.next(), Some(Element::Token(Kind::Punct(b':'), s)) if r.end == s.start) {
                    return None;
                }
                need_name = true;
            }
            _ => return None,
        }
    }
    None
}

/// The default styles group operands around the format string of these unqualified macro calls.
pub(super) fn format_index(owner: SyntaxNode<'_>, style: crate::StyleEdition) -> Option<u8> {
    let path = owner.children().find_map(|e| match e {
        Element::Node(n) if n.kind() == rsc_syntax::NodeKind::Path => Some(n),
        _ => None,
    })?;
    match path.text() {
        b"format" | b"format_args" | b"print" | b"println" | b"eprint" | b"eprintln" | b"panic" | b"unreachable"
        | b"debug" | b"error" | b"info" | b"warn" => Some(0),
        b"trace" if style == crate::StyleEdition::E2024 => Some(0),
        b"write" | b"writeln" | b"assert" | b"debug_assert" => Some(1),
        b"assert_eq" | b"assert_ne" | b"debug_assert_eq" | b"debug_assert_ne" => Some(2),
        _ => None,
    }
}

pub(super) fn rows_fit(node: SyntaxNode<'_>, format: usize, available: usize) -> bool {
    let mut index = 0;
    let mut before = 0;
    let mut after = 0;
    arguments(node, |value, comma| {
        if index != format {
            let row = if index < format { &mut before } else { &mut after };
            *row += usize::from(*row != 0) + value.len() + usize::from(comma);
        }
        index += 1;
    })
    .is_some()
        && before <= available
        && after <= available
}
