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
