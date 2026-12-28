//! `match` and its arms.

use crate::blocks::newlines;
use crate::comments::rows;
use crate::lists::{Format, Item, Tactic, ends_in_line_comment, find_uncommented};
use crate::shape::Shape;
use crate::text::{P, Text, last_line_extendable, pos};
use crate::{ControlBrace, Engine, LeadingPipes, R, TrailingComma};
use alloc::vec::Vec;
use rsc_syntax::ast::{Id, K, NONE, POSTFIX, UNSAFE};

impl<'a> Engine<'a> {
    /// `rewrite_match`.
    pub(crate) fn match_expr(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let ast = self.ast;
        let kids = ast.kids(id);
        let (subject, arms) = (kids[0], &kids[1..]);
        let max = self.cfg.max;
        let at = Shape {
            width: max.saturating_sub(shape.used_width()),
            ..shape
        }
        .offset_left(6)?;
        let cond = self.expr(subject, at)?;
        let extendable = last_line_extendable(self.buf.get(cond));
        let own_row = self.cfg.options.control_brace_style == ControlBrace::AlwaysNextLine
            || !extendable && (self.buf.is_multi(cond) || cond.len() + 2 > at.width);
        let comment = self.around_comment(ast.get(subject).hi, n.a, shape);
        let comment = self.buf.bytes(&comment);
        let sep = match own_row {
            _ if !comment.is_empty() => P::T(comment),
            true => P::N(shape.indent),
            false => P::S(" "),
        };
        let head = if n.flags & POSTFIX != 0 {
            [P::T(cond), P::S(".match")]
        } else {
            [P::S("match "), P::T(cond)]
        };
        if arms.is_empty() {
            if ast.has_inner_attr(id) {
                return Some(self.source(id));
            }
            let sep = if comment.is_empty() { P::S(" ") } else { sep };
            let head = self.buf.cat(&head);
            let head = self.buf.cat(&[P::T(head), sep, P::S("{")]);
            return Some(if ast.has_comment(n.a, n.hi) {
                self.only_comments(head, (n.a + 1, n.hi - 1), " ", "}", shape)
            } else {
                self.buf.cat(&[P::T(head), P::S("}")])
            });
        }
        let inside = if self.cfg.options.match_arm_indent {
            shape.block_indent(self.cfg.tab)
        } else {
            shape
        };
        let nested = inside.indent;
        let mut open = n.a + 1;
        let mut attrs = None;
        if ast.has_inner_attr(id) {
            let at = if self.cfg.e24 { inside } else { shape };
            let (rows, end) = self.attrs_of(id, true, at)?;
            (open, attrs) = (end, Some(rows));
        }

        // `rewrite_match_arms`.
        let arm_shape = inside.with_max_width(max);
        let mut texts = Vec::with_capacity(arms.len());
        let mut spans = Vec::with_capacity(arms.len());
        for a in arms {
            let is_last = *a == arms[arms.len() - 1];
            texts.push(self.freely(|e| e.arm(*a, is_last, arm_shape)));
            // The comma is not a part of the arm.
            spans.push((ast.lo(*a), ast.get(*a).hi));
        }
        let mut items: Vec<Item> = if ast.has_comment(open, n.hi) {
            for i in 0..arms.len() {
                let end = spans.get(i + 1).map_or(n.hi - 1, |s| s.0);
                self.arm_separator(&mut texts[i], &mut spans[i], end, Shape::indented(self.cfg.max, nested));
            }
            let mut items = self.itemize(&spans, &texts, open, n.hi, "}", "|");
            self.last_arm(items.last_mut(), arms[arms.len() - 1], spans[arms.len() - 1].1, n.hi);
            items
        } else {
            texts.iter().map(|t| Item::new(*t)).collect()
        };
        for i in 1..arms.len() {
            if !items[i - 1].has_comment() && !items[i].has_comment() {
                // A comma can have its own row.
                let mut gaps = ast.text(spans[i - 1].1, spans[i].0).split(|b| *b == b',');
                items[i - 1].blank = gaps.find(|g| g.contains(&b'\n')).is_some_and(|g| newlines(g) > 1);
            }
        }
        let mut f = Format::new(arm_shape, Tactic::Vertical);
        f.sep = "";
        f.preserve_newline = true;
        let list = self.write_list(&items, &f)?;
        let start = self.buf.out.len();
        for part in &head {
            self.buf.push(*part);
        }
        self.buf.push(sep);
        self.buf.push(P::S("{"));
        if let Some(t) = attrs {
            self.buf.push(P::N(nested));
            self.buf.push(P::T(t));
        }
        self.buf.push(P::N(nested));
        self.buf.push(P::T(list));
        self.buf.push(P::N(shape.indent));
        self.buf.push(P::S("}"));
        Some(self.buf.since(start))
    }

