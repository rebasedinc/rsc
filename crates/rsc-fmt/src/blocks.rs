//! Blocks: their statements, the gaps between them, and the comments in the gaps.

use crate::comments::{block_end, rows, string_rows, trim_rows};
use crate::lists::ends_in_line_comment;
use crate::shape::{Indent, Shape};
use crate::text::{P, Text, first_line, last_line, pos};
use crate::wide::{Wide, blanks};
use crate::{Cfg, Engine, Options, R, Row};
use alloc::vec::Vec;
use rsc_syntax::ast::{ASYNC, CONST, GEN, Id, K, NONE, SEMI, TRY};

/// The mode of a block in the table of layouts.
const BLOCK: u8 = 1 << 7;

pub(crate) fn newlines(s: &[u8]) -> usize {
    s.iter().filter(|b| **b == b'\n').count()
}

/// `push_vertical_spaces`: at least one line end, and the blank rows that the project permits.
fn vertical(out: &mut Vec<u8>, n: usize, options: &Options) {
    let before = out.iter().rev().take_while(|b| **b == b'\n').count();
    let [least, most] = [options.blank_lines_lower_bound, options.blank_lines_upper_bound].map(|n| usize::from(n) + 1);
    let all = (n + before).min(most).max(least);
    out.resize(out.len() + all.saturating_sub(before), b'\n');
}

/// Start a row.
pub(crate) fn row(out: &mut Vec<u8>, indent: Indent, cfg: Cfg) {
    out.push(b'\n');
    indent.push(out, cfg.hard);
}

/// One part of a gap: a comment or the bytes between two comments.
struct Slice {
    comment: bool,
    lo: usize,
    hi: usize,
}

impl<'a> Engine<'a> {
    /// `CommentCodeSlices`: line comments on successive rows are one part with their line ends.
    fn slices(&self, lo: u32, hi: u32) -> Vec<Slice> {
        let s = self.ast.text(lo, hi);
        let comments = &self.ast.comments;
        let mut i = comments.partition_point(|c| c.0 < lo);
        let mut out = Vec::new();
        let mut at = 0;
        while at < s.len() {
            let next = comments.get(i).filter(|c| c.0 < hi);
            let Some(c) = next else {
                out.push(Slice {
                    comment: false,
                    lo: at,
                    hi: s.len(),
                });
                break;
            };
            let start = (c.0 - lo) as usize;
            out.push(Slice {
                comment: false,
                lo: at,
                hi: start,
            });
            let end_of = |c: &(u32, u32, bool)| {
                let end = (c.1.min(hi) - lo) as usize;
                if c.2 && s.get(end) == Some(&b'\n') {
                    end + 1
                } else {
                    end
                }
            };
            let mut end = end_of(c);
            i += 1;
            if c.2 {
                while let Some(c) = comments.get(i).filter(|c| c.0 < hi) {
                    let start = (c.0 - lo) as usize;
                    if !s[end..start].iter().all(|b| matches!(b, b' ' | b'\t')) {
                        break;
                    }
                    end = end_of(c);
                    i += 1;
                }
            }
            out.push(Slice {
                comment: true,
                lo: start,
                hi: end,
            });
            at = end;
        }
        out
    }

    /// `format_missing_with_indent`: the gap in front of a statement or an item.
    pub(crate) fn gap(&self, out: &mut Vec<u8>, lo: u32, hi: u32, indent: Indent) {
        if lo < hi {
            self.gap_parts(out, lo, hi, indent);
            indent.push(out, self.cfg.hard);
        } else if !out.is_empty() {
            row(out, indent, self.cfg);
        }
    }

    /// `format_missing_no_indent`.
    pub(crate) fn gap_no_indent(&self, out: &mut Vec<u8>, lo: u32, hi: u32, indent: Indent) {
        if lo < hi {
            self.gap_parts(out, lo, hi, indent);
        } else if !out.is_empty() {
            out.push(b'\n');
        }
    }

