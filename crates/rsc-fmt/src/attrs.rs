//! Attributes: each one on its row, and the comments between them.

use crate::ast::{Ast, Attr, Form, Id, K, NONE, PAREN, REST, Role};
use crate::blocks::{newlines, row};
use crate::lists::{Format, Trailing, Wish};
use crate::observable::{Rebound, standard_test};
use crate::overflow::{Delimited, What};
use crate::shape::Shape;
use crate::text::{P, Text};
use crate::{Engine, R, Row};
use alloc::vec::Vec;
use rsc_syntax::Edition;

/// The macros of the prelude that an item of the file binds to another macro.
pub(crate) fn rebound(ast: &Ast<'_>, edition: Edition) -> Rebound {
    let mut found = Rebound::default();
    for it in &ast.items {
        match it.form {
            Form::MacroDef => found.bind(ast.text(it.name.0, it.name.1)),
            Form::Use => {
                found.import(ast.text(ast.get(it.value).lo, ast.get(it.value).hi), edition);
            }
            _ => {}
        }
    }
    found
}

impl<'a> Engine<'a> {
    /// Does a node have `#[rustfmt::skip]`?
    pub(crate) fn skipped(&self, id: Id) -> bool {
        !self.ast.attrs.is_empty() && self.ast.attrs(id).iter().any(|a| a.role == Role::Skip)
    }

    /// Add the names in `rustfmt::skip::macros(..)` and `rustfmt::skip::attributes(..)` of a node.
    pub(crate) fn add_skips(&mut self, id: Id) {
        for a in self.ast.attrs(id) {
            let names = match a.role {
                Role::SkipMacros => &mut self.skip_macros,
                Role::SkipAttributes => &mut self.skip_attrs,
                _ => continue,
            };
            for item in self.ast.kids(a.meta) {
                let n = self.ast.get(*item);
                if n.kind == K::Meta {
                    names.push(self.ast.text(n.a, n.b));
                }
            }
        }
    }

    /// The rows of the outer or the inner attributes of a node, and the end of the last one.
    pub(crate) fn attrs_of(&mut self, id: Id, inner: bool, shape: Shape) -> Option<(Text, u32)> {
        let ast = self.ast;
        let list: Vec<Attr> = ast.attrs(id).iter().filter(|a| a.inner == inner).copied().collect();
        let Some(last) = list.last() else {
            return Some((Text::EMPTY, ast.get(id).lo));
        };
        Some((self.attr_rows(&list, shape)?, last.hi))
    }

    /// `impl Rewrite for [ast::Attribute]`. Adjacent derives stay apart.
    pub(crate) fn attr_rows(&mut self, attrs: &[Attr], shape: Shape) -> R {
        let indent = shape.indent.width();
        let mut out = Vec::new();
        let mut read_before = false;
        // A macro reads each byte of the documentation, also a space at the end of a row.
        let docs_are_read = self.exact || attrs.iter().any(|a| self.observed(a));
        for (i, a) in attrs.iter().enumerate() {
            let is_doc = a.role == Role::Doc;
            if is_doc {
                let text = self.ast.text(a.lo, a.hi);
                let kept = docs_are_read || text.starts_with(b"/*") || text.ends_with(b"  ");
                out.extend_from_slice(if kept { text } else { text.trim_ascii_end() });
            } else {
                let read = self.observed(a);
                // The compiler removes the first derive before it gives the item to a macro.
                let free = a.role == Role::Derive
                    && a.meta != NONE
                    && !self.rebound.derive
                    && if self.exact {
                        self.free == self.ast.get(a.meta).hi - 1
                    } else {
                        !read_before
                    };
                read_before |= read;
                let mut t = self.attr(a, free, shape)?;
                if (read || self.exact) && !free {
                    t = self.marked(a.lo, a.hi, t).unwrap_or_else(|| Text::source(a.lo, a.hi));
                }
                out.extend_from_slice(self.buf.get(t));
            }
            let Some(next) = attrs.get(i + 1) else { break };
            let next_doc = next.role == Role::Doc;
            let gap = self.ast.text(a.hi, next.lo);
            let comment = self.missing_comment(a.hi, next.lo, indent);
            let first = gap.iter().position(|b| *b == b'/').unwrap_or(gap.len());
            if !comment.is_empty() {
                if is_doc && newlines(&gap[..first]) > 1 {
                    out.push(b'\n');
                }
                if gap[..first].contains(&b'\n') || comment.len() + 1 > self.cfg.max {
                    row(&mut out, indent);
                } else {
                    out.push(b' ');
                }
                out.extend_from_slice(&comment);
            }
            if is_doc || next_doc {
                let end = gap.iter().rposition(|b| !b.is_ascii_whitespace()).map_or(0, |i| i + 1);
                if newlines(&gap[end..]) > 1 {
                    out.push(b'\n');
                }
            }
            row(&mut out, indent);
        }
        Some(self.buf.bytes(&out))
    }

