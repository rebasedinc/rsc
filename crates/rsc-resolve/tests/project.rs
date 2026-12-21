//! Cross-unit controls for expansion, resolution and observed inputs.
use rsc_resolve::{
    Input, Namespace,
    expand::{Binding, Error, Failure, Host, Link, Project, Read, Role, Unit},
};
use rsc_syntax::{Edition, NodeKind as N};

struct Files<'s>(&'s [(&'s str, &'s str)]);

impl<'s> Host<'s> for Files<'s> {
    fn file(&self, _: &str, path: &str) -> Read<&'s [u8]> {
        Ok(self.0.iter().find(|(p, _)| *p == path).map(|(_, s)| s.as_bytes()))
    }
    fn env(&self, _: &str, _: &str) -> Read<&'s str> {
        Err(Failure::Unsupported)
    }
}

fn unit<'s>(key: &'s str, root: &'s str, links: &'s [Link<'s>]) -> Unit<'s> {
    Unit {
        key,
        root,
        links,
        role: Role::Target,
        target: "wasm32-unknown-unknown",
        input: Input {
            edition: Edition::E2024,
            crates: &[],
            cfg: &|k, v| Some(k == "feature" && v == Some("target")),
        },
    }
}

fn binding(project: &Project<'_>, key: &str, end: &str, ns: Namespace) -> Result<Binding, Error> {
    let facts = project.view(key).expect("unit").facts();
    let tree = facts.files().next().expect("root").1;
    for item in tree.root().child_nodes().filter(|n| n.kind() == N::Item) {
        if let Some(path) = item
            .descendants()
            .find(|n| n.kind() == N::Path && n.text().ends_with(end.as_bytes()))
        {
            return project.resolve(key, 0, item.range().start, path, ns);
        }
    }
    Err(Error::Definition)
}

const ORIGIN: &str = r#"
#[cfg(feature="host")] #[doc(hidden)] pub const PICK:u32=17;
#[cfg(feature="target")] #[doc(hidden)] pub const PICK:u32=31;
const SECRET:u32=43;
#[macro_export] macro_rules! helper {()=>{$crate::PICK}}
#[macro_export] macro_rules! read {()=>{$crate::helper!()}}
#[macro_export] macro_rules! hidden {()=>{$crate::SECRET}}
#[macro_export] macro_rules! old_expr {($x:expr)=>{1};($($x:tt)*)=>{2}}
"#;

const API: &[Link<'_>] = &[Link {
    name: "api",
    unit: "facade",
}];
const RENAMED: &[Link<'_>] = &[Link {
    name: "renamed",
    unit: "origin",
}];

/// Both crates must enable concatenation. The caller controls item syntax even for a discarded capture.
#[test]
fn expression_gates() {
    let defs = r#"
        #![cfg_attr(feature="target", feature(macro_metavar_expr_concat))]
        pub const KEY_RED:u8=7;
        #[macro_export] macro_rules! read { ($n:ident)=>{$crate::${concat(KEY_,$n)}} }
        #[macro_export] macro_rules! take { ($i:item)=>{} }
    "#;
    let source = r"
        #![feature(const_trait_impl,macro_metavar_expr_concat)]
        const KEY_RED:u8=13;
        const V:u8=api::get!(RED);
        api::take!{const impl<T: [const] F> F for (T,) {}}
    ";
    let units = [
        unit("origin", "origin.rs", &[]),
        unit("facade", "facade.rs", RENAMED),
        unit("user", "lib.rs", API),
    ];
    for (origin, caller, error) in [
        (defs.to_owned(), source.to_owned(), None),
        (defs.replace("target", "host"), source.to_owned(), Some("read")),
        (
            defs.to_owned(),
            source.replace(",macro_metavar_expr_concat", ""),
            Some("read"),
        ),
        (defs.to_owned(), source.replace("const_trait_impl,", ""), Some("gate")),
        (defs.to_owned(), source.replace("for (T,)", "for"), Some("syntax")),
    ] {
        let files = Files(&[
            ("origin.rs", &origin),
            ("facade.rs", "pub use renamed::{read as get,take};"),
            ("lib.rs", &caller),
        ]);
        let project = Project::read(&units, &files, || false).expect("project");
        let view = project.view("user").expect("user");
        let gaps = view.gaps().iter().map(|g| &g.reason).collect::<Vec<_>>();
        match error {
            None => assert_eq!(view.gaps(), &[]),
            Some("read") => {
                assert_eq!(gaps, [&Error::Feature("macro_metavar_expr_concat")]);
                continue;
            }
            Some("gate") => assert!(matches!(
                gaps.as_slice(),
                [Error::Fragment(
                    _,
                    _,
                    rsc_syntax::ParseError::RequiresFeature("const_trait_impl")
                )]
            )),
            _ => assert!(matches!(
                gaps.as_slice(),
                [Error::Fragment(_, _, rsc_syntax::ParseError::Expected(_))]
            )),
        }
        let provider = project.view("origin").expect("provider").slot();
        let key = binding(&project, "user", "KEY_RED", Namespace::Value).expect("constant");
        assert_eq!(key.source.unit, provider);
        let at = caller.find("!(RED)").expect("argument") + 2;
        let name = view.uses("lib.rs", 0, at).next().expect("combined name");
        assert_eq!(name.span.unit, provider);
        assert_eq!(origin.get(name.span.range.clone()), Some("${concat(KEY_,$n)}"));
        assert_eq!(name.step.contribution, rsc_resolve::expand::Contribution::Combined);
    }
}

