//! Closures.

use crate::lists::{Format, Item, Tactic, Wish, ends_in_line_comment};
use crate::shape::Shape;
use crate::text::{P, Text};
use crate::{Engine, R};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use rsc_syntax::ast::{ASYNC, CONST, GEN, GLOBAL, Id, K, MOVE, NONE, POSTFIX, SEMI, STATIC, UNSAFE, USE};

impl<'a> Engine<'a> {
    fn closure_words(&self, id: Id) -> String {
        let flags = self.ast.get(id).flags;
        let mut words = String::new();
        for (flag, word) in [
            (CONST, "const "),
            (STATIC, "static "),
            (ASYNC, "async "),
            (GEN, "gen "),
            (MOVE, "move "),
            (USE, "use "),
        ] {
            if flags & flag != 0 {
                words.push_str(word);
            }
        }
        words
    }

    /// `rewrite_closure_fn_decl`: the text up to the body, and the columns in front of the body.
    fn closure_decl(&mut self, id: Id, body: Id, shape: Shape) -> Option<(Text, usize)> {
        let n = self.ast.get(id);
        let ast = self.ast;
        let (binder, kids) = ast.binder_of(id);
        let (ret, params) = (kids[1], &kids[2..]);
        let words = self.closure_words(id);
        // `for<>` tells that no lifetime is inferred, so it stays without parameters.
        let binder = if n.flags & GLOBAL == 0 {
            Text::EMPTY
        } else {
            self.quantifier("for<", binder, shape)?
        };
        let nested = shape.shrink_left(binder.len() + words.len())?.sub_width(4)?;
        let at = nested.offset_left(1)?.visual_indent(0);
        let ret = if ret == NONE {
            Text::EMPTY
        } else {
            let t = self.ty(ret, at.offset_left(3)?)?;
            self.buf.cat(&[P::S("-> "), P::T(t)])
        };
        let mut texts = Vec::with_capacity(params.len());
        for p in params {
            let t = self.or_one_row(at, |e, at| e.param(*p, at));
            if self.flat_mode && t.is_none() {
                return None;
            }
            texts.push(t);
        }
        let end = self.ast.lo(body);
        let comments = self.ast.has_comment(n.a, end);
        let list = if self.flat_mode {
            if comments {
                return None;
            }
            let start = self.buf.out.len();
            for (i, t) in texts.iter().enumerate() {
                if i > 0 {
                    self.buf.push(P::S(", "));
                }
                self.buf.push(P::T((*t)?));
            }
            self.buf.since(start)
        } else {
            let items: Vec<Item> = if comments {
                let spans: Vec<(u32, u32)> = params.iter().map(|p| (ast.lo(*p), ast.get(*p).hi)).collect();
                self.itemize(&spans, &texts, n.a + 1, end, "|", ",")
            } else {
                let mut items: Vec<Item> = texts.iter().map(|t| Item::new(*t)).collect();
                self.mark_blanks(&mut items, params);
                items
            };
            let room = nested.width.saturating_sub(ret.len() + 1);
            let tactic = self.tactic(&items, Wish::HorizontalVertical, 2, room);
            let at = if tactic == Tactic::Horizontal {
                at.sub_width(ret.len() + 1)?
            } else {
                at
            };
            let mut f = Format::new(at, tactic);
            f.preserve_newline = true;
            self.write_list(&items, &f)?
        };
        let line = comments && ends_in_line_comment(self.buf.get(list));
        let close = if line { P::N(shape.start()) } else { P::S("") };
        let mut parts = vec![P::T(binder), P::S(&words), P::S("|"), P::T(list), close, P::S("|")];
        if !ret.is_empty() {
            // A vertical list of one parameter still occupies one row.
            let sep = if !line && self.buf.is_multi(list) {
                P::N(nested.indent.plus(1))
            } else if self.counts_all
                && !self.flat_mode
                && !line
                && !self.buf.is_multi(ret)
                && self.buf.width(list) + ret.len() + 1 > nested.width
            {
                P::N(shape.indent.deeper(self.cfg.tab))
            } else {
                P::S(" ")
            };
            parts.push(sep);
            parts.push(P::T(ret));
        }
        let t = self.buf.cat(&parts);
        let extra = self.buf.last_width(t) + 1;
        Some((t, extra))
    }

