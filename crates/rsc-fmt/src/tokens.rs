//! The tokens that a macro reads. A layout can change only the space between them.

use crate::text::pos;
use alloc::vec::Vec;
use core::ops::Range;
use rsc_syntax::{Doc, Edition, Kind, lex};

/// The tokens of a layout against the tokens of its source.
pub(crate) enum Tokens {
    Same,
    /// The layout with the commas, the last semicolons and the spacing between marks of the source.
    Restored(Vec<u8>),
    Other,
}

/// Can this mark be a part of an operator with more marks? A macro can see that such a mark touches the next one.
fn mark(kind: Kind) -> bool {
    matches!(kind, Kind::Punct(b) if !matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'_' | b',' | b';' | b'?'))
}

/// The tokens without spaces and without comments that are not documentation.
pub(crate) fn words(s: &[u8], edition: Edition) -> impl Iterator<Item = (Kind, Range<usize>)> {
    lex(s, edition)
        .filter(|t| {
            !matches!(
                t.kind,
                Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)
            )
        })
        .map(|t| (t.kind, t.range))
}

/// Compare the tokens, and which punctuation marks touch. No macro reads the comma in front of the byte `free` of the
/// source.
///
/// A list layout adds or removes a comma at its end, a jump gets a semicolon, and an operator gets spaces. Give these
/// marks back to the source.
pub(crate) fn compare(source: &[u8], layout: &[u8], edition: Edition, free: u32) -> Tokens {
    if source == layout {
        return Tokens::Same;
    }
    let mut old = words(source, edition).peekable();
    let mut new = words(layout, edition).peekable();
    let mut out = Vec::new();
    let mut copied = 0;
    // The end of the last token in the source and in the layout.
    let (mut old_end, mut new_end, mut last) = (0, 0, false);
    while let Some((kind, r)) = old.next() {
        while let Some((k, q)) = new.peek() {
            let added = *k == Kind::Punct(b',') || *k == Kind::Punct(b';') && kind == Kind::Punct(b'}');
            if *k == kind || !added {
                break;
            }
            if pos(r.start) != free {
                out.extend_from_slice(&layout[copied..q.start]);
                copied = q.end;
            }
            new.next();
        }
        let text = &source[r.clone()];
        let at = if let Some((_, q)) = new.next_if(|(k, q)| *k == kind && &layout[q.clone()] == text) {
            q
        } else if kind == Kind::Punct(b',') && new_end > 0 && copied <= new_end {
            if old.peek().is_some_and(|n| pos(n.1.start) == free) {
                continue;
            }
            out.extend_from_slice(&layout[copied..new_end]);
            out.push(b',');
            copied = new_end;
            new_end..new_end
        } else {
            return Tokens::Other;
        };
        let touches = mark(kind) || matches!(kind, Kind::Lifetime | Kind::RawLifetime);
        if last && touches && (old_end == r.start) != (new_end == at.start) {
            let gap = &layout[new_end..at.start];
            if copied > new_end || gap.iter().any(|b| *b != b' ') {
                return Tokens::Other;
            }
            out.extend_from_slice(&layout[copied..new_end]);
            if gap.is_empty() {
                out.push(b' ');
            }
            copied = at.start;
        }
        last = mark(kind);
        old_end = r.end;
        new_end = at.end;
    }
    for (k, q) in new {
        if !matches!(k, Kind::Punct(b',' | b';')) {
            return Tokens::Other;
        }
        out.extend_from_slice(&layout[copied..q.start]);
        copied = q.end;
    }
    if out.is_empty() && copied == 0 {
        return Tokens::Same;
    }
    out.extend_from_slice(&layout[copied..]);
    Tokens::Restored(out)
}