/// Only opaque templates search their defining module. Captures still search the caller.
/// A re-export must preserve both scopes without exposing a private helper to direct calls.
#[test]
fn declaration_bindings() {
    for (mode, opaque) in [
        ("", true),
        ("opaque", true),
        ("semiopaque", false),
        ("transparent", false),
    ] {
        let attr = if mode.is_empty() {
            String::new()
        } else {
            format!(r#"#[rustc_macro_transparency="{mode}"]"#)
        };
        let defs = format!(
            r"
            #![feature(decl_macro,rustc_attrs)]
            pub mod defs {{
                const N:u8=7;
                macro h(){{7}}
                {attr} pub macro m($name:ident){{(h!(), $name!(), N)}}
            }}
        "
        );
        let files = Files(&[
            ("origin.rs", &defs),
            ("facade.rs", "pub use renamed::defs::m as get;"),
            (
                "lib.rs",
                "#![feature(decl_macro)] macro h(){13} const N:u8=13; const V:(u8,u8,u8)=api::get!(h); const BAD:u8=renamed::defs::h!();",
            ),
        ]);
        let links = [API[0], RENAMED[0]];
        let units = [
            unit("origin", "origin.rs", &[]),
            unit("facade", "facade.rs", RENAMED),
            unit("user", "lib.rs", &links),
        ];
        let project = Project::read(&units, &files, || false).expect("project");
        let view = project.view("user").expect("user");
        assert_eq!(view.gaps().len(), 1, "{mode} {:?}", view.gaps());
        assert_eq!(view.gaps()[0].reason, Error::Private("h".into()));
        let calls = view.calls();
        assert_eq!(calls.len(), 3);
        let origin = project.view("origin").expect("origin").slot();
        let expected = if opaque { origin } else { view.slot() };
        for (call, unit) in calls[1..].iter().zip([expected, view.slot()]) {
            assert_eq!(call.parent, Some(0));
            assert_eq!(call.definition.as_ref().expect("helper").unit, unit);
        }
        let value = binding(&project, "user", "N", Namespace::Value).expect("constant");
        assert_eq!(value.source.unit, expected, "{mode}");
    }
}

/// A template can call a private macro through an alias. A captured name cannot borrow that access.
#[test]
fn declaration_access() {
    let files = Files(&[
        (
            "origin.rs",
            r"
            #![feature(decl_macro)]
            pub mod defs {
                macro h(){7}
                macro_rules! old {()=>{11}}
                use old;
                pub macro ok(){($crate::defs::h!(), old!())}
                pub macro read($name:ident){$crate::defs::$name!()}
            }
        ",
        ),
        (
            "lib.rs",
            r"
            const V:(u8,u8)=renamed::defs::ok!();
            const BAD:u8=renamed::defs::read!(h);
            const OTHER:u8=renamed::defs::old!();
        ",
        ),
    ]);
    let units = [unit("origin", "origin.rs", &[]), unit("user", "lib.rs", RENAMED)];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("user").expect("user");
    let reasons = view.gaps().iter().map(|g| &g.reason).collect::<Vec<_>>();
    assert_eq!(reasons, [&Error::Private("h".into()), &Error::Private("old".into())]);
    let helpers = view
        .calls()
        .iter()
        .filter(|c| c.parent == Some(0))
        .map(|c| c.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(helpers, ["crate::defs::h", "old"]);
}

/// An attribute on a generated call precedes its path. Its tokens cannot choose the root of `$crate`.
#[test]
fn attributed_path() {
    let files = Files(&[
        (
            "origin.rs",
            r"
            #[macro_export] macro_rules! route { () => { #[cfg(all())] $crate::make!(); } }
            #[macro_export] macro_rules! make { () => { pub fn chosen(){} } }
        ",
        ),
        ("lib.rs", "renamed::route!();"),
    ]);
    let units = [unit("origin", "origin.rs", &[]), unit("user", "lib.rs", RENAMED)];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("user").expect("user");
    assert_eq!(view.gaps(), &[]);
    assert_eq!(
        view.calls()[1].definition.as_ref().expect("helper").unit,
        project.view("origin").expect("origin").slot()
    );
}

/// An alias and a re-export cannot redirect `$crate` or change the definition edition.
/// The two units share bytes and file numbers. Each must select its own configured binding.
#[test]
fn exported_rules() {
    let files = Files(&[
        ("origin.rs", ORIGIN),
        (
            "facade.rs",
            "pub use renamed::{read as get, hidden, old_expr}; pub const PICK:u32=67;",
        ),
        (
            "lib.rs",
            r"
            pub const PICK:u32=99;
            macro_rules! helper {()=>{71}}
            pub const READ:u32=api::get!();
            pub const OLD:u32=api::old_expr!(const { 3 });
            pub const BAD:u32=api::hidden!();
        ",
        ),
    ]);
    let mut origin = unit("origin", "origin.rs", &[]);
    origin.input.edition = Edition::E2021;
    let mut host = origin;
    host.key = "build-origin";
    host.input.cfg = &|k, v| Some(k == "feature" && v == Some("host"));
    let mut units = [
        unit("consumer", "lib.rs", API),
        unit("facade", "facade.rs", RENAMED),
        origin,
        unit(
            "build",
            "lib.rs",
            &[Link {
                name: "api",
                unit: "build-facade",
            }],
        ),
        unit(
            "build-facade",
            "facade.rs",
            &[Link {
                name: "renamed",
                unit: "build-origin",
            }],
        ),
        host,
    ];
    for u in &mut units[3..] {
        u.role = Role::Host;
        u.target = "aarch64-apple-darwin";
    }
    let project = Project::read(&units, &files, || false).expect("project");
    for (key, producer, feature) in [("consumer", "origin", "target"), ("build", "build-origin", "host")] {
        let view = project.view(key).expect("consumer");
        assert_eq!(view.gaps(), &[]);
        let edition = view
            .calls()
            .iter()
            .find(|c| c.name == "api::old_expr")
            .expect("old expr");
        assert_eq!(edition.arm, Some(1));
        let pick = binding(&project, key, "PICK", Namespace::Value).expect("exported constant");
        assert_eq!(pick.unit, producer);
        assert!(ORIGIN.get(pick.source.range).expect("constant").contains(feature));
        assert_eq!(
            binding(&project, key, "SECRET", Namespace::Value),
            Err(Error::Private("SECRET".into()))
        );
        let def = project.view(producer).expect("producer");
        let at = ORIGIN.find("::PICK").expect("helper") + 2;
        let uses: Vec<_> = view.uses_in("lib.rs", def.slot(), 0, at).collect();
        assert_eq!(uses.len(), 1);
        assert_eq!(project.unit(uses[0].span.unit).expect("source").key, producer);
        assert_eq!(view.calls()[uses[0].step.call].name, "crate::helper");
        assert_eq!(view.uses("lib.rs", 0, at).count(), 0);
    }
}

/// A malformed plan or a cancelled request must never expose the successfully loaded prefix.
#[test]
fn invalid_plan() {
    let files = Files(&[]);
    let first = unit("first", "lib.rs", API);
    let dep = unit("facade", "api.rs", &[]);
    let cycle = unit(
        "facade",
        "api.rs",
        &[Link {
            name: "first",
            unit: "first",
        }],
    );
    let links = [API[0], API[0]];
    let duplicate = unit("first", "lib.rs", &links);
    for units in [&[first][..], &[first, cycle], &[first, dep, dep], &[duplicate, dep]] {
        assert!(matches!(Project::read(units, &files, || false), Err(Error::Graph(_))));
    }
    assert!(matches!(
        Project::read(&[first, dep], &files, || true),
        Err(Error::Cancelled)
    ));
}

struct Generated {
    directory: Read<&'static str>,
    source: Read<&'static [u8]>,
}

const READ: &str = r#"
    include!(concat!(env!("OUT_DIR"), "/item.rs"));
    pub const READ:u32=GENERATED;
"#;

impl Host<'static> for Generated {
    fn file(&self, unit: &str, path: &str) -> Read<&'static [u8]> {
        assert_eq!(unit, "reader");
        match path {
            "src/lib.rs" => Ok(Some(READ.as_bytes())),
            "/one/item.rs" | "/two/item.rs" => self.source,
            _ => Err(Failure::Unsupported),
        }
    }
    fn env(&self, unit: &str, name: &str) -> Read<&'static str> {
        assert_eq!((unit, name), ("reader", "OUT_DIR"));
        self.directory
    }
}

