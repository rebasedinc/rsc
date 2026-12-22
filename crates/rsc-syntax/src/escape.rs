//! Validation of literal contents in physical source coordinates.

use alloc::{format, string::String};
use core::{ops::Range, str::Chars};

use crate::{Error, Literal, LiteralExpr, scan::Cursor};

impl LiteralExpr<'_> {
    /// The ASCII value of an unsuffixed character or byte literal, including an escape.
    pub fn ascii(self) -> Option<u8> {
        let (body, byte) = match self.text() {
            [b'\'', body @ .., b'\''] => (body, false),
            [b'b', b'\'', body @ .., b'\''] => (body, true),
            _ => return None,
        };
        let mut chars = core::str::from_utf8(body).ok()?.chars();
        let value = match chars.next()? {
            '\\' => escape(&mut chars, byte, false).ok()?,
            '\r' | '\n' | '\t' | '\'' => return None,
            c => c,
        };
        if !chars.as_str().is_empty() || !value.is_ascii() {
            return None;
        }
        u8::try_from(value).ok()
    }
}

impl Cursor<'_> {
    pub(super) fn validate_body(&mut self, body: Range<usize>, form: Literal) {
        let text = match core::str::from_utf8(&self.bytes[body.clone()]) {
            Ok(text) => text,
            Err(error) => {
                self.invalid_utf8(body.start, body.end, error);
                return;
            }
        };
        let raw = matches!(form, Literal::RawStr | Literal::RawByteStr | Literal::RawCStr);
        let byte = matches!(form, Literal::Byte | Literal::ByteStr | Literal::RawByteStr);
        let c_string = matches!(form, Literal::CStr | Literal::RawCStr);
        let single = matches!(form, Literal::Byte | Literal::Char);
        let mut chars = text.chars();
        if single && text.is_empty() {
            self.fail_at(Error::CharacterLength, body.clone());
        }
        while let Some(mut c) = chars.next() {
            let end = body.end - chars.as_str().len();
            let start = end - c.len_utf8();
            if c == '\r' {
                if chars.as_str().starts_with('\n') {
                    chars.next();
                    c = '\n';
                } else {
                    self.fail_at(Error::ForbiddenCharacter, start..end);
                }
            }
            if !raw && c == '\\' {
                if !single && (chars.as_str().starts_with('\n') || chars.as_str().starts_with("\r\n")) {
                    chars = chars.as_str().trim_start_matches([' ', '\t', '\r', '\n']).chars();
                    continue;
                }
                match escape(&mut chars, byte, c_string) {
                    Ok(value) => c = value,
                    Err(error) => {
                        let stop = body.end - chars.as_str().len();
                        let first = match error {
                            EscapeError::Sequence => start,
                            EscapeError::Character(ch) => stop - ch.len_utf8(),
                        };
                        self.fail_at(Error::InvalidEscape, first..stop);
                    }
                }
            } else if byte && !c.is_ascii() {
                self.fail_at(Error::NonAsciiByte, start..end);
            } else if single && matches!(c, '\n' | '\t' | '\'') {
                self.fail_at(Error::ForbiddenCharacter, start..end);
            }
            if c_string && c == '\0' {
                self.fail_at(Error::InteriorNul, start..body.end - chars.as_str().len());
            }
            if single {
                if !chars.as_str().is_empty() {
                    self.fail(Error::CharacterLength);
                }
                break;
            }
        }
    }
}

enum EscapeError {
    Sequence,
    Character(char),
}

