//! Operators with two sides.

use crate::comments::Notes;
use crate::expr::Rhs;
use crate::lists::ends_in_line_comment;
use crate::shape::{INFINITE, Shape};
use crate::text::P;
use crate::{Engine, R};
use alloc::vec::Vec;
use rsc_syntax::ast::{GLOBAL, Id, K, NONE, SHORT_LIST};

/// The operator with a space on each side.
fn spaced(op: &[u8]) -> &'static str {
    match op {
        b"+" => " + ",
        b"-" => " - ",
        b"*" => " * ",
        b"/" => " / ",
        b"%" => " % ",
        b"&&" => " && ",
        b"||" => " || ",
        b"^" => " ^ ",
        b"&" => " & ",
        b"|" => " | ",
        b"<<" => " << ",
        b">>" => " >> ",
        b"==" => " == ",
        b"<" => " < ",
        b"<=" => " <= ",
        b"!=" => " != ",
        b">=" => " >= ",
        _ => " > ",
    }
}

impl<'a> Engine<'a> {
    fn op(&self, id: Id) -> &'static str {
        let n = self.ast.get(id);
        spaced(self.ast.text(n.a, n.b))
    }

    /// The operands of a run of one operator.
    fn operands(&self, id: Id) -> Vec<Id> {
        let op = self.op(id);
        let mut list = Vec::with_capacity(4);
        let mut node = id;
        while self.kind(node) == K::Binary && self.op(node) == op {
            list.push(self.ast.kid(node, 1));
            node = self.ast.kid(node, 0);
        }
        list.push(node);
        list.reverse();
        list
    }

    fn is_name_or_bool(&self, mut id: Id) -> bool {
        while matches!(self.kind(id), K::Unary | K::Ref | K::Paren | K::Try) {
            id = self.ast.kid(id, 0);
        }
        let n = self.ast.get(id);
        match n.kind {
            K::Path => n.a == NONE && n.kids.len == 1 && n.flags & GLOBAL == 0,
            K::Lit => matches!(self.ast.text(n.lo, n.hi), b"true" | b"false"),
            _ => false,
        }
    }

    /// The left side that the rule of an expression asks for, and its shape. True for the receiver of a chain.
    fn left_side(&self, mut id: Id, shape: Shape) -> Option<(Id, Shape, bool)> {
        match self.kind(id) {
            K::Binary => {
                let op = self.op(id);
                while self.kind(id) == K::Binary && self.op(id) == op {
                    id = self.ast.kid(id, 0);
                }
                Some((id, shape, false))
            }
            K::Cast => Some((self.ast.kid(id, 0), self.left_shape(shape, 0), false)),
            K::Call if self.relaxed => Some((self.ast.kid(id, 0), shape.sub_width(1)?, false)),
            K::Call | K::Index => Some((self.ast.kid(id, 0), shape, false)),
            K::Field | K::TupleField | K::Await | K::Try | K::MethodCall => {
                let (mut tries, mut has_link) = (0, false);
                loop {
                    match self.kind(id) {
                        K::Try => tries += 1,
                        K::Field | K::TupleField | K::Await | K::MethodCall => (tries, has_link) = (0, true),
                        _ => return Some((id, shape.sub_width(tries)?, has_link)),
                    }
                    id = self.ast.kid(id, 0);
                }
            }
            _ => None,
        }
    }

    /// Each rule of a list of operators, calls or fields asks for the layout of its left side. This starts with the
    /// innermost part of a long list, so the tables answer the rules.
    pub(crate) fn left_first(&mut self, id: Id, shape: Shape) {
        let mut list = Vec::new();
        let mut next = Some((id, shape, false));
        while let Some(part) = next.filter(|(id, shape, _)| !self.is_known(*id, *shape)) {
            list.push(part);
            next = self.left_side(part.0, part.1);
        }
        if list.len() <= SHORT_LIST {
            return;
        }
        let state = (self.receiver, self.need, self.slack);
        // The caller asks for the first one.
        for (id, shape, is_receiver) in list.drain(1..).rev() {
            if is_receiver {
                self.receiver = id;
            }
            self.layout(id, shape, Self::expr_rule);
        }
        (self.receiver, self.need, self.slack) = state;
    }

    pub(crate) fn binary(&mut self, id: Id, shape: Shape) -> R {
        let op = self.op(id);
        let list = self.operands(id);
        let lets = list.iter().any(|x| self.kind(*x) == K::Let);
        let one_row = !lets || list.len() == 2 && self.is_name_or_bool(list[0]) && self.kind(list[1]) == K::Let;
        if self.flat_mode {
            if !one_row {
                return None;
            }
            let mut texts = Vec::with_capacity(list.len());
            for x in &list {
                texts.push(self.expr(*x, shape)?);
            }
            let start = self.buf.out.len();
            for (i, t) in texts.iter().enumerate() {
                if i > 0 {
                    self.buf.push(P::S(op));
                }
                self.buf.push(P::T(*t));
            }
            let t = self.buf.since(start);
            // The byte check of `pairs_one_row`.
            let bytes: usize = texts[..list.len() - 2].iter().map(|t| t.len() + op.len()).sum();
            self.slack = self.slack.max(bytes.saturating_sub(self.buf.width(t)));
            return Some(t);
        }
        let (t, more) = self.wants(|e| e.operand_rows(&list, op, one_row, shape));
        // The rule for two operands asks for the layout of the others. rustfmt tries that also for a long list.
        if t.is_some() || more || list.len() > SHORT_LIST {
            return t;
        }
        self.pair(id, "", op, "", self.cfg.front, shape)
    }

    /// `rewrite_all_pairs`: all operands on one row, or each on its own row.
    fn operand_rows(&mut self, list: &[Id], op: &'static str, one_row: bool, shape: Shape) -> R {
        let nested = shape
            .block_indent(self.cfg.tab)
            .with_max_width(self.cfg.max)
            .sub_width(shape.rhs_overhead(self.cfg.max));
        let notes = self.notes(list, op.as_bytes()[1], shape.block_indent(self.cfg.tab).indent);
        let mut parts: Vec<(R, Notes)> = Vec::with_capacity(list.len());
        for (i, x) in list.iter().enumerate() {
            let note = notes.get(i).copied().unwrap_or_default();
            let at = if i == 0 {
                Some(shape)
            } else if self.cfg.front {
                nested.and_then(|s| s.offset_left(op.len() - 1))
            } else {
                nested.and_then(|s| s.sub_width(op.len() - 1))
            };
            let at = at.and_then(|s| s.offset_left(self.buf.width(note.after)));
            parts.push((at.and_then(|s| self.expr(*x, s)), note));
        }
        if one_row
            && !notes.iter().any(|n| n.breaks)
            && let Some(t) = self.pairs_one_row(list[list.len() - 1], &parts, op, shape)
        {
            return Some(t);
        }
        self.pairs_rows(list, &parts, op, shape, nested?)
    }

    fn pairs_one_row(&mut self, last: Id, parts: &[(R, Notes)], op: &'static str, shape: Shape) -> R {
        // rustfmt compares the bytes in front of each part with the width.
        let mut len = 0;
        let mut columns = 0;
        for gap in parts.windows(2) {
            let (t, note) = (gap[0].0?, gap[1].1);
            if self.buf.is_multi(t) || len > shape.width {
                return None;
            }
            let joint = self.buf.width(note.before) + op.len() + self.buf.width(note.after);
            len += t.len() + joint;
            columns += self.buf.width(t) + joint;
        }
        let last = self.expr(last, shape.block().offset_left(columns)?)?;
        if columns + self.buf.first_width(last) > shape.width {
            return None;
        }
        let first = self.buf.get(last).first().copied();
        if self.buf.is_multi(last) && first != Some(b'{') && (first == Some(b'(') || len > self.cfg.tab) {
            return None;
        }
        let start = self.buf.out.len();
        for gap in parts.windows(2) {
            let (t, note) = (gap[0].0?, gap[1].1);
            for part in [P::T(t), P::T(note.before), P::S(op), P::T(note.after)] {
                self.buf.push(part);
            }
        }
        self.buf.push(P::T(last));
        let t = self.buf.since(start);
        self.wrap(t, shape)
    }

    fn pairs_rows(&mut self, list: &[Id], parts: &[(R, Notes)], op: &'static str, shape: Shape, nested: Shape) -> R {
        let (behind, front) = if self.cfg.front {
            ("", op.trim_start())
        } else {
            (op.trim_end(), "")
        };
        let mut rows = Vec::new();
        // The last row, with the line end in front of it.
        let mut t = parts[0].0?;
        for (x, (text, note)) in list.iter().zip(parts).skip(1) {
            let offset = if self.buf.is_multi(t) { 0 } else { shape.used_width() };
            if note.before.is_empty()
                && note.after.is_empty()
                && self.buf.last_width(t) + offset <= nested.used_width()
                && let Some(at) = shape.offset_left(op.len() + self.buf.trimmed_last_width(t))
                && let Some(next) = self.expr(*x, at)
            {
                t = self.buf.cat(&[P::T(t), P::S(op), P::T(next)]);
                continue;
            }
            let text = (*text)?;
            rows.extend([P::T(t), P::S(behind), P::T(note.before)]);
            t = self
                .buf
                .cat(&[P::N(nested.indent), P::S(front), P::T(note.after), P::T(text)]);
        }
        rows.push(P::T(t));
        Some(self.buf.cat(&rows))
    }

    /// The shape of the left side of a pair with `columns` in front of it.
    fn left_shape(&self, shape: Shape, columns: usize) -> Shape {
        let used = shape.used_width() + columns;
        Shape {
            width: if self.flat_mode {
                INFINITE
            } else {
                self.cfg.max.saturating_sub(used)
            },
            ..shape
        }
    }

    /// `rewrite_pair` for the two children of a node.
    pub(crate) fn pair(
        &mut self,
        id: Id,
        prefix: &'static str,
        infix: &'static str,
        suffix: &'static str,
        front: bool,
        shape: Shape,
    ) -> R {
        let [l, r] = [self.ast.kid(id, 0), self.ast.kid(id, 1)];
        let indent = shape.indent.deeper(self.cfg.tab);
        let note = self.notes_between(l, r, infix.trim_start().as_bytes()[0], indent);
        let (l, r) = match self.kind(id) {
            K::Cast => (Rhs::Expr(l), Rhs::Type(r)),
            K::TyArray => (Rhs::Type(l), Rhs::Expr(r)),
            _ => (Rhs::Expr(l), Rhs::Expr(r)),
        };
        let at = self.left_shape(
            shape,
            if front {
                0
            } else {
                prefix.len() + infix.trim_end().len()
            },
        );
        let l = self.rhs(l, at)?;
        let lhs = if prefix.is_empty() {
            l
        } else {
            self.buf.cat(&[P::S(prefix), P::T(l)])
        };
        let joint = self.buf.width(note.before) + infix.len() + self.buf.width(note.after);
        let same = shape
            .offset_left(self.buf.last_width(lhs) + joint)
            .and_then(|s| s.sub_width(suffix.len()))
            .and_then(|s| self.rhs(r, s));
        if let Some(t) = same.filter(|_| !note.breaks) {
            let first = crate::text::first_line(self.buf.get(t));
            let allow = lhs.len() <= self.cfg.tab || first.ends_with(b"{");
            // `matches!` reads `a | b..=c // why` and the next alternative as one range.
            let why = self.kind(id) == K::Range && ends_in_line_comment(first);
            let used = self.buf.last_width(lhs) + joint + self.buf.first_width(t) + suffix.len();
            if why || (!self.buf.is_multi(t) || allow) && used <= shape.width {
                let (before, after) = (P::T(note.before), P::T(note.after));
                return Some(
                    self.buf
                        .cat(&[P::T(lhs), before, P::S(infix), after, P::T(t), P::S(suffix)]),
                );
            }
        }
        if self.flat_mode {
            return None;
        }
        let mut at = Shape::indented(self.cfg.max, indent).sub_width(shape.rhs_overhead(self.cfg.max))?;
        let sep = if front { infix.trim_start() } else { infix.trim_end() };
        if front {
            at = at.offset_left(sep.len())?;
        }
        let t = self.rhs(r, at.offset_left(self.buf.width(note.after))?)?;
        let (before, sep, row) = (P::T(note.before), P::S(sep), P::N(indent));
        let [a, b, c] = if front { [before, row, sep] } else { [sep, before, row] };
        Some(
            self.buf
                .cat(&[P::T(lhs), a, b, c, P::T(note.after), P::T(t), P::S(suffix)]),
        )
    }
}
