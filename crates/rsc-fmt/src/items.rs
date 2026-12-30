//! Items: headers, parameters, predicates, fields, variants and implementations.

use crate::expr::{Assign, Rhs};
use crate::lists::{Format, Item, Tactic, Trailing, Wish, ends_in_line_comment};
use crate::overflow::{Delimited, What};
use crate::shape::{Indent, Shape};
use crate::text::{P, Text, first_line, last_line, pos};
use crate::{Engine, ItemBrace, ParamsLayout, R, Row};
use alloc::vec::Vec;
use rsc_syntax::ast::{CONST, Form, Id, Item as Data, K, MUT, NONE, PIN, REF, Role, word};
use rsc_syntax::{Edition, Kind, lex};

/// The place of the brace behind a function header.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Brace {
    Same,
    Next,
    /// A function without a body.
    None,
}

/// The place of the brace behind the parameters of a type.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Open {
    None,
    Auto,
    Same,
}

/// The space in front of `where`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Front {
    Space,
    Row,
    None,
}

/// `WhereClauseOption`.
#[derive(Clone, Copy, Debug)]
struct WhereRule {
    no_comma: bool,
    front: Front,
    /// The predicates can stay on the row of `where`.
    one_row: bool,
    /// With `where_single_line`, a single predicate stays on that row.
    can_force: bool,
}

impl WhereRule {
    fn new(no_comma: bool, front: Front) -> Self {
        Self {
            no_comma,
            front,
            one_row: false,
            can_force: true,
        }
    }
}

/// The column of a field in the result of [`Engine::columns`].
pub(crate) fn column(columns: &[(usize, bool)], i: usize) -> usize {
    columns.get(i).map_or(0, |(column, _)| *column)
}

/// Fields in more than one group have more than one row. The columns that remain for one row.
pub(crate) fn mark_groups(items: &mut [Item], columns: &[(usize, bool)], room: usize) -> usize {
    for (item, (_, blank)) in items.iter_mut().zip(columns) {
        item.blank |= blank;
    }
    let is_group = |pair: &[(usize, bool)]| pair[0].1;
    if columns.windows(2).any(is_group) { 0 } else { room }
}

/// Does the last row hold a line comment?
fn line_comment_last(s: &[u8]) -> bool {
    last_line(s).windows(2).any(|w| w == b"//")
}

impl<'a> Engine<'a> {
    fn budget(&self, used: usize) -> usize {
        self.cfg.max.saturating_sub(used)
    }

    /// `last_line_used_width`.
    fn used(&self, t: Text, at: usize) -> usize {
        if self.buf.is_multi(t) {
            self.buf.last_width(t)
        } else {
            at + self.buf.width(t)
        }
    }

    /// `recover_missing_comment_in_span`.
    fn recover(&mut self, lo: u32, hi: u32, indent: Indent, used: usize) -> Text {
        let comment = self.missing_comment(lo, hi, Shape::indented(self.cfg.max, indent));
        if comment.is_empty() {
            return Text::EMPTY;
        }
        let s = self.ast.text(lo, hi);
        let first = s.iter().position(|b| *b == b'/').unwrap_or(s.len());
        let own_row = s[..first].contains(&b'\n') || comment.len() + used + 1 > self.cfg.max;
        let comment = self.buf.bytes(&comment);
        let sep = if own_row { P::N(indent) } else { P::S(" ") };
        self.buf.cat(&[sep, P::T(comment)])
    }

    /// A visibility, a restriction and `unsafe` with a space behind them, or empty.
    pub(crate) fn vis(&mut self, (lo, hi): (u32, u32)) -> Text {
        if lo == hi {
            return Text::EMPTY;
        }
        let s = self.ast.text(lo, hi);
        if !s.contains(&b'(') && !s.contains(&b' ') || self.ast.has_comment(lo, hi) {
            return self.buf.cat(&[P::R(lo, hi), P::S(" ")]);
        }
        let mut out = Vec::with_capacity(s.len() + 1);
        // The last token was a word, `in` or a close parenthesis.
        let (mut word, mut is_in, mut closed) = (false, false, false);
        for t in lex(s, self.edition).filter(|t| t.kind != Kind::Whitespace) {
            let text = &s[t.range];
            let next = !matches!(t.kind, Kind::Punct(_));
            let colon = text == b":";
            if next && (word || closed) || colon && is_in {
                out.push(b' ');
            }
            // Each path of Rust 2015 starts at the root of the crate.
            if colon && self.edition == Edition::E2015 && matches!(out.trim_ascii_end(), [.., b'n']) && is_in {
                out.pop();
                continue;
            }
            out.extend_from_slice(text);
            (word, is_in, closed) = (next, text == b"in", text == b")");
        }
        out.push(b' ');
        // One keyword needs no `in`.
        if !self.keeps_tokens()
            && let Some(scope) = out.strip_prefix(b"pub(in ")
            && [&b"crate)"[..], b"self)", b"super)"]
                .iter()
                .any(|s| scope.starts_with(s))
        {
            out.drain(4..7);
        }
        self.buf.bytes(&out)
    }

    /// The visibility and the words in front of the keyword.
    pub(crate) fn words(&mut self, it: &Data) -> Text {
        let vis = self.vis(it.vis);
        let start = self.buf.out.len();
        self.buf.push(P::T(vis));
        for (bit, text) in [
            (word::DEFAULT, "default "),
            (word::CONST, "const "),
            (word::ASYNC, "async "),
            (word::GEN, "gen "),
            (word::UNSAFE, "unsafe "),
            (word::SAFE, "safe "),
            (word::AUTO, "auto "),
        ] {
            if it.has(bit) {
                self.buf.push(P::S(text));
            }
        }
        if it.has(word::EXTERN) {
            self.abi(it.abi);
        }
        self.buf.since(start)
    }

    /// `format_extern`: the C ABI has two spellings.
    pub(crate) fn abi(&mut self, (lo, hi): (u32, u32)) {
        let source = self.ast.text(lo, hi);
        let explicit = if self.exact || !matches!(source, b"" | b"\"C\"") {
            lo != hi
        } else {
            self.cfg.options.force_explicit_abi
        };
        self.buf.push(P::S("extern "));
        if explicit {
            self.buf.push(if lo == hi { P::S("\"C\"") } else { P::R(lo, hi) });
            self.buf.push(P::S(" "));
        }
    }

    /// The text of the node when it holds each comment of the node, or else its source.
    fn held(&mut self, id: Id, t: R) -> R {
        let t = t?;
        let (lo, hi) = (self.ast.lo(id), self.ast.get(id).hi);
        Some(self.kept(lo, hi, t).unwrap_or_else(|| self.source_full(id)))
    }

    /// The same for the header of an item, which ends at `hi`.
    pub(crate) fn held_header(&mut self, id: Id, hi: u32, indent: Indent, t: Text) -> Text {
        let lo = self.ast.get(id).lo;
        let t = self.header_comments(lo, hi, indent, t);
        if let Some(t) = self.kept(lo, hi, t) {
            return t;
        }
        let s = self.ast.text(lo, hi);
        self.unchanged(lo, lo + pos(s.trim_ascii_end().len()), indent)
    }

    /// The same for an item without its attributes.
    pub(crate) fn held_item(&mut self, id: Id, indent: Indent, t: R) -> R {
        let t = t?;
        let n = self.ast.get(id);
        let t = self.header_comments(n.lo, n.hi, indent, t);
        Some(
            self.kept(n.lo, n.hi, t)
                .unwrap_or_else(|| self.unchanged(n.lo, n.hi, indent)),
        )
    }

    fn has_doc(&self, id: Id) -> bool {
        self.ast.attrs(id).iter().any(|a| a.role == Role::Doc)
    }

    /// The items of a list in the source between `lo` and `hi`.
    fn list_items(&mut self, ids: &[Id], texts: &[R], lo: u32, hi: u32, term: &str) -> Vec<Item> {
        if self.ast.has_comment(lo, hi) {
            let spans: Vec<(u32, u32)> = ids.iter().map(|f| (self.ast.lo(*f), self.ast.get(*f).hi)).collect();
            return self.itemize(&spans, texts, lo, hi, term, ",");
        }
        let mut items: Vec<Item> = texts.iter().map(|t| Item::new(*t)).collect();
        self.mark_blanks(&mut items, ids);
        items
    }

