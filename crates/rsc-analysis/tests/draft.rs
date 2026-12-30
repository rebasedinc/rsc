//! What an editor can ask about a function while a person writes it. `«` and `»` mark the name at the cursor. Each
//! answer follows from the rules of the language, written by hand.

use rsc_analysis::{
    Source,
    draft::{Called, Defined, Draft, Drafts, File, Named, Spot, What, code},
    outline,
    store::{Places, Store},
    typed,
};
use rsc_resolve::{Input, expand::Expanded};
use rsc_syntax::{Edition, OwnedRevision, parse};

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
    include!(\"more.rs\");
";
/// The file that the crate includes.
const MORE: &str = "fn more(size: u8) {}";

/// The crate `other`, which the cases can name.
const OTHER: &str = "
    pub mod deep { pub struct Buried; pub struct Cave; }
    pub use deep::{Buried, Cave as Grotto};
    pub mod prelude { pub use crate::Buried; pub struct Early; }
    #[doc(hidden)] pub struct Internal;
    struct Private;
    #[macro_export] macro_rules! other_call { () => {} }
";
/// The crate `again`, which the cases can name too.
const AGAIN: &str = "pub use other;";

fn cfg(key: &str, value: Option<&str>) -> Option<bool> {
    Some(key == "target_pointer_width" && value == Some("64"))
}

/// The text before the name at the cursor, the name and the text after it.
fn split(marked: &str) -> (&str, &str, &str) {
    let (before, rest) = marked.split_once('«').expect("a start mark");
    let (typed, after) = rest.split_once('»').expect("an end mark");
    (before, typed, after)
}

/// The draft of a marked text.
fn draft<T>(marked: &str, take: impl FnOnce(&Draft<'_>) -> T) -> T {
    let (before, typed, after) = split(marked);
    let cursor = before.len()..before.len() + typed.len();
    let text = [before, typed, after].concat();
    Draft::read("lib.rs", File::Text(&text, EDITION), cursor, &cfg, |draft, _| {
        take(draft)
    })
    .expect("a draft")
}

/// Read a crate from its root file. It takes the macros of other crates from `store`.
fn read<T>(name: &str, text: &[u8], crates: &[&str], store: &Store, ask: impl FnOnce(&Source<'_>) -> T) -> T {
    let input = Input {
        edition: EDITION,
        crates,
        cfg: &cfg,
    };
    let load = |path: &str| match path {
        "lib.rs" => Some(text),
        "more.rs" => Some(MORE.as_bytes()),
        _ => None,
    };
    let expanded = Expanded::read(name, "lib.rs", input, store, load, || false).expect("a crate");
    ask(&Source::new(&expanded.facts()))
}

/// The two dependencies of a draft. Only `again` needs `other`.
fn linked() -> Store {
    let mut store = Store::standard();
    for (name, text, crates) in [("other", OTHER, &[][..]), ("again", AGAIN, &["other"])] {
        let record = |source: &Source<'_>| typed::record(name, source, store.clone()).expect("a record");
        let record = read(name, text.as_bytes(), crates, &store, record);
        let load = &mut |of: &str| (of == name).then_some(record.types.as_slice());
        let root = store.load(name, load).expect("a crate");
        store.know(&format!("crate {name}"), root);
    }
    store
}

/// Ask about a marked draft of a file. The definitions come from its saved text.
fn ask<T>(saved: &str, marked: &str, question: impl FnOnce(&mut Drafts<'_>, &Draft<'_>) -> T) -> T {
    let store = linked();
    let saved = outline(saved.as_bytes(), &code(&parse(saved.as_bytes(), EDITION)));
    read("case", &saved, &["again", "other"], &store, |source| {
        draft(marked, |draft| {
            question(&mut Drafts::new(source, store.clone(), &cfg), draft)
        })
    })
}

/// The names of a list with the typed letters, in their alphabetical order. A `=` stands behind a name whose value fits,
/// a `!` behind the name of the place, a `~` behind a name that the code after it does not take, and the import of its
/// trait behind a method. The methods that each type has are left out.
fn members(saved: &str, marked: &str) -> Option<String> {
    let (_, typed, _) = split(marked);
    let wanted = |name: &str| name.contains(typed);
    let far = |name: &str| (!typed.is_empty() && wanted(name)).then_some(0);
    let offers = ask(saved, marked, |drafts, draft| drafts.offers(draft, &wanted, &far))?;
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
            let (fits, named, suits) = (mark(o.fits, "="), mark(o.named, "!"), mark(!o.suits, "~"));
            format!("{}{fits}{named}{suits}{import}", o.name)
        })
        .collect();
    names.sort();
    Some(names.join(" "))
}

/// The names of a list without a path that hold the typed letters, the nearest one first: each with what it names, its path
/// or its type, and the path of its import. The definitions come from the outline of the draft.
fn scoped(marked: &str) -> String {
    let (_, typed, _) = split(marked);
    let wanted = |name: &str| name.contains(typed);
    let far = |name: &str| (!typed.is_empty() && name.starts_with(typed)).then_some(0);
    let offers = draft(marked, |draft| {
        let store = linked();
        read(
            "case",
            draft.outline().expect("a whole file"),
            &["again", "other"],
            &store,
            |source| Drafts::new(source, store.clone(), &cfg).offers(draft, &wanted, &far),
        )
    });
    let names = offers.into_iter().flatten().map(|o| {
        let what = match o.what {
            What::Item(kind) => format!("{kind:?}"),
            what => format!("{what:?}"),
        };
        let import = o.import.map(|path| format!(" ({path})")).unwrap_or_default();
        format!("{} {what} {}{import}", o.name, o.path).trim_end().to_owned()
    });
    names.collect::<Vec<_>>().join(", ")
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
        draft(marked, |d| {
            assert_eq!(d.outline(), expected.map(str::as_bytes), "{marked}")
        });
    }
}

