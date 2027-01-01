//! Lists in delimiters: arguments, tuples, arrays, generic arguments.

use crate::lists::{Format, Item, Tactic, Trailing, Wish, ends_in_line_comment};
use crate::shape::{INFINITE, Shape};
use crate::text::{P, Text, first_line, pos, width};
use crate::{Engine, R};
use alloc::vec::Vec;
use rsc_syntax::ast::{CONST, Id, K, NONE, PAREN, REST};

/// The grammar of the items.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum What {
    Expr,
    MacroExpr,
    /// The fields of a tuple pattern.
    Pat,
    /// The elements of a slice pattern.
    Element,
    Type,
    /// The parameters of an item between `<` and `>`.
    Param,
    /// The fields of a tuple struct.
    Field,
    /// The items of an attribute.
    Meta,
}

/// One list in delimiters.
pub(crate) struct Delimited<'x> {
    /// The text in front of the open delimiter.
    pub(crate) ident: Text,
    pub(crate) items: &'x [Id],
    pub(crate) what: What,
    pub(crate) open: &'static str,
    pub(crate) close: &'static str,
    /// The columns of the items on one row.
    pub(crate) limit: usize,
    /// The first byte behind the open delimiter.
    pub(crate) lo: u32,
    /// The end of the close delimiter.
    pub(crate) hi: u32,
    pub(crate) force: Option<Trailing>,
    /// The open and close delimiters in the source, when they differ.
    pub(crate) term: &'static str,
}

impl<'a> Engine<'a> {
    /// The columns that a text adds to its row. rustfmt counts bytes here, so a wide character moves its neighbors
    /// early.
    pub(crate) fn extra_offset(&mut self, text: Text, shape: Shape) -> usize {
        let s = self.buf.get(text);
        let Some(end) = s.iter().rposition(|b| *b == b'\n') else {
            if self.flat_mode && !s.is_ascii() {
                self.slack = self.slack.max(s.len() - width(s));
            }
            return s.len();
        };
        (s.len() - end - 1).saturating_sub(shape.used_width())
    }

    fn over_item(&mut self, what: What, id: Id, shape: Shape) -> R {
        match what {
            What::Expr => self.expr(id, shape),
            What::MacroExpr => self.macro_arg(id, shape),
            What::Pat | What::Element => self.pat(id, shape),
            What::Type => self.generic_arg(id, shape),
            What::Param => self.gen_param(id, shape),
            What::Field => self.field_def(id, shape, 0),
            What::Meta => self.meta(id, shape),
        }
    }

    pub(crate) fn delimited(&mut self, d: &Delimited<'_>, shape: Shape) -> R {
        self.delimited_layout(d, shape, self.in_macro)
    }

