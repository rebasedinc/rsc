//! New rows for a comment: the settings `wrap_comments` and `normalize_comments`.
//!
//! The rows are those of rustfmt, except where rustfmt changes what documentation shows. A row ends only at white space,
//! so a path or a name stays complete. A code block, a table, a heading and a line break of Markdown keep their rows, and
//! so does documentation that would show another text.

use crate::blocks::row;
use crate::comments::{block_end, code_rows};
use crate::shape::Shape;
use crate::text::{contains, first_line, is_rule, width};
use crate::{Cfg, guard};
use alloc::vec;
use alloc::vec::Vec;
use core::str::from_utf8;
use rsc_syntax::ast::is_doc;

/// A row of a comment behind its mark.
#[derive(Clone, Copy)]
struct Line<'s> {
    /// Does a space follow the mark?
    spaced: bool,
    /// Is it code or a directive, such as `//#[test]` and `//@ run-pass`?
    special: bool,
    text: &'s [u8],
}

impl<'s> Line<'s> {
    fn new(text: &'s [u8], doc: bool) -> Self {
        let text = trimmed(text, doc);
        let behind = text.strip_prefix(b" ");
        Self {
            spaced: behind.is_some(),
            special: false,
            text: behind.unwrap_or(text),
        }
    }
}

/// `trim_end_unless_two_whitespaces`: two spaces at the end of a documentation row are a line break in Markdown.
pub(crate) fn trimmed(text: &[u8], doc: bool) -> &[u8] {
    let text = text.strip_suffix(b"\n").unwrap_or(text);
    if doc && text.ends_with(b"  ") {
        text
    } else {
        text.trim_ascii_end()
    }
}

/// The number of blanks at the start of a text.
fn lead(text: &[u8]) -> usize {
    text.len() - text.trim_ascii_start().len()
}

/// Writes the rows of a comment.
struct Rows<'o> {
    out: &'o mut Vec<u8>,
    shape: Shape,
    cfg: Cfg,
    /// The mark of the first row, until it is written.
    open: Option<&'o [u8]>,
    /// The mark of each other row.
    next: &'o [u8],
}

impl Rows<'_> {
    fn add(&mut self, spaced: bool, front: &[u8], text: &[u8]) {
        let mark = self.open.take().unwrap_or_else(|| {
            row(self.out, self.shape.indent, self.cfg);
            self.next
        });
        self.out.extend_from_slice(mark);
        if spaced && !(front.is_empty() && text.is_empty()) {
            self.out.push(b' ');
        }
        self.out.extend_from_slice(front);
        self.out.extend_from_slice(text);
    }
}