/// A cursor must name a valid byte range. A reversed range used to duplicate part of the draft.
#[test]
fn invalid_cursor() {
    let text = "fn café() {}";
    let end = text.find('é').expect("multibyte name") + 'é'.len_utf8();
    let revision = OwnedRevision::new(text.as_bytes().to_vec(), EDITION);
    for range in [end..end - 2, end - 1..end, end..text.len() + 1] {
        assert!(Draft::read("lib.rs", File::Text(text, EDITION), range.clone(), &cfg, |_, _| ()).is_none());
        assert!(Draft::read("lib.rs", File::Revision(&revision), range, &cfg, |_, _| ()).is_none());
    }
    let invalid = OwnedRevision::new(vec![0xff], EDITION);
    assert!(Draft::read("lib.rs", File::Revision(&invalid), 0..0, &cfg, |_, _| ()).is_none());
}

/// Mask only the conditions around this cursor. Reusing the first cursor's text would reveal a sibling or
/// move the second cursor after the multibyte attribute.
#[test]
fn hidden_cursors() {
    let outer = "#[cfg(windows)]";
    let inner = "#[cfg(os = \"é\")]";
    let source = format!("{outer} mod m {{ {inner} fn f() {{ café.left }} {inner} fn g() {{ café.right }} }}");
    let revision = OwnedRevision::new(source.as_bytes().to_vec(), EDITION);
    for name in ["left", "right"] {
        let at = source.find(name).unwrap();
        let attribute = source.get(..at).unwrap().rfind(inner).unwrap();
        let mut expected = source.clone();
        expected.replace_range(..outer.len(), &" ".repeat(outer.len()));
        expected.replace_range(attribute..attribute + inner.len(), &" ".repeat(inner.len()));
        for len in [0, name.len()] {
            let range = at + name.len() - len..at + name.len();
            let mut text = expected.clone();
            if len != 0 {
                text.replace_range(range.clone(), "__at_the_cursor");
            }
            Draft::read("lib.rs", File::Revision(&revision), range.clone(), &cfg, |_, tree| {
                assert_eq!(tree, &parse(text.as_bytes(), EDITION));
            })
            .unwrap();
            Draft::read(
                "lib.rs",
                File::Revision(&revision),
                range.clone(),
                &|_, _| Some(true),
                |_, tree| {
                    let mut enabled = source.clone();
                    if len != 0 {
                        enabled.replace_range(range, "__at_the_cursor");
                    }
                    assert_eq!(tree, &parse(enabled.as_bytes(), EDITION));
                },
            )
            .unwrap();
        }
    }
}

