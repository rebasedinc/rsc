//! Parse one level of a meta list. A nested list or string can contain its own commas.

use crate::attribute::trivia;
use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};
use std::ops::Range;

pub(super) struct Argument<'a> {
    pub range: Range<usize>,
    pub tool: Option<&'a [u8]>,
    pub name: &'a [u8],
    pub value: Option<&'a [u8]>,
    pub list: Option<SyntaxNode<'a>>,
}

impl Argument<'_> {
    pub(super) fn bare(&self) -> bool {
        !self.name.is_empty() && self.list.is_none() && self.value.is_none()
    }
}

fn span(e: Element<'_>) -> Range<usize> {
    match e {
        Element::Node(n) => n.range(),
        Element::Token(_, range) => range,
    }
}

pub(super) fn arguments(list: SyntaxNode<'_>) -> impl Iterator<Item = Argument<'_>> {
    let source = list.source();
    let mut children = list
        .children()
        .filter(|e| !matches!(e, Element::Token(k, _) if trivia(*k)))
        .skip(1);
    std::iter::from_fn(move || {
        let first = children.find(|e| !matches!(e, Element::Token(Kind::Punct(b',' | b')'), _)))?;
        let head = span(first);
        let mut range = head.clone();
        let mut tail = children
            .by_ref()
            .take_while(|e| !matches!(e, Element::Token(Kind::Punct(b',' | b')'), _)))
            .inspect(|e| {
                range.end = match e {
                    Element::Node(n) => n.range().end,
                    Element::Token(_, r) => r.end,
                }
            });
        let mut name = &source[head];
        let (mut tool, mut value, mut list) = (None, None, None);
        match (tail.next(), tail.next(), tail.next(), tail.count()) {
            (None, None, None, 0) => {}
            (Some(Element::Node(n)), None, None, 0) if n.kind() == NodeKind::TokenTree => list = Some(n),
            (Some(Element::Token(Kind::Punct(b'='), _)), Some(v), None, 0) => value = Some(&source[span(v)]),
            (Some(Element::Token(Kind::Punct(b':'), _)), Some(Element::Token(Kind::Punct(b':'), _)), Some(n), 0) => {
                tool = Some(name);
                name = &source[span(n)];
            }
            // Keep an unknown argument in the count. It cannot match a simple name.
            _ => name = b"",
        }
        Some(Argument {
            range,
            tool,
            name,
            value,
            list,
        })
    })
}

// Refuse escaped spellings until a decoded value is available.
pub(super) fn string(token: &[u8]) -> Option<&[u8]> {
    if let Some(raw) = token.strip_prefix(b"r") {
        let (hashes, quoted) = raw.split_at(raw.iter().take_while(|&&b| b == b'#').count());
        return quoted.strip_prefix(b"\"")?.strip_suffix(hashes)?.strip_suffix(b"\"");
    }
    let s = token.strip_prefix(b"\"")?.strip_suffix(b"\"")?;
    (!s.contains(&b'\\')).then_some(s)
}