    pub(crate) fn delimited_layout(&mut self, d: &Delimited<'_>, shape: Shape, compact: bool) -> R {
        let count = d.items.len();
        let comments = self.ast.has_comment(d.lo, d.hi);
        if self.flat_mode {
            if comments {
                return None;
            }
            let ident = self.buf.width(d.ident);
            if count > 0 {
                // The real rule counts the bytes of the name.
                let extra = self.buf.extra_bytes(d.ident).max(3usize.saturating_sub(ident));
                self.slack = self.slack.max(extra);
            }
            // The real rule gives the last item only the room that the limit leaves.
            let restricted = d.items.last().is_some_and(|&last| {
                (self.combines(d, last) || self.can_overflow(d.what, last, count))
                    && (count > 1 || self.is_nested_item(d.what, last))
            });
            let mut texts: [Text; 16] = [Text::EMPTY; 16];
            let mut more = Vec::new();
            let mut total = 0;
            let mut offset = 0;
            for (i, id) in d.items.iter().enumerate() {
                let outer = core::mem::replace(&mut self.slack, 0);
                let t = self.over_item(d.what, *id, shape)?;
                let own = self.slack;
                self.slack = outer.max(own);
                let columns = self.buf.width(t);
                if restricted && i + 1 == count {
                    if offset + columns + own > d.limit {
                        return None;
                    }
                    // This room counts the bytes in front of the item.
                    self.slack = self.slack.max(own + offset - (total + 2 * i));
                }
                offset += t.len() + 2;
                total += columns;
                if let Some(slot) = texts.get_mut(i) {
                    *slot = t;
                } else {
                    more.push(t);
                }
            }
            if count > 1 && total + 2 * (count - 1) > d.limit {
                return None;
            }
            let start = self.buf.out.len();
            self.buf.push(P::T(d.ident));
            self.buf.push(P::S(d.open));
            for i in 0..count {
                if i > 0 {
                    self.buf.push(P::S(", "));
                }
                let t = if i < 16 { texts[i] } else { more[i - 16] };
                self.buf.push(P::T(t));
            }
            if d.force.unwrap_or(self.cfg.trailing) == Trailing::Always && count > 0 {
                self.buf.push(P::S(","));
            }
            self.buf.push(P::S(d.close));
            return Some(self.buf.since(start));
        }

        if count == 0 && comments {
            let front = self.buf.cat(&[P::T(d.ident), P::S(d.open)]);
            return Some(self.only_comments(front, (d.lo, d.hi - 1), "", d.close, shape));
        }

        let used = self.extra_offset(d.ident, shape);
        // rustfmt does not count the comma behind the last item, and then gives up on the row.
        let comma = self.counts_all && d.force.unwrap_or(self.cfg.trailing) == Trailing::Always;
        let one_line_width = shape.width.saturating_sub(used + 2 + usize::from(comma));
        let ident_last = self.buf.last_width(d.ident);
        let one_line_shape = shape
            .offset_left(ident_last + 1)
            .and_then(|s| s.sub_width(1))
            .unwrap_or(Shape { width: 0, ..shape });
        let nested = shape
            .block()
            .block_indent(self.cfg.tab)
            .with_max_width(self.cfg.max)
            .saturating_sub_width(1);

        // All items but the last.
        let mut texts: Vec<R> = Vec::with_capacity(count);
        for (i, id) in d.items.iter().enumerate() {
            texts.push(if i + 1 == count {
                Some(Text::EMPTY)
            } else {
                Some(self.over_item(d.what, *id, nested)?)
            });
        }
        let mut items: Vec<Item> = if comments {
            let spans: Vec<(u32, u32)> = d
                .items
                .iter()
                .map(|id| (self.ast.lo(*id), self.ast.get(*id).hi))
                .collect();
            self.itemize(&spans, &texts, d.lo, d.hi, d.term, ",")
        } else {
            texts.iter().map(|t| Item::new(*t)).collect()
        };
        let tactic = self.overflow_last(d, &mut items, one_line_shape, one_line_width, nested);
        let mut f = Format::new(nested, tactic);
        f.trailing = d.force.unwrap_or(self.cfg.trailing);
        f.ends_with_newline = matches!(tactic, Tactic::Vertical | Tactic::Mixed);
        let list = self.write_list(&items, &f)?;

        // Put the list into the delimiters.
        // rustfmt adds the column of the last row of a name twice.
        let room = shape
            .width
            .saturating_sub(if self.counts_all { used } else { ident_last });
        // It does not count the close delimiter behind a list on one row, and then gives up on the row.
        let closes = list.is_empty() || self.counts_all && !self.buf.is_multi(list);
        let extend = self.buf.first_width(list) + if closes { 2 } else { 1 };
        let mut same_row = tactic == Tactic::Horizontal && extend <= room;
        if !self.cfg.e24 && !same_row {
            // rustfmt hides the close delimiter in a line comment.
            same_row = compact
                && !self.buf.is_multi(list)
                && list.len() + 2 <= room
                && !ends_in_line_comment(self.buf.get(list));
        }
        let indent = shape.indent.block_only();
        if same_row || list.is_empty() && self.is_past(d.ident, shape) {
            return Some(self.buf.cat(&[P::T(d.ident), P::S(d.open), P::T(list), P::S(d.close)]));
        }
        if list.is_empty() {
            // rustfmt does not count the close delimiter behind the name, and then gives up on the row.
            if self.counts_all && !self.relaxed {
                return None;
            }
            return Some(
                self.buf
                    .cat(&[P::T(d.ident), P::S(d.open), P::N(indent), P::S(d.close)]),
            );
        }
        Some(self.buf.cat(&[
            P::T(d.ident),
            P::S(d.open),
            P::N(nested.indent),
            P::T(list),
            P::N(indent),
            P::S(d.close),
        ]))
    }

