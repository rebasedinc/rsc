//! Validation of literal contents in physical source coordinates.

use core::{ops::Range, str::Chars};

use crate::{Error, Literal, scan::Cursor};

impl Cursor<'_> {
    pub(super) fn validate_body(&mut self, body: Range<usize>, form: Literal) {
        let Ok(text) = core::str::from_utf8(&self.bytes[body]) else {
            self.error = Some(Error::InvalidUtf8);
            return;
        };
        let raw = matches!(form, Literal::RawStr | Literal::RawByteStr | Literal::RawCStr);
        let byte = matches!(form, Literal::Byte | Literal::ByteStr | Literal::RawByteStr);
        let c_string = matches!(form, Literal::CStr | Literal::RawCStr);
        let single = matches!(form, Literal::Byte | Literal::Char);
        let mut chars = text.chars();
        if single && text.is_empty() {
            self.fail(Error::CharacterLength);
        }
        while let Some(mut c) = chars.next() {
            if c == '\r' {
                if chars.as_str().starts_with('\n') {
                    chars.next();
                    c = '\n';
                } else {
                    self.fail(Error::ForbiddenCharacter);
                }
            }
            if !raw && c == '\\' {
                if !single && (chars.as_str().starts_with('\n') || chars.as_str().starts_with("\r\n")) {
                    chars = chars.as_str().trim_start_matches([' ', '\t', '\r', '\n']).chars();
                    continue;
                }
                match escape(&mut chars, byte, c_string) {
                    Ok(value) => c = value,
                    Err(reason) => self.fail(reason),
                }
            } else if byte && !c.is_ascii() {
                self.fail(Error::NonAsciiByte);
            } else if single && matches!(c, '\n' | '\t' | '\'') {
                self.fail(Error::ForbiddenCharacter);
            }
            if c_string && c == '\0' {
                self.fail(Error::InteriorNul);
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

fn escape(chars: &mut Chars<'_>, byte: bool, c_string: bool) -> Result<char, Error> {
    match chars.next() {
        Some('0') => Ok('\0'),
        Some('n') => Ok('\n'),
        Some('r') => Ok('\r'),
        Some('t') => Ok('\t'),
        Some(c @ ('\\' | '"' | '\'')) => Ok(c),
        Some('x') => {
            let mut digit = || chars.next().and_then(|c| c.to_digit(16)).ok_or(Error::InvalidEscape);
            let value = (digit()? << 4) | digit()?;
            if value > 127 && !(byte || c_string) {
                return Err(Error::InvalidEscape);
            }
            char::from_u32(value).ok_or(Error::InvalidEscape)
        }
        Some('u') if !byte && chars.next() == Some('{') => {
            let mut value = 0;
            let mut digits = 0;
            for c in chars.by_ref() {
                if c == '}' && digits != 0 {
                    return char::from_u32(value).ok_or(Error::InvalidEscape);
                }
                if c == '_' && digits != 0 {
                    continue;
                }
                if digits == 6 {
                    break;
                }
                value = (value << 4) | c.to_digit(16).ok_or(Error::InvalidEscape)?;
                digits += 1;
            }
            Err(Error::InvalidEscape)
        }
        _ => Err(Error::InvalidEscape),
    }
}
