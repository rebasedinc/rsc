//! New rows for a string: the setting `format_strings`.
//!
//! The rows are those of rustfmt, but the string keeps its value. Rustfmt can end a row inside an escape, and it loses
//! the spaces at the end of a string. It keeps the source of a statement with a link that it cannot place.

use crate::Cfg;
use crate::blocks::row;
use crate::shape::Shape;
use crate::text::width;
use alloc::vec::Vec;
use core::str::from_utf8;

/// `MIN_STRING`: the characters in front of the one that ends a row.
const MIN_TEXT: usize = 10;

/// The white space that the compiler skips behind a `\` at the end of a row.
fn is_skipped(b: &u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// The string `text` without the ends of its rows that a `\` joins. One in front of the first letter stays.
pub(crate) fn joined(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.iter().position(|b| *b == b'\\') {
        out.extend_from_slice(&rest[..at]);
        let escape = &rest[at..rest.len().min(at + 2)];
        rest = &rest[at + escape.len()..];
        if escape == b"\\\n" && out.len() > 1 {
            rest = &rest[rest.iter().take_while(|b| is_skipped(b)).count()..];
        } else {
            out.extend_from_slice(escape);
        }
    }
    out.extend_from_slice(rest);
    out
}

/// Does a text have a row that no `\` joins with the row above? A macro such as `indoc!` reads the rows of its text.
pub(crate) fn has_rows(text: &[u8]) -> bool {
    joined(text).contains(&b'\n')
}

/// `rewrite_string`: the string `text` with rows that fit `shape`. A `\` joins a new row with the row above.
pub(crate) fn fill(text: &[u8], shape: Shape, cfg: Cfg) -> Vec<u8> {
    let text = joined(text);
    let Ok(body) = from_utf8(&text[1..text.len() - 1]) else {
        return text;
    };
    // The quote and the `\` need a column each.
    let room = shape.width.saturating_sub(2);
    let indent = shape.visual_indent(1).indent;
    let mut out = Vec::with_capacity(2 * text.len());
    out.push(b'"');
    let mut columns = room;
    let mut rows = body.split('\n').peekable();
    while let Some(mut rest) = rows.next() {
        let ends_line = rows.peek().is_some();
        while let Some(end) = cut(rest, columns, ends_line) {
            let (front, behind) = rest.split_at(end);
            out.extend_from_slice(front.as_bytes());
            out.push(b'\\');
            row(&mut out, indent, cfg);
            rest = behind;
            columns = room;
        }
        out.extend_from_slice(rest.as_bytes());
        if ends_line {
            out.push(b'\n');
        }
        // The other rows of the string start in the first column.
        columns = cfg.max.saturating_sub(1);
    }
    out.push(b'"');
    out
}

/// `break_string`: the end of the first row of `text`, or nothing when `text` fits or has no place for a new row. Rustfmt
/// counts a line end behind the text as one column.
fn cut(text: &str, columns: usize, ends_line: bool) -> Option<usize> {
    let (mut blank, mut mark) = (None, None);
    let (mut from, mut used, mut count) = (0, 0, 0);
    let mut in_link = false;
    let mut chars = text.char_indices();
    while let Some((at, c)) = chars.next() {
        let is_blank = matches!(c, ' ' | '\t');
        let is_end = if is_blank {
            in_link = false;
            true
        } else if c == '\\' {
            count += 1;
            chars.next().is_some_and(|(_, c)| is_mark(c))
        } else {
            let behind = chars.as_str();
            in_link |= c == ':' && behind.starts_with("//");
            let in_path = c == ':' && (text.as_bytes()[..at].ends_with(b":") || behind.starts_with(':'));
            is_mark(c) && !in_link && !in_path
        };
        count += 1;
        if !is_end {
            continue;
        }
        let behind = chars.as_str();
        let end = text.len() - behind.len();
        // Each space stands in front of the `\`, because the compiler skips the spaces behind it.
        let next = text.len() - behind.trim_start_matches([' ', '\t']).len();
        if next == text.len() {
            break;
        }
        used += width(&text.as_bytes()[from..end]);
        from = end;
        if used > columns {
            return blank.or(mark).or(Some(next));
        }
        if count > MIN_TEXT {
            *(if is_blank { &mut blank } else { &mut mark }) = Some(next);
        }
    }
    let fits = used + width(&text.as_bytes()[from..]) + usize::from(ends_line) <= columns;
    blank.or(mark).filter(|_| !fits)
}

/// A character of the Unicode category Po. Some rare ones are missing.
fn is_mark(c: char) -> bool {
    match c {
        '!' | '"' | '#' | '%' | '&' | '\'' | '*' | ',' | '.' | '/' | ':' | ';' | '?' | '@' | '\\' => true,
        '\u{a1}' | '\u{a7}' | '\u{b6}' | '\u{b7}' | '\u{bf}' | '\u{2016}' | '\u{2017}' => true,
        '\u{2020}'..='\u{2027}' | '\u{2030}'..='\u{2038}' | '\u{203b}'..='\u{203e}' => true,
        '\u{3001}'..='\u{3003}' | '\u{30fb}' => true,
        // The wide forms of the ASCII characters.
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(u32::from(c) - 0xfee0).is_some_and(is_mark),
        _ => false,
    }
}