    /// `rewrite_generics`: `ident<..>`, or only `ident`.
    fn generics(&mut self, ident: Text, id: Id, shape: Shape) -> R {
        if id == NONE {
            return Some(ident);
        }
        let ast = self.ast;
        let n = ast.get(id);
        let items = ast.kids(id);
        if items.is_empty() {
            return Some(ident);
        }
        self.delimited(
            &Delimited {
                ident,
                items,
                what: What::Param,
                open: "<",
                close: ">",
                limit: self.cfg.max,
                lo: n.lo + 1,
                hi: n.hi,
                force: None,
                term: ">",
            },
            shape,
        )
    }

    /// One generic parameter.
    pub(crate) fn gen_param(&mut self, id: Id, shape: Shape) -> R {
        let t = self.gen_param_rows(id, shape);
        self.held(id, t)
    }

    fn gen_param_rows(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let [bounds, ty, default] = [0, 1, 2].map(|i| self.ast.kid(id, i));
        let mut t = Text::source(n.a, n.b);
        if n.flags & CONST != 0 {
            let ty = self.ty(ty, shape)?;
            t = self.buf.cat(&[P::S("const "), P::T(t), P::S(": "), P::T(ty)]);
            if default != NONE {
                t = self.buf.cat(&[P::T(t), P::S(self.cfg.equals)]);
                let at = Shape::legacy(shape.width.checked_sub(t.len())?, shape.indent);
                let x = self.expr(default, at)?;
                t = self.buf.cat(&[P::T(t), P::T(x)]);
            }
        }
        if bounds != NONE {
            let b = self.bound_rows(bounds, 0, shape)?;
            t = self.buf.cat(&[P::T(t), P::S(self.colon(b)), P::T(b)]);
        }
        if n.flags & CONST == 0 && default != NONE {
            t = self.buf.cat(&[P::T(t), P::S(self.cfg.equals)]);
            let at = Shape::legacy(shape.width.checked_sub(t.len())?, shape.indent.plus(t.len()));
            let x = self.ty(default, at)?;
            t = self.buf.cat(&[P::T(t), P::T(x)]);
        }
        if !self.ast.has_outer_attr(id) {
            return Some(t);
        }
        if self.flat_mode {
            return None;
        }
        let (rows, end) = self.attrs_of(id, false, shape)?;
        let last = self.ast.attrs(id).last().map_or(0, |a| a.lo);
        let doc = self.ast.src[last as usize] == b'/';
        if self.ast.has_comment(end, n.lo) {
            return self.combine(rows, t, end, n.lo, shape, !doc);
        }
        let sep = if doc { P::N(shape.indent) } else { P::S(" ") };
        Some(self.buf.cat(&[P::T(rows), sep, P::T(t)]))
    }

    /// One predicate.
    fn pred(&mut self, id: Id, shape: Shape) -> R {
        let t = self.pred_rows(id, shape);
        self.held(id, t)
    }

    fn pred_rows(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        let kids = ast.kids(id);
        let count = n.a as usize;
        let t = if self.kind(kids[0]) == K::Lifetime {
            let name = self.source(kids[0]);
            if kids.len() == 1 {
                self.buf.cat(&[P::T(name), P::S(":")])
            } else {
                let at = shape.sub_width(name.len() + self.cfg.colon.len())?;
                let b = self.bound_rows(id, 1, at)?;
                self.buf.cat(&[P::T(name), P::S(self.cfg.colon), P::T(b)])
            }
        } else {
            let ty = self.ty(kids[0], shape)?;
            let binder = self.binder(&kids[1..=count], shape)?;
            let lhs = self
                .buf
                .cat(&[P::T(binder), P::T(ty), P::S(self.cfg.colon.trim_ascii_end())]);
            if kids.len() == count + 1 {
                lhs
            } else {
                let rhs = self.assign_rhs(lhs, Rhs::Bounds(id, count + 1), shape, Assign::Default)?;
                self.buf.cat(&[P::T(lhs), P::T(rhs)])
            }
        };
        self.with_rows(id, t, shape)
    }

    /// `rewrite_where_clause`. `end` is the end of the span behind the predicates, `before` the end of the code in
    /// front of `where`.
    fn where_rows(&mut self, preds: Id, shape: Shape, term: &str, end: Option<u32>, before: u32, o: WhereRule) -> R {
        if preds == NONE {
            return Some(Text::EMPTY);
        }
        let ast = self.ast;
        let lo = ast.get(preds).lo;
        let kids = ast.kids(preds);
        let block = shape.block().with_max_width(self.cfg.max);
        let clause = block.block_left(self.cfg.tab)?.sub_width(1)?;
        let first = ast.lo(kids[0]);
        let front = self.missing_comment(before, lo, block);
        let behind = self.missing_comment(lo + 5, first, clause);
        let mut texts = Vec::with_capacity(kids.len());
        for p in kids {
            texts.push(self.pred(*p, clause));
        }
        let end = end.unwrap_or_else(|| ast.get(kids[kids.len() - 1]).hi);
        let mut items = self.list_items(kids, &texts, first, end, term);
        if self.cfg.e24 {
            for i in &mut items {
                i.blank = false;
            }
        }
        let force = o.can_force && self.one_row_where(preds);
        let mut f = Format::new(clause, if force { Tactic::Horizontal } else { Tactic::Vertical });
        if !o.no_comma && !force {
            f.trailing = self.cfg.trailing;
        }
        f.preserve_newline = !self.cfg.e24;
        let list = self.write_list(&items, &f)?;
        let (front, behind) = (self.buf.bytes(&front), self.buf.bytes(&behind));
        let one_row = o.one_row
            && front.is_empty()
            && behind.is_empty()
            && !self.buf.is_multi(list)
            && 6 + list.len() <= shape.width;
        let start = self.buf.out.len();
        self.buf.push(match o.front {
            Front::Space if front.is_empty() => P::S(" "),
            Front::None => P::S(""),
            _ => P::N(block.indent),
        });
        if !front.is_empty() {
            self.buf.push(P::T(front));
            self.buf.push(P::N(shape.indent));
        }
        self.buf.push(P::S("where"));
        if !behind.is_empty() {
            self.buf.push(P::N(clause.indent));
            self.buf.push(P::T(behind));
        }
        self.buf.push(if one_row || force {
            P::S(" ")
        } else {
            P::N(clause.indent)
        });
        self.buf.push(P::T(list));
        Some(self.buf.since(start))
    }

    /// Does `where_single_line` hold for these predicates? A comment behind `where` needs its own row.
    pub(crate) fn one_row_where(&self, preds: Id) -> bool {
        self.cfg.options.where_single_line
            && preds != NONE
            && matches!(self.ast.kids(preds), [one] if !self.ast.has_comment(self.ast.get(preds).lo, self.ast.lo(*one)))
    }

    /// `WhereClauseOption::snuggled`.
    fn snuggled(&self, t: Text) -> WhereRule {
        let front = if self.buf.last_width(t) == 1 {
            Front::Space
        } else {
            Front::Row
        };
        WhereRule::new(false, front)
    }

    // Functions.

    /// `-> T`.
    fn fn_ret(&mut self, ty: Id, shape: Shape) -> R {
        let at = if self.cfg.e24 {
            shape.offset_left(3)?
        } else {
            Shape::legacy(shape.width.checked_sub(3)?, shape.indent.plus(3))
        };
        let t = self.ty(ty, at)?;
        Some(self.buf.cat(&[P::S("-> "), P::T(t)]))
    }

    /// One parameter of a function, a function type or a closure.
    pub(crate) fn param(&mut self, id: Id, shape: Shape) -> R {
        if self.flat_mode && self.ast.has_outer_attr(id) {
            return None;
        }
        let t = self.param_rows(id, shape);
        self.held(id, t)
    }