    /// `format_missing`.
    pub(crate) fn missing(&self, out: &mut Vec<u8>, lo: u32, hi: u32, indent: Indent) {
        if lo >= hi {
            return;
        }
        if self.ast.text(lo, hi).trim_ascii() == b";" {
            out.push(b';');
        } else {
            self.gap_parts(out, lo, hi, indent);
        }
    }

    /// `format_missing_inner` for a gap with bytes.
    fn gap_parts(&self, out: &mut Vec<u8>, lo: u32, hi: u32, indent: Indent) {
        let s = self.ast.text(lo, hi);
        if s.trim_ascii().is_empty() {
            vertical(out, newlines(s), &self.cfg.options);
            return;
        }
        for part in self.slices(lo, hi) {
            let text = &s[part.lo..part.hi];
            if part.comment {
                self.gap_comment(out, lo, s, &part, indent);
            } else if !text.trim_ascii().is_empty() {
                gap_code(out, text, indent, self.cfg);
            } else if newlines(text) > 0 {
                vertical(out, newlines(text), &self.cfg.options);
            }
        }
    }

    /// `process_comment`.
    fn gap_comment(&self, out: &mut Vec<u8>, lo: u32, s: &[u8], part: &Slice, indent: Indent) {
        let text = &s[part.lo..part.hi];
        let front = self.ast.src[..lo as usize + part.lo]
            .iter()
            .rev()
            .find(|b| !matches!(b, b' ' | b'\t'));
        let mut same_row = false;
        let at = if front.is_none_or(|b| matches!(b, b'{' | b'\n')) {
            if front == Some(&b'{') {
                out.push(b'\n');
            }
            indent.push(out, self.cfg.hard);
            indent
        } else if self.cfg.e24 && !s.starts_with(b"\n") {
            same_row = true;
            out.push(b' ');
            indent
        } else {
            out.push(b' ');
            Indent::of(self.buf.row_columns(last_line(out)), self.cfg.hard)
        };
        let shape = Shape::indented(self.cfg.comment, at);
        if same_row && !(text.starts_with(b"/*") && self.cfg.fills_comments(false)) {
            first_row(out, text, shape, self.cfg);
        } else {
            out.extend_from_slice(&rows(text, true, shape, self.cfg));
        }
        let next = s[part.hi..].iter().find(|b| !matches!(b, b' ' | b'\t'));
        let block = text.trim_ascii_end().ends_with(b"*/");
        if !(block && matches!(next, Some(b'\n' | b'\r'))) {
            out.push(b'\n');
        }
    }

    /// `close_block`: the comments behind the last statement and the close brace. `indent` is the indentation of the
    /// statements.
    pub(crate) fn close(&self, out: &mut Vec<u8>, lo: u32, hi: u32, indent: Indent, unindent: bool) {
        let outer = indent.shallower(self.cfg.tab);
        if lo >= hi || !self.ast.has_comment(lo, hi) {
            row(out, outer, self.cfg);
            out.push(b'}');
            return;
        }
        let s = self.ast.text(lo, hi);
        let first = s.iter().position(|b| *b == b'/').unwrap_or(s.len());
        let right = self.buf.row_columns(last_line(&s[..first])) > self.buf.row_columns(last_line(s));
        let at = if unindent && !right { outer } else { indent };
        let mut last = 0;
        let mut prev_newline = false;
        let mut extra = false;
        for part in self.slices(lo, hi) {
            let text = &s[part.lo..part.hi];
            if part.comment {
                let between = &s[last..part.lo];
                let mut same = !between.contains(&b'\n');
                let column = 1 + self.buf.row_columns(last_line(out)).max(at.width());
                same &= self.cfg.e24 || column <= self.cfg.comment.max(at.width());
                let shape = Shape::indented(self.cfg.comment, at);
                if same && self.cfg.e24 {
                    out.push(b' ');
                    first_row(out, text, shape, self.cfg);
                } else if same {
                    out.push(b' ');
                    out.extend_from_slice(&rows(
                        text,
                        true,
                        Shape::indented(self.cfg.comment, at.plus(column - at.width())),
                        self.cfg,
                    ));
                } else {
                    if newlines(between) >= 2 || extra {
                        out.push(b'\n');
                    }
                    row(out, at, self.cfg);
                    out.extend_from_slice(&rows(text, true, shape, self.cfg));
                }
            } else if text.iter().all(|b| b.is_ascii_whitespace() || *b == b';') {
                extra = prev_newline && text.contains(&b'\n');
                continue;
            } else {
                row(out, at, self.cfg);
                out.extend_from_slice(text.trim_ascii());
            }
            prev_newline = text.ends_with(b"\n");
            extra = false;
            last = part.hi;
        }
        row(out, outer, self.cfg);
        out.push(b'}');
    }

