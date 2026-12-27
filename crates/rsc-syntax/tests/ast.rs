//! The contract of the typed tree for a reader that needs the types of a file.

use rsc_syntax::ast::{Ast, K, PARSED, REST};
use rsc_syntax::{Edition, parse};

/// A call, its flags, and the kind and the text of each argument.
type Case = (&'static str, u16, &'static [(K, &'static str)]);

/// A call of a standard macro has the arguments that the macro declares. An expression in place of the pattern of
/// `matches!` binds no name, and a call without arguments hides each type in it.
#[test]
fn an_open_call_has_the_declared_arguments() {
    let cases: [Case; 7] = [
        ("matches!(x, A | B)", PARSED, &[(K::Path, "x"), (K::ArgPat, "A | B")]),
        (
            "core::matches!(x, Some(n) if n > 1,)",
            PARSED,
            &[
                (K::Path, "x"),
                (K::ArgPat, "Some(n)"),
                (K::ArgWord, "if"),
                (K::Binary, "n > 1"),
            ],
        ),
        ("vec![self, a]", PARSED, &[(K::Path, "self"), (K::Path, "a")]),
        ("::std::vec![0; n]", PARSED | REST, &[(K::Lit, "0"), (K::Path, "n")]),
        (
            "println!(\"{} {n}\", a?, n = b + 1)",
            PARSED,
            &[(K::Lit, "\"{} {n}\""), (K::Try, "a?"), (K::Assign, "n = b + 1")],
        ),
        (
            "assert!(a, r\"{}\", b)",
            PARSED,
            &[(K::Path, "a"), (K::Lit, "r\"{}\""), (K::Path, "b")],
        ),
        ("other!(x, A | B)", PARSED, &[(K::Path, "x"), (K::Binary, "A | B")]),
    ];
    for (call, flags, expected) in cases {
        let source = format!("fn f(self) {{ g({call}); }}");
        let tree = parse(source.as_bytes(), Edition::E2024).open(|_| true, &[]);
        let ast = Ast::new(&tree).expect("a shallow tree");
        let id = ast.nodes.iter().position(|n| n.kind == K::Mac).expect("a call");
        let id = u32::try_from(id).expect("a short source");
        assert_eq!(ast.get(id).flags, flags, "{call}");
        let part = |&k: &u32| {
            (
                ast.get(k).kind,
                str::from_utf8(ast.text(ast.lo(k), ast.get(k).hi)).expect("text"),
            )
        };
        assert_eq!(ast.kids(id).iter().map(part).collect::<Vec<_>>(), expected, "{call}");
    }
}
