//! Files, modules and the bodies of traits and implementations: the visitor that places items and the gaps between
//! them, functions, and groups of imports.

use crate::blocks::{newlines, row};
use crate::items::Brace;
use crate::lists::{Format, Tactic, ends_in_line_comment};
use crate::shape::{Indent, Shape};
use crate::text::{P, Text, contains, last_line, pos};
use crate::{Engine, GroupImports, ImportsGranularity, ItemBrace, R};
use alloc::vec;
use alloc::vec::Vec;
use rsc_syntax::ast::{Form, Id, NONE, Role};

/// The most imports that the turns of one group read.
const MOST_READ: usize = 1 << 14;

/// `wrap_reorderable_items`: one row for each item.
fn group_format(shape: Shape) -> Format {
    let mut f = Format::new(shape, Tactic::Vertical);
    f.sep = "";
    f.align = false;
    f
}

impl<'a> Engine<'a> {
    /// The text of the file. Nothing when the engine used its budget.
    pub(crate) fn format_file(&mut self) -> Option<Vec<u8>> {
        let ast = self.ast;
        let file = ast.root;
        let hi = pos(ast.src.len());
        let mut out = Vec::with_capacity(ast.src.len() + 64);
        // `skip_empty_lines`.
        let blank = ast
            .src
            .iter()
            .position(|b| !b.is_ascii_whitespace())
            .unwrap_or(ast.src.len());
        let mut last = ast.src[..blank]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |i| pos(i) + 1);
        if blank == ast.src.len() {
            out.push(b'\n');
            return Some(out);
        }
        if self.skipped(file) {
            return Some(ast.src.to_vec());
        }
        self.add_skips(file);
        let indent = Indent::new(0);
        self.inner_attrs(&mut out, &mut last, file, indent);
        self.visit_items(&mut out, &mut last, ast.kids(file), indent);
        self.gap(&mut out, last, hi, indent);
        while out.last() == Some(&b'\n') {
            out.pop();
        }
        out.push(b'\n');
        (self.steps > 0).then_some(out)
    }

    /// `visit_attrs` for inner attributes.
    pub(crate) fn inner_attrs(&mut self, out: &mut Vec<u8>, last: &mut u32, id: Id, indent: Indent) {
        if !self.ast.has_inner_attr(id) {
            return;
        }
        let mut span = (0, 0);
        for a in self.ast.attrs(id).iter().filter(|a| a.inner) {
            span = (if span.0 == span.1 { a.lo } else { span.0 }, a.hi);
        }
        let t = self
            .attrs_of(id, true, Shape::indented(self.cfg.max, indent))
            .map(|t| t.0);
        self.push_rewrite(out, last, span.0, span.1, t, indent);
    }

    /// The form of an item that has a group: imports, external crates and modules in other files.
    fn group_form(&self, id: Id) -> Option<Form> {
        let it = self.ast.item_of(id);
        let form = match it.form {
            Form::Use | Form::ExternCrate => it.form,
            Form::Mod if it.close == 0 => it.form,
            _ => return None,
        };
        let macro_use = self.ast.attrs(id).iter().any(|a| a.role == Role::MacroUse);
        (!macro_use && !self.skipped(id)).then_some(form)
    }

    /// `visit_items_with_reordering`.
    pub(crate) fn visit_items(&mut self, out: &mut Vec<u8>, last: &mut u32, items: &[Id], indent: Indent) {
        let mut i = 0;
        while i < items.len() && self.steps > 0 {
            let Some(form) = self.group_form(items[i]) else {
                self.visit_item(out, last, items[i], indent, false);
                i += 1;
                continue;
            };
            let options = &self.cfg.options;
            // With another `group_imports`, a blank row ends no group.
            let regroups = form == Form::Use && options.group_imports != GroupImports::Preserve && !self.exact;
            let alone = form != Form::Mod && !options.reorder_imports && !regroups;
            let mut end = i + 1;
            while !alone && end < items.len() && self.group_form(items[end]) == Some(form) {
                let (lo, hi) = (self.ast.get(items[end - 1]).hi, self.ast.lo(items[end]));
                if !regroups && newlines(self.ast.text(lo, hi)) > 1 {
                    break;
                }
                end += 1;
            }
            let group = &items[i..end];
            let (lo, mut hi) = (self.ast.lo(group[0]), self.ast.get(group[group.len() - 1]).hi);
            let mark = self.mark(group[0]);
            let t = self.group(group, form, lo, &mut hi, indent);
            self.push_rewrite(out, last, lo, hi, t, indent);
            self.release(mark);
            i = end;
        }
    }

    /// `push_rewrite`: the gap and the text, or the source.
    fn push_rewrite(&mut self, out: &mut Vec<u8>, last: &mut u32, lo: u32, hi: u32, t: R, indent: Indent) {
        self.gap(out, *last, lo, indent);
        match t {
            Some(t) => out.extend_from_slice(self.buf.get(t)),
            None => out.extend_from_slice(self.ast.text(lo, hi).trim_ascii()),
        }
        *last = hi;
    }

    /// `rewrite_reorderable_or_regroupable_items`. The group takes the comment behind its last item when that item
    /// moves.
    fn group(&mut self, items: &[Id], form: Form, lo: u32, hi: &mut u32, indent: Indent) -> R {
        if form == Form::Use {
            return self.imports(items, lo, hi, indent);
        }
        let shape = Shape::indented(self.cfg.max, indent);
        if let [item] = items {
            return self.declaration(*item, shape);
        }
        let mut texts = Vec::with_capacity(items.len());
        for id in items {
            texts.push(Some(self.declaration(*id, shape)?));
        }
        let key = |i: usize| {
            let it = self.ast.item_of(items[i]);
            let name = self.ast.text(it.name.0, it.name.1);
            (name, (it.abi.0 != it.abi.1).then(|| self.ast.text(it.abi.0, it.abi.1)))
        };
        // A new order of modules can change the meaning of the crate. They keep their places.
        let mut order = Vec::new();
        if form == Form::ExternCrate && !self.exact && !(0..items.len()).is_sorted_by_key(key) {
            order.extend(0..items.len());
            order.sort_by_key(|&i| key(i));
            if order.last() != Some(&(items.len() - 1)) {
                *hi = self.ast.row_comments(*hi);
            }
        }
        let spans: Vec<_> = items.iter().map(|i| (self.ast.lo(*i), self.ast.get(*i).hi)).collect();
        let mut list = self.itemize(&spans, &texts, lo, *hi, "", ";");
        if !order.is_empty() {
            list = order.into_iter().map(|i| list[i]).collect();
        }
        self.write_list(&list, &group_format(shape))
    }

    /// The same for imports. The last import also moves when it joins an import that is not the last one.
    fn imports(&mut self, ids: &[Id], lo: u32, hi: &mut u32, indent: Indent) -> R {
        let shape = Shape::indented(self.cfg.max, indent);
        // An import ends in front of its semicolon, so that a comment there goes behind it.
        let end = |id: Id| self.ast.get(self.ast.item_of(id).value).hi;
        let spans: Vec<(u32, u32)> = ids.iter().map(|id| (self.ast.lo(*id), end(*id))).collect();
        // The next comment needs its own row when a line comment goes behind the semicolon.
        let tail = self.ast.text(end(ids[ids.len() - 1]), *hi);
        let moves = tail.ends_with(b";") && ends_in_line_comment(tail[..tail.len() - 1].trim_ascii_end());
        let texts = vec![None; ids.len()];
        let mut comments = self.itemize(&spans, &texts, lo, *hi, "", ";");
        let mut front = Text::EMPTY;
        let joins = self.cfg.options.imports_granularity != ImportsGranularity::Preserve;
        let mut turns = ids.len().min(MOST_READ / ids.len());
        let mut uses = loop {
            let mut uses = self.uses(ids, &comments);
            let row = if moves || !uses.last().is_some_and(|u| u.is_last) {
                self.ast.row_comments(*hi)
            } else {
                *hi
            };
            // This occurs one time, because the last import then has its comment.
            if row != *hi {
                *hi = row;
                comments = self.itemize(&spans, &texts, lo, *hi, "", ";");
                front = Text::EMPTY;
                continue;
            }
            // The comment of the first import stays in front of the group. In the next format this import has no comment,
            // so it can join another one. Rustfmt needs one format for each such import.
            let first = &mut uses[0];
            if first.item.pre.is_empty() {
                first.item.pre = front;
                break uses;
            }
            let link = if front.is_empty() { "" } else { "\n" };
            front = self.buf.cat(&[P::T(front), P::S(link), P::T(first.item.pre)]);
            let source = ids.iter().position(|id| *id == first.id);
            let Some(source) = source.filter(|_| joins && turns > 0 && !first.item.same_line) else {
                first.item.pre = front;
                break uses;
            };
            comments[source].pre = Text::EMPTY;
            turns -= 1;
        };
        // rustfmt counts `use ` and `;` only for a group.
        let at = if self.moves_imports() {
            shape.offset_left(4)?.sub_width(1)?
        } else {
            shape
        };
        for u in &mut uses {
            let mut t = self.import(u.id, &u.tree, at)?;
            if self.exact {
                let n = self.ast.get(u.id);
                t = self.marked(n.lo, n.hi, t).unwrap_or_else(|| self.source(u.id));
            }
            u.item.text = self.with_rows(u.id, t, at);
        }
        let mut all: R = None;
        for group in uses.chunk_by(|a, b| a.group == b.group) {
            let list: Vec<_> = group.iter().map(|u| u.item).collect();
            let t = self.write_list(&list, &group_format(at))?;
            all = Some(match all {
                Some(all) => self.buf.cat(&[P::T(all), P::S("\n"), P::N(indent), P::T(t)]),
                None => t,
            });
        }
        all
    }

    /// `mod x;` and `extern crate x;` with their attributes.
    fn declaration(&mut self, id: Id, shape: Shape) -> R {
        let it = *self.ast.item_of(id);
        let n = self.ast.get(id);
        let t = if self.ast.has_comment(n.lo, n.hi) {
            self.source(id)
        } else if it.form == Form::Mod {
            let words = self.words(&it);
            self.buf
                .cat(&[P::T(words), P::S("mod "), P::R(it.name.0, it.name.1), P::S(";")])
        } else {
            let vis = self.vis(it.vis);
            let mut t = self
                .buf
                .cat(&[P::T(vis), P::S("extern crate "), P::R(it.name.0, it.name.1)]);
            if it.abi.0 != it.abi.1 {
                t = self.buf.cat(&[P::T(t), P::S(" as "), P::R(it.abi.0, it.abi.1)]);
            }
            self.buf.cat(&[P::T(t), P::S(";")])
        };
        self.with_rows(id, t, shape)
    }

    /// `rewrite_attrs`: an item or a predicate with its attributes in the rows above it. One attribute can stay on the row.
    pub(crate) fn with_rows(&mut self, id: Id, t: Text, shape: Shape) -> R {
        let (rows, end) = self.attrs_of(id, false, shape)?;
        if rows.is_empty() {
            return Some(t);
        }
        let one = matches!(self.ast.attrs(id), [a] if a.role != Role::Doc);
        let extend = one && rows.len() + 1 + t.len() <= self.cfg.options.inline_attribute_width;
        self.combine(rows, t, end, self.ast.get(id).lo, shape, extend)
    }

    /// `visit_item` and `visit_assoc_item`. An item that uses all its layouts keeps its source.
    pub(crate) fn visit_item(&mut self, out: &mut Vec<u8>, last: &mut u32, id: Id, indent: Indent, member: bool) {
        if self.steps == 0 {
            return;
        }
        let (outer, front) = (self.steps, (out.len(), *last));
        let most = self.steps_of(id).min(outer);
        self.steps = most;
        let names = (self.skip_macros.len(), self.skip_attrs.len());
        if !member {
            self.add_skips(id);
            let body = self.ast.item_of(id).body;
            if body != NONE {
                self.add_skips(body);
            }
        }
        let (loose, lost) = (core::mem::take(&mut self.loose), self.lost);
        loop {
            let mark = self.mark(id);
            self.visit_item_here(out, last, id, indent, member);
            let again = self.adopt(id);
            self.release(mark);
            if !again {
                break;
            }
            // Each comment that had no place has one in the next run.
            out.truncate(front.0);
            (*last, self.lost) = (front.1, lost);
        }
        self.loose = loose;
        self.skip_macros.truncate(names.0);
        self.skip_attrs.truncate(names.1);
        let is_over = self.steps == 0;
        self.steps = outer - (most - self.steps);
        if is_over && self.steps > 0 {
            let n = self.ast.get(id);
            out.truncate(front.0);
            *last = front.1;
            self.push_rewrite(out, last, self.ast.lo(id), n.hi, None, indent);
            self.over.retain(|at| !(n.lo..n.hi).contains(at));
            self.over.insert(n.lo);
            self.lost = true;
        }
    }

    fn visit_item_here(&mut self, out: &mut Vec<u8>, last: &mut u32, id: Id, indent: Indent, member: bool) {
        let n = self.ast.get(id);
        let it = *self.ast.item_of(id);
        let lo = self.ast.lo(id);
        if self.skipped(id) || it.form == Form::Fn && it.body != NONE && self.skipped(it.body) {
            // A module in another file stays in the gap. So do the attributes of an item in a trait or an
            // implementation.
            self.lost = true;
            if it.form != Form::Mod || it.close != 0 {
                self.push_rewrite(out, last, if member { n.lo } else { lo }, n.hi, None, indent);
            }
            return;
        }
        let grouped = matches!(it.form, Form::Use | Form::ExternCrate);
        if self.ast.has_outer_attr(id) && !grouped {
            let end = self.ast.attrs(id).iter().rfind(|a| !a.inner).map_or(lo, |a| a.hi);
            let t = self
                .attrs_of(id, false, Shape::indented(self.cfg.max, indent))
                .map(|t| t.0);
            self.push_rewrite(out, last, lo, end, t, indent);
        }
        match it.form {
            Form::Fn if it.body != NONE => self.visit_fn(out, last, id, indent),
            Form::Mod => {
                self.front(out, *last, id, n.lo, indent);
                self.visit_mod(out, last, id, indent);
            }
            Form::Foreign => {
                self.front(out, *last, id, n.lo, indent);
                self.visit_foreign(out, last, id, indent);
            }
            _ => {
                let from = if grouped { lo } else { n.lo };
                let t = self.own_rows(
                    from,
                    n.hi,
                    indent,
                    |e, n| if n == 0 { e.item_rule(id, indent) } else { None },
                );
                self.front(out, *last, id, from, indent);
                let hi = if it.form == Form::MacroCall && self.ast.src[n.hi as usize - 1] != b';' {
                    self.ast.get(it.value).hi
                } else {
                    n.hi
                };
                let t = match t {
                    Some(t) if it.form == Form::MacroCall => self.kept(n.lo, hi, t),
                    t => t,
                };
                match t {
                    Some(t) => out.extend_from_slice(self.buf.get(t)),
                    None => {
                        let t = self.unchanged(from, hi, indent);
                        out.extend_from_slice(self.buf.get(t).trim_ascii());
                    }
                }
                *last = hi;
            }
        }
    }

    /// The gap in front of an item. `blank_lines_lower_bound` counts between items, not behind the attributes of one.
    fn front(&self, out: &mut Vec<u8>, last: u32, id: Id, lo: u32, indent: Indent) {
        let gap = self.ast.text(last, lo);
        let is_own = self.ast.lo(id) < last && gap.trim_ascii().is_empty() && newlines(gap) < 2;
        self.gap(out, if is_own { lo } else { last }, lo, indent);
    }

    /// An item without a body that the visitor writes.
    fn item_rule(&mut self, id: Id, indent: Indent) -> R {
        let n = self.ast.get(id);
        let it = *self.ast.item_of(id);
        match it.form {
            Form::Fn => {
                let t = self.required_fn(id, indent, false);
                self.held_item(id, indent, t)
            }
            Form::Use | Form::ExternCrate => {
                let mut hi = n.hi;
                self.group(&[id], it.form, self.ast.lo(id), &mut hi, indent)
            }
            Form::MacroCall => {
                let t = self.mac(it.value, Shape::indented(self.cfg.max, indent).saturating_sub_width(1))?;
                let brace = self.ast.src[self.ast.get(it.value).a as usize] == b'{';
                Some(self.buf.cat(&[P::T(t), P::S(if brace { "" } else { ";" })]))
            }
            Form::ConstBlock => {
                let block = indent.block_only();
                let t = self.expr(it.body, Shape::legacy(self.cfg.max.saturating_sub(indent.block), block))?;
                // rustfmt removes the visibility, which an attribute can read.
                let vis = self.vis(it.vis);
                Some(self.buf.cat(&[P::T(vis), P::T(t)]))
            }
            Form::MacroDef => self.macro_def(id, indent),
            Form::Opaque => {
                self.lost = true;
                Some(self.source(id))
            }
            _ => self.item_text(id, indent),
        }
    }

    /// `visit_fn`: a function with a body.
    fn visit_fn(&mut self, out: &mut Vec<u8>, last: &mut u32, id: Id, indent: Indent) {
        let n = self.ast.get(id);
        let it = *self.ast.item_of(id);
        let b = self.ast.get(it.body);
        let at = indent.width();
        let options = self.cfg.options;
        let next_row = options.brace_style == ItemBrace::AlwaysNextLine;
        let brace = match options.brace_style {
            _ if self.one_row_where(it.preds) => Brace::Same,
            ItemBrace::SameLineWhere if it.preds != NONE => Brace::Next,
            _ if next_row => Brace::Next,
            _ => Brace::Same,
        };
        let (mut force, mut wide) = (false, false);
        let header = self.own_rows(n.lo, b.a, indent, |e, free| {
            let h = if free == 0 {
                e.fn_base(id, indent, b.a, brace)
            } else {
                None
            };
            wide |= !e.kept_by_rustfmt && h.is_none();
            force = h?.2;
            Some(h?.0)
        });
        if let Some(t) = header {
            let t = self.held_header(id, b.a, indent, t);
            self.front(out, *last, id, n.lo, indent);
            out.extend_from_slice(self.buf.get(t));
            if let Some(body) = self.one_row_body(it.body, t, indent) {
                out.extend_from_slice(self.buf.get(body));
                *last = n.hi;
                return;
            }
            // When rustfmt keeps a header, it removes the space in front of the brace. It moves a brace on its own row
            // to the first column.
            if brace == Brace::Next || next_row || force || !(wide && at > 0) && !self.brace_fits(t, indent) {
                // A header can end with a new row. rustfmt then writes a row of spaces in front of the brace.
                out.truncate(out.trim_ascii_end().len());
                row(out, indent, self.cfg);
            } else if !wide {
                out.push(b' ');
            }
        } else {
            // The header stays in the gap.
            let gap = out.len();
            self.missing(out, *last, b.a, indent);
            let end = gap + out[gap..].trim_ascii_end().len();
            if out[end..].contains(&b'\n') {
                let own_row = brace == Brace::Next || at == 0 || contains(last_line(&out[..end]), b"//");
                out.truncate(end);
                if own_row {
                    row(out, indent, self.cfg);
                }
            }
        }
        self.visit_block(out, it.body, indent, false);
        *last = n.hi;
    }

    /// `single_line_fn`: the space and the body behind a header, when both fit on its row.
    fn one_row_body(&mut self, body: Id, header: Text, indent: Indent) -> R {
        let s = self.buf.get(header);
        if s.contains(&b'\n') || contains(s, b"//") || self.ast.has_inner_attr(body) {
            return None;
        }
        let room = self.cfg.max.checked_sub(indent.width() + s.len())?;
        let options = self.cfg.options;
        if options.empty_item_single_line && self.is_empty_block(body) && room >= 3 {
            return Some(self.buf.cat(&[P::S(" {}")]));
        }
        let b = self.ast.get(body);
        let ast = self.ast;
        let [st] = ast.kids(body) else { return None };
        if !options.fn_single_line || ast.has_comment(b.lo, b.hi) {
            return None;
        }
        let t = self.stmt(*st, Shape::indented(self.cfg.max, indent), true)?;
        (!self.buf.is_multi(t) && t.len() + 5 <= room).then(|| self.buf.cat(&[P::S(" { "), P::T(t), P::S(" }")]))
    }

    /// The header of a module with the open brace. rustfmt removes its comments.
    fn open_header(&mut self, out: &mut Vec<u8>, id: Id, open: u32, t: Text, indent: Indent) {
        let t = self.held_header(id, open, indent, t);
        out.extend_from_slice(self.buf.get(t));
        let next = self.cfg.options.brace_style == ItemBrace::AlwaysNextLine;
        if next && self.ast.item_of(id).form == Form::Mod || ends_in_line_comment(self.buf.get(t)) {
            row(out, indent, self.cfg);
        } else {
            out.push(b' ');
        }
        out.push(b'{');
    }

    /// `format_mod`.
    fn visit_mod(&mut self, out: &mut Vec<u8>, last: &mut u32, id: Id, indent: Indent) {
        let n = self.ast.get(id);
        let it = *self.ast.item_of(id);
        *last = n.hi;
        if it.close == 0 {
            let words = self.words(&it);
            let t = self
                .buf
                .cat(&[P::T(words), P::S("mod "), P::R(it.name.0, it.name.1), P::S(";")]);
            let t = self.held_header(id, n.hi, indent, t);
            out.extend_from_slice(self.buf.get(t));
            return;
        }
        let words = self.words(&it);
        let t = self.buf.cat(&[P::T(words), P::S("mod "), P::R(it.name.0, it.name.1)]);
        self.open_header(out, id, it.open, t, indent);
        if self.ast.text(it.open + 1, it.close - 1).trim_ascii().is_empty() {
            out.push(b'}');
            return;
        }
        let ast = self.ast;
        let inner = indent.deeper(self.cfg.tab);
        let mut end = it.open + 1;
        self.inner_attrs(out, &mut end, id, inner);
        self.visit_items(out, &mut end, ast.kids(id), inner);
        self.close(out, end, it.close - 1, inner, false);
    }

    /// `format_foreign_mod`.
    fn visit_foreign(&mut self, out: &mut Vec<u8>, last: &mut u32, id: Id, indent: Indent) {
        let n = self.ast.get(id);
        let it = *self.ast.item_of(id);
        let words = self.words(&it);
        let t = words.cut(1);
        self.open_header(out, id, it.open, t, indent);
        *last = n.hi;
        let ast = self.ast;
        if n.kids.len != 0 || ast.has_comment(it.open, it.close) || ast.has_inner_attr(id) {
            let inner = indent.deeper(self.cfg.tab);
            let mut end = it.open + 1;
            for item in ast.kids(id) {
                let (lo, hi) = (ast.lo(*item), ast.get(*item).hi);
                let t = self.foreign_item(*item, inner);
                self.gap(out, end, lo, inner);
                match t {
                    Some(t) => out.extend_from_slice(self.buf.get(t)),
                    None => out.extend_from_slice(ast.text(lo, hi).trim_ascii()),
                }
                end = hi;
            }
            self.gap_no_indent(out, end, it.close - 1, inner);
            indent.push(out, self.cfg.hard);
        }
        out.push(b'}');
    }

    /// The items of a trait or an implementation.
    pub(crate) fn item_body(&mut self, id: Id, indent: Indent, inner_attrs: bool) -> Text {
        let it = *self.ast.item_of(id);
        let ast = self.ast;
        let mut out = Vec::new();
        let mut last = it.open + 1;
        if inner_attrs {
            self.inner_attrs(&mut out, &mut last, id, indent);
        }
        // A header without a layout gives the items behind it no other rules.
        let kept = core::mem::replace(&mut self.kept_by_rustfmt, false);
        self.visitor(|e| {
            for item in ast.kids(id) {
                e.visit_item(&mut out, &mut last, *item, indent, true);
            }
        });
        self.kept_by_rustfmt = kept;
        self.missing(&mut out, last, it.close - 1, indent);
        self.buf.bytes(out.trim_ascii())
    }
}