/// A temporary cursor edit must preserve the base revision. A stale grammar or an edit across recovery
/// can change a diagnostic, a source position or the type of the receiver.
#[test]
fn revision_edits() {
    let mut base = OwnedRevision::new(Vec::new(), EDITION);
    for body in ["s.«is_»;", "s.«»", "own!(s.«is_»);", "if s.«»", "s.«is_»\n let x = 1;"] {
        let marked = format!("{ITEMS}fn f(s: S) {{ {body} }}");
        let (before, typed, after) = split(&marked);
        let cursor = before.len()..before.len() + typed.len();
        let source = [before, typed, after].concat();
        base = base.update(source.as_bytes().to_vec());
        let semi = if after.starts_with('\n') { ";" } else { "" };
        let edited = [before, "__at_the_cursor", semi, after].concat();
        ask(&source, &marked, |drafts, fresh| {
            let wanted = |name: &str| name == "is_ok";
            let expected = drafts.offers(fresh, &wanted, &|_| None).expect("method");
            assert_eq!(expected.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["is_ok"]);
            Draft::read("lib.rs", File::Revision(&base), cursor, &cfg, |draft, tree| {
                assert_eq!(tree, &parse(edited.as_bytes(), EDITION), "{body}");
                assert_eq!(draft.outline(), fresh.outline());
                assert_eq!(drafts.offers(draft, &wanted, &|_| None), Some(expected));
            })
            .unwrap();
        });
        assert_eq!(base.tree(), parse(source.as_bytes(), EDITION));
    }
    let expr = OwnedRevision::expression(b"f()".to_vec(), EDITION);
    Draft::read("lib.rs", File::Revision(&expr), 3..3, &cfg, |_, tree| {
        assert_eq!(tree, &parse(b"f()", EDITION));
    })
    .unwrap();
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
        // The cursor replaces a longer name. The original end can be past the end of the shortened item.
        (
            "let mut café = [1u8]; café.«select_nth_unstable_by_key»();",
            Some("select_nth_unstable_by_key"),
        ),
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
        // A path of modules, also in the groups of a `use` item. Only a variant follows an enum there.
        ("m::«»;", Some("Far Private")),
        ("self::m::«F»::far;", Some("Far")),
        ("mod n { fn g() { super::«tak»; } }", Some("takes")),
        ("mod n { fn g() { super::super::«tak»; } }", None),
        ("use m::«»;", Some("Far Private")),
        ("use crate::{E::«», m};", Some("One Two")),
        ("use crate::{m::{Far, Private}, E /* path */ ::«»};", Some("One Two")),
        ("let s = S::new(1); s. /* method */ «is_»;", Some("is_ok")),
        ("use std::{mem, collections::{HashMap, «BTreeS»}};", Some("BTreeSet")),
        ("use ::std::collections::«BTreeS»;", Some("BTreeSet")),
        ("let a = ::«»;", Some("again core other std")),
        // The fields that a struct expression or a pattern does not have yet.
        ("S { ok: true, «» };", Some("a")),
        ("S { «» };", Some("a ok")),
        ("let S { a, «» } = S::new(1);", Some("ok")),
        ("let p: m::Private; let m::Private { «» } = p;", Some("shown")),
        // The code after the name takes a function, a macro or a type.
        ("let s = S::new(1); s.«»();", Some("a~ is_ok ok~")),
        ("«own»!();", Some("own")),
        ("«take»!();", Some("takes~")),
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
        ("unknown::«»;", None),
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
        ("E::One.«deref»;", "deref (std::ops::Deref)"),
        ("[1u8].«iter»;", "into_iter iter iter_mut"),
    ];
    for (body, expected) in cases {
        let draft = [ITEMS, "fn f() { ", body, " }"].concat();
        let found = members(&draft.replace(['«', '»'], ""), &draft);
        assert_eq!(found.as_deref(), Some(expected), "{body}");
    }
}

/// Only the first 100 usable imports belong in the list. A hidden trait, a missing impl or a method in scope
/// must not displace the last usable method.
#[test]
fn method_import_limit() {
    let methods: String = (1..=101).map(|i| format!("fn pick{i}(&self) {{}}")).collect();
    let marked = format!(
        "struct S; impl S {{ fn pick0(&self) {{}} }}
         mod m {{
             trait Hidden {{ fn hidden(&self) {{}} }} impl Hidden for super::S {{}}
             pub trait Other {{ fn other(&self) {{}} }}
             pub trait Choices {{ fn pick0(&self) {{}} {methods} }} impl Choices for super::S {{}}
         }}
         fn f(s: S) {{ s.«pick»; }}"
    );
    ask(&marked.replace(['«', '»'], ""), &marked, |drafts, draft| {
        for count in 99..=101 {
            // Each distant method needs one score. A method in scope needs none.
            let scores = [const { std::cell::Cell::new(0) }; 102];
            let far = |name: &str| {
                if matches!(name, "other" | "hidden") {
                    return Some(0);
                }
                let i: usize = name.strip_prefix("pick")?.parse().ok()?;
                scores[i].set(scores[i].get() + 1);
                (i <= count).then_some(i)
            };
            let offers = drafts.offers(draft, &|name| name == "pick0", &far).expect("methods");
            assert_eq!(scores[0].get(), 0);
            assert!(scores[1..].iter().all(|score| score.get() == 1));
            let methods = offers.into_iter().map(|o| (o.name, o.import));
            let near = [("pick0".to_owned(), None)];
            let imports = (1..=count.min(100)).map(|i| (format!("pick{i}"), Some("crate::m::Choices".to_owned())));
            assert!(methods.eq(near.into_iter().chain(imports)), "{count} candidates");
        }
    });
}