    fn param_rows(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let (rows, end) = self.attrs_of(id, false, shape)?;
        let multi = self.buf.is_multi(rows);
        let doc = self.has_doc(id);
        if n.kind == K::SelfParam {
            let ty = self.ast.kid(id, 0);
            let ty = if ty == NONE {
                Text::EMPTY
            } else {
                self.ty(ty, Shape::legacy(self.cfg.max, Indent::new(0)))?
            };
            let start = self.buf.out.len();
            if n.flags & REF != 0 {
                self.buf.push(P::S("&"));
                if n.a != n.b {
                    self.buf.push(P::R(n.a, n.b));
                    self.buf.push(P::S(" "));
                }
            }
            self.buf.push(P::S(match (n.flags & PIN != 0, n.flags & MUT != 0) {
                (false, false) => "self",
                (false, true) => "mut self",
                (true, false) => "pin const self",
                (true, true) => "pin mut self",
            }));
            if !ty.is_empty() {
                self.buf.push(P::S(": "));
                self.buf.push(P::T(ty));
            }
            let t = self.buf.since(start);
            return if rows.is_empty() {
                Some(t)
            } else {
                self.combine(rows, t, end, n.lo, shape, !multi)
            };
        }
        let [pat, ty] = [self.ast.kid(id, 0), self.ast.kid(id, 1)];
        let at = Shape::legacy(shape.width, shape.indent);
        if pat == NONE {
            let t = self.param_type(ty, shape)?;
            return if rows.is_empty() {
                Some(t)
            } else {
                self.combine(rows, t, end, n.lo, shape, !multi && !doc)
            };
        }
        let name = self.pat(pat, at)?;
        let front = if rows.is_empty() {
            name
        } else {
            self.combine(rows, name, end, n.lo, shape, !multi && !doc)?
        };
        if ty == NONE {
            return Some(front);
        }
        let colon = self.colon_between(self.ast.get(pat).hi, self.ast.get(ty).lo, shape);
        if let Some(t) = self.typed(&[P::T(front), P::T(colon)], ty, shape) {
            return Some(t);
        }
        if self.counts_all && rows.is_empty() && !self.buf.is_multi(name) {
            // rustfmt gives up when the type has no room behind a pattern on one row.
            let narrow = Shape {
                width: self.buf.width(name).saturating_sub(1),
                ..at
            };
            if let Some(name) = self.strictly(|e| e.pat(pat, narrow)) {
                return self.typed(&[P::T(name), P::T(colon)], ty, shape);
            }
        }
        let front = if rows.is_empty() {
            name
        } else {
            let rows = self.buf.cat(&[P::T(rows), P::N(shape.indent)]);
            self.combine(rows, name, end, n.lo, shape, !multi)?
        };
        self.typed(&[P::T(front), P::T(colon)], ty, shape)
    }

    /// The colon in front of a type at `hi`, with the comments around it. The type or the name takes a line comment.
    fn colon_between(&mut self, lo: u32, hi: u32, shape: Shape) -> Text {
        let mark = self.colon_of(self.buf.src[hi as usize] == b':');
        if !self.ast.has_comment(lo, hi) {
            return self.buf.cat(&[P::S(mark)]);
        }
        let at = self.after_byte(lo, b':');
        let [before, behind] = [(lo, at - 1), (at, hi)].map(|(lo, hi)| {
            let t = self.missing_comment(lo, hi, shape);
            self.buf.bytes(if ends_in_line_comment(&t) { &[] } else { &t })
        });
        self.buf.cat(&[
            P::S(if before.is_empty() { "" } else { " " }),
            P::T(before),
            P::S(mark),
            P::T(behind),
            P::S(if behind.is_empty() { "" } else { " " }),
        ])
    }

    /// The type of a parameter behind its name. rustfmt lays out the rows of the type as if it had no name.
    fn typed(&mut self, name: &[P], ty: Id, shape: Shape) -> R {
        let name = self.buf.cat(name);
        let mut at = shape.offset_left(self.buf.last_width(name))?;
        if !self.adopted.contains_key(&ty) {
            at = Shape::legacy(at.width, at.indent);
        }
        let ty = self.param_type(ty, at)?;
        Some(self.buf.cat(&[P::T(name), P::T(ty)]))
    }

    fn param_type(&mut self, id: Id, shape: Shape) -> R {
        if self.kind(id) == K::TyVariadic {
            Some(self.source(id))
        } else {
            self.ty(id, shape)
        }
    }

    /// The comma behind the last parameter. `...` has none.
    pub(crate) fn params_comma(&self, params: &[Id]) -> Trailing {
        let named = params.last().filter(|p| self.kind(**p) == K::FnParam);
        let ty = named.map_or(NONE, |p| self.ast.kid(*p, 1));
        if ty != NONE && self.kind(ty) == K::TyVariadic {
            Trailing::Never
        } else {
            self.cfg.trailing
        }
    }

    /// `rewrite_params`.
    fn fn_params(&mut self, id: Id, one: usize, many: usize, inner: Indent) -> R {
        let ast = self.ast;
        let it = ast.item_of(id);
        let params = ast.kids(id);
        let (lo, hi) = (it.open + 1, it.close);
        if params.is_empty() {
            let s = ast.text(lo, hi - 1).trim_ascii();
            return Some(self.buf.bytes(s));
        }
        let at = Shape::legacy(many, inner);
        let mut texts = Vec::with_capacity(params.len());
        for p in params {
            let (from, to) = (ast.lo(*p), ast.get(*p).hi);
            let t = self
                .own_rows(from, to, inner, |e, n| if n == 0 { e.param(*p, at) } else { None })
                .unwrap_or_else(|| self.unchanged(from, to, inner));
            texts.push(Some(self.fixed_rows(t)));
        }
        let items = self.list_items(params, &texts, lo, hi, ")");
        let wish = match self.cfg.options.fn_params_layout {
            ParamsLayout::Tall => Wish::HorizontalVertical,
            ParamsLayout::Compressed => Wish::Mixed,
            ParamsLayout::Vertical if params.len() > 1 => Wish::Vertical,
            ParamsLayout::Vertical => Wish::Horizontal,
        };
        let tactic = self.tactic(&items, wish, 2, one);
        let room = if tactic == Tactic::Horizontal { one } else { many };
        let mut f = Format::new(Shape::legacy(room, inner), tactic);
        f.trailing = self.params_comma(params);
        f.ends_with_newline = tactic != Tactic::Horizontal;
        f.preserve_newline = true;
        self.write_list(&items, &f)
    }

