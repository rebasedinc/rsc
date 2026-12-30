//! Lossless grammar and typed views through the public parser.

use rsc_syntax::stream::Fragment;
use rsc_syntax::{Edition, Element, Kind, NodeKind, ParseDiagnostic, ParseError, SyntaxNode, SyntaxTree, parse};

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

/// Rust attaches a method after a bare range to its enclosing closure. Grouping the range changes the receiver.
#[test]
fn closure_owns_the_postfix_after_its_range_body() {
    let source = b"fn f() { || .. .probe(); || 1.. .probe(); || (..).probe(); || ..value.probe(); }";
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        assert_eq!(tree.diagnostics(), &[]);
        let members: Vec<_> = tree
            .root()
            .descendants()
            .filter(|n| n.kind() == NodeKind::Postfix && n.text().ends_with(b".probe"))
            .map(|n| n.text())
            .collect();
        assert_eq!(
            members,
            [
                b"|| .. .probe".as_slice(),
                b"|| 1.. .probe",
                b"(..).probe",
                b"value.probe"
            ]
        );
    }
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

/// A declaration needs braces around its body. An arm or a legacy definition can use other delimiters.
#[test]
fn declaration_delimiters() {
    for (source, error) in [
        ("macro m [ () => {} ]", Some(8..9)),
        ("macro m() (7)", Some(10..11)),
        ("macro m { [] => (7) }", None),
        ("macro_rules! m [ () => (7) ];", None),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        let first = tree.diagnostics().iter().find(|d| d.rejects_parse());
        assert_eq!(first.map(|d| d.range.clone()), error, "{source}");
        assert_eq!(tree.root().text(), source.as_bytes());
    }
}

/// A macro argument keeps the offsets of its file, so a finding in it needs no arithmetic. A later argument can contain
/// tokens that form no Rust expression.
#[test]
fn macro_expression_offsets_and_recovery() {
    let tree = parse(b"call!(|i| { a + i }); select!(|i| { let x = ; });", Edition::E2024);
    let mut groups = tree
        .root()
        .descendants()
        .filter(|n| n.kind() == NodeKind::TokenTree && n.text().starts_with(b"("));
    let expr = groups.next().expect("argument").parse_expression().expect("closure");
    assert_eq!(
        expr.root()
            .operators()
            .map(|op| (op.text(), op.range()))
            .collect::<Vec<_>>(),
        [(b"+".as_slice(), 14..15)]
    );
    assert!(groups.next().expect("non-Rust argument").parse_expression().is_none());
}

/// A rule reads the code in `println!(..)` or `vec![..]` as other code. Each argument is a node with the offsets of the
/// file, also in a nested call. A format string, the name of a named argument, other input and a macro that the caller
/// denies stay tokens. No token and no node outside a group changes.
#[test]
fn standard_macro_arguments_are_nodes() {
    let cases: [(&str, &[&[&str]]); 11] = [
        ("println!(\"{}\", a + 1, n = b)", &[&["a + 1", "b"]]),
        ("assert!(a == b, \"{}\", c,)", &[&["a == b", "c"]]),
        ("write!(w, \"{a}\")", &[&["w"]]),
        ("matches!(a, Some(_) | None if b)", &[&["a", "Some(_) | None", "b"]]),
        ("vec![a; 2]", &[&["a", "2"]]),
        (
            "vec![::std::format!(\"{}\", a), b]",
            &[&["::std::format!(\"{}\", a)", "b"], &["a"]],
        ),
        ("vec![#[cfg(x)] a]", &[&["#[cfg(x)]", "a"]]),
        ("panic!()", &[&[]]),
        ("other!(a)", &[&[]]),
        ("vec![a b]", &[&[]]),
        ("dbg!(a)", &[&[]]),
    ];
    for (call, expected) in cases {
        let source = format!("fn f() {{ g({call}, c + 1); }}");
        let closed = parse(source.as_bytes(), Edition::E2024);
        let open = parse(source.as_bytes(), Edition::E2024).open(|name| name != b"dbg", &[]);
        let group = |n: &SyntaxNode<'_>| n.kind() == NodeKind::TokenTree && !n.text().starts_with(b"(x");
        let mut found = Vec::new();
        for g in open.root().descendants().filter(group) {
            found.push(g.child_nodes().map(|n| n.text()).collect::<Vec<_>>());
            for n in g.descendants() {
                assert_eq!(n.text(), &source.as_bytes()[n.range()], "{call}");
            }
        }
        let expected: Vec<Vec<_>> = expected
            .iter()
            .map(|g| g.iter().map(|t| t.as_bytes()).collect())
            .collect();
        assert_eq!(found, expected, "{call}");
        assert!(open.root().tokens().eq(closed.root().tokens()), "{call}");
        let outside = |tree: &SyntaxTree<'_>| -> Vec<_> {
            let nodes = tree.root().descendants_pruned(|kind| kind == NodeKind::TokenTree);
            nodes.map(|n| (n.kind(), n.range())).collect()
        };
        assert_eq!(outside(&open), outside(&closed), "{call}");
    }
}

/// A formatter reads `m!(a + 1, &'a str; Some(_) | None)` one part at a time and selects the grammar of each part.
/// A part with an error leaves the cursor in front of it and no node behind. The tree starts behind the parenthesis.
#[test]
fn macro_input_reads_as_selected_fragments() {
    let source = b"m!(a + 1, &'a str; Some(_) | None);";
    let tree = parse(source, Edition::E2024);
    let group = first_group(&tree);
    let parts = group
        .parse_fragments(|input| {
            assert!(input.read(Fragment::Expr) && input.eat(","));
            assert!(!input.read(Fragment::Expr));
            assert_eq!(input.peek(), Some((Kind::Punct(b'&'), b"&".as_slice())));
            assert_eq!(input.following(), b"'a");
            assert!(input.read(Fragment::Ty) && input.eat(";") && input.read(Fragment::Pat));
            input.at_end().then_some(())
        })
        .expect("fragments");
    assert!(parts.diagnostics().is_empty());
    assert_eq!(parts.root().text(), b"a + 1, &'a str; Some(_) | None");
    let found: Vec<_> = parts.root().child_nodes().map(|n| (n.text(), n.range())).collect();
    assert_eq!(
        found,
        [
            (b"a + 1".as_slice(), 0..5),
            (b"&'a str", 7..14),
            (b"Some(_) | None", 16..30)
        ]
    );
}

/// Macro input with a token that no part reads gives no tree. A layout of the rest would lose this token.
#[test]
fn macro_input_needs_a_part_for_each_token() {
    let tree = parse(b"m!(a b);", Edition::E2024);
    let group = first_group(&tree);
    assert!(
        group
            .parse_fragments(|input| input.read(Fragment::Expr).then_some(()))
            .is_none()
    );
    assert!(group.parse_fragments(|_| None).is_none());
    let both = group.parse_fragments(|input| (input.read(Fragment::Expr) && input.read(Fragment::Expr)).then_some(()));
    assert_eq!(both.map(|tree| tree.root().child_nodes().count()), Some(2));
}

