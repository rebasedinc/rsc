//! Parts that an attribute macro or a derive reads. Such a macro can see each token, so the layout gets the marks of
//! the source back. A part whose layout changes another token uses the rules that change none, or it keeps its source.

use crate::ast::{Form, Id, NONE, PAREN, Role};
use crate::shape::Indent;
use crate::text::Text;
use crate::tokens::{Tokens, compare};
use crate::{Engine, R};
use alloc::vec::Vec;

/// A visitor that writes a part behind a text. The number is the end of the source in front of the part.
type Visit<'v, 'a> = &'v dyn Fn(&mut Engine<'a>, &mut Vec<u8>, &mut u32);

impl<'a> Engine<'a> {
    /// Can a macro see the tokens here? Then the rules keep braces, commas and parentheses.
    pub(crate) fn keeps_tokens(&self) -> bool {
        self.in_macro || self.exact
    }

    /// Can a macro outside the compiler read this node?
    pub(crate) fn is_read(&self, id: Id) -> bool {
        self.ast.attrs(id).iter().any(|a| self.observed(a))
    }

    /// The same for an item. An inner attribute of the body reads the header too.
    pub(crate) fn item_is_read(&self, id: Id) -> bool {
        let it = self.ast.item_of(id);
        self.is_read(id) || it.form == Form::Fn && it.body != NONE && self.is_read(it.body)
    }

    /// The close parenthesis of a list that no macro reads. The compiler removes the first derive from an item before
    /// it gives the item to a macro.
    pub(crate) fn free_list(&self, id: Id) -> u32 {
        let first = self.ast.attrs(id).iter().find(|a| self.observed(a));
        match first {
            Some(a) if a.role == Role::Derive && !self.rebound.derive && self.ast.get(a.meta).flags & PAREN != 0 => {
                self.ast.get(a.meta).hi - 1
            }
            _ => NONE,
        }
    }

    /// Run a rule in the mode that changes no token.
    pub(crate) fn exactly<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        if self.exact {
            return f(self);
        }
        self.exact = true;
        core::mem::swap(&mut self.tables, &mut self.exact_tables);
        let r = f(self);
        core::mem::swap(&mut self.tables, &mut self.exact_tables);
        self.exact = false;
        r
    }

    /// The layout of `lo..hi` with the marks of its source. Nothing when it has other tokens.
    pub(crate) fn marked(&mut self, lo: u32, hi: u32, t: Text) -> R {
        let t = self.expand(t);
        match compare(self.ast.text(lo, hi), self.buf.get(t), self.edition, NONE) {
            Tokens::Same => Some(t),
            Tokens::Restored(t) => Some(self.buf.bytes(&t)),
            Tokens::Other => None,
        }
    }

    /// The text when it holds each comment of the source. A part that a macro reads also gets the marks of the source.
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

    /// The layout of a node that a macro can read.
    pub(crate) fn read(&mut self, id: Id, mut f: impl FnMut(&mut Self) -> R) -> R {
        if self.exact || !self.is_read(id) {
            return f(self);
        }
        let (lo, hi) = (self.ast.lo(id), self.ast.get(id).hi);
        let t = f(self)?;
        if let Some(t) = self.marked(lo, hi, t) {
            return Some(t);
        }
        if self.flat_mode {
            return None;
        }
        let t = self.exactly(|e| f(e).and_then(|t| e.marked(lo, hi, t)));
        Some(t.unwrap_or_else(|| Text::source(lo, hi)))
    }

    /// Write a part that a macro reads. Its source is `lo..hi`.
    pub(crate) fn read_rows(
        &mut self,
        out: &mut Vec<u8>,
        last: &mut u32,
        (lo, hi): (u32, u32),
        free: u32,
        indent: Indent,
        f: Visit<'_, 'a>,
    ) {
        let (start, from) = (out.len(), *last);
        for exact in [false, true] {
            if exact {
                self.exactly(|e| f(e, out, last))
            } else {
                f(self, out, last)
            }
            if self.mark_rows(out, start, (from, *last), free, exact) {
                return;
            }
            out.truncate(start);
            *last = from;
        }
        self.gap(out, from, lo, indent);
        out.extend_from_slice(self.ast.text(lo, hi).trim_ascii());
        *last = hi;
    }

    /// Give the text behind `start` the marks of its source. False when it has other tokens, or when the marks make a
    /// row too wide and other rules can prevent that.
    fn mark_rows(&self, out: &mut Vec<u8>, start: usize, (lo, hi): (u32, u32), free: u32, last: bool) -> bool {
        let free = if free == NONE { NONE } else { free - lo };
        match compare(self.ast.text(lo, hi), &out[start..], self.edition, free) {
            Tokens::Same => true,
            Tokens::Restored(t) => {
                let over = |s: &[u8]| -> usize {
                    s.split(|b| *b == b'\n')
                        .map(|r| self.buf.row_columns(r).saturating_sub(self.cfg.max))
                        .sum()
                };
                if !last && over(&t) > over(&out[start..]) {
                    return false;
                }
                out.truncate(start);
                out.extend_from_slice(&t);
                true
            }
            Tokens::Other => false,
        }
    }
}