/// A change of `OUT_DIR` must move the definition to the new file. Never reuse a previous success on failure.
#[test]
fn observed_inputs() {
    let units = [unit("reader", "src/lib.rs", &[])];
    for (directory, source) in [
        ("/one", "pub const GENERATED:u32=11;"),
        ("/two", "pub const GENERATED:u32=22;"),
    ] {
        let host = Generated {
            directory: Ok(Some(directory)),
            source: Ok(Some(source.as_bytes())),
        };
        let project = Project::read(&units, &host, || false).expect("generated file");
        let view = project.view("reader").expect("reader");
        assert_eq!(view.gaps(), &[]);
        let file = format!("{directory}/item.rs");
        assert_eq!(view.file_read(&file), Some(host.source));
        assert_eq!(view.env_read("OUT_DIR"), Some(host.directory));
        let target = binding(&project, "reader", "GENERATED", Namespace::Value).expect("included binding");
        assert_eq!(view.path(target.source.file), Some(file.as_str()));
        assert_eq!(source.get(target.source.range), Some(source));
        let used = view
            .uses(
                "src/lib.rs",
                target.source.file,
                source.find("GENERATED").expect("name"),
            )
            .next()
            .expect("use");
        assert_eq!(view.origin("src/lib.rs", used.range.start), Some(used));
        assert_eq!(
            view.calls().iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["env", "concat", "include"]
        );
        let revised = view
            .revised("src/lib.rs", b"include!(env!(\"UNKNOWN\"));", || false)
            .expect("fixed revision");
        assert_eq!(revised.env_read("UNKNOWN"), Some(Err(Failure::Unsupported)));
    }
    for (directory, source, want) in [
        (Ok(None), Ok(None), Error::Environment("OUT_DIR".into())),
        (
            Err(Failure::Denied),
            Ok(None),
            Error::Observation("OUT_DIR".into(), Failure::Denied),
        ),
        (Ok(Some("/one")), Ok(None), Error::Missing("/one/item.rs".into())),
        (
            Ok(Some("/one")),
            Err(Failure::Failed),
            Error::Observation("/one/item.rs".into(), Failure::Failed),
        ),
    ] {
        let project = Project::read(&units, &Generated { directory, source }, || false).expect("unavailable input");
        let view = project.view("reader").expect("reader");
        assert!(view.gaps().iter().any(|g| g.reason == want), "{:?}", view.gaps());
        assert_eq!(
            binding(&project, "reader", "GENERATED", Namespace::Value),
            Err(Error::Unresolved("GENERATED".into()))
        );
    }
}

