//! Results of rules: slices of the source or of one output buffer.

use crate::engine::{Cfg, MOST_BYTES};
use crate::shape::Indent;
use crate::wide::{blanks, split_blanks};
pub(crate) use crate::width::width;
use alloc::vec::Vec;
use rsc_syntax::Edition;
pub(crate) use rsc_syntax::ast::pos;

/// The edition of a text that can come from a source of each edition. Edition 2024 only reserves `#"` and `##`, so the
/// lexer of edition 2021 is right for each valid source.
pub(crate) const LEXED_AS: Edition = Edition::E2021;

/// The bit that marks a slice of the source.
const SOURCE: u32 = 1 << 31;

/// A slice of the source or of the output buffer. The default one is empty.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Text {
    lo: u32,
    hi: u32,
}

impl Text {
    /// The text without bytes.
    pub(crate) const EMPTY: Self = Self { lo: 0, hi: 0 };

    pub(crate) fn source(lo: u32, hi: u32) -> Self {
        Self { lo: lo | SOURCE, hi }
    }

    pub(crate) fn len(self) -> usize {
        (self.hi - (self.lo & !SOURCE)) as usize
    }

    pub(crate) fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// The first `n` bytes.
    pub(crate) fn prefix(self, n: usize) -> Self {
        Self {
            lo: self.lo,
            hi: (self.lo & !SOURCE) + pos(n),
        }
    }

    /// The text without its last `n` bytes.
    pub(crate) fn cut(self, n: usize) -> Self {
        self.prefix(self.len().saturating_sub(n))
    }

    /// The text of the source from `lo` to the end of this text.
    pub(crate) fn source_from(self, lo: u32) -> Self {
        Self::source(lo, self.hi)
    }

    /// The bytes behind the first `n`.
    pub(crate) fn skip(self, n: usize) -> Self {
        Self {
            lo: self.lo + pos(n),
            hi: self.hi,
        }
    }
}

pub(crate) fn contains<const N: usize>(s: &[u8], what: &[u8; N]) -> bool {
    const { assert!(N > 0) };
    s.array_windows().any(|w| w == what)
}

/// Does Markdown read this row as a rule, an empty item, an empty quote or a part of a table?
pub(crate) fn is_rule(row: &[u8]) -> bool {
    row.iter().all(|b| b.is_ascii_whitespace() || b"-=*_+:|#>".contains(b))
}

/// One part of a new text.
#[derive(Clone, Copy, Debug)]
pub(crate) enum P<'x> {
    /// Fixed bytes.
    S(&'x str),
    /// A finished text.
    T(Text),
    /// A line end and the indentation of the next row.
    N(Indent),
    /// Bytes of the source.
    R(u32, u32),
    /// This number of spaces.
    Gap(usize),
}

/// The output buffer and the source.
pub(crate) struct Buf<'a> {
    pub(crate) src: &'a [u8],
    pub(crate) out: Vec<u8>,
    /// The source is ASCII. Then each text is ASCII, because the rules add only ASCII.
    ascii: bool,
    /// The columns of a tab in front of a row, when a text can have one.
    tab: Option<usize>,
    hard: Option<usize>,
}

/// Has a text a byte of this class? The loop has no exit in a chunk, so the compiler can vectorize it.
pub(crate) fn any_byte(text: &[u8], class: impl Fn(u8) -> bool) -> bool {
    text.chunks(256)
        .any(|chunk| chunk.iter().fold(false, |found, b| found | class(*b)))
}

impl<'a> Buf<'a> {
    pub(crate) fn new(src: &'a [u8], cfg: &Cfg) -> Self {
        let has_tab = cfg.hard.is_some() || any_byte(src, |b| b == b'\t');
        Self {
            src,
            out: Vec::new(),
            ascii: src.is_ascii(),
            tab: has_tab.then_some(cfg.tab),
            hard: cfg.hard,
        }
    }

    /// The columns of a part of a text. A tab has one column, as in rustfmt.
    pub(crate) fn columns(&self, s: &[u8]) -> usize {
        if self.ascii { s.len() } else { width(s) }
    }

    /// `last_line_width`: the columns of a row. Each tab in front of its text has the columns of a block.
    pub(crate) fn row_columns(&self, row: &[u8]) -> usize {
        match self.tab {
            None => self.columns(row),
            Some(tab) => {
                let (lead, text) = split_blanks(row);
                blanks(lead, tab) + self.columns(text)
            }
        }
    }