    /// `is_block_closure_forced`.
    fn is_forced(&self, id: Id) -> bool {
        if self.keeps_tokens() {
            return false;
        }
        match self.kind(self.operand(id)) {
            K::If | K::While | K::For => true,
            K::Loop => self.cfg.e24,
            _ => false,
        }
    }

    fn is_plain_block(&self, id: Id) -> bool {
        let n = self.ast.get(id);
        n.kind == K::Block && n.flags == 0
    }

    /// `get_inner_expr`: the expression inside blocks that a closure does not need.
    fn inner_expr(&self, id: Id, multi: bool) -> Id {
        let n = self.ast.get(id);
        if !self.is_plain_block(id) || n.b != 0 || n.kids.len > 1 || multi || self.ast.has_comment(n.lo, n.hi) {
            return id;
        }
        // rustfmt deletes an attribute of the block.
        if !self.ast.attrs(id).is_empty() {
            return id;
        }
        let Some(&st) = self.ast.kids(id).first() else {
            return id;
        };
        let s = self.ast.get(st);
        if s.kind != K::StExpr || s.flags & SEMI != 0 {
            return id;
        }
        let x = self.ast.kid(st, 0);
        if !self.ast.attrs(x).is_empty() || self.is_opaque(x) {
            return id;
        }
        self.inner_expr(x, multi)
    }

    /// `rewrite_closure`.
    pub(crate) fn closure(&mut self, id: Id, shape: Shape) -> R {
        let body = self.ast.kid(id, 0);
        let ret = self.ast.kid(id, 1);
        let (decl, extra) = self.closure_decl(id, body, shape)?;
        self.slack = self.slack.max(4);
        let at = if self.counts_all && self.buf.is_multi(decl) {
            // rustfmt takes the column of the last row from the width of the first.
            Shape {
                width: (shape.used_width() + shape.width).checked_sub(extra)?,
                ..shape
            }
        } else {
            shape.offset_left(extra)?
        };
        let n = self.ast.get(body);
        // `async {}`, `const {}` and `try {}` are other expressions in rustc.
        let is_block = n.kind == K::Block && n.flags & !UNSAFE == 0 && !self.ast.has_outer_attr(body);
        // An `unsafe` block with a comment in front of it goes into new braces.
        let is_block = is_block && !(n.flags == UNSAFE && self.adopted.contains_key(&body));
        if !is_block {
            if self.flat_mode {
                if self.is_forced(body) {
                    return None;
                }
                return self.closure_expr(body, decl, at);
            }
            let t = self
                .closure_expr(body, decl, at)
                .or_else(|| self.closure_with_block(body, decl, at));
            if t.is_some() || !self.relaxed {
                return t;
            }
            // A body that cannot have braces takes several rows.
            let t = self.expr(body, at)?;
            return Some(self.buf.cat(&[P::T(decl), P::S(" "), P::T(t)]));
        }
        if n.kids.len == 0 && !self.ast.has_comment(n.lo, n.hi) {
            let t = self.expr(body, shape)?;
            return Some(self.buf.cat(&[P::T(decl), P::S(" "), P::T(t)]));
        }
        if ret == NONE && !self.keeps_tokens() && !self.adopted.contains_key(&body) {
            let inner = self.inner_expr(body, self.buf.is_multi(decl));
            let forced = self.is_forced(inner);
            if self.flat_mode && forced {
                return None;
            }
            let t = if forced {
                self.closure_with_block(inner, decl, shape)
            } else {
                self.closure_expr(inner, decl, at)
            };
            if t.is_some() || self.flat_mode {
                return t;
            }
        }
        let t = self.expr(body, at)?;
        Some(self.buf.cat(&[P::T(decl), P::S(" "), P::T(t)]))
    }

    fn may_use_rows(&self, id: Id) -> bool {
        matches!(self.kind(self.operand(id)), K::Match | K::Block | K::Loop | K::Struct)
    }