/// Eager expansion must use the current scope. A shadowed `env!` cannot read the environment.
#[test]
fn eager_scope() {
    let files = Files(&[
        (
            "lib.rs",
            r#"
        macro_rules! env { ($key:literal)=>{ "folder" } }
        include!(concat!(env!("KEY"), r"/items.rs"));
        pub const READ:u32=FROM_FILE;
    "#,
        ),
        ("folder/items.rs", "pub const FROM_FILE:u32=7;"),
    ]);
    let project = Project::read(&[unit("u", "lib.rs", &[])], &files, || false).expect("eager");
    let view = project.view("u").expect("view");
    assert_eq!(view.gaps(), &[]);
    assert_eq!(view.env_read("KEY"), None);
    let found = binding(&project, "u", "FROM_FILE", Namespace::Value).expect("constant");
    assert_eq!(view.path(found.source.file), Some("folder/items.rs"));
}

/// The same library name can select different target sources. A lost source invalidates only its answers.
#[test]
fn library_source() {
    let units = [
        unit("core", "core.rs", &[]),
        unit(
            "user",
            "lib.rs",
            &[Link {
                name: "core",
                unit: "core",
            }],
        ),
    ];
    let source = r#"pub mod ffi { cfg_select! { feature="host" => { pub type Number = i64; } _ => { pub type Number = i32; } } }"#;
    let files = [
        (
            "lib.rs",
            "const LOCAL:u8=3; const X:u8=LOCAL; pub type Y=core::ffi::Number;",
        ),
        ("core.rs", source),
    ];
    for count in [2, 1, 2] {
        let project = Project::read(&units, &Files(&files[..count]), || false).expect("library");
        let result = binding(&project, "user", "Number", Namespace::Type);
        assert_eq!(
            binding(&project, "user", "LOCAL", Namespace::Value)
                .expect("local")
                .unit,
            "user"
        );
        if count == 1 {
            assert_eq!(result, Err(Error::Missing("core.rs".into())));
        } else {
            let found = result.expect("external type");
            assert_eq!(found.unit, "core");
            assert_eq!(source.get(found.source.range), Some("pub type Number = i32;"));
        }
    }
}

/// A missing module must explain a failed re-export without tainting a sibling definition.
#[test]
fn reexport_coverage() {
    let units = [
        unit("origin", "src/lib.rs", &[]),
        unit("facade", "facade.rs", RENAMED),
        unit("app", "main.rs", API),
    ];
    let files = [
        ("src/lib.rs", "pub mod inner; pub const OTHER:u32=21;"),
        (
            "facade.rs",
            "pub use renamed::inner::ITEM as GET; pub use renamed::OTHER;",
        ),
        (
            "main.rs",
            "use api::GET as RENAMED; const A:u32=RENAMED; const B:u32=api::OTHER;",
        ),
        ("src/inner.rs", "pub const ITEM:u32=42;"),
    ];
    for n in [4, 3, 4] {
        let project = Project::read(&units, &Files(&files[..n]), || false).expect("project");
        assert_eq!(
            binding(&project, "app", "OTHER", Namespace::Value)
                .expect("unrelated item")
                .unit,
            "origin"
        );
        let item = binding(&project, "app", "RENAMED", Namespace::Value);
        if n == 3 {
            let expected = Error::Missing("src/inner.rs".into());
            assert!(
                project
                    .view("app")
                    .expect("app")
                    .gaps()
                    .iter()
                    .any(|g| g.reason == expected)
            );
            assert_eq!(item, Err(expected));
        } else {
            let found = item.expect("resolved item");
            assert_eq!(found.unit, "origin");
            assert_eq!(
                project.view("origin").expect("origin").path(found.source.file),
                Some("src/inner.rs")
            );
        }
    }
}