/// `CommentRewrite`: write the comment at `at`, and tell its length. Nothing when it keeps its layout. `all` holds all parts
/// of a documentation, because an empty row between two parts ends a paragraph.
/// `ends_row` tells that no code follows in its last row. Only then a block comment can become line comments.
pub(crate) fn fill(all: &[u8], at: usize, ends_row: bool, shape: Shape, cfg: Cfg, out: &mut Vec<u8>) -> Option<usize> {
    let (wrap, normalize) = (cfg.options.wrap_comments, cfg.options.normalize_comments);
    let text = &all[at..];
    let doc = is_doc(text);
    if !cfg.fills_comments(doc) {
        return None;
    }
    let mark: &[u8] = match text.get(2) {
        Some(b'!') if doc => b"//!",
        _ if doc => b"///",
        _ => b"//",
    };
    let block = text.starts_with(b"/*");
    let end = if block { block_end(text) } else { 0 };
    let convert = block && normalize && (ends_row || text[end..].contains(&b'\n'));
    let (mut lines, end) = if block {
        (block_lines(text, mark.len(), end, doc, convert)?, end)
    } else {
        line_lines(text, mark, doc)
    };
    let (open, next, close): (_, &[u8], &[u8]) = if block && !convert {
        (&text[..mark.len()], b" *", b" */")
    } else {
        (mark, mark, b"")
    };
    let ends_empty = |lines: &[Line<'_>]| lines.len() > 1 && lines.last().is_some_and(|line| line.text.is_empty());
    // The end of a block comment can have its own row.
    let own_end = !close.is_empty() && ends_empty(&lines);
    let is_last = if doc {
        end == text.len()
    } else {
        convert || !text[..end].ends_with(b"\n")
    };
    if own_end {
        lines.pop();
    } else if is_last {
        // Rustfmt removes one row in each pass.
        while ends_empty(&lines) {
            lines.pop();
        }
    }
    if normalize {
        let blank = lines.iter().position(|line| !line.text.is_empty()).unwrap_or(0);
        // Rustdoc skips the first row of a block when it is empty.
        let skipped = usize::from(block && text.get(3) == Some(&b'\n'));
        lines.drain(..if at == 0 { blank } else { blank.min(skipped) });
    }
    let one_row = block && !doc && lines.len() == 1;
    for line in &mut lines {
        line.spaced |= (normalize || one_row) && !line.special;
    }
    let room = shape.width.saturating_sub(open.len() + 1 + close.len()).max(1);
    let start = out.len();
    let mut rows = Rows {
        out,
        shape,
        cfg,
        open: Some(open),
        next,
    };
    if wrap {
        flow(&lines, room, doc, &mut rows);
    } else {
        for line in &lines {
            rows.add(line.spaced, b"", line.text);
        }
    }
    if own_end {
        row(out, shape.indent, cfg);
    }
    out.extend_from_slice(close);
    if doc && !guard::same_documentation(&text[..end], &out[start..]) {
        out.truncate(start);
        if block {
            return None;
        }
        for (i, line) in text[..end].split_inclusive(|b| *b == b'\n').enumerate() {
            if i > 0 {
                row(out, shape.indent, cfg);
            }
            out.extend_from_slice(trimmed(line.trim_ascii_start(), doc));
        }
    }
    (end > 0).then_some(end)
}

/// The rows of the line comments with one mark at the start of `text`, and their end.
fn line_lines<'s>(text: &'s [u8], mark: &[u8], doc: bool) -> (Vec<Line<'s>>, usize) {
    let mut lines = Vec::new();
    let mut end = 0;
    for row in text.split_inclusive(|b| *b == b'\n') {
        let Some(behind) = row.trim_ascii_start().strip_prefix(mark) else {
            break;
        };
        end += row.len();
        let line = Line::new(behind, doc);
        // `is_custom_comment`.
        let first = from_utf8(line.text).ok().and_then(|text| text.chars().next());
        let special = !doc && !line.spaced && first.is_some_and(|c| !c.is_alphanumeric() && !c.is_whitespace());
        lines.push(Line { special, ..line });
    }
    (lines, end)
}

/// The rows of the block comment in `text[..end]`. Nothing when it is a box, when it holds or precedes another comment, or
/// when its rows have no marks and it stays a block comment.
fn block_lines(text: &[u8], open: usize, end: usize, doc: bool, convert: bool) -> Option<Vec<Line<'_>>> {
    let body = &text[open..end - 2];
    let is_box = body.starts_with(b"*") || body.ends_with(b"*") || contains(body, b"/*");
    if is_box || !has_words(body) || !first_line(&text[end..]).trim_ascii().is_empty() {
        return None;
    }
    let mut rows = body.split(|b| *b == b'\n');
    let mut lines = vec![Line::new(rows.next()?, doc)];
    let rows: Vec<&[u8]> = rows.collect();
    let is_marked = |row: &&[u8]| matches!(row.trim_ascii(), [b'*'] | [b'*', b' ', ..]);
    let count = rows.len() - usize::from(rows.last().is_some_and(|row| row.trim_ascii().is_empty()));
    if rows[..count].iter().all(is_marked) {
        lines.extend(rows.iter().map(|row| {
            let row = row.trim_ascii_start();
            Line::new(row.strip_prefix(b"*").unwrap_or(row), doc)
        }));
    } else if convert {
        let least = rows
            .iter()
            .filter(|row| !row.trim_ascii().is_empty())
            .map(|row| lead(row));
        let least = least.min().unwrap_or(0);
        lines.extend(rows.iter().map(|row| Line {
            text: trimmed(row.get(least..).unwrap_or_default(), doc),
            spaced: true,
            special: false,
        }));
    } else {
        return None;
    }
    Some(lines)
}