    /// The start of the span that rustc gives to a block.
    fn block_lo(&self, id: Id) -> u32 {
        let n = self.ast.get(id);
        if n.flags & (ASYNC | CONST | GEN | TRY) != 0 {
            n.a
        } else {
            n.lo
        }
    }

    /// `is_simple_block`: the only statement of the block, when it is an expression without comments around it.
    pub(crate) fn simple_block(&self, id: Id) -> Option<Id> {
        let n = self.ast.get(id);
        if n.kind != K::Block || n.kids.len != 1 {
            return None;
        }
        let st = self.ast.kid(id, 0);
        let s = self.ast.get(st);
        if s.kind != K::StExpr || s.flags & SEMI != 0 {
            return None;
        }
        if self.ast.has_comment(self.block_lo(id), n.hi) || !self.ast.attrs(id).is_empty() {
            return None;
        }
        Some(st)
    }

    /// `is_empty_block`.
    pub(crate) fn is_empty_block(&self, id: Id) -> bool {
        let n = self.ast.get(id);
        (n.kids.len == 0 || !self.in_definition)
            && self.ast.kids(id).iter().all(|s| self.kind(*s) == K::StEmpty)
            && !self.ast.has_comment(self.block_lo(id), n.hi)
            && !self.ast.has_inner_attr(id)
    }

    /// `rewrite_empty_block` from the brace.
    fn empty_block(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        if self.ast.kids(id).iter().any(|s| self.kind(*s) != K::StEmpty) || self.ast.has_inner_attr(id) {
            return None;
        }
        let lo = self.block_lo(id);
        if !self.ast.has_comment(lo, n.hi) {
            if self.in_definition && n.kids.len > 0 {
                let empty = ";".repeat(n.kids.len as usize);
                return Some(self.buf.cat(&[P::S("{"), P::S(&empty), P::S("}")]));
            }
            return (shape.width >= 2).then(|| self.buf.cat(&[P::S("{}")]));
        }
        if self.flat_mode || lo != n.a || n.kids.len != 0 {
            return None;
        }
        let comment = self.ast.text(n.a + 1, n.hi - 1).trim_ascii();
        if comment.contains(&b'\n') || comment.starts_with(b"//") || comment.len() + 4 > shape.width {
            return None;
        }
        let comment = self.buf.bytes(comment);
        Some(self.buf.cat(&[P::S("{ "), P::T(comment), P::S(" }")]))
    }

    /// `rewrite_block_inner`: a block with the text in front of its label.
    pub(crate) fn block_any(&mut self, id: Id, shape: Shape, prefix: &str, single: bool) -> R {
        if single
            && let Some(t) = self.single_line_block(id, shape, prefix)
            && self.has_three_rows(id, shape)
        {
            return Some(t);
        }
        let t = self.block_text(id, shape, false)?;
        let n = self.ast.get(id);
        if n.b == 0 {
            return Some(if prefix.is_empty() {
                t
            } else {
                self.buf.cat(&[P::S(prefix), P::T(t)])
            });
        }
        let label = self.label(n.lo, n.b);
        Some(self.buf.cat(&[P::S(prefix), P::T(label), P::S(": "), P::T(t)]))
    }

