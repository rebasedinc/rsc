//! Expressions without lists of rows: literals, prefixes, calls, struct literals, control flow, assignments.

use crate::blocks::row;
use crate::comments::code_rows;
use crate::items::{column, mark_groups};
use crate::lists::{Format, Item, Tactic, Trailing, Wish, ends_in_line_comment};
use crate::overflow::{Delimited, What};
use crate::shape::{INFINITE, Indent, Shape};
use crate::text::{P, Text, first_line, last_line, last_line_extendable, pos};
use crate::{ControlBrace, Engine, HexLiteralCase, R, Row, TrailingZero, strings};
use alloc::vec;
use alloc::vec::Vec;
use rsc_syntax::ast::{ASYNC, CONST, EXTERN, GEN, Id, K, MOVE, NONE, TRY, UNSAFE, USE};

/// The right side of `=` or `:`.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Rhs {
    Expr(Id),
    Type(Id),
    /// The bounds of a predicate: the node that holds them and the first bound in its children.
    Bounds(Id, usize),
    /// The bounds and the predicates of a trait alias.
    Alias(Id),
    /// `impl A + B` behind the `=` of an alias.
    Opaque(Id),
}

/// `RhsTactics`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Assign {
    Default,
    /// A right side without a layout can pass the line limit.
    Overflow,
    /// The right side goes to the next row when it does not fit, and keeps the width of this row.
    SameIndent,
}

/// A loop or an `if`.
#[derive(Clone, Copy)]
struct Flow {
    keyword: &'static str,
    /// The start of the keyword.
    lo: u32,
    label: Text,
    pat: Id,
    cond: Id,
    block: Id,
    other: Id,
    nested: bool,
    single: bool,
}

/// The operator of a range with a space in front of it and behind it, or without them.
pub(crate) fn range_operator(source: &[u8], before: bool, after: bool) -> &'static str {
    let all = match source {
        b".." => " .. ",
        b"..." => " ... ",
        _ => " ..= ",
    };
    let front = if before { all } else { all.trim_start() };
    if after { front } else { front.trim_end() }
}

impl<'a> Engine<'a> {
    pub(crate) fn source(&self, id: Id) -> Text {
        let n = self.ast.get(id);
        Text::source(n.lo, n.hi)
    }

    /// The source of a node with its outer attributes.
    pub(crate) fn source_full(&self, id: Id) -> Text {
        Text::source(self.ast.lo(id), self.ast.get(id).hi)
    }

    /// `filtered_str_fits`.
    pub(crate) fn fits(&self, t: Text, shape: Shape) -> bool {
        let s = self.buf.get(t);
        if !s.contains(&b'\n') && self.buf.columns(s) <= shape.width {
            return true;
        }
        let mut rows = code_rows(s, self.ast.quoted_marks);
        if rows.next().is_some_and(|first| self.buf.columns(first) > shape.width) {
            return false;
        }
        let mut last: &[u8] = &[];
        for row in rows {
            if self.buf.columns(row) > self.cfg.max {
                return false;
            }
            last = row;
        }
        self.buf.row_columns(last) <= shape.used_width() + shape.width
    }

    /// `wrap_str`.
    pub(crate) fn wrap(&mut self, t: Text, shape: Shape) -> R {
        if self.relaxed {
            self.clip(t, shape)
        } else {
            self.fits(t, shape).then_some(t)
        }
    }

    /// `format_expr` for a part of another expression.
    pub(crate) fn expr(&mut self, id: Id, shape: Shape) -> R {
        if self.ast.has_long_list {
            self.left_first(id, shape);
        }
        self.layout(id, shape, Self::expr_rule)
    }

    /// `format_expr` for a statement.
    pub(crate) fn expr_stmt(&mut self, id: Id, shape: Shape) -> R {
        match self.kind(id) {
            K::Ret | K::Break | K::Continue => {
                // The column of a semicolon stays free, also when there is none. A macro definition gets no semicolon.
                let semi = usize::from(self.cfg.options.trailing_semicolon && !self.definition);
                let shape = shape.sub_width(semi)?;
                let slack = core::mem::replace(&mut self.slack, 0);
                let t = self.expr(id, shape);
                let valued = self.ast.kids(id).iter().any(|k| *k != NONE);
                self.slack = slack.max(self.slack + if valued { semi } else { 0 });
                t
            }
            K::If | K::Block => self.with_adopted(id, shape, |e, id, shape| e.expr_full(id, shape, true)),
            _ => self.expr(id, shape),
        }
    }

    pub(crate) fn expr_rule(&mut self, id: Id, shape: Shape) -> R {
        self.expr_full(id, shape, false)
    }

    fn expr_full(&mut self, id: Id, shape: Shape, statement: bool) -> R {
        if self.skipped(id) {
            return if self.flat_mode {
                None
            } else {
                Some(self.source_full(id))
            };
        }
        let n = self.ast.get(id);
        let is_chain = matches!(n.kind, K::Field | K::TupleField | K::Await | K::Try | K::MethodCall);
        let outer = self.measured;
        self.measured |= is_chain || matches!(n.kind, K::Binary | K::Mac);
        let t = self.expr_kind(id, shape, statement);
        self.measured = outer;
        let mut t = t?;
        if n.kids.len > 0 && self.ast.has_comment(n.lo, n.hi) {
            if self.flat_mode {
                return None;
            }
            if !self.keeps_comments(n.lo, n.hi, t) {
                t = self.source(id);
            }
        }
        if !self.ast.has_outer_attr(id) {
            return Some(t);
        }
        if self.flat_mode {
            return None;
        }
        self.with_attrs(id, t, shape)
    }

    /// Put the outer attributes in front of a finished text.
    pub(crate) fn with_attrs(&mut self, id: Id, t: Text, shape: Shape) -> R {
        let (rows, end) = self.attrs_of(id, false, shape)?;
        self.combine(rows, t, end, self.ast.get(id).lo, shape, false)
    }

