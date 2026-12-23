//! The local names of one function through the public entry point. The oracle is the scope rules of the language: each
//! expected text marks each name of local `n` with `@n`, by hand.

use std::fmt::Write as _;

use rsc_analysis::{LocalKind, Locals};
use rsc_resolve::{Crate, Input};
use rsc_syntax::{Edition, NodeKind, parse};

/// The source with `@n` after each name of local `n`. `«` and `»` stand for the braces of a format string.
fn marked(source: &str) -> String {
    let source = source.replace('«', "{").replace('»', "}");
    let tree = parse(source.as_bytes(), Edition::E2024);
    assert_eq!(tree.diagnostics(), [], "{source}");
    let function = (tree.root().descendants())
        .find(|node| node.kind() == NodeKind::Item)
        .expect("a function");
    let locals = Locals::of(function);
    assert!(!locals.partial());
    numbered(&source, &locals)
}

fn numbered(source: &str, locals: &Locals) -> String {
    let mut ends: Vec<_> = (0..)
        .map_while(|index| locals.get(index).map(|_| index))
        .flat_map(|index| locals.names(index).map(move |range| (range.end, index)))
        .collect();
    ends.sort_unstable();
    let (mut out, mut last) = (String::new(), 0);
    for (end, index) in ends {
        write!(out, "{}@{index}", source.get(last..end).expect("a name")).expect("a string");
        last = end;
    }
    out + source.get(last..).expect("the rest")
}

fn expected(text: &str) -> String {
    text.replace('«', "{").replace('»', "}")
}

/// Generic, lifetime and const parameters reach the signature and the body. A `let` shadows a parameter after its own
/// initializer, which still names the parameter.
#[test]
fn parameters_generics_and_shadowing() {
    let source = "fn f<T: Clone, 'a, const N: usize>(x: &'a T, (y, mut z): (u8, u8)) -> [T; N] { let x = x.clone(); let w = [x; N]; z = y; w }";
    assert_eq!(
        marked(source),
        "fn f<T@0: Clone, 'a@1, const N@2: usize>(x@3: &'a@1 T@0, (y@4, mut z@5): (u8, u8)) -> [T@0; N@2] { let x@6 = x@3.clone(); let w@7 = [x@6; N@2]; z@5 = y@4; w@7 }"
    );
    let tree = parse(source.as_bytes(), Edition::E2024);
    let locals = Locals::of(
        tree.root()
            .descendants()
            .find(|node| node.kind() == NodeKind::Item)
            .expect("a function"),
    );
    let clone = source.find("x.clone").expect("a use");
    assert_eq!(
        (locals.at(clone), locals.at(clone + 1), locals.at(clone + 2)),
        (Some(3), Some(3), None)
    );
    let kinds = [0, 3, 6].map(|index| locals.get(index).map(|local| local.kind));
    assert_eq!(
        kinds,
        [
            Some(LocalKind::Generic),
            Some(LocalKind::Parameter),
            Some(LocalKind::Binding)
        ]
    );
    assert_eq!(locals.names(3).count(), 2);
}

/// A block ends the names of its `let`s. The names of a condition reach its first block only, and a label reaches its
/// body.
#[test]
fn blocks_conditions_loops_and_labels() {
    assert_eq!(
        marked(
            "fn g(v: Option<u8>) { let a = 1; { let a = a + 1; a; } a; if let Some(b) = v && b > a { b; } else { a; } while let Some(c) = v { c; } for (i, j) in [(a, a)] { i + j; } 'outer: loop { 'inner: loop { break 'outer; } } }"
        ),
        "fn g(v@0: Option<u8>) { let a@1 = 1; { let a@2 = a@1 + 1; a@2; } a@1; if let Some(b@3) = v@0 && b@3 > a@1 { b@3; } else { a@1; } while let Some(c@4) = v@0 { c@4; } for (i@5, j@6) in [(a@1, a@1)] { i@5 + j@6; } 'outer@7: loop { 'inner@8: loop { break 'outer@7; } } }"
    );
}