fn escape(chars: &mut Chars<'_>, byte: bool, c_string: bool) -> Result<char, EscapeError> {
    use EscapeError::{Character, Sequence};
    match chars.next() {
        Some('0') => Ok('\0'),
        Some('n') => Ok('\n'),
        Some('r') => Ok('\r'),
        Some('t') => Ok('\t'),
        Some(c @ ('\\' | '"' | '\'')) => Ok(c),
        Some('x') => {
            let mut digit = || {
                let c = chars.next().ok_or(Sequence)?;
                c.to_digit(16).ok_or(Character(c))
            };
            let value = (digit()? << 4) | digit()?;
            if value > 127 && !(byte || c_string) {
                return Err(Sequence);
            }
            char::from_u32(value).ok_or(Sequence)
        }
        Some('u') => {
            if chars.next() != Some('{') {
                return Err(Sequence);
            }
            let mut value = 0;
            let mut digits = 0usize;
            for c in chars.by_ref() {
                if c == '}' {
                    if byte || !(1..=6).contains(&digits) {
                        return Err(Sequence);
                    }
                    return char::from_u32(value).ok_or(Sequence);
                }
                if c == '_' && digits != 0 {
                    continue;
                }
                let digit = c.to_digit(16).ok_or(Character(c))?;
                // Consume the entire escape for its range. Only six digits can contribute to a scalar.
                if digits < 6 {
                    value = (value << 4) | digit;
                }
                digits += 1;
            }
            Err(Sequence)
        }
        Some(c) => Err(Character(c)),
        None => Err(Sequence),
    }
}

/// The characters of one string token with their byte ranges in the token. A broken escape gives `None`.
#[derive(Clone, Debug)]
pub(crate) struct StringChars<'a> {
    /// The token without its closing quote.
    text: &'a str,
    raw: bool,
    at: usize,
}

impl StringChars<'_> {
    /// The end of the last character.
    pub(crate) fn offset(&self) -> usize {
        self.at
    }
}

impl Iterator for StringChars<'_> {
    type Item = Option<(Range<usize>, char)>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let start = self.at;
            let mut chars = self.text.get(start..)?.chars();
            let mut value = Some(chars.next()?);
            match value {
                Some('\r') => value = chars.next().filter(|&c| c == '\n'),
                Some('"') if !self.raw => value = None,
                Some('\\') if !self.raw => {
                    if chars.as_str().starts_with('\n') || chars.as_str().starts_with("\r\n") {
                        self.at = self.text.len() - chars.as_str().trim_start_matches([' ', '\t', '\r', '\n']).len();
                        continue;
                    }
                    value = escape(&mut chars, false, false).ok();
                }
                _ => {}
            }
            self.at = self.text.len() - chars.as_str().len();
            return Some(value.map(|c| (start..self.at, c)));
        }
    }
}

impl Literal {
    /// Decode a complete unsuffixed string token. Keep raw contents and apply Rust line continuations.
    pub fn string_value(self, text: &str) -> Option<String> {
        self.string_chars(text)?.map(|c| Some(c?.1)).collect()
    }

    pub(crate) fn char_value(self, text: &str) -> Option<char> {
        let mut chars = text.strip_prefix('\'')?.strip_suffix('\'')?.chars();
        let value = match chars.next()? {
            '\\' => escape(&mut chars, false, false).ok()?,
            c => c,
        };
        (self == Self::Char && chars.next().is_none()).then_some(value)
    }

    pub(crate) fn string_chars(self, text: &str) -> Option<StringChars<'_>> {
        let raw = match self {
            Self::Str => false,
            Self::RawStr => true,
            _ => return None,
        };
        let (at, body) = if raw {
            let rest = text.strip_prefix('r')?;
            let (hashes, content) = rest.split_once('"')?;
            if hashes.len() > 255 || !hashes.bytes().all(|b| b == b'#') {
                return None;
            }
            let body = content.strip_suffix(hashes)?.strip_suffix('"')?;
            if body.contains(&format!("\"{hashes}")) {
                return None;
            }
            (hashes.len() + 2, body)
        } else {
            (1, text.strip_prefix('"')?.strip_suffix('"')?)
        };
        Some(StringChars {
            text: text.get(..at + body.len())?,
            raw,
            at,
        })
    }
}