    fn expr_kind(&mut self, id: Id, shape: Shape, statement: bool) -> R {
        let n = self.ast.get(id);
        match n.kind {
            K::Deep => self.too_deep(),
            K::Lit => self.lit(id, shape),
            K::Path => self.path(id, shape, true),
            K::Unary => {
                let op = match self.ast.src[n.a as usize] {
                    b'!' => "!",
                    b'-' => "-",
                    _ => "*",
                };
                self.prefixed(op, self.ast.kid(id, 0), shape)
            }
            K::Ref => {
                let op = self.ast.text(n.a, n.b);
                let has = |w: &[u8]| op.windows(w.len()).any(|x| x == w);
                let op = match (has(b"raw"), has(b"pin"), has(b"mut")) {
                    (false, false, false) => "&",
                    (false, false, true) => "&mut ",
                    (false, true, false) => "&pin const ",
                    (false, true, true) => "&pin mut ",
                    (true, _, false) => "&raw const ",
                    (true, _, true) => "&raw mut ",
                };
                self.prefixed(op, self.ast.kid(id, 0), shape)
            }
            K::Binary => self.binary(id, shape),
            K::Assign | K::AssignOp => {
                let op = if n.kind == K::Assign { P::S("=") } else { P::R(n.a, n.b) };
                let op_len = (n.b - n.a) as usize;
                let lhs = self.expr(self.ast.kid(id, 0), shape.sub_width(op_len + 1)?)?;
                let lhs = self.buf.cat(&[P::T(lhs), P::S(" "), op]);
                self.assign_commented(lhs, self.ast.kid(id, 1), shape, n.b, true)
            }
            K::Cast => self.pair(id, "", " as ", "", true, shape),
            K::Repeat => self.pair(id, "[", "; ", "]", false, shape),
            K::Range => self.range(id, shape),
            K::Let => {
                let [pat, x] = [self.ast.kid(id, 0), self.ast.kid(id, 1)];
                let p = self.pat(pat, shape.offset_left(4)?)?;
                let lhs = self.buf.cat(&[P::S("let "), P::T(p), P::S(" =")]);
                let lo = self.after_byte(self.ast.get(pat).hi, b'=');
                self.assign_commented(lhs, x, shape, lo, false)
            }
            K::Field | K::TupleField | K::Await | K::Try | K::MethodCall => self.chain(id, shape),
            K::Paren => self.paren(id, shape),
            K::Call => {
                let from = self.ast.kid(id, 0);
                // `(f as T)(x)` calls no returned function.
                let is_cast = self.kind(from) == K::Paren && self.kind(self.ast.kid(from, 0)) == K::Cast;
                let returned = self.receiver != id && self.kind(from) != K::Path && !is_cast;
                let callee = self.callee(shape, |e, at| e.expr(from, at))?;
                if returned
                    && self.buf.is_multi(callee)
                    && let Some(t) = self.returned_call(callee, id, shape)
                {
                    return Some(t);
                }
                self.call(callee, id, 1, shape)
            }
            K::Index => self.index(id, shape),
            K::Tup => {
                let force = if self.keeps_tokens() {
                    Some(self.macro_trailing(n.lo + 1, n.hi - 1))
                } else if n.kids.len == 1 {
                    Some(Trailing::Always)
                } else {
                    None
                };
                self.list_expr(id, "(", ")", force, shape)
            }
            K::Array => {
                let force = self.keeps_tokens().then(|| self.macro_trailing(n.lo + 1, n.hi - 1));
                self.list_expr(id, "[", "]", force, shape)
            }
            K::Struct => self.struct_lit(id, shape),
            K::If | K::While | K::For | K::Loop => {
                let f = self.flow_of(id, !statement);
                self.flow(&f, shape)
            }
            K::Match => {
                if self.flat_mode {
                    return None;
                }
                self.match_expr(id, shape)
            }
            K::Block => self.block_expr(id, shape, statement),
            K::TryAs => {
                let [ty, block] = [self.ast.kid(id, 0), self.ast.kid(id, 1)];
                let t = self.ty(ty, shape.shrink_left("try bikeshed ".len())?.sub_width(2)?)?;
                let prefix = self.buf.cat(&[P::S("try bikeshed "), P::T(t), P::S(" ")]);
                self.keyword_block(block, prefix, prefix.len(), shape)
            }
            K::Closure => self.closure(id, shape),
            K::Ret => self.jump("return", id, shape),
            K::Yield => self.jump("yield", id, shape),
            K::Become => self.jump("become", id, shape),
            K::Break if n.a != n.b => {
                let x = self.ast.kid(id, 0);
                if x == NONE {
                    return Some(self.buf.cat(&[P::S("break "), P::R(n.a, n.b)]));
                }
                let t = self.expr(x, shape.offset_left(7 + (n.b - n.a) as usize)?)?;
                Some(self.buf.cat(&[P::S("break "), P::R(n.a, n.b), P::S(" "), P::T(t)]))
            }
            K::Break => self.jump("break", id, shape),
            K::Continue if n.a != n.b => Some(self.buf.cat(&[P::S("continue "), P::R(n.a, n.b)])),
            K::Continue => Some(self.buf.cat(&[P::S("continue")])),
            K::Mac => match self.wants(|e| e.mac(id, shape)) {
                (Some(t), _) => Some(t),
                (None, more) if more || self.flat_mode => None,
                (None, _) => {
                    let mut t = self.source(id);
                    if self.relaxed {
                        // A call that is only too deep here has a layout at the left margin.
                        let margin = Shape::indented(self.cfg.max, Indent::new(0));
                        if self.freely(|e| e.mac(id, margin)).is_some() {
                            return None;
                        }
                        t = self.clip_rows(t);
                    }
                    self.wrap(t, shape)
                }
            },
            K::Underscore => Some(self.source(id)),
            _ => Some(self.source(id)),
        }
    }

    fn lit(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let s = self.ast.text(n.lo, n.hi);
        let fills = s[0] == b'"' && self.cfg.options.format_strings && !(self.exact && strings::has_rows(s));
        let t = if fills && self.flat_mode {
            self.buf.bytes(&strings::joined(s))
        } else if fills {
            self.buf.bytes(&strings::fill(s, shape, self.cfg))
        } else {
            let changed = self.hex(s).or_else(|| Some(self.buf.bytes(&self.float(s)?)));
            changed.unwrap_or_else(|| self.source(id))
        };
        if self.flat_mode {
            return (!self.buf.is_multi(t)).then_some(t);
        }
        if self.relaxed {
            // No choice moves the other rows of a string.
            let t = self.clip_rows_to(t, self.cfg.max.min(shape.used_width() + shape.width));
            return self.clip(t, shape);
        }
        if s[0] == b'"' && self.cfg.e24 && !self.cfg.options.format_strings {
            // Every row but the last ends with a backslash: the string cannot change.
            let rows = s.split(|b| *b == b'\n').count();
            let mut rest = s.split(|b| *b == b'\n').take(rows - 1);
            if rest.all(|r| r.strip_suffix(b"\r").unwrap_or(r).ends_with(b"\\")) {
                return Some(t);
            }
        }
        if s[0] == b'r' && n.a == 2 {
            return Some(t);
        }
        self.wrap(t, shape)
    }