    /// The comments of `lo..hi` between delimiters without another part. A block comment can stay on the row.
    pub(crate) fn only_comments(
        &mut self,
        front: Text,
        (lo, hi): (u32, u32),
        pad: &'static str,
        close: &'static str,
        shape: Shape,
    ) -> Text {
        let indent = shape.indent.block_only();
        let nested = indent.deeper(self.cfg.tab);
        let comment = self.missing_comment(lo, hi, Shape::indented(self.cfg.max, nested));
        let own_row = first_line(self.ast.text(lo, hi)).trim_ascii().is_empty() || ends_in_line_comment(&comment);
        let comment = self.buf.bytes(&comment);
        let (open, end) = if own_row {
            (P::N(nested), P::N(indent))
        } else {
            (P::S(pad), P::S(pad))
        };
        self.buf.cat(&[P::T(front), open, P::T(comment), end, P::S(close)])
    }

    fn overflow_last(
        &mut self,
        d: &Delimited<'_>,
        items: &mut [Item],
        one_line: Shape,
        one_line_width: usize,
        nested: Shape,
    ) -> Tactic {
        let count = d.items.len();
        let Some(&last) = d.items.last() else {
            return self.tactic(items, Wish::Limited(d.limit), 2, one_line_width);
        };
        let combine = self.combines(d, last);
        let overflow = combine || self.can_overflow(d.what, last, count);
        let mut placeholder = None;
        let mut limit = d.limit;
        if overflow {
            let old = self.one_line_chain;
            if !combine
                && self.is_method_call(last)
                && (d.what == What::Expr || d.what == What::MacroExpr && self.cfg.e24)
            {
                self.one_line_chain = true;
            }
            let limited = count > 1 || self.is_nested_item(d.what, last);
            let offset = items[..count - 1].iter().map(|i| 2 + i.text.map_or(0, Text::len)).sum();
            let mut found;
            loop {
                let width = if limited {
                    limit.min(one_line.width)
                } else {
                    one_line.width
                };
                let at = Shape { width, ..one_line }.offset_left(offset);
                found = at.and_then(|at| self.least(|e| e.last_with_overflow(d, last, at)));
                // The limit of a call does not count when it leaves no layout.
                if !limited || limit > one_line.width || self.allow == 0 || found.is_some() {
                    break;
                }
                limit = INFINITE;
            }
            self.one_line_chain = old;
            // A row of its own can leave fewer columns past the limit.
            if let Some((cost, t)) = found {
                let free = limit > d.limit;
                let other = if cost > 0 || free {
                    self.least(|e| e.over_item(d.what, last, nested))
                } else {
                    None
                };
                if !other.is_some_and(|(n, _)| n < cost || free && n == cost) {
                    placeholder = Some(t);
                }
            }
            if let Some(t) = placeholder {
                let n = first_line(self.buf.get(t)).len();
                items[count - 1].text = Some(t.prefix(n));
            }
        }
        let wish = if placeholder.is_some() { limit } else { d.limit };
        let mut tactic = self.tactic(items, Wish::Limited(wish), 2, one_line_width);
        match placeholder {
            Some(t) if tactic == Tactic::Horizontal => {
                items[count - 1].text = placeholder;
                if count == 1 && self.buf.lines(t) == 2 {
                    let other = self.over_item(d.what, last, nested);
                    if other.is_some_and(|o| !self.buf.is_multi(o)) {
                        items[0].text = other;
                    }
                }
            }
            _ => {
                items[count - 1].text = self.over_item(d.what, last, nested);
                let item = items[count - 1];
                if count == 1
                    && one_line_width != 0
                    && !item.has_comment()
                    && item.text.is_none_or(|t| !self.buf.is_multi(t))
                    && self.item_width(&item) <= one_line_width
                {
                    tactic = Tactic::Horizontal;
                } else {
                    tactic = self.tactic(items, Wish::Limited(d.limit), 2, one_line_width);
                    if tactic == Tactic::Vertical {
                        let short = self.cfg.options.short_array_element_width_threshold;
                        let special = match d.what {
                            What::MacroExpr => self.special_macro(d.ident),
                            What::Meta if self.buf.get(d.ident) == b"fail" => Some(0),
                            _ => None,
                        };
                        if let Some(n) = special {
                            if count > n
                                && d.items[..n].iter().all(|i| self.is_simple(*i))
                                && d.items[n + 1..].iter().all(|i| self.is_simple(*i))
                                && self.tactic(&items[..n], Wish::HorizontalVertical, 2, nested.width)
                                    == Tactic::Horizontal
                                && self.tactic(&items[n + 1..], Wish::HorizontalVertical, 2, nested.width)
                                    == Tactic::Horizontal
                            {
                                tactic = Tactic::Special(n);
                            }
                        } else if matches!(d.what, What::Expr | What::MacroExpr | What::Meta)
                            && d.items.iter().all(|i| self.is_simple(*i))
                            && items.iter().all(|i| i.text.map_or(0, Text::len) <= short)
                        {
                            tactic = Tactic::Mixed;
                        }
                    }
                }
            }
        }
        tactic
    }

