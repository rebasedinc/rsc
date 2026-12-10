//! Measure method chains and nested calls with single-line paths, literals, and arguments.

use core::ops::Range;
use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};

pub(super) struct Shape {
    pub(super) span: Range<usize>,
    pub(super) receiver: usize,
    width: usize,
    links: usize,
}

impl Shape {
    pub(super) fn read(node: SyntaxNode<'_>) -> Option<Self> {
        let mut head = node;
        let mut first_dot = None;
        let mut links = 0;
        let mut call = None;
        while head.kind() == NodeKind::Postfix {
            let mut children = head.children();
            let Some(Element::Node(receiver)) = children.next() else {
                return None;
            };
            let suffix = children.find(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
            match suffix {
                Some(Element::Node(op)) if op.kind() == NodeKind::Operator && op.text() == b"." => {
                    first_dot = Some(op.range().start);
                    links += 1;
                }
                Some(Element::Token(Kind::Punct(b'('), r)) if first_dot.is_none() && call.is_none() => {
                    if children
                        .find(|e| !matches!(e, Element::Token(Kind::Whitespace, _)))
                        .is_some_and(|e| matches!(e, Element::Node(_)))
                    {
                        call = Some((head, r.end));
                    }
                }
                _ => {}
            }
            head = receiver;
        }
        let dot = first_dot?;
        let span = node.range();
        // A final call that wraps its arguments leaves only the opening delimiter on the receiver line.
        let end = call
            .filter(|(method, _)| links == 1 || multiline_call(*method))
            .map_or(span.end, |(_, open)| open);
        let (width, receiver) = flat_width(node, dot, end)?;
        Some(Self {
            span,
            width,
            receiver,
            links,
        })
    }

    pub(super) fn wraps(&self, column: usize) -> bool {
        self.width + column > 100 || self.links > 1 && self.width > 60
    }
}

/// A call with several arguments wraps when its argument text exceeds the default call width.
pub(super) fn multiline_call(node: SyntaxNode<'_>) -> bool {
    let mut start = None;
    let mut arguments = 0;
    for child in node.children() {
        match child {
            Element::Token(Kind::Punct(b'('), r) => start = Some(r.end),
            Element::Node(_) if start.is_some() => arguments += 1,
            _ => {}
        }
    }
    arguments > 1
        && start.is_some_and(|at| {
            flat_width(node, at, node.range().end).is_some_and(|(width, prefix)| width.saturating_sub(prefix + 1) > 60)
        })
}

// The flat form has one space after an internal comma. Other grammatical forms use their existing layout owner.
fn flat_width(node: SyntaxNode<'_>, mark: usize, end: usize) -> Option<(usize, usize)> {
    let start = node.range().start;
    let source = node.text();
    let mut width = 0;
    let mut prefix = 0;
    let mut comma = false;
    let mut word = false;
    for (kind, range) in node.tokens().take_while(|(_, r)| r.start < end) {
        if kind == Kind::Whitespace {
            continue;
        }
        let text = &source[range.start - start..range.end - start];
        if !text.is_ascii() || text.contains(&b'\n') {
            return None;
        }
        let next_word = match kind {
            Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Literal(_) | Kind::Punct(b'_') => true,
            Kind::Punct(b'(' | b')' | b'[' | b']' | b'<' | b'>' | b',' | b'.' | b'?' | b':') => false,
            _ => return None,
        };
        if word && next_word {
            return None;
        }
        if comma && !matches!(kind, Kind::Punct(b')' | b']' | b'>')) {
            width += 2;
        }
        comma = kind == Kind::Punct(b',');
        if !comma {
            width += text.len();
        }
        if range.end <= mark {
            prefix = width;
        }
        word = next_word;
    }
    Some((width, prefix))
}