    /// A comment between the body and its comma keeps its place, or its own row behind the comma. rustfmt writes a second
    /// comma.
    fn arm_separator(&mut self, text: &mut R, span: &mut (u32, u32), end: u32, shape: Shape) {
        let Some(t) = *text else { return };
        if !self.ast.has_comment(span.1, end) || !self.buf.get(t).ends_with(b",") {
            return;
        }
        let Some(comma) = find_uncommented(self.ast.text(span.1, end), b",") else {
            return;
        };
        let comma = span.1 + pos(comma);
        if !self.ast.has_comment(span.1, comma) {
            return;
        }
        let front = self.ast.text(span.1, comma);
        let first = front.iter().position(|b| *b == b'/').unwrap_or(front.len());
        let own_row = front[..first].contains(&b'\n');
        let comment = rows(front.trim_ascii(), false, shape, self.cfg);
        let line = ends_in_line_comment(&comment);
        let behind = self.ast.text(comma + 1, end);
        let behind = behind
            .split(|b| *b == b'\n')
            .next()
            .is_some_and(|row| row.contains(&b'/'));
        let only = line && !behind && !comment.contains(&b'\n');
        let body = t.cut(1);
        let comment = self.buf.bytes(&comment);
        let (sep, end) = (P::N(shape.indent), P::S(","));
        *text = Some(match (own_row, line) {
            (true, _) if !behind => self.buf.cat(&[P::T(t), sep, P::T(comment)]),
            (true, _) => self.buf.cat(&[P::T(body), sep, P::T(comment), sep, end]),
            (false, true) if only => self.buf.cat(&[P::T(t), P::S(" "), P::T(comment)]),
            (false, true) => self.buf.cat(&[P::T(body), P::S(" "), P::T(comment), sep, end]),
            (false, false) => self.buf.cat(&[P::T(body), P::S(" "), P::T(comment), end]),
        });
        span.1 = comma + 1;
    }

    /// A comment on its own row behind the last arm often holds an arm. rustfmt moves it behind a block body.
    fn last_arm(&self, item: Option<&mut Item>, arm: Id, lo: u32, hi: u32) {
        let Some(item) = item else { return };
        let brace = item.text.is_some_and(|t| self.buf.get(t).ends_with(b"}"));
        if item.post.is_empty() || !brace && self.kind(self.ast.kid(arm, 2)) != K::Block {
            return;
        }
        let gap = self.ast.text(lo, hi);
        let gap = &gap[..gap.iter().position(|b| *b == b'/').unwrap_or(gap.len())];
        if let Some(row) = gap.iter().rposition(|b| *b == b'\n') {
            item.post = item.post.source_from(lo + pos(row));
            item.gap = brace && newlines(gap) > 1;
        }
    }