    /// Does the only statement of a block stay on one row when the block is on rows?
    fn has_three_rows(&mut self, id: Id, shape: Shape) -> bool {
        let st = self.ast.kid(id, 0);
        let at = Shape::indented(self.cfg.max, shape.indent.deeper(self.cfg.tab));
        match self.stmt(st, at, true) {
            Some(t) => !self.buf.is_multi(t),
            None => self.flat_mode || !self.ast.text(self.stmt_lo(st), self.ast.get(st).hi).contains(&b'\n'),
        }
    }

    /// `rewrite_single_line_block`.
    pub(crate) fn single_line_block(&mut self, id: Id, shape: Shape, prefix: &str) -> R {
        let st = self.simple_block(id)?;
        let x = self.stmt(st, shape.offset_left(prefix.len())?, true)?;
        if self.buf.is_multi(x) {
            return None;
        }
        let n = self.ast.get(id);
        let (label, colon) = if n.b == 0 {
            (Text::EMPTY, "")
        } else {
            (self.label(n.lo, n.b), ": ")
        };
        let t = self
            .buf
            .cat(&[P::S(prefix), P::T(label), P::S(colon), P::S("{ "), P::T(x), P::S(" }")]);
        self.slack = self.slack.max(self.buf.extra_bytes(t));
        (t.len() <= shape.width).then_some(t)
    }

    /// `rewrite_block_with_visitor` from the brace.
    pub(crate) fn block_text(&mut self, id: Id, shape: Shape, else_follows: bool) -> R {
        if let Some(t) = self.empty_block(id, shape) {
            return Some(t);
        }
        if self.flat_mode {
            return None;
        }
        if self.relaxed {
            let t = self.strictly(|e| e.block_text(id, shape, else_follows))?;
            return Some(self.clip_rows(t));
        }
        // Only the indentation changes the rows.
        let at = Shape::legacy(0, shape.indent);
        let flags = BLOCK
            | u8::from(else_follows)
            | u8::from(self.kept_by_rustfmt) << 1
            | u8::from(self.exact) << 2
            | u8::from(self.counts_all) << 3;
        if let Some(found) = self.tables.get(id, at, flags) {
            return found.text();
        }
        let mut out = Vec::new();
        self.visitor(|e| e.visit_block(&mut out, id, shape.indent, else_follows));
        let t = Some(self.buf.bytes(&out));
        self.tables.insert(id, at, flags, Wide::of(t));
        t
    }

    fn stmt_lo(&self, id: Id) -> u32 {
        let n = self.ast.get(id);
        if n.kind == K::StExpr {
            self.ast.lo(self.ast.kid(id, 0))
        } else {
            self.ast.lo(id)
        }
    }

    /// `visit_block`. The text goes behind `out`, because the comments in the row of the brace use its columns.
    pub(crate) fn visit_block(&mut self, out: &mut Vec<u8>, id: Id, outer: Indent, else_follows: bool) {
        let n = self.ast.get(id);
        let ast = self.ast;
        let kids = ast.kids(id);
        let inner = outer.deeper(self.cfg.tab);
        out.reserve((n.hi - n.a) as usize + 64);
        out.push(b'{');
        let mut last = n.a + 1;
        let first_attr = ast.attrs(id).iter().find(|a| a.inner).map(|a| a.lo);
        if let Some(&first) = kids.first() {
            // `trim_spaces_after_opening_brace`.
            let hi = first_attr.unwrap_or_else(|| self.stmt_lo(first));
            let gap = self.ast.text(last, hi);
            let end = gap.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(gap.len());
            if let Some(n) = gap[..end].iter().rposition(|b| *b == b'\n') {
                last += pos(n);
            }
        }
        self.inner_attrs(out, &mut last, id, inner);
        let mut i = 0;
        while i < kids.len() {
            let uses = kids[i..].iter().take_while(|k| self.is_use(**k)).count();
            if uses > 0 {
                self.visit_items(out, &mut last, &kids[i..i + uses], inner);
                i += uses;
            } else {
                self.visit_stmt(out, &mut last, kids, i, i + 1 == kids.len(), inner);
                i += 1;
            }
        }
        if let Some(&st) = kids.last() {
            let s = self.ast.get(st);
            if self.cfg.options.trailing_semicolon
                && !self.definition
                && !self.exact
                && s.kind == K::StExpr
                && s.flags & SEMI == 0
                && matches!(self.kind(self.ast.kid(st, 0)), K::Ret | K::Continue | K::Break)
            {
                out.push(b';');
            }
        }
        self.close(out, last, n.hi - 1, inner, else_follows && !kids.is_empty());
    }