/// Write rows of at most `room` columns behind the mark and its space.
fn flow(lines: &[Line<'_>], room: usize, doc: bool, rows: &mut Rows<'_>) {
    let sep = [b"\n", rows.next, b" "].concat();
    let max = rows.cfg.max;
    // The columns behind a text that got new rows, and its indentation. The next text starts there.
    let mut open: Option<(usize, &[u8])> = None;
    let mut at = 0;
    while let Some(&line) = lines.get(at) {
        let start = at;
        at += 1;
        let above = open.take();
        let mark = marker(line.text);
        let (front, text) = line.text.split_at(if mark > 0 { mark } else { lead(line.text) });
        if line.special {
            // The row stays.
        } else if let Some(fence) = fence(text, doc) {
            // A code block without an end holds all rows behind it.
            let end = lines[at..].iter().position(|l| closes(l.text, fence));
            at = end.map_or(lines.len(), |n| at + n + 1);
        } else if mark > 0 {
            let belongs = |l: &&Line<'_>| {
                marker(l.text) == 0 && lead(l.text) >= mark && fence(l.text.trim_ascii_start(), doc).is_none()
            };
            at += lines[at..].iter().take_while(belongs).count();
            let mut item = text.trim_ascii().to_vec();
            for l in &lines[start + 1..at] {
                item.push(b' ');
                item.extend_from_slice(l.text.trim_ascii());
            }
            let inner = room.saturating_sub(mark);
            let is_quote = front.contains(&b'>');
            // The blanks in a quote can place the text below another one.
            let flows = !(is_quote && text.starts_with(b" "))
                && is_prose(text, doc)
                && lines[start + 1..at]
                    .iter()
                    .all(|l| is_prose(l.text.trim_ascii_start(), doc))
                && !(doc && lines[start..at].iter().any(|l| l.text.ends_with(b"  ")));
            if flows && let Some(pieces) = place(&item, inner, inner, b"\n", max, doc) {
                let next = if is_quote { front.to_vec() } else { vec![b' '; mark] };
                for (i, piece) in pieces.into_iter().enumerate() {
                    rows.add(true, if i == 0 { front } else { &next }, piece);
                }
                continue;
            }
        } else if is_prose(line.text, doc) {
            let (text, end) = text.split_at(text.trim_ascii_end().len());
            let inner = room.saturating_sub(front.len());
            let place = |first: usize| {
                let pieces = place(
                    text,
                    first,
                    inner,
                    &sep,
                    max.saturating_sub(rows.shape.indent.width()),
                    doc,
                )?;
                (pieces.len() == 1 || !has_link(text)).then_some(pieces)
            };
            let joined = above
                .filter(|(_, above)| line.spaced && *above == front)
                .and_then(|(free, _)| place(free));
            let is_joined = joined.is_some();
            if let Some(pieces) = joined.or_else(|| place(inner)) {
                for (i, piece) in pieces.iter().enumerate() {
                    if i == 0 && is_joined {
                        rows.out.push(b' ');
                        rows.out.extend_from_slice(piece);
                    } else {
                        rows.add(line.spaced || i > 0, front, piece);
                    }
                }
                rows.out.extend_from_slice(end);
                let last = pieces.last().filter(|_| pieces.len() > 1 && end.is_empty());
                open = last.map(|last| (inner.saturating_sub(width(last) + 1), front));
                continue;
            }
        }
        for line in &lines[start..at] {
            rows.add(line.spaced, b"", line.text);
        }
    }
}

/// The mark of a code block: three or more backticks. Documentation can also have tildes.
fn fence(text: &[u8], doc: bool) -> Option<&[u8]> {
    let mark = text.first().filter(|b| **b == b'`' || doc && **b == b'~')?;
    let count = text.iter().take_while(|b| *b == mark).count();
    (count > 2).then(|| &text[..count])
}

/// Does a row end the code block that starts with `fence`?
fn closes(text: &[u8], fence: &[u8]) -> bool {
    let text = text.trim_ascii();
    text.starts_with(fence) && text.iter().all(|b| *b == fence[0])
}

