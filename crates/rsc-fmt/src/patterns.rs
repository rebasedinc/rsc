//! Patterns.

use crate::expr::range_operator;
use crate::lists::{Item, Tactic, Trailing, Wish, ends_in_line_comment};
use crate::overflow::{Delimited, What};
use crate::shape::Shape;
use crate::text::{P, Text, pos};
use crate::{Engine, R, Row};
use alloc::vec::Vec;
use rsc_syntax::ast::{Id, K, MOVE, MUT, NONE, PIN, REF, REST};

impl<'a> Engine<'a> {
    pub(crate) fn pat(&mut self, id: Id, shape: Shape) -> R {
        self.layout(id, shape, Self::pat_rule)
    }

    fn pat_rule(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        if self.flat_mode && n.kids.len > 0 && self.ast.has_comment(n.lo, n.hi) {
            return None;
        }
        match n.kind {
            K::PatWild | K::PatRest => (shape.width >= 1).then(|| self.source(id)),
            K::PatExpr => self.expr(self.ast.kid(id, 0), shape),
            K::PatPath => self.path(self.ast.kid(id, 0), shape, true),
            K::PatOr => self.pat_or(id, shape),
            K::PatIdent => self.pat_ident(id, shape),
            K::PatRef => {
                let op = match (n.flags & PIN != 0, n.flags & MUT != 0) {
                    (false, false) => "&",
                    (false, true) => "&mut ",
                    (true, false) => "&pin const ",
                    (true, true) => "&pin mut ",
                };
                let t = self.pat(self.ast.kid(id, 0), shape.offset_left(op.len())?)?;
                Some(self.buf.cat(&[P::S(op), P::T(t)]))
            }
            K::PatParen => {
                let t = self.pat(self.ast.kid(id, 0), shape.offset_left(1)?.sub_width(1)?)?;
                Some(self.buf.cat(&[P::S("("), P::T(t), P::S(")")]))
            }
            K::PatTup => self.pat_tuple(id, Text::EMPTY, 0, n.lo, n.hi, shape),
            K::PatTupStruct => {
                let path = self.path(self.ast.kid(id, 0), shape, true)?;
                self.pat_tuple(id, path, 1, n.a, n.b, shape)
            }
            K::PatSlice => self.pat_slice(id, shape),
            K::PatStruct => self.pat_struct(id, shape),
            K::PatRange => self.pat_range(id, shape),
            K::Mac => match self.mac(id, shape) {
                Some(t) => Some(t),
                None if self.flat_mode => None,
                None => self.wrap(self.source(id), shape),
            },
            _ => Some(self.source(id)),
        }
    }