/// Contract: a name without a path completes to what the compiler finds there: the locals, the items of each block and of
/// the module, the macros, the crates, the prelude and the primitive types. The nearest one hides the others of its
/// namespace. Defect: the editor offers a name that the code cannot use, or it misses one.
#[test]
fn scopes() {
    let items = "
        fn leaf() -> u8 { 0 }
        macro_rules! leaf { () => {} }
        mod leaf {
            pub(super) const LEAF: u8 = 1;
            const OWN: u8 = 1;
            pub mod below { pub struct Leaves; pub struct Lost; }
        }
        use leaf::below::{Leaves as Twig, *};
    ";
    let cases = [
        // A local hides the function, but not the module and the macro.
        (
            "fn f(leaf: bool) { let leaf = 1u8; { let leaf = 'c'; } «leaf»; }",
            "leaf Local u8, leaf Mod crate::leaf, leaf Macro crate::leaf",
        ),
        (
            "fn f() { «leaf»; let leaf = 1u8; }",
            "leaf Mod crate::leaf, leaf Fn crate::leaf, leaf Macro crate::leaf",
        ),
        // The two dots of a range do not start a member path.
        ("fn f(until: usize) { let _ = 0..«until»; }", "until Local usize"),
        // An item of a block hides that of the module.
        (
            "fn f() { { const Twig: u8 = 1; «Twig»; } }",
            "Twig Const crate::Twig, Twig Struct crate::leaf::below::Leaves",
        ),
        // The names of an import, and of each public item behind a glob import.
        ("fn f() { «Lea»; }", "Leaves Struct crate::leaf::below::Leaves"),
        (
            "mod n { use super::leaf::*; fn f() { «LEAF»; } }",
            "LEAF Const crate::leaf::LEAF",
        ),
        ("mod n { use super::leaf::*; fn f() { «OWN»; } }", ""),
        (
            "use std::collections::*; fn f() { «HashMap»; }",
            "HashMap Struct std::collections::hash::map::HashMap",
        ),
        // The parameters of an `impl` reach its members, and no other item in them.
        (
            "impl<OneOf> Of<OneOf> { fn f<TwoOf>(a: «eOf», b: TwoOf) {} }",
            "OneOf Generic",
        ),
        (
            "impl<OneOf> Of<OneOf> { fn f<TwoOf>(a: «oOf», b: TwoOf) {} }",
            "TwoOf Generic",
        ),
        ("fn f<OneOf>() { fn g(a: «OneOf») {} }", ""),
        (
            "struct Pair<OneOf, TwoOf> { one: OneOf, two: «TwoOf» }",
            "TwoOf Generic",
        ),
        ("impl Twig { fn f(&self) { «Self» } }", "Self Keyword"),
        ("impl Twig { fn f(&self) { fn g() { «Self» } } }", ""),
        // The prelude, the crates and the primitive types.
        ("fn f() { «Som»; }", "Some Variant core::option::Option::Some"),
        ("fn f() { «bool»; }", "bool Primitive"),
        ("fn f() { «f1»; }", ""),
        ("fn f() { «core»; }", "core Crate core"),
        ("fn f() { «proc_macro»; }", ""),
        (
            "extern crate proc_macro; fn f() { «proc_macro»; }",
            "proc_macro Mod proc_macro",
        ),
        (
            "fn f() { «unreach»!(); }",
            "unreachable Macro core::macros::unreachable",
        ),
    ];
    for (own, expected) in cases {
        assert_eq!(scoped(&[items, own].concat()), expected, "{own}");
    }
}