    /// `rewrite_int_lit`: `0x`, the digits in the case of the setting, and the suffix.
    fn hex(&mut self, literal: &[u8]) -> R {
        let case = self.cfg.options.hex_literal_case;
        let digits = literal
            .strip_prefix(b"0x")
            .filter(|_| case != HexLiteralCase::Preserve && !self.exact)?;
        let suffix = digits.iter().position(|b| !b.is_ascii_hexdigit() && *b != b'_');
        let mut text = literal.to_vec();
        let digits = &mut text[2..suffix.map_or(literal.len(), |at| at + 2)];
        if case == HexLiteralCase::Upper {
            digits.make_ascii_uppercase();
        } else {
            digits.make_ascii_lowercase();
        }
        Some(self.buf.bytes(&text))
    }

    /// `rewrite_float_lit`: the digits behind the point as `float_literal_trailing_zero` wants them. `1f64` is a float too.
    fn float(&self, literal: &[u8]) -> Option<Vec<u8>> {
        let style = self.cfg.options.float_literal_trailing_zero;
        let is_number = literal[0].is_ascii_digit() && !matches!(literal, [b'0', b'x' | b'o' | b'b', ..]);
        if style == TrailingZero::Preserve || self.exact || !is_number {
            return None;
        }
        let digits = |s: &[u8]| s.iter().take_while(|b| b.is_ascii_digit() || **b == b'_').count();
        let (whole, rest) = literal.split_at(digits(literal));
        let (fraction, rest) = match rest.strip_prefix(b".") {
            Some(rest) => rest.split_at(digits(rest)),
            None if matches!(rest, [b'e' | b'E' | b'f', ..]) => rest.split_at(0),
            None => return None,
        };
        let zero = fraction.iter().all(|b| matches!(b, b'0' | b'_'));
        let point = !zero || rest.is_empty() || style == TrailingZero::Always;
        let fraction: &[u8] = match fraction {
            _ if !point || zero && style == TrailingZero::Never => b"",
            b"" => b"0",
            _ => fraction,
        };
        let point: &[u8] = if point { b"." } else { b"" };
        Some([whole, point, fraction, rest].concat())
    }

    /// The text in front of an open parenthesis. A text that is too wide leaves room for the parenthesis.
    pub(crate) fn callee(&mut self, shape: Shape, mut f: impl FnMut(&mut Self, Shape) -> R) -> R {
        if !self.relaxed {
            // rustfmt does not count the parenthesis, and then gives up on the row.
            return f(self, shape.sub_width(self.counts_all.into())?);
        }
        if let Some(t) = self.strictly(|e| f(e, shape))
            && self.fits(t, shape)
        {
            return Some(t);
        }
        f(self, shape.sub_width(1)?)
    }

    /// `rewrite_unary_prefix`.
    pub(crate) fn prefixed(&mut self, op: &str, x: Id, shape: Shape) -> R {
        let t = self.expr(x, shape.offset_left(op.len())?)?;
        Some(self.buf.cat(&[P::S(op), P::T(t)]))
    }

    fn jump(&mut self, word: &'static str, id: Id, shape: Shape) -> R {
        let x = self.ast.kid(id, 0);
        if x == NONE {
            return Some(self.buf.cat(&[P::S(word)]));
        }
        let t = self.expr(x, shape.offset_left(word.len() + 1)?)?;
        Some(self.buf.cat(&[P::S(word), P::S(" "), P::T(t)]))
    }

    /// The trailing comma of a list in a macro: as in the source.
    pub(crate) fn macro_trailing(&self, lo: u32, hi: u32) -> Trailing {
        if self.comma_at_end(lo, hi) {
            Trailing::Always
        } else {
            Trailing::Never
        }
    }

    /// The arguments of a returned function behind the last row of its callee, when they fit there.
    /// rustfmt adds the column of that row twice, so it moves `()` and arguments that fit.
    fn returned_call(&mut self, callee: Text, id: Id, shape: Shape) -> R {
        let outer = core::mem::replace(&mut self.slack, 0);
        let mode = core::mem::replace(&mut self.flat_mode, true);
        let t = self.call(callee, id, 1, Shape::indented(INFINITE, Indent::new(0)));
        self.flat_mode = mode;
        let slack = core::mem::replace(&mut self.slack, outer);
        let columns = self.buf.last_width(t?).saturating_sub(shape.used_width());
        if columns + slack <= shape.width { t } else { None }
    }