    /// `rewrite_fn_base`: the header, whether it ends with a line comment, and whether the brace needs its own row.
    pub(crate) fn fn_base(&mut self, id: Id, indent: Indent, hi: u32, brace: Brace) -> Option<(Text, bool, bool)> {
        let it = *self.ast.item_of(id);
        let params = self.ast.kids(id).len();
        let (max, e24, at) = (self.cfg.max, self.cfg.e24, indent.width());
        let inner = indent.deeper(self.cfg.tab);
        let mut force = false;
        let words = self.words(&it);
        let mut r = self.buf.cat(&[P::T(words), P::S("fn ")]);
        let used = self.used(r, at);
        let shape = Shape {
            width: self.budget(used + if brace == Brace::Same { 4 } else { 2 }),
            indent,
            offset: used,
        };
        let name = self.generics(Text::source(it.name.0, it.name.1), it.generics, shape)?;
        r = self.buf.cat(&[P::T(r), P::T(name)]);
        let ret = if it.ty == NONE {
            Text::EMPTY
        } else {
            self.fn_ret(it.ty, Shape::indented(max, indent))?
        };
        let ret_multi = self.buf.is_multi(ret);
        let ret_len = if ret_multi { 0 } else { ret.len() };
        let mut one = 0;
        if !self.buf.is_multi(r) && !ret_multi {
            let end = match brace {
                Brace::None => 1,
                Brace::Same => 2,
                Brace::Next => 0,
            };
            one = self.budget(at + r.len() + ret_len + if ret_len == 0 { 2 } else { 3 } + end);
        }
        let many = self.budget(inner.width() + 1);
        let p = self.fn_params(id, one, many, inner)?;
        r = self.buf.cat(&[P::T(r), P::S("(")]);
        let in_block = params > 0 && (self.buf.is_multi(p) || p.len() > one);
        let mut comment = false;
        let mut closed = false;
        if in_block {
            r = self.buf.cat(&[P::T(r), P::N(inner), P::T(p), P::N(indent), P::S(")")]);
        } else {
            r = self.buf.cat(&[P::T(r), P::T(p)]);
            let used = self.used(r, at) + self.buf.first_width(ret);
            let over = params == 0 && used + 1 > max;
            comment = line_comment_last(self.buf.get(p));
            r = if e24 {
                closed = comment || over;
                if comment {
                    self.buf.cat(&[P::T(r), P::N(indent), P::S(")")])
                } else if over && (it.ty != NONE || it.preds == NONE) {
                    self.buf.cat(&[P::T(r), P::S(")"), P::N(indent)])
                } else {
                    // A where clause starts its own row. rustfmt writes a row of spaces in front of it.
                    self.buf.cat(&[P::T(r), P::S(")")])
                }
            } else if over || comment {
                self.buf.cat(&[P::T(r), P::N(indent), P::S(")")])
            } else {
                self.buf.cat(&[P::T(r), P::S(")")])
            };
        }
        if it.ty != NONE {
            let own_row = if in_block || params == 0 || comment {
                false
            } else if self.buf.is_multi(r) || ret_multi {
                true
            } else {
                r.len() + at + ret_len + 1 + if it.preds == NONE { 2 } else { 0 } > max
            };
            let shape = if own_row && !e24 {
                r = self.buf.cat(&[P::T(r), P::N(inner)]);
                Shape::indented(max, inner)
            } else if own_row {
                r = self.buf.cat(&[P::T(r), P::N(indent)]);
                Shape::indented(max, indent)
            } else {
                if !e24 || !p.is_empty() || !closed {
                    r = self.buf.cat(&[P::T(r), P::S(" ")]);
                }
                let shape = Shape::indented(max, indent);
                shape.offset_left(self.buf.last_width(r)).unwrap_or(shape)
            };
            let t = if ret_multi || own_row {
                self.fn_ret(it.ty, shape)?
            } else {
                ret
            };
            r = self.buf.cat(&[P::T(r), P::T(t)]);
            if it.preds == NONE {
                let s = self.ast.text(self.ast.get(it.ty).hi, hi);
                let text = s.trim_ascii();
                if !text.is_empty() {
                    // An empty where clause stays on the row. rustfmt moves it from its own row to column 0.
                    let s = if text == b"where" { text } else { s };
                    let first = s.iter().find(|b| **b != b' ');
                    let last = s.iter().rev().find(|b| **b != b' ');
                    let sep = if matches!(first, Some(b'\n' | b'\r')) {
                        "\n"
                    } else {
                        " "
                    };
                    force |= last == Some(&b'\n');
                    let text = self.buf.bytes(text);
                    r = self.buf.cat(&[P::T(r), P::S(sep), P::T(text)]);
                }
            }
        }
        let before = if it.ty == NONE {
            it.close
        } else {
            self.ast.get(it.ty).hi
        };
        let front = if in_block && ret.is_empty() {
            Front::Space
        } else {
            Front::Row
        };
        let mut rule = WhereRule::new(brace == Brace::None, front);
        rule.can_force = !self.buf.is_multi(p);
        force |= !rule.can_force && it.preds != NONE && self.cfg.options.where_single_line;
        let w = self.where_rows(it.preds, Shape::indented(max, indent), "{", Some(hi), before, rule)?;
        if w.is_empty() && it.ty == NONE {
            let c = self.recover(it.close, hi, indent, self.buf.last_width(r));
            if !c.is_empty() {
                r = self.buf.cat(&[P::T(r), P::T(c)]);
                force = true;
            }
        }
        r = self.buf.cat(&[P::T(r), P::T(w)]);
        let ends = line_comment_last(self.buf.get(r));
        Some((r, ends, force || ends))
    }

    /// A function without a body, with its `;`.
    pub(crate) fn required_fn(&mut self, id: Id, indent: Indent, foreign: bool) -> R {
        let hi = self.ast.get(id).hi - 1;
        let (r, comment, _) = self.fn_base(id, indent, hi, Brace::None)?;
        let end = if comment && !foreign { P::N(indent) } else { P::S("") };
        Some(self.buf.cat(&[P::T(r), end, P::S(";")]))
    }

    // Types.

    /// `format_header`.
    fn header(&mut self, it: &Data, prefix: &str, indent: Indent) -> R {
        let vis = self.vis(it.vis);
        let vis = vis.cut(1);
        let word = self.buf.cat(&[P::S(prefix)]);
        let mut t = word;
        if !vis.is_empty() {
            t = self.combine(
                vis,
                word,
                it.vis.1,
                it.keyword.0,
                Shape::indented(self.cfg.max, indent),
                true,
            )?;
        }
        Some(self.buf.cat(&[P::T(t), P::R(it.name.0, it.name.1)]))
    }

    /// `format_generics`: the parameters, the predicates and the open brace.
    fn type_generics(&mut self, it: &Data, open: Open, indent: Indent, lo: u32, hi: u32, used: usize) -> R {
        let at = indent.width();
        let shape = Shape::legacy(self.budget(used + at), indent);
        let g = self.generics(Text::EMPTY, it.generics, shape)?;
        let before = if g.is_empty() { lo } else { self.ast.get(it.generics).hi };
        let mut r = g;
        let style = self.cfg.options.brace_style;
        let mut same = open == Open::Same || style != ItemBrace::AlwaysNextLine || self.buf.trimmed_last_width(g) == 1;
        let mut line = false;
        if it.preds == NONE {
            let end = if open == Open::None { hi } else { hi - 1 };
            let comment = self.missing_comment(before, end, shape);
            if !comment.is_empty() {
                let block = comment.ends_with(b"*/");
                let comment = self.buf.bytes(&comment);
                r = self
                    .buf
                    .cat(&[P::T(r), P::S(if block { " " } else { "\n" }), P::T(comment)]);
                line = !block;
            }
        } else {
            let room = self.budget(self.used(g, at));
            let mut rule = self.snuggled(g);
            rule.no_comma = open == Open::None;
            let shape = Shape::legacy(room, indent.block_only());
            let w = self.where_rows(it.preds, shape, "{", Some(hi), before, rule)?;
            r = self.buf.cat(&[P::T(r), P::T(w)]);
            same = open == Open::Same || style == ItemBrace::PreferSameLine;
        }
        if open == Open::None {
            return Some(r);
        }
        let room = self.budget(self.used(r, used));
        let fits = !line && if open == Open::Same { 3 } else { 2 } <= room;
        if fits && same {
            return Some(self.buf.cat(&[P::T(r), P::S(" {")]));
        }
        Some(self.buf.cat(&[P::T(r), P::N(indent.block_only()), P::S("{")]))
    }

    /// `format_empty_struct_or_tuple`.
    pub(crate) fn empty_body(&mut self, lo: u32, hi: u32, indent: Indent, r: Text, open: &str, close: &str) -> Text {
        let inner = indent.deeper(self.cfg.tab);
        let comment = self.missing_comment(lo, hi, Shape::indented(self.cfg.max, inner));
        let over = self.used(r, indent.width()) + 3 > self.cfg.max;
        let multi = comment.contains(&b'\n');
        let row = !comment.is_empty() && (multi || first_line(&comment).windows(2).any(|w| w == b"//"));
        let end = !comment.is_empty() && (multi || line_comment_last(&comment));
        let comment = self.buf.bytes(&comment);
        let none = P::S("");
        // rustfmt leaves a row of spaces when no brace stands on the next row.
        let over = over && !(row && open.is_empty());
        self.buf.cat(&[
            P::T(r),
            if over { P::N(indent) } else { none },
            P::S(open),
            if row { P::N(inner) } else { none },
            P::T(comment),
            if end { P::N(indent) } else { none },
            P::S(close),
        ])
    }

    /// `format_struct`: a struct, a union or a variant. `one` limits the fields of a variant on one row.
    fn struct_rows(&mut self, id: Id, indent: Indent, one: Option<usize>) -> R {
        let it = *self.ast.item_of(id);
        let prefix = match it.form {
            Form::Variant => "",
            _ if self.ast.text(it.keyword.0, it.keyword.1) == b"union" => "union ",
            _ => "struct ",
        };
        match self.ast.src.get(it.open as usize) {
            Some(b'{') if it.close != 0 => self.record(id, &it, prefix, indent, one),
            Some(b'(') if it.close != 0 => self.tuple(id, &it, prefix, indent),
            _ => {
                let h = self.header(&it, prefix, indent)?;
                if it.form == Form::Variant {
                    return Some(h);
                }
                let hi = self.ast.get(id).hi - 1;
                let used = self.buf.last_width(h);
                let g = self.type_generics(&it, Open::None, indent, it.name.1, hi, used)?;
                Some(self.buf.cat(&[P::T(h), P::T(g), P::S(";")]))
            }
        }
    }

