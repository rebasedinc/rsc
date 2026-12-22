//! Literal boundaries and lexical recovery.

use alloc::string::{String, ToString};

use crate::{
    Base, Edition, Error, Kind, Literal,
    scan::{Cursor, emoji, starts_name, unit},
};

impl Literal {
    /// Return the digits and radix of an unsuffixed integer token. Keep separators in the original spelling.
    pub fn integer_digits(self, text: &str) -> Option<(&str, u32)> {
        let Self::Integer(base) = self else { return None };
        let (digits, radix) = match base {
            Base::Binary => (text.strip_prefix("0b")?, 2),
            Base::Octal => (text.strip_prefix("0o")?, 8),
            Base::Decimal if text.as_bytes().first()?.is_ascii_digit() => (text, 10),
            Base::Decimal => return None,
            Base::Hexadecimal => (text.strip_prefix("0x")?, 16),
        };
        let mut cursor = Cursor::new(digits.as_bytes());
        (cursor.digits(base) && cursor.error.is_none() && cursor.rest().is_empty()).then_some((digits, radix))
    }

    /// The text of a literal token in the result of `concat!`. An integer is decimal. A float keeps its digits.
    /// The compiler rejects bytes, C strings, an unknown suffix and an integer above the range of `u128`.
    pub fn concat_value(self, text: &str) -> Option<String> {
        if !matches!(self, Self::Integer(_) | Self::Float) {
            return self
                .char_value(text)
                .map(String::from)
                .or_else(|| self.string_value(text));
        }
        let mut cursor = Cursor::new(text.as_bytes());
        cursor.numeric();
        let (number, suffix) = text.split_at_checked(cursor.at).filter(|_| cursor.error.is_none())?;
        let digits = number.replace('_', "");
        match (self, suffix) {
            (Self::Float, "") | (Self::Float | Self::Integer(Base::Decimal), "f16" | "f32" | "f64" | "f128") => {
                Some(digits)
            }
            (
                Self::Integer(_),
                "" | "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64" | "u128" | "usize",
            ) => {
                let (digits, radix) = self.integer_digits(&digits)?;
                Some(u128::from_str_radix(digits, radix).ok()?.to_string())
            }
            _ => None,
        }
    }
}

