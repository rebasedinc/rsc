//! What an editor can ask about a function while a person writes it. `«` and `»` mark the name at the cursor. Each
//! answer follows from the rules of the language, written by hand.

use rsc_analysis::{
    Source,
    draft::{Called, Defined, Draft, Drafts, code},
    outline,
    store::Store,
};
use rsc_resolve::{Input, expand::Expanded};
use rsc_syntax::{Edition, parse};

const EDITION: Edition = Edition::E2024;

/// The definitions of the cases.
const ITEMS: &str = "
    mod m {
        pub struct Private { pub shown: u8, hidden: u8 }
        pub trait Far { fn far(&self) {} }
        impl Far for super::S {}
    }
    struct S { a: u8, ok: bool }
    impl S {
        const ONE: S = S { a: 1, ok: true };
        fn new(size: u8) -> Self { loop {} }
        fn is_ok(&self) -> bool { true }
    }
    enum E { One, Two(u8) }
    impl E { fn first() -> Option<E> { None } }
    impl std::ops::Deref for E { type Target = S; fn deref(&self) -> &S { loop {} } }
    struct Of<T>(T);
    impl Of<u8> { fn byte(&self) {} }
    impl Of<bool> { fn truth(&self) {} }
    fn takes(size: u8, s: S) {}
    macro_rules! own { ($($t:tt)*) => {} }
";

fn cfg(key: &str, value: Option<&str>) -> Option<bool> {
    Some(key == "target_pointer_width" && value == Some("64"))
}

/// The text before the name at the cursor, the name and the text after it.
fn split(marked: &str) -> (&str, &str, &str) {
    let (before, rest) = marked.split_once('«').expect("a start mark");
    let (typed, after) = rest.split_once('»').expect("an end mark");
    (before, typed, after)
}