    fn pat_or(&mut self, id: Id, shape: Shape) -> R {
        let kids = self.ast.kids(id);
        if self.flat_mode {
            let mut texts = Vec::with_capacity(kids.len());
            for k in kids {
                texts.push(self.pat(*k, shape)?);
            }
            let start = self.buf.out.len();
            for (i, t) in texts.iter().enumerate() {
                if i > 0 {
                    self.buf.push(P::S(" | "));
                }
                self.buf.push(P::T(*t));
            }
            return Some(self.buf.since(start));
        }
        let indent = shape.indent;
        let notes = self.notes(kids, b'|', indent);
        let note = |i: usize| notes.get(i).copied().unwrap_or_default();
        let mut items = Vec::with_capacity(kids.len());
        let mut short = true;
        for (i, k) in kids.iter().enumerate() {
            let t = self.pat(*k, shape)?;
            short &= t.len() <= 20 && !self.buf.is_multi(t) && self.is_short(*k);
            items.push(Item::new(Some(self.buf.cat(&[P::T(note(i).after), P::T(t)]))));
        }
        let tactic = if short {
            Tactic::Mixed
        } else if notes.iter().any(|n| n.breaks) {
            Tactic::Vertical
        } else {
            let room = shape.width.saturating_sub(notes.iter().map(|n| n.before.len()).sum());
            self.tactic(&items, Wish::HorizontalVertical, 3, room)
        };
        let front = self.cfg.front;
        let start = self.buf.out.len();
        let mut line = 0;
        for (i, item) in items.iter().enumerate() {
            let t = item.text?;
            let first = i == 0;
            // The item without a `|`.
            let alone = if front { first } else { i + 1 == items.len() };
            // The comments behind the item in front of this one.
            self.buf.push(P::T(note(i).before));
            match tactic {
                Tactic::Horizontal if !first => self.buf.push(P::S(" ")),
                Tactic::Vertical if !first => self.buf.push(P::N(indent)),
                Tactic::Mixed => {
                    let sep = if alone { 0 } else { 2 };
                    let total = self.item_width(item) + sep;
                    line += self.buf.width(note(i).before);
                    if line > 0 && (note(i).breaks || line + 1 + total > shape.width) {
                        self.buf.push(P::N(indent));
                        line = 0;
                    } else if line > 0 {
                        self.buf.push(P::S(" "));
                        line += 1;
                    }
                    line += total;
                }
                _ => {}
            }
            if front && !alone {
                self.buf.push(P::S("| "));
            }
            self.buf.push(P::T(t));
            if !front && !alone {
                self.buf.push(P::S(" |"));
            }
        }
        Some(self.buf.since(start))
    }

    /// `is_short_pattern_inner`.
    fn is_short(&self, id: Id) -> bool {
        let n = self.ast.get(id);
        match n.kind {
            K::PatWild | K::PatRest | K::PatExpr => true,
            K::PatIdent => self.ast.kid(id, 0) == NONE,
            K::PatTup => n.kids.len <= 1,
            K::PatTupStruct => n.kids.len <= 2 && self.ast.get(self.ast.kid(id, 0)).kids.len <= 1,
            K::PatRef | K::PatParen => self.is_short(self.ast.kid(id, 0)),
            K::PatOr => self.ast.kids(id).iter().all(|k| self.is_short(*k)),
            _ => false,
        }
    }

    fn pat_ident(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let sub = self.ast.kid(id, 0);
        let mutable = if n.flags & MOVE != 0 { "mut " } else { "" };
        let by_ref = match (n.flags & REF != 0, n.flags & PIN != 0, n.flags & MUT != 0) {
            (true, false, true) => "ref mut ",
            (true, false, false) => "ref ",
            (true, true, true) => "ref pin mut ",
            (true, true, false) => "ref pin const ",
            _ => "",
        };
        let name = P::R(n.a, n.b);
        if self.ast.has_comment(n.lo, n.a) {
            return self.commented_binding(id, shape);
        }
        if sub == NONE {
            let name = self.buf.cat(&[name]);
            return self.binding(mutable, by_ref, name, shape);
        }
        let used = mutable.trim_end().len() + by_ref.replace(' ', "").len();
        let next = self.bound_name(id, used, shape)?;
        self.binding(mutable, by_ref, next, shape)
    }

    /// The name of a binding and the pattern behind `@`. `used` is the width of the words in front.
    fn bound_name(&mut self, id: Id, used: usize, shape: Shape) -> R {
        let n = self.ast.get(id);
        let sub = self.ast.kid(id, 0);
        let name = Text::source(n.a, n.b);
        if sub == NONE {
            return Some(name);
        }
        let used = used + (n.b - n.a) as usize + 2;
        let t = self.pat(sub, Shape::legacy(shape.width.checked_sub(used)?, shape.indent))?;
        let at = self.after_byte(n.b, b'@');
        let front = self.buf.cat(&[P::S("@")]);
        let sub_text = self.combine(front, t, at, self.ast.get(sub).lo, shape, true)?;
        self.combine(name, sub_text, n.b, at - 1, shape, true)
    }

