//! Comments: their rows at a new indentation, and the check that no rule loses one.

use crate::blocks::{newlines, row};
use crate::engine::Rule;
use crate::fill::fill;
use crate::guard::words;
use crate::lists::ends_in_line_comment;
use crate::shape::{Indent, Shape};
use crate::text::{LEXED_AS, P, Text, first_line, last_line, pos, width};
use crate::wide::blanks;
use crate::{Cfg, Engine, R};
use alloc::vec;
use alloc::vec::Vec;
use core::iter::from_fn;
use core::ops::Range;
use rsc_syntax::ast::{Id, K, NONE, is_doc};
use rsc_syntax::{Doc, Kind, Token, lex};

/// The nodes that can try to take a comment.
const MOST_TRIES: usize = 6;

/// Has the node a row of its own? A comment does not leave it.
fn is_row(kind: K) -> bool {
    use K::{Arm, FieldBase, FieldDef, FieldInit, FnParam, GenParam, Param, PatField, Pred, SelectArm, Variant};
    matches!(
        kind,
        K::StLet | K::StExpr | K::StItem | K::StMac | Arm | FieldInit | FieldBase | PatField | SelectArm
    ) || matches!(kind, Param | FnParam | GenParam | Pred | FieldDef | Variant)
}

/// `rewrite_comment` of rustfmt: trim each row and place it at the indentation, or give the text new rows.
///
/// `identify_comment`: each group of rows has its own rule. `ends_row` tells that no code follows in the last row.
pub(crate) fn rows(orig: &[u8], ends_row: bool, shape: Shape, cfg: Cfg) -> Vec<u8> {
    let indent = shape.indent;
    let mut out = Vec::with_capacity(orig.len() + indent.width());
    let mut rest = orig.trim_ascii_start();
    while !rest.is_empty() {
        let block = rest.starts_with(b"/*");
        let (mut end, bare) = if block { block_group(rest) } else { line_group(rest) };
        let group = &rest[..end];
        let filled = fill(group, 0, ends_row, shape, cfg, &mut out);
        if let Some(filled) = filled {
            end = filled;
        } else if block && bare {
            let kept = keep_layout(group, indent, cfg);
            out.extend_from_slice(kept.as_deref().unwrap_or_else(|| group.trim_ascii_end()));
        } else {
            light_rows(group, indent, !block, cfg, &mut out);
        }
        let next = rest[end..].trim_ascii_start();
        let front = &rest[..rest.len() - next.len()];
        rest = next;
        if !rest.is_empty() {
            out.push(b'\n');
            // Rustfmt removes the blank row behind a block comment.
            if (!block || filled.is_some()) && newlines(&front[front.trim_ascii_end().len()..]) > 1 {
                out.push(b'\n');
            }
            indent.push(&mut out, cfg.hard);
        }
    }
    out
}

/// The rows in front of a blank row or of a block comment. Is there a blank row?
fn line_group(s: &[u8]) -> (usize, bool) {
    let mut end = 0;
    for l in s.split_inclusive(|b| *b == b'\n') {
        let text = l.trim_ascii_start();
        if text.is_empty() {
            return (end, true);
        }
        if end > 0 && text.starts_with(b"/*") {
            break;
        }
        end += l.len();
    }
    (end, false)
}

/// The rows of block comments up to the last close mark. Is there a row without a mark at its start?
fn block_group(s: &[u8]) -> (usize, bool) {
    let mut marks = s.windows(2).filter(|w| *w == b"*/").count();
    let (mut end, mut bare) = (0, false);
    for l in s.split_inclusive(|b| *b == b'\n') {
        let mut text = l.strip_suffix(b"\n").unwrap_or(l).trim_ascii_start();
        bare |= !(text.starts_with(b"*") || text.starts_with(b"//") || text.starts_with(b"/*"));
        if end == 0 {
            let open = text.starts_with(b"/**") && !text.starts_with(b"/**/") || text.starts_with(b"/*!");
            text = &text[if open { 3 } else { 2 }..];
        }
        end += l.len();
        if text.ends_with(b"*/") {
            marks -= 1;
            if marks == 0 {
                break;
            }
        }
    }
    (end, bare)
}

