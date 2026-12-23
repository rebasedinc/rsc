//! The operand and placeholder rules of `format_args!`. Each row holds the verdict of the pinned compiler and,
//! in the argument order of its expansion, the names that the format string takes from its scope.

use rsc_syntax::{
    Edition, Element, Kind, NodeKind as N, ParseError,
    format::Options,
    lex,
    stream::{InputToken, Spacing, Span, TokenBuffer},
};

fn buffer(input: &str) -> (TokenBuffer, Vec<Span>) {
    let mut tokens = lex(input.as_bytes(), Edition::E2024).peekable();
    let mut leaves = Vec::new();
    while let Some(token) = tokens.next() {
        let next = tokens.peek().map(|t| t.kind);
        let spacing = match next {
            Some(Kind::Punct(_)) if matches!(token.kind, Kind::Punct(_)) => Spacing::Joint,
            _ => Spacing::Alone,
        };
        let span = Span {
            unit: 0,
            file: 0,
            range: token.range,
            context: 0,
            edition: Edition::E2024,
        };
        if token.kind != Kind::Whitespace {
            leaves.push((token.kind, spacing, span));
        }
    }
    let buffer = TokenBuffer::new(
        Edition::E2024,
        leaves.iter().map(|(kind, spacing, span)| InputToken {
            kind: *kind,
            text: input.get(span.range.clone()).expect("token"),
            spacing: *spacing,
            invisible: None,
            span,
        }),
    )
    .expect("tokens");
    (buffer, leaves.into_iter().map(|leaf| leaf.2).collect())
}

/// The captured names with their spelling in the literal, or the element that the input lacks.
fn captures(input: &str) -> Result<Vec<(String, &str)>, ParseError> {
    let (buffer, spans) = buffer(input);
    let args = buffer.format_args().map_err(|error| error.reason)?;
    let start = spans[args.template].range.start;
    Ok(args
        .captures
        .into_iter()
        .map(|(name, r)| (name, input.get(start + r.start..start + r.end).expect("name")))
        .collect())
}

