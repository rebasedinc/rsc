//! Lossless grammar and typed views through the public parser.

use rsc_syntax::{Edition, Element, NodeKind, ParseDiagnostic, ParseError, parse};

/// A workspace rule sees casts on a variable named `reuse` and still recognizes a Unicode delegation target.
#[test]
fn contextual_delegation() {
    let source = "fn f(reuse: u8) { reuse as u16; reuse <= 3; reuse 日本::run; }".as_bytes();
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::RequiresFeature("fn_delegation"),
                range: 44..49,
            }]
        );
        assert_eq!(
            tree.root().operators().map(|n| n.text()).collect::<Vec<_>>(),
            [b"as".as_slice(), b"<="]
        );
    }
}

/// An editor marks the illegal qualifier on a struct and retains the next legal unsafe function.
#[test]
fn qualifier_belongs_to_its_item() {
    let source = b"unsafe struct S; unsafe fn next() {}";
    let tree = parse(source, Edition::E2024);
    assert_eq!(
        tree.diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::Expected("item permitting this qualifier"),
            range: 0..6,
        }]
    );
    let items: Vec<_> = tree
        .root()
        .descendants()
        .filter(|n| n.kind() == NodeKind::Item)
        .map(|n| n.text())
        .collect();
    assert_eq!(items, [b"unsafe struct S;".as_slice(), b"unsafe fn next() {}"]);
    let reordered = parse(b"unsafe pub fn f() {}", Edition::E2024);
    assert_eq!(reordered.diagnostics()[0].range, 7..10);
}

/// A delegated method with `final` reports both feature gates at their physical tokens.
#[test]
fn qualified_delegation() {
    let tree = parse(b"impl T for U { final reuse worker::run; }", Edition::E2024);
    assert_eq!(
        tree.diagnostics(),
        [
            ParseDiagnostic {
                reason: ParseError::RequiresFeature("final_associated_functions"),
                range: 15..20,
            },
            ParseDiagnostic {
                reason: ParseError::RequiresFeature("fn_delegation"),
                range: 21..26,
            },
        ]
    );
}

/// Precedence and condition spans give formatter edits the exact operands, literals, and operators they own.
#[test]
fn precedence_and_condition() {
    let source = b"fn f() { if a + 2 * b == c { m!([+]); } }";
    let tree = parse(source, Edition::E2024);
    assert_eq!(tree.diagnostics(), &[]);
    let root = tree.root();
    assert_eq!(
        root.conditions().map(|n| n.text()).collect::<Vec<_>>(),
        [b"a + 2 * b == c".as_slice()]
    );
    assert_eq!(
        root.operators().map(|n| n.text()).collect::<Vec<_>>(),
        [b"+".as_slice(), b"*", b"=="]
    );
    assert_eq!(root.literals().map(|n| n.text()).collect::<Vec<_>>(), [b"2".as_slice()]);
    let binary: Vec<_> = root
        .descendants()
        .filter(|n| n.kind() == NodeKind::Binary)
        .map(|n| n.text())
        .collect();
    assert_eq!(binary, [b"a + 2 * b == c".as_slice(), b"a + 2 * b", b"2 * b"]);
    let groups: Vec<_> = root
        .descendants()
        .filter(|n| n.kind() == NodeKind::TokenTree)
        .map(|n| n.text())
        .collect();
    assert_eq!(groups, [b"([+])".as_slice(), b"[+]"]);
}

/// An incomplete parameter list retains source, gives an error node, and keeps a physical diagnostic range.
#[test]
fn missing_parameter_type() {
    let source = b"fn f(x: ) {}";
    let tree = parse(source, Edition::E2024);
    let error = tree.diagnostics().first().expect("missing parameter type");
    assert_eq!(
        (error.reason, error.range.clone()),
        (ParseError::Expected("type"), 8..9)
    );
    assert!(tree.root().descendants().any(|n| n.kind() == NodeKind::Error));
    assert_eq!(tree.root().text(), source);
}

