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