/// String and byte observations must trace back to the file and to the argument of each eager call.
/// An alias named `include` must not turn a string observation into an inclusion of Rust source.
#[test]
fn combined_sources() {
    let root = r#"
        const TEXT:&str=include_str!(concat!("sub/", "value"));
        const BYTES:&[u8]=include_bytes!("sub/value");
        use core::include_str as include;
        const ALIAS:&str=include!("sub/value");
    "#;
    let files = Files(&[
        ("lib.rs", root),
        ("sub/value", "a\n\""),
        (
            "core.rs",
            "#[rustc_builtin_macro] #[macro_export] macro_rules! include_str { ($file:expr) => {{}} }",
        ),
    ]);
    let units = [
        unit("core", "core.rs", &[]),
        unit(
            "reader",
            "lib.rs",
            &[Link {
                name: "core",
                unit: "core",
            }],
        ),
    ];
    let project = Project::read(&units, &files, || false).expect("reader");
    let view = project.view("reader").expect("view");
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let source = facts.files().next().expect("root").1.source();
    let id = view.file("sub/value").expect("input");
    let outputs: Vec<_> = view.uses("lib.rs", id, 1).map(|o| &source[o.range]).collect();
    let string = br#""a\n\"""#.as_slice();
    assert_eq!(outputs, [string, br#"b"a\n\"""#.as_slice(), string]);
    let key = root.find("sub/").expect("concat argument");
    let text = view.uses("lib.rs", 0, key).next().expect("combined input");
    assert_eq!(&source[text.range], outputs[0]);
}

/// Both the extern declaration and the glob must retain the original unit of an exported rule.
#[test]
fn extern_glob() {
    let files = Files(&[
        ("producer.rs", ORIGIN),
        ("facade.rs", "extern crate renamed as imported; pub use imported::*;"),
        ("lib.rs", "use api::*; const PICK:u32=99; const VALUE:u32=read!();"),
    ]);
    let units = [
        unit("origin", "producer.rs", &[]),
        unit("facade", "facade.rs", RENAMED),
        unit("app", "lib.rs", API),
    ];
    let project = Project::read(&units, &files, || false).expect("project");
    assert_eq!(project.view("app").expect("app").gaps(), &[]);
    assert_eq!(
        binding(&project, "app", "PICK", Namespace::Value)
            .expect("constant")
            .unit,
        "origin"
    );
}

/// Only confirmed absence permits the alternate module path. A denial must not create a binding.
#[test]
fn alternate_module() {
    struct Missing(bool);
    impl Host<'static> for Missing {
        fn file(&self, _: &str, path: &str) -> Read<&'static [u8]> {
            match path {
                "lib.rs" => Ok(Some(b"mod child; const X:u8=child::VALUE;")),
                "child.rs" if self.0 => Err(Failure::Denied),
                "child/mod.rs" => Ok(Some(b"pub const VALUE:u8=3;")),
                _ => Ok(None),
            }
        }
        fn env(&self, _: &str, _: &str) -> Read<&'static str> {
            Err(Failure::Unsupported)
        }
    }
    for denied in [true, false] {
        let p = Project::read(&[unit("u", "lib.rs", &[])], &Missing(denied), || false).expect("unit");
        let found = binding(&p, "u", "VALUE", Namespace::Value);
        let view = p.view("u").expect("view");
        if denied {
            assert_eq!(view.file_read("child/mod.rs"), None);
            assert_eq!(found, Err(Error::Observation("child.rs".into(), Failure::Denied)));
        } else {
            assert_eq!(view.path(found.expect("alternative").source.file), Some("child/mod.rs"));
        }
    }
}

/// A bare branch is one expression. Splitting at a generic comma or dropping parentheses changes its value.
/// Preserve the selected argument's source and leave the other branch unexpanded.
#[test]
fn cfg_select_expressions() {
    let source = r#"
        const fn first<T: Copy, U: Copy>(a: T, _: U) -> T { a }
        macro_rules! pick {
            ($n:expr) => {
                cfg_select! {
                    any() => compile_error!("inactive"),
                    feature = "target" => first::<u8, u16>($n, 9),
                    _ => (4 + 5) * 2,
                }
            }
        }
        pub const ANSWER: u8 = pick!(7);
    "#;
    let files = Files(&[("lib.rs", source)]);
    let mut host = unit("host", "lib.rs", &[]);
    host.input.cfg = &|_, _| Some(false);
    let units = [host, unit("target", "lib.rs", &[])];
    let project = Project::read(&units, &files, || false).expect("project");
    for (key, expected, selected, inactive) in [
        ("target", "first::<u8,u16>((7),9)", "7);", "4 +"),
        ("host", "(4+5)*2", "4 +", "7);"),
    ] {
        let view = project.view(key).expect("view");
        assert_eq!(view.gaps(), &[]);
        let [_, call] = view.calls() else { panic!("two calls") };
        assert_eq!((call.name.as_str(), call.parent), ("cfg_select", Some(0)));
        let facts = view.facts();
        let tree = facts.files().next().expect("root").1;
        let item = tree.root().child_nodes().last().expect("constant");
        let text = std::str::from_utf8(item.text())
            .expect("source")
            .split_whitespace()
            .collect::<String>();
        assert!(text.ends_with(&format!("=(({expected}));")), "{text}");
        let at = source.find(selected).expect("selected input");
        let copies = view.uses("lib.rs", 0, at).collect::<Vec<_>>();
        let [copy] = &copies[..] else { panic!("selected token") };
        assert_eq!(copy.step.call, 1);
        assert_eq!(view.origin("lib.rs", copy.range.start).as_ref(), Some(copy));
        assert!(
            view.uses("lib.rs", 0, source.find(inactive).expect("inactive input"))
                .next()
                .is_none()
        );
    }
}

