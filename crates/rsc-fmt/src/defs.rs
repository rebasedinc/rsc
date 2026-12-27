//! Macro definitions. The body of each branch has the layout of a file or of a function body.

use crate::comments::{has_loose_end, string_rows, trim_rows};
use crate::lists::{Format, Tactic, Trailing};
use crate::shape::{Indent, Shape};
use crate::text::{Buf, LEXED_AS, P, Text, pos};
use crate::tokens::words;
use crate::wide::shift;
use crate::{Cfg, Engine, ImportsGranularity, R};
use alloc::vec::Vec;
use rsc_syntax::ast::{Ast, Id, K};
use rsc_syntax::{Edition, Kind, lex, parse};

/// The layout of `text` as a file with other limits. Nothing when a part of it has no layout.
fn snippet(outer: &mut Engine<'_>, text: &[u8], cfg: Cfg, opaque: &[Vec<u8>]) -> Option<Vec<u8>> {
    outer.steps = outer.steps.saturating_sub(text.len());
    let tree = parse(text, outer.edition);
    if tree.diagnostics().iter().any(|d| d.rejects_parse()) {
        return None;
    }
    let ast = Ast::new(&tree)?;
    let mut e = Engine::new(&ast, cfg, outer.edition);
    e.steps = outer.steps;
    e.depth = outer.depth + 1;
    e.rebound.join(outer.rebound);
    e.exact = outer.exact;
    e.opaque = opaque.to_vec();
    e.definition = true;
    e.in_definition = true;
    let out = e.format_file();
    outer.steps = e.steps;
    let out = out?;
    (!e.lost && !has_loose_end(&out)).then_some(out)
}

/// `format_code_block`: the layout of `text` in a function, without the function. `layout` reads the text of a file.
pub(crate) fn code_block(text: &[u8], cfg: Cfg, layout: impl FnOnce(&[u8]) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let mut s = b"fn main() {\n".to_vec();
    let mut lead = Vec::new();
    Indent::new(cfg.tab).push(&mut lead, cfg.hard);
    for (raw, r) in string_rows(text, cfg) {
        if !raw {
            s.extend_from_slice(&lead);
        }
        s.extend_from_slice(r);
        s.push(b'\n');
    }
    s.push(b'}');
    let out = layout(&s)?;
    let end = out.iter().rposition(|b| *b == b'}')?;
    let end = end - usize::from(out[..end].last().is_some_and(u8::is_ascii_whitespace));
    let mut body = Vec::with_capacity(end);
    for (i, (raw, r)) in string_rows(&out[12.min(end)..end], cfg).enumerate() {
        if i > 0 {
            body.push(b'\n');
        }
        if !raw && r.len() > cfg.max {
            return None;
        }
        let inside = r.strip_prefix(&lead[..]).filter(|text| !raw && !text.is_empty());
        body.extend_from_slice(inside.unwrap_or(r));
    }
    Some(body)
}

/// `s` without the indentation `own` of its rows, so that a part that keeps its source moves with the body.
fn outdent(s: &[u8], own: &[u8], cfg: Cfg) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for (i, (raw, row)) in string_rows(s, cfg).enumerate() {
        if i > 0 {
            out.push(b'\n');
        }
        let text = row.trim_ascii_start();
        if i == 0 || raw || text.is_empty() {
            out.extend_from_slice(row);
        } else {
            shift(&mut out, row, own, Indent::new(0), cfg);
            out.extend_from_slice(text);
        }
    }
    out
}

/// `filtered_str_fits`: comments can be wider.
fn fits(buf: &Buf<'_>, text: &[u8], max: usize, shape: Shape) -> bool {
    let mut rows = Vec::new();
    let mut comment = false;
    let mut at = 0;
    let mut notes = Vec::new();
    for t in lex(text, LEXED_AS) {
        if matches!(t.kind, Kind::BlockComment(_) | Kind::LineComment(_)) {
            notes.push((at, t.range.end));
        }
        at = t.range.end;
    }
    let mut start = 0;
    for r in text.split(|b| *b == b'\n') {
        // The kind of a row is the kind of its end.
        let end = start + r.len();
        comment |= notes.iter().any(|n| n.0 < end && end <= n.1);
        if !comment {
            rows.push(r);
        }
        comment = false;
        start = end + 1;
    }
    let Some((first, rest)) = rows.split_first() else {
        return true;
    };
    buf.columns(first) <= shape.width
        && rest.iter().all(|r| buf.columns(r) <= max)
        && rest
            .last()
            .is_none_or(|r| buf.row_columns(r) <= shape.indent.width() + shape.width)
}