    fn arm_comma(&self, body: Id, is_last: bool) -> &'static str {
        let n = self.ast.get(body);
        let block = n.kind == K::Block && n.flags == 0 && !self.cfg.options.match_block_trailing_comma;
        if block || is_last && self.cfg.trailing == TrailingComma::Never {
            ""
        } else {
            ","
        }
    }

    fn arm(&mut self, id: Id, is_last: bool, shape: Shape) -> R {
        let n = self.ast.get(id);
        let [pat, guard, body] = [self.ast.kid(id, 0), self.ast.kid(id, 1), self.ast.kid(id, 2)];
        let mut attrs = Text::EMPTY;
        let mut attrs_end = n.lo;
        if self.ast.has_outer_attr(id) {
            if self.skipped(id) {
                let (_, inner) = self.flatten_arm(body, None);
                let comma = self.arm_comma(inner, is_last);
                let source = self.source_full(id);
                return Some(self.buf.cat(&[P::T(source), P::S(comma)]));
            }
            (attrs, attrs_end) = self.attrs_of(id, false, shape)?;
        }
        let b = self.ast.get(body);
        let label = if b.kind == K::Block && b.b != 0 {
            self.label(b.lo, b.b).len() + 2
        } else {
            0
        };
        let pipe = match self.cfg.options.match_arm_leading_pipes {
            LeadingPipes::Always if !self.exact => "| ",
            LeadingPipes::Never if !self.exact => "",
            _ if self.ast.src[n.lo as usize] == b'|' => "| ",
            _ => "",
        };
        let p = self.pat(pat, shape.sub_width(5 + label)?.offset_left(pipe.len())?)?;
        // rustfmt keeps the source of a match with a comment in front of an arrow.
        let end = self.ast.get(pat).hi;
        let (p, own_row) = if guard == NONE {
            self.note(p, end, n.a, shape)
        } else {
            self.note(p, end, self.after_byte(end, b'i') - 1, shape)
        };
        let width = self.buf.trimmed_last_width(p);
        let (guard, own_row) = if guard == NONE {
            (Text::EMPTY, own_row)
        } else {
            let end = self.ast.get(guard).hi;
            let t = self.guard(
                guard,
                shape,
                width,
                own_row || self.buf.is_multi(p) && width > self.cfg.tab,
            )?;
            self.note(t, end, n.a, shape)
        };
        let sep = if own_row { P::N(shape.indent) } else { P::S("") };
        let mut lhs = self.buf.cat(&[P::S(pipe), P::T(p), P::T(guard), sep]);
        if !attrs.is_empty() {
            lhs = self.combine(attrs, lhs, attrs_end, n.lo, shape, false)?;
        }
        let guard_rows = self.buf.is_multi(guard);
        self.arm_body(body, lhs, shape, guard_rows, is_last, n.a + 2)
    }

    fn guard(&mut self, guard: Id, shape: Shape, width: usize, own_row: bool) -> R {
        if guard == NONE {
            return Some(Text::EMPTY);
        }
        if !own_row
            && let Some(at) = shape.offset_left(width + 4).and_then(|s| s.sub_width(5))
            && let Some(t) = self.expr(guard, at)
            && (!self.buf.is_multi(t) || width <= self.cfg.tab)
        {
            return Some(self.buf.cat(&[P::S(" if "), P::T(t)]));
        }
        let at = Shape::indented(self.cfg.max, shape.indent.deeper(self.cfg.tab))
            .offset_left(3)?
            .sub_width(5)?;
        let t = self.expr(guard, at)?;
        Some(self.buf.cat(&[P::N(at.indent), P::S("if "), P::T(t)]))
    }

    /// `can_flatten_block_around_this`.
    fn can_extend(&self, mut id: Id) -> bool {
        if self.cfg.options.force_multiline_blocks {
            return false;
        }
        while matches!(self.kind(id), K::Ref | K::Try | K::Unary | K::Index | K::Cast) {
            id = self.ast.kid(id, 0);
        }
        match self.kind(id) {
            K::Block => self.ast.get(id).flags & !UNSAFE == 0,
            K::Loop | K::Match | K::Closure | K::Array | K::Call | K::MethodCall | K::Mac | K::Struct | K::Tup => true,
            _ => false,
        }
    }

    /// `flatten_arm_body`: the body without braces that it does not need, and whether it can stay behind the arrow.
    fn flatten_arm(&mut self, body: Id, shape: Option<Shape>) -> (bool, Id) {
        let n = self.ast.get(body);
        if n.kind == K::Block
            && n.flags == 0
            && n.b == 0
            && !self.keeps_tokens()
            && let Some(st) = self.simple_block(body)
        {
            let x = self.ast.kid(st, 0);
            let inner = self.ast.get(x);
            if inner.kind == K::Mac || self.is_opaque(x) {
                return (self.can_extend(body), body);
            }
            if inner.kind == K::Block && inner.flags & !UNSAFE == 0 {
                if self.ast.has_outer_attr(x) {
                    return (true, body);
                }
                return self.flatten_arm(x, None);
            }
            let rows = shape
                .and_then(|s| self.condition(x, s))
                .is_some_and(|c| self.buf.is_multi(c));
            if rows {
                return (false, body);
            }
            return (self.can_extend(x), x);
        }
        (self.can_extend(body), body)
    }

    /// `rewrite_match_body`. `arrow` is the end of `=>`.
    pub(crate) fn arm_body(
        &mut self,
        body: Id,
        lhs: Text,
        shape: Shape,
        guard_rows: bool,
        is_last: bool,
        arrow: u32,
    ) -> R {
        let extra = self.extra_offset(lhs, shape);
        let (extend, flat) = self.flatten_arm(body, shape.offset_left(extra + 4));
        let outer = body;
        let body = flat;
        let n = self.ast.get(body);
        let is_block = n.kind == K::Block && n.flags & !UNSAFE == 0;
        let is_empty = is_block && self.is_empty_block(body);
        let comma = self.arm_comma(body, is_last);
        let arrow_text = if self.buf.ends_in_blank(lhs) { "=>" } else { " =>" };
        let own_row = self.cfg.options.control_brace_style == ControlBrace::AlwaysNextLine;
        let gap = if own_row && is_block {
            P::N(shape.indent)
        } else {
            P::S(" ")
        };
        let next_indent = if !is_block || is_empty {
            shape.indent.deeper(self.cfg.tab)
        } else {
            shape.indent
        };
        let forbid = guard_rows && self.buf.is_multi(lhs) && !is_empty || !self.ast.attrs(body).is_empty();
        let hi = self.ast.lo(outer);
        // rustfmt searches the last arrow in front of the body, also in a comment. Then it cannot keep the comment.
        if !self.cfg.e24 && self.ast.text(arrow, hi).windows(2).any(|w| w == b"=>") {
            return None;
        }
        let comment = if self.ast.has_comment(arrow, hi) {
            rows(self.ast.text(arrow, hi).trim_ascii(), true, shape, self.cfg)
        } else {
            Vec::new()
        };
        let orig_shape = shape.offset_left(extra + 4).and_then(|s| s.sub_width(comma.len()));
        let mut orig = None;
        if !forbid
            && comment.is_empty()
            && let Some(at) = orig_shape
        {
            orig = self.expr_stmt(body, at).map(|t| self.collapse(t, at.width));
            if let Some(t) = orig
                && (is_block || !self.buf.is_multi(t) && self.buf.width(t) <= at.width)
            {
                return Some(self.buf.cat(&[P::T(lhs), P::S(arrow_text), gap, P::T(t), P::S(comma)]));
            }
        }
        let budget = orig_shape.map_or(0, |s| s.width);
        let next_shape = Shape::indented(self.cfg.max, next_indent);
        let next = self
            .expr_stmt(body, next_shape)
            .map(|t| self.collapse(t, next_shape.width));
        let use_next = match (orig, next) {
            (Some(o), Some(n)) if self.prefer_next_line(o, n) => true,
            (Some(o), _) if extend && self.buf.first_width(o) <= budget => false,
            (Some(o), Some(_)) if self.buf.is_multi(o) => true,
            (None, Some(_)) => true,
            (None, None) => return None,
            _ => false,
        };
        if !use_next {
            return Some(
                self.buf
                    .cat(&[P::T(lhs), P::S(arrow_text), gap, P::T(orig?), P::S(comma)]),
            );
        }
        let next = next?;
        let indent = shape.indent;
        let start = self.buf.out.len();
        self.buf.push(P::T(lhs));
        self.buf.push(P::S(arrow_text));
        if is_block {
            if !comment.is_empty() {
                self.buf.push(P::N(next_indent));
                self.buf.out.extend_from_slice(&comment);
            }
            self.buf.push(P::N(next_indent));
            self.buf.push(P::T(next));
            self.buf.push(P::S(comma));
            return Some(self.buf.since(start));
        }
        if !comment.is_empty() {
            self.buf.push(P::N(indent));
            self.buf.out.extend_from_slice(&comment);
        }
        // `a!{} || b` is one value behind the arrow, and two statements in a block. rustfmt adds the block.
        let braces = self.cfg.options.match_arm_blocks && !self.keeps_tokens() && !self.splits(body);
        if braces {
            if own_row || forbid || !comment.is_empty() {
                self.buf.push(P::N(indent));
            } else {
                self.buf.push(P::S(" "));
            }
            self.buf.push(P::S("{"));
        }
        self.buf.push(P::N(next_indent));
        self.buf.push(P::T(next));
        if !braces {
            self.buf.push(P::S(","));
        } else {
            let jump = matches!(n.kind, K::Ret | K::Break | K::Continue);
            if self.cfg.e24 && !self.definition && jump && self.cfg.options.trailing_semicolon {
                self.buf.push(P::S(";"));
            }
            self.buf.push(P::N(indent));
            let comma = self.cfg.options.match_block_trailing_comma;
            self.buf.push(P::S(if comma { "}," } else { "}" }));
        }
        Some(self.buf.since(start))
    }

    /// `nop_block_collapse`.
    fn collapse(&mut self, t: Text, budget: usize) -> Text {
        let s = self.buf.get(t);
        if budget >= 2
            && s.len() > 2
            && s[0] == b'{'
            && s[s.len() - 1] == b'}'
            && s[1..s.len() - 1].trim_ascii().is_empty()
        {
            return self.buf.cat(&[P::S("{}")]);
        }
        t
    }
}