/// A macro can take `a -> b`. In a file, the parser reads the arrow as a wrong field access and reports it.
/// In macro input, the expression ends at the arrow. An expression can start with `_` or `const` in each edition.
#[test]
fn macro_expressions_stop_at_an_arrow() {
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = parse(b"m!(a.b -> _, const { 1 });", edition);
        let parts = first_group(&tree)
            .parse_fragments(|input| {
                assert!(input.read(Fragment::Expr) && input.eat("->"));
                assert!(input.read(Fragment::Expr) && input.eat(",") && input.read(Fragment::Expr));
                Some(())
            })
            .expect("fragments");
        let found: Vec<_> = parts.root().child_nodes().map(|n| n.text()).collect();
        assert_eq!(found, [b"a.b".as_slice(), b"_", b"const { 1 }"]);
    }
}

fn first_group<'t>(tree: &'t SyntaxTree<'_>) -> SyntaxNode<'t> {
    tree.root()
        .descendants()
        .find(|n| n.kind() == NodeKind::TokenTree)
        .expect("macro group")
}

/// A draft needs item-relative bytes and edges. A preceding item and a Unicode comment move both.
#[test]
fn item_file_offsets() {
    let source = "mod before {} /* λ */ fn f() { fn inner() {} m!(a); } fn after() {}";
    let tree = parse(source.as_bytes(), Edition::E2024);
    let item = tree.root().child_nodes().nth(1).expect("second item");
    let file = item.item_file().expect("top-level function");
    assert_eq!(file, parse(b"fn f() { fn inner() {} m!(a); }", Edition::E2024));
    let inner = item
        .descendants()
        .find(|n| n.text() == b"fn inner() {}")
        .expect("nested item");
    assert!(inner.item_file().is_none());
}

/// The items of a macro group keep their offsets in the file, so a reader can join them to the file.
/// A node of another tree gives no items.
#[test]
fn macro_items_keep_file_offsets() {
    let tree = parse(b"cfg_if! { if #[cfg(unix)] { pub fn f() {} mod m; } }", Edition::E2024);
    let branch = tree
        .root()
        .descendants()
        .find(|n| n.kind() == NodeKind::TokenTree && n.text().starts_with(b"{ pub"))
        .expect("branch");
    let items = tree.parse_items(branch).expect("items");
    assert!(items.diagnostics().is_empty());
    let found: Vec<_> = items
        .root()
        .child_nodes()
        .map(|n| (n.kind(), n.text(), n.range()))
        .collect();
    assert_eq!(
        found,
        [
            (NodeKind::Item, b"pub fn f() {}".as_slice(), 28..41),
            (NodeKind::Item, b"mod m;".as_slice(), 42..48)
        ]
    );
    assert!(parse(b"", Edition::E2024).parse_items(branch).is_none());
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
        (b"m!(0b10_2u8);", Error::InvalidBase, 8..9, 3..11),
        (b"m!(0o8);", Error::InvalidBase, 5..6, 3..6),
        (b"m!(0b1.0f32);", Error::InvalidBase, 3..8, 3..11),
        (b"m!('');", Error::CharacterLength, 4..4, 3..5),
        (br#"m!("x"_);"#, Error::UnderscoreSuffix, 6..7, 3..7),
        (b"---.toml\n---", Error::InvalidFrontmatter, 3..8, 0..12),
        (b"  ---\n---", Error::InvalidFrontmatter, 0..5, 2..9),
        (b"---\n ---", Error::InvalidFrontmatter, 4..8, 0..8),
        (b"---\n---xx", Error::InvalidFrontmatter, 4..9, 0..9),
        (b"---\nx\ry\n---", Error::ForbiddenCharacter, 5..6, 0..11),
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
        let error = ParseDiagnostic {
            reason: ParseError::Lexical(defect),
            range,
        };
        if source[token.clone()].starts_with(b"---") {
            let feature = ParseDiagnostic {
                reason: ParseError::RequiresFeature("frontmatter"),
                range: token.clone(),
            };
            let mut expected = [feature, error];
            expected.sort_by_key(|d| d.range.start);
            assert_eq!(tree.diagnostics(), expected, "{source:?}");
        } else {
            assert_eq!(tree.diagnostics(), [error]);
        }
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
/// A continuation line can still belong to the same expression. A postfix behind a range without an end cannot, because
/// an operator is no receiver. rustc reports "expected one of `;` or `}`" at the same byte.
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
        ("fn f(){ a = .. .run(); }", "semicolon", 15..16),
        ("fn f(){ a + 1.. .run(); }", "semicolon", 16..17),
        ("fn f(){ &..?; }", "semicolon", 11..12),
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

/// The last complete outer attribute needs an owner. Its range excludes comments and the next delimiter.
#[test]
fn dangling_attribute_ranges() {
    for (source, reason, range) in [
        ("#[first] /* gap */ #[last] // note", "item after attribute", 19..26),
        ("mod m { /// hi\r\n}", "item after attribute", 8..14),
        ("fn f(){ #[a]; run(); }", "statement after attribute", 8..12),
        ("fn f<#[a] #[b]>() {}", "generic parameter after attribute", 5..9),
        ("fn f() where #[a] #[b] {}", "where predicate after attribute", 18..22),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        let mut errors = tree.diagnostics().iter().filter(|d| d.rejects_parse());
        assert_eq!(
            errors.next(),
            Some(&ParseDiagnostic {
                reason: ParseError::Expected(reason),
                range
            }),
            "{source}"
        );
        assert_eq!(errors.next(), None);
    }
}

/// A misplaced inner attribute covers the written payload. A damaged payload must keep its own error.
#[test]
fn misplaced_inner_attribute() {
    let tree = parse(b"fn f(){} #![allow(unused)] fn g(){}", Edition::E2024);
    assert_eq!(
        tree.diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::Expected("outer attribute"),
            range: 9..26
        }]
    );
    assert_eq!(
        tree.root().child_nodes().last().unwrap().text(),
        b"#![allow(unused)] fn g(){}"
    );
    let damaged = parse(b"fn f(){} #![]", Edition::E2024);
    assert_eq!(damaged.diagnostics()[0].range, 12..13);
}

/// A doc comment can annotate a where predicate. Treating it as a type rejects a valid declaration.
#[test]
fn documented_where_predicate() {
    let source = b"fn f<T>() where /// note\n T: Copy {}";
    let tree = parse(source, Edition::E2024);
    assert_eq!(
        tree.diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::RequiresFeature("where_clause_attrs"),
            range: 16..24
        }]
    );
    assert!(
        tree.root()
            .descendants()
            .any(|n| n.kind() == NodeKind::Attribute && n.text() == b"/// note")
    );
}