/// An accepted string that the pin rejects gives facts about a program that does not exist. A refused string hides
/// each operand. The value, the precision and the width add their names in this order, once for each name.
#[test]
#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "each row is the input of a format call"
)]
fn accepted() {
    for (input, names) in [
        (r#""a""#, ""),
        (r#""a","#, ""),
        (r#""{{}} {}", x,"#, ""),
        (r#""{x}""#, "x"),
        (r#""{x}{y}{x}""#, "x y"),
        (r#""{x:w$.p$}""#, "x p w"),
        (r#""{:w$.p$} {p} {w}", x, p = y, w = y"#, ""),
        (r#""{a:b$} {b:a$}", a = x, b = y"#, ""),
        (r#""{} {x} {}", y, y"#, "x"),
        (r#""{a} {}", a = x"#, ""),
        (r#""{0}", _ = x"#, ""),
        (r#""{type} {self}", r#type = x, self = x"#, ""),
        (r#""{type}""#, "type"),
        (r#""{}", x == y"#, ""),
        (r#""{}", x = y == 1"#, ""),
        (r#""{:.*}", y, x"#, ""),
        (r#""{0:.*} {}", y, x"#, ""),
        (r#""{:1$}", x, y"#, ""),
        (r#""{x:0$}", y"#, "x"),
        (r#""{x:00$}", y"#, "x"),
        (r#""{x:0y$}""#, "x y"),
        (r#""{x:x$}""#, "x"),
        (r#""{x:xy$x}""#, "x xy"),
        (r#""{x:}""#, "x"),
        (r#""{x:5.}""#, "x"),
        (r#""{x:#x?}""#, "x"),
        (r#""{x:_<}""#, "x"),
        (r#""{x:}<}""#, "x"),
        (r#""{x:{<5}""#, "x"),
        (r#""{x:65535}""#, "x"),
        (r#""{x :5 }""#, "x"),
        (r#""{ }", x"#, ""),
        (r#""\u{7b}{}\u{7d}""#, ""),
        (r#""{x:\u{1F600}<5}""#, "x"),
        ("\"{x:\\\n   ?}\"", "x"),
        (r#"r"{x}""#, "x"),
    ] {
        let expected: Vec<_> = names.split_whitespace().map(|name| (name.to_owned(), name)).collect();
        assert_eq!(captures(input), Ok(expected), "{input}");
    }
    // An escape spells the name. The range must hold the escape.
    assert_eq!(captures(r#""\u{e9}{\x78}""#), Ok(vec![("x".to_owned(), r"\x78")]));
}

/// The pin rejects each of these inputs.
#[test]
#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "each row is the input of a format call"
)]
fn rejected() {
    for (input, expected) in [
        ("", "format string"),
        ("1", "format string"),
        (r#"b"x""#, "format string"),
        (r#"("{}"), x"#, "format string"),
        (r#""a" + "b""#, "format string"),
        (r#""a"suffix"#, "format string"),
        (r#""{}" x"#, "format argument comma"),
        (r#""{}",, x"#, "expression"),
        (r#""{}", y => x"#, "format argument comma"),
        (r#""{a} {}", a = x, y"#, "named argument"),
        (r#""{a}", a = x, a = y"#, "unique argument name"),
        (r#""{} {}", x"#, "format argument"),
        (r#""{1}", x"#, "format argument"),
        (r#""{:.*}", x"#, "format argument"),
        (r#""a", x"#, "use of each argument"),
        (r#""{x:1$}", y, x"#, "use of each argument"),
        (r#""{0:.*}", y, x"#, "use of each argument"),
        (r#""{a}", a = x, b = y"#, "use of each argument"),
        (r#""{_}", _ = x"#, "argument name"),
        (r#""{x:_}""#, "argument name"),
        (r#""{x:_$}""#, "argument name"),
        (r#""{r#type}", r#type = x"#, "}"),
        (r#""{x y}""#, "}"),
        (r#""{ x}""#, "}"),
        (r#""{x.y}""#, "}"),
        (r#""{-1}""#, "}"),
        (r#""{x:?#}""#, "}"),
        (r#""{x:?x}""#, "}"),
        (r#""{x:y $}""#, "}"),
        (r#""{x: 5}""#, "}"),
        (r#""{x:+-}""#, "}"),
        (r#""{:*}", y, x"#, "}"),
        (r#""{""#, "}"),
        (r#"r"{\x78}""#, "}"),
        (r#""}""#, "}}"),
        (r#""{{}""#, "}}"),
        (r#""{x:}}""#, "}}"),
        (r#""{x:d}""#, "format type"),
        (r#""{x:xx}""#, "}"),
        (r#""{x:e?}""#, "}"),
        (r#""{x:65536}""#, "16-bit number"),
        (r#""{x:.65536}""#, "16-bit number"),
        (r#""{65536}""#, "16-bit number"),
    ] {
        assert_eq!(captures(input), Err(ParseError::Expected(expected)), "{input}");
    }
}

/// A lint removes a written option or moves an argument into the string. The range holds the braces, and a width or a
/// precision from an argument is no written number.
#[test]
#[expect(clippy::literal_string_with_formatting_args, reason = "each row is a format string")]
fn options() {
    let plain = Options::default();
    let flags = Options { flags: true, ..plain };
    for (text, expected) in [
        ("{}", plain),
        ("{x:}", plain),
        (
            "{:5}",
            Options {
                width: Some(5),
                ..plain
            },
        ),
        (
            "{:05}",
            Options {
                width: Some(5),
                ..flags
            },
        ),
        (
            "{:.3}",
            Options {
                precision: Some(3),
                ..plain
            },
        ),
        (
            "{:#?}",
            Options {
                alternate: true,
                ..plain
            },
        ),
        ("{:+}", flags),
        ("{:x?}", flags),
        ("{:x}", plain),
        (
            "{:*>8.2}",
            Options {
                width: Some(8),
                precision: Some(2),
                ..flags
            },
        ),
        ("{:1$}", plain),
        ("{:.*}", plain),
        ("{:w$.p$}", plain),
    ] {
        let token = format!("\"a{text}b\"");
        let Some(Kind::Literal(literal)) = lex(token.as_bytes(), Edition::E2024).next().map(|t| t.kind) else {
            panic!("a string token");
        };
        let mut found = literal.placeholders(&token).expect("a string");
        let placeholder = found.next().expect("a placeholder").expect("a valid placeholder");
        assert_eq!(placeholder.options, expected, "{text}");
        assert_eq!(token.get(placeholder.range), Some(text));
        assert_eq!(found.next(), None, "{text}");
    }
}

/// A keyword can name an argument. As a token of the call itself, `if` would make the call an `if` expression.
/// Only an expansion can hold this form. The pin rejects it in source.
#[test]
fn expanded_call() {
    let call = r#"k#format_args("{if} {}", x == 1, if = y)"#;
    let (buffer, _) = buffer(call);
    let tree = buffer.expression();
    assert_eq!(tree.diagnostics(), []);
    let node = tree.root().child_nodes().next().expect("call");
    assert_eq!(node.kind(), N::Expression);
    let parts = node.children().filter_map(|part| match part {
        Element::Node(node) => Some(node.kind()),
        Element::Token(..) => None,
    });
    assert_eq!(parts.collect::<Vec<_>>(), [N::Literal, N::Binary, N::Field]);
    let source = rsc_syntax::parse_expression(call.as_bytes(), Edition::E2024);
    assert!(source.diagnostics().iter().any(|d| d.rejects_parse()));
}
