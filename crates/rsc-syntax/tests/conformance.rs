//! Independent lexical examples in original source coordinates.

use rsc_syntax::{Base, Doc, Edition, Error, Kind, Literal, Token, lex};

type Case<'a> = (&'a [u8], Kind, Option<Error>);

fn stream(source: &[u8], edition: Edition, expected: &[Case<'_>]) {
    let mut start = 0;
    let mut tokens = lex(source, edition);
    for &(spelling, kind, error) in expected {
        let end = start + spelling.len();
        assert_eq!(source.get(start..end), Some(spelling));
        assert_eq!(
            tokens.next(),
            Some(Token {
                range: start..end,
                kind,
                error
            }),
            "{spelling:?} in {edition:?}"
        );
        start = end;
    }
    assert_eq!(start, source.len());
    assert_eq!(tokens.next(), None);
}

fn one(source: &[u8], kind: Kind, error: Option<Error>) {
    stream(source, Edition::E2024, &[(source, kind, error)]);
}

/// A formatter needs the original line endings, script line, and indentation around a frontmatter fence.
#[test]
fn physical_preamble() {
    stream(
        b"\xef\xbb\xbf#!/bin/rust\r\n---cargo\r\nx\r\n---\r\nfn",
        Edition::E2024,
        &[
            (b"\xef\xbb\xbf", Kind::Bom, None),
            (b"#!/bin/rust", Kind::Shebang, None),
            (b"\r\n", Kind::Whitespace, None),
            (b"---cargo\r\nx\r\n---", Kind::Frontmatter, None),
            (b"\r\n", Kind::Whitespace, None),
            (b"fn", Kind::Keyword, None),
        ],
    );
    stream(
        b"#! /*x*/ [a]",
        Edition::E2021,
        &[
            (b"#", Kind::Punct(b'#'), None),
            (b"!", Kind::Punct(b'!'), None),
            (b" ", Kind::Whitespace, None),
            (b"/*x*/", Kind::BlockComment(Doc::None), None),
            (b" ", Kind::Whitespace, None),
            (b"[", Kind::Punct(b'['), None),
            (b"a", Kind::Ident, None),
            (b"]", Kind::Punct(b']'), None),
        ],
    );
    stream(
        b" ---\n---",
        Edition::E2018,
        &[
            (b" ", Kind::Whitespace, None),
            (b"---\n---", Kind::Frontmatter, Some(Error::InvalidFrontmatter)),
        ],
    );
    stream(
        b"---\r\nx\r\nuse m",
        Edition::E2018,
        &[
            (b"---\r\nx", Kind::Frontmatter, Some(Error::UnterminatedFrontmatter)),
            (b"\r\n", Kind::Whitespace, None),
            (b"use", Kind::Keyword, None),
            (b" ", Kind::Whitespace, None),
            (b"m", Kind::Ident, None),
        ],
    );
}

/// Edited bytes must survive an invalid encoding, including inside a comment, literal, or script line.
#[test]
fn malformed_encodings() {
    stream(
        b"a\xe2\x82+\x80x",
        Edition::E2024,
        &[
            (b"a", Kind::Ident, None),
            (b"\xe2\x82", Kind::Invalid, Some(Error::InvalidUtf8)),
            (b"+", Kind::Punct(b'+'), None),
            (b"\x80", Kind::Invalid, Some(Error::InvalidUtf8)),
            (b"x", Kind::Ident, None),
        ],
    );
    for (bytes, kind) in [
        (b"//\xff".as_slice(), Kind::LineComment(Doc::None)),
        (b"/*\xff", Kind::BlockComment(Doc::None)),
        (b"\"\xff\"", Kind::Literal(Literal::Str)),
        (b"'\xff'", Kind::Literal(Literal::Char)),
        (b"#!\xff", Kind::Shebang),
        (b"---\n\xff\n---", Kind::Frontmatter),
        (b"##\"\xff\"##", Kind::Guarded),
        (b"r#\xff", Kind::Literal(Literal::RawStr)),
    ] {
        one(bytes, kind, Some(Error::InvalidUtf8));
    }
}

/// Edition changes affect macro token counts, reserved prefixes, and the spelling of raw lifetimes.
#[test]
fn editions_and_hashes() {
    let pound = (b"#".as_slice(), Kind::Punct(b'#'), None);
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021] {
        stream(b"###", edition, &[pound; 3]);
    }
    one(b"###", Kind::Guarded, Some(Error::ReservedHashes));
    one(b"##\"edit", Kind::Guarded, Some(Error::UnterminatedLiteral));
    let space = (b" ".as_slice(), Kind::Whitespace, None);
    stream(b"# # #", Edition::E2024, &[pound, space, pound, space, pound]);
    let name = "'🐛".as_bytes();
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let error = (edition >= Edition::E2021).then_some(Error::ReservedPrefix);
        stream("'🐛#".as_bytes(), edition, &[(name, Kind::Lifetime, error), pound]);
        stream(name, edition, &[(name, Kind::Lifetime, Some(Error::InvalidLifetime))]);
    }
    for edition in [Edition::E2015, Edition::E2018] {
        stream(
            b"k#fn 'r#a c\"\" gen",
            edition,
            &[
                (b"k", Kind::Ident, None),
                pound,
                (b"fn", Kind::Keyword, None),
                space,
                (b"'r", Kind::Lifetime, None),
                pound,
                (b"a", Kind::Ident, None),
                space,
                (b"c", Kind::Ident, None),
                (b"\"\"", Kind::Literal(Literal::Str), None),
                space,
                (b"gen", Kind::Ident, None),
            ],
        );
    }
    for edition in [Edition::E2021, Edition::E2024] {
        stream(
            b"k#fn 'r#a c\"\" x#",
            edition,
            &[
                (b"k#fn", Kind::ForcedKeyword, None),
                space,
                (b"'r#a", Kind::RawLifetime, None),
                space,
                (b"c\"\"", Kind::Literal(Literal::CStr), None),
                space,
                (b"x", Kind::Ident, Some(Error::ReservedPrefix)),
                pound,
            ],
        );
    }
}