/// A hundred thousand nested delimiters give a bounded error tree that can be traversed and dropped.
#[test]
fn deeply_nested_parentheses() {
    let mut source = b"fn f(){".to_vec();
    source.extend(std::iter::repeat_n(b'(', 100_000));
    source.push(b'x');
    source.extend(std::iter::repeat_n(b')', 100_000));
    source.push(b'}');
    let tree = parse(&source, Edition::E2024);
    let reasons: Vec<_> = tree.diagnostics().iter().map(|e| e.reason).collect();
    assert_eq!(reasons, [ParseError::DepthLimit]);
    let mut offset = 0;
    for node in tree.root().descendants() {
        for child in node.children() {
            if let Element::Token(_, range) = child {
                offset += range.len();
            }
        }
    }
    assert_eq!(offset, source.len());
}

/// Tools can identify an unstable construct without losing its syntax or source spelling.
#[test]
fn required_nightly_feature() {
    let tree = parse(b"macro example() {}", Edition::E2024);
    assert_eq!(
        tree.diagnostics().iter().map(|d| d.reason).collect::<Vec<_>>(),
        [ParseError::RequiresFeature("decl_macro")]
    );
    assert_eq!(tree.root().text(), b"macro example() {}");
}

/// Editors can locate a bad token inside valid syntax, opaque macros, and trailing trivia.
#[test]
fn lexical_error_ownership() {
    let source = br#"fn f(){ let s = "\z"; m!("\q"); } /* open"#;
    let tree = parse(source, Edition::E2024);
    let damaged: Vec<_> = tree
        .root()
        .descendants()
        .filter(|n| n.kind() == NodeKind::Error)
        .map(|n| n.text())
        .collect();
    assert_eq!(damaged, [br#""\z""#.as_slice(), br#""\q""#, b"/* open"]);
}

/// An inherent impl can name the never type. Treating every bang as polarity loses its entire item.
/// A negative trait impl still needs its feature diagnostic and a target.
#[test]
fn never_type_and_negative_impls() {
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        for src in [b"impl ! {}".as_slice(), b"impl ! where T: X {}"] {
            let tree = parse(src, edition);
            assert_eq!(tree.diagnostics(), []);
            let ty = tree.root().descendants().find(|n| n.kind() == NodeKind::Type).unwrap();
            assert_eq!((ty.text(), ty.range()), (b"!".as_slice(), 5..6));
        }
        let negative = parse(b"impl !Trait for T {}", edition);
        assert_eq!(
            negative.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::RequiresFeature("negative_impls"),
                range: 5..6,
            }]
        );
        assert!(
            parse(b"impl !Trait {}", edition)
                .diagnostics()
                .iter()
                .any(ParseDiagnostic::rejects_parse)
        );
    }
}

/// Generated integer aliases nest a carry type and another named argument at every level.
/// Losing a sibling while unwinding the type chain silently changes the type of the alias.
#[test]
fn nested_types_keep_trailing_arguments() {
    let left = "T<".repeat(64);
    let right = ", B>".repeat(64);
    let src = format!("type Num = {left}U{right};");
    let tree = parse(src.as_bytes(), Edition::E2018);
    assert_eq!(tree.diagnostics(), []);
    let mut types = tree.root().descendants().filter(|n| n.kind() == NodeKind::Type);
    for i in 0..=64 {
        assert_eq!(types.next().unwrap().range(), 11 + i * 2..src.len() - 1 - i * 4);
    }
    for i in 0..64 {
        let at = 11 + 128 + 3 + 4 * i;
        assert_eq!(types.next().unwrap().range(), at..at + 1);
    }
    assert!(types.next().is_none());
}

/// A generated sum nests right operands. The parser must retain every operator and its grouping
/// instead of exhausting the grammar stack while entering the first operand of each group.
#[test]
fn grouped_right_operands_keep_their_operators() {
    let src = format!("fn f(){{{}x{}}}", "(x + ".repeat(42), ")".repeat(42));
    let tree = parse(src.as_bytes(), Edition::E2021);
    assert_eq!(tree.diagnostics(), []);
    let mut binary = tree.root().descendants().filter(|n| n.kind() == NodeKind::Binary);
    for i in 0..42 {
        assert_eq!(binary.next().unwrap().range(), 8 + 5 * i..src.len() - 2 - i);
    }
    assert!(binary.next().is_none());
}