/// An invalid escape inside a dangling attribute must remain the first error in source order.
#[test]
fn dangling_attribute_with_damaged_literal() {
    let tree = parse(br#"fn f(){} #[foo = "bad\q"];"#, Edition::E2024);
    assert_eq!(
        tree.diagnostics()[0],
        ParseDiagnostic {
            reason: ParseError::Lexical(rsc_syntax::Error::InvalidEscape),
            range: 22..23
        }
    );
}

/// Rejected attributes before a type or a nested import must not hide the next item.
#[test]
fn attributes_before_types_and_imports() {
    for (source, reason, range) in [
        ("type T = #[a] #[b] u8; fn next() {}", "type", 9..18),
        ("use m::{#[cfg(test)] T, U}; fn next() {}", "import path", 8..20),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected(reason),
                range
            }]
        );
        assert_eq!(tree.root().child_nodes().last().unwrap().text(), b"fn next() {}");
    }
}

/// A nested declaration in the wrong item list must not produce a clean lint check.
/// Report the header without consuming an attribute or the next valid method.
#[test]
fn unsupported_members_retain_the_next_item() {
    for (source, reason, range) in [
        (
            "impl T { #[a] pub struct S { n:u8 } fn f(){} }",
            "associated item",
            14..26,
        ),
        ("trait T { mod m {} fn f(){} }", "associated item", 10..15),
        ("impl T { extern { fn g(); } fn f(){} }", "associated item", 9..15),
        ("impl T { use x::y; fn f(){} }", "associated item", 9..18),
        ("extern \"C\" { enum E { A } fn f(); }", "foreign item", 13..19),
        ("extern \"C\" { const X: u8; fn f(); }", "foreign static", 19..20),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected(reason),
                range
            }],
            "{source}"
        );
        assert!(
            tree.root()
                .descendants()
                .any(|n| n.kind() == NodeKind::Item && n.text().starts_with(b"fn f("))
        );
    }
    let valid = b"impl T { m!(struct S;); extern \"C\" fn f(){ struct S; } }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// A statement can start with a contextual identifier. Treating it as an item modifier hides a missing separator.
#[test]
fn contextual_names_before_block_items() {
    for (source, range) in [
        ("fn f(){ default fn g() {} }", 16..18),
        ("fn f(){ safe fn g() {} }", 13..15),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("semicolon"),
                range
            }]
        );
    }
    let valid = b"fn f(){ let default = 1; let safe = 2; default + safe; }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// A missing brace can move later top-level items into an incomplete body.
/// An edit that closes the body must then identify each unsupported member.
#[test]
fn incomplete_item_list_does_not_claim_later_declarations() {
    let incomplete = b"trait T { fn f(); mod m {} struct S;";
    let closed = b"trait T { fn f(); mod m {} struct S; }";
    let before = rsc_syntax::ParseRevision::new(incomplete, Edition::E2024);
    assert_eq!(
        before.tree().diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::Expected("}"),
            range: 36..36
        }]
    );
    let after = before.update(closed);
    assert_eq!(
        after.tree().diagnostics(),
        [
            ParseDiagnostic {
                reason: ParseError::Expected("associated item"),
                range: 18..23
            },
            ParseDiagnostic {
                reason: ParseError::Expected("associated item"),
                range: 27..36
            },
        ]
    );
    assert_eq!(after.update(incomplete).tree(), before.tree());
}

/// A local reparse can retain both boundary tokens when a valid associated type becomes a struct.
/// The edit must still check the declaration against its enclosing implementation.
#[test]
fn edited_member_preserves_scope() {
    let valid = b"impl T { pub type A = u8; }";
    let before = rsc_syntax::ParseRevision::new(valid, Edition::E2024);
    let after = before.update(b"impl T { pub struct A; }");
    assert_eq!(
        after.tree().diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::Expected("associated item"),
            range: 9..22
        }]
    );
    assert_eq!(after.update(valid).tree(), before.tree());
}

/// An incomplete visibility must leave the closing brace or the next declaration for its owner.
/// Consuming the brace moves later items into the wrong scope.
#[test]
fn visibility_without_an_item() {
    for (source, range) in [
        ("impl X { pub /* gap */ } fn next() {}", 9..12),
        ("fn f(){ pub(crate) } fn next() {}", 8..18),
        ("pub m!(); fn next() {}", 0..3),
        ("pub (local) fn next() {}", 5..10),
        ("pub(crate) () fn next() {}", 0..10),
        ("pub pub fn next() {}", 4..7),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("item declaration"),
                range
            }],
            "{source}"
        );
        assert!(
            tree.root()
                .child_nodes()
                .last()
                .unwrap()
                .text()
                .ends_with(b"fn next() {}")
        );
    }
}

/// A missing item keyword can put the name inside the error span.
/// A restricted visibility and a block statement each have a different recovery boundary.
#[test]
fn missing_keyword_after_visibility() {
    for (source, range) in [
        ("pub foo() {}", 0..7),
        ("pub r#type { n: u8 }", 0..10),
        ("pub foo<'a>() {}", 0..7),
        ("pub(crate) foo() {}", 11..14),
        ("fn f(){ pub(crate) foo() {} }", 8..18),
        ("pub cnst fn f(){}", 0..3),
        ("pub(crate) cnst fn f(){}", 16..18),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics()[0],
            ParseDiagnostic {
                reason: ParseError::Expected("item declaration"),
                range
            },
            "{source}"
        );
    }
}

/// A final doc comment in a record or enum needs a field or variant.
/// Point to the comment itself. An ordinary attribute still expects a name at the brace.
#[test]
fn documentation_without_a_field_or_variant() {
    for (source, range) in [
        ("struct S { /// note\r\n } fn next() {}", 11..19),
        ("enum E { #[a] /** note */ } fn next() {}", 14..25),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("identifier"),
                range
            }],
            "{source}"
        );
        assert_eq!(tree.root().child_nodes().last().unwrap().text(), b"fn next() {}");
    }
    let ordinary = parse(b"enum E { #[a] }", Edition::E2024);
    assert_eq!(ordinary.diagnostics()[0].range, 14..15);
}

/// A partial operator range can leave punctuation in the source after an edit.
/// Valid subtraction with a negative operand must still parse after undo.
#[test]
fn expression_operator_boundaries() {
    for (source, range) in [
        ("fn f(){ ++i; }", 8..10),
        ("fn f(){ i++; }", 9..11),
        ("fn f(){ x + ++i; }", 12..14),
        ("fn f(){ a->b(); }", 9..11),
        ("fn f(){ a === b; }", 10..13),
        ("fn f(){ a !== b; }", 10..13),
        ("fn f(){ a - >b; }", 12..13),
        ("fn f(){ a == = b; }", 13..14),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, range, "{source}");
    }
    let valid = b"fn f(){ i--x; --i; i - -x; a == b; a != b; m!(++i); }";
    let start = rsc_syntax::ParseRevision::new(valid, Edition::E2024);
    assert_eq!(start.tree().diagnostics(), []);
    let edit = start.update(b"fn f(){ i--; --i; i - -x; a == b; a != b; m!(++i); }");
    assert_eq!(
        edit.tree().diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::Expected("Rust expression operator"),
            range: 9..11
        }]
    );
    assert_eq!(edit.update(valid).tree(), start.tree());
}