/// `light_rewrite_comment`: each row at the indentation, with one more space in front of a `*`.
/// Two spaces at the end of a doc row are a line break in Markdown.
fn light_rows(group: &[u8], indent: Indent, line: bool, cfg: Cfg, out: &mut Vec<u8>) {
    let group = group.strip_suffix(b"\n").unwrap_or(group);
    for (i, l) in group.split(|b| *b == b'\n').enumerate() {
        if i > 0 {
            out.push(b'\n');
            indent.push(out, cfg.hard);
        }
        let text = l.trim_ascii_start();
        if text.starts_with(b"*") {
            out.push(b' ');
        }
        // `trim_end_unless_two_whitespaces`.
        let keep = line && is_doc(text) && text.ends_with(b"  ");
        out.extend_from_slice(if keep { text } else { text.trim_ascii_end() });
    }
}

/// The length of the block comment at the start of `s`.
pub(crate) fn block_end(s: &[u8]) -> usize {
    let mut depth = 0usize;
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with(b"/*") {
            depth += 1;
            i += 2;
        } else if s[i..].starts_with(b"*/") {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    s.len()
}

/// What a byte is a part of. `Open` is the first byte of a string, and `Quoted` is a string in a comment. The manifest of
/// a script is `Raw` text between its fences.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Code,
    Open,
    Text,
    Raw,
    Comment,
    Quoted,
    Doc,
}

