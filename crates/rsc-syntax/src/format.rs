//! The placeholders of a format string, as the pinned compiler reads them.

use alloc::string::String;
use core::ops::Range;

use crate::escape::StringChars;
use crate::{Literal, ParseDiagnostic, ParseError, is_identifier_continue, is_identifier_start};

/// How a placeholder selects one argument.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Position {
    /// `{}` or `.*` takes the next argument.
    Next(usize),
    /// A written number.
    Index(usize),
    /// A written name. Without a named argument, the scope of the literal supplies the value.
    Name(String),
}

/// One argument that a placeholder uses.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Argument {
    /// The selection.
    pub position: Position,
    /// Bytes of the name, number or star in the literal token. Before an implicit value, only white space.
    pub range: Range<usize>,
}

/// One `{..}` of a format string.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Placeholder {
    /// The formatted value.
    pub value: Argument,
    /// The argument of `.precision$` or `.*`.
    pub precision: Option<Argument>,
    /// The argument of `width$`.
    pub width: Option<Argument>,
    /// The written format type. `Display` has none, and each form of `Debug` gives `?`. It can be unknown.
    pub format: String,
}

/// The placeholders of one string token in order. The compiler rejects a string with an error.
/// The reader continues after the error, so an editor keeps the other placeholders.
#[derive(Clone, Debug)]
pub struct Placeholders<'a> {
    chars: StringChars<'a>,
    next: usize,
}

impl Literal {
    /// Read the placeholders of a complete unsuffixed string token. Another literal has none.
    pub fn placeholders(self, text: &str) -> Option<Placeholders<'_>> {
        Some(Placeholders {
            chars: self.string_chars(text)?,
            next: 0,
        })
    }
}

pub(crate) fn expected(range: Range<usize>, name: &'static str) -> ParseDiagnostic {
    ParseDiagnostic {
        range,
        reason: ParseError::Expected(name),
    }
}

impl Iterator for Placeholders<'_> {
    type Item = Result<Placeholder, ParseDiagnostic>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let start = self.chars.offset();
            let Some((range, brace)) = self.chars.next()? else {
                return Some(Err(expected(start..self.chars.offset(), "valid escape")));
            };
            // A doubled brace is text.
            if !matches!(brace, '{' | '}') || self.eat(brace) {
                continue;
            }
            return Some(if brace == '{' {
                self.placeholder()
            } else {
                Err(expected(range, "}}"))
            });
        }
    }
}

impl Placeholders<'_> {
    fn peek(&self) -> Option<char> {
        Some(self.chars.clone().next()??.1)
    }

    fn take(&mut self, accept: impl Fn(char) -> bool) -> Option<char> {
        let found = self.peek().filter(|&c| accept(c))?;
        self.chars.next();
        Some(found)
    }

    fn eat(&mut self, c: char) -> bool {
        self.take(|found| found == c).is_some()
    }

    fn spaces(&mut self) {
        while self.take(char::is_whitespace).is_some() {}
    }

    // The next character starts after a line continuation.
    fn start(&self) -> usize {
        match self.chars.clone().next() {
            Some(Some((range, _))) => range.start,
            _ => self.chars.offset(),
        }
    }

    // The compiler keeps each number in 16 bits.
    fn number(&mut self) -> Result<Option<usize>, ParseDiagnostic> {
        let start = self.start();
        let mut value = None;
        while let Some(digit) = self.take(|c| c.is_ascii_digit()).and_then(|c| c.to_digit(10)) {
            let next = value.unwrap_or(0) * 10 + digit as usize;
            if next > usize::from(u16::MAX) {
                return Err(expected(start..self.chars.offset(), "16-bit number"));
            }
            value = Some(next);
        }
        Ok(value)
    }

    // A keyword is a valid name. A lone underscore is not.
    fn word(&mut self) -> Result<String, ParseDiagnostic> {
        let start = self.start();
        let mut word = String::from_iter(self.take(is_identifier_start));
        while !word.is_empty()
            && let Some(c) = self.take(is_identifier_continue)
        {
            word.push(c);
        }
        if word == "_" {
            return Err(expected(start..self.chars.offset(), "argument name"));
        }
        Ok(word)
    }

    fn written(&mut self) -> Result<Option<Argument>, ParseDiagnostic> {
        let start = self.start();
        let position = match self.number()? {
            Some(index) => Position::Index(index),
            None => match self.word()? {
                name if name.is_empty() => return Ok(None),
                name => Position::Name(name),
            },
        };
        let range = start..self.chars.offset();
        Ok(Some(Argument { position, range }))
    }

    fn implicit(&mut self, range: Range<usize>) -> Argument {
        let position = Position::Next(self.next);
        self.next += 1;
        Argument { position, range }
    }

    // A width or precision uses an argument only as `5$` or `name$`. A word without `$` is the format type.
    fn count(&mut self) -> Result<Option<Argument>, ParseDiagnostic> {
        let mut ahead = self.clone();
        let argument = ahead.written()?;
        let used = argument.is_some() && ahead.eat('$');
        if used || matches!(&argument, Some(a) if matches!(a.position, Position::Index(_))) {
            *self = ahead;
        }
        Ok(argument.filter(|_| used))
    }

    fn placeholder(&mut self) -> Result<Placeholder, ParseDiagnostic> {
        let start = self.start();
        let written = self.written()?;
        self.spaces();
        let end = self.chars.offset().max(start);
        let (mut precision, mut width, mut format) = (None, None, String::new());
        if self.eat(':') {
            // Any character before an alignment fills the width.
            let mut ahead = self.clone();
            ahead.chars.next();
            if matches!(ahead.peek(), Some('<' | '^' | '>')) {
                *self = ahead;
            }
            self.take(|c| matches!(c, '<' | '^' | '>'));
            self.take(|c| matches!(c, '+' | '-'));
            self.eat('#');
            // A zero is a flag, except in the width `0$`.
            let mut ahead = self.clone();
            if ahead.eat('0') && ahead.peek() != Some('$') {
                *self = ahead;
            }
            width = self.count()?;
            if self.eat('.') {
                let star = self.start();
                precision = if self.eat('*') {
                    Some(self.implicit(star..self.chars.offset()))
                } else {
                    self.count()?
                };
            }
            // `x?` and `X?` are forms of `Debug`. The compiler reads no longer word after an `x`.
            let hexadecimal = self.take(|c| matches!(c, 'x' | 'X'));
            format = if self.eat('?') {
                "?".into()
            } else if let Some(letter) = hexadecimal {
                letter.into()
            } else {
                self.word()?
            };
        }
        self.spaces();
        // The precision of `.*` precedes the value.
        let value = written.unwrap_or_else(|| self.implicit(start..end));
        if !self.eat('}') {
            let at = self.start();
            return Err(expected(at..at, "}"));
        }
        Ok(Placeholder {
            value,
            precision,
            width,
            format,
        })
    }
}