/// An initializer consumes one equals sign. A comparison in its place needs both bytes.
#[test]
fn expression_initializer_boundaries() {
    for (source, range) in [
        ("fn f(){ let a == x; }", 14..16),
        ("fn f(){ if let Some(t) == x {} }", 23..25),
        ("enum E { A == x, B }", 11..13),
        ("const X:i32 => x;", 12..14),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("="),
                range
            }],
            "{source}"
        );
    }
    assert_eq!(
        parse(b"fn f(){ let a = x == y; if let Some(t) = z {} }", Edition::E2024).diagnostics(),
        []
    );
}

/// A missing integer part needs the decimal literal. A malformed struct update needs the whole operator.
/// Tuple indexing and a valid struct update must keep their original meaning.
#[test]
fn expression_decimal_and_update() {
    for (source, range) in [
        ("fn f(){ .3; }", 8..10),
        ("fn f(){ .3_f32; }", 8..14),
        ("fn f(){ . 3; }", 8..9),
        ("fn f(){ .3usize; }", 8..9),
        ("fn f(){ S{...v}; }", 10..13),
        ("fn f(){ S{....v}; }", 10..13),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, range, "{source}");
    }
    assert_eq!(
        parse(b"fn f(){ S{ n: x.0, ..v }; m!(.3); }", Edition::E2024).diagnostics(),
        []
    );
}

/// A tuple index can hold the dot of the next member, as in `x.0. await`. A method with type arguments, a field,
/// a second index and `await` can follow it, and rustc accepts all of them.
#[test]
fn tuple_index_with_the_dot_of_the_next_member() {
    for edition in [Edition::E2018, Edition::E2021, Edition::E2024] {
        for (body, member) in [
            ("x.0. await", "x.0. await"),
            ("x.0. iter::<u8>()", "x.0. iter::<u8>"),
            ("x.0. len", "x.0. len"),
            ("x.0. 1. 2", "x.0. 1. 2"),
            ("x.0. 1. 2. len()", "x.0. 1. 2. len"),
        ] {
            let source = format!("async fn f() {{ {body} }}");
            let tree = parse(source.as_bytes(), edition);
            assert_eq!(tree.diagnostics(), [], "{body}");
            assert!(
                tree.root()
                    .descendants()
                    .any(|n| n.kind() == NodeKind::Postfix && n.text() == member.as_bytes()),
                "{body}"
            );
        }
    }
}

/// An `async` or `gen` block is a value. It does not end a statement or a match arm as `{}` and `unsafe {}` do.
#[test]
fn async_block_does_not_end_a_statement() {
    for body in ["async {} * 2;", "match x { 1 => async {} == y, _ => z }"] {
        let source = format!("fn f() {{ {body} }}");
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics(), [], "{body}");
        let binary = tree
            .root()
            .descendants()
            .filter(|n| n.kind() == NodeKind::Binary)
            .count();
        assert_eq!(binary, 1, "{body}");
    }
    for body in ["async {} g();", "match x { 1 => async {} _ => z }"] {
        let source = format!("fn f() {{ {body} }}");
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert!(tree.diagnostics().iter().any(ParseDiagnostic::rejects_parse), "{body}");
    }
    assert_eq!(parse(b"fn f() { unsafe {} g(); }", Edition::E2024).diagnostics(), []);
}

/// A block behind `&`, `-`, `!` or `*` still ends a statement or an arm, so no call or index can follow it. The formatter
/// put such a closure body in braces, and rustc rejected its result. Behind `let`, the same text is one expression.
#[test]
fn the_block_of_a_prefix_operand_ends_a_statement() {
    for operand in [
        "&unsafe { a }[0]",
        "-{ a }(0)",
        "!match a { _ => b }[0]",
        "&&if a { b } else { c }(0)",
    ] {
        for (source, valid) in [
            (format!("fn f() {{ {operand} }}"), false),
            (format!("fn f() {{ match a {{ _ => {operand}, }} }}"), false),
            (format!("fn f() {{ let a = {operand}; }}"), true),
            (format!("fn f() {{ || {operand} }}"), true),
        ] {
            let tree = parse(source.as_bytes(), Edition::E2024);
            assert_eq!(tree.diagnostics().is_empty(), valid, "{source}");
        }
    }
    for source in [
        "&unsafe { a }.b[0]",
        "&unsafe { a }?[0]",
        "&{ a } as u8",
        "&async { a }(0)",
        "&m! { a }[0]",
    ] {
        let source = format!("fn f() {{ {source} }}");
        assert!(
            parse(source.as_bytes(), Edition::E2024).diagnostics().is_empty(),
            "{source}"
        );
    }
}

/// An invalid loop alternative includes the entire branch. A valid if alternative must stay outside it.
#[test]
fn expression_loop_alternatives() {
    for source in ["loop {}", "while true {}", "for x in y {}", "'outer: loop {}"] {
        let input = format!("fn f(){{ {source} else {{ foo() }} bar(); }}");
        let tree = parse(input.as_bytes(), Edition::E2024);
        let start = 9 + source.len();
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("loop without else"),
                range: start..start + 14
            }],
            "{source}"
        );
        assert!(
            tree.root()
                .descendants()
                .any(|n| n.kind() == NodeKind::Statement && n.text() == b"bar();")
        );
    }
    let valid = b"fn f(){ if true { loop { break; } } else {} }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// Diagnostics for obsolete or reversed syntax need the full phrase without its surrounding block.
/// A macro named await remains valid in the 2015 edition.
#[test]
fn expression_keyword_recovery() {
    for (source, range) in [
        ("fn f(){ mut let a = x; }", 8..15),
        ("fn f(){ do catch {} }", 8..16),
        ("fn f(){ await foo(); }", 8..19),
        ("fn f(){ await {}(); }", 8..16),
        ("fn f(){ await!(x)?; }", 8..17),
        ("fn f(){ await!(); }", 15..16),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, range, "{source}");
    }
    assert_eq!(parse(b"fn f(){ await!(x); }", Edition::E2015).diagnostics(), []);
    assert_eq!(
        parse(b"fn f(){ x.await?; r#await!(x); }", Edition::E2024).diagnostics(),
        []
    );
}

/// A lifetime can start a label or appear in an invalid borrow. A character literal is a separate token.
/// Point to the missing separator or the completed operand, preserving valid labels and literals.
#[test]
fn expression_label_and_borrow_ranges() {
    for (source, range) in [
        ("fn f(){ let x = 'β; }", 19..20),
        ("fn f(){ 'a while false {} }", 8..25),
        ("fn f(){ &'a [1,2]; }", 8..17),
        ("fn f(){ &'a mut x + y; }", 8..17),
        ("fn f(){ &'a; }", 11..12),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, range, "{source}");
    }
    let valid = b"fn f(){ &'a: loop { break 'a; }; let c = &'a'; }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// Extra closing angles before a path separator are not a valid comparison with an absolute path.