/// With `moves_docs`, block documentation has the classes of another comment.
fn classes(s: &[u8], moves_docs: bool) -> Vec<Class> {
    let mut found = vec![Class::Code; s.len()];
    if !s.contains(&b'"')
        && !s
            .windows(3)
            .any(|w| matches!(w, b"///" | b"//!" | b"/**" | b"/*!" | b"---"))
    {
        return found;
    }
    let mut at = 0;
    for token in lex(s, LEXED_AS) {
        let (lo, hi) = (at, token.range.end);
        at = hi;
        let text = &s[lo..hi];
        match token.kind {
            Kind::Literal(_) => {
                let Some(quote) = text.iter().position(|b| *b == b'"') else {
                    continue;
                };
                let raw = text[..quote].contains(&b'r');
                let open = lo + text[..quote].iter().position(|b| *b == b'r').unwrap_or(quote);
                found[lo + quote..hi].fill(if raw { Class::Raw } else { Class::Text });
                found[open..=lo + quote].fill(Class::Open);
            }
            Kind::Frontmatter if token.error.is_none() => {
                found[lo + first_line(text).len()..hi - last_line(text).len()].fill(Class::Raw);
            }
            Kind::LineComment(Doc::None) => found[lo..hi].fill(Class::Comment),
            Kind::LineComment(_) => found[lo..hi].fill(Class::Doc),
            Kind::BlockComment(doc) if doc != Doc::None && !moves_docs => found[lo..hi].fill(Class::Doc),
            Kind::BlockComment(_) => {
                found[lo..hi].fill(Class::Comment);
                // A string can hold a whole comment. The end of an outer comment also ends the string.
                let (mut quoted, mut inner) = (false, 0usize);
                for i in lo + 2..hi {
                    let close = s[i..].starts_with(b"*/");
                    if quoted && !(close && inner == 0) {
                        found[i] = Class::Quoted;
                    }
                    if s[i] == b'"' {
                        (quoted, inner) = (!quoted, 0);
                    } else if quoted && s[i..].starts_with(b"/*") {
                        inner += 1;
                    } else if close {
                        quoted &= inner > 0;
                        inner = inner.saturating_sub(1);
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// The rows of `s`, and whether each row starts inside a string or a documentation comment.
/// Style 2024 also keeps a string in a comment. With `format_strings`, the row behind a `\` moves with the code.
pub(crate) fn string_rows(s: &[u8], cfg: Cfg) -> impl Iterator<Item = (bool, &[u8])> {
    let class = classes(s, false);
    let mut at = 0;
    s.split(|b| *b == b'\n').map(move |row| {
        let front = if at == 0 { Class::Code } else { class[at - 1] };
        let moves = cfg.options.format_strings && s[..at].ends_with(b"\\\n");
        at += row.len() + 1;
        let kept = match front {
            Class::Text => !moves,
            Class::Raw | Class::Doc => true,
            Class::Quoted => cfg.e24,
            _ => false,
        };
        (kept, row)
    })
}

/// Does a row of `s` end with a space? A documentation comment can end with one.
pub(crate) fn has_loose_end(s: &[u8]) -> bool {
    let loose = |row: &[u8]| row.last().is_some_and(u8::is_ascii_whitespace);
    if !s.split(|b| *b == b'\n').any(loose) {
        return false;
    }
    let class = classes(s, false);
    let mut at = 0;
    s.split(|b| *b == b'\n').any(|row| {
        at += row.len() + 1;
        loose(row) && class[at - 2] != Class::Doc
    })
}

/// `s` without the spaces at the ends of its rows. Strings and documentation comments keep theirs.
pub(crate) fn trim_rows(s: &[u8]) -> Vec<u8> {
    let class = classes(s, false);
    let mut out = Vec::with_capacity(s.len());
    let mut at = 0;
    for row in s.split_inclusive(|b| *b == b'\n') {
        let text = row.strip_suffix(b"\n").unwrap_or(row);
        let last = text.len().checked_sub(1).map(|i| class[at + i]);
        let kept = matches!(last, Some(Class::Text | Class::Raw | Class::Doc));
        out.extend_from_slice(if kept { text } else { text.trim_ascii_end() });
        out.extend_from_slice(&row[text.len()..]);
        at += row.len();
    }
    out
}

/// `trim_left_preserve_layout`: move all rows by the same number of columns, so that the leftmost row is at `indent`.
/// A row that starts inside a string or a documentation comment keeps its bytes, because a macro can read its spaces.
/// When such a row is left of `indent`, the leftmost of the other rows is one step behind `indent`. rustfmt measures
/// from the row that stays, so it moves the others again in each pass. Nothing when no row tells the columns.
pub(crate) fn keep_layout(orig: &[u8], indent: Indent, cfg: Cfg) -> Option<Vec<u8>> {
    let (indent, e24) = (indent.width(), cfg.e24);
    let class = classes(orig, orig.starts_with(b"/*"));
    let body = orig.strip_suffix(b"\n").unwrap_or(orig);
    let rows: Vec<&[u8]> = body.split(|b| *b == b'\n').collect();
    let prefix = |l: &[u8]| blanks(l, cfg.tab);
    let mut least = None;
    let mut kept = None;
    let mut fixed = vec![true; rows.len()];
    let mut veto = false;
    let mut at = rows[0].len() + 1;
    for i in 1..rows.len() {
        let l = rows[i];
        let end = at + l.len();
        let first = class.get(at).copied().unwrap_or(Class::Code);
        let closed = end < orig.len();
        let last = class[if closed { end } else { end - 1 }];
        let doc = class[at - 1] == Class::Doc;
        at = end + 1;
        let in_text = |c| matches!(c, Class::Open | Class::Text | Class::Raw);
        // `LineClasses`: a row that starts or ends a string is not in the string.
        let edge = closed
            && (first == Class::Code && in_text(last)
                || in_text(first) && last == Class::Code
                || first == Class::Comment && last == Class::Quoted
                || first == Class::Quoted && last == Class::Comment);
        let now = !edge && (in_text(last) || e24 && last == Class::Quoted) && !l.ends_with(b"\\");
        fixed[i] = doc || veto || now || matches!(first, Class::Text | Class::Raw);
        veto = now;
        let string = in_text(last) && !(edge && first == Class::Code)
            || edge && in_text(first)
            || e24 && (last == Class::Quoted && !edge || edge && first == Class::Quoted);
        if !string && !doc && !l.trim_ascii().is_empty() {
            let min = if fixed[i] { &mut kept } else { &mut least };
            *min = Some(prefix(l).min(min.unwrap_or(usize::MAX)));
        }
    }
    let (min, indent) = match (least, kept) {
        (Some(least), Some(kept)) if kept < indent => (least, indent + cfg.tab),
        (Some(least), Some(kept)) if kept == indent => (least.min(kept), indent),
        (least, kept) => (least.or(kept)?, indent),
    };
    let mut out = Vec::with_capacity(orig.len() + 64);
    at = 0;
    for (i, l) in rows.into_iter().enumerate() {
        let doc = l
            .len()
            .checked_sub(1)
            .is_some_and(|last| class[at + last] == Class::Doc);
        at += l.len() + 1;
        let text = if doc { l } else { l.trim_ascii_end() };
        if i == 0 {
            out.extend_from_slice(text);
            continue;
        }
        out.push(b'\n');
        if fixed[i] {
            out.extend_from_slice(l);
        } else if !text.is_empty() {
            Indent::of(indent + prefix(l).saturating_sub(min), cfg.hard).push(&mut out, cfg.hard);
            out.extend_from_slice(text.trim_ascii_start());
        }
    }
    Some(out)
}

/// The comments between a part and the one in front of it, with an operator between the two.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Notes {
    /// Behind the first part: the comments at the end of its row, then those on rows of their own.
    pub(crate) before: Text,
    /// In front of the second part, on its row.
    pub(crate) after: Text,
    /// The second part starts a row.
    pub(crate) breaks: bool,
}

impl<'a> Engine<'a> {
    /// The comments in front of each part of a list with the operator `op` between the parts. Empty without a comment.
    pub(crate) fn notes(&mut self, parts: &[Id], op: u8, indent: Indent) -> Vec<Notes> {
        let (first, last) = (parts[0], parts[parts.len() - 1]);
        if !self.ast.has_comment(self.ast.get(first).hi, self.ast.lo(last)) {
            return Vec::new();
        }
        let mut notes = vec![Notes::default()];
        for gap in parts.windows(2) {
            notes.push(self.notes_between(gap[0], gap[1], op, indent));
        }
        notes
    }

    /// The comments between two parts. Each one keeps its place at the end of a row or on a row of its own. `op` is the
    /// first byte of the operator.
    pub(crate) fn notes_between(&mut self, first: Id, second: Id, op: u8, indent: Indent) -> Notes {
        let ast = self.ast;
        let (lo, hi) = (ast.get(first).hi, ast.lo(second));
        if !ast.has_comment(lo, hi) {
            return Notes::default();
        }
        let op = self.after_byte(lo, op);
        let from = ast.comments.partition_point(|c| c.0 < lo);
        let comments = ast.comments[from..].iter().take_while(|c| c.0 < hi);
        // The line ends outside the comments, and those in front of the current comment.
        let inside: usize = comments.clone().map(|c| newlines(ast.text(c.0, c.1))).sum();
        let (all, mut seen, mut at) = (newlines(ast.text(lo, hi)) - inside, 0, lo);
        let (mut behind, mut own, mut front) = (Vec::new(), Vec::new(), Vec::new());
        for &(start, end, _) in comments {
            let space = ast.text(at, start);
            seen += newlines(space);
            let part = match seen {
                _ if self.hangs(start, end) => &mut own,
                0 if all > 0 || end < op => &mut behind,
                _ if seen == all => &mut front,
                _ => &mut own,
            };
            if !part.is_empty() {
                part.extend(space.iter().filter(|b| b.is_ascii_whitespace()));
            }
            part.extend_from_slice(ast.text(start, end));
            at = end;
        }
        let shape = Shape::indented(self.cfg.comment, indent);
        // The next format reads a new row of a comment behind a part as a comment on its own row.
        let mut fixed = self.cfg;
        fixed.options.wrap_comments = false;
        let mut before = Vec::new();
        if !behind.is_empty() {
            before.push(b' ');
            before.extend(rows(&behind, false, shape, fixed));
        }
        if !own.is_empty() {
            row(&mut before, indent, self.cfg);
            before.extend(rows(&own, true, shape, self.cfg));
        }
        let mut after = rows(&front, false, shape, fixed);
        if !after.is_empty() {
            after.push(b' ');
        }
        Notes {
            breaks: before.contains(&b'\n') || ends_in_line_comment(&before),
            before: self.buf.bytes(&before),
            after: self.buf.bytes(&after),
        }
    }

    /// Is there a block comment with more than one row behind other code? Its later rows start in the column of the first.
    pub(crate) fn hangs(&self, lo: u32, hi: u32) -> bool {
        let first = self.ast.comments.partition_point(|c| c.0 < lo);
        let mut comments = self.ast.comments[first..].iter().take_while(|c| c.0 < hi);
        comments.any(|c| self.ast.text(c.0, c.1).contains(&b'\n') && !self.ast.row_front(c.0).trim_ascii().is_empty())
    }

    /// The comment in `lo..hi`, or empty.
    pub(crate) fn missing_comment(&self, lo: u32, hi: u32, shape: Shape) -> Vec<u8> {
        if lo >= hi || !self.ast.has_comment(lo, hi) {
            return Vec::new();
        }
        rows(self.ast.text(lo, hi).trim_ascii(), false, shape, self.cfg)
    }

    /// `combine_strs_with_missing_comments`: join two texts with the comments between them.
    pub(crate) fn combine(&mut self, prev: Text, next: Text, lo: u32, hi: u32, shape: Shape, extend: bool) -> R {
        let indent = shape.indent;
        let missing = self.missing_comment(lo, hi, shape);
        let prev_multi = self.buf.is_multi(prev);
        let next_multi = self.buf.is_multi(next);
        let first_sep = if prev.is_empty() || next.is_empty() || self.buf.trimmed_last_width(prev) == 0 {
            ""
        } else {
            " "
        };
        let mut one_line = self.buf.last_width(prev) + self.buf.first_width(next) + first_sep.len();
        if missing.is_empty() {
            if extend && one_line <= shape.width {
                return Some(self.buf.cat(&[P::T(prev), P::S(first_sep), P::T(next)]));
            }
            if prev.is_empty() {
                return Some(next);
            }
            return Some(self.buf.cat(&[P::T(prev), P::N(indent), P::T(next)]));
        }
        let snippet = self.ast.text(lo, hi);
        let end = snippet.iter().position(|b| *b == b'/').unwrap_or(snippet.len());
        let same_row = !snippet[..end].contains(&b'\n');
        one_line -= first_sep.len();
        let missing = self.buf.bytes(&missing);
        let sep1 = if prev.is_empty() {
            P::S("")
        } else {
            let w = self.buf.last_width(prev) + self.buf.first_width(missing) + 1;
            if same_row && w <= shape.width {
                P::S(" ")
            } else {
                P::N(indent)
            }
        };
        // rustfmt looks only at the first comment, so a line comment behind a block comment can hide the next text.
        let comment = self.buf.get(missing);
        let line_comment = comment.starts_with(b"//") || ends_in_line_comment(comment);
        let one_row = same_row && !line_comment && !prev_multi && !next_multi && !self.buf.is_multi(missing);
        let sep2 = match sep1 {
            _ if next.is_empty() => P::S(""),
            P::S(sep) if one_row && one_line + missing.len() + sep.len() < shape.width => P::S(" "),
            _ => P::N(indent),
        };
        Some(self.buf.cat(&[P::T(prev), sep1, P::T(missing), sep2, P::T(next)]))
    }

    /// Restore a missing header comment only between the same two tokens. Stop at the body or a changed token.
    pub(crate) fn header_comments(&mut self, lo: u32, hi: u32, indent: Indent, t: Text) -> Text {
        use crate::tokens::words;
        if self.flat_mode || !self.ast.has_comment(lo, hi) || self.has_comments(lo, hi, &self.real(t)) {
            return t;
        }
        let (source, layout) = (self.ast.text(lo, hi), self.buf.get(t));
        let (mut old, mut new) = (0, 0);
        let mut gaps = Vec::new();
        for ((_, a), (_, b)) in words(source, self.edition).zip(words(layout, self.edition)) {
            let token = &source[a.clone()];
            // The type and its colon own their comments.
            if token != &layout[b.clone()] || matches!(token, b"{" | b"=" | b";" | b":") {
                break;
            }
            if old != 0
                && self.ast.has_comment(lo + pos(old), lo + pos(a.start))
                && layout[new..b.start].trim_ascii().is_empty()
            {
                gaps.push((lo + pos(old), lo + pos(a.start), new..b.start));
            }
            (old, new) = (a.end, b.end);
        }
        let mut parts = Vec::new();
        let mut start = 0;
        for (a, b, gap) in gaps {
            let front = t.prefix(gap.start).skip(start);
            let (with, row) = self.note(front, a, b, Shape::indented(self.cfg.max, indent));
            parts.push(P::T(with));
            start = gap.start;
            if row {
                parts.push(P::N(indent));
                start = gap.end;
            }
        }
        if start == 0 {
            t
        } else {
            parts.push(P::T(t.skip(start)));
            self.buf.cat(&parts)
        }
    }

    /// Does `t` hold all comments of `lo..hi`? A node can take the others in the next run of the item.
    pub(crate) fn keeps_comments(&mut self, lo: u32, hi: u32, t: Text) -> bool {
        let kept = !self.ast.has_comment(lo, hi) || self.has_comments(lo, hi, &self.real(t));
        if !kept && !self.flat_mode {
            self.lost = true;
            let mut loose = self.loose_in(lo, hi, &self.real(t));
            if loose.is_empty() {
                // A rule wrote a comment that a node took, so it is there two times.
                loose.extend(self.adopted.values().filter(|space| lo <= space.0 && space.1 <= hi));
            }
            self.loose.extend(loose);
        }
        kept
    }

    /// The comments of `lo..hi` that no rule outside of the current node writes.
    fn comments_of(&self, lo: u32, hi: u32) -> impl Iterator<Item = &(u32, u32, bool)> {
        let first = self.ast.comments.partition_point(|c| c.0 < lo);
        let comments = self.ast.comments[first..].iter().take_while(move |c| c.0 < hi);
        comments.filter(|c| !self.outside.iter().any(|(_, (lo, hi))| (*lo..*hi).contains(&c.0)))
    }

    /// The spaces between two tokens of `lo..hi` whose comments are not in `text`.
    fn loose_in(&self, lo: u32, hi: u32, text: &[u8]) -> Vec<(u32, u32)> {
        let ast = self.ast;
        let mut found = comments_in(text, ast.quoted_marks).map(|new| &text[new]).peekable();
        let comments: Vec<_> = self.comments_of(lo, hi).collect();
        let spaces = comments.chunk_by(|a, b| ast.text(a.1, b.0).trim_ascii().is_empty());
        let is_loose = |space: &&[&(u32, u32, bool)]| {
            let placed = |c: &&&(u32, u32, bool)| found.next_if(|new| is_same(ast.text(c.0, c.1), new)).is_some();
            space.iter().filter(placed).count() == 0
        };
        let ends = |space: &[&(u32, u32, bool)]| {
            let front = ast.text(lo, space[0].0).trim_ascii_end();
            let behind = ast.text(space[space.len() - 1].1, hi).trim_ascii_start();
            (lo + pos(front.len()), hi - pos(behind.len()))
        };
        spaces.filter(is_loose).map(ends).collect()
    }

    /// The nodes that can take the comments of each space, the best one first: the nodes behind it, in front of it and
    /// around it, then the type behind its colon.
    fn takers(&self, item: Id, spaces: &[(u32, u32)]) -> Vec<Vec<Id>> {
        let mut behind = vec![Vec::new(); spaces.len()];
        let (mut front, mut around, mut typed) = (behind.clone(), behind.clone(), behind.clone());
        let type_of = |space: &(u32, u32)| match self.ast.src[space.1 as usize..].strip_prefix(b":") {
            Some(rest) => space.1 + 1 + pos(rest.len() - rest.trim_ascii_start().len()),
            None => space.0,
        };
        for id in self.ast.item_of(item).first..item {
            let (lo, hi, kind) = (self.ast.lo(id), self.ast.get(id).hi, self.kind(id));
            // The rules of these three can do without the tables.
            let is_written = self.tables.has(id) || matches!(kind, K::Path | K::If | K::Block);
            if is_written && let Ok(at) = spaces.binary_search_by_key(&lo, |space| space.1) {
                behind[at].insert(0, id);
            }
            if is_written && let Ok(at) = spaces.binary_search_by_key(&hi, |space| space.0) {
                front[at].insert(0, id);
            }
            if is_written && let Ok(at) = spaces.binary_search_by_key(&lo, type_of) {
                typed[at].insert(0, id);
            }
            let inside = spaces.partition_point(|space| space.0 <= lo)..spaces.partition_point(|space| space.1 < hi);
            for around in around.get_mut(inside).into_iter().flatten() {
                // The search ends at a row.
                if around.last() != Some(&NONE) && (is_written || is_row(kind)) {
                    around.push(if is_row(kind) { NONE } else { id });
                }
            }
        }
        for (at, all) in behind.iter_mut().enumerate() {
            let rest = [&front[at], &around[at], &typed[at]].into_iter().flatten();
            all.extend(rest.filter(|id| **id != NONE));
            all.truncate(MOST_TRIES);
        }
        behind
    }

    /// Give each space with loose comments to a node. The next run tries another node when the rules do not write the
    /// comments. Is there a change?
    pub(crate) fn adopt(&mut self, item: Id) -> bool {
        let spaces: Vec<_> = core::mem::take(&mut self.loose).into_iter().collect();
        if spaces.is_empty() {
            return false;
        }
        let mut again = false;
        for (space, takers) in spaces.iter().zip(self.takers(item, &spaces)) {
            let (tries, old) = self.tried.get(&space.0).copied().unwrap_or((0, NONE));
            let next = takers.get(tries).copied();
            again |= self.adopted.remove(&old).is_some() || next.is_some();
            if let Some(id) = next {
                self.adopted.entry(id).or_insert(*space);
            }
            self.tried.insert(space.0, (tries + 1, next.unwrap_or(NONE)));
        }
        again
    }

    /// Run the rule of a node that can have a loose comment. A line comment goes in front of the node.
    pub(crate) fn with_adopted(&mut self, id: Id, shape: Shape, rule: Rule<'a>) -> R {
        // The rule can ask for its own node again.
        let Some(space) = self.adopted.remove(&id) else {
            return rule(self, id, shape);
        };
        self.outside.push((id, space));
        let t = self.with_space(id, shape, rule, space);
        self.outside.pop();
        self.adopted.insert(id, space);
        t
    }

    fn with_space(&mut self, id: Id, shape: Shape, rule: Rule<'a>, (lo, hi): (u32, u32)) -> R {
        // The node goes one level deeper when a text stands in front of it on the row.
        let row = if shape.offset > shape.indent.align {
            shape.indent.deeper(self.cfg.tab)
        } else {
            shape.indent
        };
        let column = if self.hangs(lo, hi) { shape.start() } else { row };
        let comment = self.missing_comment(lo, hi, Shape::indented(self.cfg.max, column));
        let behind = self.ast.get(id).hi <= lo;
        let gap = last_line(self.ast.text(lo, hi));
        let ends_row = ends_in_line_comment(&comment) || !behind && gap.trim_ascii().is_empty();
        let comment = self.buf.bytes(&comment);
        if ends_row {
            let end = shape.used_width() + shape.width;
            let t = if self.flat_mode {
                None
            } else {
                rule(self, id, Shape::indented(end, row))
            };
            return Some(self.buf.cat(&[P::T(comment), P::N(row), P::T(t?)]));
        }
        let used = self.buf.trimmed_last_width(comment) + 1;
        if behind {
            let t = rule(self, id, shape.sub_width(used)?)?;
            let comment = self.missing_comment(lo, hi, Shape::indented(self.cfg.max, self.behind(t, shape)));
            let comment = self.buf.bytes(&comment);
            Some(self.buf.cat(&[P::T(t), P::S(" "), P::T(comment)]))
        } else {
            let t = rule(self, id, shape.offset_left(used)?)?;
            Some(self.buf.cat(&[P::T(comment), P::S(" "), P::T(t)]))
        }
    }

    fn has_comments(&self, lo: u32, hi: u32, text: &[u8]) -> bool {
        let mut source = self.comments_of(lo, hi).map(|c| self.ast.text(c.0, c.1));
        let mut found = comments_in(text, self.ast.quoted_marks).map(|new| &text[new]);
        // A comment with new rows can be more than one comment.
        if self.cfg.options.wrap_comments || self.cfg.options.normalize_comments {
            return source.flat_map(letters).eq(found.flat_map(letters));
        }
        source.all(|old| found.next().is_some_and(|new| is_same(old, new))) && found.next().is_none()
    }
}

/// The comments of a text that the rules made. Without a mark of a comment in a literal of the file, each mark starts a
/// comment, and the text needs no lexer.
fn comments_in(text: &[u8], quoted_marks: bool) -> impl Iterator<Item = Range<usize>> {
    let is_comment = |t: &Token| matches!(t.kind, Kind::LineComment(_) | Kind::BlockComment(_));
    // The search for one byte is much faster than the rest.
    let has_mark = text.contains(&b'/') && text.windows(2).any(|w| matches!(w, b"//" | b"/*"));
    let text = if has_mark { text } else { &[] };
    let mut tokens = quoted_marks.then(|| lex(text, LEXED_AS).filter(is_comment));
    let mut at = 0;
    from_fn(move || {
        if let Some(tokens) = &mut tokens {
            return tokens.next().map(|t| t.range);
        }
        loop {
            at += text[at..].iter().position(|b| *b == b'/')?;
            let start = at;
            let rest = &text[at..];
            at += match rest.get(1) {
                Some(b'/') => first_line(rest).len(),
                Some(b'*') => block_end(rest),
                _ => {
                    at += 1;
                    continue;
                }
            };
            return Some(start..at);
        }
    })
}

/// A digest of the comments of an import in any order. An import holds no literal.
pub(crate) fn digest(import: &[u8]) -> u64 {
    comments_in(import, false).fold(0, |sum, at| sum.wrapping_add(words(&import[at])))
}

/// The rows of a text that do not end in a comment.
pub(crate) fn code_rows(text: &[u8], quoted_marks: bool) -> impl Iterator<Item = &[u8]> {
    let mut comments = comments_in(text, quoted_marks).peekable();
    let mut at = 0;
    text.split(|b| *b == b'\n').filter(move |row| {
        let end = at + row.len();
        at = end + 1;
        while comments.next_if(|c| c.end < end).is_some() {}
        // A line comment ends at the line end. A block comment ends behind it.
        !comments
            .peek()
            .is_some_and(|c| c.start < end && (c.end > end || text[c.start..].starts_with(b"//") || end == text.len()))
    })
}

/// Is `new` the comment `old` with other rows?
fn is_same(old: &[u8], new: &[u8]) -> bool {
    old == new || letters(old).eq(letters(new))
}

/// The bytes of a comment that no rule changes. Each new row of a quote gets a `>`.
fn letters(comment: &[u8]) -> impl Iterator<Item = &u8> {
    comment
        .iter()
        .filter(|b| !b.is_ascii_whitespace() && !matches!(b, b'/' | b'*' | b'>'))
}

/// The width of the first row.
pub(crate) fn first_width(s: &[u8]) -> usize {
    width(first_line(s))
}