    /// `format_struct_struct`.
    fn record(&mut self, id: Id, it: &Data, prefix: &str, indent: Indent, one: Option<usize>) -> R {
        let max = self.cfg.max;
        let ast = self.ast;
        let fields = ast.kids(id);
        let at = indent.width();
        let mut r = self.header(it, prefix, indent)?;
        let empty = fields.is_empty();
        let g = if it.form == Form::Variant {
            let next = self.cfg.options.brace_style == ItemBrace::AlwaysNextLine && !empty;
            let own_row = next || max < if empty { 3 } else { 2 } + r.len();
            let sep = if own_row { P::N(indent.block_only()) } else { P::S(" ") };
            self.buf.cat(&[sep, P::S("{")])
        } else {
            let open = if empty { Open::Same } else { Open::Auto };
            let used = self.buf.last_width(r);
            self.type_generics(it, open, indent, it.name.1, it.open + 1, used)?
        };
        let total = r.len() + g.len() + usize::from(empty);
        r = if !self.buf.is_multi(g) && total > max {
            let s = self.buf.get(g);
            let skip = s.len() - s.trim_ascii_start().len();
            self.buf.cat(&[P::T(r), P::N(indent), P::T(g.skip(skip))])
        } else {
            self.buf.cat(&[P::T(r), P::T(g)])
        };
        if it.form != Form::Variant {
            r = self.held_header(id, it.open + 1, indent, r);
        }
        if empty {
            return Some(self.empty_body(it.open + 1, it.close - 1, indent, r, "", "}"));
        }
        let one = one.map_or(0, |one| one.min(self.budget(r.len() + 3 + at)));
        let inner = indent.deeper(self.cfg.tab);
        let shape = Shape::indented(max, inner).sub_width(1)?;
        let columns = self.columns(fields);
        let mut texts = Vec::with_capacity(fields.len());
        for (i, f) in fields.iter().enumerate() {
            texts.push(self.field_def(*f, shape, column(&columns, i)));
        }
        let mut items = self.list_items(fields, &texts, it.open + 1, it.close, "}");
        let one = mark_groups(&mut items, &columns, one);
        let tactic = self.tactic(&items, Wish::HorizontalVertical, 2, one);
        if tactic == Tactic::Horizontal && !columns.is_empty() {
            for (item, f) in items.iter_mut().zip(fields) {
                item.text = self.field_def(*f, shape, 0);
            }
        }
        let mut f = Format::new(shape, tactic);
        f.trailing = self.cfg.trailing;
        f.preserve_newline = true;
        let list = self.write_list(&items, &f)?;
        if !self.buf.is_multi(list)
            && !self.buf.is_multi(r)
            && list.len() <= one
            && !line_comment_last(self.buf.get(list))
        {
            return Some(self.buf.cat(&[P::T(r), P::S(" "), P::T(list), P::S(" }")]));
        }
        Some(
            self.buf
                .cat(&[P::T(r), P::N(inner), P::T(list), P::N(indent), P::S("}")]),
        )
    }

    /// `format_tuple_struct`, with the `;` of an item.
    fn tuple(&mut self, id: Id, it: &Data, prefix: &str, indent: Indent) -> R {
        let ast = self.ast;
        let fields = ast.kids(id);
        let mut r = self.header(it, prefix, indent)?;
        let mut w = Text::EMPTY;
        if it.form != Form::Variant {
            let shape = Shape::legacy(self.budget(self.buf.last_width(r)), indent);
            let g = self.generics(Text::EMPTY, it.generics, shape)?;
            r = self.buf.cat(&[P::T(r), P::T(g)]);
            let shape = Shape::legacy(self.budget(self.buf.last_width(r)), indent.block_only());
            w = self.where_rows(it.preds, shape, ";", None, it.close, WhereRule::new(true, Front::Row))?;
        }
        r = if fields.is_empty() {
            self.empty_body(it.open + 1, it.close - 1, indent, r, "(", ")")
        } else {
            let shape = Shape::indented(self.cfg.max, indent).sub_width(1)?;
            self.delimited(
                &Delimited {
                    ident: r,
                    items: fields,
                    what: What::Field,
                    open: "(",
                    close: ")",
                    limit: self.cfg.row(Row::Call),
                    lo: it.open + 1,
                    hi: it.close,
                    force: None,
                    term: ")",
                },
                shape,
            )?
        };
        if !w.is_empty()
            && !self.buf.is_multi(w)
            && (self.buf.is_multi(r) || indent.block + r.len() + w.len() + 1 > self.cfg.max)
        {
            r = self
                .buf
                .cat(&[P::T(r), P::N(indent.block_only().plus(self.cfg.tab - 1))]);
        }
        let end = if it.form == Form::Variant { "" } else { ";" };
        Some(self.buf.cat(&[P::T(r), P::T(w), P::S(end)]))
    }

    /// `rewrite_with_alignment`: the column in which the type or value of each field starts, and whether a blank row
    /// follows the field. A blank row ends a group of fields, and so does a field that keeps its source. Nothing without
    /// `struct_field_align_threshold`, and for a record expression with a field that has no value of its own.
    pub(crate) fn columns(&mut self, fields: &[Id]) -> Vec<(usize, bool)> {
        let most = self.cfg.options.struct_field_align_threshold;
        let mut columns = Vec::new();
        if most == 0 {
            return columns;
        }
        let mut widths = Vec::with_capacity(fields.len());
        for f in fields {
            let prefix = match self.kind(*f) {
                K::FieldDef => self.field_prefix(*f),
                K::FieldInit if self.has_value(*f) => Text::source(self.ast.get(*f).a, self.ast.get(*f).b),
                _ => return columns,
            };
            widths.push(self.buf.width(prefix));
        }
        for (i, f) in fields.iter().enumerate() {
            let blank = fields.get(i + 1).is_some_and(|next| {
                let gap = self.ast.text(self.ast.get(*f).hi, self.ast.lo(*next));
                let rows: Vec<_> = gap.split(|b| *b == b'\n').skip(1).collect();
                rows.split_last()
                    .is_some_and(|(_, rows)| rows.iter().any(|row| row.trim_ascii().is_empty()))
            });
            if blank || self.skipped(*f) || i + 1 == fields.len() {
                let group = widths[columns.len()..=i].iter().copied();
                let column = group.clone().max().unwrap_or(0);
                let is_near = group.min().is_some_and(|least| column - least <= most);
                let column = if is_near { column } else { 0 };
                columns.resize(i, (column, false));
                columns.push((column, blank));
            }
        }
        columns
    }

    /// `rewrite_struct_field_prefix`.
    fn field_prefix(&mut self, id: Id) -> Text {
        let n = self.ast.get(id);
        let vis = self.ast.kid(id, 0);
        let vis = if vis == NONE {
            Text::EMPTY
        } else {
            self.vis((self.ast.get(vis).lo, self.ast.get(vis).hi))
        };
        if n.a == n.b {
            return vis;
        }
        self.buf
            .cat(&[P::T(vis), P::R(n.a, n.b), P::S(self.cfg.colon.trim_ascii_end())])
    }

    /// `rewrite_struct_field`. The type starts at `column` or behind it.
    pub(crate) fn field_def(&mut self, id: Id, shape: Shape, column: usize) -> R {
        let t = self.field_rows(id, shape, column);
        self.held(id, t)
    }