/// Contract: a name out of scope has the shortest path that the code can import, and a name in scope has none. Defect: the
/// import names a private item or a private module, or the file already has it.
#[test]
fn paths() {
    let items = "
        mod m {
            pub struct Deep;
            struct DeepOwn;
            pub(super) fn deeply() {}
            mod inner { pub struct Deeper; pub struct Kept; }
            pub use inner::Deeper;
            use inner::Kept as DeepKept;
        }
        #[macro_export] macro_rules! deepest { () => {} }
    ";
    let cases = [
        (
            "fn f() { «Deep»; }",
            "Deep Struct crate::m::Deep (crate::m::Deep), Deeper Struct crate::m::inner::Deeper (crate::m::Deeper)",
        ),
        ("fn f() { «deepl»; }", "deeply Fn crate::m::deeply (crate::m::deeply)"),
        ("fn f() { «Kept»; }", ""),
        (
            "use m::Deep; fn f() { «Deep»; }",
            "Deep Struct crate::m::Deep, Deeper Struct crate::m::inner::Deeper (crate::m::Deeper)",
        ),
        // A module that has the next name of the path.
        (
            "mod fmt { pub struct Page; } mod n { fn f() { «fmt»::Page; } }",
            "fmt Mod crate::fmt (crate::fmt)",
        ),
        (
            "mod fmt { pub struct Page; } mod n { fn f() { «fmt»::Debug; } }",
            "fmt Mod alloc::fmt (std::fmt)",
        ),
        // The next name can come from a glob in the local module.
        (
            "mod pages { pub use other::deep::*; } mod n { fn f() { «pages»::Cave; } }",
            "pages Mod crate::pages (crate::pages)",
        ),
        // The module of a function has no path.
        ("fn g() { pub mod n { pub struct Apart; } } fn f() { «Apart»; }", ""),
        (
            "fn f() { «HashMap»; }",
            "HashMap Struct std::collections::hash::map::HashMap (std::collections::HashMap)",
        ),
        (
            "use std::collections::HashMap; fn f() { «HashMap»; }",
            "HashMap Struct std::collections::hash::map::HashMap",
        ),
        (
            "fn f() { «Duratio»; }",
            "Duration Struct core::time::Duration (std::time::Duration)",
        ),
        // The crate `again` has a longer path to each item of `other`. An item that the documentation hides has no path.
        (
            "fn f() { «Buried»; }",
            "Buried Struct other::deep::Buried (other::Buried)",
        ),
        // Each name of an item has its own path.
        (
            "fn f() { «Grotto»; }",
            "Grotto Struct other::deep::Cave (other::Grotto)",
        ),
        (
            "fn f() { «Cave»; }",
            "Cave Struct other::deep::Cave (other::deep::Cave)",
        ),
        (
            "fn f() { «Early»; }",
            "Early Struct other::prelude::Early (other::prelude::Early)",
        ),
        ("fn f() { «Internal»; }", ""),
        ("fn f() { «Private»; }", ""),
        (
            "fn f() { «other_c»!(); }",
            "other_call Macro other::other_call (other::other_call)",
        ),
        // No import helps a `use` item, an attribute or a visibility.
        ("use «HashMap»;", ""),
        ("#[«HashMap»] fn f() {}", ""),
        ("pub(in «Deep») fn f() {}", ""),
    ];
    for (own, expected) in cases {
        assert_eq!(scoped(&[items, own].concat()), expected, "{own}");
    }
    let expected = "Duration Struct core::time::Duration (core::time::Duration)";
    assert_eq!(scoped("#![no_std] fn f() { «Duratio»; }"), expected);
}

/// The best import can occur last. Two names of one definition must take only one place at the limit.
#[test]
fn ranked_imports() {
    let items: String = (0..=101).map(|i| format!("pub struct Pick{i:03};")).collect();
    let marked =
        format!("mod a {{ {items} }} mod b {{ pub use super::a::Pick000 as Pick000Alias; }} fn f() {{ «Pick»; }}");
    ask(&marked.replace(['«', '»'], ""), &marked, |drafts, draft| {
        for alias in [false, true] {
            let far = |name: &str| {
                let first = name == "Pick101" || alias && name == "Pick000Alias";
                name.starts_with("Pick").then_some(usize::from(!first))
            };
            let found = drafts.offers(draft, &|_| false, &far).expect("imports");
            let first = if alias {
                ["crate::b::Pick000Alias", "crate::a::Pick101"]
            } else {
                ["crate::a::Pick101", "crate::a::Pick000"]
            };
            let expected = first
                .map(String::from)
                .into_iter()
                .chain((1..99).map(|i| format!("crate::a::Pick{i:03}")));
            assert!(found.into_iter().map(|offer| offer.import).eq(expected.map(Some)));
        }
    });
}