/// A generated parser nests method calls with closure bodies. Missing a block changes the
/// enclosing scope of an attribute. A postfix after the block still belongs to the closure body.
#[test]
fn closure_arguments_keep_their_blocks() {
    let src = format!("fn f(){{{}s{}}}", "s.map(|s| {".repeat(35), "}.next())".repeat(35));
    let tree = parse(src.as_bytes(), Edition::E2018);
    assert_eq!(tree.diagnostics(), []);
    let mut blocks = tree
        .root()
        .descendants()
        .filter(|n| n.kind() == NodeKind::Block)
        .skip(1);
    for i in 0..35 {
        assert_eq!(blocks.next().unwrap().range(), 17 + i * 11..src.len() - 9 - i * 9);
    }
    assert!(blocks.next().is_none());
}

/// A box pattern must stop a clean lint result at the keyword. Recovery must retain the next item.
#[test]
fn rejected_box_pattern() {
    let source = b"fn f(box x: X) {} fn g() { let r#box = Box(x); }";
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("pattern"),
                range: 5..8,
            }]
        );
        assert_eq!(
            tree.root()
                .descendants()
                .filter(|n| n.kind() == NodeKind::Item)
                .last()
                .unwrap()
                .text(),
            b"fn g() { let r#box = Box(x); }"
        );
    }
}

/// An editor must highlight the malformed unit inside a token. Recovery must retain the whole token.
#[test]
fn lexical_spans_preserve_their_tokens() {
    use rsc_syntax::Error;
    for (source, defect, range, token) in [
        (b"/*a\xe2\x82*/ fn f() {}".as_slice(), Error::InvalidUtf8, 3..5, 0..7),
        (b"m!(\"a\xffb\");", Error::InvalidUtf8, 5..6, 3..8),
        (b"m!(###);", Error::ReservedHashes, 3..5, 3..6),
        (br####"m!(###"x"###);"####, Error::ReservedHashes, 3..12, 3..12),
        (br#"m!(c"a\0b");"#, Error::InteriorNul, 6..8, 3..10),
        (br#"m!("a\q");"#, Error::InvalidEscape, 6..7, 3..8),
        (br#"m!("\x80");"#, Error::InvalidEscape, 4..8, 3..9),
        (br#"m!("\x0z");"#, Error::InvalidEscape, 7..8, 3..9),
        (br#"m!(b"\u{61}");"#, Error::InvalidEscape, 5..11, 3..12),
        (br#"m!("\u{1234567}");"#, Error::InvalidEscape, 4..15, 3..16),
        ("m!(\"\\u{é}\");".as_bytes(), Error::InvalidEscape, 7..9, 3..11),
        ("m!(b\"µ\");".as_bytes(), Error::NonAsciiByte, 5..7, 3..8),
    ] {
        let tree = parse(source, Edition::E2024);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Lexical(defect),
                range
            }]
        );
        let damaged = tree.root().descendants().find(|n| n.kind() == NodeKind::Error).unwrap();
        assert_eq!(damaged.range(), token);
        assert_eq!(tree.root().text(), source);
    }
}

/// A call to the legacy try macro must identify the complete invocation, excluding the next operator.
/// Treating the arguments as expression syntax emits unrelated errors inside opaque macro input.
#[test]
fn legacy_try_call_keeps_its_arguments() {
    let source = b"fn f(){try!(foo!([x]))?;}";
    assert_eq!(parse(source, Edition::E2015).diagnostics(), []);
    for edition in [Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("expression"),
                range: 7..22
            }]
        );
        let args = tree
            .root()
            .descendants()
            .find(|n| n.kind() == NodeKind::TokenTree)
            .unwrap();
        assert_eq!(args.text(), b"(foo!([x]))");
        assert_eq!(parse(b"fn f(){r#try!(x); m!(try!(x));}", edition).diagnostics(), []);
    }
}

/// A reserved path segment cannot turn a qualified macro invocation into a clean lint check.
#[test]
fn reserved_try_in_a_path() {
    let source = b"fn f(){x::try!(a)}";
    assert_eq!(parse(source, Edition::E2015).diagnostics(), []);
    for edition in [Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("path segment"),
                range: 10..13
            }]
        );
        assert_eq!(parse(b"fn f(){x::r#try!(a)}", edition).diagnostics(), []);
    }
}