/// Braces delimit the output tokens. Keeping them hides the selected declaration in a nested block.
/// An earlier false condition can have an unbraced body.
/// A separate slot per token breaks the proof that an edit only removes the selected suffix.
#[test]
fn cfg_select_statements() {
    let source = r"
        fn answer(n: u8) -> u8 {
            cfg_select! { any() => unknown(), _ => { let local = n + 0; } }
            local
        }
    ";
    let files = Files(&[("lib.rs", source)]);
    let units = [unit("u", "lib.rs", &[])];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("u").expect("view");
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let tree = facts.files().next().expect("root").1;
    let block = tree
        .root()
        .descendants()
        .find(|n| n.kind() == N::Block)
        .expect("function body");
    let statement = block.child_nodes().next().expect("declaration");
    assert_eq!(statement.kind(), N::Statement);
    assert_eq!(
        std::str::from_utf8(statement.text())
            .expect("text")
            .split_whitespace()
            .collect::<String>(),
        "letlocal=n+0;"
    );
    let at = source.find("n + 0").expect("selected input");
    let step = |offset| view.uses("lib.rs", 0, offset).next().expect("copy").step;
    assert_eq!(step(at), step(at + 2));
    assert_eq!(step(at), step(at + 4));
    let edited = source.replace("n + 0", "n");
    let candidate = view.revised("lib.rs", edited.as_bytes(), || false).expect("revision");
    assert!(view.same_except(&candidate, "lib.rs", at + 1..at + 5));
}

/// A missing option must not select the wildcard. An exhausted list must not erase an item.
/// The compiler also checks the syntax of an inactive branch.
#[test]
fn cfg_select_failures() {
    use rsc_syntax::ParseError;
    for (src, reason) in [
        (
            "cfg_select!{any()=>1, _=>{fn f(){}}}",
            Error::Syntax(ParseError::Expected("item")),
        ),
        (
            "const V:u8=cfg_select!{all()=>1, invalid(a)=>2};",
            Error::Syntax(ParseError::Expected("configuration predicate")),
        ),
        ("const V:u8=cfg_select!{unknown=>1, _=>2};", Error::Configuration),
        ("cfg_select! { any() => { pub const V:u8=3; } }", Error::NoMatch),
        (
            "const V:u8=cfg_select!{all()=>1, _=>x + ,};",
            Error::Syntax(ParseError::Expected("expression")),
        ),
        (
            "const V:u8=cfg_select!{any()=>1 _=>2};",
            Error::Syntax(ParseError::Expected("cfg_select arm comma")),
        ),
    ] {
        let mut u = unit("u", "lib.rs", &[]);
        u.input.cfg = &|k, _| (k != "unknown").then_some(false);
        let files = Files(&[("lib.rs", src)]);
        let units = [u];
        let project = Project::read(&units, &files, || false).expect("project");
        let view = project.view("u").expect("view");
        assert_eq!(
            view.gaps().iter().map(|g| &g.reason).collect::<Vec<_>>(),
            [&reason],
            "{src}"
        );
        assert!(view.calls().is_empty());
    }
}

/// A macro on the right of a type alias must reach the type grammar.
/// Skipping aliases leaves the invocation intact. Comparing literal spellings selects the fallback.
#[test]
fn cfg_select_alias() {
    let source = r#"pub type Width = cfg_select! { false => u8, all(true, feature="\x74arget") => u16, _ => u32 };"#;
    let files = Files(&[("lib.rs", source)]);
    let units = [unit("u", "lib.rs", &[])];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("u").expect("view");
    assert_eq!(view.gaps(), &[]);
    let [call] = view.calls() else {
        panic!("one alias invocation")
    };
    assert_eq!(call.form, rsc_resolve::expand::Form::Type);
    let facts = view.facts();
    let ty = facts
        .files()
        .next()
        .expect("root")
        .1
        .root()
        .descendants()
        .find(|n| n.kind() == N::Type)
        .expect("type");
    assert_eq!(ty.text(), b"u16");
}