    fn visit_stmt(&mut self, out: &mut Vec<u8>, last: &mut u32, kids: &[Id], i: usize, is_last: bool, indent: Indent) {
        if self.steps == 0 {
            return;
        }
        let id = kids[i];
        let n = self.ast.get(id);
        let lo = self.stmt_lo(id);
        match n.kind {
            K::StEmpty => {
                let gap = self.ast.text(*last, lo);
                let text = gap.trim_ascii();
                let behind_item = i > 0 && self.kind(kids[i - 1]) == K::StItem && !self.is_use(kids[i - 1]);
                // Without the semicolon, a line comment would take the comment behind it.
                let next = first_line(&self.ast.src[n.hi as usize..]);
                let next = next.iter().find(|b| !matches!(b, b' ' | b'\t' | b';'));
                let between = next == Some(&b'/') && ends_in_line_comment(text);
                if i == 0 && text.is_empty() && (self.exact || self.in_definition) {
                    // No statement stands in front of it.
                    row(out, indent, self.cfg);
                    out.push(b';');
                } else if behind_item || between || self.exact || self.in_definition {
                    self.missing(out, *last, n.hi, indent);
                } else if !text.is_empty() {
                    let start = gap.iter().position(|b| *b != b' ').unwrap_or(gap.len());
                    if gap[start..].starts_with(b"\n") || gap[start..].starts_with(b"\r\n") {
                        out.push(b'\n');
                    }
                    indent.push(out, self.cfg.hard);
                    out.extend_from_slice(text);
                }
            }
            K::StItem => self.visit_item(out, last, id, indent, false),
            K::StMac => {
                let x = self.ast.kid(id, 0);
                let at = Shape::indented(self.cfg.max, indent).saturating_sub_width(1);
                let mac = self.ast.get(x);
                self.gap(out, *last, lo, indent);
                if self.skipped(id) {
                    out.extend_from_slice(self.ast.text(lo, n.hi));
                } else {
                    if let Some(end) = self.ast.attrs(id).last().map(|a| a.hi) {
                        match self.attrs_of(id, false, Shape::indented(self.cfg.max, indent)) {
                            Some((t, _)) => out.extend_from_slice(self.buf.get(t)),
                            None => out.extend_from_slice(self.ast.text(lo, end)),
                        }
                        self.gap(out, end, mac.lo, indent);
                    }
                    let semi = if n.flags & SEMI != 0 { ";" } else { "" };
                    let t = self
                        .own_rows(mac.lo, n.hi, indent, |e, n| {
                            let t = e.mac(x, at.sub_width(n)?)?;
                            Some(e.buf.cat(&[P::T(t), P::S(semi)]))
                        })
                        .unwrap_or_else(|| {
                            let t = self.unchanged(mac.lo, mac.hi, indent);
                            self.buf.cat(&[P::T(t), P::S(semi)])
                        });
                    let t = self
                        .kept(mac.lo, n.hi, t)
                        .unwrap_or_else(|| self.unchanged(mac.lo, n.hi, indent));
                    out.extend_from_slice(self.buf.get(t));
                }
            }
            _ => {
                let node = if n.kind == K::StExpr { self.ast.kid(id, 0) } else { id };
                let t = if self.skipped(node) {
                    Some(Text::source(lo, n.hi))
                } else {
                    let at = Shape::indented(self.cfg.max, indent);
                    self.own_rows(lo, n.hi, indent, |e, n| e.stmt(id, at.sub_width(n)?, is_last))
                };
                self.gap(out, *last, lo, indent);
                match t {
                    Some(t) => out.extend_from_slice(self.buf.get(t)),
                    None => {
                        let t = self.unchanged(lo, n.hi, indent);
                        out.extend_from_slice(self.buf.get(t).trim_ascii());
                    }
                }
            }
        }
        *last = n.hi;
    }