/// Strict and reserved keywords change edition. Contextual keywords remain available as ordinary names.
#[test]
fn keyword_table() {
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        for word in
            "as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while abstract become box do final macro override priv typeof unsized virtual yield"
                .split_whitespace()
        {
            stream(word.as_bytes(), edition, &[(word.as_bytes(), Kind::Keyword, None)]);
        }
        for word in [
            "async",
            "await",
            "dyn",
            "try",
            "gen",
            "safe",
            "macro_rules",
            "raw",
            "union",
        ] {
            let keyword = match word {
                "async" | "await" | "dyn" | "try" => edition >= Edition::E2018,
                "gen" => edition >= Edition::E2024,
                _ => false,
            };
            stream(
                word.as_bytes(),
                edition,
                &[(word.as_bytes(), if keyword { Kind::Keyword } else { Kind::Ident }, None)],
            );
        }
    }
    one(b"r#type", Kind::RawIdent, None);
    one(b"r#Self", Kind::RawIdent, Some(Error::ForbiddenRawName));
    one(b"'r#_", Kind::RawLifetime, Some(Error::ForbiddenRawName));
    one("Δa\u{0301}\u{200c}".as_bytes(), Kind::Ident, None);
    one("a🐛\u{200d}🐛".as_bytes(), Kind::Ident, Some(Error::InvalidIdentifier));
    one("'🐛".as_bytes(), Kind::Lifetime, Some(Error::InvalidLifetime));
}

/// Radix, range, and method boundaries control which source text reaches type inference.
#[test]
fn numeric_literals() {
    let int = Kind::Literal(Literal::Integer(Base::Decimal));
    let dot = (b".".as_slice(), Kind::Punct(b'.'), None);
    stream(
        "0..2.α".as_bytes(),
        Edition::E2024,
        &[
            (b"0", int, None),
            dot,
            dot,
            (b"2", int, None),
            dot,
            ("α".as_bytes(), Kind::Ident, None),
        ],
    );
    one(b"0xFF_u8", Kind::Literal(Literal::Integer(Base::Hexadecimal)), None);
    one(
        b"0b10_2",
        Kind::Literal(Literal::Integer(Base::Binary)),
        Some(Error::InvalidBase),
    );
    one(
        b"0o_",
        Kind::Literal(Literal::Integer(Base::Octal)),
        Some(Error::MissingDigits),
    );
    one(b"1.25e-2f64", Kind::Literal(Literal::Float), None);
    one(b"1e+_", Kind::Literal(Literal::Float), Some(Error::MissingDigits));
    one(b"0b1.1", Kind::Literal(Literal::Float), Some(Error::InvalidBase));
    one(b"1f32", int, None);
}

