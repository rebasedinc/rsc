//! Measure the flat spelling of Rust types up to the default line limit.

use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Group {
    pub(super) close: u8,
    pub(super) width: u8,
    pub(super) inner_prefix: Option<u8>,
    pub(super) singleton: bool,
}

impl Group {
    pub(super) fn read(node: SyntaxNode<'_>, start: usize, close: u8) -> Self {
        let mut children = node.children().filter_map(|e| match e {
            Element::Node(n) if n.kind() == NodeKind::Type => Some(n),
            _ => None,
        });
        let first = children.next();
        let last = children.last();
        let inner_prefix = last
            .or(first)
            .filter(|n| close == b'>' && (n.text().starts_with(b"(") || n.text().starts_with(b"dyn Fn")))
            .and_then(|n| flat_until(node, start, n.range().start));
        let singleton = close == b')'
            && node.kind() == NodeKind::Type
            && first.is_some()
            && last.is_none()
            && node
                .children()
                .any(|c| matches!(c, Element::Token(Kind::Punct(b','), _)));
        Self {
            close,
            width: flat(node, start).unwrap_or(0).saturating_add(u8::from(singleton)),
            inner_prefix,
            singleton,
        }
    }
}

/// A width above 100 has the same layout decision as 101. Each step consumes a physical token.
pub(super) fn flat(node: SyntaxNode<'_>, start: usize) -> Option<u8> {
    flat_until(node, start, node.range().end)
}

fn flat_until(node: SyntaxNode<'_>, start: usize, end: usize) -> Option<u8> {
    let mut tokens = node
        .tokens()
        .take_while(|(_, r)| r.start < end)
        .filter(|(k, r)| r.start >= start && *k != Kind::Whitespace)
        .peekable();
    let bytes = node.text();
    let base = node.range().start;
    let mut width: usize = 0;
    let mut previous: &[u8] = b"";
    let mut word = false;
    while let Some((kind, r)) = tokens.next() {
        let text = &bytes[r.start - base..r.end - base];
        let next_word = matches!(
            kind,
            Kind::Ident
                | Kind::RawIdent
                | Kind::Keyword
                | Kind::Lifetime
                | Kind::RawLifetime
                | Kind::Literal(_)
                | Kind::Punct(b'_')
        );
        if next_word {
            if !text.is_ascii() || text.contains(&b'\n') {
                return None;
            }
            width += text.len() + usize::from(word || matches!(previous, b">" | b")" | b"]"));
        } else if text == b":"
            && tokens
                .next_if(|(k, s)| *k == Kind::Punct(b':') && r.end == s.start)
                .is_some()
        {
            width += 2 + usize::from(matches!(previous, b"impl" | b"dyn" | b"mut" | b"as"));
        } else if text == b"-"
            && tokens
                .next_if(|(k, s)| *k == Kind::Punct(b'>') && r.end == s.start)
                .is_some()
        {
            width += 4;
        } else {
            width += match kind {
                Kind::Punct(b'=' | b'+') => 3,
                Kind::Punct(b',')
                    if tokens
                        .peek()
                        .is_some_and(|(k, _)| matches!(k, Kind::Punct(b'>' | b')' | b']'))) =>
                {
                    0
                }
                Kind::Punct(b',' | b';' | b':') => 2,
                Kind::Punct(b'[' | b'(' | b'&' | b'*') => 1 + usize::from(matches!(previous, b"mut" | b"const")),
                Kind::Punct(b'<' | b'>' | b']' | b')' | b'!') => 1,
                _ => return None,
            };
        }
        if width > 100 {
            return Some(101);
        }
        previous = text;
        word = next_word;
    }
    u8::try_from(width).ok()
}