/// `replace_names`: the text with a letter for each `$`, and the names.
fn replace_names(text: &[u8], edition: Edition) -> Option<(Vec<u8>, Vec<&[u8]>)> {
    let mut out = text.to_vec();
    let mut names = Vec::new();
    if !text.contains(&b'$') {
        return Some((out, names));
    }
    let mut tokens = lex(text, edition);
    while let Some(t) = tokens.next() {
        if t.kind != Kind::Punct(b'$') {
            continue;
        }
        // The letter would become a part of the word or literal in front of it, as in `let$name`.
        let touches = |b: &u8| b.is_ascii_alphanumeric() || !b.is_ascii() || matches!(b, b'_' | b'"' | b'\'');
        let name = tokens.next()?;
        if !matches!(name.kind, Kind::Ident | Kind::Keyword)
            || t.range.end != name.range.start
            || text[..t.range.start].last().is_some_and(touches)
        {
            return None;
        }
        out[t.range.start] = b'z';
        names.push(&text[name.range]);
    }
    names.sort_unstable();
    names.dedup();
    // A name can also be a part of another word or of a string.
    let used = |n: &[u8]| {
        let n = &n[..n.iter().position(|b| *b == b'_').filter(|i| *i > 0).unwrap_or(n.len())];
        text.windows(n.len() + 1).any(|w| w[0] == b'z' && &w[1..] == n)
    };
    if names.iter().any(|n| used(n)) {
        return None;
    }
    Some((out, names))
}

fn restore_names(text: &mut [u8], names: &[&[u8]], edition: Edition) {
    if names.is_empty() {
        return;
    }
    let found: Vec<usize> = lex(text, edition)
        .filter(|t| t.kind == Kind::Ident && text[t.range.start] == b'z')
        .filter(|t| names.binary_search(&&text[t.range.start + 1..t.range.end]).is_ok())
        .map(|t| t.range.start)
        .collect();
    for at in found {
        text[at] = b'$';
    }
}

/// The names of a body that can stand for something else than an expression, with their letter for `$`.
fn opaque_names(matcher: &[u8], names: &[&[u8]], edition: Edition) -> Vec<Vec<u8>> {
    let tokens: Vec<_> = words(matcher, edition).collect();
    let expression = |name: &[u8]| {
        tokens.windows(4).any(|w| {
            w[0].0 == Kind::Punct(b'$')
                && &matcher[w[1].1.clone()] == name
                && w[2].0 == Kind::Punct(b':')
                && matches!(
                    &matcher[w[3].1.clone()],
                    b"expr" | b"expr_2021" | b"literal" | b"ident" | b"path" | b"block"
                )
        })
    };
    let other = names.iter().filter(|n| !expression(n));
    other.map(|n| [b"z".as_slice(), n].concat()).collect()
}

impl<'a> Engine<'a> {
    /// Is this expression a name in a macro definition that can stand for something else? Braces around it stay.
    pub(crate) fn is_opaque(&self, x: Id) -> bool {
        if self.opaque.is_empty() || self.kind(x) != K::Path {
            return false;
        }
        let n = self.ast.get(x);
        let s = self.ast.text(n.lo, n.hi);
        self.opaque.iter().any(|name| name == s)
    }

    /// `remove_trailing_white_spaces`: the source without spaces at the ends of its rows.
    fn trimmed(&mut self, lo: u32, hi: u32) -> Text {
        let s = self.ast.text(lo, hi);
        if !s.windows(2).any(|w| matches!(w, b" \n" | b"\t\n")) {
            return Text::source(lo, hi);
        }
        self.buf.bytes(&trim_rows(s))
    }

    /// `rewrite_macro_def`.
    pub(crate) fn macro_def(&mut self, id: Id, indent: Indent) -> R {
        let ast = self.ast;
        let n = ast.get(id);
        let it = *ast.item_of(id);
        let source = self.trimmed(n.lo, n.hi);
        if ast.src[n.hi as usize - 1] == b';' || it.close == 0 {
            return Some(source);
        }
        let Some(t) = self.macro_def_rows(id, indent) else {
            return Some(source);
        };
        if self.exact {
            return Some(self.marked(n.lo, n.hi, t).unwrap_or(source));
        }
        // The compiler reads a definition as Rust, but each name must stay.
        Some(if self.names(t) == self.names(source) { t } else { source })
    }

    /// The number of names in a definition. The value of the field `$a: $a` does not count when the project wants `$a`, and
    /// the names of imports do not count when imports can join.
    fn names(&self, t: Text) -> usize {
        let s = self.buf.get(t);
        let mut names = s.iter().filter(|b| **b == b'$').count();
        let shorthand = self.cfg.options.use_field_init_shorthand;
        let joins = self.cfg.options.imports_granularity != ImportsGranularity::Preserve;
        if names == 0 || !shorthand && !joins {
            return names;
        }
        let words: Vec<_> = words(s, self.edition).map(|(_, r)| &s[r]).collect();
        if shorthand {
            let twice = |w: &&[&[u8]]| matches!(w, [b"$", a, b":", b"$", b] if a == b);
            names -= words.windows(5).filter(twice).count();
        }
        if joins {
            let mut in_import = false;
            for word in words {
                in_import = (in_import || word == b"use") && word != b";";
                names -= usize::from(in_import && word == b"$");
            }
        }
        names
    }