/// Literal recovery preserves delimiter and suffix boundaries and identifies invalid escapes.
#[test]
fn quoted_literals() {
    for &(bytes, form, error) in &[
        (br#"'\\'"#.as_slice(), Literal::Char, None),
        (br#"'\u{1f_980}'"#, Literal::Char, None),
        (br#"b'\xff'"#, Literal::Byte, None),
        (br#"b'\u{61}'"#, Literal::Byte, Some(Error::InvalidEscape)),
        (br#""\x80""#, Literal::Str, Some(Error::InvalidEscape)),
        (b"'ab'", Literal::Char, Some(Error::CharacterLength)),
        ("b\"é\"".as_bytes(), Literal::ByteStr, Some(Error::NonAsciiByte)),
        (br#"c"\x00""#, Literal::CStr, Some(Error::InteriorNul)),
        (b"cr#\"a\0b\"#", Literal::RawCStr, Some(Error::InteriorNul)),
        (b"br\"x\x0dy\"", Literal::RawByteStr, Some(Error::ForbiddenCharacter)),
        (b"r##\"a\"#b\"##suffix", Literal::RawStr, None),
        (b"r#\"x", Literal::RawStr, Some(Error::UnterminatedLiteral)),
        (b"br#?", Literal::RawByteStr, Some(Error::InvalidRawOpener)),
        (b"r#\r\n", Literal::RawStr, Some(Error::InvalidRawOpener)),
        (b"'\r\n'", Literal::Char, Some(Error::ForbiddenCharacter)),
        (b"\"a\\\r\n b\"", Literal::Str, None),
        (b"\"x\"_", Literal::Str, Some(Error::UnderscoreSuffix)),
        (br#""\u{d800}""#, Literal::Str, Some(Error::InvalidEscape)),
    ] {
        one(bytes, Kind::Literal(form), error);
    }
    one(br"b'ab\q'", Kind::Literal(Literal::Byte), Some(Error::CharacterLength));
    for n in [255, 256] {
        let source = format!("r{f}\"\"{f}", f = "#".repeat(n));
        one(
            source.as_bytes(),
            Kind::Literal(Literal::RawStr),
            (n == 256).then_some(Error::TooManyHashes),
        );
    }
    stream(
        b"b'!\r\nfn",
        Edition::E2024,
        &[
            (b"b'!", Kind::Literal(Literal::Byte), Some(Error::UnterminatedLiteral)),
            (b"\r\n", Kind::Whitespace, None),
            (b"fn", Kind::Keyword, None),
        ],
    );
}

/// A deeply nested unfinished comment remains one token without recursive calls or rescanning from each opener.
#[test]
fn nested_comment_at_eof() {
    let source = format!("{}{}{}", " ".repeat(131_072), "/*".repeat(65_536), "*/".repeat(65_535));
    let mut tokens = lex(source.as_bytes(), Edition::E2024);
    assert_eq!(
        tokens.next(),
        Some(Token {
            range: 0..131_072,
            kind: Kind::Whitespace,
            error: None
        })
    );
    assert_eq!(
        tokens.next(),
        Some(Token {
            range: 131_072..source.len(),
            kind: Kind::BlockComment(Doc::None),
            error: Some(Error::UnterminatedComment)
        })
    );
    assert_eq!(tokens.next(), None);
    one(b"////", Kind::LineComment(Doc::None), None);
    one(b"/**/", Kind::BlockComment(Doc::None), None);
    one(b"/** open */", Kind::BlockComment(Doc::Outer), None);
    one(
        b"//!a\rb",
        Kind::LineComment(Doc::Inner),
        Some(Error::ForbiddenCharacter),
    );
}