    /// A block around one expression that has none in the source.
    pub(crate) fn new_block(&mut self, x: Id, shape: Shape) -> R {
        if self.flat_mode {
            return None;
        }
        let inner = shape.indent.deeper(self.cfg.tab);
        let at = Shape::indented(self.cfg.max, inner);
        let (lo, hi) = (self.ast.lo(x), self.ast.get(x).hi);
        let t = self.visitor(|e| {
            e.own_rows(lo, hi, inner, |e, n| e.stmt_expr(x, at.sub_width(n)?, true, false))
                .unwrap_or_else(|| e.unchanged(lo, hi, inner))
        });
        let t = self.fixed_rows(t);
        let jump = matches!(self.kind(x), K::Ret | K::Continue | K::Break);
        let semi = if jump && self.cfg.options.trailing_semicolon {
            ";"
        } else {
            ""
        };
        Some(self.buf.cat(&[
            P::S("{"),
            P::N(inner),
            P::T(t),
            P::S(semi),
            P::N(shape.indent),
            P::S("}"),
        ]))
    }

    /// `format_stmt`.
    pub(crate) fn stmt(&mut self, id: Id, shape: Shape, last: bool) -> R {
        let n = self.ast.get(id);
        match n.kind {
            K::StLet => {
                let t = self.let_stmt(id, shape)?;
                let last = self
                    .ast
                    .kids(id)
                    .iter()
                    .rfind(|k| **k != NONE)
                    .map_or(n.hi, |k| self.ast.get(*k).hi);
                self.stmt_kept(id, t, last, shape)
            }
            K::StExpr => {
                let x = self.ast.kid(id, 0);
                let is_loop = match self.kind(x) {
                    K::While | K::For => true,
                    // Without the semicolon, the value of the loop would be the value of the statement.
                    K::Loop => !self.ast.breaks_with_value(x),
                    _ => false,
                };
                let semi = n.flags & SEMI != 0 && (self.exact || !is_loop);
                let t = self.stmt_expr(x, shape, last && n.flags & SEMI == 0, semi)?;
                let end = if semi { self.ast.get(x).hi } else { n.hi };
                self.stmt_kept(id, t, end, shape)
            }
            _ => None,
        }
    }

    /// The layout `t` of a statement whose value ends at `end`, or the source when the layout has no place for a
    /// comment.
    fn stmt_kept(&mut self, id: Id, mut t: Text, end: u32, shape: Shape) -> R {
        let (lo, hi) = (self.stmt_lo(id), self.ast.get(id).hi);
        if self.ast.has_comment(end, hi) {
            t = self.semicolon(t.cut(1), end, hi - 1, shape);
        }
        let t = self.kept(lo, hi, t);
        let adopts = self.adopted.values().any(|space| lo <= space.0 && space.1 <= hi);
        if t.is_some() && !adopts {
            return t;
        }
        let source = self.unchanged(lo, hi, shape.start());
        // rustfmt keeps the source of a statement with such a comment, so a wider row has no reason.
        let first = self.cfg.max.saturating_sub(shape.used_width());
        let widest = |t| self.wide_rows(t, first, self.cfg.max).1;
        Some(t.filter(|t| widest(*t) <= widest(source)).unwrap_or(source))
    }