/// A call in item position starts at its name. Recovery must not diagnose every argument as another item.
#[test]
fn call_in_item_position() {
    let source = b"#[attr] foo(2); fn next() {}";
    let tree = parse(source, Edition::E2024);
    assert_eq!(
        tree.diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::Expected("item"),
            range: 8..11
        }]
    );
    assert!(
        tree.root()
            .child_nodes()
            .any(|n| n.kind() == NodeKind::Item && n.text() == b"fn next() {}")
    );
}

/// Before Rust 2024 the unsupported let operand can occur on either side of a conjunction.
/// Pointing at the next brace or operator sends the user to the wrong construct.
#[test]
fn let_chain_reports_the_operand() {
    for (source, range) in [
        (b"fn f(){ if let Some(x) = f() && b {} }".as_slice(), 11..28),
        (b"fn f(){ if a && let Some(x) = f() {} }", 16..33),
        (b"fn f(){ if a && let x = y && z {} }", 16..25),
    ] {
        for ed in [Edition::E2015, Edition::E2018, Edition::E2021] {
            let tree = parse(source, ed);
            assert_eq!(
                tree.diagnostics(),
                [ParseDiagnostic {
                    reason: ParseError::Expected("Rust 2024 let chain"),
                    range: range.clone()
                }]
            );
        }
        assert_eq!(parse(source, Edition::E2024).diagnostics(), []);
    }
}

/// In Rust 2015 an async function needs an edition diagnostic at its qualifier.
/// Treating the qualifier as a path splits one function into two items and misplaces the diagnostic.
#[test]
fn async_function_in_an_older_edition() {
    let src = b"#[test] async fn f() { work(); }";
    let tree = parse(src, Edition::E2015);
    assert_eq!(
        tree.diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::Expected("Rust 2018 or later for an async function"),
            range: 8..13,
        }]
    );
    assert_eq!(
        tree.root().child_nodes().map(|n| n.text()).collect::<Vec<_>>(),
        [src.as_slice()]
    );
    assert_eq!(parse(src, Edition::E2018).diagnostics(), []);
    assert_eq!(parse(b"fn async() { async!(); }", Edition::E2015).diagnostics(), []);
}

/// A missing macro semicolon belongs to the completed argument group. The next item must remain usable.
#[test]
fn macro_item_missing_semicolon() {
    let tree = parse(b"x!(foo) /* comment */ fn z() {}", Edition::E2021);
    assert_eq!(
        tree.diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::Expected(";"),
            range: 2..7
        }]
    );
    assert!(
        tree.root()
            .child_nodes()
            .any(|n| n.kind() == NodeKind::Item && n.text() == b"fn z() {}")
    );
    let incomplete = parse(b"x!(", Edition::E2021);
    assert_eq!(
        incomplete.diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::Delimiter,
            range: 3..3
        }]
    );
}

/// An unfinished item path can end before trailing trivia. Point to its last segment.
#[test]
fn unfinished_item_path() {
    let tree = parse(b"foo::bar   /* hello */", Edition::E2021);
    assert_eq!(
        tree.diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::Expected("item"),
            range: 5..8
        }]
    );
}

/// A mismatched macro delimiter identifies the unmatched opener. A truncated group points at the end.
/// The legacy macro diagnostic needs a complete call. Otherwise it obscures the broken argument group.
#[test]
fn damaged_macro_arguments() {
    for (source, range) in [
        (b"fn f(){try!(a}".as_slice(), 11..12),
        (b"fn f(){try!(a", 13..13),
        (b"fn f(){m!([}", 10..11),
    ] {
        let tree = parse(source, Edition::E2021);
        let first = tree.diagnostics().first().expect("delimiter error");
        assert_eq!((first.reason, first.range.clone()), (ParseError::Delimiter, range));
        assert_eq!(tree.root().text(), source);
    }
}

