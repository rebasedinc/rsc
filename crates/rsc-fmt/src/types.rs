//! Paths, types and bounds.

use crate::lists::{Format, Item, Tactic, Trailing, Wish};
use crate::overflow::{Delimited, What};
use crate::shape::{Indent, Shape};
use crate::text::{P, Text, last_line_extendable, pos};
use crate::wide::LAST;
use crate::{Engine, R, Row};
use alloc::vec::Vec;
use rsc_syntax::ast::{ANGLE, EXTERN, GLOBAL, Id, K, MUT, NONE, PAREN, PIN, UNSAFE};

impl<'a> Engine<'a> {
    /// `rewrite_path`. In an expression, `::` stands in front of generic arguments.
    pub(crate) fn path(&mut self, id: Id, shape: Shape, expression: bool) -> R {
        if self.kind(id) != K::Path {
            return Some(self.source(id));
        }
        // Most paths have one segment without arguments.
        let n = self.ast.get(id);
        if n.kids.len == 1 && n.a == NONE && n.flags & GLOBAL == 0 {
            let seg = self.ast.get(self.ast.kid(id, 0));
            if seg.flags & (ANGLE | PAREN) == 0 && !self.adopted.contains_key(&id) {
                let name = Text::source(seg.a, seg.b);
                if self.flat_mode {
                    self.slack = self.slack.max(self.buf.extra_bytes(name));
                }
                return if name.len() <= shape.width {
                    Some(name)
                } else if self.relaxed && !self.flat_mode {
                    self.clip(name, shape)
                } else {
                    None
                };
            }
        }
        let rule = if expression { Self::path_expr } else { Self::path_type };
        if self.ast.has_outer_attr(id) || self.outside.last().is_some_and(|(node, _)| *node == id) {
            // The expression with its attributes or its comment has the same key in the tables.
            return self.run(id, shape, rule);
        }
        self.layout(id, shape, rule)
    }

    fn path_expr(&mut self, id: Id, shape: Shape) -> R {
        self.path_rule(id, shape, true, 0)
    }

    fn path_type(&mut self, id: Id, shape: Shape) -> R {
        self.path_rule(id, shape, false, 0)
    }