/// The shift after a nested generic type must still use two tokens.
#[test]
fn expression_generic_boundaries() {
    for (source, range) in [
        ("fn f(){ f<'a,>(); }", 9..10),
        ("fn f(){ S<'_> {}; }", 9..10),
        ("fn f(){ f::<T>>::new(); }", 14..15),
        ("fn f(){ f::<T>>>>>::new(); }", 14..18),
        ("fn f(){ f::<T>>>x; }", 15..16),
        ("fn f(){ f::<T>>>=x; }", 15..17),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, range, "{source}");
    }
    let valid = b"fn f(){ f::<'a>(); f::<T>>x; f::<T> >> x; f::<Vec<T>>>>x; a > ::x; }";
    let tree = parse(valid, Edition::E2024);
    assert_eq!(tree.diagnostics(), []);
    assert_eq!(
        tree.root()
            .descendants()
            .filter(|n| n.kind() == NodeKind::Operator && n.text() == b">>")
            .count(),
        2
    );
}

/// A mismatched closer can follow several invalid operands. Keep the grammar errors in source order.
/// The unmatched opener can belong to a later call. Punctuation in comments and strings is inert.
#[test]
fn expression_unmatched_delimiter() {
    for (source, range) in [
        ("fn f(){ foo(;foo(; }", 16..17),
        ("fn f(){ foo(bar(; }", 15..16),
        ("fn f(){ [[[1, {, (, [,; }", 20..21),
        ("fn f(){ foo(x[0); }", 13..14),
        ("fn f(){ [x} }", 8..9),
        ("fn f(){ x(], foo([); }", 9..10),
        ("fn f(){ {x] } }", 14..15),
        ("fn f(){ foo(; ", 14..14),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert!(
            tree.diagnostics().contains(&ParseDiagnostic {
                reason: ParseError::Delimiter,
                range
            }),
            "{source}"
        );
        assert!(tree.diagnostics().is_sorted_by_key(|d| d.range.start));
    }
    let tree = parse(br#"fn f(){ foo(/* [ */ "}", ,); }"#, Edition::E2024);
    assert_eq!(tree.diagnostics()[0].range, 25..26);
    assert!(!tree.diagnostics().iter().any(|d| d.reason == ParseError::Delimiter));
}

/// A negative range can start after whitespace or a comment. A decrement heuristic must not reject it.
#[test]
fn expression_negative_range() {
    let source = b"fn f(){ x-- ..y; x-- /*gap*/ ..=y; x--..y; }";
    let tree = parse(source, Edition::E2024);
    assert_eq!(tree.diagnostics(), []);
    assert_eq!(
        tree.root()
            .descendants()
            .filter(|n| n.kind() == NodeKind::Range)
            .map(|n| n.text())
            .collect::<Vec<_>>(),
        [b"..y".as_slice(), b"..=y", b"..y"]
    );
}

/// A let-else initializer can require parentheses around a boolean expression or a block.
/// Reporting the else keyword hides the operand that needs the change.
#[test]
fn expression_let_else_boundaries() {
    for (source, range) in [
        ("fn f(){ let x = { a } /* gap */ else {}; }", 20..21),
        ("fn f(){ let x = x && y else {}; }", 16..22),
        ("fn f(){ let x = match v {} else {}; }", 25..26),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("parenthesized let-else initializer"),
                range
            }],
            "{source}"
        );
    }
    assert_eq!(
        parse(b"fn f(){ let x = (x && y) else {}; }", Edition::E2024).diagnostics(),
        []
    );
}

/// Function traits and pointers accept anonymous and variadic arguments at parse time.
/// Treating the placeholder as a type or the ellipsis as two dots breaks a valid list.
#[test]
fn paren_type_parameters() {
    let source = b"fn f(x: impl Fn(_: T), y: impl Fn(...)) {} type F = fn(arg: ...);";
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        assert_eq!(
            tree.diagnostics(),
            [
                ParseDiagnostic {
                    reason: ParseError::RequiresFeature("extended_fn_trait_syntax"),
                    range: 16..17
                },
                ParseDiagnostic {
                    reason: ParseError::RequiresFeature("extended_fn_trait_syntax"),
                    range: 34..35
                },
            ]
        );
    }
}

/// A method of a Rust 2015 trait takes a type without a name. As in rustc, only a word with a colon behind it is a name.
/// A pattern in place of the type rejects a reference to a type with arguments, a lifetime or a raw pointer.
#[test]
fn unnamed_trait_parameters() {
    let valid = b"trait T { fn f(&self, &A<B>, &'static C, &[D<E>], *const u8, (F<G>, u8), fn(u8), x: H, &&y: I); }";
    assert_eq!(parse(valid, Edition::E2015).diagnostics(), []);
    for (source, range) in [
        ("trait T { fn f((a, b): (u8, u8)); }", 15..21),
        ("trait T { fn f(ref x: u8); }", 15..20),
        ("trait T { fn f(&mut x: &mut u8); }", 15..21),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2015);
        assert_eq!(
            tree.diagnostics().iter().map(|d| d.range.clone()).collect::<Vec<_>>(),
            [range],
            "{source}"
        );
    }
}

/// An invalid parameter default includes its expression. An ellipsis before a colon cannot name a parameter.
/// An invalid pattern in a function trait must leave the next declared item available.
#[test]
fn paren_invalid_parameters() {
    for (source, range) in [
        ("fn foo(x: i32 = 1) {}", 14..17),
        ("fn f(...: u8) {}", 5..8),
        ("fn f(_: impl Fn(1..3: bool)) {}", 16..20),
        ("type F = fn((x, y): T);", 12..18),
        ("type F = fn(x: u8 = f(1));", 18..24),
    ] {
        let input = format!("{source} fn after() {{}}");
        let tree = parse(input.as_bytes(), Edition::E2024);
        let errors = tree
            .diagnostics()
            .iter()
            .filter(|d| d.rejects_parse())
            .map(|d| d.range.clone())
            .collect::<Vec<_>>();
        assert_eq!(errors, [range], "{source}");
        assert_eq!(tree.root().child_nodes().last().unwrap().text(), b"fn after() {}");
    }
}

/// A bound on a generic parameter reports the first invalid type token.
/// Using the recovery for an impl trait here highlights the entire pattern.
#[test]
fn paren_generic_bound() {
    let original = b"fn f<F: Fn(T)>() {}";
    let rev = rsc_syntax::ParseRevision::new(original, Edition::E2024);
    let edit = rev.update(b"fn f<F: Fn(1..3: T)>() {}");
    assert_eq!(edit.tree().diagnostics()[0].range, 11..12);
    assert_eq!(edit.update(original).tree(), rev.tree());
}

/// Expressions and type annotations cannot replace tuple patterns.
/// A one-token error at the bracket, dot or colon can leave a broken edit.
#[test]
fn paren_tuple_patterns() {
    for (source, range) in [
        ("fn f(){ let (a: bool,) = v; }", 14..20),
        ("fn f(){ let Test(&desc[..]) = v; }", 17..26),
        ("fn f(){ let Foo(\"hi\".to_owned()) = v; }", 16..31),
        ("fn f(){ let (&a..=b,) = v; }", 14..19),
        ("fn f(){ let (&..b,) = v; }", 14..17),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics().iter().map(|e| e.range.clone()).collect::<Vec<_>>(),
            [range],
            "{source}"
        );
    }
    let valid = b"fn f(){ let (&(a..=b), &x @ 1..=2) = v; }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// Extra parentheses around a loop head differ from a tuple pattern.