/// Ask about a marked draft of a file. The definitions come from its saved text.
fn ask<T>(saved: &str, marked: &str, question: impl FnOnce(&mut Drafts<'_>, &Draft) -> T) -> T {
    let (before, typed, after) = split(marked);
    let saved = outline(saved.as_bytes(), &code(&parse(saved.as_bytes(), EDITION)));
    let input = Input {
        edition: EDITION,
        crates: &[],
        cfg: &cfg,
    };
    let load = |path: &str| (path == "lib.rs").then_some(&saved[..]);
    let expanded = Expanded::read("case", "lib.rs", input, load, || false).expect("a crate");
    let facts = expanded.facts();
    let source = Source::new(&facts);
    let mut drafts = Drafts::new(&source, Store::standard(), &cfg);
    let cursor = before.len()..before.len() + typed.len();
    let draft = Draft::new("lib.rs", &[before, typed, after].concat(), cursor, EDITION).expect("an item");
    question(&mut drafts, &draft)
}

/// The names of a list with the typed letters, in their alphabetical order. A `=` stands behind a name whose value fits,
/// a `!` behind the name of the place, and the import of its trait behind a method. The methods that each type has are
/// left out.
fn members(saved: &str, marked: &str) -> Option<String> {
    let (_, typed, _) = split(marked);
    let wanted = |name: &str| name.contains(typed);
    let offers = ask(saved, marked, |drafts, draft| {
        drafts.members(draft, &wanted, !typed.is_empty())
    })?;
    let common = [
        "into",
        "try_into",
        "from",
        "try_from",
        "borrow",
        "borrow_mut",
        "type_id",
    ];
    let mut names: Vec<String> = (offers.into_iter())
        .filter(|o| !common.contains(&o.name.as_str()))
        .map(|o| {
            let mark = |on, mark| if on { mark } else { "" };
            let import = o.import.map(|path| format!(" ({path})")).unwrap_or_default();
            format!("{}{}{}{import}", o.name, mark(o.fits, "="), mark(o.named, "!"))
        })
        .collect();
    names.sort();
    Some(names.join(" "))
}

/// Contract: the code of a function is what only that function reads, and an item in it is no part of the code. Defect:
/// each letter that a person types makes the definitions of the crate again, or an item of a function has no type.
#[test]
fn code_of_functions() {
    let cases = [
        ("fn f() { a; }", "fn f() {}"),
        (
            "impl S { fn f(&self) -> u8 { self.a } const A: u8 = { 1 }; }",
            "impl S { fn f(&self) -> u8 {} const A: u8 = { 1 }; }",
        ),
        (
            "fn f() { a; struct S { b: u8 } c; fn g() { d } e }",
            "fn f() {struct S { b: u8 }fn g() {}}",
        ),
        ("trait T { fn f(); fn g() { h() } }", "trait T { fn f(); fn g() {} }"),
        ("fn f() { a", "fn f() {"),
    ];
    for (text, expected) in cases {
        let parts = code(&parse(text.as_bytes(), EDITION));
        let found = outline(text.as_bytes(), &parts);
        assert_eq!(String::from_utf8_lossy(&found), expected, "{text}");
    }
    let drafts = [
        ("fn f(s: S) { s.«» } struct S;", Some("fn f(s: S) {} struct S;")),
        ("fn f() { «ab» }", Some("fn f() {}")),
        ("fn f(s: S) { let x = s.«» } struct S;", Some("fn f(s: S) {} struct S;")),
        ("fn f(s: S) { g(s.«» } struct S;", Some("fn f(s: S) {} struct S;")),
        // The body can hold the next item, or end before its own bracket.
        ("fn f(s: S) { if s.«» { } struct S;\n", None),
        ("fn f(s: S) { \"s.«» } struct S;", None),
        ("impl S { fn f(s: S) { S { a: s.«» b: 1 }; } fn g() {} }", None),
    ];
    for (marked, expected) in drafts {
        let (before, typed, after) = split(marked);
        let cursor = before.len()..before.len() + typed.len();
        let draft = Draft::new("lib.rs", &[before, typed, after].concat(), cursor, EDITION).expect("an item");
        assert_eq!(draft.outline(), expected.map(str::as_bytes), "{marked}");
    }
}

/// Contract: the list after a `.`, a `Type::` or a `Trait::` holds the names that the compiler accepts there, also in a
/// statement that is not complete. A type that is not known gives no list. Defect: the editor offers a name that does
/// not compile, or it offers none while a person writes.
#[test]
fn names() {
    let cases = [
        // A statement without its end.
        ("let s = S::new(1); s.«»\n let b = 1;", Some("a is_ok ok")),
        ("let s = S::new(1); let b = s.«»\n E::first();", Some("a is_ok ok")),
        ("let s = S::new(1); s.«is»;", Some("is_ok")),
        // A condition takes a `bool`.
        ("let s = S::new(1); if s.«» {}", Some("a is_ok= ok=")),
        ("let s = S::new(1); if s.«»", Some("a is_ok= ok=")),
        ("let s = S::new(1); let t = s.ok || s.«»", Some("a is_ok= ok=")),
        // A `match` without its braces, and an arm without its body.
        ("let s = S::new(1); match s.«»", Some("a is_ok ok")),
        ("match S::new(1) { s if s.«» }", Some("a is_ok= ok=")),
        (
            "let s = S::new(1); let t = S { a: s.«»\n let b = 1;",
            Some("a=! is_ok ok"),
        ),
        // The place has the name of a member.
        ("let s = S::new(1); let ok = s.«»;", Some("a is_ok ok!")),
        ("let s = S::new(1); takes(s.«», s);", Some("a= is_ok ok")),
        // The input of a macro of the crate, and a standard macro that is not complete.
        ("let s = S::new(1); own!(s.«»);", Some("a is_ok ok")),
        (
            "let s = S::new(1); own! { \"key\": [s.«», 1] => x };",
            Some("a is_ok ok"),
        ),
        ("let s = S::new(1); matches!(s.«»);", Some("a is_ok ok")),
        // The steps of `Deref`, and a private field of another module.
        ("E::One.«»;", Some("a is_ok ok")),
        ("fn g(p: m::Private) { p.«» }", Some("shown")),
        // An impl of other arguments does not apply.
        ("Of(true).«»;", Some("0 truth")),
        // `One` is a value of the type, and `first` gives another type.
        ("let e: E = E::«»;", Some("One= Two= first")),
        ("let s: S = S::«»;", Some("ONE= is_ok new=")),
        // The items that a trait declares.
        ("m::Far::«»;", Some("far")),
        ("<S as m::Far>::«»;", Some("far")),
        // An item in the body stands before the statement.
        ("use m::Far as _; let s = S::new(1); s.«»;", Some("a far is_ok ok")),
        ("use m::Far; let s = S::new(1); s.«»;", Some("a far is_ok ok")),
        ("use m::Far; fn h() {} let s = S::new(1); s.«»;", Some("a far is_ok ok")),
        (
            "use m::Far as _; fn h() {} let s = S::new(1); s.«»;",
            Some("a far is_ok ok"),
        ),
        ("fn g() -> S { loop {} } g().«»;", Some("a is_ok ok")),
        // The compiler refuses a call of `Drop::drop`.
        ("struct G; impl Drop for G { fn drop(&mut self) {} } G.«dro»;", Some("")),
        // A part of the type that is not known.
        (
            "let mut v = Vec::new(); v.push(unknown()); v.«swap»;",
            Some("swap swap_remove swap_with_slice"),
        ),
        ("unknown().«»;", None),
        ("let c = |x| x.«»;", None),
        ("m::«»;", None),
    ];
    for (body, expected) in cases {
        let draft = [ITEMS, "fn f() { ", body, " }"].concat();
        let found = members(&draft.replace(['«', '»'], ""), &draft);
        assert_eq!(found.as_deref(), expected, "{body}");
    }
}

/// Contract: a method of a trait out of scope has the path of that trait, and one of a trait in scope has none. Defect:
/// the editor adds an import that the file has, or the method does not compile.
#[test]
fn imports() {
    let cases = [
        ("let s = S::new(1); s.«far»;", "far (crate::m::Far)"),
        ("use m::Far; let s = S::new(1); s.«far»;", "far"),
        ("E::One.«deref»;", "deref (core::ops::deref::Deref)"),
        ("[1u8].«iter»;", "into_iter iter iter_mut"),
    ];
    for (body, expected) in cases {
        let draft = [ITEMS, "fn f() { ", body, " }"].concat();
        let found = members(&draft.replace(['«', '»'], ""), &draft);
        assert_eq!(found.as_deref(), Some(expected), "{body}");
    }
}

/// Contract: a draft whose outline changed keeps the items that both texts have. A new item has no answer until the host
/// reads the definitions again. Defect: the names of one item come from the generics or the module of another one.
#[test]
fn moved_items() {
    let saved = "struct S { a: u8 } fn f<T: Clone>(t: T, s: S) { t; } mod m { fn g(s: super::S) { s; } }";
    let cases = [
        // New text before the item, and the unclosed brace of an item before it.
        (
            "struct S { a: u8 } struct New; fn f<T: Clone>(t: T, s: S) { s.«» } mod m { fn g(s: super::S) { s; } }",
            Some("a"),
        ),
        (
            "struct S { a: u8 } fn f<T: Clone>(t: T, s: S) { if t { ; } mod m { fn g(s: super::S) { s.«» } }",
            Some("a"),
        ),
        (
            "struct S { a: u8 } fn new(s: S) { s.«» } fn f<T: Clone>(t: T, s: S) { t; } mod m { fn g(s: super::S) { s; } }",
            None,
        ),
    ];
    for (draft, expected) in cases {
        assert_eq!(members(saved, draft).as_deref(), expected, "{draft}");
    }
}

/// Contract: an answer comes from the crate and its own draft alone, also when the code names a constant of the head of
/// its item. Defect: the types of the saved head, or of the draft before this one, go to other code, or the editor stops.
#[test]
fn own_types() {
    let saved = [ITEMS, "fn f<const N: usize>(s: S) {} fn g(s: S) {}"].concat();
    let long = "1; ".repeat(99);
    let before = [
        ITEMS,
        "fn f<const N: usize>(s: S) { ",
        &long,
        "Of::<Of<Of<u8>>>::«» } fn g(s: S) {}",
    ]
    .concat();
    let cases = [
        "fn f<const N: usize>(s: S) { N; s.«» } fn g(s: S) {}",
        "fn f<const N: usize>(s: S) {} fn g(s: S) { s.«» }",
    ];
    for case in cases {
        let (start, _, end) = split(case);
        let start = [ITEMS, start].concat();
        let names = ask(&saved, &before, |drafts, draft| {
            drafts.members(draft, &|_| true, false).expect("the type is known");
            let cursor = start.len()..start.len();
            let next = Draft::new("lib.rs", &[&start, end].concat(), cursor, EDITION).expect("an item");
            drafts.members(&next, &|name| name.contains("ok"), false)
        });
        let names: Vec<String> = names.into_iter().flatten().map(|offer| offer.name).collect();
        assert_eq!(names, ["ok", "is_ok"], "{case}");
    }
}

/// Contract: the call at the cursor is the innermost one whose parentheses hold it, with the item that its callee names,
/// the place of that name, and the index of the argument at the cursor. Defect: the editor shows the signature of another
/// function, or it marks another parameter.
#[test]
fn calls() {
    let cases = [
        ("takes(«»)", Some(("crate::takes", false, 0))),
        ("takes(1, «»)", Some(("crate::takes", false, 1))),
        ("takes(1«»)", Some(("crate::takes", false, 0))),
        ("takes(1«», S::new(1))", Some(("crate::takes", false, 0))),
        ("takes(S::new(«»), 1)", Some(("crate::S::new", false, 0))),
        ("takes(S::new(1).a, «s»)", Some(("crate::takes", false, 1))),
        ("let s = S::new(1); s.is_ok(«»)", Some(("crate::S::is_ok", true, 0))),
        ("E::Two(«»)", Some(("crate::E::Two", false, 0))),
        ("Of(«»)", Some(("crate::Of", false, 0))),
        ("Some(«»)", Some(("core::option::Option::Some", false, 0))),
        (
            "String::new().push_str(«»)",
            Some(("alloc::string::String::push_str", true, 0)),
        ),
        // An impl outside the module of its type.
        (
            "[1u8].sort_by_key(«»)",
            Some(("alloc::slice::<impl [T]>::sort_by_key", true, 0)),
        ),
        ("\"\".rfind(«»)", Some(("core::str::<impl str>::rfind", true, 0))),
        ("own!(takes(1, «»))", Some(("crate::takes", false, 1))),
        // A closure is no item.
        ("let unknown = |x: u8| x; unknown(«»)", Some(("unknown", false, 0))),
        ("S::unknown(1, «»)", Some(("unknown", false, 1))),
        // An argument of several lines hides its call.
        ("Some(|| {\n «»;\n })", None),
        ("(|x: u8| x)(«»)", None),
        ("«»", None),
    ];
    for (body, expected) in cases {
        let draft = [ITEMS, "fn f() { ", body, " }"].concat();
        let saved = draft.replace(['«', '»'], "");
        let found = ask(&saved, &draft, |drafts, draft| drafts.call(draft));
        let path = |c: &Called| {
            c.callee
                .as_ref()
                .map_or_else(|| "unknown".to_owned(), |callee| callee.path.clone())
        };
        let shown = found.as_ref().map(|c| (path(c), c.method, c.active));
        let expected = expected.map(|(path, method, active)| (path.to_owned(), method, active));
        assert_eq!(shown, expected, "{body}");
        let outline = outline(saved.as_bytes(), &code(&parse(saved.as_bytes(), EDITION)));
        let Some((called, (path, ..))) = found.zip(expected) else {
            continue;
        };
        let name = path.rsplit("::").next();
        assert_eq!(saved.get(called.name), name, "{body}");
        if let Some((file, at)) = called.callee.and_then(|callee| callee.place) {
            assert_eq!(file, "lib.rs", "{body}");
            assert!(outline[at..].starts_with(name.unwrap_or("?").as_bytes()), "{body}");
        }
    }
}

/// Contract: each local of a function has the type that rustc prints for it, and its place is that of its name. A type
/// that is not known has no text. Defect: a hint of the editor shows another type.
#[test]
fn locals() {
    let cases = [
        ("let a = 1u8; let b = &S::new(a);", "a: u8, b: &S"),
        (
            "let a = vec![1]; let b = [true; 3]; let c = (E::One, 'c');",
            "a: Vec<i32>, b: [bool; 3], c: (E, char)",
        ),
        (
            "if let Some(e) = E::first() { let S { a, ok: yes } = &*e; }",
            "e: E, a: &u8, yes: &bool",
        ),
        (
            "let a: Box<dyn Fn(u8, S) -> bool + Sync + Send>;",
            "a: Box<dyn Fn(u8, S) -> bool + Send + Sync>",
        ),
        (
            "fn all() -> impl Iterator<Item = u8> + Clone { 0..1 } let a = all();",
            "a: impl Iterator<Item = u8> + Clone",
        ),
        (
            "let a: fn(u8, S) = takes; let b: unsafe fn() -> S;",
            "a: fn(u8, S), b: unsafe fn() -> S",
        ),
        ("let a = unknown(); let b = 2.0;", "b: f64"),
    ];
    for (body, expected) in cases {
        let draft = [ITEMS, "fn f«»() { ", body, " }"].concat();
        let saved = draft.replace(['«', '»'], "");
        let found = ask(&saved, &draft, |drafts, draft| drafts.locals(draft)).unwrap_or_default();
        let shown: Vec<String> = found
            .iter()
            .map(|(name, ty)| format!("{}: {ty}", saved.get(name.clone()).unwrap_or("?")))
            .collect();
        assert_eq!(shown.join(", "), expected, "{body}");
    }
}

/// Contract: the type of a name holds each definition that its text names, the outer one first, and a function has the
/// type that it returns. A type that is not known has no answer. Defect: "go to type definition" shows the allocator of a
/// `Vec`, or it loses an argument of `Option`.
#[test]
fn types() {
    let cases = [
        ("let a«» = S::new(1);", Some("S")),
        ("let a = &[Of(S::new(1))]; a«»;", Some("Of S")),
        ("let a = vec![E::One]; a«»;", Some("Vec E")),
        ("let a = 1; a«»;", Some("")),
        ("S«»::new(1);", Some("S")),
        ("S::new«»(1);", Some("S")),
        ("S::new«»;", Some("S")),
        ("S::new(1).is_ok«»();", Some("")),
        ("S::ONE«»;", Some("S")),
        ("E::Two«»(1);", Some("E")),
        ("E::first«»();", Some("Option E")),
        ("if let E::Two«»(1) = E::One {}", Some("E")),
        ("let Of(a«») = Of(S::new(1));", Some("S")),
        ("struct P { p: Option<S> } let a = P { p«»: None };", Some("Option S")),
        (
            "struct P { p: Option<S> } fn g(p: Option<S>) { P { p«» }; }",
            Some("Option S"),
        ),
        ("struct P { p: Option<S> } fn g(a: &P) { a.p«»; }", Some("Option S")),
        ("struct P { p«»: Option<S> }", Some("Option S")),
        ("let a: Option«»<S>;", Some("Option S")),
        ("type A = Vec<S>; A«»::new();", Some("Vec S")),
        ("type A«» = Vec<S>;", Some("Vec S")),
        ("struct P«»<T> { p: Option<T> }", Some("P")),
        ("enum P«» { One(S) }", Some("P")),
        ("const A«»: Option<S> = None;", Some("Option S")),
        ("fn g«»(a: E) -> Option<S> { None }", Some("Option S")),
        ("fn g<T: m::Far + Clone>(a: &T) { a«»; }", Some("Far Clone")),
        ("fn g<T: m::Far>(a: Of<T>) { a«»; }", Some("Of")),
        ("fn g(a: impl m::Far) { a«»; }", Some("Far")),
        ("let a: Box<dyn Fn(u8) -> S>; a«»;", Some("Box Fn S")),
        (
            "fn g<T: Iterator>(mut a: T) { let b«» = a.next(); }",
            Some("Option Item"),
        ),
        ("fn g<T: Iterator>(a: T::Item) { a«»; }", Some("Item")),
        ("let a = unknown(); a«»;", None),
        ("unknown().get«»();", None),
        ("m«»::other();", None),
        ("trait P«» {}", None),
    ];
    for (body, expected) in cases {
        let draft = [ITEMS, "fn f() { ", body, " }"].concat();
        let saved = draft.replace(['«', '»'], "");
        let found = ask(&saved, &draft, |drafts, draft| drafts.types(draft));
        let names = found.map(|found| {
            let last = |of: &Defined| of.path.rsplit("::").next().unwrap_or_default().to_owned();
            found.iter().map(last).collect::<Vec<_>>().join(" ")
        });
        assert_eq!(names.as_deref(), expected, "{body}");
    }
}