    /// `rewrite_call`: the arguments start at child `first`.
    pub(crate) fn call(&mut self, callee: Text, id: Id, first: usize, shape: Shape) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        let force = self.keeps_tokens().then(|| self.macro_trailing(n.a + 1, n.b - 1));
        self.delimited(
            &Delimited {
                ident: callee,
                items: &ast.kids(id)[first..],
                what: What::Expr,
                open: "(",
                close: ")",
                limit: self.cfg.row(Row::Call),
                lo: n.a + 1,
                hi: n.b,
                force,
                term: ")",
            },
            shape,
        )
    }

    fn list_expr(
        &mut self,
        id: Id,
        open: &'static str,
        close: &'static str,
        force: Option<Trailing>,
        shape: Shape,
    ) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        self.delimited(
            &Delimited {
                ident: Text::EMPTY,
                items: ast.kids(id),
                what: What::Expr,
                open,
                close,
                limit: self.cfg.row(if open == "[" { Row::Array } else { Row::Call }),
                lo: n.lo + 1,
                hi: n.hi,
                force,
                term: close,
            },
            shape,
        )
    }

    /// The position behind the first `byte` in the source from `at` that is not in a comment.
    pub(crate) fn after_byte(&self, at: u32, byte: u8) -> u32 {
        let mut at = at;
        loop {
            let i = self.ast.comments.partition_point(|c| c.1 <= at);
            let next = self.ast.comments.get(i).copied();
            let stop = next.map_or_else(|| pos(self.ast.src.len()), |c| c.0.max(at));
            if let Some(n) = self.ast.text(at, stop).iter().position(|b| *b == byte) {
                return at + pos(n) + 1;
            }
            match next {
                Some(c) => at = c.1,
                None => return stop,
            }
        }
    }

    fn needs_space_before_range(&self, id: Id) -> bool {
        match self.kind(id) {
            K::Lit => self.float_ends_in_dot(id),
            K::Unary => self.needs_space_before_range(self.ast.kid(id, 0)),
            K::Binary => self.needs_space_before_range(self.ast.kid(id, 1)),
            _ => false,
        }
    }

    /// Is the node a number that ends with `.`?
    pub(crate) fn float_ends_in_dot(&self, id: Id) -> bool {
        let n = self.ast.get(id);
        let source = self.ast.text(n.lo, n.hi);
        n.kind == K::Lit && self.float(source).as_deref().unwrap_or(source).ends_with(b".")
    }

    fn range(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let [lhs, rhs] = [self.ast.kid(id, 0), self.ast.kid(id, 1)];
        let spaces = self.cfg.options.spaces_around_ranges;
        let before = lhs != NONE && (spaces || self.needs_space_before_range(lhs));
        let is_open = |id| self.kind(id) == K::Range && self.ast.kid(id, 0) == NONE;
        let after = rhs != NONE && (spaces || is_open(rhs));
        let op = range_operator(self.ast.text(n.a, n.b), before, after);
        match (lhs, rhs) {
            (NONE, NONE) => Some(self.buf.cat(&[P::S(op)])),
            (NONE, rhs) => self.prefixed(op, rhs, shape),
            (lhs, NONE) => {
                let t = self.expr(lhs, shape.sub_width(op.len())?)?;
                Some(self.buf.cat(&[P::T(t), P::S(op)]))
            }
            _ => self.pair(id, "", op, "", self.cfg.front, shape),
        }
    }

    /// `rewrite_paren`.
    pub(crate) fn paren(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        self.paren_around(self.ast.kid(id, 0), n.lo + 1, n.hi - 1, shape)
    }

    /// Parentheses around `inner`. The source between them is `lo..hi`.
    pub(crate) fn paren_around(&mut self, mut inner: Id, mut lo: u32, mut hi: u32, shape: Shape) -> R {
        let (pre, post) = loop {
            let n = self.ast.get(inner);
            let start = self.ast.lo(inner);
            let pre = self.missing_comment(lo, start, shape);
            let post = self.missing_comment(n.hi, hi, shape);
            if n.kind == K::Paren
                && !self.exact
                && self.cfg.options.remove_nested_parens
                && pre.is_empty()
                && post.is_empty()
                && !self.ast.has_outer_attr(inner)
            {
                (lo, hi) = (n.lo + 1, n.hi - 1);
                inner = self.ast.kid(inner, 0);
                continue;
            }
            break (pre, post);
        };
        if self.flat_mode && !(pre.is_empty() && post.is_empty()) {
            return None;
        }
        let t = self.expr(inner, shape.offset_left(1)?.sub_width(1)?)?;
        let line = |s: &[u8]| s.windows(2).any(|w| w == b"//");
        if !line(&pre) && !line(&post) {
            let pre = self.buf.bytes(&pre);
            let post = self.buf.bytes(&post);
            return Some(self.buf.cat(&[P::S("("), P::T(pre), P::T(t), P::T(post), P::S(")")]));
        }
        let nested = shape.indent.deeper(self.cfg.tab);
        let at = Shape::indented(self.cfg.max, nested);
        let pre = self.missing_comment(lo, self.ast.lo(inner), at);
        let post = self.missing_comment(self.ast.get(inner).hi, hi, at);
        let t = self.expr(inner, at)?;
        let mut out = vec![b'('];
        if !pre.is_empty() {
            row(&mut out, nested, self.cfg);
            out.extend_from_slice(&pre);
        }
        row(&mut out, nested, self.cfg);
        out.extend_from_slice(self.buf.get(t));
        if !post.is_empty() {
            row(&mut out, nested, self.cfg);
            out.extend_from_slice(&post);
        }
        row(&mut out, shape.indent, self.cfg);
        out.push(b')');
        Some(self.buf.bytes(&out))
    }

    fn index(&mut self, id: Id, shape: Shape) -> R {
        let [base, index] = [self.ast.kid(id, 0), self.ast.kid(id, 1)];
        let t = self.expr(base, shape)?;
        let offset = self.buf.last_width(t) + 1;
        let overhead = shape.rhs_overhead(self.cfg.max);
        let at = if self.buf.is_multi(t) {
            Shape::legacy(self.cfg.max, shape.indent)
                .offset_left(offset)
                .and_then(|s| s.sub_width(1 + overhead))
        } else {
            shape.offset_left(offset).and_then(|s| s.sub_width(1))
        };
        let same = at.and_then(|s| self.expr(index, s));
        if let Some(i) = same
            && !self.buf.is_multi(i)
        {
            return Some(self.buf.cat(&[P::T(t), P::S("["), P::T(i), P::S("]")]));
        }
        if self.flat_mode {
            return None;
        }
        let indent = shape.indent.deeper(self.cfg.tab);
        let at = Shape::indented(self.cfg.max, indent)
            .offset_left(1)?
            .sub_width(1 + overhead)?;
        let next = self.expr(index, at);
        match (same, next) {
            (_, Some(i)) if !self.buf.is_multi(i) || same.is_none() => {
                Some(self.buf.cat(&[P::T(t), P::N(indent), P::S("["), P::T(i), P::S("]")]))
            }
            (Some(i), _) => Some(self.buf.cat(&[P::T(t), P::S("["), P::T(i), P::S("]")])),
            _ => None,
        }
    }

    /// `struct_lit_shape`: the space of the fields on one row and on rows of their own.
    pub(crate) fn struct_shapes(&self, shape: Shape, prefix: usize, suffix: usize) -> (Option<Shape>, Shape) {
        let v = shape.block_indent(self.cfg.tab);
        let v = Shape {
            width: self.cfg.max.saturating_sub(v.indent.width()),
            ..v
        };
        let h = shape
            .width
            .checked_sub(prefix + suffix)
            .map(|w| Shape::legacy(w.min(self.cfg.row(Row::Record)), shape.indent));
        (h, v)
    }

    /// The value or pattern of a struct without a field. The brace is at `lo`.
    pub(crate) fn empty_record(&mut self, path: Text, lo: u32, hi: u32, shape: Shape) -> R {
        if !self.ast.has_comment(lo, hi) {
            return Some(self.buf.cat(&[P::T(path), P::S(" {}")]));
        }
        if self.flat_mode {
            return None;
        }
        let front = self.buf.cat(&[P::T(path), P::S(" {")]);
        Some(self.only_comments(front, (lo + 1, hi - 1), " ", "}", shape))
    }

    fn struct_lit(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        let kids = ast.kids(id);
        let path = self.path(kids[0], shape.sub_width(2)?, true)?;
        let fields = &kids[1..];
        match fields {
            [] => return self.empty_record(path, n.a, n.hi, shape),
            [one] if self.kind(*one) == K::FieldRest => {
                return Some(self.buf.cat(&[P::T(path), P::S(" { .. }")]));
            }
            _ => {}
        }
        let (h, v) = self.struct_shapes(shape, path.len() + 3, 2);
        let room = h.map_or(0, |s| s.width);
        let last = self.kind(fields[fields.len() - 1]);
        let has_base = matches!(last, K::FieldBase | K::FieldRest);
        let options = self.cfg.options;
        let trailing = if has_base || self.keeps_tokens() && !self.comma_at_end(n.a + 1, n.hi - 1) {
            Trailing::Never
        } else {
            self.cfg.trailing
        };
        let columns = self.columns(fields);
        if self.flat_mode {
            if self.ast.has_comment(n.a, n.hi) || !options.struct_lit_single_line || columns.iter().any(|c| c.1) {
                return None;
            }
            let mut texts = Vec::with_capacity(fields.len());
            for f in fields {
                texts.push(self.field_init(*f, v, 0)?);
            }
            // Rustfmt selects the rows with the columns that only a field on its own row has.
            let gaps = columns.iter().zip(fields).map(|((column, _), f)| {
                let name = self.ast.get(*f);
                column.saturating_sub(self.buf.width(Text::source(name.a, name.b)))
            });
            let gaps: usize = gaps.sum();
            let start = self.buf.out.len();
            self.buf.push(P::T(path));
            self.buf.push(P::S(" { "));
            let first = self.buf.out.len();
            for (i, t) in texts.iter().enumerate() {
                if i > 0 {
                    self.buf.push(P::S(", "));
                }
                self.buf.push(P::T(*t));
            }
            if trailing == Trailing::Always {
                self.buf.push(P::S(","));
            }
            if self.buf.out.len() - first + gaps > self.cfg.row(Row::Record) {
                return None;
            }
            self.buf.push(P::S(" }"));
            let t = self.buf.since(start);
            self.slack = self.slack.max(self.buf.extra_bytes(t) + gaps);
            return Some(t);
        }
        let mut texts = Vec::with_capacity(fields.len());
        for (i, f) in fields.iter().enumerate() {
            texts.push(self.freely(|e| e.field_init(*f, v, column(&columns, i))));
        }
        let mut items: Vec<Item> = if self.ast.has_comment(n.a, n.hi) {
            let spans: Vec<(u32, u32)> = fields.iter().map(|f| (ast.lo(*f), ast.get(*f).hi)).collect();
            self.itemize(&spans, &texts, n.a + 1, n.hi, "}", ",")
        } else {
            let mut items: Vec<Item> = texts.iter().map(|t| Item::new(*t)).collect();
            self.mark_blanks(&mut items, fields);
            items
        };
        let one = mark_groups(&mut items, &columns, room);
        let tactic = self.record_tactic(&items, h.map(|_| one));
        if tactic == Tactic::Horizontal && !columns.is_empty() {
            for (item, f) in items.iter_mut().zip(fields) {
                item.text = self.freely(|e| e.field_init(*f, v, 0));
            }
        }
        let at = match (tactic, h) {
            (Tactic::Horizontal, Some(h)) => h,
            _ => v,
        };
        let mut f = Format::new(at, tactic);
        f.trailing = trailing;
        f.ends_with_newline = tactic == Tactic::Vertical;
        f.preserve_newline = true;
        if tactic != Tactic::Vertical {
            for i in &mut items {
                i.blank = false;
            }
        }
        let list = self.write_list(&items, &f)?;
        if self.buf.is_multi(list) || list.len() > room || !options.struct_lit_single_line {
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

    /// `struct_lit_tactic`: the rows of the fields. `room` is the width of a single row.
    pub(crate) fn record_tactic(&self, items: &[Item], room: Option<usize>) -> Tactic {
        match room {
            Some(room) if self.cfg.options.struct_lit_single_line => {
                self.tactic(items, Wish::HorizontalVertical, 2, room)
            }
            _ => Tactic::Vertical,
        }
    }

    /// Mark the items in front of a blank row. Only for a list without comments.
    pub(crate) fn mark_blanks(&self, items: &mut [Item], ids: &[Id]) {
        for i in 1..ids.len() {
            let gap = self.ast.text(self.ast.get(ids[i - 1]).hi, self.ast.lo(ids[i]));
            items[i - 1].blank = gap.iter().filter(|b| **b == b'\n').count() > 1;
        }
    }

    /// `rewrite_field`. The value starts at least at the place that `column` gives to it.
    fn field_init(&mut self, id: Id, v: Shape, column: usize) -> R {
        let n = self.ast.get(id);
        match n.kind {
            K::FieldRest => return Some(self.buf.cat(&[P::S("..")])),
            K::FieldBase => {
                let t = self.expr(self.ast.kid(id, 0), v.offset_left(2)?)?;
                // `.. ..a` holds a range.
                let dots = if self.buf.get(t).starts_with(b".") { ".. " } else { ".." };
                return Some(self.buf.cat(&[P::S(dots), P::T(t)]));
            }
            _ => {}
        }
        let shape = v.sub_width(1)?;
        if self.ast.has_outer_attr(id) {
            if self.flat_mode {
                return None;
            }
            if self.skipped(id) {
                return Some(self.source_full(id));
            }
        }
        let x = self.ast.kid(id, 0);
        let name = Text::source(n.a, n.b);
        let mut t = name;
        if self.has_value(id) && self.ast.has_comment(n.b, self.ast.lo(x)) {
            let lhs = self.buf.cat(&[P::T(name), P::S(":")]);
            t = self.assign_commented(lhs, x, shape, self.after_byte(n.b, b':'), true)?;
        } else if self.has_value(id) {
            let gap = column.saturating_sub(self.buf.width(name));
            t = match self.expr(x, shape.offset_left(name.len() + self.cfg.colon.len() + gap)?) {
                // A closure with rows of parameters goes to the next row.
                Some(x) if !self.counts_all || !first_line(self.buf.get(x)).ends_with(b",") => {
                    self.buf.cat(&[P::T(name), P::S(self.colon(x)), P::Gap(gap), P::T(x)])
                }
                None if self.flat_mode => return None,
                _ => {
                    let indent = shape.indent.deeper(self.cfg.tab);
                    let x = self.expr(x, Shape::indented(self.cfg.max, indent))?;
                    self.buf.cat(&[P::T(name), P::S(":"), P::N(indent), P::T(x)])
                }
            };
        }
        if self.ast.has_outer_attr(id) {
            let (rows, _) = self.attrs_of(id, false, shape)?;
            t = self.buf.cat(&[P::T(rows), P::N(shape.indent), P::T(t)]);
        }
        Some(t)
    }

    /// Has a field of a record expression a value of its own? The project can want `x` for the field `x: x`. A fragment of
    /// a macro definition can stand for an integer, which needs the value.
    pub(crate) fn has_value(&self, field: Id) -> bool {
        let x = self.ast.kid(field, 0);
        if x == NONE {
            return false;
        }
        let (n, name) = (self.ast.get(x), self.ast.get(field));
        !(self.cfg.options.use_field_init_shorthand
            && n.kind == K::Path
            && self.ast.text(n.lo, n.hi) == self.ast.text(name.a, name.b)
            && self.ast.attrs(x).is_empty()
            && !self.keeps_tokens()
            && !self.is_opaque(x))
    }

    // Assignments.

    pub(crate) fn rhs(&mut self, rhs: Rhs, shape: Shape) -> R {
        match rhs {
            Rhs::Expr(id) => {
                let outer = core::mem::replace(&mut self.measured, true);
                let t = self.expr(id, shape);
                self.measured = outer;
                t
            }
            Rhs::Type(id) => self.ty(id, shape),
            Rhs::Bounds(id, first) => self.bound_rows(id, first, shape),
            Rhs::Alias(id) => self.alias_bounds(id, shape),
            Rhs::Opaque(id) => {
                let t = self.bound_rows(id, 0, shape.offset_left(5)?)?;
                Some(self.buf.cat(&[P::S("impl "), P::T(t)]))
            }
        }
    }

    /// `rewrite_assign_rhs_expr`: the text behind `lhs`, with the space or the row in front of it.
    pub(crate) fn assign_rhs(&mut self, lhs: Text, rhs: Rhs, shape: Shape, tactic: Assign) -> R {
        let mut last = self.buf.last_width(lhs);
        if self.buf.is_multi(lhs) {
            last = last.saturating_sub(shape.indent.width());
        }
        let orig = shape.offset_left(last + 1).unwrap_or(Shape {
            width: 0,
            offset: shape.offset + last + 1,
            ..shape
        });
        let same = self.least(|e| e.rhs(rhs, orig));
        if let Some((0, t)) = same {
            if t.is_empty() {
                return Some(t);
            }
            if !self.buf.is_multi(t) && self.buf.width(t) <= orig.width {
                return Some(self.buf.cat(&[P::S(" "), P::T(t)]));
            }
        }
        if self.flat_mode {
            return None;
        }
        // `choose_rhs`.
        let indent = orig.indent.deeper(self.cfg.tab);
        let new = if tactic == Assign::SameIndent {
            orig.with_max_width(self.cfg.max).sub_width(orig.indent.width())?
        } else {
            Shape::indented(self.cfg.max, indent).sub_width(orig.rhs_overhead(self.cfg.max))?
        };
        let next = self.least(|e| e.rhs(rhs, new));
        let (same, next) = match (same, next) {
            (Some((a, s)), Some((b, _))) if a < b => (Some(s), None),
            (Some((a, _)), Some((b, n))) if b < a => (None, Some(n)),
            (Some((a, s)), Some(_)) if a > 0 && !self.buf.is_multi(s) => (Some(s), None),
            _ => (same.map(|s| s.1), next.map(|n| n.1)),
        };
        match (same, next) {
            (Some(o), Some(n)) if !self.fits(n, new) => Some(self.buf.cat(&[P::S(" "), P::T(o)])),
            (Some(o), Some(n)) if tactic == Assign::SameIndent || self.prefer_next_line(o, n) => {
                Some(self.buf.cat(&[P::N(indent), P::T(n)]))
            }
            (None, Some(n)) => Some(self.buf.cat(&[P::N(indent), P::T(n)])),
            (None, None) if tactic == Assign::Overflow => {
                let wide = Shape {
                    width: INFINITE,
                    ..orig
                };
                let t = self.rhs(rhs, wide)?;
                Some(self.buf.cat(&[P::S(" "), P::T(t)]))
            }
            (None, None) => None,
            (Some(o), _) => Some(self.buf.cat(&[P::S(" "), P::T(o)])),
        }
    }

    pub(crate) fn prefer_next_line(&self, orig: Text, next: Text) -> bool {
        let (o, n) = (self.buf.get(orig), self.buf.get(next));
        if !n.contains(&b'\n') || self.buf.lines(orig) > self.buf.lines(next) + 1 {
            return true;
        }
        let (o, n) = (first_line(o), first_line(n));
        [b"(", b"{", b"["].iter().any(|c| o.ends_with(*c) && !n.ends_with(*c))
    }

    /// `rewrite_assign_rhs_with_comments` for an expression. `lo` is the end of the operator. rustfmt measures a value on
    /// its own row from the row of the operator. It keeps the source of a `lost` comment, so that value has its real room.
    pub(crate) fn assign_commented(&mut self, lhs: Text, x: Id, shape: Shape, lo: u32, lost: bool) -> R {
        let hi = self.ast.lo(x);
        if lo < hi && self.ast.has_comment(lo, hi) && !self.hangs(lo, hi) {
            if self.flat_mode {
                return None;
            }
            let shape = shape.block_left(self.cfg.tab)?;
            let beside = if lost && self.ast.text(lo, hi).contains(&b'\n') {
                None
            } else {
                let t = self.assign_rhs(lhs, Rhs::Expr(x), shape, Assign::Default)?;
                Some(t).filter(|t| !self.buf.get(*t).starts_with(b"\n"))
            };
            // Rustfmt writes the other rows of a value on its own row one level too deep.
            let t = match beside {
                Some(t) => t.skip(1),
                None => self.expr(x, shape)?,
            };
            return self.combine(lhs, t, lo, hi, shape, true);
        }
        let t = self.assign_rhs(lhs, Rhs::Expr(x), shape, Assign::Default)?;
        Some(self.buf.cat(&[P::T(lhs), P::T(t)]))
    }

    // Control flow.

    fn flow_of(&self, id: Id, single: bool) -> Flow {
        let n = self.ast.get(id);
        let kids = self.ast.kids(id);
        let mut f = Flow {
            keyword: "",
            lo: n.lo,
            label: Text::EMPTY,
            pat: NONE,
            cond: NONE,
            block: NONE,
            other: NONE,
            nested: false,
            single: false,
        };
        if n.kind != K::If && n.b != 0 {
            f.label = self.label(n.lo, n.b);
            f.lo = n.b;
        }
        let cond = |f: &mut Flow, x: Id| {
            f.cond = x;
            if self.kind(x) == K::Let && !self.ast.has_outer_attr(x) {
                f.pat = self.ast.kid(x, 0);
                f.cond = self.ast.kid(x, 1);
            }
        };
        match n.kind {
            K::If => {
                f.keyword = "if";
                cond(&mut f, kids[0]);
                f.block = kids[1];
                f.other = kids[2];
                f.single = single;
            }
            K::While => {
                f.keyword = "while";
                cond(&mut f, kids[0]);
                f.block = kids[1];
            }
            K::For => {
                f.keyword = if n.flags & EXTERN != 0 { "for await" } else { "for" };
                f.pat = kids[0];
                f.cond = kids[1];
                f.block = kids[2];
            }
            _ => {
                f.keyword = "loop";
                f.block = kids[0];
            }
        }
        f
    }

    /// The name of a label without its colon.
    pub(crate) fn label(&self, lo: u32, hi: u32) -> Text {
        let s = self.ast.text(lo, hi);
        let n = s
            .iter()
            .position(|b| *b == b':' || b.is_ascii_whitespace() || *b == b'/')
            .unwrap_or(s.len());
        Text::source(lo, lo + pos(n))
    }

    /// The keyword and its end in the source. `for await` can have a comment between its words.
    fn flow_word(&mut self, f: &Flow, shape: Shape) -> Option<(Text, u32)> {
        let word = f.keyword.as_bytes();
        let one = if f.keyword == "for await" { 3 } else { pos(word.len()) };
        let end = self.after_byte(f.lo, word[0]) + one - 1;
        let first = Text::source(end - one, end);
        if f.keyword != "for await" {
            return Some((first, end));
        }
        let next = self.after_byte(end, b'a') - 1;
        let t = self.combine(first, Text::source(next, next + 5), end, next, shape, true)?;
        Some((t, next + 5))
    }

    fn pat_expr(&mut self, f: &Flow, shape: Shape, offset: usize) -> R {
        let at = shape.offset_left(offset)?;
        if f.pat != NONE {
            let is_for = f.keyword.starts_with("for");
            let (matcher, connector) = if is_for { ("", " in") } else { ("let ", " =") };
            let p = self.pat(f.pat, at.offset_left(matcher.len())?.sub_width(connector.len())?)?;
            let lhs = self.buf.cat(&[P::S(matcher), P::T(p), P::S(connector)]);
            let end = self.ast.get(f.pat).hi;
            let lo = if is_for {
                self.after_byte(self.after_byte(end, b'i'), b'n')
            } else {
                self.after_byte(end, b'=')
            };
            return self.assign_commented(lhs, f.cond, at, lo, false);
        }
        let same = self.least(|e| e.expr(f.cond, at));
        if f.keyword == "if" || self.flat_mode || matches!(same, Some((0, _))) {
            return same.map(|s| s.1);
        }
        let nested = shape.block_indent(self.cfg.tab).with_max_width(self.cfg.max);
        match (same, self.least(|e| e.expr(f.cond, nested))) {
            (Some((a, t)), next) if next.is_none_or(|n| a <= n.0) => Some(t),
            (_, next) => Some(self.buf.cat(&[P::N(nested.indent), P::T(next?.1)])),
        }
    }

    fn single_line_if(&mut self, f: &Flow, cond: Text, width: usize) -> R {
        if f.other == NONE || self.kind(f.other) != K::Block || self.buf.is_multi(cond) {
            return None;
        }
        let other = self.ast.get(f.other);
        if other.flags != 0 || self.ast.has_comment(f.lo, other.lo) {
            return None;
        }
        let then = self.simple_block(f.block)?;
        let other = self.simple_block(f.other)?;
        let left = width.checked_sub(cond.len() + "if  {  } else {  }".len())?;
        let slack = core::mem::replace(&mut self.slack, 0);
        let a = self.stmt(then, Shape::legacy(left, Indent::new(0)), true)?;
        let left = left.checked_sub(a.len())?;
        let b = self.stmt(other, Shape::legacy(left, Indent::new(0)), true)?;
        if self.buf.is_multi(a) || self.buf.is_multi(b) {
            return None;
        }
        let t = self.buf.cat(&[
            P::S("if "),
            P::T(cond),
            P::S(" { "),
            P::T(a),
            P::S(" } else { "),
            P::T(b),
            P::S(" }"),
        ]);
        self.slack = slack.max(self.slack + self.buf.extra_bytes(t));
        (t.len() <= width).then_some(t)
    }

    /// The text from the label to the block, and the columns that it uses. 0 columns: the text is complete.
    fn flow_cond(&mut self, f: &Flow, shape: Shape, sep: Indent) -> Option<(Text, usize)> {
        let max = self.cfg.max;
        let fresh = Shape {
            width: if self.flat_mode {
                shape.width
            } else {
                max.saturating_sub(shape.used_width())
            },
            ..shape
        };
        let constr = if f.nested { fresh.offset_left(7)? } else { fresh };
        let label = if f.label.is_empty() { 0 } else { f.label.len() + 2 };
        let (word, kwd) = self.flow_word(f, shape)?;
        let word_width = self.buf.last_width(word);
        let offset = word_width + label + 1;
        let cond = if f.cond == NONE {
            Text::EMPTY
        } else {
            self.pat_expr(f, constr, offset)?
        };
        let own_row = self.cfg.options.control_brace_style == ControlBrace::AlwaysNextLine;
        let budget = max.saturating_sub(constr.used_width() + offset + if own_row { 0 } else { 2 });
        let s = self.buf.get(cond);
        let multi = s.contains(&b'\n');
        let row = last_line(s);
        let blanks = if multi {
            row.len() - row.trim_ascii_start().len()
        } else {
            0
        };
        let brace_row =
            own_row || (multi || s.len() > budget) && (!last_line_extendable(s) || blanks > shape.used_width());
        if f.single
            && let Some(t) = self.single_line_if(f, cond, shape.width)
            && t.len() <= self.cfg.row(Row::IfElse)
        {
            return Some((t, 0));
        }
        if self.flat_mode {
            return None;
        }
        let block = self.ast.get(f.block);
        let block_lo = block.lo;
        let (mut before, mut after) = (Vec::new(), Vec::new());
        if self.ast.has_comment(f.lo, block_lo) {
            let start = match (f.pat, f.cond) {
                (NONE, NONE) => block_lo,
                (NONE, c) => self.ast.lo(c),
                (p, _) if f.keyword.starts_with("for") => self.ast.get(p).lo,
                _ => self.after_byte(kwd, b'l') - 1,
            };
            before = self.around_comment(kwd, start, shape);
            if f.cond != NONE {
                after = self.around_comment(self.ast.get(f.cond).hi, block_lo, shape);
            }
        }
        let start = self.buf.out.len();
        if !f.label.is_empty() {
            self.buf.push(P::T(f.label));
            self.buf.push(P::S(": "));
        }
        self.buf.push(P::T(word));
        if before.is_empty() {
            if !cond.is_empty() && self.buf.get(cond)[0] != b'\n' {
                self.buf.push(P::S(" "));
            }
        } else {
            self.buf.out.extend_from_slice(&before);
        }
        self.buf.push(P::T(cond));
        if !after.is_empty() {
            self.buf.out.extend_from_slice(&after);
        } else if f.cond != NONE || before.is_empty() {
            self.buf.push(if brace_row { P::N(sep) } else { P::S(" ") });
        }
        let used = if multi {
            self.buf.last_width(cond)
        } else {
            label + word_width + cond.len() + 2
        };
        Some((self.buf.since(start), used))
    }

    /// `extract_comment`: a comment on its own rows, or empty.
    pub(crate) fn around_comment(&self, lo: u32, hi: u32, shape: Shape) -> Vec<u8> {
        let text = self.missing_comment(lo, hi, shape);
        if text.is_empty() {
            return text;
        }
        let mut out = Vec::with_capacity(text.len() + 2 * shape.indent.width() + 2);
        for part in [&text[..], &[]] {
            row(&mut out, shape.indent, self.cfg);
            out.extend_from_slice(part);
        }
        out
    }

    fn flow(&mut self, f: &Flow, shape: Shape) -> R {
        if self.flat_mode && !(f.single && f.other != NONE) {
            return None;
        }
        let (mut f, mut shape) = (*f, shape);
        let mut parts = Vec::with_capacity(4);
        // Each turn writes an `if` or an `else if`.
        loop {
            let (cond, used) = self.flow_cond(&f, shape, shape.indent)?;
            if used == 0 {
                return Some(cond);
            }
            let mut room = shape.width.saturating_sub(used);
            if f.other != NONE || f.nested {
                room = room.min(1);
            }
            let block = self.block_text(f.block, Shape { width: room, ..shape }, f.other != NONE)?;
            parts.extend([P::T(cond), P::T(block)]);
            if f.other == NONE {
                break;
            }
            let (lo, hi) = (self.ast.get(f.block).hi, self.ast.lo(f.other));
            let is_last = self.kind(f.other) != K::If;
            parts.push(P::T(self.else_kw(lo, hi, false, is_last, shape.indent)));
            shape = Shape::indented(self.cfg.max, shape.indent);
            if is_last {
                let at = Shape {
                    width: shape.width.min(1),
                    ..shape
                };
                parts.push(P::T(self.expr_stmt(f.other, at)?));
                break;
            }
            f = self.flow_of(f.other, false);
            f.nested = true;
        }
        Some(self.buf.cat(&parts))
    }

    /// `rewrite_else_kw_with_comments`. `is_last`: no `if` stands behind this `else`.
    pub(crate) fn else_kw(&mut self, lo: u32, hi: u32, new_row: bool, is_last: bool, indent: Indent) -> Text {
        let style = self.cfg.options.control_brace_style;
        let gap = |new_row| if new_row { P::N(indent) } else { P::S(" ") };
        let front = gap(new_row || style != ControlBrace::AlwaysSameLine);
        let back = gap(is_last && style == ControlBrace::AlwaysNextLine);
        if !self.ast.has_comment(lo, hi) {
            return self.buf.cat(&[front, P::S("else"), back]);
        }
        let shape = Shape::indented(self.cfg.max, indent);
        let end = self.after_byte(lo, b'e') + 3;
        let before = self.around_comment(lo, end - 4, shape);
        let after = self.around_comment(end, hi, shape);
        let start = self.buf.out.len();
        if before.is_empty() {
            self.buf.push(front);
        }
        self.buf.out.extend_from_slice(&before);
        self.buf.push(P::S("else"));
        if after.is_empty() {
            self.buf.push(back);
        }
        self.buf.out.extend_from_slice(&after);
        self.buf.since(start)
    }

    /// The helper `rewrite_cond` of rustfmt: the text in front of the block of a last argument.
    pub(crate) fn condition(&mut self, id: Id, shape: Shape) -> R {
        match self.kind(id) {
            K::Match => {
                let x = self.ast.kid(id, 0);
                self.expr(x, shape.offset_left(8)?)
            }
            K::If | K::While | K::For | K::Loop => {
                let f = self.flow_of(id, true);
                self.flow_cond(&f, shape, shape.indent.block_only()).map(|c| c.0)
            }
            _ => None,
        }
    }

    // Blocks as expressions.

    fn block_expr(&mut self, id: Id, shape: Shape, statement: bool) -> R {
        let n = self.ast.get(id);
        let flags = n.flags;
        if flags & CONST != 0 {
            if self.counts_all {
                return self.block_any(id, shape, "const ", true);
            }
            // rustfmt does not count the columns of the word.
            let t = self.block_any(id, shape, "", true)?;
            return Some(self.buf.cat(&[P::S("const "), P::T(t)]));
        }
        if flags & (ASYNC | GEN) != 0 {
            // rustfmt deletes `use`.
            let words = [(ASYNC, "async "), (GEN, "gen "), (MOVE, "move "), (USE, "use ")];
            let words = words.map(|(flag, word)| P::S(if flags & flag == 0 { "" } else { word }));
            let prefix = self.buf.cat(&words);
            return self.keyword_block(id, prefix, 6, shape);
        }
        if flags & TRY != 0 {
            let prefix = self.buf.cat(&[P::S("try ")]);
            return self.keyword_block(id, prefix, 9, shape);
        }
        if flags & UNSAFE == 0 {
            return self.block_any(id, shape, "", !statement);
        }
        if self.ast.has_comment(n.lo, n.a) {
            let prefix = self.buf.cat(&[P::S("unsafe ")]);
            return self.keyword_block(id, prefix, 9, shape);
        }
        self.block_any(id, shape, "unsafe ", true)
    }

    /// A block behind `prefix`. `less` is the width that rustfmt takes for the prefix.
    fn keyword_block(&mut self, id: Id, mut prefix: Text, less: usize, shape: Shape) -> R {
        let n = self.ast.get(id);
        if self.ast.has_comment(n.lo, n.a) {
            let end = self.words_in(n.lo, n.a).last().map_or(n.a, |word| word.1);
            let indent = shape.indent.plus(prefix.len());
            let comment = self.missing_comment(end, n.a, Shape { indent, ..shape });
            if !comment.is_empty() && !ends_in_line_comment(&comment) {
                let comment = self.buf.bytes(&comment);
                prefix = self.buf.cat(&[P::T(prefix), P::T(comment), P::S(" ")]);
            }
        }
        if let Some(at) = shape.offset_left(prefix.len())
            && let Some(t) = self.single_line_block(id, at, "")
        {
            return Some(self.buf.cat(&[P::T(prefix), P::T(t)]));
        }
        // A row of the block that is past the limit has no layout in rustfmt.
        let less = if self.counts_all { prefix.len() } else { less };
        let at = Shape::legacy(shape.width.saturating_sub(less), shape.indent);
        let t = self.block_any(id, at, "", true)?;
        Some(self.buf.cat(&[P::T(prefix), P::T(t)]))
    }

    /// `is_block_expr`: does the text of an expression end with the row of a block?
    pub(crate) fn is_block_like(&self, mut id: Id, t: Text) -> bool {
        loop {
            id = match self.kind(id) {
                K::Paren | K::Unary | K::Try | K::Closure => self.ast.kid(id, 0),
                K::Binary | K::Index => self.ast.kid(id, 1),
                _ => break,
            };
        }
        match self.kind(id) {
            K::Mac
            | K::Call
            | K::MethodCall
            | K::Array
            | K::Struct
            | K::While
            | K::If
            | K::Block
            | K::Loop
            | K::For
            | K::Match => self.buf.is_multi(t),
            K::Lit => self.buf.is_multi(t) && self.buf.trimmed_last_width(t) <= self.cfg.tab,
            _ => false,
        }
    }
}