    fn field_rows(&mut self, id: Id, shape: Shape, column: usize) -> R {
        let n = self.ast.get(id);
        let [ty, value] = [1, 2].map(|i| self.ast.kid(id, i));
        if value != NONE {
            return None;
        }
        if self.skipped(id) {
            return Some(self.source_full(id));
        }
        let named = n.a != n.b;
        let prefix = self.field_prefix(id);
        let (rows, end) = self.attrs_of(id, false, shape)?;
        let extend = !named && !rows.is_empty() && !self.buf.is_multi(rows) && !line_comment_last(self.buf.get(rows));
        let front = if rows.is_empty() {
            prefix
        } else {
            self.combine(rows, prefix, end, n.lo, shape, extend)?
        };
        let used = self.buf.trimmed_last_width(front);
        let is_root = self.ast.src[self.ast.get(ty).lo as usize] == b':';
        let space = if named {
            self.cfg.options.space_after_colon || is_root
        } else {
            prefix.is_empty() && extend
        };
        let gap = usize::from(space) + column.saturating_sub(used);
        let comment = self.ast.has_comment(end, n.lo);
        if let Some(t) = shape.offset_left(used + gap).and_then(|s| self.ty(ty, s))
            && !self.buf.is_multi(t)
            && !comment
        {
            return Some(self.buf.cat(&[P::T(front), P::Gap(gap), P::T(t)]));
        }
        let t = self.assign_rhs(prefix, Rhs::Type(ty), shape, Assign::Default)?;
        let t = if prefix.is_empty() {
            let s = self.buf.get(t);
            t.skip(s.len() - s.trim_ascii_start().len())
        } else {
            // The type starts with a space or a line end. rustfmt also keeps the space behind a visibility.
            let front = prefix.prefix(self.buf.get(prefix).trim_ascii_end().len());
            self.buf.cat(&[P::T(front), P::T(t)])
        };
        if rows.is_empty() {
            Some(t)
        } else {
            self.combine(rows, t, end, n.lo, shape, false)
        }
    }

    /// `format_enum`.
    fn enum_rows(&mut self, id: Id, indent: Indent) -> R {
        let ast = self.ast;
        let it = *ast.item_of(id);
        let kids = ast.kids(id);
        let h = self.header(&it, "enum ", indent)?;
        let open = if kids.is_empty() { Open::Same } else { Open::Auto };
        let used = self.buf.last_width(h);
        let g = self.type_generics(&it, open, indent, it.name.1, it.open + 1, used)?;
        let r = self.buf.cat(&[P::T(h), P::T(g)]);
        let r = self.held_header(id, it.open + 1, indent, r);
        if kids.is_empty() {
            let end = self.empty_body(it.open + 1, it.close - 1, indent, Text::EMPTY, "", "}");
            return Some(self.buf.cat(&[P::T(r), P::T(end)]));
        }
        let inner = indent.deeper(self.cfg.tab);
        let shape = Shape::indented(self.cfg.max, inner);
        let names = kids.iter().map(|v| ast.item_of(*v)).filter(|it| it.value != NONE);
        let widths = names.map(|it| self.buf.width(Text::source(it.name.0, it.name.1)));
        let threshold = self.cfg.options.enum_discrim_align_threshold;
        let column = widths.filter(|n| *n <= threshold).max().unwrap_or(0);
        let mut texts = Vec::with_capacity(kids.len());
        for limit in [self.cfg.row(Row::Variant), 0] {
            texts.clear();
            for v in kids {
                texts.push(self.variant(*v, shape, limit, column));
            }
            let multi = texts.iter().filter(|t| t.is_some_and(|t| self.buf.is_multi(t))).count();
            if multi == 0 || multi == texts.len() {
                break;
            }
        }
        let items = self.list_items(kids, &texts, it.open + 1, it.close, "}");
        let mut f = Format::new(shape.sub_width(2)?, Tactic::Vertical);
        f.trailing = self.cfg.trailing;
        f.preserve_newline = true;
        let list = self.write_list(&items, &f)?;
        Some(
            self.buf
                .cat(&[P::T(r), P::N(inner), P::T(list), P::N(indent), P::S("}")]),
        )
    }

    fn variant(&mut self, id: Id, shape: Shape, limit: usize, column: usize) -> R {
        let t = self.variant_rows(id, shape, limit, column);
        self.held(id, t)
    }

    fn variant_rows(&mut self, id: Id, shape: Shape, limit: usize, column: usize) -> R {
        if self.skipped(id) {
            return Some(self.source_full(id));
        }
        let it = *self.ast.item_of(id);
        let at = if self.cfg.e24 { shape } else { shape.sub_width(1)? };
        let (rows, end) = self.attrs_of(id, false, at)?;
        let shape = shape.sub_width(1)?;
        let mut t = self.struct_rows(id, shape.indent, Some(limit))?;
        if it.value != NONE {
            let gap = column.saturating_sub(self.buf.width(t));
            let lhs = self.buf.cat(&[P::T(t), P::Gap(gap), P::S(" =")]);
            let rhs = self.assign_rhs(lhs, Rhs::Expr(it.value), shape, Assign::Overflow)?;
            t = self.buf.cat(&[P::T(lhs), P::T(rhs)]);
        }
        if rows.is_empty() {
            Some(t)
        } else {
            self.combine(rows, t, end, self.ast.get(id).lo, shape, false)
        }
    }

    // Implementations and traits.

    /// `format_impl_ref_and_type`.
    fn impl_header(&mut self, it: &Data, indent: Indent) -> R {
        let max = self.cfg.max;
        let mut r = self.words(it);
        let used = self.buf.last_width(r);
        let mut shape = Shape::indented(max, indent.plus(used));
        if !self.cfg.e24 {
            shape = shape
                .block()
                .block_indent(self.cfg.tab)
                .with_max_width(max)
                .sub_width(1)?;
        }
        let word = self.buf.cat(&[P::S("impl")]);
        let g = self.generics(word, it.generics, shape)?;
        r = self.buf.cat(&[P::T(r), P::T(g)]);
        let mut over = 0;
        if it.of != NONE {
            let not = if it.has(word::NOT) { "!" } else { "" };
            let used = 1 + not.len() + self.buf.last_width(r);
            let t = self.ty(it.of, Shape::indented(max, indent.plus(used)));
            r = match t {
                Some(t) if !self.buf.is_multi(t) => self.buf.cat(&[P::T(r), P::S(" "), P::S(not), P::T(t)]),
                _ => {
                    let inner = indent.deeper(self.cfg.tab);
                    let t = self.ty(it.of, Shape::indented(max, inner))?;
                    self.buf.cat(&[P::T(r), P::N(inner), P::S(not), P::T(t)])
                }
            };
            over = 4;
        }
        let brace = it.preds == NONE && self.cfg.options.brace_style != ItemBrace::AlwaysNextLine;
        let used = self.buf.last_width(r) + over + if brace { 2 } else { 0 };
        let t = self.ty(it.ty, Shape::legacy(self.budget(used + 1), indent));
        if let Some(t) = t
            && !self.buf.is_multi(t)
        {
            let sep = if it.of == NONE { " " } else { " for " };
            return Some(self.buf.cat(&[P::T(r), P::S(sep), P::T(t)]));
        }
        r = self.buf.cat(&[
            P::T(r),
            P::N(indent.deeper(self.cfg.tab)),
            P::S(if it.of == NONE { "" } else { "for " }),
        ]);
        let shape = Shape::legacy(self.budget(self.buf.last_width(r)), indent.deeper(self.cfg.tab));
        let t = self.ty(it.ty, shape)?;
        Some(self.buf.cat(&[P::T(r), P::T(t)]))
    }

