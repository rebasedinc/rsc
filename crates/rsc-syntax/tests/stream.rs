//! Direct parsing of classified leaves.

use rsc_syntax::{
    Base, Edition, Kind, Literal, NodeKind as N, ParseError, SyntaxNode,
    stream::{Fragment, InputToken, Invisible, Spacing, Span, TokenBuffer},
};

fn value(n: SyntaxNode<'_>) -> u32 {
    let children: Vec<_> = n.child_nodes().collect();
    match (n.kind(), children.as_slice()) {
        (N::File | N::Aggregate, [inner]) => value(*inner),
        (N::Binary, [a, op, b]) if op.text() == b"+" => value(*a) + value(*b),
        (N::Binary, [a, op, b]) if op.text() == b"*" => value(*a) * value(*b),
        (N::Literal, []) => std::str::from_utf8(n.text()).expect("number").parse().expect("integer"),
        _ => 0,
    }
}

/// A captured operand keeps its precedence. Treating all invisible groups alike changes one of these values.
#[test]
fn invisible_precedence() {
    let number = Kind::Literal(Literal::Integer(Base::Decimal));
    let span = Span {
        unit: 0,
        file: 4,
        range: 11..12,
        edition: Edition::E2021,
        context: 5,
    };
    for (origin, want) in [(Invisible::MetaVar(Fragment::Expr), 4), (Invisible::Procedural, 3)] {
        let token = |kind, text, invisible| InputToken {
            kind,
            text,
            spacing: Spacing::JointHidden,
            invisible,
            span: &span,
        };
        let stream = TokenBuffer::new(
            Edition::E2024,
            [
                token(Kind::Whitespace, "", Some((origin, true))),
                token(number, "1", None),
                token(Kind::Punct(b'+'), "+", None),
                token(number, "1", None),
                token(Kind::Whitespace, "", Some((origin, false))),
                token(Kind::Punct(b'*'), "*", None),
                token(number, "2", None),
            ],
        )
        .expect("balanced")
        .parsed(Fragment::Item);
        // A shared item parse must leave the original cursor and expression grammar intact.
        assert_eq!(stream.fragment(Fragment::Expr), Ok(7));
        assert_eq!(stream.range(4), Some(4..5));
        let tree = stream.expression();
        assert_eq!(tree.diagnostics(), &[]);
        assert_eq!(value(tree.root()), want);
        assert_eq!(stream.origin(4).expect("closer").invisible, Some((origin, false)));
        assert_eq!(stream.origin(1).expect("operand").span, span);
    }
}

/// A separated operator must not become a shift. A mismatched invisible closer must not escape its capture.
#[test]
fn spacing_and_ends() {
    let span = Span {
        unit: 0,
        file: 0,
        range: 3..4,
        edition: Edition::E2024,
        context: 0,
    };
    let token = |kind, text, spacing| InputToken {
        kind,
        text,
        spacing,
        invisible: None,
        span: &span,
    };
    let name = token(Kind::Ident, "x", Spacing::Alone);
    let mut op = token(Kind::Punct(b'>'), ">", Spacing::Joint);
    for (spacing, accepted) in [(Spacing::Joint, true), (Spacing::Alone, false)] {
        op.spacing = spacing;
        let stream =
            TokenBuffer::new(Edition::E2024, [name.clone(), op.clone(), op.clone(), name.clone()]).expect("tokens");
        let tree = stream.expression();
        assert_eq!(tree.diagnostics().is_empty(), accepted);
        if accepted {
            assert_eq!(tree.root().operators().next().expect("shift").text(), b">>");
        }
    }
    op.invisible = Some((Invisible::Procedural, false));
    assert_eq!(
        TokenBuffer::new(Edition::E2024, [op]).expect_err("stray closer"),
        ParseError::Delimiter
    );
}