    fn last_with_overflow(&mut self, d: &Delimited<'_>, last: Id, shape: Shape) -> R {
        if d.what != What::Expr {
            return self.over_item(d.what, last, shape);
        }
        match self.kind(last) {
            K::Closure => {
                if d.items.iter().filter(|i| self.kind(**i) == K::Closure).count() > 1 {
                    None
                } else {
                    self.last_closure(last, shape)
                }
            }
            K::If | K::For | K::Loop | K::While | K::Match => {
                if self.condition(last, shape).is_some_and(|c| self.buf.is_multi(c)) {
                    None
                } else {
                    self.expr(last, shape)
                }
            }
            _ => self.expr(last, shape),
        }
    }

    /// Does the only argument of a short name start on the row of the name?
    fn combines(&self, d: &Delimited<'_>, last: Id) -> bool {
        d.items.len() == 1
            && matches!(d.what, What::Expr | What::MacroExpr)
            && !matches!(self.kind(last), K::ArgType | K::ArgPat | K::ArgItem | K::ArgWord)
            && self.ast.attrs(last).is_empty()
            && d.ident.len() < self.cfg.tab
    }

    fn is_nested_item(&self, what: What, id: Id) -> bool {
        matches!(what, What::Expr | What::MacroExpr) && self.is_nested_call(id)
    }

    fn can_overflow(&self, what: What, id: Id, count: usize) -> bool {
        match what {
            What::Expr | What::MacroExpr => self.can_overflow_expr(id, count),
            What::Pat => self.can_overflow_pat(id, count),
            What::Type => self.can_overflow_type(id, count),
            What::Param | What::Field | What::Element => false,
            What::Meta => count == 1 && self.kind(id) == K::Meta,
        }
    }

    /// The expression inside of prefixes, `?` and casts.
    pub(crate) fn operand(&self, mut id: Id) -> Id {
        while matches!(self.kind(id), K::Ref | K::Try | K::Unary | K::Cast) {
            id = self.ast.kid(id, 0);
        }
        id
    }

