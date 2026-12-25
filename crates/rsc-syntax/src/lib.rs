//! Lossless Rust tokens and syntax trees in the original source byte coordinates.

#![no_std]

extern crate alloc;

mod align;
mod arguments;
pub mod ast;
pub mod format;
mod parser;
mod tree;
pub use align::{Alignment, Change};
pub use parser::edit::{OwnedRevision, ParseRevision};
pub use parser::{Fragments, stream};
pub use tree::{
    Children, Condition, Element, LiteralExpr, NodeKind, ParseDiagnostic, ParseError, SyntaxNode, SyntaxOperator,
    SyntaxTree, list_member, parse, parse_expression,
};

mod escape;
mod literal;
mod scan;
mod unicode_data;
pub use scan::{is_identifier_continue, is_identifier_start};

/// The Rust edition selected by the source file's project.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Edition {
    /// Rust 2015.
    E2015,
    /// Rust 2018.
    E2018,
    /// Rust 2021.
    E2021,
    /// Rust 2024.
    E2024,
}

/// The documentation role of a comment.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Doc {
    /// An ordinary comment.
    None,
    /// Documents the containing item.
    Inner,
    /// Documents the following item.
    Outer,
}

/// The radix of an integer spelling.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Base {
    /// Binary.
    Binary,
    /// Octal.
    Octal,
    /// Decimal.
    Decimal,
    /// Hexadecimal.
    Hexadecimal,
}

/// The lexical form of a literal, before interpreting its suffix.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Literal {
    /// An integer spelling.
    Integer(Base),
    /// A number with a decimal point or exponent.
    Float,
    /// One character.
    Char,
    /// One byte.
    Byte,
    /// A quoted string.
    Str,
    /// A quoted byte string.
    ByteStr,
    /// A quoted C string.
    CStr,
    /// A raw string.
    RawStr,
    /// A raw byte string.
    RawByteStr,
    /// A raw C string.
    RawCStr,
}

/// The source class. Punctuation retains its exact ASCII spelling.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Kind {
    /// A leading UTF-8 byte-order mark.
    Bom,
    /// A script interpreter line.
    Shebang,
    /// A frontmatter section at the beginning of a file.
    Frontmatter,
    /// Rust pattern whitespace.
    Whitespace,
    /// A line comment.
    LineComment(Doc),
    /// A nested block comment.
    BlockComment(Doc),
    /// An identifier, including a contextual keyword outside its syntax context.
    Ident,
    /// A strict or reserved keyword in the selected edition.
    Keyword,
    /// A raw identifier.
    RawIdent,
    /// A forced keyword spelling in the pinned compiler.
    ForcedKeyword,
    /// A lifetime or label.
    Lifetime,
    /// A raw lifetime or label.
    RawLifetime,
    /// A literal, including its source suffix.
    Literal(Literal),
    /// An ASCII punctuation character or delimiter.
    Punct(u8),
    /// A reserved sequence of hashes or a guarded string.
    Guarded,
    /// A source character or encoding unit outside the lexical grammar.
    Invalid,
}

/// The first lexical defect in a token. Encoding errors take precedence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    /// The token contains malformed UTF-8.
    InvalidUtf8,
    /// The character cannot begin a Rust token.
    UnknownCharacter,
    /// The identifier includes an ineligible character.
    InvalidIdentifier,
    /// Rust reserves this raw name.
    ForbiddenRawName,
    /// The edition reserves this literal or lifetime prefix.
    ReservedPrefix,
    /// The edition reserves this sequence of hashes or guarded string.
    ReservedHashes,
    /// The lifetime name starts with a digit or includes emoji.
    InvalidLifetime,
    /// The comment reaches the end of the input before its closing delimiter.
    UnterminatedComment,
    /// The literal lacks its closing delimiter.
    UnterminatedLiteral,
    /// The raw literal opener lacks a quotation mark.
    InvalidRawOpener,
    /// A raw literal uses more than 255 opening hashes.
    TooManyHashes,
    /// The literal requires digits after its base prefix or exponent.
    MissingDigits,
    /// A digit or floating-point spelling is invalid for the base.
    InvalidBase,
    /// The escape sequence is invalid for this literal.
    InvalidEscape,
    /// A character or byte literal has an invalid number of characters.
    CharacterLength,
    /// A byte literal contains a character outside ASCII.
    NonAsciiByte,
    /// A C string contains a null byte.
    InteriorNul,
    /// The literal or documentation comment contains a forbidden character.
    ForbiddenCharacter,
    /// A literal has the reserved single underscore suffix.
    UnderscoreSuffix,
    /// The frontmatter fence or its information string is invalid.
    InvalidFrontmatter,
    /// The frontmatter lacks a closing fence.
    UnterminatedFrontmatter,
}