    /// A binding with a comment between its words.
    fn commented_binding(&mut self, id: Id, shape: Shape) -> R {
        if self.flat_mode {
            return None;
        }
        let n = self.ast.get(id);
        let words = self.words_in(n.lo, n.a);
        let used = words.iter().map(|w| (w.1 - w.0) as usize).sum();
        let next = self.bound_name(id, used, shape)?;
        let (mut front, mut end) = (Text::EMPTY, n.lo);
        for (lo, hi) in words {
            front = self.combine(front, Text::source(lo, hi), end, lo, shape, true)?;
            end = hi;
        }
        self.combine(front, next, end, n.a, shape, true)
    }

    /// The words of `lo..hi` outside comments.
    pub(crate) fn words_in(&self, lo: u32, hi: u32) -> Vec<(u32, u32)> {
        let mut found = Vec::new();
        let mut at = lo;
        for t in rsc_syntax::lex(self.ast.text(lo, hi), self.edition) {
            let end = lo + pos(t.range.end);
            if matches!(
                t.kind,
                rsc_syntax::Kind::Ident | rsc_syntax::Kind::Keyword | rsc_syntax::Kind::ForcedKeyword
            ) {
                found.push((at, end));
            }
            at = end;
        }
        found
    }

    /// The words of a binding in front of its name. A pair of words that does not fit gets two rows.
    fn binding(&mut self, mutable: &'static str, by_ref: &'static str, name: Text, shape: Shape) -> R {
        let used = mutable.len() + by_ref.len();
        if used + self.buf.first_width(name) <= shape.width || used == 0 {
            return Some(self.buf.cat(&[P::S(mutable), P::S(by_ref), P::T(name)]));
        }
        if self.flat_mode {
            return None;
        }
        let mut front = Text::EMPTY;
        for word in mutable.split_whitespace().chain(by_ref.split_whitespace()) {
            let word = self.buf.cat(&[P::S(word)]);
            front = self.combine(front, word, 0, 0, shape, true)?;
        }
        self.combine(front, name, 0, 0, shape, true)
    }

    fn pat_range(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let [lhs, rhs] = [self.ast.kid(id, 0), self.ast.kid(id, 1)];
        let spaces = self.cfg.options.spaces_around_ranges;
        let before = lhs != NONE && (spaces || self.ends_in_dot(lhs));
        let op = range_operator(self.ast.text(n.a, n.b), before, spaces && rhs != NONE);
        match (lhs, rhs) {
            (NONE, NONE) => Some(self.source(id)),
            (NONE, rhs) => {
                let t = self.bound_expr(rhs, shape.offset_left(op.len())?)?;
                Some(self.buf.cat(&[P::S(op), P::T(t)]))
            }
            (lhs, NONE) => {
                let t = self.bound_expr(lhs, shape.sub_width(op.len())?)?;
                Some(self.buf.cat(&[P::T(t), P::S(op)]))
            }
            _ => self.pair(id, "", op, "", self.cfg.front, shape),
        }
    }

    fn ends_in_dot(&self, id: Id) -> bool {
        match self.kind(id) {
            K::PatExpr | K::Unary => self.ends_in_dot(self.ast.kid(id, 0)),
            _ => self.float_ends_in_dot(id),
        }
    }

    fn bound_expr(&mut self, id: Id, shape: Shape) -> R {
        match self.kind(id) {
            K::PatExpr | K::PatPath => self.pat(id, shape),
            _ => self.expr(id, shape),
        }
    }

    fn pat_tuple(&mut self, id: Id, path: Text, first: usize, lo: u32, hi: u32, shape: Shape) -> R {
        let ast = self.ast;
        let items = &ast.kids(id)[first..];
        if items.is_empty() {
            return Some(self.buf.cat(&[P::T(path), P::S("()")]));
        }
        let comma = first == 0 && items.len() == 1 && self.kind(items[0]) != K::PatRest;
        self.delimited(
            &Delimited {
                ident: path,
                items,
                what: What::Pat,
                open: "(",
                close: ")",
                limit: self.cfg.max,
                lo: lo + 1,
                hi,
                force: comma.then_some(Trailing::Always),
                term: ")",
            },
            shape,
        )
    }