/// A prelude glob supplies unqualified names across modules. Treating it as an ordinary glob
/// leaks a qualified name and misses nested calls. Textual definitions and explicit imports win.
#[test]
fn prelude_scope() {
    let source = r"
        mod p {
            macro_rules! probe { () => {17} }
            pub(crate) use probe;
            macro_rules! hidden { () => {42} }
            use hidden;
        }
        #[prelude_import] use crate::alt::*;
        #[prelude_import] use crate::p::*;
        mod nested { pub const V:u32=probe!(); }
        mod local { macro_rules! probe { () => {31} } pub const V:u32=probe!(); }
        mod alt { macro_rules! other { () => {12} } pub(crate) use other; }
        mod direct { use crate::alt::other as probe; pub const V:u32=probe!(); }
        #[no_implicit_prelude] mod disabled { mod child { pub const V:u32=probe!(); } }
        mod excluded { #![no_implicit_prelude] pub const V:u32=probe!(); }
        pub const ROOT:u32=crate::probe!();
        pub const OLD:u32=crate::other!();
        pub const PRIVATE:u32=hidden!();
    ";
    let files = Files(&[("lib.rs", source)]);
    let units = [unit("u", "lib.rs", &[])];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("u").expect("view");
    let defs = view
        .calls()
        .iter()
        .map(|call| {
            source
                .get(call.definition.as_ref().expect("macro").range.clone())
                .expect("macro source")
        })
        .collect::<Vec<_>>();
    assert_eq!(
        defs,
        [
            "macro_rules! probe { () => {17} }",
            "macro_rules! probe { () => {31} }",
            "macro_rules! other { () => {12} }"
        ]
    );
    assert_eq!(
        view.gaps().iter().map(|g| &g.reason).collect::<Vec<_>>(),
        [
            &Error::Unresolved("probe".into()),
            &Error::Unresolved("probe".into()),
            &Error::Unresolved("crate::probe".into()),
            &Error::Unresolved("crate::other".into()),
            &Error::Unresolved("hidden".into()),
        ]
    );
}

/// Diagnostic attributes leave rules intact. A compiler marker replaces the body with an operation.
/// Compiling its documentation body would erase the assertion or use the wrong configuration.
#[test]
fn marked_macros() {
    let source = r#"
        #[macro_use] mod macros {
            #[rustc_diagnostic_item = "probe_macro"]
            #[allow_internal_unstable(edition_panic)]
            #[rustc_diagnostic_opaque]
            macro_rules! probe {
                ($v:expr) => { if $crate::cfg!(feature="target") { $crate::verify!($v); } }
            }
            mod builtins {
                #[rustc_builtin_macro] #[macro_export]
                macro_rules! cfg { ($($tt:tt)*) => {false} }
                #[rustc_builtin_macro(assert)] #[macro_export]
                macro_rules! verify { ($($tt:tt)*) => {()} }
            }
        }
        mod nested {
            macro_rules! verify { ($v:expr) => {9} }
            pub fn f(ok:bool) { probe!(ok); }
            const V:u8=verify!(false);
        }
    "#;
    let files = Files(&[("lib.rs", source)]);
    let units = [unit("u", "lib.rs", &[])];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("u").expect("view");
    let calls = view
        .calls()
        .iter()
        .map(|c| (c.name.as_str(), c.parent, c.arm))
        .collect::<Vec<_>>();
    assert_eq!(
        calls,
        [
            ("probe", None, Some(0)),
            ("verify", None, Some(0)),
            ("crate::cfg", Some(0), None)
        ]
    );
    let [gap] = view.gaps() else {
        panic!("one compiler operation")
    };
    assert_eq!(gap.name, "crate::verify");
    assert_eq!(gap.reason, Error::Unsupported("assert".into()));
    let facts = view.facts();
    let bytes = facts.files().next().expect("root").1.root().text();
    let produced = |call, value: &[u8]| {
        view.occurrences("lib.rs")
            .any(|o| o.step.call == call && &bytes[o.range] == value)
    };
    assert!(produced(2, b"true"));
    assert!(produced(1, b"9"));
    let input = source.find("ok);").expect("argument");
    let usage = view.uses("lib.rs", 0, input).next().expect("forwarded argument");
    assert_eq!(usage.step.call, 0);
    assert_eq!(&bytes[usage.range], b"ok");
}

/// A re-export changes the path but keeps the compiler operation and its defining unit.
/// Dispatch by spelling expands the placeholder body or loses an eager operand.
#[test]
fn linked_builtins() {
    let origin = r#"
        #[allow_internal_unsafe]
        #[cfg_attr(all(), rustc_builtin_macro(cfg))] #[macro_export]
        macro_rules! enabled { ($($tt:tt)*) => {false} }
        #[rustc_builtin_macro(concat)] #[macro_export]
        macro_rules! append { ($($tt:tt)*) => {"placeholder"} }
        #[rustc_builtin_macro(assert)] #[macro_export]
        macro_rules! verify { ($($tt:tt)*) => {()} }
    "#;
    let files = Files(&[
        ("origin.rs", origin),
        (
            "facade.rs",
            "pub use renamed::{enabled as active, verify as require, append as join};",
        ),
        (
            "lib.rs",
            r#"
            macro_rules! enabled { () => {false} }
            pub const ACTIVE:bool=api::active!(all());
            pub const WORD:&str=api::join!("a",stringify!(b));
            pub fn f(ok:bool){ api::require!(ok); }
        "#,
        ),
    ]);
    let units = [
        unit("origin", "origin.rs", &[]),
        unit("facade", "facade.rs", RENAMED),
        unit("user", "lib.rs", API),
    ];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("user").expect("user");
    let [gap] = view.gaps() else {
        panic!("one compiler operation")
    };
    assert_eq!(
        (&*gap.name, &gap.reason),
        ("api::require", &Error::Unsupported("assert".into()))
    );
    let def = binding(&project, "user", "require", Namespace::Macro).expect("binding");
    assert_eq!(def.unit, "origin");
    assert!(
        origin
            .get(def.source.range)
            .expect("definition")
            .contains("macro_rules! verify")
    );
    let [cfg, word, join] = view.calls() else {
        panic!("three successful calls")
    };
    assert_eq!(
        (cfg.name.as_str(), word.name.as_str(), join.name.as_str()),
        ("api::active", "stringify", "api::join")
    );
    assert!(view.calls().iter().all(|c| c.arm.is_none()));
    assert_eq!(join.operands, [1]);
    let facts = view.facts();
    let text = std::str::from_utf8(facts.files().next().expect("root").1.root().text())
        .expect("text")
        .split_whitespace()
        .collect::<String>();
    assert!(text.contains("ACTIVE:bool=(true);"), "{text}");
    assert!(text.contains("WORD:&str=(\"ab\");"), "{text}");
}