impl Cursor<'_> {
    pub(super) fn number(&mut self) -> Kind {
        let form = self.numeric();
        self.suffix();
        Kind::Literal(form)
    }

    // The base, the digits and the exponent. The suffix follows.
    fn numeric(&mut self) -> Literal {
        let base = match self.bytes {
            [b'0', b'b', ..] => Base::Binary,
            [b'0', b'o', ..] => Base::Octal,
            [b'0', b'x', ..] => Base::Hexadecimal,
            _ => Base::Decimal,
        };
        self.at = if base == Base::Decimal { 0 } else { 2 };
        let digits = self.digits(base);
        let mut form = Literal::Integer(base);
        if !digits {
            self.fail(Error::MissingDigits);
        } else {
            let mut exponent = true;
            if let [b'.', tail @ ..] = self.rest()
                && !tail.starts_with(b".")
                && !starts_name(tail)
            {
                self.at += 1;
                form = Literal::Float;
                exponent = self.byte().is_some_and(|b| b.is_ascii_digit());
                if exponent {
                    self.digits(Base::Decimal);
                }
            }
            if exponent && matches!(self.byte(), Some(b'e' | b'E')) {
                self.at += 1;
                form = Literal::Float;
                if matches!(self.byte(), Some(b'+' | b'-')) {
                    self.at += 1;
                }
                if !self.digits(Base::Decimal) {
                    self.fail(Error::MissingDigits);
                }
            }
            if form == Literal::Float && base != Base::Decimal {
                // A nondecimal float rejects the entire numeric part, even with a bad digit.
                self.fail(Error::InvalidBase);
                if self.error == Some(Error::InvalidBase) {
                    self.detail = Some(0..self.at);
                }
            }
        }
        form
    }

    fn digits(&mut self, base: Base) -> bool {
        let mut found = false;
        while let Some(b) = self.byte() {
            if b != b'_' {
                if !(b.is_ascii_digit() || base == Base::Hexadecimal && b.is_ascii_hexdigit()) {
                    break;
                }
                found = true;
                if base == Base::Binary && b > b'1' || base == Base::Octal && b > b'7' {
                    self.fail_at(Error::InvalidBase, self.at..self.at + 1);
                }
            }
            self.at += 1;
        }
        found
    }

    pub(super) fn lifetime_or_char(&mut self, edition: Edition) -> Kind {
        let tail = &self.bytes[1..];
        let (first, width) = unit(tail);
        if tail.get(width) == Some(&b'\'')
            || !starts_name(tail) && !first.is_some_and(|c| c.is_ascii_digit() || emoji(c))
        {
            return self.quoted(Literal::Char);
        }
        if edition >= Edition::E2021
            && let [b'r', b'#', name @ ..] = tail
            && starts_name(name)
        {
            self.at = 3;
            let kind = self.raw_name(Kind::RawLifetime);
            if self.byte() == Some(b'\'') {
                self.fail(Error::CharacterLength);
            }
            return kind;
        }
        self.at = 1;
        self.name_with_emoji();
        if self.take(b'\'') {
            self.error = Some(Error::CharacterLength);
            Kind::Literal(Literal::Char)
        } else {
            let starts_with_digit = first.is_some_and(|c| c.is_ascii_digit());
            if self.byte() == Some(b'#') && !starts_with_digit {
                // The pin classifies the prefix before it reports emoji in a lifetime.
                self.error = (edition >= Edition::E2021).then_some(Error::ReservedPrefix);
            } else if starts_with_digit || self.error.is_some() {
                self.error = Some(Error::InvalidLifetime);
            }
            Kind::Lifetime
        }
    }

    pub(super) fn quoted(&mut self, form: Literal) -> Kind {
        if self.quoted_body(form) {
            self.suffix();
        }
        Kind::Literal(form)
    }

    /// Leaves the cursor after the closing quote or at the recovery boundary.
    fn quoted_body(&mut self, form: Literal) -> bool {
        let single = matches!(form, Literal::Char | Literal::Byte);
        let quote = self.bytes[self.at];
        self.at += 1;
        let start = self.at;
        let (_, width) = unit(self.rest());
        if single && self.byte() != Some(b'\\') && self.rest().get(width) == Some(&quote) {
            self.at += width;
        } else {
            while let Some(b) = self.byte() {
                let crlf = b == b'\r' && self.rest().get(1) == Some(&b'\n');
                let width = 1 + usize::from(crlf);
                if b == quote || single && (b == b'/' || (b == b'\n' || crlf) && self.rest().get(width) != Some(&quote))
                {
                    break;
                }
                self.at += width;
                if b == b'\\' {
                    self.advance();
                }
            }
        }
        let body = start..self.at;
        let closed = self.take(quote);
        if !closed {
            self.fail(Error::UnterminatedLiteral);
        }
        self.validate_body(body, form);
        closed
    }

    pub(super) fn raw_string(&mut self, form: Literal) -> Kind {
        let hashes = self.rest().iter().take_while(|&&b| b == b'#').count();
        self.at += hashes;
        if !self.take(b'"') {
            self.advance();
            self.fail(Error::InvalidRawOpener);
            self.check_text(false);
            return Kind::Literal(form);
        }
        let start = self.at;
        loop {
            let Some(offset) = self.rest().iter().position(|&b| b == b'"') else {
                self.at = self.bytes.len();
                self.fail_at(Error::UnterminatedLiteral, 0..0);
                self.validate_body(start..self.at, form);
                break;
            };
            self.at += offset;
            let end = self.at;
            self.at += 1;
            let close = self.rest().iter().take(hashes).take_while(|&&b| b == b'#').count();
            self.at += close;
            if close == hashes {
                if hashes > 255 {
                    self.fail(Error::TooManyHashes);
                }
                self.validate_body(start..end, form);
                if hashes <= 255 {
                    self.suffix();
                }
                break;
            }
        }
        Kind::Literal(form)
    }

    pub(super) fn guarded(&mut self) -> Kind {
        let hashes = self.bytes.iter().take_while(|&&b| b == b'#').count();
        self.at = hashes;
        if self.byte() != Some(b'"') {
            // The first adjacent pair is reserved. Keep the entire run as one token.
            self.fail_at(Error::ReservedHashes, 0..2);
        } else {
            self.fail(Error::ReservedHashes);
            if self.quoted_body(Literal::Str) {
                self.at += self.rest().iter().take(hashes).take_while(|&&b| b == b'#').count();
                self.suffix();
            } else if self.error != Some(Error::InvalidUtf8) {
                self.error = Some(Error::UnterminatedLiteral);
                self.detail = Some(hashes..self.at);
            }
        }
        Kind::Guarded
    }
}