    /// `format_impl`.
    fn impl_rows(&mut self, id: Id, indent: Indent) -> R {
        let it = *self.ast.item_of(id);
        let n = self.ast.get(id);
        let mut r = self.impl_header(&it, indent)?;
        let multi = self.buf.is_multi(r);
        let room = if multi {
            self.cfg.max
        } else {
            self.budget(self.buf.last_width(r))
        };
        let mut rule = self.snuggled(r);
        let comment = self.ast.has_comment(it.open + 1, n.hi);
        let empty = n.kids.len == 0 && !self.ast.has_inner_attr(id);
        let one = it.preds != NONE && self.ast.get(it.preds).kids.len == 1;
        if !comment && empty && one && !multi {
            rule = WhereRule::new(true, Front::Space);
            rule.one_row = true;
        }
        let end = self.ast.get(it.ty).hi;
        let shape = Shape::legacy(room, indent.block_only());
        let mut w = self.where_rows(it.preds, shape, "{", Some(it.open), end, rule)?;
        if rule.no_comma && self.buf.is_multi(w) {
            let last = self.ast.get(self.ast.kids(it.preds)[0]).hi;
            if self.ast.has_comment(last, it.open) {
                // rustfmt puts the comma behind the comment, also into a line comment and again in each pass.
                rule = self.snuggled(r);
                w = self.where_rows(it.preds, shape, "{", Some(it.open), end, rule)?;
            }
        }
        if it.preds == NONE {
            let c = self.recover(end, it.open, indent, self.buf.last_width(r));
            r = self.buf.cat(&[P::T(r), P::T(c)]);
        }
        let w_multi = self.buf.is_multi(w);
        let options = self.cfg.options;
        let one_row = options.empty_item_single_line && empty && !comment;
        let single = one_row && !self.buf.is_multi(r) && r.len() + w.len() <= self.cfg.max;
        r = self.buf.cat(&[P::T(r), P::T(w)]);
        r = self.held_header(id, it.open, indent, r);
        if single {
            if w_multi && rule.no_comma {
                r = self.buf.cat(&[P::T(r), P::S(",")]);
            }
            if w_multi || line_comment_last(self.buf.get(r)) {
                return Some(
                    self.buf
                        .cat(&[P::T(r), P::N(indent), P::S("{"), P::N(indent), P::S("}")]),
                );
            }
            return Some(self.buf.cat(&[P::T(r), P::S(" {}")]));
        }
        let row = self.buf.is_multi(r) || line_comment_last(self.buf.get(r));
        let sep = match options.brace_style {
            ItemBrace::PreferSameLine if !row => P::S(" "),
            ItemBrace::SameLineWhere if !row && w.is_empty() => P::S(" "),
            _ => P::N(indent),
        };
        r = self.buf.cat(&[P::T(r), sep, P::S("{")]);
        if !empty || comment {
            let body = self.item_body(id, indent.block_only().deeper(self.cfg.tab), true);
            return Some(self.buf.cat(&[
                P::T(r),
                P::N(indent.block_only().deeper(self.cfg.tab)),
                P::T(body),
                P::N(indent.block_only()),
                P::S("}"),
            ]));
        }
        let sep = if row || !options.empty_item_single_line {
            P::N(indent)
        } else {
            P::S("")
        };
        Some(self.buf.cat(&[P::T(r), sep, P::S("}")]))
    }

    /// `format_trait`.
    fn trait_rows(&mut self, id: Id, indent: Indent) -> R {
        let it = *self.ast.item_of(id);
        let n = self.ast.get(id);
        let (max, at) = (self.cfg.max, indent.width());
        let words = self.words(&it);
        let head = self.buf.cat(&[P::T(words), P::S("trait ")]);
        let shape = Shape::indented(max, indent).offset_left(head.len())?;
        let g = self.generics(Text::source(it.name.0, it.name.1), it.generics, shape)?;
        let mut r = self.buf.cat(&[P::T(head), P::T(g)]);
        if it.bounds != NONE {
            let bounds = self.ast.get(it.bounds);
            // Preserve standalone comments between groups and breaks after block comments.
            let source = self.ast.text(bounds.lo, bounds.hi);
            if self.ast.has_comment(bounds.lo, bounds.hi)
                && source.contains(&b'\n')
                && lex(source, self.edition).any(|t| {
                    if !matches!(t.kind, Kind::LineComment(_) | Kind::BlockComment(_)) {
                        return false;
                    }
                    self.ast
                        .row_front(bounds.lo + pos(t.range.start))
                        .trim_ascii()
                        .is_empty()
                        || matches!(t.kind, Kind::BlockComment(_))
                            && source[t.range.end..]
                                .iter()
                                .take_while(|b| b.is_ascii_whitespace())
                                .any(|&b| b == b'\n')
                })
            {
                return None;
            }
            let first = bounds.lo;
            let end = if it.generics == NONE {
                it.name.1
            } else {
                self.ast.get(it.generics).hi
            };
            r = if self.ast.has_comment(end, first) {
                let at = Shape::indented(max, indent.deeper(self.cfg.tab));
                let colon = end + pos(crate::lists::find_uncommented(self.ast.text(end, first), b":")?);
                let (head, line) = self.note(r, end, colon, at);
                let sep = if line { P::N(at.indent) } else { P::S("") };
                let lhs = self.buf.cat(&[P::T(head), sep, P::S(":")]);
                let rhs = self.bound_rows(it.bounds, 0, at)?;
                self.combine(lhs, rhs, colon + 1, first, at, true)?
            } else {
                let lhs = self.buf.cat(&[P::T(r), P::S(":")]);
                let rhs = self.assign_rhs(lhs, Rhs::Bounds(it.bounds, 0), shape, Assign::SameIndent)?;
                self.buf.cat(&[P::T(lhs), P::T(rhs)])
            };
        }
        if it.preds == NONE {
            // The bounds already own the comments around each `+`.
            let (lo, hi) = if it.bounds != NONE {
                (self.ast.get(it.bounds).hi, it.open)
            } else if it.generics == NONE {
                (it.name.1, it.open)
            } else {
                (it.name.1, self.ast.get(it.generics).lo)
            };
            if let Some(lo) = self.ast.first_comment(lo, hi) {
                let c = self.recover(lo, hi, indent, self.buf.last_width(r));
                r = self.buf.cat(&[P::T(r), P::T(c)]);
            }
        } else {
            let shape = Shape::legacy(self.budget(self.buf.last_width(r)), indent.block_only());
            let before = if it.bounds == NONE {
                self.ast.get(it.preds).lo
            } else {
                self.ast.get(it.bounds).hi
            };
            let rule = self.snuggled(g);
            let w = self.where_rows(it.preds, shape, "{", None, before, rule)?;
            if !self.buf.is_multi(w) && self.buf.last_width(r) + w.len() + at > self.cfg.comment {
                r = self
                    .buf
                    .cat(&[P::T(r), P::N(Indent::new(0).plus(indent.block + self.cfg.tab - 1))]);
            }
            r = self.buf.cat(&[P::T(r), P::T(w)]);
        }
        r = self.held_header(id, it.open, indent, r);
        let comment = self.ast.has_comment(it.open + 1, n.hi);
        let empty = n.kids.len == 0 && !self.ast.has_inner_attr(id);
        let multi = self.buf.is_multi(r);
        let options = self.cfg.options;
        let sep = if line_comment_last(self.buf.get(r)) || self.buf.last_width(r) + 2 > self.budget(at) {
            P::N(indent)
        } else if options.empty_item_single_line && empty && !multi && !comment {
            return Some(self.buf.cat(&[P::T(r), P::S(" {}")]));
        } else {
            match options.brace_style {
                ItemBrace::PreferSameLine => P::S(" "),
                ItemBrace::SameLineWhere if !multi && (it.preds == NONE || empty) => P::S(" "),
                _ => P::N(indent),
            }
        };
        r = self.buf.cat(&[P::T(r), sep, P::S("{")]);
        if !empty || comment {
            let body = self.item_body(id, indent.block_only().deeper(self.cfg.tab), false);
            return Some(self.buf.cat(&[
                P::T(r),
                P::N(indent.block_only().deeper(self.cfg.tab)),
                P::T(body),
                P::N(indent.block_only()),
                P::S("}"),
            ]));
        }
        let sep = if self.buf.is_multi(r) {
            P::N(indent.block_only())
        } else {
            P::S("")
        };
        Some(self.buf.cat(&[P::T(r), sep, P::S("}")]))
    }

    /// `format_trait_alias`.
    fn trait_alias(&mut self, id: Id, indent: Indent) -> R {
        let it = *self.ast.item_of(id);
        let shape = Shape::indented(self.cfg.max, indent);
        let at = shape.offset_left(6)?.sub_width(2)?;
        let g = self.generics(Text::source(it.name.0, it.name.1), it.generics, at)?;
        let words = self.words(&it);
        let lhs = self.buf.cat(&[P::T(words), P::S("trait "), P::T(g), P::S(" =")]);
        let rhs = self.assign_rhs(lhs, Rhs::Alias(id), shape.sub_width(1)?, Assign::Default)?;
        Some(self.buf.cat(&[P::T(lhs), P::T(rhs), P::S(";")]))
    }

