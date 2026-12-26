//! Line ends and rare white space. The rules see only spaces, tabs and `\n`.

use crate::NewlineStyle;
use crate::text::any_byte;
use alloc::borrow::Cow;
use alloc::vec::Vec;
use rsc_syntax::{Edition, Kind, lex};

/// The bytes without the carriage return of each `\r\n`.
fn unix(text: &[u8]) -> impl Iterator<Item = &u8> {
    text.iter()
        .enumerate()
        .filter(|&(at, &byte)| byte != b'\r' || text.get(at + 1) != Some(&b'\n'))
        .map(|(_, byte)| byte)
}

/// The source without `\r\n` and with a space for each rare white space character between two tokens.
pub(crate) fn plain(source: &[u8], edition: Edition) -> Cow<'_, [u8]> {
    let text = if source.contains(&b'\r') {
        Cow::Owned(unix(source).copied().collect())
    } else {
        Cow::Borrowed(source)
    };
    // The characters with more than one byte are U+0085, U+200E, U+200F, U+2028 and U+2029.
    let is_rare = |at: usize| match text[at..] {
        [0x0b | 0x0c | b'\r', ..] | [0xc2, 0x85, ..] => true,
        [0xe2, 0x80, last, ..] => matches!(last, 0x8e | 0x8f | 0xa8 | 0xa9),
        _ => false,
    };
    // The search for a first byte is much faster than the rest.
    let first = |b| matches!(b, 0x0b | 0x0c | b'\r' | 0xc2 | 0xe2);
    let mut blocks = (0..text.len()).step_by(256).map(|at| at..text.len().min(at + 256));
    if !blocks.any(|mut block| any_byte(&text[block.clone()], first) && block.any(is_rare)) {
        return text;
    }
    let mut out = Vec::with_capacity(text.len());
    for token in lex(&text, edition) {
        let part = &text[token.range];
        if token.kind == Kind::Whitespace {
            out.extend(part.iter().filter_map(|b| match b {
                b' ' | b'\t' | b'\n' => Some(*b),
                0x80..=0xbf => None,
                _ => Some(b' '),
            }));
        } else {
            out.extend_from_slice(part);
        }
    }
    if out == *text { text } else { Cow::Owned(out) }
}

/// The strings and comments of the source with a line end. A token of the layout gets the line ends of its source.
struct Long<'s> {
    tokens: Vec<(Kind, &'s [u8])>,
    /// Most tokens keep their order. The search starts behind the last match.
    next: usize,
}

impl<'s> Long<'s> {
    fn new(source: &'s [u8], edition: Edition) -> Self {
        let tokens = lex(source, edition).map(|token| (token.kind, &source[token.range]));
        let is_long = |(kind, text): &(Kind, &[u8])| *kind != Kind::Whitespace && text.contains(&b'\n');
        Self {
            tokens: tokens.filter(is_long).collect(),
            next: 0,
        }
    }

    /// Write a token of the layout. A setting can give it new rows. Then it gets the selected style.
    fn write(&mut self, kind: Kind, text: &[u8], windows: bool, out: &mut Vec<u8>) {
        let count = self.tokens.len();
        let found = (0..count).map(|i| (self.next + i) % count).find(|i| {
            let (k, source) = self.tokens[*i];
            k == kind
                && if matches!(kind, Kind::Literal(_)) {
                    unix(source).eq(text)
                } else {
                    let letters = |s: &'_ &u8| !s.is_ascii_whitespace();
                    source.iter().filter(letters).eq(text.iter().filter(letters))
                }
        });
        self.next = found.map_or(self.next, |i| (i + 1) % count);
        let mut rows = found.map(|i| self.tokens[i].1.split_inclusive(|b| *b == b'\n'));
        for row in text.split_inclusive(|b| *b == b'\n') {
            let returns = match &mut rows {
                Some(rows) => rows.next().is_some_and(|row| row.ends_with(b"\r\n")),
                None => windows,
            };
            match row.strip_suffix(b"\n") {
                Some(front) if returns => {
                    out.extend_from_slice(front);
                    out.extend_from_slice(b"\r\n");
                }
                _ => out.extend_from_slice(row),
            }
        }
    }
}

/// Does the first line end between two tokens have a carriage return? The next run must find the same style, and a token
/// keeps its line ends.
fn starts_with_windows(source: &[u8], edition: Edition) -> bool {
    let first = |start: usize, text: &[u8]| Some(start + text.iter().position(|&byte| byte == b'\n')?);
    lex(source, edition)
        .filter(|t| t.kind == Kind::Whitespace)
        .find_map(|t| first(t.range.start, &source[t.range]))
        .or_else(|| first(0, source))
        .is_some_and(|at| at != 0 && source[at - 1] == b'\r')
}

/// Give each line end between tokens the selected style. A token gets the line ends of its source.
pub(crate) fn restore(layout: Vec<u8>, source: &[u8], edition: Edition, style: NewlineStyle) -> Vec<u8> {
    let returns = source.contains(&b'\r');
    let windows = match style {
        NewlineStyle::Auto => returns && starts_with_windows(source, edition),
        NewlineStyle::Unix => false,
        NewlineStyle::Windows => true,
    };
    if !windows && !returns {
        return layout;
    }
    let mut out = Vec::with_capacity(source.len().max(layout.len()));
    let mut long = Long::new(source, edition);
    for token in lex(&layout, edition) {
        let text = &layout[token.range];
        if token.kind != Kind::Whitespace {
            if text.contains(&b'\n') {
                long.write(token.kind, text, windows, &mut out);
            } else {
                out.extend_from_slice(text);
            }
            continue;
        }
        for (at, &byte) in text.iter().enumerate() {
            match byte {
                b'\r' if text.get(at + 1) == Some(&b'\n') => {}
                b'\n' if windows => out.extend_from_slice(b"\r\n"),
                _ => out.push(byte),
            }
        }
    }
    out
}
