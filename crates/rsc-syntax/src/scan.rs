//! Source boundaries, names, comments, and the file preamble.

use crate::{Doc, Edition, Error, Kind, Literal, unicode_data::EDGES};

pub(super) const BOM: &[u8] = b"\xEF\xBB\xBF";

/// The position in one token. Every advance stays inside this slice.
pub(super) struct Cursor<'a> {
    pub(super) bytes: &'a [u8],
    pub(super) at: usize,
    pub(super) error: Option<Error>,
    // A defect can occupy only part of a literal, comment or other token.
    pub(super) detail: Option<core::ops::Range<usize>>,
}

impl<'a> Cursor<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            at: 0,
            error: None,
            detail: None,
        }
    }

    pub(super) fn rest(&self) -> &'a [u8] {
        &self.bytes[self.at..]
    }

    pub(super) fn byte(&self) -> Option<u8> {
        self.rest().first().copied()
    }

    pub(super) fn take(&mut self, byte: u8) -> bool {
        if self.byte() == Some(byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    pub(super) fn fail(&mut self, error: Error) {
        self.error.get_or_insert(error);
    }

    pub(super) fn fail_at(&mut self, error: Error, range: core::ops::Range<usize>) {
        if self.error.is_none() {
            self.error = Some(error);
            self.detail = Some(range);
        }
    }

    pub(super) fn invalid_utf8(&mut self, start: usize, end: usize, error: core::str::Utf8Error) {
        let first = start + error.valid_up_to();
        self.error = Some(Error::InvalidUtf8);
        self.detail = Some(first..error.error_len().map_or(end, |len| first + len));
    }

    /// Skips one scalar or the first malformed encoding unit.
    pub(super) fn advance(&mut self) {
        self.at += unit(self.rest()).1;
    }

    pub(super) fn token(&mut self, first: u8, edition: Edition) -> Kind {
        match first {
            b'/' if self.bytes.starts_with(b"//") || self.bytes.starts_with(b"/*") => self.comment(),
            b'0'..=b'9' => self.number(),
            b'"' => self.quoted(Literal::Str),
            b'\'' => self.lifetime_or_char(edition),
            b'#' if edition >= Edition::E2024 && matches!(self.bytes.get(1), Some(b'"' | b'#')) => self.guarded(),
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => self.name_or_literal(edition),
            b if ascii_space(b) => self.whitespace(),
            b if punctuation(b) => {
                self.at = 1;
                Kind::Punct(first)
            }
            _ => match unit(self.bytes) {
                (Some(c), _) if space(c) => self.whitespace(),
                (Some(c), _) if is_identifier_start(c) || emoji(c) => self.name_or_literal(edition),
                (c, width) => {
                    self.at = width;
                    self.fail(if c.is_some() {
                        Error::UnknownCharacter
                    } else {
                        Error::InvalidUtf8
                    });
                    Kind::Invalid
                }
            },
        }
    }

    fn name_or_literal(&mut self, edition: Edition) -> Kind {
        let bytes = self.bytes;
        let modern = edition >= Edition::E2021;
        match bytes {
            [b'b', b'\'', ..] => {
                self.at = 1;
                return self.quoted(Literal::Byte);
            }
            [b'b', b'"', ..] => {
                self.at = 1;
                return self.quoted(Literal::ByteStr);
            }
            [b'c', b'"', ..] if modern => {
                self.at = 1;
                return self.quoted(Literal::CStr);
            }
            [b'r', b'#', tail @ ..] if starts_name(tail) => {
                self.at = 2;
                return self.raw_name(Kind::RawIdent);
            }
            [b'k', b'#', tail @ ..] if modern && starts_name(tail) => {
                self.at = 2;
                self.name();
                return Kind::ForcedKeyword;
            }
            [b'r', b'"' | b'#', ..] => {
                self.at = 1;
                return self.raw_string(Literal::RawStr);
            }
            [b'b', b'r', b'"' | b'#', ..] => {
                self.at = 2;
                return self.raw_string(Literal::RawByteStr);
            }
            [b'c', b'r', b'"' | b'#', ..] if modern => {
                self.at = 2;
                return self.raw_string(Literal::RawCStr);
            }
            _ => {}
        }
        self.name_with_emoji();
        let word = &bytes[..self.at];
        if modern && matches!(self.byte(), Some(b'#' | b'"' | b'\'')) {
            self.fail(Error::ReservedPrefix);
        }
        if word == b"_" {
            Kind::Punct(b'_')
        } else if keyword(word, edition) {
            Kind::Keyword
        } else {
            Kind::Ident
        }
    }

    pub(super) fn raw_name(&mut self, kind: Kind) -> Kind {
        let start = self.at;
        self.name();
        if matches!(
            &self.bytes[start..self.at],
            b"_" | b"self" | b"Self" | b"super" | b"crate"
        ) {
            self.fail(Error::ForbiddenRawName);
        }
        kind
    }

    /// Consumes identifier continuation characters. The caller checks the first character.
    pub(super) fn name(&mut self) {
        let mut rest = self.rest();
        while let Some((&b, tail)) = rest.split_first() {
            if ASCII_NAME[b as usize] {
                rest = tail;
            } else if !b.is_ascii()
                && let (Some(c), width) = unit(rest)
                && is_identifier_continue(c)
            {
                rest = &rest[width..];
            } else {
                break;
            }
        }
        self.at = self.bytes.len() - rest.len();
    }

    pub(super) fn name_with_emoji(&mut self) {
        self.name();
        while self.byte().is_some_and(|b| !b.is_ascii())
            && let (Some(c), width) = unit(self.rest())
            && emoji(c)
        {
            self.fail(Error::InvalidIdentifier);
            self.at += width;
            self.name();
        }
    }

    pub(super) fn suffix(&mut self) {
        if starts_name(self.rest()) {
            let start = self.at;
            self.name();
            if &self.bytes[start..self.at] == b"_" {
                self.fail_at(Error::UnderscoreSuffix, start..self.at);
            }
        }
    }

    fn whitespace(&mut self) -> Kind {
        while let Some(b) = self.byte() {
            if ascii_space(b) {
                self.at += 1;
            } else if !b.is_ascii()
                && let (Some(c), width) = unit(self.rest())
                && space(c)
            {
                self.at += width;
            } else {
                break;
            }
        }
        Kind::Whitespace
    }

    fn comment(&mut self) -> Kind {
        let bytes = self.bytes;
        let line = bytes[1] == b'/';
        let doc = match (line, bytes.get(2), bytes.get(3)) {
            (_, Some(b'!'), _) => Doc::Inner,
            (true, Some(b'/'), next) if next != Some(&b'/') => Doc::Outer,
            (false, Some(b'*'), next) if !matches!(next, Some(b'*' | b'/')) => Doc::Outer,
            _ => Doc::None,
        };
        if line {
            self.at = line_end(bytes);
        } else {
            self.at = 2;
            let mut depth = 1usize;
            while self.at < bytes.len() {
                match self.rest() {
                    [b'/', b'*', ..] => {
                        depth += 1;
                        self.at += 2;
                    }
                    [b'*', b'/', ..] => {
                        depth -= 1;
                        self.at += 2;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => self.at += 1,
                }
            }
            if depth != 0 {
                self.fail(Error::UnterminatedComment);
            }
        }
        self.check_text(doc != Doc::None);
        if line {
            Kind::LineComment(doc)
        } else {
            Kind::BlockComment(doc)
        }
    }

    /// Opaque source regions retain malformed bytes inside their lexical boundaries.
    pub(super) fn check_text(&mut self, check_cr: bool) {
        let text = &self.bytes[..self.at];
        if let Err(error) = core::str::from_utf8(text) {
            self.invalid_utf8(0, self.at, error);
        } else if check_cr
            && let Some(i) = text
                .iter()
                .enumerate()
                .position(|(i, &b)| b == b'\r' && text.get(i + 1) != Some(&b'\n'))
        {
            self.fail_at(Error::ForbiddenCharacter, i..i + 1);
        }
    }

    /// Consumes complete lines. Each line contributes at most one closing-fence candidate.
    pub(super) fn frontmatter(&mut self, indented: bool) -> Kind {
        let bytes = self.bytes;
        let fence = bytes.iter().take_while(|&&b| b == b'-').count();
        let opening_end = line_end(bytes);
        self.at = fence;
        self.horizontal();
        if starts_name(self.rest()) {
            self.name();
            while matches!(self.byte(), Some(b'-' | b'.')) {
                self.at += 1;
                self.name();
            }
        }
        self.horizontal();
        if indented {
            self.fail_at(Error::InvalidFrontmatter, 0..fence);
        } else if self.at != opening_end {
            self.fail_at(Error::InvalidFrontmatter, fence..opening_end);
        } else if fence > 255 {
            self.fail_at(Error::InvalidFrontmatter, 0..0);
        }

        let mut fallback = (usize::MAX, 0, bytes.len(), Error::UnterminatedFrontmatter);
        let mut previous_end = 0;
        let mut start = 0;
        for line in bytes.split_inclusive(|&b| b == b'\n') {
            let end = start + line_end(line);
            if start != 0 {
                let body = &bytes[start..end];
                let indent = body.iter().take_while(|&&b| matches!(b, b' ' | b'\t')).count();
                let hashes = body[indent..].iter().take_while(|&&b| b == b'-').count();
                if indent == 0 && hashes >= fence {
                    self.at = end;
                    self.check_text(true);
                    if hashes != fence {
                        self.fail(Error::InvalidFrontmatter);
                    } else if !body[hashes..].iter().all(|b| matches!(b, b' ' | b'\t')) {
                        self.fail_at(Error::InvalidFrontmatter, start..end);
                    }
                    return Kind::Frontmatter;
                }
                let candidate = if indent == 0 && hashes >= 3 {
                    (0, 0, end, Error::InvalidFrontmatter)
                } else if body.starts_with(b"use ") {
                    (1, 0, previous_end, Error::UnterminatedFrontmatter)
                } else if body.starts_with(b"//!") {
                    (2, 0, previous_end, Error::UnterminatedFrontmatter)
                } else if body.starts_with(b"#![") {
                    (3, 0, previous_end, Error::UnterminatedFrontmatter)
                } else if hashes >= 3 {
                    (4, start, end, Error::InvalidFrontmatter)
                } else {
                    fallback
                };
                if candidate.0 < fallback.0 {
                    fallback = candidate;
                }
            }
            previous_end = end;
            start += line.len();
        }
        let (_, start, end, error) = fallback;
        self.at = end;
        self.check_text(true);
        self.fail_at(error, start..end);
        Kind::Frontmatter
    }

    fn horizontal(&mut self) {
        while matches!(self.byte(), Some(b' ' | b'\t')) {
            self.at += 1;
        }
    }
}

pub(super) fn is_shebang(mut bytes: &[u8]) -> bool {
    while let Some(&first) = bytes.first() {
        let mut c = Cursor::new(bytes);
        let ordinary = if bytes.starts_with(b"//") || bytes.starts_with(b"/*") {
            matches!(
                c.comment(),
                Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)
            )
        } else if ascii_space(first) || (!first.is_ascii() && unit(bytes).0.is_some_and(space)) {
            c.whitespace();
            true
        } else {
            false
        };
        if !ordinary {
            return first != b'[';
        }
        bytes = &bytes[c.at..];
    }
    true
}

pub(super) fn line_end(bytes: &[u8]) -> usize {
    match bytes.iter().position(|&b| b == b'\n') {
        Some(i) if i > 0 && bytes[i - 1] == b'\r' => i - 1,
        Some(i) => i,
        None => bytes.len(),
    }
}

/// Returns one logical scalar and its physical width. Invalid encodings retain their width.
pub(super) fn unit(bytes: &[u8]) -> (Option<char>, usize) {
    let Some(&first) = bytes.first() else { return (None, 0) };
    if first == b'\r' && bytes.get(1) == Some(&b'\n') {
        return (Some('\n'), 2);
    }
    if first.is_ascii() {
        return (Some(char::from(first)), 1);
    }
    let width = match first {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return (None, 1),
    };
    let mut chunks = bytes[..width.min(bytes.len())].utf8_chunks();
    if let Some(chunk) = chunks.next() {
        if let Some(c) = chunk.valid().chars().next() {
            return (Some(c), c.len_utf8());
        }
        return (None, chunk.invalid().len());
    }
    (None, 0)
}

pub(super) const fn punctuation(b: u8) -> bool {
    matches!(
        b,
        b';' | b','
            | b'.'
            | b'('
            | b')'
            | b'{'
            | b'}'
            | b'['
            | b']'
            | b'@'
            | b'#'
            | b'~'
            | b'?'
            | b':'
            | b'$'
            | b'='
            | b'!'
            | b'<'
            | b'>'
            | b'-'
            | b'&'
            | b'|'
            | b'+'
            | b'*'
            | b'/'
            | b'^'
            | b'%'
    )
}

fn ascii_space(b: u8) -> bool {
    matches!(b, 9..=13 | 32)
}

/// ASCII bytes that can continue an identifier.
const ASCII_NAME: [bool; 256] = {
    let mut names = [false; 256];
    let mut b = 0u8;
    while b < 128 {
        names[b as usize] = b.is_ascii_alphanumeric() || b == b'_';
        b += 1;
    }
    names
};

fn space(c: char) -> bool {
    matches!(
        c,
        '\t'..='\r' | ' ' | '\u{85}' | '\u{200e}' | '\u{200f}' | '\u{2028}' | '\u{2029}'
    )
}

fn properties(c: char) -> u32 {
    let limit = (u32::from(c) << 3) | 7;
    let end = EDGES.partition_point(|&edge| edge <= limit);
    EDGES[end - 1] & 7
}

pub(super) fn starts_name(bytes: &[u8]) -> bool {
    match bytes.first() {
        Some(b) if b.is_ascii() => b.is_ascii_alphabetic() || *b == b'_',
        Some(_) => unit(bytes).0.is_some_and(is_identifier_start),
        None => false,
    }
}

/// Whether a character can start a Rust identifier, including an underscore.
#[must_use]
pub fn is_identifier_start(c: char) -> bool {
    if c.is_ascii() {
        c.is_ascii_alphabetic() || c == '_'
    } else {
        properties(c) & 1 != 0
    }
}

/// Whether a character has the Unicode XID_Continue property used by Rust identifiers.
#[must_use]
pub fn is_identifier_continue(c: char) -> bool {
    if c.is_ascii() {
        ASCII_NAME[c as usize]
    } else {
        properties(c) & 2 != 0
    }
}

pub(super) fn emoji(c: char) -> bool {
    !c.is_ascii() && properties(c) & 4 != 0
}

fn keyword(word: &[u8], edition: Edition) -> bool {
    match word {
        b"as" | b"break" | b"const" | b"continue" | b"crate" | b"else" | b"enum" | b"extern" | b"false" | b"fn"
        | b"for" | b"if" | b"impl" | b"in" | b"let" | b"loop" | b"match" | b"mod" | b"move" | b"mut" | b"pub"
        | b"ref" | b"return" | b"self" | b"Self" | b"static" | b"struct" | b"super" | b"trait" | b"true" | b"type"
        | b"unsafe" | b"use" | b"where" | b"while" | b"abstract" | b"become" | b"box" | b"do" | b"final" | b"macro"
        | b"override" | b"priv" | b"typeof" | b"unsized" | b"virtual" | b"yield" => true,
        b"async" | b"await" | b"dyn" | b"try" => edition >= Edition::E2018,
        b"gen" => edition >= Edition::E2024,
        _ => false,
    }
}