    fn pat_slice(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        let items = ast.kids(id);
        // The style 2021 joins the elements. rustfmt then gives up when they do not fit on one row.
        if self.cfg.e24 || self.counts_all {
            return self.delimited(
                &Delimited {
                    ident: Text::EMPTY,
                    items,
                    what: What::Element,
                    open: "[",
                    close: "]",
                    limit: if self.cfg.e24 {
                        self.cfg.row(Row::Array)
                    } else {
                        self.cfg.max
                    },
                    lo: n.lo + 1,
                    hi: n.hi,
                    force: None,
                    term: "]",
                },
                shape,
            );
        }
        let mut texts = Vec::with_capacity(items.len());
        for i in items {
            match self.pat(*i, shape) {
                Some(t) => texts.push(t),
                None if self.flat_mode => return None,
                None => texts.push(self.source(*i)),
            }
        }
        let start = self.buf.out.len();
        self.buf.push(P::S("["));
        for (i, t) in texts.iter().enumerate() {
            if i > 0 {
                self.buf.push(P::S(", "));
            }
            self.buf.push(P::T(*t));
        }
        self.buf.push(P::S("]"));
        Some(self.buf.since(start))
    }

    fn pat_struct(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        let kids = ast.kids(id);
        let path = self.path(kids[0], shape.sub_width(2)?, true)?;
        let fields = &kids[1..];
        let mut rest = n.flags & REST != 0;
        if fields.is_empty() && !rest {
            return self.empty_record(path, n.a, n.hi, shape);
        }
        let (h, v) = self.struct_shapes(shape, path.len() + 3, if rest { 6 } else { 2 });
        let room = h.map_or(0, |s| s.width);
        let mut texts = Vec::with_capacity(fields.len());
        // rustfmt does not count the comma behind a field, and then gives up on the row.
        let at = v.saturating_sub_width(usize::from(self.counts_all));
        for f in fields {
            let t = self.pat_field(*f, at);
            if self.flat_mode && t.is_none() {
                return None;
            }
            texts.push(t);
        }
        if self.flat_mode {
            if !self.cfg.options.struct_lit_single_line {
                return None;
            }
            let start = self.buf.out.len();
            self.buf.push(P::T(path));
            self.buf.push(P::S(" { "));
            let first = self.buf.out.len();
            for (i, t) in texts.iter().enumerate() {
                if i > 0 {
                    self.buf.push(P::S(", "));
                }
                self.buf.push(P::T(t.unwrap_or(Text::EMPTY)));
            }
            if rest {
                self.buf.push(P::S(if fields.is_empty() { ".." } else { ", .." }));
            } else if self.cfg.trailing == Trailing::Always {
                self.buf.push(P::S(","));
            }
            if self.buf.out.len() - first > self.cfg.row(Row::Record) {
                return None;
            }
            self.buf.push(P::S(" }"));
            let t = self.buf.since(start);
            let free = if rest { 4 } else { 0 };
            self.slack = self.slack.max(free + self.buf.extra_bytes(t));
            return Some(t);
        }
        let commented = self.ast.has_comment(n.a, n.hi);
        let mut items: Vec<Item> = if commented {
            let mut spans: Vec<(u32, u32)> = fields.iter().map(|f| (ast.lo(*f), ast.get(*f).hi)).collect();
            let dots = if rest {
                self.after_byte(spans.last().map_or(n.a, |s| s.1), b'.') - 1
            } else {
                n.hi
            };
            // rustfmt loses a comment behind the `..`. Here the `..` is the last item.
            let behind = ast.has_comment(dots, n.hi);
            if behind {
                spans.push((dots, dots + 2));
                texts.push(Some(Text::source(dots, dots + 2)));
                rest = false;
            }
            let mut items = self.itemize(&spans, &texts, n.a + 1, n.hi, if rest { ".." } else { "}" }, ",");
            let gap = ast.text(dots, n.hi).iter().position(|b| matches!(b, b'\n' | b'/'));
            if behind && let (Some(item), Some(gap)) = (items.last_mut(), gap) {
                // The comment can have a row of its own.
                item.post = item.post.source_from(dots + pos(gap));
            }
            items
        } else {
            let mut items: Vec<Item> = texts.iter().map(|t| Item::new(*t)).collect();
            self.mark_blanks(&mut items, fields);
            items
        };
        let tactic = self.record_tactic(&items, h.map(|h| h.width));
        let at = match (tactic, h) {
            (Tactic::Horizontal, Some(h)) => h,
            _ => v,
        };
        if tactic != Tactic::Vertical {
            for i in &mut items {
                i.blank = false;
            }
        }
        let mut f = crate::lists::Format::new(at, tactic);
        f.trailing = if items.len() > fields.len() {
            Trailing::Never
        } else {
            self.cfg.trailing
        };
        f.ends_with_newline = tactic == Tactic::Vertical;
        f.preserve_newline = true;
        let comma = f.needs_trailing();
        let mut list = self.write_list(&items, &f)?;
        if rest {
            list = if self.buf.is_multi(list) || list.len() > room {
                let comma = if comma { "" } else { "," };
                self.buf.cat(&[P::T(list), P::S(comma), P::N(at.indent), P::S("..")])
            } else if list.is_empty() {
                self.buf.cat(&[P::S("..")])
            } else {
                self.buf.cat(&[P::T(list), P::S(if comma { " .." } else { ", .." })])
            };
        }
        let one_row = !self.buf.is_multi(list) && !ends_in_line_comment(self.buf.get(list)) && list.len() <= room;
        if !one_row || !self.cfg.options.struct_lit_single_line {
            return Some(self.buf.cat(&[
                P::T(path),
                P::S(" {"),
                P::N(v.indent),
                P::T(list),
                P::N(shape.indent),
                P::S("}"),
            ]));
        }
        Some(self.buf.cat(&[P::T(path), P::S(" { "), P::T(list), P::S(" }")]))
    }