    pub(crate) fn can_overflow_expr(&self, mut id: Id, count: usize) -> bool {
        while self.ast.attrs(id).is_empty() && matches!(self.kind(id), K::Ref | K::Try | K::Unary | K::Cast) {
            id = self.ast.kid(id, 0);
        }
        if !self.ast.attrs(id).is_empty() {
            return false;
        }
        let n = self.ast.get(id);
        match n.kind {
            K::Match | K::Array | K::Struct if self.cfg.options.overflow_delimited_expr => true,
            K::Mac if self.cfg.options.overflow_delimited_expr && self.ast.src[n.a as usize] != b'(' => true,
            // `const {}` is another expression in rustc.
            K::Block => n.flags & CONST == 0,
            K::Closure | K::TryAs => true,
            K::If | K::For | K::Loop | K::While => count == 1 && self.cfg.options.combine_control_expr,
            K::Match | K::Array | K::Struct | K::Mac | K::Call | K::MethodCall | K::Tup => count == 1,
            K::ArgType => self.can_overflow_type(self.ast.kid(id, 0), count),
            K::ArgItem => count == 1,
            _ => false,
        }
    }

    fn can_overflow_pat(&self, id: Id, count: usize) -> bool {
        match self.kind(id) {
            K::PatPath | K::PatTup | K::PatStruct | K::PatTupStruct => count == 1,
            K::PatRef => self.can_overflow_pat(self.ast.kid(id, 0), count),
            K::PatExpr => self.can_overflow_expr(self.ast.kid(id, 0), count),
            _ => false,
        }
    }

    fn can_overflow_type(&self, id: Id, count: usize) -> bool {
        match self.kind(id) {
            K::TyTup => count == 1,
            K::TyRef | K::TyPtr => self.can_overflow_type(self.ast.kid(id, 0), count),
            _ => false,
        }
    }

    fn is_nested_call(&self, id: Id) -> bool {
        matches!(self.kind(self.operand(id)), K::Call | K::Mac)
    }

    fn is_method_call(&self, id: Id) -> bool {
        self.kind(self.operand(id)) == K::MethodCall
    }

    pub(crate) fn is_simple(&self, mut id: Id) -> bool {
        loop {
            let n = self.ast.get(id);
            match n.kind {
                K::Lit | K::ArgWord => return true,
                K::Meta => return n.flags & (PAREN | REST) == 0,
                K::Path => return n.a == NONE && n.kids.len <= 1,
                K::Ref | K::Cast | K::Field | K::TupleField | K::Try | K::Unary => {}
                K::Index | K::Repeat if self.is_simple(self.ast.kid(id, 1)) => {}
                _ => return false,
            }
            id = self.ast.kid(id, 0);
        }
    }

    fn special_macro(&self, ident: Text) -> Option<usize> {
        match self.buf.get(ident) {
            b"eprint!" | b"eprintln!" | b"format!" | b"format_args!" | b"print!" | b"println!" | b"panic!"
            | b"unreachable!" | b"debug!" | b"error!" | b"info!" | b"warn!" => Some(0),
            b"trace!" if self.cfg.e24 => Some(0),
            b"assert!" | b"debug_assert!" | b"write!" | b"writeln!" => Some(1),
            b"assert_eq!" | b"assert_ne!" | b"debug_assert_eq!" | b"debug_assert_ne!" => Some(2),
            _ => None,
        }
    }

    /// Does the source have a comma in front of the close delimiter?
    pub(crate) fn comma_at_end(&self, lo: u32, hi: u32) -> bool {
        let text = self.ast.text(lo, hi);
        let mut end = text.len();
        loop {
            while end > 0 && text[end - 1].is_ascii_whitespace() {
                end -= 1;
            }
            // Skip a comment.
            let at = lo + pos(end);
            let i = self.ast.comments.partition_point(|c| c.1 < at);
            match self.ast.comments.get(i) {
                Some(c) if c.1 == at && c.0 >= lo => end = (c.0 - lo) as usize,
                _ => break,
            }
        }
        end > 0 && text[end - 1] == b','
    }
}
