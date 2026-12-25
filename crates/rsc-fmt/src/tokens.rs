//! The tokens that a macro reads. A layout can change only the space between them.

use crate::strings::{has_rows, joined};
use crate::text::Text;
use crate::{Engine, R};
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

/// Is `new` the token `old`, or the same string with other rows?
fn is_same(old: &[u8], new: &[u8]) -> bool {
    old == new || old[0] == b'"' && !has_rows(old) && joined(old) == joined(new)
}

/// Compare the tokens, and which punctuation marks touch.
///
/// A list layout adds or removes a comma at its end, a jump gets a semicolon, and an operator gets spaces. Give these
/// marks back to the source.
pub(crate) fn compare(source: &[u8], layout: &[u8], edition: Edition) -> Tokens {
    if source == layout {
        return Tokens::Same;
    }
    let mut new = words(layout, edition).peekable();
    let mut out = Vec::new();
    let mut copied = 0;
    // The end of the last token in the source and in the layout.
    let (mut old_end, mut new_end, mut last) = (0, 0, false);
    for (kind, r) in words(source, edition) {
        while let Some((_, q)) = new.next_if(|(k, _)| {
            *k != kind && (*k == Kind::Punct(b',') || *k == Kind::Punct(b';') && kind == Kind::Punct(b'}'))
        }) {
            out.extend_from_slice(&layout[copied..q.start]);
            copied = q.end;
        }
        let text = &source[r.clone()];
        let at = if let Some((_, q)) = new.next_if(|(k, q)| *k == kind && is_same(text, &layout[q.clone()])) {
            q
        } else if kind == Kind::Punct(b',') && new_end > 0 && copied <= new_end {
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

impl Engine<'_> {
    /// Can a macro see the tokens here? Then the rules keep braces, commas and parentheses.
    pub(crate) fn keeps_tokens(&self) -> bool {
        self.in_macro || self.exact
    }

    /// Run a rule in the mode that changes no token.
    pub(crate) fn exactly<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let exact = core::mem::replace(&mut self.exact, true);
        let r = f(self);
        self.exact = exact;
        r
    }

    /// The layout of `lo..hi` with the marks of its source. Nothing when it has other tokens.
    pub(crate) fn marked(&mut self, lo: u32, hi: u32, t: Text) -> R {
        let t = self.expand(t);
        match compare(self.ast.text(lo, hi), self.buf.get(t), self.edition) {
            Tokens::Same => Some(t),
            Tokens::Restored(t) => Some(self.buf.bytes(&t)),
            Tokens::Other => None,
        }
    }

    /// The text when it holds each comment of the source. The input of a macro also gets the marks of the source.
    pub(crate) fn kept(&mut self, lo: u32, hi: u32, t: Text) -> R {
        if !self.keeps_comments(lo, hi, t) {
            return None;
        }
        if self.exact && !self.flat_mode {
            self.marked(lo, hi, t)
        } else {
            Some(t)
        }
    }
}