    fn pat_field(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let attributed = self.ast.has_outer_attr(id);
        if attributed && self.flat_mode {
            return None;
        }
        let x = self.ast.kid(id, 0);
        let name = P::R(n.a, n.b);
        let colon = x != NONE && self.ast.get(x).lo != n.lo && n.b <= self.ast.get(x).lo;
        let t = if x == NONE {
            let binding = match (n.flags & MOVE != 0, n.flags & REF != 0, n.flags & MUT != 0) {
                (true, ..) => "mut ",
                (_, true, true) => "ref mut ",
                (_, true, _) => "ref ",
                _ => "",
            };
            self.buf.cat(&[P::S(binding), name])
        } else if !colon {
            self.pat(x, shape)?
        } else {
            let p = self.pat(x, shape)?;
            if (n.b - n.a) as usize + 2 + p.len() <= shape.width {
                self.buf.cat(&[name, P::S(": "), P::T(p)])
            } else {
                if self.flat_mode {
                    return None;
                }
                let nested = shape.block_indent(self.cfg.tab);
                let p = self.pat(x, nested)?;
                self.buf.cat(&[name, P::S(":"), P::N(nested.indent), P::T(p)])
            }
        };
        if !attributed {
            return Some(t);
        }
        let (rows, end) = self.attrs_of(id, false, shape)?;
        // rustfmt puts a field with a colon one level deeper than its attribute.
        let at = if colon { shape.block_indent(self.cfg.tab) } else { shape };
        self.combine(rows, t, end, n.lo, at, false)
    }
}