/// An arm binds names for its guard and body. A name in a second alternative is a local that no use names, as in
/// rustc. An uppercase name in a pattern names a constant, and `@` binds the name before it.
#[test]
fn match_arms_and_patterns() {
    assert_eq!(
        marked(
            "fn h(v: E) -> u8 { match v { E::A { x, y: ref z } if x > *z => x, E::B(n @ 1..=5) | E::C(n) => n, NONE => 0, other => other.len() } }"
        ),
        "fn h(v@0: E) -> u8 { match v@0 { E::A { x@1, y: ref z@2 } if x@1 > *z@2 => x@1, E::B(n@3 @ 1..=5) | E::C(n@4) => n@3, NONE => 0, other@5 => other@5.len() } }"
    );
}

/// Closure parameters reach the closure body. A macro group that parses as an expression is walked, and the inline
/// arguments of its format string are uses. A member name and a field name are no uses, and a shorthand field is.
#[test]
fn closures_macros_and_fields() {
    assert_eq!(
        marked(
            "fn m(a: u8, w: usize) { let f = |b: u8, (c, _)| a + b + c; let g = move || { let a = 2; a }; println!(\"«a» «w:>w$» «»\", f(1, (2, 3))); vec![a, g()]; s.a; S { a, b: w }; }"
        ),
        expected(
            "fn m(a@0: u8, w@1: usize) { let f@4 = |b@2: u8, (c@3, _)| a@0 + b@2 + c@3; let g@6 = move || { let a@5 = 2; a@5 }; println!(\"«a@0» «w@1:>w@1$» «»\", f@4(1, (2, 3))); vec![a@0, g@6()]; s.a; S { a@0, b: w@1 }; }"
        )
    );
    // The compiler accepts each identifier character and white space after a name. While a person edits one
    // placeholder, the others keep their names.
    assert_eq!(
        marked("fn u(é: u8, x: u8) { println!(\"«é» «x » «x:.é$» «x.y» «x»\"); }"),
        expected("fn u(é@0: u8, x@1: u8) { println!(\"«é@0» «x@1 » «x@1:.é@0$» «x.y» «x@1»\"); }")
    );
}

/// An item of a block hides an outer local of its name, and a nested function sees no local of the outer one. A raw
/// identifier names the local of its plain name.
#[test]
fn items_hide_locals() {
    assert_eq!(
        marked(
            "fn n(f: u8) { f; { fn f() {} f(); } let k = |x| x; let r#loop = f; r#loop; fn inner(y: u8) { y; f; } }"
        ),
        "fn n(f@0: u8) { f@0; { fn f() {} f(); } let k@2 = |x@1| x@1; let r#loop@3 = f@0; r#loop@3; fn inner(y: u8) { y; f; } }"
    );
}

/// Contract: in one build of a crate, code that `cfg` removes declares, hides and names no local. Code that the host
/// cannot decide makes the locals partial. Defect: a name after two conditional `let`s of that name means the removed one,
/// so a rule reads a wrong type.
#[test]
fn conditional_code() {
    let read = |source: &str| {
        let input = Input {
            edition: Edition::E2024,
            crates: &[],
            cfg: &|name, _| (name != "open").then_some(name == "on"),
        };
        let facts = Crate::read("lib.rs", &input, &mut |path: &str| {
            (path == "lib.rs").then_some(source.as_bytes())
        });
        let (_, tree) = facts.files().next().expect("the root file");
        assert_eq!(tree.diagnostics(), [], "{source}");
        let function = tree.root().child_nodes().next().expect("a function");
        let locals = Locals::in_crate(function, &facts, 0);
        (numbered(source, &locals), locals.partial())
    };
    let cases = [
        (
            "fn f(#[cfg(on)] a: u8, #[cfg(off)] a: u16) { #[cfg(on)] let x = a; #[cfg(off)] let x = a; #[cfg(off)] fn a() {} x }",
            "fn f(#[cfg(on)] a@0: u8, #[cfg(off)] a: u16) { #[cfg(on)] let x@1 = a@0; #[cfg(off)] let x = a; #[cfg(off)] fn a() {} x@1 }",
        ),
        (
            "fn f(a: S) { match a { #[cfg(off)] a => a, S { #[cfg(off)] a, b } => S { #[cfg(off)] a, b }, _ => [#[cfg(off)] a, a] } }",
            "fn f(a@0: S) { match a@0 { #[cfg(off)] a => a, S { #[cfg(off)] a, b@1 } => S { #[cfg(off)] a, b@1 }, _ => [#[cfg(off)] a, a@0] } }",
        ),
        // The condition of the whole function decides nothing in it.
        ("#[cfg(open)] fn f(a: u8) { a }", "#[cfg(open)] fn f(a@0: u8) { a@0 }"),
    ];
    for (source, expected) in cases {
        assert_eq!(read(source), (expected.to_owned(), false));
    }
    assert!(read("fn f() { let a = 1; #[cfg(open)] let a = 2; a }").1);
}