    /// The bounds and the predicates of a trait alias.
    pub(crate) fn alias_bounds(&mut self, id: Id, shape: Shape) -> R {
        let it = *self.ast.item_of(id);
        let b = if it.bounds == NONE {
            Text::EMPTY
        } else {
            self.bound_rows(it.bounds, 0, shape)?
        };
        if it.preds == NONE {
            return Some(b);
        }
        let mut rule = WhereRule::new(true, Front::None);
        rule.one_row = true;
        let w = self.where_rows(it.preds, shape, ";", None, self.ast.get(it.preds).lo, rule)?;
        let one = !self.buf.is_multi(b) && !self.buf.is_multi(w) && b.len() + w.len() < shape.width;
        let sep = if b.is_empty() {
            P::S("")
        } else if one {
            P::S(" ")
        } else {
            P::N(shape.indent)
        };
        Some(self.buf.cat(&[P::T(b), sep, P::T(w)]))
    }

    /// `rewrite_ty`: a type alias.
    fn type_alias(&mut self, id: Id, indent: Indent) -> R {
        let it = *self.ast.item_of(id);
        let max = self.cfg.max;
        let words = self.words(&it);
        let mut r = self.buf.cat(&[P::T(words), P::S("type ")]);
        let shape = Shape::indented(max, indent);
        let mut name = Text::source(it.name.0, it.name.1);
        if it.generics != NONE {
            let at = shape.offset_left(r.len())?.sub_width(2)?;
            name = self.generics(name, it.generics, at)?;
        }
        r = self.buf.cat(&[P::T(r), P::T(name)]);
        if it.bounds != NONE {
            let b = self.bound_rows(it.bounds, 0, shape.offset_left(r.len() + 2)?)?;
            r = self.buf.cat(&[P::T(r), P::S(": "), P::T(b)]);
        }
        let mut rule = self.snuggled(r);
        rule.no_comma = it.ty == NONE;
        // rustfmt searches a comment behind the parameters, so it writes the bounds again.
        let before = match (it.bounds, it.generics) {
            (NONE, NONE) => it.name.1,
            (NONE, last) | (last, _) => self.ast.get(last).hi,
        };
        let at = Shape::legacy(self.budget(self.buf.last_width(r)), indent);
        let w = self.where_rows(it.preds, at, "=", None, before, rule)?;
        r = self.buf.cat(&[P::T(r), P::T(w)]);
        if it.ty != NONE {
            let sep = if it.preds != NONE {
                P::N(indent)
            } else if it.preds_after != NONE {
                P::N(indent.deeper(self.cfg.tab))
            } else {
                P::S(" ")
            };
            let end = if it.preds == NONE {
                before
            } else {
                self.ast.get(it.preds).hi
            };
            let lhs = if self.ast.has_comment(end, it.open) {
                let at = if it.preds == NONE {
                    shape.block_left(self.cfg.tab)?
                } else {
                    shape
                };
                let eq = self.buf.cat(&[P::S("=")]);
                self.combine(r, eq, end, it.open, at, true)?
            } else {
                self.buf.cat(&[P::T(r), sep, P::S("=")])
            };
            let at = if it.preds_after == NONE {
                shape.sub_width(1)?
            } else {
                shape
            };
            let rhs = if self.kind(it.ty) == K::TyImpl {
                Rhs::Opaque(it.ty)
            } else {
                Rhs::Type(it.ty)
            };
            let rhs = self.assign_rhs(lhs, rhs, at, Assign::Default)?;
            r = self.buf.cat(&[P::T(lhs), P::T(rhs)]);
            let rule = WhereRule::new(true, Front::Row);
            let w = self.where_rows(it.preds_after, shape, ";", None, self.ast.get(it.ty).hi, rule)?;
            r = self.buf.cat(&[P::T(r), P::T(w)]);
        }
        Some(self.buf.cat(&[P::T(r), P::S(";")]))
    }

    /// `rewrite_static`: a constant or a static.
    fn const_rows(&mut self, id: Id, indent: Indent) -> R {
        let it = *self.ast.item_of(id);
        let max = self.cfg.max;
        let (mut lo, mut g) = (it.name.1, Text::EMPTY);
        if it.generics != NONE {
            lo = self.ast.get(it.generics).hi;
            g = self
                .type_generics(&it, Open::None, indent, it.name.1, lo, indent.block)
                .unwrap_or(g);
        }
        // rustfmt writes a second colon behind a comment.
        let colon = self.colon_between(lo, self.ast.get(it.ty).lo, Shape::indented(max, indent));
        let words = self.words(&it);
        let front = self.buf.cat(&[
            P::T(words),
            P::R(it.keyword.0, it.keyword.1),
            P::S(if it.has(word::MUT) { " mut " } else { " " }),
            P::R(it.name.0, it.name.1),
            P::T(g),
            P::T(colon),
        ]);
        let block = indent.block_only();
        let at = Shape::indented(max, block).offset_left(self.buf.last_width(front) + 2)?;
        let t = match self.ty(it.ty, at) {
            Some(t) => self.buf.cat(&[P::T(front), P::T(t)]),
            None => {
                let inner = indent.deeper(self.cfg.tab);
                let t = self.ty(it.ty, Shape::indented(max, inner))?;
                let front = front.cut(usize::from(self.cfg.options.space_after_colon));
                self.buf.cat(&[P::T(front), P::N(inner), P::T(t)])
            }
        };
        if it.value == NONE {
            return Some(self.buf.cat(&[P::T(t), P::S(";")]));
        }
        let lhs = self.buf.cat(&[P::T(t), P::S(" =")]);
        let at = Shape::legacy(self.budget(indent.block + 1), block);
        let t = self.assign_commented(lhs, it.value, at, it.open + 1, false)?;
        let (lo, hi) = (self.ast.get(it.value).hi, self.ast.get(id).hi);
        Some(self.semicolon(t, lo, hi - 1, at))
    }

    /// An item in `extern { .. }`, with its attributes.
    pub(crate) fn foreign_item(&mut self, id: Id, indent: Indent) -> R {
        let it = *self.ast.item_of(id);
        let shape = Shape::indented(self.cfg.max, indent);
        let (rows, end) = self.attrs_of(id, false, shape)?;
        let n = self.ast.get(id);
        let t = match it.form {
            Form::Fn if it.body == NONE => self.required_fn(id, indent, true)?,
            Form::Const if it.value == NONE => {
                let words = self.words(&it);
                let lhs = self.buf.cat(&[
                    P::T(words),
                    P::R(it.keyword.0, it.keyword.1),
                    P::S(if it.has(word::MUT) { " mut " } else { " " }),
                    P::R(it.name.0, it.name.1),
                    P::S(":"),
                ]);
                let rhs = self.assign_rhs(lhs, Rhs::Type(it.ty), shape.sub_width(1)?, Assign::Default)?;
                self.buf.cat(&[P::T(lhs), P::T(rhs), P::S(";")])
            }
            Form::Const => self.const_rows(id, indent)?,
            Form::TypeAlias => self.type_alias(id, indent)?,
            Form::MacroCall => {
                let t = self.mac(it.value, shape)?;
                let end = if self.ast.src[n.hi as usize - 1] == b';' {
                    ";"
                } else {
                    ""
                };
                self.buf.cat(&[P::T(t), P::S(end)])
            }
            _ => return None,
        };
        let t = if rows.is_empty() {
            Some(t)
        } else {
            self.combine(rows, t, end, n.lo, shape, false)
        };
        self.held(id, t)
    }

    /// An item that is one text: all but functions, modules, foreign modules and imports.
    pub(crate) fn item_text(&mut self, id: Id, indent: Indent) -> R {
        let t = match self.ast.item_of(id).form {
            Form::Struct => self.struct_rows(id, indent, None),
            Form::Enum => self.enum_rows(id, indent),
            // The visitor holds the comments of the bodies.
            Form::Impl => return self.impl_rows(id, indent),
            Form::Trait => return self.trait_rows(id, indent),
            Form::TraitAlias => self.trait_alias(id, indent),
            Form::TypeAlias => self.type_alias(id, indent),
            Form::Const => self.const_rows(id, indent),
            _ => None,
        };
        self.held_item(id, indent, t)
    }

    /// The columns of the last row and two more fit on the row.
    pub(crate) fn brace_fits(&self, t: Text, indent: Indent) -> bool {
        self.buf.last_width(t) + 2 <= self.budget(indent.width())
    }
}