/// One nonempty region in the original file. An error preserves its recoverable class.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Token {
    /// The byte offsets in the input to [`lex`].
    pub range: core::ops::Range<usize>,
    /// The lexical class.
    pub kind: Kind,
    /// The reason this token is invalid, when present.
    pub error: Option<Error>,
}

/// Scans one complete source file. The iterator borrows its bytes and allocates no token buffer.
pub fn lex(source: &[u8], edition: Edition) -> Lexer<'_> {
    Lexer {
        source,
        edition,
        offset: 0,
        preamble: true,
    }
}

/// A forward scan. Each step consumes at least one of the remaining source bytes.
#[derive(Debug)]
pub struct Lexer<'a> {
    source: &'a [u8],
    edition: Edition,
    offset: usize,
    preamble: bool,
}

impl Lexer<'_> {
    fn preamble_token(&mut self, cursor: &mut scan::Cursor<'_>, first: u8) -> Kind {
        let bytes = cursor.bytes;
        let start = self.offset;
        let after_bom = start == scan::BOM.len() && self.source.starts_with(scan::BOM);
        let kind = if start == 0 && bytes.starts_with(scan::BOM) {
            cursor.at = scan::BOM.len();
            Kind::Bom
        } else if (start == 0 || after_bom) && bytes.starts_with(b"#!") && scan::is_shebang(&bytes[2..]) {
            cursor.at = scan::line_end(bytes);
            cursor.check_text(false);
            Kind::Shebang
        } else if bytes.starts_with(b"---") {
            let indented = start != 0 && !after_bom && self.source[start - 1] != b'\n';
            cursor.frontmatter(indented)
        } else {
            cursor.token(first, self.edition)
        };
        self.preamble = matches!(kind, Kind::Whitespace | Kind::Bom | Kind::Shebang);
        kind
    }

    #[inline]
    fn next_with_range(&mut self) -> Option<(Token, core::ops::Range<usize>)> {
        let start = self.offset;
        let bytes = self.source.get(start..)?;
        let first = *bytes.first()?;
        let mut cursor = scan::Cursor::new(bytes);
        let kind = if self.preamble {
            self.preamble_token(&mut cursor, first)
        } else {
            cursor.token(first, self.edition)
        };
        assert!(cursor.at > 0 && cursor.at <= bytes.len());
        self.offset += cursor.at;
        let token = Token {
            range: start..self.offset,
            kind,
            error: cursor.error,
        };
        let range = match cursor.detail {
            Some(detail) => {
                // Empty character bodies and missing raw string terminators have point diagnostics.
                assert!(bytes[..cursor.at].get(detail.clone()).is_some());
                let mut first = start + detail.start;
                if kind == Kind::Frontmatter
                    && cursor.error == Some(Error::InvalidFrontmatter)
                    && detail.start == 0
                    && !detail.is_empty()
                {
                    // The opening fence can include indentation in a preceding whitespace token.
                    first -= self.source[..start]
                        .iter()
                        .rev()
                        .take_while(|&&b| matches!(b, b' ' | b'\t'))
                        .count();
                }
                first..start + detail.end
            }
            None => token.range.clone(),
        };
        Some((token, range))
    }
}

impl Iterator for Lexer<'_> {
    type Item = Token;

    #[inline]
    fn next(&mut self) -> Option<Token> {
        self.next_with_range().map(|(token, _)| token)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (
            usize::from(self.offset < self.source.len()),
            Some(self.source.len() - self.offset),
        )
    }
}

impl core::iter::FusedIterator for Lexer<'_> {}
