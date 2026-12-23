//! Comments: their rows at a new indentation, and the check that no rule loses one.

use crate::lists::ends_in_line_comment;
use crate::shape::Shape;
use crate::text::{LEXED_AS, P, Text, first_line, last_line, width};
use crate::{Engine, R};
use alloc::vec;
use alloc::vec::Vec;
use rsc_syntax::{Doc, Kind, lex};

/// `rewrite_comment` of rustfmt with its default settings: trim each row and place it at the indentation.
///
/// `identify_comment`: each group of rows has its own rule.
pub(crate) fn rows(orig: &[u8], indent: usize, e24: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(orig.len() + indent);
    let mut rest = orig.trim_ascii_start();
    while !rest.is_empty() {
        let block = rest.starts_with(b"/*");
        let (end, bare) = if block { block_group(rest) } else { line_group(rest) };
        let (group, next) = rest.split_at(end);
        match (block && bare).then(|| keep_layout(group, indent, e24)).flatten() {
            Some(t) => out.extend_from_slice(&t),
            None => light_rows(group, indent, !block, &mut out),
        }
        rest = next.trim_ascii_start();
        if !rest.is_empty() {
            out.push(b'\n');
            if bare && !block {
                out.push(b'\n');
            }
            out.resize(out.len() + indent, b' ');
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
fn light_rows(group: &[u8], indent: usize, line: bool, out: &mut Vec<u8>) {
    let group = group.strip_suffix(b"\n").unwrap_or(group);
    for (i, l) in group.split(|b| *b == b'\n').enumerate() {
        if i > 0 {
            out.push(b'\n');
            out.resize(out.len() + indent, b' ');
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

/// Is this comment documentation?
pub(crate) fn is_doc(comment: &[u8]) -> bool {
    match comment {
        [b'/', b'/' | b'*', b'!', ..] => true,
        [b'/', b'/', b'/', rest @ ..] => rest.first() != Some(&b'/'),
        [b'/', b'*', b'*', rest @ ..] => !matches!(rest.first(), Some(b'*' | b'/')),
        _ => false,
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

/// What a byte is a part of. `Open` is the first byte of a string, and `Quoted` is a string in a comment.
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

fn classes(s: &[u8]) -> Vec<Class> {
    let mut found = vec![Class::Code; s.len()];
    if !s.contains(&b'"') && !s.windows(3).any(|w| matches!(w, b"///" | b"//!" | b"/**" | b"/*!")) {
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
            Kind::LineComment(Doc::None) => found[lo..hi].fill(Class::Comment),
            Kind::LineComment(_) | Kind::BlockComment(Doc::Inner | Doc::Outer) => found[lo..hi].fill(Class::Doc),
            Kind::BlockComment(Doc::None) => {
                found[lo..hi].fill(Class::Comment);
                let mut quoted = false;
                for i in lo + 2..hi {
                    if quoted && !s[i..].starts_with(b"*/") {
                        found[i] = Class::Quoted;
                    }
                    if s[i] == b'"' {
                        quoted = !quoted;
                    } else if s[i..].starts_with(b"*/") {
                        quoted = false;
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// The rows of `s`, and whether each row starts inside a string or a documentation comment.
/// Style 2024 also keeps a string in a comment.
pub(crate) fn string_rows(s: &[u8], e24: bool) -> impl Iterator<Item = (bool, &[u8])> {
    let class = classes(s);
    let mut at = 0;
    s.split(|b| *b == b'\n').map(move |row| {
        let front = if at == 0 { Class::Code } else { class[at - 1] };
        at += row.len() + 1;
        (
            matches!(front, Class::Text | Class::Raw | Class::Doc) || e24 && front == Class::Quoted,
            row,
        )
    })
}

/// Does a row of `s` end with a space? A documentation comment can end with one.
pub(crate) fn has_loose_end(s: &[u8]) -> bool {
    let loose = |row: &[u8]| row.last().is_some_and(u8::is_ascii_whitespace);
    if !s.split(|b| *b == b'\n').any(loose) {
        return false;
    }
    let class = classes(s);
    let mut at = 0;
    s.split(|b| *b == b'\n').any(|row| {
        at += row.len() + 1;
        loose(row) && class[at - 2] != Class::Doc
    })
}

/// `s` without the spaces at the ends of its rows. Strings and documentation comments keep theirs.
pub(crate) fn trim_rows(s: &[u8]) -> Vec<u8> {
    let class = classes(s);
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
pub(crate) fn keep_layout(orig: &[u8], indent: usize, e24: bool) -> Option<Vec<u8>> {
    let class = classes(orig);
    let body = orig.strip_suffix(b"\n").unwrap_or(orig);
    let rows: Vec<&[u8]> = body.split(|b| *b == b'\n').collect();
    let prefix = |l: &[u8]| {
        l.iter()
            .take_while(|b| matches!(b, b' ' | b'\t'))
            .map(|b| if *b == b'\t' { 4 } else { 1 })
            .sum::<usize>()
    };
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
        (Some(least), Some(kept)) if kept < indent => (least, indent + 4),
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
            out.resize(out.len() + indent + prefix(l).saturating_sub(min), b' ');
            out.extend_from_slice(text.trim_ascii_start());
        }
    }
    Some(out)
}

impl<'a> Engine<'a> {
    /// The comment in `lo..hi`, or empty.
    pub(crate) fn missing_comment(&self, lo: u32, hi: u32, indent: usize) -> Vec<u8> {
        if lo >= hi || !self.ast.has_comment(lo, hi) {
            return Vec::new();
        }
        rows(self.ast.text(lo, hi).trim_ascii(), indent, self.cfg.e24)
    }

    /// `combine_strs_with_missing_comments`: join two texts with the comments between them.
    pub(crate) fn combine(&mut self, prev: Text, next: Text, lo: u32, hi: u32, shape: Shape, extend: bool) -> R {
        let indent = shape.indent.width();
        let missing = self.missing_comment(lo, hi, indent);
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
        let mut allow = !prev_multi && !next_multi;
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
        let sep2 = if next.is_empty() {
            P::S("")
        } else if line_comment {
            P::N(indent)
        } else {
            let sep1_len = match sep1 {
                P::S(s) => s.len(),
                _ => indent + 1,
            };
            one_line += missing.len() + sep1_len + 1;
            allow &= !self.buf.is_multi(missing);
            if same_row && allow && one_line <= shape.width {
                P::S(" ")
            } else {
                P::N(indent)
            }
        };
        Some(self.buf.cat(&[P::T(prev), sep1, P::T(missing), sep2, P::T(next)]))
    }

    /// Does `t` hold all comments of `lo..hi`?
    pub(crate) fn keeps_comments(&mut self, lo: u32, hi: u32, t: Text) -> bool {
        if !self.ast.has_comment(lo, hi) {
            return true;
        }
        let mut old = Vec::new();
        let first = self.ast.comments.partition_point(|c| c.0 < lo);
        for c in self.ast.comments[first..].iter().take_while(|c| c.0 < hi) {
            // The mark counts a comment without a letter.
            old.push(b'/');
            letters(self.ast.text(c.0, c.1), &mut old);
        }
        let mut new = Vec::new();
        let text = self.real(t);
        let mut at = 0;
        for token in lex(&text, LEXED_AS) {
            let end = token.range.end;
            if matches!(token.kind, Kind::LineComment(_) | Kind::BlockComment(_)) {
                new.push(b'/');
                letters(&text[at..end], &mut new);
            }
            at = end;
        }
        self.lost |= !self.flat_mode && old != new;
        old == new
    }
}

fn letters(s: &[u8], out: &mut Vec<u8>) {
    out.extend(
        s.iter()
            .filter(|b| !b.is_ascii_whitespace() && !matches!(b, b'/' | b'*')),
    );
}

/// The width of the first row.
pub(crate) fn first_width(s: &[u8]) -> usize {
    width(first_line(s))
}

/// The width of the last row.
pub(crate) fn last_width(s: &[u8]) -> usize {
    width(last_line(s))
}