    /// `rewrite_closure_expr`.
    fn closure_expr(&mut self, id: Id, decl: Text, shape: Shape) -> R {
        // A comment in front of the body goes into the braces.
        let bare = !self.adopted.contains_key(&id);
        let may_use_rows = bare && !self.cfg.options.force_multiline_blocks && self.may_use_rows(id);
        let t = if may_use_rows {
            self.unmeasured(|e| e.expr(id, shape))?
        } else {
            self.expr(id, shape)?
        };
        if self.buf.is_multi(t) && !self.keeps_tokens() && !may_use_rows {
            return None;
        }
        Some(self.buf.cat(&[P::T(decl), P::S(" "), P::T(t)]))
    }

    fn left_most(&self, mut id: Id) -> Id {
        loop {
            match self.kind(id) {
                K::Call
                | K::Binary
                | K::Cast
                | K::Assign
                | K::AssignOp
                | K::Field
                | K::TupleField
                | K::Index
                | K::Try => {}
                K::Range if self.ast.kid(id, 0) != NONE => {}
                K::Match if self.ast.get(id).flags & POSTFIX != 0 => {}
                _ => return id,
            }
            id = self.ast.kid(id, 0);
        }
    }

    /// `expr_requires_semi_to_be_stmt`, negated.
    fn ends_statement(&self, id: Id) -> bool {
        let n = self.ast.get(id);
        match n.kind {
            K::If | K::Match | K::While | K::Loop | K::For | K::TryAs => true,
            K::Block => n.flags & (ASYNC | GEN) == 0,
            K::Mac => self.ast.src[n.a as usize] == b'{',
            _ => false,
        }
    }

    /// Does a statement end inside this expression? `{ f }(x)` is one call behind `||`, and two statements in a block.
    pub(crate) fn splits(&self, mut id: Id) -> bool {
        loop {
            let dot = match self.kind(id) {
                K::MethodCall | K::Field | K::TupleField | K::Await | K::Try | K::Ref | K::Unary => true,
                K::Call | K::Index | K::Binary | K::Cast | K::Assign | K::AssignOp => false,
                K::Range if self.ast.kid(id, 0) != NONE => false,
                _ => return false,
            };
            id = self.ast.kid(id, 0);
            if self.ends_statement(id) {
                return !dot;
            }
        }
    }

    /// `rewrite_closure_with_block`: the body in new braces.
    fn closure_with_block(&mut self, body: Id, decl: Text, shape: Shape) -> R {
        let veto = matches!(
            self.kind(body),
            K::Call
                | K::Binary
                | K::Cast
                | K::Assign
                | K::AssignOp
                | K::Field
                | K::TupleField
                | K::Index
                | K::Range
                | K::Try
        );
        // Such a body cannot start with an expression that ends a statement by its own brace.
        if veto && self.ends_statement(self.left_most(body)) || self.splits(body) {
            return None;
        }
        let t = self.new_block(body, shape)?;
        Some(self.buf.cat(&[P::T(decl), P::S(" "), P::T(t)]))
    }

    /// `rewrite_last_closure`: a closure as the last argument.
    pub(crate) fn last_closure(&mut self, id: Id, shape: Shape) -> R {
        let ret = self.ast.kid(id, 1);
        let mut body = self.ast.kid(id, 0);
        if self.is_plain_block(body)
            && self.ast.get(body).b == 0
            && !self.keeps_tokens()
            && let Some(x) = self.simple_block(body)
            && !self.is_opaque(self.ast.kid(x, 0))
        {
            body = self.ast.kid(x, 0);
        }
        let (decl, extra) = self.closure_decl(id, body, shape)?;
        if self.buf.is_multi(decl) {
            return None;
        }
        let at = shape.offset_left(extra)?;
        if self.is_forced(body) {
            let t = self.closure_with_block(body, decl, at)?;
            if ret == NONE
                && self.buf.lines(t) <= 7
                && let Some(one) = self.closure_expr(body, decl, shape)
                && !self.buf.is_multi(one)
            {
                return Some(one);
            }
            return Some(t);
        }
        if self
            .condition(body, at)
            .is_some_and(|c| self.buf.is_multi(c) || c.len() > at.width)
        {
            return self.closure_with_block(body, decl, at);
        }
        self.expr(id, shape)
    }
}