    fn path_rule(&mut self, id: Id, shape: Shape, expression: bool, behind: usize) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        let segs = ast.kids(id);
        if self.flat_mode && self.ast.has_comment(n.lo, n.hi) {
            return None;
        }
        let global = n.flags & GLOBAL != 0;
        if n.a == NONE {
            let start = self.buf.cat(&[P::S(if global { "::" } else { "" })]);
            return self.segments(start, segs, shape, expression, behind);
        }
        let (inside, rest) = segs.split_at(n.b as usize);
        let end = 1 + self.columns_to_list(rest, expression, behind);
        // The `<` in front of the type also takes a column.
        let behind_type = if inside.is_empty() {
            1 + end
        } else {
            3 + self.columns_to_list(inside, false, end)
        };
        let ty = if self.counts_all && self.kind(n.a) == K::Path {
            // Only the last row of the type has these columns behind it.
            self.path_rule(n.a, shape, false, behind_type)?
        } else {
            self.with_room(shape, behind_type, |e, at| e.ty(n.a, at))?
        };
        let mut t = self.buf.cat(&[P::S("<"), P::T(ty)]);
        if !inside.is_empty() {
            t = self
                .buf
                .cat(&[P::T(t), P::S(" as "), P::S(if global { "::" } else { "" })]);
            t = self.segments(t, inside, shape.sub_width(3)?, false, end)?;
        }
        t = self.buf.cat(&[P::T(t), P::S(">::")]);
        self.segments(t, rest, shape, expression, behind)
    }

    /// Run a rule for a part in front of `behind` columns. rustfmt leaves no room for them, and then gives up.
    fn with_room(&mut self, shape: Shape, behind: usize, mut f: impl FnMut(&mut Self, Shape) -> R) -> R {
        let t = f(self, shape);
        if !self.counts_all || behind == 0 {
            return t;
        }
        f(self, shape.saturating_sub_width(behind)).or(t)
    }

    /// The columns of the names up to the open delimiter of the next list. Without a list, they are in front of `behind`.
    fn columns_to_list(&self, segs: &[Id], expression: bool, behind: usize) -> usize {
        let mut columns = 0;
        for seg in segs {
            let n = self.ast.get(*seg);
            columns += 2 + (n.b - n.a) as usize;
            if n.flags & (ANGLE | PAREN) != 0 {
                return columns + if expression { 3 } else { 1 };
            }
        }
        columns + behind
    }

    /// `rewrite_path_segments`: `t` is the text in front of the first segment. `behind` are the columns behind the last one.
    fn segments(&mut self, mut t: Text, segs: &[Id], shape: Shape, expression: bool, behind: usize) -> R {
        let shape = shape.visual_indent(0);
        for (i, seg) in segs.iter().enumerate() {
            if i > 0 {
                t = self.buf.cat(&[P::T(t), P::S("::")]);
            }
            let (used, n) = (self.extra_offset(t, shape), self.ast.get(*seg));
            let name = Text::source(n.a, n.b);
            let has_list = n.flags & (ANGLE | PAREN) != 0;
            t = self.buf.cat(&[P::T(t), P::T(name)]);
            let room = shape.width.saturating_sub(usize::from(has_list));
            let is_wide = self.relaxed && !self.flat_mode && used + name.len() > room;
            if is_wide && !has_list && (behind > 0 || i + 1 < segs.len()) {
                // A path has a place for a break only in a list.
                continue;
            }
            // Another layout wins when there is one.
            let at = if is_wide {
                let cost = if has_list { LAST } else { 0 };
                t = self.clip_at(t, Shape { width: room, ..shape }, cost)?;
                shape.shrink_left(self.extra_offset(t, shape))?
            } else {
                shape.shrink_left(used)?.offset_left(name.len())?
            };
            if has_list {
                let list = if self.is_past(t, shape) {
                    // A list that is not wider than one indentation gains nothing from its own rows here.
                    let width = at.width.max(2 + self.cfg.tab);
                    self.segment_list(*seg, Shape { width, ..at }, expression)?
                } else {
                    let behind = self.columns_to_list(&segs[i + 1..], expression, behind);
                    self.with_room(at, behind, |e, at| e.segment_list(*seg, at, expression))?
                };
                t = self.buf.cat(&[P::T(t), P::T(list)]);
            }
        }
        // The rule of a segment needs room for its bytes.
        self.slack = self.slack.max(self.buf.extra_bytes(t));
        Some(t)
    }

    /// `rewrite_segment`: the arguments of a segment behind its name.
    fn segment_list(&mut self, id: Id, shape: Shape, expression: bool) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        let kids = ast.kids(id);
        let colons = expression || self.keeps_tokens();
        if n.flags & PAREN != 0 {
            // In an expression, a list without `::` is a call.
            let colons = if colons && n.flags & GLOBAL != 0 { "::" } else { "" };
            let lo = self.after_byte(n.b, b'(');
            if let [NONE, one] = kids
                && self.kind(*one) == K::Raw
                && self.ast.text(self.ast.get(*one).lo, self.ast.get(*one).hi) == b".."
            {
                return Some(self.buf.cat(&[P::S(colons), P::S("(..)")]));
            }
            let t = self.fn_type(kids[0], &kids[1..], lo, n.hi, shape.offset_left(colons.len())?)?;
            return Some(self.buf.cat(&[P::S(colons), P::T(t)]));
        }
        if kids.is_empty() && !self.keeps_tokens() {
            // Without the list, a comparison or a shift behind the type starts a list of arguments.
            let rest = self.ast.src[n.hi as usize..].trim_ascii_start();
            let keeps = !expression && rest.starts_with(b"<") && !rest.starts_with(b"<=");
            return Some(self.buf.cat(&[P::S(match n.flags & GLOBAL != 0 {
                _ if !keeps => "",
                true => "::<>",
                false => "<>",
            })]));
        }
        let colons = if expression || colons && n.flags & GLOBAL != 0 {
            "::"
        } else {
            ""
        };
        // rustfmt does not count the colons, and then gives up on the row.
        let uncounted = if self.counts_all { colons.len() } else { 0 };
        let shape = shape.saturating_sub_width(uncounted);
        let t = self.angles(Text::EMPTY, kids, self.after_byte(n.b, b'<'), n.hi, shape)?;
        Some(self.buf.cat(&[P::S(colons), P::T(t)]))
    }

    pub(crate) fn angles(&mut self, ident: Text, items: &[Id], lo: u32, hi: u32, shape: Shape) -> R {
        self.delimited(
            &Delimited {
                ident,
                items,
                what: What::Type,
                open: "<",
                close: ">",
                limit: self.cfg.max,
                lo,
                hi,
                force: None,
                term: ">",
            },
            shape,
        )
    }

    /// `format_function_type`. `lo` is the end of the open parenthesis, `hi` the end of the type.
    fn fn_type(&mut self, ret: Id, params: &[Id], lo: u32, hi: u32, shape: Shape) -> R {
        // As in rustfmt, the columns of ` -> ` stay free, also when no type follows.
        let room = shape.offset_left(4)?;
        let out = if ret == NONE {
            Text::EMPTY
        } else {
            let t = self.ty(ret, room)?;
            self.buf.cat(&[P::S(" -> "), P::T(t)])
        };
        let indent = Indent::new(shape.indent.block).deeper(self.cfg.tab);
        let at = Shape::indented(self.cfg.max, indent);
        let mut texts = Vec::with_capacity(params.len());
        for p in params {
            let t = self.fn_param(*p, if self.flat_mode { shape } else { at });
            if self.flat_mode && t.is_none() {
                return None;
            }
            texts.push(t);
        }
        if self.flat_mode && !params.is_empty() {
            let start = self.buf.out.len();
            self.buf.push(P::S("("));
            for (i, t) in texts.iter().enumerate() {
                if i > 0 {
                    self.buf.push(P::S(", "));
                }
                self.buf.push(P::T(t.unwrap_or(Text::EMPTY)));
            }
            let comma = self.params_comma(params) == Trailing::Always;
            self.buf.push(P::S(if comma { ",)" } else { ")" }));
            self.buf.push(P::T(out));
            return Some(self.buf.since(start));
        }
        let args = if params.is_empty() {
            let inner = self.ast.text(lo, self.after_byte(lo, b')') - 1).trim_ascii();
            let comment = self.buf.bytes(inner);
            if inner.starts_with(b"//") {
                if self.flat_mode {
                    return None;
                }
                let (row, end) = (P::N(indent), P::N(shape.indent.block_only()));
                self.buf.cat(&[P::S("("), row, P::T(comment), end, P::S(")")])
            } else {
                self.buf.cat(&[P::S("("), P::T(comment), P::S(")")])
            }
        } else {
            self.type_params(&texts, params, out, (lo, hi), at, shape)?
        };
        let fits = out.is_empty() || self.buf.last_width(args) + self.buf.first_width(out) <= shape.width;
        if fits || self.flat_mode {
            return Some(self.buf.cat(&[P::T(args), P::T(out)]));
        }
        Some(self.buf.cat(&[P::T(args), P::N(indent), P::T(out.skip(1))]))
    }

    /// The parameters of a function type in parentheses, in front of the return type `out`.
    fn type_params(&mut self, texts: &[R], params: &[Id], out: Text, span: (u32, u32), at: Shape, shape: Shape) -> R {
        let (lo, hi) = span;
        let ast = self.ast;
        let mut items: Vec<Item> = if self.ast.has_comment(lo, hi) {
            let spans: Vec<(u32, u32)> = params.iter().map(|f| (ast.lo(*f), ast.get(*f).hi)).collect();
            self.itemize(&spans, texts, lo, hi, ")", ",")
        } else {
            let mut items: Vec<Item> = texts.iter().map(|t| Item::new(*t)).collect();
            self.mark_blanks(&mut items, params);
            items
        };
        let tactic = if self.buf.is_multi(out) {
            Tactic::Vertical
        } else {
            self.tactic(
                &items,
                Wish::HorizontalVertical,
                2,
                shape.width.saturating_sub(2 + out.len()),
            )
        };
        if tactic != Tactic::Vertical {
            for i in &mut items {
                i.blank = false;
            }
        }
        let mut f = Format::new(at, tactic);
        f.trailing = self.params_comma(params);
        f.ends_with_newline = tactic == Tactic::Vertical;
        f.preserve_newline = true;
        let list = self.write_list(&items, &f)?;
        if tactic == Tactic::Horizontal {
            return Some(self.buf.cat(&[P::S("("), P::T(list), P::S(")")]));
        }
        let (row, end) = (P::N(at.indent), P::N(shape.indent.block_only()));
        Some(self.buf.cat(&[P::S("("), row, P::T(list), end, P::S(")")]))
    }

    fn fn_param(&mut self, id: Id, shape: Shape) -> R {
        if self.kind(id) == K::FnParam {
            self.param(id, shape)
        } else {
            self.ty(id, shape)
        }
    }

    /// A type.
    pub(crate) fn ty(&mut self, id: Id, shape: Shape) -> R {
        if self.kind(id) == K::Path {
            return self.path(id, shape, false);
        }
        self.layout(id, shape, Self::ty_rule)
    }

    /// An argument between `<` and `>`.
    pub(crate) fn generic_arg(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        match n.kind {
            K::ConstArg => self.expr(self.ast.kid(id, 0), shape),
            K::BindEq => {
                let [name, value] = [self.ast.kid(id, 0), self.ast.kid(id, 1)];
                let name = self.ty(name, shape)?;
                let front = self.buf.cat(&[P::T(name), P::S(self.cfg.equals)]);
                let at = Shape::legacy(shape.width.checked_sub(front.len())?, shape.indent.plus(front.len()));
                let t = self.generic_arg(value, at)?;
                Some(self.buf.cat(&[P::T(front), P::T(t)]))
            }
            K::BindBound => {
                let ast = self.ast;
                let kids = ast.kids(id);
                let name = self.ty(kids[0], shape)?;
                let front = self.buf.cat(&[P::T(name), P::S(": ")]);
                if kids.len() == 1 {
                    return Some(front);
                }
                let at = Shape::legacy(shape.width.checked_sub(front.len())?, shape.indent.plus(front.len()));
                let t = self.join_bounds(&kids[1..], at, true)?;
                Some(self.buf.cat(&[P::T(front), P::T(t)]))
            }
            _ => self.ty(id, shape),
        }
    }

    fn ty_rule(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        let kids = ast.kids(id);
        if self.flat_mode && n.kids.len > 0 && self.ast.has_comment(n.lo, n.hi) {
            return None;
        }
        match n.kind {
            K::Deep => self.too_deep(),
            K::Lifetime | K::TyNever | K::TyInfer => Some(self.source(id)),
            K::TyRef if self.ast.has_comment(n.lo, self.ast.get(kids[0]).lo) => self.commented_ref(id, shape),
            K::TyRef => {
                let start = self.buf.out.len();
                self.buf.push(P::S("&"));
                if n.a != n.b {
                    self.buf.push(P::R(n.a, n.b));
                    self.buf.push(P::S(" "));
                }
                self.buf.push(P::S(match (n.flags & PIN != 0, n.flags & MUT != 0) {
                    (false, false) => "",
                    (false, true) => "mut ",
                    (true, false) => "pin const ",
                    (true, true) => "pin mut ",
                }));
                let front = self.buf.since(start);
                let used = front.len();
                let t = self.ty(
                    kids[0],
                    Shape::legacy(shape.width.checked_sub(used)?, shape.indent.plus(used)),
                )?;
                Some(self.buf.cat(&[P::T(front), P::T(t)]))
            }
            K::TyPtr => {
                let op = if n.flags & MUT != 0 { "*mut " } else { "*const " };
                let t = self.ty(kids[0], shape.offset_left(op.len())?)?;
                Some(self.buf.cat(&[P::S(op), P::T(t)]))
            }
            K::TySlice => {
                let at = Shape::legacy(shape.width.checked_sub(4)?, shape.indent.plus(1));
                let slack = core::mem::replace(&mut self.slack, 0);
                let t = self.ty(kids[0], at)?;
                self.slack = slack.max(self.slack + 2);
                Some(self.buf.cat(&[P::S("["), P::T(t), P::S("]")]))
            }
            K::TyArray => self.pair(id, "[", "; ", "]", false, shape),
            K::TyTup => {
                let force = if self.keeps_tokens() {
                    Some(self.macro_trailing(n.lo + 1, n.hi - 1))
                } else {
                    (kids.len() == 1).then_some(Trailing::Always)
                };
                self.delimited(
                    &Delimited {
                        ident: Text::EMPTY,
                        items: kids,
                        what: What::Type,
                        open: "(",
                        close: ")",
                        limit: self.cfg.row(Row::Call),
                        lo: n.lo + 1,
                        hi: n.hi,
                        force,
                        term: ")",
                    },
                    shape,
                )
            }
            K::TyParen => {
                if !self.cfg.e24 {
                    let at = Shape::legacy(shape.width.checked_sub(2)?, shape.indent.plus(1));
                    let t = self.ty(kids[0], at)?;
                    return Some(self.buf.cat(&[P::S("("), P::T(t), P::S(")")]));
                }
                if let Some(t) = shape.sub_width(2).and_then(|s| self.ty(kids[0], s))
                    && !self.buf.is_multi(t)
                {
                    return Some(self.buf.cat(&[P::S("("), P::T(t), P::S(")")]));
                }
                if self.flat_mode {
                    return None;
                }
                let nested = shape.block_indent(self.cfg.tab).with_max_width(self.cfg.max);
                let t = self.ty(kids[0], nested)?;
                Some(
                    self.buf
                        .cat(&[P::S("("), P::N(nested.indent), P::T(t), P::N(shape.indent), P::S(")")]),
                )
            }
            K::TyDyn => {
                let t = self.join_bounds(kids, shape.offset_left(4)?, true)?;
                Some(self.buf.cat(&[P::S("dyn "), P::T(t)]))
            }
            K::TyImpl => {
                let t = self.join_bounds(kids, shape, !self.cfg.e24)?;
                Some(self.buf.cat(&[P::S("impl "), P::T(t)]))
            }
            K::TyBounds => self.join_bounds(kids, shape, true),
            K::TyFn => {
                let (binder, rest) = ast.binder_of(id);
                // An attribute in the binder and the name of the ABI can hold a parenthesis.
                let lo = binder.last().map_or(n.lo, |p| ast.get(*p).hi).max(n.b);
                let binder = self.binder(binder, shape)?;
                let start = self.buf.out.len();
                self.buf.push(P::T(binder));
                if n.flags & UNSAFE != 0 {
                    self.buf.push(P::S("unsafe "));
                }
                if n.flags & EXTERN != 0 {
                    self.abi((n.a, n.b));
                }
                self.buf.push(P::S("fn"));
                let front = self.buf.since(start);
                let lo = self.after_byte(lo, b'(');
                let t = self.fn_type(rest[0], &rest[1..], lo, n.hi, shape.offset_left(front.len())?)?;
                Some(self.buf.cat(&[P::T(front), P::T(t)]))
            }
            K::TyUnsafe => {
                let front = self.quantifier("unsafe<", &kids[1..], shape)?;
                let t = self.ty(kids[0], shape.offset_left(front.len())?)?;
                Some(self.buf.cat(&[P::T(front), P::T(t)]))
            }
            K::Mac => match self.mac(id, shape) {
                Some(t) => Some(t),
                None if self.flat_mode => None,
                None => Some(self.source(id)),
            },
            K::Path => self.path_rule(id, shape, false, 0),
            K::ConstArg | K::BindEq | K::BindBound => self.generic_arg(id, shape),
            _ => Some(self.source(id)),
        }
    }

    /// `&'a mut T` with a comment in front of the lifetime, a word or the type.
    fn commented_ref(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let ty = self.ast.kid(id, 0);
        let hi = self.ast.get(ty).lo;
        let mut words = Vec::new();
        if n.a != n.b {
            words.push((n.a, n.b));
        }
        words.extend(self.words_in(n.b.max(n.lo + 1), hi));
        let mut t = self.buf.cat(&[P::S("&")]);
        let mut end = n.lo + 1;
        for (i, (a, b)) in words.iter().enumerate() {
            let word = Text::source(*a, *b);
            t = if self.ast.has_comment(end, *a) {
                self.combine(t, word, end, *a, shape, true)?
            } else {
                self.buf
                    .cat(&[P::T(t), P::S(if i == 0 { "" } else { " " }), P::T(word)])
            };
            end = *b;
        }
        if self.ast.has_comment(end, hi) {
            let x = self.ty(ty, shape)?;
            return self.combine(t, x, end, hi, shape, true);
        }
        let t = self.buf.cat(&[P::T(t), P::S(if words.is_empty() { "" } else { " " })]);
        let used = self.buf.last_width(t);
        let x = self.ty(
            ty,
            Shape::legacy(shape.width.checked_sub(used)?, shape.indent.plus(used)),
        )?;
        Some(self.buf.cat(&[P::T(t), P::T(x)]))
    }

    /// `for<'a, 'b> `, or empty.
    pub(crate) fn binder(&mut self, params: &[Id], shape: Shape) -> R {
        if params.is_empty() {
            Some(Text::EMPTY)
        } else {
            self.quantifier("for<", params, shape)
        }
    }

    /// The parameters of a binder behind its word.
    pub(crate) fn quantifier(&mut self, word: &str, params: &[Id], shape: Shape) -> R {
        let mut texts = Vec::with_capacity(params.len());
        for p in params {
            texts.push(match self.kind(*p) {
                K::GenParam => self.gen_param(*p, shape)?,
                _ => self.source(*p),
            });
        }
        let start = self.buf.out.len();
        self.buf.push(P::S(word));
        for (i, t) in texts.iter().enumerate() {
            if i > 0 {
                self.buf.push(P::S(", "));
            }
            self.buf.push(P::T(*t));
        }
        self.buf.push(P::S("> "));
        Some(self.buf.since(start))
    }

    /// `for< /* a comment */> `. rustfmt removes the comment.
    fn empty_binder(&mut self, lo: u32, hi: u32) -> R {
        if self.flat_mode {
            return None;
        }
        let s = self.ast.text(lo, hi);
        let Some(open) = crate::lists::find_uncommented(s, b"<") else {
            return Some(Text::EMPTY);
        };
        let close = open + crate::lists::find_uncommented(&s[open..], b">")?;
        let comment = s[open + 1..close].trim_ascii();
        if comment.is_empty() {
            return Some(Text::EMPTY);
        }
        let line = crate::lists::ends_in_line_comment(comment);
        let comment = self.buf.bytes(comment);
        Some(
            self.buf
                .cat(&[P::S("for< "), P::T(comment), P::S(if line { "\n> " } else { "> " })]),
        )
    }

    /// The bounds of a predicate: the children of `node` from `first`.
    pub(crate) fn bound_rows(&mut self, node: Id, first: usize, shape: Shape) -> R {
        let ast = self.ast;
        self.join_bounds(&ast.kids(node)[first..], shape, true)
    }

    fn bound(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        let kids = ast.kids(id);
        match n.kind {
            K::Lifetime => Some(self.source(id)),
            K::BoundUse => {
                let ident = self.buf.cat(&[P::S("use")]);
                self.angles(ident, kids, self.after_byte(n.lo, b'<'), n.hi, shape)
            }
            K::Bound => {
                let binder = if kids.len() == 1 && self.ast.has_comment(n.lo, self.ast.get(kids[0]).lo) {
                    self.empty_binder(n.lo, self.ast.get(kids[0]).lo)?
                } else {
                    self.binder(&kids[1..], shape)?
                };
                let shape = shape.offset_left(binder.len())?;
                let modifiers = self.ast.text(n.a, n.b);
                let space = modifiers.last().is_some_and(|&b| b == b']' || b.is_ascii_alphabetic());
                let used = if modifiers == b"async" {
                    0
                } else {
                    modifiers.len() + usize::from(space)
                };
                let path = self.path(kids[0], shape.offset_left(used)?, false)?;
                let paren = n.flags & PAREN != 0;
                Some(self.buf.cat(&[
                    P::S(if paren { "(" } else { "" }),
                    P::T(binder),
                    P::R(n.a, n.b),
                    P::S(if space { " " } else { "" }),
                    P::T(path),
                    P::S(if paren { ")" } else { "" }),
                ]))
            }
            _ => self.ty(id, shape),
        }
    }

    /// `join_bounds`.
    fn join_bounds(&mut self, bounds: &[Id], shape: Shape, need_indent: bool) -> R {
        let t = self.join_rows(bounds, shape, false)?;
        if !self.buf.is_multi(t) && t.len() <= shape.width {
            return Some(t);
        }
        let retry = bounds.len() > 1 || self.cfg.e24 && self.has_parts(bounds[0]);
        if !retry {
            return Some(t);
        }
        if self.flat_mode {
            return None;
        }
        let at = if need_indent {
            shape.block_indent(self.cfg.tab).with_max_width(self.cfg.max)
        } else {
            shape
        };
        self.join_rows(bounds, at, true)
    }

    /// The same with comments around the `+`.
    fn commented_rows(&mut self, bounds: &[Id], texts: &[Text], at: Shape, rows: bool, in_order: bool) -> R {
        if self.flat_mode {
            return None;
        }
        let compressed = self.cfg.options.compressed_types;
        let mut out = texts[0];
        let mut extendable = false;
        for (i, t) in texts.iter().enumerate() {
            if i > 0 {
                let (lo, hi) = (self.ast.get(bounds[i - 1]).hi, self.ast.get(bounds[i]).lo);
                let plus = lo + pos(crate::lists::find_uncommented(self.ast.text(lo, hi), b"+")?);
                let before = self.ast.has_comment(lo, plus);
                let behind = self.ast.has_comment(plus + 1, hi);
                let gap = match (before || compressed, rows && (!extendable || !in_order)) {
                    (true, _) => P::S(""),
                    (false, true) => P::N(at.indent),
                    (false, false) => P::S(" "),
                };
                let next = if behind {
                    let joiner = self.buf.cat(&[gap, P::S("+")]);
                    self.combine(joiner, *t, plus + 1, hi, at, true)?
                } else {
                    self.buf
                        .cat(&[gap, P::S(if compressed { "+" } else { "+ " }), P::T(*t)])
                };
                out = if before {
                    self.combine(out, next, lo, plus, at, true)?
                } else {
                    self.buf.cat(&[P::T(out), P::T(next)])
                };
            }
            extendable = self.kind(bounds[i]) == K::Lifetime || last_line_extendable(self.buf.get(*t));
        }
        Some(out)
    }

    /// `is_item_with_multi_items_array`.
    fn has_parts(&self, id: Id) -> bool {
        match self.kind(id) {
            K::Bound => match self.ast.kids(self.ast.kid(id, 0)) {
                // The variable of a macro is a path without a segment.
                [] => false,
                [seg] => self.ast.get(*seg).flags & ANGLE != 0 && self.ast.get(*seg).kids.len > 1,
                _ => true,
            },
            K::BoundUse => self.ast.get(id).kids.len > 1,
            _ => false,
        }
    }

    fn join_rows(&mut self, bounds: &[Id], at: Shape, rows: bool) -> R {
        let life = |e: &Self, b: &Id| e.kind(*b) == K::Lifetime;
        let last_trait = bounds.iter().rposition(|b| !life(self, b));
        let first_life = bounds.iter().position(|b| life(self, b));
        let in_order = match (last_trait, first_life) {
            (Some(t), Some(l)) => t < l,
            _ => true,
        };
        let mut texts = Vec::with_capacity(bounds.len());
        for b in bounds {
            texts.push(self.bound(*b, at)?);
        }
        if let [one] = texts[..] {
            return Some(one);
        }
        let ends = (self.ast.get(bounds[0]).hi, self.ast.get(bounds[bounds.len() - 1]).lo);
        if self.ast.has_comment(ends.0, ends.1) {
            return self.commented_rows(bounds, &texts, at, rows, in_order);
        }
        let start = self.buf.out.len();
        let mut extendable = false;
        for (i, t) in texts.iter().enumerate() {
            if i > 0 {
                if self.cfg.options.compressed_types {
                    self.buf.push(P::S("+"));
                } else if rows && (!extendable || !in_order) {
                    self.buf.push(P::N(at.indent));
                    self.buf.push(P::S("+ "));
                } else {
                    self.buf.push(P::S(" + "));
                }
            }
            self.buf.push(P::T(*t));
            extendable = life(self, &bounds[i]) || last_line_extendable(self.buf.get(*t));
        }
        Some(self.buf.since(start))
    }
}
