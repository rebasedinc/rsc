//! Accumulate layout bytes only after they differ from the source.

use alloc::{borrow::Cow, vec::Vec};
use core::ops::Deref;
use rsc_syntax::{Edition, Kind, lex};

pub(super) enum Output<'s> {
    Source(&'s [u8], usize),
    Edited(Vec<u8>),
}

impl<'s> Output<'s> {
    pub(super) fn new(source: &'s [u8]) -> Self {
        Self::Source(source, 0)
    }

    #[inline]
    pub(super) fn extend_from_slice(&mut self, bytes: &[u8]) {
        match self {
            Self::Source(source, end) => {
                let remaining = &source[*end..];
                if remaining.len() >= bytes.len()
                    && (remaining.as_ptr() == bytes.as_ptr() || remaining[..bytes.len()] == *bytes)
                {
                    *end += bytes.len();
                } else {
                    *self = Self::edit(source, *end, bytes);
                }
            }
            Self::Edited(out) => out.extend_from_slice(bytes),
        }
    }

    #[cold]
    fn edit(source: &[u8], end: usize, bytes: &[u8]) -> Self {
        // Most edits change little of the file. Allow growth without rounding the whole file up to a power of two.
        let expected = source.len() + (source.len() / 16).max(16);
        let capacity = expected.min(end + 64 * 1024).max(end + bytes.len());
        let mut out = Vec::with_capacity(capacity);
        out.extend_from_slice(&source[..end]);
        out.extend_from_slice(bytes);
        Self::Edited(out)
    }

    #[inline]
    pub(super) fn push(&mut self, byte: u8) {
        match self {
            Self::Source(source, end) if source.get(*end) == Some(&byte) => *end += 1,
            Self::Source(source, end) => *self = Self::edit(source, *end, &[byte]),
            Self::Edited(out) => out.push(byte),
        }
    }

    pub(super) fn spaces(&mut self, mut count: usize) {
        const SPACES: [u8; 64] = [b' '; 64];
        while count != 0 {
            let take = count.min(SPACES.len());
            self.extend_from_slice(&SPACES[..take]);
            count -= take;
        }
    }

    /// Borrow a list from the source or reuse the file's one buffer for lists that need new line breaks.
    pub(super) fn take_suffix<'a>(&mut self, at: usize, scratch: &'a mut Vec<u8>) -> &'a [u8]
    where
        's: 'a,
    {
        match self {
            Self::Source(source, end) => {
                let suffix = &source[at..*end];
                *end = at;
                suffix
            }
            Self::Edited(out) => {
                scratch.clear();
                scratch.extend_from_slice(&out[at..]);
                out.truncate(at);
                scratch
            }
        }
    }

    pub(super) fn truncate(&mut self, at: usize) {
        assert!(at <= self.len());
        match self {
            Self::Source(_, end) => *end = at,
            Self::Edited(out) => out.truncate(at),
        }
    }

    pub(super) fn finish(self, source: &'s [u8]) -> Cow<'s, [u8]> {
        match self {
            Self::Source(_, end) if end == source.len() => Cow::Borrowed(source),
            Self::Source(_, end) => Cow::Owned(source[..end].to_vec()),
            Self::Edited(out) if out == source || same_lines(&out, source) => Cow::Borrowed(source),
            Self::Edited(out) => Cow::Owned(out),
        }
    }
}

/// Rustfmt compares its result with the source after each `\r\n` becomes `\n`. A file with no other change keeps its bytes.
fn same_lines(out: &[u8], source: &[u8]) -> bool {
    fn unix(text: &[u8]) -> impl Iterator<Item = &u8> {
        text.iter()
            .enumerate()
            .filter(|&(at, &byte)| byte != b'\r' || text.get(at + 1) != Some(&b'\n'))
            .map(|(_, byte)| byte)
    }
    source.contains(&b'\r') && unix(out).eq(unix(source))
}

/// Give each line end between tokens the style of the first line end of the source.
/// Rustfmt documents this for `newline_style = "Auto"`. A line end inside a token keeps its bytes, as each token does.
/// Only a source with a carriage return needs this pass. The result has at most two bytes for each byte of the layout.
pub(super) fn line_ends<'s>(
    layout: Cow<'s, [u8]>,
    source: &'s [u8],
    edition: Edition,
    style: crate::NewlineStyle,
) -> Cow<'s, [u8]> {
    let windows = match style {
        crate::NewlineStyle::Auto => source
            .iter()
            .position(|&byte| byte == b'\n')
            .is_some_and(|at| at != 0 && source[at - 1] == b'\r'),
        crate::NewlineStyle::Unix => false,
        crate::NewlineStyle::Windows => true,
    };
    if !windows && !layout.contains(&b'\r') {
        return layout;
    }
    let mut out = Vec::with_capacity(layout.len());
    for token in lex(&layout, edition) {
        let text = &layout[token.range];
        if token.kind != Kind::Whitespace {
            out.extend_from_slice(text);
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
    if out == source {
        Cow::Borrowed(source)
    } else {
        Cow::Owned(out)
    }
}

impl Deref for Output<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Source(source, end) => &source[..*end],
            Self::Edited(out) => out,
        }
    }
}