    fn macro_def_rows(&mut self, id: Id, indent: Indent) -> R {
        let ast = self.ast;
        let n = ast.get(id);
        let it = *ast.item_of(id);
        let rules = ast.text(it.keyword.0, it.keyword.1) == b"macro_rules";
        let kids = ast.kids(id);
        let first = kids.first().map_or(it.open, |k| ast.get(*k).lo);
        if ast.has_comment(n.lo, it.name.1) {
            return None;
        }
        let vis = self.vis(it.vis);
        let word = if rules { "macro_rules! " } else { "macro " };
        let head = self.buf.cat(&[P::T(vis), P::S(word), P::R(it.name.0, it.name.1)]);
        if kids.is_empty() {
            let block = self.block_text(it.body, Shape::indented(self.cfg.max, indent), false)?;
            return Some(self.buf.cat(&[P::T(head), P::S(" "), P::T(block)]));
        }
        let multi = rules || kids.len() != 1;
        let at = if multi { indent.deeper(self.cfg.tab) } else { indent };
        let shape = Shape::indented(self.cfg.max, at);
        let mut texts = Vec::with_capacity(kids.len());
        for k in kids {
            texts.push(Some(self.branch(*k, shape, multi)?));
        }
        let spans: Vec<(u32, u32)> = kids.iter().map(|k| (ast.get(*k).lo, ast.get(*k).hi)).collect();
        let from = if multi { it.open + 1 } else { first };
        let items = self.itemize(&spans, &texts, from, n.hi, "}", ";");
        let mut f = Format::new(shape, Tactic::Vertical);
        f.sep = if rules { ";" } else { "" };
        f.trailing = Trailing::Always;
        f.preserve_newline = true;
        let list = self.write_list(&items, &f)?;
        let t = if multi {
            self.buf
                .cat(&[P::T(head), P::S(" {"), P::N(at), P::T(list), P::N(indent), P::S("}")])
        } else {
            self.buf.cat(&[P::T(head), P::T(list)])
        };
        self.keeps_comments(n.lo, n.hi, t).then_some(t)
    }

    /// `MacroBranch::rewrite`.
    fn branch(&mut self, id: Id, shape: Shape, multi: bool) -> R {
        let ast = self.ast;
        let n = ast.get(id);
        if ast.src[n.lo as usize] != b'(' || ast.has_comment(n.a, ast.get(ast.kid(id, 0)).lo) {
            return None;
        }
        let b = ast.get(ast.kid(id, 0));
        let body = ast.text(b.lo + 1, b.hi - 1).trim_ascii_end();
        let first = b.lo + 1 + pos(body.len() - body.trim_ascii_start().len());
        let body = body.trim_ascii_start();
        let block = body.starts_with(b"{");
        let indent = if block {
            shape.indent
        } else {
            shape.indent.deeper(self.cfg.tab)
        };
        let args = self.trimmed(n.lo, n.a);
        if !self.cfg.options.format_macro_bodies {
            let body = self.trimmed(b.lo, b.hi);
            return Some(
                self.buf
                    .cat(&[P::T(args), P::S(if multi { " => " } else { " " }), P::T(body)]),
            );
        }
        let front = if multi { " => {" } else { " {" };
        // A caller can expect the lint for an empty statement.
        if body.iter().all(|b| *b == b';' || b.is_ascii_whitespace()) {
            let empty = self.buf.bytes(body);
            return Some(self.buf.cat(&[P::T(args), P::S(front), P::T(empty), P::S("}")]));
        }
        // A body behind the arrow stands at the indentation of its rule. The last row of the matcher can have another one.
        let row = ast.row_front(first);
        let row = if row.trim_ascii().is_empty() {
            row
        } else {
            ast.row_front(n.lo)
        };
        let body = outdent(body, row, self.cfg);
        let (text, names) = replace_names(&body, self.edition)?;
        let mut opaque = self.opaque.clone();
        opaque.extend(opaque_names(ast.text(n.lo, n.a), &names, self.edition));
        let room = self.cfg.max.checked_sub(indent.width())?;
        let mut cfg = self.cfg.with_max(room);
        let mut out = match snippet(self, &text, cfg, &opaque) {
            Some(out) => out,
            None => {
                cfg = self.cfg.with_max(room + self.cfg.tab);
                code_block(&text, cfg, |text| snippet(self, text, cfg, &opaque))?
            }
        };
        if !fits(&self.buf, &out, cfg.max, shape) {
            return None;
        }
        restore_names(&mut out, &names, self.edition);
        let mut rows = Vec::with_capacity(out.len() * 2);
        for (raw, r) in string_rows(out.trim_ascii_end(), self.cfg) {
            rows.push(b'\n');
            if !raw && !r.is_empty() {
                indent.push(&mut rows, self.cfg.hard);
            }
            rows.extend_from_slice(r);
        }
        let start = self.buf.out.len();
        self.buf.push(P::T(args));
        self.buf.push(P::S(front));
        if block {
            self.buf.out.extend_from_slice(rows.trim_ascii());
        } else {
            self.buf.out.extend_from_slice(&rows);
            self.buf.push(P::N(shape.indent));
        }
        self.buf.push(P::S("}"));
        Some(self.buf.since(start))
    }
}