    /// Put the semicolon at `hi` behind a value that ends at `lo`. A line comment on the row of the value goes behind the
    /// semicolon. A comment on its own row stays in front of it, below the last row of the value.
    pub(crate) fn semicolon(&mut self, t: Text, lo: u32, hi: u32, shape: Shape) -> Text {
        if !self.ast.has_comment(lo, hi) {
            return self.buf.cat(&[P::T(t), P::S(";")]);
        }
        let indent = if self.buf.is_multi(t) {
            let last = last_line(self.buf.get(t));
            Indent::of(blanks(last, self.cfg.tab), self.cfg.hard)
        } else {
            shape.indent
        };
        let (front, ends_row) = self.note(t, lo, hi, Shape { indent, ..shape });
        let comment = front.skip(t.len());
        let next = first_line(self.ast.text(hi + 1, pos(self.ast.src.len())));
        if ends_row && !self.buf.is_multi(comment) && !next.contains(&b'/') {
            return self.buf.cat(&[P::T(t), P::S(";"), P::T(comment)]);
        }
        let sep = if ends_row { P::N(indent) } else { P::S("") };
        self.buf.cat(&[P::T(front), sep, P::S(";")])
    }

    /// The column of a comment behind a text. The later rows of a block comment start there too.
    pub(crate) fn behind(&self, front: Text, shape: Shape) -> Indent {
        let start = if self.buf.is_multi(front) {
            0
        } else {
            shape.used_width()
        };
        Indent::of(start + self.buf.last_width(front) + 1, self.cfg.hard)
    }

    /// Put the comments of `lo..hi` behind a text. Must the next token start a row?
    pub(crate) fn note(&mut self, front: Text, lo: u32, hi: u32, shape: Shape) -> (Text, bool) {
        if !self.ast.has_comment(lo, hi) {
            return (front, false);
        }
        let s = self.ast.text(lo, hi);
        let start = s.iter().position(|b| *b == b'/').unwrap_or(0);
        let own_row = s[..start].contains(&b'\n');
        let indent = shape.indent;
        let at = if own_row || self.cfg.e24 && !self.hangs(lo, hi) {
            indent
        } else {
            self.behind(front, shape)
        };
        let comment = rows(s.trim_ascii(), false, Shape::indented(self.cfg.comment, at), self.cfg);
        let row = own_row || ends_in_line_comment(&comment);
        let comment = self.buf.bytes(&comment);
        let sep = if own_row { P::N(indent) } else { P::S(" ") };
        (self.buf.cat(&[P::T(front), sep, P::T(comment)]), row)
    }

    fn stmt_expr(&mut self, x: Id, shape: Shape, last: bool, semi: bool) -> R {
        let shape = if semi { shape.sub_width(1)? } else { shape };
        let sub = self.cfg.e24 && last && !matches!(self.kind(x), K::Ret | K::Continue | K::Break);
        let t = if sub {
            self.expr(x, shape)?
        } else {
            self.expr_stmt(x, shape)?
        };
        Some(if semi { self.buf.cat(&[P::T(t), P::S(";")]) } else { t })
    }