/// A broken literal can consume the closing delimiter. Highlight the lexical defect before recovery.
#[test]
fn damaged_token_in_unclosed_group() {
    let source = br#"fn f(){m!("\q"}"#;
    let tree = parse(source, Edition::E2021);
    assert_eq!(
        tree.diagnostics().first(),
        Some(&ParseDiagnostic {
            reason: ParseError::Lexical(rsc_syntax::Error::InvalidEscape),
            range: 12..13
        })
    );
}

/// A partial highlight leaves the rest of a rejected operator behind after an editor replaces it.
/// The range must stop before trivia. Punctuation inside generic arguments keeps its grammar meaning.
#[test]
fn unexpected_punctuation() {
    for (source, reason, range) in [
        (b"fn f() => i32 { 3 }".as_slice(), "{", 7..9),
        (b"fn f() <<= i32 {}", "{", 7..10),
        (b"fn foo::bar() {}", "(", 6..8),
        (b"fn f(){ let x = 0...3; }", "Rust expression operator", 17..20),
        (b"fn f() -/* gap */> i32 {}", "{", 7..8),
        (b"fn f() - > i32 {}", "{", 7..8),
    ] {
        let tree = parse(source, Edition::E2024);
        assert_eq!(
            tree.diagnostics().first(),
            Some(&ParseDiagnostic {
                reason: ParseError::Expected(reason),
                range,
            })
        );
    }
    let valid = b"fn f(){ let _: Vec<Vec<u8>>=vec![]; }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// A missing type belongs after the name or colon. Replacing the initializer token would corrupt the item.
#[test]
fn missing_item_type_preserves_the_initializer() {
    for (source, reason, at) in [
        ("const X /* why */ = 1; fn next() {}", "type annotation", 7),
        ("static mut É: // note\r\n = 1; fn next() {}", "type", 14),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected(reason),
                range: at..at
            }]
        );
        assert_eq!(tree.root().child_nodes().last().unwrap().text(), b"fn next() {}");
        assert!(
            tree.root()
                .descendants()
                .any(|n| n.kind() == NodeKind::Literal && n.text() == b"1")
        );
    }
}

/// A static cannot be an associated item. A local static inside a method remains legal.
/// The invalid item must exclude attributes and retain any visibility qualifier.
#[test]
fn static_in_an_associated_item_list() {
    for (source, range) in [
        ("trait A { static X: usize = 0; }", 10..30),
        ("impl S { #[doc = \"ok\"] pub static X: usize = 0; }", 23..47),
    ] {
        assert_eq!(
            parse(source.as_bytes(), Edition::E2024).diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("associated item"),
                range
            }]
        );
    }
    let valid = b"trait A { const X: usize; fn f() { static X: usize = 0; } }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// An insertion before trailing comments must preserve the next statement and the comment.
/// A continuation line can still belong to the same expression.
#[test]
fn missing_statement_semicolon() {
    for (source, reason, range) in [
        ("fn f(){ let x = 3 // note\r\n let y = 4; }", ";", 17..17),
        ("fn f(){ run() /* note\n */ finish(); }", "semicolon", 13..13),
        ("fn f(){ let x = 3\n}", ";", 17..17),
        ("const N: u8 = 3\nconst M: u8 = 4;", ";", 15..15),
        ("mod m { const X: u8 = 1\n}", ";", 23..23),
        ("const N: u8 = 3\n}", ";", 16..17),
        ("fn f(){ run() finish(); }", "semicolon", 14..20),
        ("fn f(){ run()\n, finish(); }", "semicolon", 14..15),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics().first(),
            Some(&ParseDiagnostic {
                reason: ParseError::Expected(reason),
                range
            })
        );
    }
    assert_eq!(parse(b"fn f(){ let x = 3\n + 1; }", Edition::E2024).diagnostics(), []);
}
