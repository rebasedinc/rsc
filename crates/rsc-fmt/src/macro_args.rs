//! Read comma-separated macro arguments whose boundary whitespace can change without affecting their tokens.

use rsc_syntax::{Element, Kind, SyntaxNode};

pub(super) struct Shape {
    pub(super) width: usize,
    pub(super) count: usize,
    pub(super) short_values: bool,
}

impl Shape {
    pub(super) fn read(node: SyntaxNode<'_>) -> Option<Self> {
        let mut width = 2;
        let mut count = 0;
        let mut short_values = true;
        arguments(node, |arg| {
            width += usize::from(count != 0) + arg.text.len() + usize::from(arg.comma);
            short_values &= arg.simple && arg.text.len() <= 10;
            count += 1;
        })?;
        Some(Self {
            width,
            count,
            short_values,
        })
    }
}

pub(super) struct Argument<'s> {
    pub(super) text: &'s [u8],
    pub(super) comma: bool,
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
    let mut end = 0;
    let mut need_name = true;
    let mut simple = true;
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
                    emit(Argument {
                        text: value,
                        comma: p == b',',
                        simple,
                    });
                } else if p == b',' {
                    return None;
                }
                if p == close {
                    return Some(());
                }
                need_name = true;
                simple = true;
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
                simple = false;
                need_name = true;
            }
            _ => return None,
        }
    }
    None
}

#[derive(Clone, Copy)]
pub(super) enum Layout {
    Separate,
    Array,
    Format(u8),
}

/// The default styles group short array elements and operands around a format string.
pub(super) fn layout(owner: SyntaxNode<'_>, style: crate::StyleEdition) -> Layout {
    let path = owner.children().find_map(|e| match e {
        Element::Node(n) if n.kind() == rsc_syntax::NodeKind::Path => Some(n.text()),
        _ => None,
    });
    match path.unwrap_or_default() {
        b"vec" => Layout::Array,
        b"format" | b"format_args" | b"print" | b"println" | b"eprint" | b"eprintln" | b"panic" | b"unreachable"
        | b"debug" | b"error" | b"info" | b"warn" => Layout::Format(0),
        b"trace" if style == crate::StyleEdition::E2024 => Layout::Format(0),
        b"write" | b"writeln" | b"assert" | b"debug_assert" => Layout::Format(1),
        b"assert_eq" | b"assert_ne" | b"debug_assert_eq" | b"debug_assert_ne" => Layout::Format(2),
        _ => Layout::Separate,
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
            *row += usize::from(*row != 0) + arg.text.len() + usize::from(arg.comma);
        }
        index += 1;
    })
    .is_some()
        && simple
        && before <= available
        && after <= available
}