/// Host macros consume literal values. Raw strings, escapes and continuations must yield different paths.
#[test]
fn string_tokens() {
    for (kind, text, want) in [
        (Literal::Str, r#""\x61\u{2f}b""#, Some("a/b")),
        (Literal::RawStr, "r#\"\\x61\"#", Some("\\x61")),
        (Literal::Str, "\"a\\\r\n  b\"", Some("ab")),
        (Literal::Str, r#""\x80""#, None),
        (Literal::Str, r#""a"suffix"#, None),
    ] {
        assert_eq!(kind.string_value(text).as_deref(), want);
    }
}

/// The text of one `concat!` operand. An integer becomes decimal and a float keeps its digits.
/// A copy of the spelling would keep the base, a separator or the suffix. The pin gives each expected text or rejects it.
#[test]
fn concat_values() {
    use rsc_syntax::Base::{Binary, Decimal, Hexadecimal, Octal};
    for (kind, text, want) in [
        (Literal::Str, r#""a\n""#, Some("a\n")),
        (Literal::RawStr, r#"r"a\n""#, Some(r"a\n")),
        (Literal::Char, r"'\0'", Some("\0")),
        (Literal::Char, r"'\''", Some("'")),
        (Literal::Char, r"'\u{e9}'", Some("é")),
        (Literal::Integer(Decimal), "1_000", Some("1000")),
        (Literal::Integer(Binary), "0b11", Some("3")),
        (Literal::Integer(Octal), "0o17", Some("15")),
        (Literal::Integer(Hexadecimal), "0xffu8", Some("255")),
        (Literal::Integer(Hexadecimal), "0x1f32", Some("7986")),
        (Literal::Integer(Decimal), "1f32", Some("1")),
        (
            Literal::Integer(Decimal),
            "340282366920938463463374607431768211456",
            None,
        ),
        (Literal::Integer(Decimal), "1foo", None),
        (Literal::Float, "1_0.2_5", Some("10.25")),
        (Literal::Float, "1.5f32", Some("1.5")),
        (Literal::Float, "1E-3", Some("1E-3")),
        (Literal::Float, "1.", Some("1.")),
        (Literal::Byte, "b'a'", None),
        (Literal::ByteStr, r#"b"a""#, None),
        (Literal::CStr, r#"c"a""#, None),
    ] {
        assert_eq!(kind.concat_value(text).as_deref(), want, "{text}");
    }
}

/// A strict capture must consume its own closing delimiters. A following empty visibility belongs to the next capture.
#[test]
fn invisible_fragment_extent() {
    let span = Span {
        unit: 0,
        file: 0,
        range: 8..9,
        edition: Edition::E2024,
        context: 1,
    };
    let marker = |kind, open| InputToken {
        kind: Kind::Whitespace,
        text: "",
        spacing: Spacing::Alone,
        invisible: Some((Invisible::MetaVar(kind), open)),
        span: &span,
    };
    let stream = TokenBuffer::new(
        Edition::E2024,
        [
            marker(Fragment::Path, true),
            marker(Fragment::Path, true),
            InputToken {
                kind: Kind::Ident,
                text: "T",
                spacing: Spacing::Alone,
                invisible: None,
                span: &span,
            },
            marker(Fragment::Path, false),
            marker(Fragment::Path, false),
            marker(Fragment::Vis, true),
            marker(Fragment::Vis, false),
        ],
    )
    .expect("balanced");
    assert_eq!(stream.fragment(Fragment::Path), Ok(5));
    assert_eq!(stream.fragment_at(Fragment::Ty, 1), Ok(3));
    assert_eq!(stream.fragment_at(Fragment::Path, 2), Ok(1));
}

/// Only invocation grammars can select code. A bare expression once bypassed the position check.
#[test]
fn cfg_select_position() {
    let span = Span {
        unit: 0,
        file: 0,
        range: 0..1,
        edition: Edition::E2024,
        context: 0,
    };
    let token = |kind, text| InputToken {
        kind,
        text,
        spacing: Spacing::Joint,
        span: &span,
        invisible: None,
    };
    let input = TokenBuffer::new(
        span.edition,
        [
            token(Kind::Punct(b'_'), "_"),
            token(Kind::Punct(b'='), "="),
            token(Kind::Punct(b'>'), ">"),
            token(Kind::Ident, "v"),
        ],
    )
    .expect("tokens");
    let err = input.cfg_select(Fragment::Literal).expect_err("invalid position");
    assert_eq!(err.reason, ParseError::Expected("cfg_select position"));
    assert_eq!(err.range, 0..0);
}