/// Two readers can share definitions and have different imports. A path from the previous reader can
/// name an unavailable crate or hide an alias that the current reader can import.
#[test]
fn shared_imports() {
    let store = linked();
    let reader = store.clone();
    let root = store.known("crate other");
    assert!(std::ptr::eq(store.def(root), reader.def(root)));
    draft("fn f() { «Grotto»; }", |draft| {
        let saved = draft.outline().expect("an outline");
        let imports = |store: &Store, crates: &[&str]| {
            read("case", saved, crates, store, |source| {
                let mut drafts = Drafts::new(source, store.clone(), &cfg);
                let far = |name: &str| (name == "Grotto").then_some(0);
                let offers = drafts.offers(draft, &|_| false, &far).expect("a list");
                offers.into_iter().filter_map(|offer| offer.import).collect::<Vec<_>>()
            })
        };
        assert_eq!(imports(&store, &["other", "again"]), ["other::Grotto"]);
        assert_eq!(imports(&reader, &["again"]), ["again::other::Grotto"]);
        assert!(imports(&reader, &[]).is_empty());
        assert_eq!(imports(&store, &["other", "again"]), ["other::Grotto"]);
    });
}

/// Contract: code that a `cfg` attribute removes from the crate has the names that it has with the attribute gone. Defect:
/// a person who writes the code of another platform gets no list.
#[test]
fn other_platforms() {
    let cases = [
        ("#[cfg(windows)] fn f(s: S) { s.«» }", "a is_ok ok"),
        (
            "#[cfg(windows)] mod w { use super::S; fn f(s: S) { s.«» } }",
            "a is_ok ok",
        ),
        ("fn f(s: S) { #[cfg(windows)] { s.«» } }", "a is_ok ok"),
        ("fn f(s: S) { #[cfg(windows)] s.«»; }", "a is_ok ok"),
        (
            "#[cfg(windows)] fn f(s: S) { #[cfg(windows)] let x = s.«»; }",
            "a is_ok ok",
        ),
    ];
    for (own, expected) in cases {
        let marked = [ITEMS, own].concat();
        draft(&marked, |draft| {
            let host = str::from_utf8(draft.outline().expect("a whole file")).expect("a text");
            assert_eq!(members(host, &marked).as_deref(), Some(expected), "{own}");
        });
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

/// Contract: the definitions of the saved text answer the head of an item that a person writes now, and no other change of
/// the outline. Defect: the editor reads the whole crate again at each letter of a signature, or a list has old names.
#[test]
fn open_items() {
    let saved = "struct S; fn f() { 1; } mod m { fn g() {} }";
    let outline = outline(saved.as_bytes(), &code(&parse(saved.as_bytes(), EDITION)));
    let cases = [
        ("struct S; fn f() { «S» } mod m { fn g() {} }", true),
        (
            "struct S; fn f() { 1; } mod m { fn g() { let a = 1; let b = 2; let c = 3; let d = 4; «S» } }",
            true,
        ),
        ("struct S; fn f(s: «S») { 1; } mod m { fn g() {} }", true),
        (
            "struct S; fn f() { let café = 3; } mod m { fn g(s: «S») { café; } }",
            true,
        ),
        (
            "struct S; fn f() { let café = 3; } mod m { fn g(s: «S») { café; } fn h() {} }",
            false,
        ),
        ("struct S; fn f() { 1; } fn new(s: «S») mod m { fn g() {} }", true),
        ("struct S; fn f() { 1; } mod m { fn g() {} const A: «S» }", true),
        ("struct New; fn f(s: «S») { 1; } mod m { fn g() {} }", false),
        ("struct S; fn f(s: «S») { 1; } mod m { fn g(a: u8) {} }", false),
        ("struct S; fn f(a: u8) { «S» } mod m { fn g() {} }", false),
    ];
    for (marked, expected) in cases {
        assert_eq!(draft(marked, |d| d.continues(&outline)), expected, "{marked}");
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
        let next = [ITEMS, case].concat();
        let names = ask(&saved, &before, |drafts, draft| {
            drafts.offers(draft, &|_| true, &|_| None).expect("the type is known");
            self::draft(&next, |next| {
                drafts.offers(next, &|name| name.contains("ok"), &|_| None)
            })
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
        ("more(«»)", Some(("crate::more", false, 0))),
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
        if let Some(Spot::Crate(file, at)) = called.callee.and_then(|callee| callee.place) {
            let own = if name == Some("more") {
                ("more.rs", MORE.as_bytes())
            } else {
                ("lib.rs", &outline[..])
            };
            assert_eq!(file, own.0, "{body}");
            assert!(own.1[at..].starts_with(name.unwrap_or("?").as_bytes()), "{body}");
        }
    }
}

/// Contract: each local of a function has the type that rustc prints for it, and its place is that of its name. A type
/// that is not known has no text. Defect: a hint of the editor shows another type.
#[test]
fn locals() {
    let cases = [
        ("let a = 1u8; let b = &S::new(a);", "a: u8, b: &S"),
        // The end of the module passes both item heads. Their starts still map to different definitions.
        (
            "mod n { pub fn one() -> u8 { 1 } pub fn two() -> bool { true } } let a = n::one(); let b = n::two();",
            "a: u8, b: bool",
        ),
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

/// Contract: a name of the code names the definition that rustc finds for it, with the place of its own name, or the
/// local with its type. A name that needs an unknown type names nothing. Defect: "go to definition" opens another item
/// after an edit that nobody saved.
#[test]
fn named() {
    let other = read("other", OTHER.as_bytes(), &[], &Store::standard(), |source| {
        let record = typed::record("other", source, Store::standard()).expect("a record");
        Places::read(record.places).expect("the places of other")
    });
    let cases = [
        // The items of the crate: the path, then the text at the place.
        ("takes«»(1);", Some(("crate::takes", "takes(size"))),
        ("let a = takes«»;", Some(("crate::takes", "takes(size"))),
        ("m«»::other();", Some(("crate::m", "m {"))),
        ("S«»::new(1);", Some(("crate::S", "S { a"))),
        ("S::new«»(1);", Some(("crate::S::new", "new(size"))),
        ("S::ONE«»;", Some(("crate::S::ONE", "ONE: S"))),
        ("S::new(1).is_ok«»();", Some(("crate::S::is_ok", "is_ok(&self"))),
        ("S::new(1).a«»;", Some(("crate::S::a", "a: u8, ok"))),
        ("E::One.ok«»;", Some(("crate::S::ok", "ok: bool }"))),
        ("Of(1).0«»;", Some(("crate::Of::0", "T);"))),
        ("S { a«»: 1, ok: true };", Some(("crate::S::a", "a: u8, ok"))),
        (
            "let S { ok«»: yes, .. } = S::ONE;",
            Some(("crate::S::ok", "ok: bool }")),
        ),
        ("if let E::Two«»(1) = E::One {}", Some(("crate::E::Two", "Two(u8)"))),
        (
            "use E::*; match E::One { One«» => {} _ => {} }",
            Some(("crate::E::One", "One, Two")),
        ),
        (
            "impl E { fn g(&self) { match self { Self::One«» => {} _ => {} } } }",
            Some(("crate::E::One", "One, Two")),
        ),
        (
            "impl m::Far for E { fn far(&self) { Self::Two«»(1); } }",
            Some(("crate::E::Two", "Two(u8)")),
        ),
        ("impl S { fn g(&self) { Self::ok«»; } }", None),
        ("let a: Of«»<u8>;", Some(("crate::Of", "Of<T>(T)"))),
        ("let a: Option<S«»>;", Some(("crate::S", "S { a"))),
        ("impl S { fn g() { Self«»::new(1); } }", Some(("crate::S", "S { a"))),
        (
            "use m::Far; S::ONE.far«»();",
            Some(("crate::m::Far::far", "far(&self)")),
        ),
        ("fn g<T: m::Far«»>() {}", Some(("crate::m::Far", "Far { fn"))),
        ("fn g<T: Clone>(a: T«») {}", Some(("crate::g::T", "T: Clone"))),
        ("impl<T> Of<T> { fn g(a: T«») {} }", Some(("crate::Of::T", "T> Of<T>"))),
        ("own«»!();", Some(("crate::own", "own {"))),
        ("use m::Far«»;", Some(("crate::m::Far", "Far { fn"))),
        (
            "use m::{Private as Far, Far«» as Near};",
            Some(("crate::m::Far", "Far { fn")),
        ),
        ("struct P { p«»: u8 }", Some(("crate::P::p", "p: u8 }"))),
        ("enum P { One, Two«»(u8) }", Some(("crate::P::Two", "Two(u8) }"))),
        (
            "impl m::Far for E { fn far«»(&self) {} }",
            Some(("crate::m::Far::far", "far(&self)")),
        ),
        ("struct P«»;", Some(("crate::P", "P;"))),
        ("mod p { fn q«»() {} }", Some(("crate::p::q", "q()"))),
        ("trait P { fn p«»(); }", Some(("crate::P::p", "p();"))),
        ("impl E { fn p«»() {} }", Some(("crate::E::p", "p()"))),
        ("macro_rules! p«» { () => {} }", Some(("crate::p", "p {"))),
        (
            "const N: usize = 1; struct P<const M: usize>; let a: P<N«»>;",
            Some(("crate::N", "N: usize")),
        ),
        ("fn g<const M: usize>() { M«»; }", Some(("crate::g::M", "M: usize"))),
        ("fn g(a: &dyn m::Far«») {}", Some(("crate::m::Far", "Far { fn"))),
        ("fn g(a: impl m::Far«») {}", Some(("crate::m::Far", "Far { fn"))),
        ("let a = |b: S| b.a«»;", Some(("crate::S::a", "a: u8, ok"))),
        ("let a: <S as m::Far>::far«»;", None),
        (
            "<S as m::Far>::far«»(&S::ONE);",
            Some(("crate::m::Far::far", "far(&self)")),
        ),
        ("Of::<u8>::byte«»;", Some(("crate::Of::byte", "byte(&self)"))),
        ("assert!(S::new(1).ok«»);", Some(("crate::S::ok", "ok: bool }"))),
        // The items of other crates.
        ("other::Buried«»;", Some(("other::deep::Buried", "Buried; pub"))),
        ("use other::Grotto«»;", Some(("other::deep::Cave", "Cave; }"))),
        ("other«»::Buried;", Some(("other", "\n    pub mod deep"))),
        ("other::other_call«»!();", Some(("other::other_call", "other_call {"))),
        // The record of the standard library in the tests has no places.
        ("String«»::new();", Some(("alloc::string::String", ""))),
        ("std«»::mem::drop(1);", Some(("std", ""))),
        ("std::mem::drop«»(1);", Some(("core::mem::drop", ""))),
        ("\"\".rfind«»('a');", Some(("core::str::<impl str>::rfind", ""))),
        ("vec«»![1];", Some(("alloc::macros::vec", ""))),
        ("std::mem«»::drop(1);", Some(("core::mem", ""))),
        ("use std::process«»::{Command, Stdio};", Some(("std::process", ""))),
        ("use std::{fmt«»::Debug, mem};", Some(("alloc::fmt", ""))),
        ("use m::Far as Near«»;", Some(("crate::m::Far", "Far { fn"))),
        ("use {m::{Far«»}, std::mem};", Some(("crate::m::Far", "Far { fn"))),
        ("fn g(a: impl m::Far) { a«»; }", Some(("impl m::Far", "a: impl"))),
        (
            "fn g(a: impl Iterator<Item = u8>) { a«»; }",
            Some(("impl Iterator<Item = u8>", "a: impl")),
        ),
        ("fn g(a: &impl m::Far) { a«»; }", Some(("&impl m::Far", "a: &impl"))),
        (
            "fn g<T: Iterator>(a: T::Item«») {}",
            Some(("core::iter::traits::iterator::Iterator::Item", "")),
        ),
        // The locals: the type, then the text at the place.
        ("let a = 1u8; a«»;", Some(("u8", "a = 1u8"))),
        ("let a = 1u8; own!(a«»);", Some(("u8", "a = 1u8"))),
        ("let a = 1; S { a«», ok: true };", Some(("u8", "a = 1;"))),
        ("let a = 1u8; println!(\"{a«»}\");", Some(("u8", "a = 1u8"))),
        ("let a = unknown(); a«»;", Some(("", "a = unknown"))),
        // Nothing.
        ("unknown«»();", None),
        ("unknown().get«»();", None),
        ("S::ONE.unknown«»;", None),
        ("u8«»::MAX;", None),
    ];
    for (body, expected) in cases {
        let draft = [ITEMS, "fn f() { ", body, " }"].concat();
        let saved = draft.replace(['«', '»'], "");
        let found = ask(&saved, &draft, |drafts, draft| drafts.named(draft, false));
        let outline = outline(saved.as_bytes(), &code(&parse(saved.as_bytes(), EDITION)));
        // A place without an expected text has at least one letter.
        let length = expected.map_or(0, |(_, text)| text.len()).max(1);
        let shown = found.map(|named| match named {
            Named::Local(name, ty) => (ty.unwrap_or_default(), saved.as_bytes()[name.start..].to_vec()),
            Named::Item(Defined { path, place: at }, _) => {
                let text = match &at {
                    Some(Spot::Crate(file, at)) if file == "lib.rs" => &outline[*at..],
                    Some(Spot::Record(record, row)) if record == "other" => {
                        &OTHER.as_bytes()[other.find(*row).expect("a place").1..]
                    }
                    _ => b"",
                };
                (path, text.to_vec())
            }
        });
        let shown = shown.map(|(path, text)| {
            (
                path,
                String::from_utf8_lossy(&text[..length.min(text.len())]).into_owned(),
            )
        });
        let expected = expected.map(|(path, text)| (path.to_owned(), text.to_owned()));
        assert_eq!(shown, expected, "{body}");
    }
}
