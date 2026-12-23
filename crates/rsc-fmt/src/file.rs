//! Files, modules and the bodies of traits and implementations: the visitor that places items and the gaps between
//! them, functions, and groups of imports.

use crate::ast::{Form, Id, NONE, Role};
use crate::blocks::{newlines, pad, row};
use crate::items::Brace;
use crate::lists::{Format, Tactic, ends_in_line_comment};
use crate::shape::{Indent, Shape};
use crate::text::{P, Text, contains, last_line, pos};
use crate::{Engine, R};
use alloc::vec::Vec;

impl<'a> Engine<'a> {
    /// The text of the file. Nothing when the engine used its budget.
    pub(crate) fn format_file(&mut self, file: Id) -> Option<Vec<u8>> {
        let ast = self.ast;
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
        let rows = |e: &mut Self, out: &mut Vec<u8>, last: &mut u32| {
            e.inner_attrs(out, last, file, indent);
            e.visit_items(out, last, ast.kids(file), indent);
            e.gap(out, *last, hi, 0);
            *last = hi;
        };
        if !self.exact && self.is_read(file) {
            self.read_rows(&mut out, &mut last, (pos(blank), hi), NONE, 0, &rows);
        } else {
            rows(self, &mut out, &mut last);
        }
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
            let mut end = i + 1;
            while end < items.len() && self.group_form(items[end]) == Some(form) {
                let (lo, hi) = (self.ast.get(items[end - 1]).hi, self.ast.lo(items[end]));
                if newlines(self.ast.text(lo, hi)) > 1 {
                    break;
                }
                end += 1;
            }
            let group = &items[i..end];
            let (lo, mut hi) = (self.ast.lo(group[0]), self.ast.get(group[group.len() - 1]).hi);
            let mark = self.mark();
            let t = self.group(group, form, lo, &mut hi, indent);
            self.push_rewrite(out, last, lo, hi, t, indent);
            self.release(mark);
            i = end;
        }
    }

    /// `push_rewrite`: the gap and the text, or the source.
    fn push_rewrite(&mut self, out: &mut Vec<u8>, last: &mut u32, lo: u32, hi: u32, t: R, indent: Indent) {
        self.gap(out, *last, lo, indent.width());
        match t {
            Some(t) => out.extend_from_slice(self.buf.get(t)),
            None => out.extend_from_slice(self.ast.text(lo, hi).trim_ascii()),
        }
        *last = hi;
    }

    /// `rewrite_reorderable_or_regroupable_items`. The group takes the comment behind its last item when that item
    /// moves.
    fn group(&mut self, items: &[Id], form: Form, lo: u32, hi: &mut u32, indent: Indent) -> R {
        let shape = Shape::indented(self.cfg.max, indent);
        let mut order: Vec<usize> = (0..items.len()).collect();
        let mut texts = Vec::with_capacity(items.len());
        if form == Form::Use {
            let trees: Vec<_> = items
                .iter()
                .map(|i| self.use_tree(self.ast.item_of(*i).value))
                .collect();
            let at = shape.offset_left(4)?.sub_width(1)?;
            for (tree, id) in trees.iter().zip(items) {
                let mut t = self.import(*id, tree, at)?;
                if self.keep_order || self.exact || self.is_read(*id) {
                    let n = self.ast.get(*id);
                    t = self.marked(n.lo, n.hi, t).unwrap_or_else(|| self.source(*id));
                }
                texts.push(Some(self.with_rows(*id, t, at)?));
            }
            if !self.keep_order && !self.exact {
                order.sort_by(|a, b| trees[*a].order(&trees[*b], self.cfg.e24));
            }
        } else {
            for id in items {
                texts.push(Some(self.declaration(*id, shape)?));
            }
            // A new order of modules can change the meaning of the crate. They keep their places.
            if form == Form::ExternCrate && !self.keep_order && !self.exact {
                let key = |i: usize| {
                    let it = self.ast.item_of(items[i]);
                    let name = self.ast.text(it.name.0, it.name.1);
                    (name, (it.abi.0 != it.abi.1).then(|| self.ast.text(it.abi.0, it.abi.1)))
                };
                order.sort_by(|a, b| key(*a).cmp(&key(*b)));
            }
        }
        // An import ends in front of its semicolon, so that a comment there goes behind it.
        let end = |i: Id| {
            self.ast
                .get(if form == Form::Use {
                    self.ast.item_of(i).value
                } else {
                    i
                })
                .hi
        };
        if items.len() == 1 && !self.ast.has_comment(end(items[0]), *hi) {
            return texts[0];
        }
        // The next comment needs its own row when a line comment goes behind the semicolon.
        let front = self.ast.text(end(items[items.len() - 1]), *hi);
        let moved = front.ends_with(b";") && ends_in_line_comment(front[..front.len() - 1].trim_ascii_end());
        if order.last() != Some(&(items.len() - 1)) || moved {
            *hi = self.ast.row_comments(*hi);
        }
        let spans: Vec<(u32, u32)> = items.iter().map(|i| (self.ast.lo(*i), end(*i))).collect();
        let list = self.itemize(&spans, &texts, lo, *hi, "", ";");
        let list: Vec<_> = order.iter().map(|i| list[*i]).collect();
        let mut f = Format::new(shape, Tactic::Vertical);
        f.sep = "";
        f.align = false;
        self.write_list(&list, &f)
    }

    /// `mod x;` and `extern crate x;` with their attributes.
    fn declaration(&mut self, id: Id, shape: Shape) -> R {
        self.read(id, |e| e.declaration_here(id, shape))
    }

    fn declaration_here(&mut self, id: Id, shape: Shape) -> R {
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

    /// `rewrite_attrs`: an item with its attributes in the rows above it.
    fn with_rows(&mut self, id: Id, t: Text, shape: Shape) -> R {
        let (rows, end) = self.attrs_of(id, false, shape)?;
        if rows.is_empty() {
            return Some(t);
        }
        self.combine(rows, t, end, self.ast.get(id).lo, shape, false)
    }

    /// `visit_item` and `visit_assoc_item`.
    pub(crate) fn visit_item(&mut self, out: &mut Vec<u8>, last: &mut u32, id: Id, indent: Indent, member: bool) {
        if self.steps == 0 {
            return;
        }
        let mark = self.mark();
        let names = (self.skip_macros.len(), self.skip_attrs.len());
        if !member && !self.ast.attrs.is_empty() {
            self.add_skips(id);
            let body = self.ast.item_of(id).body;
            if body != NONE {
                self.add_skips(body);
            }
        }
        let body = self.ast.item_of(id).body;
        let skipped = self.skipped(id) || body != NONE && self.skipped(body);
        if self.exact || skipped || !self.item_is_read(id) {
            self.visit_item_here(out, last, id, indent, member);
        } else {
            let span = (self.ast.lo(id), self.ast.get(id).hi);
            let free = self.free_list(id);
            let outer = core::mem::replace(&mut self.free, free);
            self.read_rows(out, last, span, free, indent.width(), &|e, out, last| {
                e.visit_item_here(out, last, id, indent, member);
            });
            self.free = outer;
        }
        self.skip_macros.truncate(names.0);
        self.skip_attrs.truncate(names.1);
        self.release(mark);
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
        let at = indent.width();
        match it.form {
            Form::Fn if it.body != NONE => self.visit_fn(out, last, id, indent),
            Form::Mod => {
                self.gap(out, *last, n.lo, at);
                self.visit_mod(out, last, id, indent);
            }
            Form::Foreign => {
                self.gap(out, *last, n.lo, at);
                self.visit_foreign(out, last, id, indent);
            }
            _ => {
                let from = if grouped { lo } else { n.lo };
                let t = self.item_rule(id, indent).or_else(|| {
                    self.wide_stmt(
                        from,
                        n.hi,
                        at,
                        |e, n| if n == 0 { e.item_rule(id, indent) } else { None },
                    )
                });
                self.gap(out, *last, from, at);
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
                        let t = self.unchanged(from, hi, at);
                        out.extend_from_slice(self.buf.get(t).trim_ascii());
                    }
                }
                *last = hi;
            }
        }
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
                let block = Indent::new(indent.block);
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
        let brace = if it.preds == NONE { Brace::Same } else { Brace::Next };
        let mut header = self.fn_base(id, indent, b.a, brace).map(|h| (h.0, h.2));
        let wide = header.is_none();
        if wide {
            let mut force = false;
            let t = self.wide_stmt(n.lo, b.a, at, |e, n| {
                let h = if n == 0 {
                    e.fn_base(id, indent, b.a, brace)?
                } else {
                    return None;
                };
                force = h.2;
                Some(h.0)
            });
            header = t.map(|t| (t, force));
        }
        if let Some((t, force)) = header {
            let t = self.held_header(id, b.a, indent, t);
            self.gap(out, *last, n.lo, at);
            let header = self.buf.get(t);
            out.extend_from_slice(header);
            let row_comment = contains(last_line(header), b"//");
            if !header.contains(&b'\n')
                && !self.ast.has_inner_attr(it.body)
                && self.is_empty_block(it.body)
                && at + header.len() + 3 <= self.cfg.max
                && !row_comment
            {
                out.extend_from_slice(b" {}");
                *last = n.hi;
                return;
            }
            // When rustfmt keeps a header, it removes the space in front of the brace. It moves a brace on its own row
            // to the first column.
            if brace == Brace::Next || force || !(wide && at > 0) && !self.brace_fits(t, indent) {
                // A header can end with a new row. rustfmt then writes a row of spaces in front of the brace.
                out.truncate(out.trim_ascii_end().len());
                row(out, at);
            } else if !wide {
                out.push(b' ');
            }
        } else {
            // The header stays in the gap.
            let gap = out.len();
            self.missing(out, *last, b.a, at);
            let end = gap + out[gap..].trim_ascii_end().len();
            if out[end..].contains(&b'\n') {
                let own_row = brace == Brace::Next || at == 0 || contains(last_line(&out[..end]), b"//");
                out.truncate(end);
                if own_row {
                    row(out, at);
                }
            }
        }
        self.visit_block(out, it.body, indent, false);
        *last = n.hi;
    }

    /// The header of a module with the open brace. rustfmt removes its comments.
    fn open_header(&mut self, out: &mut Vec<u8>, id: Id, open: u32, t: Text, indent: Indent) {
        let t = self.held_header(id, open, indent, t);
        out.extend_from_slice(self.buf.get(t));
        if ends_in_line_comment(self.buf.get(t)) {
            row(out, indent.width());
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
        self.close(out, end, it.close - 1, inner.width(), false);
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
                self.gap(out, end, lo, inner.width());
                match t {
                    Some(t) => out.extend_from_slice(self.buf.get(t)),
                    None => out.extend_from_slice(ast.text(lo, hi).trim_ascii()),
                }
                end = hi;
            }
            self.gap_no_indent(out, end, it.close - 1, inner.width());
            pad(out, indent.width());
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
        self.visitor(|e| {
            for item in ast.kids(id) {
                e.visit_item(&mut out, &mut last, *item, indent, true);
            }
        });
        self.missing(&mut out, last, it.close - 1, indent.width());
        self.buf.bytes(out.trim_ascii())
    }
}