/// A guard belongs to the pattern and cannot hide the following iterator.
#[test]
fn paren_for_head() {
    for input in ["fn f(){ for (x in xs) {} }", "fn f(){ for ((x,y) in foo(a,b)) {} }"] {
        let tree = parse(input.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("for loop without enclosing parentheses"),
                range: 12..13
            }],
            "{input}"
        );
    }
    let valid = b"fn f(){ for (x,y) in xs {} for (m!(a in b)) in xs {} }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
    let guarded = b"fn f(){ for x if x > 1 in xs {} }";
    assert_eq!(
        parse(guarded, Edition::E2024).diagnostics(),
        [ParseDiagnostic {
            reason: ParseError::RequiresFeature("guard_patterns"),
            range: 14..16
        }]
    );
}

/// A visibility path needs the in keyword. A parenthesized path in a tuple field can be its type.
/// Misreading the type as a restriction rejects a valid public field.
#[test]
fn paren_restriction_path() {
    for input in [
        "pub(crate::foo) fn f() {}",
        "pub impl(crate::foo) trait T {}",
        "struct S { mut(crate::foo) x:u8 }",
    ] {
        let tree = parse(input.as_bytes(), Edition::E2024);
        let pos = input.find("crate").unwrap();
        let mut rejected = tree.diagnostics().iter().filter(|e| e.rejects_parse());
        assert_eq!(rejected.next().unwrap().range, pos..pos + 10, "{input}");
        assert_eq!(rejected.next(), None, "{input}");
    }
    let valid = b"pub(in crate::foo) struct S(pub(crate::Foo),pub(crate) T);";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// A malformed bound can end at the next parameter. Report the offending type, modifier or separator first.
/// Rust 2015 still permits async as a single identifier.
#[test]
fn paren_trait_bound() {
    for (input, range) in [
        ("fn f(_: impl &Trait) {}", 13..19),
        ("fn f(_: impl 'a Sized) {}", 13..15),
        ("fn f(_: &dyn (T + Send)) {}", 13..14),
        ("fn f(_: impl async Fn()) {}", 13..18),
    ] {
        let tree = parse(input.as_bytes(), Edition::E2015);
        assert_eq!(
            tree.diagnostics().iter().find(|d| d.rejects_parse()).unwrap().range,
            range,
            "{input}"
        );
    }
    let valid = b"fn f(_: impl async, y: impl async::Trait) {}";
    assert_eq!(parse(valid, Edition::E2015).diagnostics(), []);
    let missing = parse(b"fn f(_: impl async) {}", Edition::E2024);
    assert_eq!(
        missing.diagnostics().iter().find(|d| d.rejects_parse()).unwrap().range,
        18..19
    );
}

/// A path followed by a complete field list needs braces. A partial list still points to the colon.
/// A broad range on a method or an unrelated argument could suggest an invalid edit.
#[test]
fn paren_call_fields() {
    for (call, expected) in [
        ("F(x: 1)", "F(x: 1)"),
        ("A::B(x, y: z)", "A::B(x, y: z)"),
        ("F(x: 1, ..base)", "F(x: 1, ..base)"),
        ("F(_: b:,)", "_"),
        ("F(x:)", ":"),
        ("obj.f(x: 1)", ":"),
        ("F(1, y: 2)", ":"),
    ] {
        let input = format!("fn f(){{ {call}; }} fn after() {{}}");
        let start = input.find(expected).unwrap();
        let tree = parse(input.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, start..start + expected.len(), "{call}");
        assert_eq!(tree.root().child_nodes().last().unwrap().text(), b"fn after() {}");
    }
    let valid = b"fn f(){ F(a::b, S { x: 1 }, m!(x: 2)); F(.., a::b); }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// A placeholder cannot introduce a struct. A slice type needs angle brackets before its associated item.
/// Values and arrays with multiple elements must keep the error on the separator.
#[test]
fn paren_argument_path() {
    for (arg, expected) in [
        ("_ { x: 1 }", "_"),
        ("[_]::to_vec", "[_]"),
        ("[u8; 3]::f", "[u8; 3]"),
        ("[1]::f", "::"),
        ("[T,U]::f", "::"),
    ] {
        let input = format!("fn f(){{ call({arg}); }}");
        let start = input.find(expected).unwrap();
        let tree = parse(input.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, start..start + expected.len(), "{arg}");
    }
    let valid = b"fn f(){ call(_, <[u8]>::len); }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// A semicolon inside a closure argument needs a block. Find the closing pipe across nested parameter types.
/// A semicolon after a complete closure statement remains valid.
#[test]
fn paren_closure_argument() {
    for (input, range) in [
        ("fn f(){ call(|a, b| foo(a); b); }", 18..19),
        ("fn f(){ obj.map(move || x; y); }", 21..23),
        ("fn f(){ call(|a: (T,U),| a; x); }", 23..24),
        ("fn f(){ call(x | y; z); }", 18..19),
    ] {
        let tree = parse(input.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, range, "{input}");
    }
    let valid = b"fn f(){ let f = |x| x; call(|x| { foo(x); x }); }";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// Separated punctuation does not form one operator. An incomplete operand cannot justify a whole-pattern edit.
#[test]
fn paren_split_operator() {
    for source in ["fn f(){ let x . .. 3; }", "fn f(){ let x +/* gap */= 3; }"] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, 14..15);
    }
}

/// A reference can start with an absolute type path. Its second colon cannot separate a parameter name and type.
/// Treating the separator as a name rejects a valid function trait or pointer.
#[test]
fn paren_absolute_reference() {
    let source = b"fn f<F: Fn(&::m::T, &x::Y)>(x: fn(&::m::T)) {}";
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        assert_eq!(tree.diagnostics(), []);
    }
}

/// A failed declaration can resemble a macro path. Report its keyword and preserve the next item.
/// A macro with the same name must still parse.
#[test]
fn declaration_keyword() {
    for (input, range) in [
        ("import std::io;", 0..6),
        ("Struct Name {}", 0..6),
        ("puB fn f() {}", 0..3),
        ("macro_rules m {}", 0..11),
        ("default pub fn f() {}", 0..7),
        ("impl S { default do }", 9..16),
        ("default unsafe FAIL", 0..7),
        ("async pub fn f() {}", 6..9),
        ("async const fn f() {}", 6..11),
        ("ordinary name;", 9..13),
    ] {
        let source = format!("{input} fn after() {{}}");
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics().iter().find(|d| d.rejects_parse()).unwrap().range,
            range,
            "{input}"
        );
        assert_eq!(tree.root().child_nodes().last().unwrap().text(), b"fn after() {}");
    }
    let source = b"default!(); Type::path!(); import!(); Struct!();";
    assert_eq!(parse(source, Edition::E2024).diagnostics(), []);
}

/// A field in a trait has no storage. Include its type and separator without consuming the next method.
#[test]
fn declaration_trait_field() {
    let source = b"trait T { x: Vec<(A, B)>, fn f(); }";
    let tree = parse(source, Edition::E2024);
    assert_eq!(tree.diagnostics()[0].range, 10..25);
    assert_eq!(tree.diagnostics().len(), 1);
    assert_eq!(
        parse(b"impl T { x: T, }", Edition::E2024).diagnostics()[0].range,
        10..11
    );
}

