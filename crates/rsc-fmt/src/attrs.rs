//! Attributes: each one on its row, and the comments between them.

use crate::blocks::{newlines, row};
use crate::comments::rows;
use crate::fill::{fill, trimmed};
use crate::guard;
use crate::lists::{Format, Trailing, Wish};
use crate::overflow::{Delimited, What};
use crate::shape::Shape;
use crate::text::{P, Text, last_line, pos};
use crate::tokens::words;
use crate::{Engine, R, Row};
use alloc::vec::Vec;
use rsc_syntax::ast::{Attr, Id, K, NONE, PAREN, REST, Role};

impl<'a> Engine<'a> {
    /// Does a node have `#[rustfmt::skip]`?
    pub(crate) fn skipped(&self, id: Id) -> bool {
        self.ast.attrs(id).iter().any(|a| a.role == Role::Skip)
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

    /// `impl Rewrite for [ast::Attribute]`.
    pub(crate) fn attr_rows(&mut self, mut attrs: &[Attr], shape: Shape) -> R {
        let (ast, edition, indent) = (self.ast, self.edition, shape.indent);
        let mut out = Vec::new();
        // All parts of the documentation are one text, also around `#[doc = include_str!(..)]`. A macro can read each row.
        let is_part = |a: &&Attr| {
            let text = ast.text(a.lo, a.hi);
            let words = || Vec::from_iter(words(text, edition).map(|(_, at)| &text[at]));
            a.role == Role::Doc || words().windows(2).any(|pair| matches!(pair, [b"doc", b"="]))
        };
        let fills = self.cfg.fills_comments(true) && !self.keeps_tokens() && !self.in_definition;
        let (lo, hi) = attrs
            .iter()
            .filter(|a| fills && is_part(a))
            .fold((u32::MAX, 0), |(lo, _), a| (lo.min(a.lo), a.hi));
        while let Some(&first) = attrs.first() {
            let is_doc = first.role == Role::Doc;
            let filled = if fills && is_doc {
                let text = ast.text(lo, hi);
                fill(
                    text,
                    (first.lo - lo) as usize,
                    true,
                    shape.until(self.cfg.comment),
                    self.cfg,
                    &mut out,
                )
            } else {
                None
            };
            let (run, rest) = attrs.split_at(match filled {
                Some(end) => attrs.iter().take_while(|a| a.hi <= first.lo + pos(end)).count(),
                None => self.derives(attrs),
            });
            let a = run[run.len() - 1];
            if filled.is_some() {
                // The text has its rows.
            } else if is_doc {
                let text = self.ast.text(a.lo, a.hi);
                let is_block = text.starts_with(b"/*");
                if self.exact || is_block && self.in_definition {
                    // A macro reads each byte of the documentation, also a space at the end of a row.
                    out.extend_from_slice(text);
                } else if is_block {
                    let moved = rows(text, true, shape, self.cfg);
                    // Markdown can read a row that moves as code.
                    let is_same = guard::same_documentation(text, &moved);
                    out.extend_from_slice(if is_same { &moved } else { text });
                } else {
                    out.extend_from_slice(trimmed(text, true));
                }
            } else {
                let mut t = self.attr(run, shape)?;
                if self.exact {
                    t = self.marked(a.lo, a.hi, t).unwrap_or_else(|| Text::source(a.lo, a.hi));
                }
                out.extend_from_slice(self.buf.get(t));
            }
            attrs = rest;
            let Some(next) = attrs.first() else { break };
            let next_doc = next.role == Role::Doc;
            let gap = self.ast.text(a.hi, next.lo);
            let comment = rows(gap.trim_ascii(), true, shape.with_max_width(self.cfg.max), self.cfg);
            let first = gap.iter().position(|b| *b == b'/').unwrap_or(gap.len());
            if !comment.is_empty() {
                if is_doc && newlines(&gap[..first]) > 1 {
                    out.push(b'\n');
                }
                if gap[..first].contains(&b'\n') || comment.len() + 1 > self.cfg.max {
                    row(&mut out, indent, self.cfg);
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
            row(&mut out, indent, self.cfg);
        }
        Some(self.buf.bytes(&out))
    }

    /// `take_while_with_pred`: the number of attributes at the start that become one. Only adjacent derives do. Rustfmt
    /// deletes a blank row between two derives on its first pass and merges them on the second.
    fn derives(&self, attrs: &[Attr]) -> usize {
        let adjacent = |pair: &&[Attr]| {
            pair.iter().all(|a| a.role == Role::Derive) && !self.ast.has_comment(pair[0].hi, pair[1].lo)
        };
        let merge = self.cfg.options.merge_derives && !self.exact && !self.skip_attrs.contains(&&b"derive"[..]);
        1 + attrs.windows(2).take_while(|pair| merge && adjacent(pair)).count()
    }

    /// `impl Rewrite for ast::Attribute`. The attributes of `run` become one.
    fn attr(&mut self, run: &[Attr], shape: Shape) -> R {
        let a = Attr {
            hi: run[run.len() - 1].hi,
            ..run[0]
        };
        // rustfmt has no layout for arguments that are no plain list, so a new one changes formatted code. In a macro
        // definition it moves their rows in each run, until one row is past the limit.
        if a.meta == NONE && self.in_definition {
            return Some(Text::source(a.lo, a.hi));
        }
        // The row with the closing delimiters stands under the attribute, and the other rows move with it.
        let last = last_line(self.ast.text(a.lo, a.hi));
        let closes = last.trim_ascii().iter().all(|b| b")]}".contains(b));
        let own = if closes { last } else { self.ast.row_front(a.lo) };
        let source = self.moved_rows(a.lo, a.hi, Some(own), shape.indent);
        if a.meta == NONE {
            return Some(source);
        }
        let n = self.ast.get(a.meta);
        if self.skip_attrs.contains(&self.ast.text(n.a, n.b)) {
            return Some(source);
        }
        let prefix = if a.inner { "#![" } else { "#[" };
        if a.role == Role::Derive && self.cfg.options.merge_derives {
            let t = self.derive(run, prefix, shape)?;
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
                // The tables hold no attribute, because its nodes stand behind the complete item.
                self.expr_rule(id, shape)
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
    fn derive(&mut self, run: &[Attr], prefix: &'static str, shape: Shape) -> R {
        let ast = self.ast;
        let mut items = Vec::new();
        for a in run {
            if ast.get(a.meta).flags & PAREN == 0 {
                return None;
            }
            let kids = ast.kids(a.meta);
            let spans: Vec<(u32, u32)> = kids.iter().map(|k| (ast.get(*k).lo, ast.get(*k).hi)).collect();
            let texts: Vec<R> = kids.iter().map(|k| Some(self.source(*k))).collect();
            items.extend(self.itemize(&spans, &texts, self.meta_open(a.meta), a.hi, ")", ","));
        }
        let at = shape.block_indent(self.cfg.tab).with_max_width(self.cfg.max);
        let tactic = self.tactic(&items, Wish::HorizontalVertical, 2, at.width);
        let mut f = Format::new(at, tactic);
        // rustfmt adds a comma and counts it.
        f.trailing = Trailing::Always;
        f.ends_with_newline = false;
        let list = self.write_list(&items, &f)?;
        let room = shape.width.checked_sub("derive()]".len() + prefix.len() + 3)?;
        if self.buf.is_multi(list) || list.len() > room {
            return Some(self.buf.cat(&[
                P::S(prefix),
                P::S("derive("),
                P::N(at.indent),
                P::T(list),
                P::N(shape.indent),
                P::S(")]"),
            ]));
        }
        let comma = self.cfg.trailing != Trailing::Always && self.buf.get(list).ends_with(b",");
        let list = list.cut(usize::from(comma));
        Some(self.buf.cat(&[P::S(prefix), P::S("derive("), P::T(list), P::S(")]")]))
    }
}