/// `get_marker_length`: the bytes in front of the text of a list item or a quote, or 0 for another row.
fn marker(text: &[u8]) -> usize {
    let start = lead(text);
    let text = &text[start..];
    let digits = text.iter().take_while(|b| b.is_ascii_digit()).count();
    match text[digits..] {
        [b'>', b' ', ..] if digits == 0 => start + 2 * text.chunks(2).take_while(|mark| *mark == b"> ").count(),
        [b'*' | b'-' | b'+', b' ', ..] if digits == 0 => start + 2,
        [b'.' | b')', b' ', ..] if digits == 1 || digits == 2 => start + digits + 2,
        _ => 0,
    }
}

fn has_words(text: &[u8]) -> bool {
    from_utf8(text).is_ok_and(|text| text.chars().any(char::is_alphanumeric))
}

/// Does a text start a heading, a table, a quote or a code block?
fn starts_block(text: &[u8], doc: bool) -> bool {
    matches!(text, [b'|' | b'>', ..]) || doc && text.starts_with(b"#") || fence(text, doc).is_some()
}

/// Can a row get another end, or a place behind the row above? A rule cannot, and so cannot code behind four spaces in
/// documentation.
fn is_prose(text: &[u8], doc: bool) -> bool {
    has_words(text) && !starts_block(text.trim_ascii_start(), doc) && !(doc && text.starts_with(b"    "))
}

/// `has_url` and `is_inline_link`: a row with a link keeps its end.
fn has_link(text: &[u8]) -> bool {
    let behind = |mark: &[u8]| {
        let at = text.windows(mark.len()).position(|w| w == mark)?;
        Some(&text[at + mark.len()..])
    };
    behind(b"://").is_some()
        || behind(b"](").is_some_and(|rest| rest.contains(&b')'))
        || text.starts_with(b"[") && (behind(b"]:").is_some() || behind(b"] :").is_some())
}

/// `rewrite_string`: a text as rows. The first one has `first` columns and each other one `room`. Nothing when a word is
/// wider than its row. `mark` stands between two rows.
fn place<'t>(text: &'t [u8], first: usize, room: usize, mark: &[u8], max: usize, doc: bool) -> Option<Vec<&'t [u8]>> {
    if width(text) <= first {
        return Some(vec![text]);
    }
    let url = text.windows(3).rposition(|w| w == b"://");
    let (mut pieces, mut start, mut columns) = (Vec::new(), 0, first);
    while let Some((end, next)) = cut(&text[start..], columns, url.and_then(|url| url.checked_sub(start)), doc) {
        pieces.push(&text[start..start + end]);
        start += next;
        columns = room;
    }
    pieces.push(&text[start..]);
    // `filtered_str_fits`: rustfmt reads the rows as code. A row that ends in a comment can be wider.
    let code = pieces.join(mark);
    let mut rows = code_rows(&code, true).map(width);
    let fits = rows.next().is_none_or(|columns| columns <= first)
        && rows
            .try_fold(0, |_, columns| (columns <= max).then_some(columns))
            .is_some_and(|last| last <= room);
    fits.then_some(pieces)
}

/// `break_string`: the end of the first row of a text and the start of the next one, or nothing when the text has no more
/// rows. `url` is the place of the last URL.
fn cut(text: &[u8], columns: usize, url: Option<usize>, doc: bool) -> Option<(usize, usize)> {
    let mut best = None;
    let (mut end, mut used, mut is_full) = (0, 0, false);
    loop {
        let start = end + lead(&text[end..]);
        let word = text[start..].iter().position(u8::is_ascii_whitespace);
        let stop = word.map_or(text.len(), |n| start + n);
        if start == stop {
            return None;
        }
        // The next format must not read a word of the text as the mark of an item, or a last word as a rule.
        let rest = &text[start..];
        let is_free = end > 0 && marker(rest) == 0 && !starts_block(rest, doc) && (stop < text.len() || !is_rule(rest));
        if is_free && (is_full || used == columns) {
            return Some((end, start));
        }
        let front = text[..start].iter().filter(|b| **b & 0xc0 != 0x80);
        if is_free && used < columns && front.take(MIN_TEXT).count() == MIN_TEXT {
            best = Some((end, start));
        }
        used += width(&text[end..stop]);
        // Rustfmt ends a row in front of a URL behind the word at its limit.
        if used > columns && best.is_some() && url.is_none_or(|url| url < start) {
            return best;
        }
        is_full |= used > columns;
        end = stop;
    }
}

/// `MIN_STRING`: the characters in front of a new row.
const MIN_TEXT: usize = 11;