    pub(crate) fn get(&self, t: Text) -> &[u8] {
        if t.lo & SOURCE == 0 {
            &self.out[t.lo as usize..t.hi as usize]
        } else {
            &self.src[(t.lo & !SOURCE) as usize..t.hi as usize]
        }
    }

    /// Add a part. A buffer that has too many bytes takes no more, so each position fits. Then the pass has no result.
    pub(crate) fn push(&mut self, part: P<'_>) {
        if self.out.len() > MOST_BYTES {
            return;
        }
        match part {
            P::S(s) => self.out.extend_from_slice(s.as_bytes()),
            P::T(t) => {
                if t.lo & SOURCE == 0 {
                    self.out.extend_from_within(t.lo as usize..t.hi as usize);
                } else {
                    self.out
                        .extend_from_slice(&self.src[(t.lo & !SOURCE) as usize..t.hi as usize]);
                }
            }
            P::N(indent) => {
                self.out.push(b'\n');
                indent.push(&mut self.out, self.hard);
            }
            P::R(lo, hi) => self.out.extend_from_slice(&self.src[lo as usize..hi as usize]),
            P::Gap(n) => self.out.resize(self.out.len() + n, b' '),
        }
    }

    #[must_use]
    pub(crate) fn cat(&mut self, parts: &[P<'_>]) -> Text {
        let (lo, parts) = match parts {
            [P::T(t)] => return *t,
            // The end of the buffer needs no copy.
            [P::T(t), rest @ ..] if t.lo & SOURCE == 0 && t.hi as usize == self.out.len() => (t.lo, rest),
            _ => (pos(self.out.len()), parts),
        };
        for p in parts {
            self.push(*p);
        }
        Text {
            lo,
            hi: pos(self.out.len()),
        }
    }

    /// The text from `start` to the end of the buffer.
    pub(crate) fn since(&self, start: usize) -> Text {
        Text {
            lo: pos(start),
            hi: pos(self.out.len()),
        }
    }

    pub(crate) fn bytes(&mut self, bytes: &[u8]) -> Text {
        let lo = pos(self.out.len());
        if self.out.len() <= MOST_BYTES {
            self.out.extend_from_slice(bytes);
        }
        Text {
            lo,
            hi: pos(self.out.len()),
        }
    }

    pub(crate) fn is_multi(&self, t: Text) -> bool {
        self.get(t).contains(&b'\n')
    }

    /// Is the next text the first one on its row, or is a blank in front of it?
    pub(crate) fn ends_in_blank(&self, t: Text) -> bool {
        self.get(t).last().is_some_and(u8::is_ascii_whitespace)
    }

    pub(crate) fn lines(&self, t: Text) -> usize {
        self.get(t).iter().filter(|b| **b == b'\n').count() + 1
    }

    pub(crate) fn first_width(&self, t: Text) -> usize {
        let s = self.get(t);
        let end = s.iter().position(|b| *b == b'\n').unwrap_or(s.len());
        self.columns(&s[..end])
    }

    pub(crate) fn last_width(&self, t: Text) -> usize {
        self.row_columns(last_line(self.get(t)))
    }

    pub(crate) fn width(&self, t: Text) -> usize {
        self.columns(self.get(t))
    }

    /// The bytes of a text past its columns. rustfmt counts bytes in some of its limits.
    pub(crate) fn extra_bytes(&self, t: Text) -> usize {
        t.len().saturating_sub(self.width(t))
    }

    /// The width of the last row without spaces at its ends.
    pub(crate) fn trimmed_last_width(&self, t: Text) -> usize {
        self.columns(last_line(self.get(t)).trim_ascii())
    }
}

/// The bytes behind the last line end.
pub(crate) fn last_line(s: &[u8]) -> &[u8] {
    let start = s.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    &s[start..]
}

/// The bytes in front of the first line end.
pub(crate) fn first_line(s: &[u8]) -> &[u8] {
    let end = s.iter().position(|b| *b == b'\n').unwrap_or(s.len());
    &s[..end]
}

/// Does the last row hold only closers and spaces, or does the text end a raw string?
pub(crate) fn last_line_extendable(s: &[u8]) -> bool {
    if s.ends_with(b"\"#") {
        return true;
    }
    for c in s.iter().rev() {
        match c {
            b'(' | b')' | b']' | b'}' | b'?' | b'>' => {}
            b'\n' => return true,
            _ if c.is_ascii_whitespace() => {}
            _ => return false,
        }
    }
    true
}