/// A query for a macro that expansion declined must preserve the textual binding or its ambiguity.
/// A generated definition that conflicts with an authored one gives E0659.
#[test]
fn declined_binding() {
    let source = r"
        #[rustc_builtin_macro(assert)] macro_rules! verify { ($e:expr) => {()} }
        fn check() { verify!(false); }
        macro_rules! m { () => {0} }
        macro_rules! install { () => { macro_rules! m { () => {1} } } }
        install!();
        fn f() { m!(); }
    ";
    let files = Files(&[("lib.rs", source)]);
    let units = [unit("u", "lib.rs", &[])];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("u").expect("view");
    let [verify, conflict] = view.gaps() else {
        panic!("two declined calls")
    };
    assert_eq!(verify.reason, Error::Unsupported("assert".into()));
    assert_eq!(conflict.reason, Error::Ambiguous);
    let check = binding(&project, "u", "verify", Namespace::Macro).expect("textual definition");
    assert!(
        source
            .get(check.source.range)
            .expect("source")
            .contains("macro_rules! verify")
    );
    assert_eq!(binding(&project, "u", "m", Namespace::Macro), Err(Error::Ambiguous));
}

/// Disabling implicit imports hides ordinary prelude macros. Compiler built-ins still exist in
/// the default environment. An explicit replacement prelude controls which of them remain available.
#[test]
fn builtin_prelude() {
    let files = Files(&[
        ("default.rs", "#![no_implicit_prelude] pub const OK:bool=cfg!(all());"),
        (
            "custom.rs",
            r"
            mod p {
                #[rustc_builtin_macro(cfg)] pub macro enabled($($t:tt)*) {false}
            }
            #[prelude_import] use crate::p::*;
            mod inner { pub const OK:bool=enabled!(all()); pub const MISSING:bool=cfg!(all()); }
        ",
        ),
    ]);
    let units = [unit("default", "default.rs", &[]), unit("custom", "custom.rs", &[])];
    let project = Project::read(&units, &files, || false).expect("project");
    let normal = project.view("default").expect("default");
    assert_eq!(normal.gaps(), &[]);
    let custom = project.view("custom").expect("custom");
    let [gap] = custom.gaps() else {
        panic!("one missing name")
    };
    assert_eq!(gap.reason, Error::Unresolved("cfg".into()));
    for (key, path) in [("default", "default.rs"), ("custom", "custom.rs")] {
        let view = project.view(key).expect("unit");
        let [call] = view.calls() else {
            panic!("one compiler call")
        };
        assert_eq!(call.arm, None);
        let facts = view.facts();
        let bytes = facts.files().next().expect("root").1.root().text();
        assert!(view.occurrences(path).any(|o| &bytes[o.range] == b"true"));
    }
}

/// The compiler parses the assertion condition before it handles the panic message.
/// A blanket refusal hides malformed input. The first comma can belong to a generic argument list.
#[test]
fn assertion_condition() {
    use rsc_syntax::ParseError;
    let source = r#"
        #[rustc_builtin_macro(assert)] macro_rules! verify { ($($t:tt)*) => {()} }
        fn test(v:bool) {
            verify!();
            verify!(v == , "bad");
            verify!(v "bad");
            verify!(f::<u8,u16>(1,2), "bad");
            verify!(const {true});
        }
    "#;
    let files = Files(&[("lib.rs", source)]);
    let mut unit = unit("u", "lib.rs", &[]);
    unit.input.edition = Edition::E2018;
    let units = [unit];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("u").expect("unit");
    assert!(view.calls().is_empty());
    assert_eq!(
        view.gaps().iter().map(|g| &g.reason).collect::<Vec<_>>(),
        [
            &Error::Syntax(ParseError::Expected("expression")),
            &Error::Syntax(ParseError::Expected("expression")),
            &Error::Syntax(ParseError::Expected("assertion comma")),
            &Error::Unsupported("assert".into()),
            &Error::Unsupported("assert".into()),
        ]
    );
}