/// A merge conflict starts with at least seven angle brackets in column one.
/// Interpreting the marker as nested generic arguments moves the diagnostic to an unrelated token.
#[test]
fn declaration_conflict() {
    for (prefix, suffix) in [
        ("#[a]", ""),
        ("trait T {", "}"),
        ("fn f(", ") {}"),
        ("fn f() {", "}"),
        ("struct S(", ");"),
        ("enum E {", "}"),
        ("struct S {", "}"),
        ("fn f(){ S {", "}; }"),
        ("use m::{", "};"),
    ] {
        for marker in ["<<<<<<<", "<<<<<<<<<"] {
            let input = format!("{prefix}\n{marker} HEAD\n=======\n>>>>>>> other\n{suffix}\nfn after() {{}}");
            let tree = parse(input.as_bytes(), Edition::E2024);
            let start = prefix.len() + 1;
            assert_eq!(tree.diagnostics()[0].range, start..start + marker.len(), "{input}");
            assert_eq!(tree.root().child_nodes().last().unwrap().text(), b"fn after() {}");
        }
    }
    for input in [" <<<<<<< HEAD", "<<<<<< HEAD"] {
        let start = input.find('<').unwrap();
        assert_eq!(
            parse(input.as_bytes(), Edition::E2024).diagnostics()[0].range,
            start..start + 2
        );
    }
    assert_eq!(parse(b"m!(\n<<<<<<< HEAD\n);", Edition::E2024).diagnostics(), []);
}

/// A missing parameter list needs an insertion after the name or generics.
/// Replacing the next token deletes a return type, comment or following declaration.
#[test]
fn declaration_parameters() {
    for (source, range) in [
        ("fn f<T> /* gap */ -> T {}", 7..7),
        ("fn f<T: #[a] A>() {}", 8..9),
        ("fn f fn after() {}", 4..4),
        ("fn From<T> for S {}", 0..2),
        ("fn f::bad() {}", 4..6),
        ("type F = fn~();", 11..11),
        ("type F = extern::f;", 9..15),
        ("type F = unsafe T;", 9..15),
        ("type F = fn<'a>(&'a T);", 11..15),
        ("static S<T: Fn(A, B)>: T;", 8..21),
        ("static S<: T;", 9..10),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(
            tree.diagnostics().iter().find(|d| d.rejects_parse()).unwrap().range,
            range,
            "{source}"
        );
    }
    let valid = b"type F = for<'a> fn(&'a T); static S: F = f;";
    assert_eq!(parse(valid, Edition::E2024).diagnostics(), []);
}

/// A declaration with two incompatible keywords or a hyphenated crate name needs one complete range.
/// Marking the name that follows can direct an edit to valid source.
#[test]
fn declaration_names() {
    for (source, range) in [
        ("enum struct S {}", 0..11),
        ("pub const let X = 0;", 4..13),
        ("pub const f() -> T {}", 10..11),
        ("extern crate a-b-c as abc;", 13..18),
        ("extern crate a-1;", 15..16),
    ] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, range, "{source}");
    }
}

/// A trait object can be an inherent target. A trait implementation needs one path before `for`.
/// In Rust 2015, separate prefixes do not form a simple named trait parameter.
#[test]
fn implementation_and_parameter_grammar() {
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        for src in [
            "impl Foo + Send {}",
            "trait T { fn f(&&x: T); }",
            "fn f(){ let (A | B) = v; }",
        ] {
            assert_eq!(parse(src.as_bytes(), edition).diagnostics(), [], "{src}");
        }
        let tree = parse(b"trait T { fn f(&mut x: T); }", edition);
        if edition == Edition::E2015 {
            assert_eq!(tree.diagnostics()[0].range, 15..21);
        } else {
            assert_eq!(tree.diagnostics(), []);
        }
    }
    let src = b"fn f(){ crate::() -> ()::path; }";
    assert_eq!(parse(src, Edition::E2024).diagnostics(), []);
}

/// A misplaced modifier or incomplete type must keep its own range. Highlighting the next token misdirects a fix.
#[test]
fn type_error_owners() {
    for (input, expected) in [
        ("fn f<Const N: u8>() {}", "Const"),
        ("fn f<'a = 'static>() {}", "= 'static"),
        ("fn f() = foo();", "= foo();"),
        ("struct S { fn f() {} }", "fn f() {}"),
        ("struct S { struct X {} }", "struct X"),
        ("fn f<T>() where T::A == u8 {}", "T::A == u8"),
        ("fn f<T>() where <T>::A: Copy {}", "<T>"),
        ("type T = Foo<A == u8>;", "=="),
        ("type T = Foo<Assoc =   >;", "   "),
        ("type T = Foo<const N: usize>;", "const N: usize"),
        ("type T = Foo<if true {}>;", "if true {}"),
        ("type T = Foo<1 == 2>;", "1 == 2"),
        ("type T = Foo<1 = 2>;", ";"),
        ("type T = Foo<-N>;", "-N"),
        ("type T = Foo<|x| x>;", "|x| x"),
        ("impl<Y<A, B>> Tr for T {}", "Y<A, B>"),
        ("pub(crate::path) struct T;", "crate::path"),
        ("pub impl(::path) trait T {}", "::path"),
        ("fn f(_: impl ??Sized) {}", "?Sized"),
        ("fn f<F: for<'a> ?Copy>() {}", "?"),
        ("fn f(_: impl Fn<'a>(&'a T)) {}", "<'a>"),
        ("fn f(*mut self) {}", "self"),
        ("type T = fn(A::B { x }: T);", "A::B { x }"),
        ("unsafe trait T = Send;", "unsafe trait T = Send;"),
        ("type T = Foo<1 + 2>;", "1 + 2"),
        ("type T = Foo<A::B = u8>;", "="),
        ("impl Foo + Bar for T {}", "Foo + Bar"),
        ("unsafe impl Vec<T> {}", "Vec<T>"),
        ("impl T { fn f(x: u8, &mut self) {} }", "&mut self"),
        ("impl T { fn f(&self: Box<T>) {} }", "Box<T>"),
        ("pub(crate) macro_rules! m { () => {} }", "pub(crate)"),
        ("type T = *U;", "*"),
        ("type T = &mut 'a U;", "&mut 'a"),
        ("type T = &U + Send;", "&U"),
        ("type T = ((U)) + Send;", "((U))"),
        ("type T = [U; 4]::A;", "[U; 4]"),
        ("type T = typeof(value);", "typeof(value)"),
        ("fn f<T: for<'a> 'a>() {}", "<'a>"),
        ("fn f<T: ?'a>() {}", "?"),
        ("fn f<T: impl Copy>() {}", "impl Copy"),
        ("fn f<T: ?for<'a> Copy>() {}", "<'a>"),
        ("fn f() where T::f(..) -> (): Send {}", "-> ()"),
    ] {
        let tree = parse(input.as_bytes(), Edition::E2024);
        let d = tree.diagnostics().iter().find(|d| d.rejects_parse()).unwrap();
        assert_eq!(input.get(d.range.clone()), Some(expected), "{input}");
    }
}