    /// `impl Rewrite for ast::Local`.
    fn let_stmt(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let [pat, ty, init, other] = [0, 1, 2, 3].map(|i| self.ast.kid(id, i));
        let mut front = Text::EMPTY;
        if self.ast.has_outer_attr(id) {
            let (rows, end) = self.attrs_of(id, false, shape)?;
            front = self.combine(rows, Text::EMPTY, end, n.lo, shape, false)?;
            if !self.buf.ends_in_blank(front) {
                front = self.buf.cat(&[P::T(front), P::N(shape.indent)]);
            }
        }
        let word = if n.b == 1 { "super let " } else { "let " };
        let p = self.pat(pat, shape.offset_left(word.len())?.sub_width(1)?)?;
        let mut t = self.buf.cat(&[P::T(front), P::S(word), P::T(p)]);
        if ty != NONE {
            let at = if self.buf.is_multi(p) {
                shape.with_max_width(self.cfg.max)
            } else {
                shape
            };
            let at = at
                .offset_left(self.buf.last_width(t) + self.cfg.colon.len())?
                .sub_width(2)?;
            let ty = self.ty(ty, at)?;
            t = self.buf.cat(&[P::T(t), P::S(self.colon(ty)), P::T(ty)]);
        }
        if init == NONE {
            return Some(self.buf.cat(&[P::T(t), P::S(";")]));
        }
        t = self.buf.cat(&[P::T(t), P::S(" =")]);
        let nested = shape.sub_width(1)?;
        let lo = self.after_byte(self.ast.get(if ty == NONE { pat } else { ty }).hi, b'=');
        t = self.assign_commented(t, init, nested, lo, true)?;
        if other == NONE {
            return Some(self.buf.cat(&[P::T(t), P::S(";")]));
        }
        let (lo, hi) = (self.ast.get(init).hi, self.ast.get(other).lo);
        let skip = if self.cfg.e24 { front.len() } else { 0 };
        let new_row = self.buf.is_multi(p) || !self.else_on_row(t.skip(skip), lo, hi, nested);
        let kw = self.else_kw(lo, hi, new_row, true, shape.indent);
        t = self.buf.cat(&[P::T(t), P::T(kw)]);
        let assign = t.skip(skip);
        let room = shape.width.min(self.cfg.row(Row::LetElse)).saturating_sub(assign.len());
        let single = !new_row && room > 0 && !self.buf.is_multi(assign) && self.ast.get(other).kids.len <= 1;
        let mut block = self.block_any(other, shape, "", single)?;
        if single && !self.buf.is_multi(block) && block.len() + 1 > room {
            block = self.block_any(other, shape, "", false)?;
        }
        Some(self.buf.cat(&[P::T(t), P::T(block), P::S(";")]))
    }

    /// `same_line_else_kw_and_brace`.
    fn else_on_row(&self, init: Text, lo: u32, hi: u32, shape: Shape) -> bool {
        let s = self.buf.get(init);
        if !s.contains(&b'\n') {
            return shape.width.saturating_sub(s.len()) >= 7;
        }
        if !matches!(s.last(), Some(b')' | b']' | b'}')) || self.ast.text(lo, hi).trim_ascii() != b"else" {
            return false;
        }
        let mut lead = Vec::new();
        shape.indent.push(&mut lead, self.cfg.hard);
        let row = last_line(s).strip_prefix(&lead[..]);
        row.is_some_and(|row| !row.first().is_some_and(u8::is_ascii_whitespace))
    }
}

/// `process_missing_code`: code in a gap keeps its rows without the spaces at their ends. The last row goes to the
/// indentation. A string and the manifest of a script keep their spaces, but a string in a comment moves.
fn gap_code(out: &mut Vec<u8>, text: &[u8], indent: Indent, mut cfg: Cfg) {
    let text = trim_rows(text);
    cfg.e24 = false;
    let (quoted, last) = string_rows(&text, cfg).last().unwrap_or_default();
    out.extend_from_slice(&text[..text.len() - last.len()]);
    let code = last.trim_ascii();
    if quoted {
        out.extend_from_slice(last);
    } else if !code.is_empty() {
        indent.push(out, cfg.hard);
        out.extend_from_slice(code);
    }
}

/// The first row of a comment as it is, the other rows at the indentation. A block comment on more rows can change.
fn first_row(out: &mut Vec<u8>, text: &[u8], shape: Shape, cfg: Cfg) {
    match text.iter().position(|b| *b == b'\n') {
        None => out.extend_from_slice(text),
        Some(n) if n + 1 == text.len() => out.extend_from_slice(&text[..n]),
        Some(n) if cfg.fills_comments(false) && text.starts_with(b"/*") && block_end(text) > n => {
            out.extend_from_slice(&rows(text, true, shape, cfg));
        }
        Some(n) => {
            out.extend_from_slice(&text[..n]);
            row(out, shape.indent, cfg);
            out.extend_from_slice(&rows(&text[n + 1..], true, shape, cfg));
        }
    }
}