    /// `impl Rewrite for ast::Attribute`.
    fn attr(&mut self, a: &Attr, free: bool, shape: Shape) -> R {
        if a.meta == NONE {
            return Some(Text::source(a.lo, a.hi));
        }
        let source = self.unchanged(a.lo, a.hi, shape.indent.width());
        let n = self.ast.get(a.meta);
        if self.skip_attrs.contains(&self.ast.text(n.a, n.b)) {
            return Some(source);
        }
        let prefix = if a.inner { "#![" } else { "#[" };
        if a.role == Role::Derive && self.cfg.derive_lists {
            let t = self.derive(a, prefix, free, shape)?;
            return Some(if self.keeps_comments(a.lo, a.hi, t) { t } else { source });
        }
        if self.ast.has_comment(a.lo, a.hi) {
            return Some(source);
        }
        let shape = shape.offset_left(prefix.len())?;
        let Some(t) = self.meta_at(a.meta, shape, true) else {
            return Some(source);
        };
        let (open, close) = if a.is_unsafe { ("unsafe(", ")]") } else { ("", "]") };
        Some(self.buf.cat(&[P::S(prefix), P::S(open), P::T(t), P::S(close)]))
    }

    /// Can a macro outside the compiler read the item of this attribute?
    pub(crate) fn observed(&self, a: &Attr) -> bool {
        if a.inert {
            return false;
        }
        if a.meta == NONE || self.rebound.test {
            return true;
        }
        let n = self.ast.get(a.meta);
        n.flags & (PAREN | REST) != 0 || !standard_test(self.ast.text(n.a, n.b))
    }

    /// The path of a meta item without spaces.
    fn meta_path(&mut self, id: Id) -> Text {
        let n = self.ast.get(id);
        let s = self.ast.text(n.a, n.b);
        if !s.iter().any(u8::is_ascii_whitespace) {
            return Text::source(n.a, n.b);
        }
        let s: Vec<u8> = s.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
        self.buf.bytes(&s)
    }

    /// The first byte behind the open parenthesis of a meta item.
    fn meta_open(&self, id: Id) -> u32 {
        let n = self.ast.get(id);
        self.after_byte(n.b, b'(')
    }

    /// `impl Rewrite for ast::MetaItemInner`.
    pub(crate) fn meta(&mut self, id: Id, shape: Shape) -> R {
        self.meta_at(id, shape, false)
    }

    /// The span of an attribute ends behind its bracket. So its own list is never seen to end with a comma.
    fn meta_at(&mut self, id: Id, shape: Shape, whole: bool) -> R {
        let n = self.ast.get(id);
        if n.kind == K::Lit {
            // A raw string has no exception for its width here.
            return if n.a == 2 {
                self.wrap(self.source(id), shape)
            } else {
                self.expr(id, shape)
            };
        }
        let path = self.meta_path(id);
        if path.len() > shape.width {
            return None;
        }
        let ast = self.ast;
        let kids = ast.kids(id);
        if n.flags & REST != 0 {
            let at = shape.shrink_left(path.len() + 3)?;
            let value = self.meta(kids[0], at).unwrap_or_else(|| self.source(kids[0]));
            return Some(self.buf.cat(&[P::T(path), P::S(" = "), P::T(value)]));
        }
        if n.flags & PAREN == 0 {
            return Some(path);
        }
        let lo = self.meta_open(id);
        let force = if whole {
            Trailing::Never
        } else {
            self.macro_trailing(lo, n.hi - 1)
        };
        self.delimited(
            &Delimited {
                ident: path,
                items: kids,
                what: What::Meta,
                open: "(",
                close: ")",
                limit: self.cfg.row(Row::Attribute),
                lo,
                hi: n.hi,
                force: Some(force),
                term: ")",
            },
            shape.sub_width(1)?,
        )
    }

    /// `format_derive`.
    fn derive(&mut self, a: &Attr, prefix: &'static str, free: bool, shape: Shape) -> R {
        let ast = self.ast;
        if ast.get(a.meta).flags & PAREN == 0 {
            return None;
        }
        let kids = ast.kids(a.meta);
        let spans: Vec<(u32, u32)> = kids.iter().map(|k| (ast.get(*k).lo, ast.get(*k).hi)).collect();
        let texts: Vec<R> = kids.iter().map(|k| Some(self.source(*k))).collect();
        let items = self.itemize(&spans, &texts, self.meta_open(a.meta), a.hi, ")", ",");
        let at = shape.block_indent(self.cfg.tab).with_max_width(self.cfg.max);
        let tactic = self.tactic(&items, Wish::HorizontalVertical, 2, at.width);
        let mut f = Format::new(at, tactic);
        // rustfmt adds a comma and counts it. Another macro would read that comma.
        let comma = free || self.comma_at_end(self.meta_open(a.meta), ast.get(a.meta).hi - 1);
        f.trailing = if comma { Trailing::Always } else { Trailing::Never };
        f.ends_with_newline = false;
        let list = self.write_list(&items, &f)?;
        let room = shape
            .width
            .checked_sub("derive()]".len() + prefix.len() + if comma { 3 } else { 0 })?;
        if self.buf.is_multi(list) || list.len() > room {
            return Some(self.buf.cat(&[
                P::S(prefix),
                P::S("derive("),
                P::N(at.indent.width()),
                P::T(list),
                P::N(shape.indent.width()),
                P::S(")]"),
            ]));
        }
        let comma = usize::from(self.buf.get(list).ends_with(b","));
        let list = list.cut(comma);
        Some(self.buf.cat(&[P::S(prefix), P::S("derive("), P::T(list), P::S(")]")]))
    }
}
