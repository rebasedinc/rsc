//! Independent literal diagnostics from the pinned raw lexer and literal validator.

use rsc_syntax::Error;
use rustc_lexer::{Base, LiteralKind as L, RawStrError};
use rustc_literal_escaper::{EscapeError, Mode, check_for_errors};

pub(super) fn error(text: &str, kind: L, suffix: usize) -> Option<Error> {
    let spelling = &text[..suffix];
    let result = match kind {
        L::Int { empty_int: true, .. } => Some(Error::MissingDigits),
        L::Int { base, .. } => radix(spelling, base),
        L::Float { empty_exponent, base } => {
            let end = spelling.find(['.', 'e', 'E']).unwrap_or(spelling.len());
            radix(&spelling[..end], base)
                .or_else(|| empty_exponent.then_some(Error::MissingDigits))
                .or_else(|| (base != Base::Decimal).then_some(Error::InvalidBase))
        }
        L::Char { terminated } => quoted(spelling, 1, Mode::Char, terminated),
        L::Byte { terminated } => quoted(spelling, 2, Mode::Byte, terminated),
        L::Str { terminated } => quoted(spelling, 1, Mode::Str, terminated),
        L::ByteStr { terminated } => quoted(spelling, 2, Mode::ByteStr, terminated),
        L::CStr { terminated } => quoted(spelling, 2, Mode::CStr, terminated),
        L::RawStr { n_hashes } => raw(spelling, n_hashes, 1, Mode::RawStr),
        L::RawByteStr { n_hashes } => raw(spelling, n_hashes, 2, Mode::RawByteStr),
        L::RawCStr { n_hashes } => raw(spelling, n_hashes, 2, Mode::RawCStr),
    };
    result.or_else(|| (&text[suffix..] == "_").then_some(Error::UnderscoreSuffix))
}

fn radix(spelling: &str, base: Base) -> Option<Error> {
    let last = match base {
        Base::Binary => b'1',
        Base::Octal => b'7',
        _ => return None,
    };
    spelling
        .bytes()
        .skip(2)
        .any(|c| c.is_ascii_digit() && c > last)
        .then_some(Error::InvalidBase)
}

fn quoted(spelling: &str, prefix: usize, mode: Mode, terminated: bool) -> Option<Error> {
    if !terminated {
        return Some(Error::UnterminatedLiteral);
    }
    contents(&spelling[prefix..spelling.len() - 1], mode)
}

fn raw(spelling: &str, hashes: Option<u8>, prefix: u32, mode: Mode) -> Option<Error> {
    if let Some(n) = hashes {
        let delimiter = usize::from(n) + 1;
        return contents(&spelling[prefix as usize + delimiter..spelling.len() - delimiter], mode);
    }
    rustc_lexer::validate_raw_str(spelling, prefix)
        .err()
        .map(|error| match error {
            RawStrError::InvalidStarter { .. } => Error::InvalidRawOpener,
            RawStrError::NoTerminator { .. } => Error::UnterminatedLiteral,
            RawStrError::TooManyDelimiters { .. } => Error::TooManyHashes,
        })
}

fn contents(text: &str, mode: Mode) -> Option<Error> {
    let mut first = None;
    check_for_errors(text, mode, |_, err| {
        if err.is_fatal() {
            first.get_or_insert(match err {
                EscapeError::ZeroChars | EscapeError::MoreThanOneChar => Error::CharacterLength,
                EscapeError::BareCarriageReturn
                | EscapeError::BareCarriageReturnInRawString
                | EscapeError::EscapeOnlyChar => Error::ForbiddenCharacter,
                EscapeError::NonAsciiCharInByte => Error::NonAsciiByte,
                EscapeError::NulInCStr => Error::InteriorNul,
                _ => Error::InvalidEscape,
            });
        }
    });
    first
}