/// `self` is a parameter. The `else` block of a `let` does not see its names. In a macro group that is no expression,
/// each identifier that names a local value in scope is a use.
#[test]
fn self_let_else_and_other_macro_groups() {
    assert_eq!(
        marked(
            "fn s(&self, v: Option<u8>) -> bool { self.check(); let Some(q) = v else { return v.is_none(); }; q; matches!(v, Some(y) if y > q) && m!(self; v) }"
        ),
        "fn s(&self@0, v@1: Option<u8>) -> bool { self@0.check(); let Some(q@2) = v@1 else { return v@1.is_none(); }; q@2; matches!(v@1, Some(y) if y > q@2) && m!(self@0; v@1) }"
    );
}

/// The names of the locals in scope at `‸` in `source`, innermost first, and whether each is a binding.
fn visible(source: &str) -> Vec<(String, LocalKind)> {
    let at = source.find('‸').expect("a cursor");
    let source = source.replace('‸', "");
    let tree = parse(source.as_bytes(), Edition::E2024);
    let function = (tree.root().descendants())
        .find(|node| node.kind() == NodeKind::Item)
        .expect("a function");
    let locals = Locals::scope(function, at);
    (locals.visible().iter())
        .map(|&index| {
            let local = locals.get(index).expect("a local");
            (source.get(local.name.clone()).expect("a name").to_owned(), local.kind)
        })
        .collect()
}

fn names(visible: &[(String, LocalKind)]) -> Vec<&str> {
    visible.iter().map(|(name, _)| name.as_str()).collect()
}

/// A cursor sees the values of the blocks that hold it, innermost first, then the types. A block that ended before it,
/// a `let` after it, and a local that a later one of its name or an item hides give no name. The names of a `let` do not
/// reach its own initializer.
#[test]
fn the_locals_in_scope_at_a_cursor() {
    let nested = visible("fn f<T>(x: u8) { let a = 1; { let gone = 0; } { let b = 2; ‸ } let c = 3; }");
    assert_eq!(names(&nested), ["b", "a", "x", "T"]);
    let shadowed = visible("fn f(x: u8) { let x = x + 1; ‸ }");
    assert_eq!(shadowed, [("x".to_owned(), LocalKind::Binding)]);
    assert_eq!(names(&visible("fn f(a: u8) { let y = a + ‸; }")), ["a"]);
    assert_eq!(
        names(&visible("fn f(alpha: u8) { let beta = 1; al‸ }")),
        ["beta", "alpha"]
    );
    assert_eq!(names(&visible("fn f(a: u8) { fn a() {} ‸ }")), Vec::<&str>::new());
    assert_eq!(names(&visible("fn f() { let c = |p: u8| p‸; }")), ["p"]);
    assert_eq!(names(&visible("fn f() {} ‸")), Vec::<&str>::new());
}

/// A match arm sees its own bindings and the names outside the match, and the arm after it does not see them. A
/// condition reaches its first block, and its `else` block sees only the names outside.
#[test]
fn the_locals_in_scope_in_arms_and_conditions() {
    let arm = "fn f(v: Option<u8>) { match v { Some(w) => { ‸ } None => 0 } }";
    assert_eq!(names(&visible(arm)), ["w", "v"]);
    let next = "fn f(v: Option<u8>) { match v { Some(w) => w, None => ‸ } }";
    assert_eq!(names(&visible(next)), ["v"]);
    let guarded = "fn f(v: Option<u8>) { if let Some(n) = v { ‸ } else { 0 }; }";
    assert_eq!(names(&visible(guarded)), ["n", "v"]);
    let other = "fn f(v: Option<u8>) { if let Some(n) = v { n } else { ‸ }; }";
    assert_eq!(names(&visible(other)), ["v"]);
}