/// A complete operand and a missing operand have different recovery points.
/// Check the exact range before any later statement or arm can hide the first defect.
#[test]
fn expression_error_owners() {
    for (input, expected) in [
        ("if (let a = b) {}", "let a = b"),
        ("let x = let a = b;", "let"),
        ("if true else {}", "if"),
        ("loop 'a: {}", "'a:"),
        ("unsafe 'a: {}", "'a:"),
        ("auto x = 1;", "auto"),
        ("match x { a => foo(); b => 2 }", "foo()"),
        ("match x { a | if x => y }", "|"),
        ("match x { ref Some(x) => y }", "Some"),
        ("match x { [u8]::X => y }", "[u8]"),
        ("a < b <= c;", "<"),
        ("x == y == z;", "=="),
        ("a==>b;", ">"),
        ("..=;", "..="),
        ("1..=;", "..="),
        ("for i 0..3 {}", " "),
        ("x.f::<A, B>;", "<A, B>"),
        ("x.f::<T>>>>();", ">>>"),
        ("let n = x ? true : false;", "? true : false"),
        ("let n = f() as Vec<T>(x);", "f() as Vec<T>"),
        ("let n = x as u8.foo(,);", ","),
        ("let n = a as u8 << 1;", "<<"),
        ("let x = {1, 2};", "{1, 2}"),
        ("(A, B)::new();", "(A, B)"),
        ("f::<<<<Ty<u8>>();", "<<<"),
        ("f::<<<<T as Tr>::Output>();", "<<"),
        ("let x.y = z;", "x.y"),
        ("let s::T>>::f;", "s::T>>::f"),
        ("let x = || -> () |_;", ";"),
        ("match v { A, B => 0 }", ","),
        ("if cond 'a {}", "'a {}"),
        ("if x == S { y: 1 } {}", "S { y: 1 }"),
        ("42 as u32.yield;", "42 as u32"),
        ("S { 42 };", "42"),
        ("S { ..base, };", "..base"),
        ("move async {};", "move async"),
        ("let A | B = v;", "A | B"),
        ("let A || B = v;", "||"),
        ("let _ @ x = v;", "_ @ x"),
        ("let mut _ = v;", "mut "),
        ("let 0..5+1 = v;", "5+1"),
        ("let 1..= = v;", "..="),
        ("let S { mut x: y } = v;", ":"),
        ("let S { 0 } = v;", "0"),
        ("let const { 1 } = v;", "{ 1 }"),
    ] {
        let source = format!("fn f(){{ {input} }}");
        let tree = parse(source.as_bytes(), Edition::E2024);
        let d = tree.diagnostics().iter().find(|d| d.rejects_parse()).unwrap();
        assert_eq!(source.get(d.range.clone()), Some(expected), "{input}");
    }
}

/// Empty highlights belong at the missing input. A following attribute can own a separate error.
#[test]
fn missing_field_separator_and_raw_terminator() {
    for (input, at) in [
        ("struct S { a: T /*gap*/ b: U }", 15),
        ("fn f(){ let x = br##\"x\"#;", 16),
        ("fn f(){ for x in {}; }", 17),
    ] {
        let tree = parse(input.as_bytes(), Edition::E2024);
        let d = tree.diagnostics().iter().find(|d| d.rejects_parse()).unwrap();
        assert_eq!(d.range, at..at, "{input}");
    }
}

/// Tuple types, negative const arguments and qualified paths must survive malformed-neighbor recovery.
/// The depth guard must also permit an explicit sequence of first type arguments, and a trailing comma in each list
/// (the vertical layout of a deep type).
#[test]
fn ambiguous_type_boundaries() {
    let chain = format!("type T={}u8{};", "F::<".repeat(96), ">".repeat(96));
    let vertical = format!("type T={}u8,{}B,>;", "F<".repeat(96), "B,>,".repeat(95));
    for edition in [Edition::E2015, Edition::E2024] {
        for source in [
            "impl(crate::T) {} impl (A, B) {}",
            "struct S(pub (crate::T)); type V = Vec<-1>; struct C<Const: ::core::fmt::Debug>(Const);",
            "fn f(){ g::<<T as Tr>::Assoc>(); if flag { module::run() } }",
            "fn f(){ let x = (v as usize).to_string(); let y = v? + 1; }",
            &chain,
            &vertical,
        ] {
            let tree = parse(source.as_bytes(), edition);
            assert!(tree.diagnostics().is_empty(), "{source}: {:?}", tree.diagnostics());
            assert_eq!(tree.root().text(), source.as_bytes());
        }
    }
}

/// Coalesce only adjacent copies of an unknown character. Keep every token for the editor.
/// A raw lifetime can share the closing quote of a malformed character with the next token.
#[test]
fn lexical_recovery_ranges() {
    let tree = parse("m!(··· ·);".as_bytes(), Edition::E2024);
    let errors = tree.diagnostics().iter().map(|d| d.range.clone()).collect::<Vec<_>>();
    assert_eq!(errors, [3..9, 10..12]);
    assert_eq!(
        tree.root()
            .descendants()
            .filter(|n| n.kind() == NodeKind::Error)
            .count(),
        4
    );
    for (source, range) in [("m!('r#long'id);", 3..11), ("m!('12);", 4..5)] {
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(tree.diagnostics()[0].range, range);
        assert_eq!(tree.root().text(), source.as_bytes());
    }
    assert!(!parse("m!('🐛);".as_bytes(), Edition::E2024).diagnostics()[0].rejects_parse());
}

/// An expression included from a generated file has no enclosing item. Keep its literal at its physical offset.
/// Parsing only the first expression would hide trailing tokens from the editor.
#[test]
fn included_expression() {
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse_expression(b"Version { minor: 102 }", edition);
        assert_eq!(tree.diagnostics(), []);
        assert!(tree.root().literals().map(|n| n.range()).eq(std::iter::once(17..20)));
        let trailing = rsc_syntax::parse_expression(b"1, 2", edition);
        assert_eq!(
            trailing.diagnostics(),
            [ParseDiagnostic {
                reason: ParseError::Expected("end of expression"),
                range: 1..2,
            }]
        );
    }
}

/// rustc reports one missing type at the plus of `impl + Send {}`. Before, the parser also reported a single trait
/// path before the plus with the inverted range `5..4`, which the parser fuzz target found. A parsed type before the
/// plus still gets that diagnostic.
#[test]
fn impl_plus_without_a_type() {
    for edition in [Edition::E2015, Edition::E2024] {
        let tree = parse(b"impl + Send {}", edition);
        let expected = ParseDiagnostic {
            reason: ParseError::Expected("type"),
            range: 5..6,
        };
        assert_eq!(tree.diagnostics(), [expected]);
        let reasons: Vec<_> = parse(b"impl (A) + B {}", edition)
            .diagnostics()
            .iter()
            .map(|d| d.reason)
            .collect();
        assert_eq!(reasons, [ParseError::Expected("single trait path before plus")]);
    }
}
