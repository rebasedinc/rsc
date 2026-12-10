//! Identify formatting directives from attribute paths and argument groups.

use rsc_syntax::{Doc, Element, Kind, NodeKind, SyntaxNode};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Skip {
    None,
    Item,
    Scoped,
}

pub(super) fn skip(node: SyntaxNode<'_>, source: &[u8]) -> Skip {
    if !node.text().starts_with(b"#") {
        return Skip::None;
    }
    let mut parts = significant(node);
    let Some(path) = parts.find_map(|e| match e {
        Element::Node(n) if n.kind() == NodeKind::Path => Some(n),
        _ => None,
    }) else {
        return Skip::None;
    };
    if path.text() == b"cfg_attr" {
        return match parts.next() {
            Some(Element::Node(args)) if args.kind() == NodeKind::TokenTree => conditional(args, source),
            _ => Skip::None,
        };
    }
    let policy = skip_path(significant(path).map(|e| spelling(e, source)));
    if policy == Skip::Item && !matches!(parts.next(), Some(Element::Token(Kind::Punct(b']'), _))) {
        return Skip::Scoped;
    }
    policy
}

fn conditional(mut group: SyntaxNode<'_>, source: &[u8]) -> Skip {
    loop {
        let mut parts = significant(group);
        if !matches!(parts.next(), Some(Element::Token(Kind::Punct(b'('), _)))
            || !parts.any(|e| matches!(e, Element::Token(Kind::Punct(b','), _)))
        {
            return Skip::None;
        }
        let mut attr = parts
            .by_ref()
            .take_while(|e| !matches!(e, Element::Token(Kind::Punct(b',' | b')'), _)));
        let Some(name) = attr.next().map(|e| spelling(e, source)) else {
            return Skip::None;
        };
        if name == b"cfg_attr" {
            let Some(Element::Node(inner)) = attr.next() else {
                return Skip::None;
            };
            if inner.kind() != NodeKind::TokenTree
                || attr.next().is_some()
                || parts.any(|e| !matches!(e, Element::Token(Kind::Punct(b')'), _)))
            {
                return Skip::None;
            }
            group = inner;
            continue;
        }
        let policy = skip_path(core::iter::once(name).chain(attr.by_ref().map(|e| spelling(e, source))));
        attr.for_each(drop);
        return if parts.all(|e| matches!(e, Element::Token(Kind::Punct(b')'), _))) {
            policy
        } else {
            Skip::None
        };
    }
}

fn skip_path<'s>(mut path: impl Iterator<Item = &'s [u8]>) -> Skip {
    match path.next() {
        Some(b"rustfmt_skip") if path.next().is_none() => Skip::Item,
        Some(b"rustfmt") if path.next() == Some(b":") && path.next() == Some(b":") && path.next() == Some(b"skip") => {
            if path.next().is_none() {
                Skip::Item
            } else {
                Skip::Scoped
            }
        }
        _ => Skip::None,
    }
}

fn significant(node: SyntaxNode<'_>) -> impl Iterator<Item = Element<'_>> {
    node.children().filter(|e| {
        !matches!(
            e,
            Element::Token(
                Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None),
                _
            )
        )
    })
}

fn spelling<'s>(element: Element<'s>, source: &'s [u8]) -> &'s [u8] {
    match element {
        Element::Token(_, span) => &source[span],
        Element::Node(node) => node.text(),
    }
}
