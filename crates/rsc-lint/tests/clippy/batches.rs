//! Independent facts from the declarations in each fixture. No compiler output enters the native predicates.

use rsc_lint::clippy::{SourceMatch, types};
use rsc_syntax::{Edition, NodeKind as N, SyntaxNode};

use super::{batches, source_finding, spelling::Finding};

fn compare(source: &str, expected: &[Finding], collect: impl Fn(SyntaxNode<'_>) -> Vec<SourceMatch<'static>>) {
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse(source.as_bytes(), edition);
        assert_eq!(tree.diagnostics(), &[]);
        let actual = collect(tree.root()).into_iter().map(source_finding).collect::<Vec<_>>();
        assert_eq!(actual, expected, "{edition:?}");
    }
}

fn text(node: SyntaxNode<'_>) -> &str {
    str::from_utf8(node.text()).expect("UTF-8 fixture")
}

/// Keep private and exported types distinct. A vector at the size threshold must keep its boxes.
/// The return error span stops before the body. A parameter change uses the whole declaration.
#[test]
fn types() {
    let limits = types::Limits {
        avoid_breaking_exported_api: true,
        complexity: 250,
        vec_box: 4096,
    };
    compare(batches::TYPES, &batches::types(true), |root| {
        let mut out = Vec::new();
        for item in root.child_nodes().filter(|n| n.kind() == N::Item) {
            let exported = item.text().starts_with(b"pub ");
            for field in item.child_nodes().filter(|n| n.kind() == N::Field) {
                let ty = field.child_nodes().find(|n| n.kind() == N::Type).expect("type");
                let size = match text(ty) {
                    "Vec<Box<u8>>" => Some(1),
                    "Vec<Box<[u8; 4096]>>" => Some(4096),
                    _ => None,
                };
                out.extend(limits.check(ty, exported, size).expect("field type"));
            }
            if item.child_nodes().any(|n| n.kind() == N::Block) {
                out.extend(limits.signature(item, exported).expect("function"));
            }
        }
        out
    });
}

/// `ptr_arg` keeps a `&Vec` that the body uses as a `Vec`: in a `for` loop, as an argument or as a field value (ipnet,
/// wasm-bindgen). An index and a slice method work on the slice. With a lifetime in the element type, only an index,
/// `len`, `is_empty` and `as_ptr` do (fancy-regex): the pinned rule compares the use with a type of bound lifetimes.
/// A function pointer of another ABI adds nothing to `type_complexity` (libgit2-sys), as the pinned visitor counts
/// only `fn` of the Rust ABI.
#[test]
fn type_uses() {
    let limits = types::Limits {
        avoid_breaking_exported_api: true,
        complexity: 250,
        vec_box: 4096,
    };
    let source = "fn a(v: &Vec<u8>) -> usize {\n    v[0] as usize + v.len()\n}\nfn b(v: &Vec<u8>) {\n    for x in v {\n        g(x);\n    }\n}\nfn c(v: &Vec<u8>) {\n    g(v);\n}\nstruct S {\n    f: Option<extern \"C\" fn(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)>,\n    r: Option<fn(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)>,\n}\nfn d(v: &Vec<&str>) -> usize {\n    v.len() + v.iter().count()\n}\nfn e(v: &Vec<&str>) -> usize {\n    v.len()\n}\nfn h(v: &Vec<u8>) -> W {\n    W { t: v }\n}\nstruct Tok<'a>(&'a u8);\nfn k(v: &Vec<Tok>) -> usize {\n    v.iter().count()\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let mut rules = Vec::new();
    for item in tree.root().child_nodes().filter(|n| n.kind() == N::Item) {
        if item.child_nodes().any(|n| n.kind() == N::Block) {
            rules.extend(limits.signature(item, false).expect("function"));
        }
        for field in item.child_nodes().filter(|n| n.kind() == N::Field) {
            let ty = field.child_nodes().find(|n| n.kind() == N::Type).expect("type");
            rules.extend(limits.check(ty, false, None).expect("field type"));
        }
    }
    let found: Vec<_> = rules
        .iter()
        .map(|hit| (hit.rule, source.get(hit.range.clone()).unwrap_or_default()))
        .collect();
    assert_eq!(
        found,
        [
            ("clippy::ptr_arg", "&Vec<u8>"),
            (
                "clippy::type_complexity",
                "Option<fn(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)>"
            ),
            ("clippy::ptr_arg", "&Vec<&str>"),
        ]
    );
}

/// A package limit can change independently of syntax. Equality must not trigger either threshold warning.
#[test]
fn limits() {
    let tree = rsc_syntax::parse(b"struct S(Vec<Box<u8>>);", Edition::E2024);
    assert_eq!(tree.diagnostics(), &[]);
    let ty = tree.root().descendants().find(|n| n.kind() == N::Type).expect("field");
    let limits = types::Limits {
        avoid_breaking_exported_api: true,
        complexity: 60,
        vec_box: 1,
    };
    let check = |settings: types::Limits, exported| {
        settings
            .check(ty, exported, Some(1))
            .expect("sized field")
            .map(|hit| (hit.rule, hit.range))
    };
    assert_eq!(check(limits, false), None);
    let large = types::Limits { vec_box: 2, ..limits };
    assert_eq!(check(large, false), Some(("clippy::vec_box", 9..21)));
    assert_eq!(check(large, true), None);
    assert_eq!(
        check(
            types::Limits {
                avoid_breaking_exported_api: false,
                ..large
            },
            true
        ),
        Some(("clippy::vec_box", 9..21))
    );
    assert_eq!(
        check(
            types::Limits {
                complexity: 59,
                ..large
            },
            false
        ),
        Some(("clippy::type_complexity", 9..21))
    );
}
