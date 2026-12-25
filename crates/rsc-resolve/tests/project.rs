//! Cross-unit controls for expansion, resolution and observed inputs.
use rsc_resolve::{
    Input, Namespace,
    expand::{Binding, Contribution, Error, Failure, Host, Link, Project, Read, Role, Unit},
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
        assert_eq!(name.step.contribution, Contribution::Combined);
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

/// A re-exported `extern crate` item names the root of its crate, as `addr2line::gimli` does in the pinned `std`.
/// The item has no members of its own, so a path through it would fail.
#[test]
fn crate_reexport() {
    let files = Files(&[
        ("origin.rs", ORIGIN),
        (
            "facade.rs",
            "pub extern crate renamed; pub extern crate renamed as other;",
        ),
        (
            "lib.rs",
            "use api::renamed::PICK as LOCAL; const A:u32=LOCAL; const B:u32=api::other::read!();",
        ),
    ]);
    let units = [
        unit("origin", "origin.rs", &[]),
        unit("facade", "facade.rs", RENAMED),
        unit("user", "lib.rs", API),
    ];
    let project = Project::read(&units, &files, || false).expect("project");
    assert_eq!(project.view("user").expect("user").gaps(), &[]);
    for name in ["LOCAL", "PICK"] {
        let item = binding(&project, "user", name, Namespace::Value).expect("constant");
        assert_eq!(item.unit, "origin");
    }
}

/// The compiler adds the prelude of `std` in the edition of the crate, or the prelude of `core` after `no_std`.
/// `#[macro_use]` on an `extern crate` item comes before that prelude. Each expected answer is the pin's.
/// Without these names, `vec!`, `format!` and `println!` have no definition in user code, and the pinned `alloc` has no
/// `assert!`. A missing library gives its file as the cause, and a restored one gives each definition again.
#[test]
fn implicit_names() {
    let core = r#"
        #![feature(no_core, rustc_attrs)] #![no_core]
        #[macro_export] macro_rules! check { () => { 1 } }
        #[macro_export] macro_rules! modern { () => { 2 } }
        #[rustc_builtin_macro(cfg)] #[macro_export] macro_rules! flag { ($($t:tt)*) => { () } }
        pub mod prelude {
            pub mod v1 { pub use crate::{check, flag}; }
            pub mod rust_2015 { pub use super::v1::*; }
            pub mod rust_2018 { pub use super::v1::*; }
            pub mod rust_2021 { pub use super::v1::*; pub use crate::modern; }
            pub mod rust_2024 { pub use super::rust_2021::*; }
        }
    "#;
    let alloc = "
        #![no_std]
        pub mod list { pub const NEW: u8 = check!(); }
        #[macro_export] macro_rules! list { () => { $crate::list::NEW } }
        #[macro_export] macro_rules! text { () => { 3 } }
    ";
    let library = "
        #![no_std]
        extern crate alloc as alloc_crate;
        pub use alloc_crate::list;
        pub mod prelude {
            pub mod v1 {
                pub use core::prelude::v1::*;
                mod macros { mod list {} pub use crate::*; }
                pub use self::macros::list;
            }
            pub mod rust_2015 { pub use super::v1::*; }
            pub mod rust_2018 { pub use super::v1::*; }
            pub mod rust_2021 { pub use super::v1::*; pub use core::prelude::rust_2021::*; }
            pub mod rust_2024 { pub use super::rust_2021::*; }
        }
    ";
    let links = ["core", "alloc", "std"].map(|name| Link { name, unit: name });
    let ok = |unit: &str| Ok(unit.to_owned());
    let unresolved = |name: &str| Err(Error::Unresolved(name.into()));
    let missing = |file: &str| Err(Error::Missing(file.into()));
    let answers = |root: &str, edition, absent: &str, calls: &str| {
        let source = format!("{root}\npub fn f() {{ {calls} }}");
        let files = [
            ("core.rs", core),
            ("alloc.rs", alloc),
            ("std.rs", library),
            ("lib.rs", &source),
        ];
        let files: Vec<_> = files.into_iter().filter(|(path, _)| *path != absent).collect();
        let mut units = [
            unit("core", "core.rs", &[]),
            unit("alloc", "alloc.rs", &links[..1]),
            unit("std", "std.rs", &links[..2]),
            unit("user", "lib.rs", &links),
        ];
        units[3].input.edition = edition;
        let project = Project::read(&units, &Files(&files), || false).expect("project");
        let view = project.view("user").expect("user");
        let mut found: Vec<_> = view
            .calls()
            .iter()
            .map(|c| {
                let defined = c.definition.as_ref().map(|d| project.unit(d.unit).expect("unit").key);
                (c.name.clone(), Ok(defined.unwrap_or("compiler").to_owned()))
            })
            .collect();
        found.extend(view.gaps().iter().map(|g| (g.name.clone(), Err(g.reason.clone()))));
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found.into_iter().map(|(_, answer)| answer).collect::<Vec<_>>()
    };
    let all = "check!(); flag!(all()); list!();";
    let bare = "#![no_std]";
    let heap = "#![no_std] #[macro_use] extern crate alloc;";
    for (root, edition, calls, want) in [
        ("", Edition::E2015, all, vec![ok("core"), ok("compiler"), ok("alloc")]),
        (
            "mod std {}",
            Edition::E2018,
            all,
            vec![ok("core"), ok("compiler"), ok("alloc")],
        ),
        ("", Edition::E2018, "modern!();", vec![unresolved("modern")]),
        ("", Edition::E2021, "modern!();", vec![ok("core")]),
        ("", Edition::E2024, "modern!();", vec![ok("core")]),
        (
            bare,
            Edition::E2024,
            all,
            vec![ok("core"), ok("compiler"), unresolved("list")],
        ),
        ("#![no_core]", Edition::E2024, "cfg!(all());", vec![unresolved("cfg")]),
        (
            "#![no_implicit_prelude]",
            Edition::E2024,
            all,
            vec![unresolved("check"), ok("compiler"), unresolved("list")],
        ),
        (
            heap,
            Edition::E2024,
            "list!(); text!();",
            vec![ok("alloc"), ok("alloc")],
        ),
        (heap, Edition::E2024, "crate::text!();", vec![unresolved("crate::text")]),
        (
            "#![no_std] #[macro_use(text)] extern crate alloc as heap;",
            Edition::E2024,
            "list!(); text!();",
            vec![unresolved("list"), ok("alloc")],
        ),
        (
            "#![no_std] #![no_implicit_prelude] #[macro_use] extern crate alloc;",
            Edition::E2018,
            "text!();",
            vec![unresolved("text")],
        ),
        (
            "#![no_std] #![no_implicit_prelude] #[macro_use] extern crate alloc;",
            Edition::E2015,
            "text!();",
            vec![ok("alloc")],
        ),
        (
            "#![no_std] #[macro_use] extern crate alloc; macro_rules! text { () => { 4 } }",
            Edition::E2024,
            "text!();",
            vec![ok("user")],
        ),
    ] {
        assert_eq!(answers(root, edition, "", calls), want, "{root} {edition:?} {calls}");
    }
    // One gap names the library itself.
    let lost = missing("std.rs");
    assert_eq!(answers("", Edition::E2024, "std.rs", "list!();"), [lost.clone(), lost]);
    assert_eq!(
        answers(heap, Edition::E2024, "alloc.rs", "check!(); text!();"),
        [ok("core"), missing("alloc.rs")]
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

/// Contract: a call in an output waits for the imports and the macro files of that output. Each of them comes before
/// the prelude and before a dependency. Catches a call that takes the macro of the prelude, such as `assert_eq!` after
/// `use super::*` in a generated test module.
/// Oracle: the Rust reference (Names, Preludes; Macros By Example, Scoping).
#[test]
fn generated_names() {
    let source = r#"
        #![feature(decl_macro)]
        mod standard { pub macro check() { "prelude" } pub mod tools { pub macro check() { "prelude" } } }
        mod own { pub macro check() { "own" } }
        #[prelude_import] use crate::standard::*;
        macro_rules! modules { () => {
            mod all { use crate::own::*; pub const V: &str = check!(); }
            mod one { use crate::own::check; pub const V: &str = check!(); }
            mod renamed { use crate::own as api; pub const V: &str = api::check!(); }
            mod none { pub const V: &str = check!(); }
        } }
        modules!();
        macro_rules! files { () => { #[macro_use] mod macros; pub const V: &str = check!(); } }
        files!();
    "#;
    let files = Files(&[
        ("lib.rs", source),
        ("macros.rs", r#"macro_rules! check { () => { "file" } }"#),
        (
            "dependency.rs",
            r#"#[macro_export] macro_rules! check { () => { "dependency" } }"#,
        ),
    ]);
    let units = [unit("facade", "dependency.rs", &[]), unit("u", "lib.rs", API)];
    let project = Project::read(&units, &files, || false).expect("project");
    assert_eq!(project.view("u").expect("view").gaps(), &[]);
    let values: Vec<_> = tokens(&project, "u")
        .windows(3)
        .filter(|w| w[0] == "=" && w[1] == "(")
        .map(|w| w[2].clone())
        .collect();
    assert_eq!(
        values,
        [r#""own""#, r#""own""#, r#""own""#, r#""prelude""#, r#""file""#]
    );
}

/// Diagnostic attributes leave rules intact. A compiler marker replaces the body with an operation.
/// Compiling its documentation body would erase the assertion or use the wrong configuration.
/// The generated call takes its text from the forwarded condition.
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
            ("crate::cfg", Some(0), None),
            ("crate::verify", Some(0), None),
            ("verify", None, Some(0))
        ]
    );
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let bytes = facts.files().next().expect("root").1.root().text();
    let produced = |call, value: &[u8]| {
        view.occurrences("lib.rs")
            .any(|o| o.step.call == call && &bytes[o.range] == value)
    };
    assert!(produced(1, b"true"));
    assert!(produced(3, b"9"));
    assert!(produced(2, b"\"assertion failed: ok\""));
    let input = source.find("ok);").expect("argument");
    let usage = view.uses("lib.rs", 0, input).next().expect("forwarded argument");
    assert_eq!(usage.step.call, 2);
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
    assert_eq!(view.gaps(), &[]);
    let names = view.calls().iter().map(|c| c.name.as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["api::active", "stringify", "api::require", "api::join"]);
    assert!(view.calls().iter().all(|c| c.arm.is_none()));
    assert_eq!(view.calls()[3].operands, [1]);
    // The declaring unit owns the panic path, even through the facade and the alias.
    let provider = project.view("origin").expect("provider").slot();
    let root = view
        .occurrences("lib.rs")
        .find(|o| o.step.call == 2 && matches!(o.step.contribution, Contribution::CrateRoot(_)))
        .expect("panic path root");
    assert_eq!(root.step.contribution, Contribution::CrateRoot(provider));
    let facts = view.facts();
    let text = std::str::from_utf8(facts.files().next().expect("root").1.root().text())
        .expect("text")
        .split_whitespace()
        .collect::<String>();
    assert!(text.contains("ACTIVE:bool=(true);"), "{text}");
    assert!(text.contains("WORD:&str=(\"ab\");"), "{text}");
    assert!(
        text.contains("if!(ok){crate::panicking::panic(\"assertionfailed:ok\")};"),
        "{text}"
    );
}

/// `concat!` expands a captured operand first, through each forwarding macro. The pin rejects a written group.
/// It takes one minus sign before a number.
/// Reading the capture as plain tokens declines each generated message of the library preconditions.
#[test]
fn captured_operands() {
    let source = r#"
        macro_rules! inner { ($e:expr) => { concat!("a", $e, "c") } }
        macro_rules! outer { ($e:expr) => { inner!($e) } }
        pub const CALL:&str=outer!(concat!(stringify!(x), "b"));
        pub const GROUP:&str=inner!(("b"));
        macro_rules! signed { ($e:expr) => { concat!($e, -$e, '-', true, - 0x10, -1.5f32,) } }
        pub const KINDS:&str=signed!(1);
        pub const TEXT:&str=concat!(-"a");
        pub const TWICE:&str=concat!(--1);
    "#;
    let files = Files(&[("lib.rs", source)]);
    let units = [unit("u", "lib.rs", &[])];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("u").expect("view");
    let gaps = view
        .gaps()
        .iter()
        .map(|g| (g.name.as_str(), &g.reason))
        .collect::<Vec<_>>();
    assert_eq!(gaps, [("concat", &Error::Unsupported("concat".into())); 3]);
    let facts = view.facts();
    let text = std::str::from_utf8(facts.files().next().expect("root").1.root().text()).expect("text");
    assert!(text.contains("\"axbc\""), "{text}");
    assert!(text.contains("\"1-1-true-16-1.5\""), "{text}");
}

/// The format string expands before its call, also inside a capture. The other operands expand after it.
/// The pin gives the result of a macro no name from its scope. Reading that result as a direct literal would bind one.
/// Each other rejected input keeps the cause.
#[test]
fn format_strings() {
    let source = r#"
        #[rustc_builtin_macro(format_args)] macro_rules! text { ($($t:tt)*) => {()} }
        macro_rules! pattern { () => { "<{}>" } }
        macro_rules! pass { ($f:expr, $v:expr) => { text!($f, $v) } }
        fn f(x: u8) {
            text!(concat!("{} ", stringify!(a)), concat!("b", "c"));
            pass!(pattern!(), x);
            text!(concat!("{x}"));
            text!("{} {}", x);
        }
    "#;
    let files = Files(&[("lib.rs", source)]);
    let units = [unit("u", "lib.rs", &[])];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("u").expect("view");
    let missing = |name| Error::Syntax(rsc_syntax::ParseError::Expected(name));
    assert_eq!(
        view.gaps().iter().map(|g| (&*g.name, &g.reason)).collect::<Vec<_>>(),
        [
            ("text", &missing("named argument")),
            ("text", &missing("format argument"))
        ]
    );
    let calls = view.calls().iter().map(|c| (&*c.name, c.parent)).collect::<Vec<_>>();
    assert_eq!(
        calls,
        [
            ("stringify", None),
            ("pass", None),
            ("pattern", Some(1)),
            ("concat", None),
            ("concat", None),
            ("text", Some(1)),
            ("text", None),
            ("concat", Some(6)),
        ]
    );
    let body = tokens(&project, "u").join(" ");
    let expanded = r#"{ k#format_args ( ( "{} a" ) , ( "bc" ) ) ; k#format_args ( ( ( "<{}>" ) ) , ( x ) ) ;"#;
    assert!(body.contains(expanded), "{body}");
}

/// A query for a macro that expansion declined must preserve the textual binding or its ambiguity.
/// A generated definition that conflicts with an authored one gives E0659.
#[test]
fn declined_binding() {
    let source = r"
        #[rustc_builtin_macro(compile_error)] macro_rules! verify { ($e:expr) => {()} }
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
    assert_eq!(verify.reason, Error::Unsupported("compile_error".into()));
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
/// Only the tokens after the separator belong to the panic macro. A const block has no checked text.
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
    assert_eq!(
        view.gaps().iter().map(|g| (&*g.name, &g.reason)).collect::<Vec<_>>(),
        [
            ("verify", &Error::Syntax(ParseError::Expected("expression"))),
            ("verify", &Error::Syntax(ParseError::Expected("expression"))),
            ("verify", &Error::Syntax(ParseError::Expected("assertion comma"))),
            ("panic", &Error::Unresolved("panic".into())),
            ("verify", &Error::Unsupported("assert".into())),
        ]
    );
    let [call] = view.calls() else {
        panic!("one assertion with a message")
    };
    let facts = view.facts();
    let bytes = facts.files().next().expect("root").1.root().text();
    let captured = |name: &str| {
        view.occurrences("lib.rs")
            .filter(|o| o.step.contribution == Contribution::Capture(name.into()))
            .map(|o| str::from_utf8(&bytes[o.range]).expect("text"))
            .collect::<String>()
    };
    assert_eq!(call.name, "verify");
    assert_eq!(captured("cond"), "f::<u8,u16>(1,2)");
    assert_eq!(captured("arg"), "\"bad\"");
}

/// Token texts of the expanded root file. Invisible group delimiters appear as parentheses.
fn tokens(project: &Project<'_>, key: &str) -> Vec<String> {
    let facts = project.view(key).expect("unit").facts();
    let root = facts.files().next().expect("root").1.root();
    root.tokens()
        .filter(|(kind, _)| *kind != rsc_syntax::Kind::Whitespace)
        .map(|(_, range)| str::from_utf8(&root.source()[range]).expect("text").to_owned())
        .collect()
}

const VERIFY: &str = r#"
#![feature(rustc_attrs, allow_internal_unstable, decl_macro)]
#[rustc_builtin_macro(assert)] #[macro_export]
#[allow_internal_unstable(edition_panic)]
macro_rules! verify { ($($t:tt)*) => {()} }
#[macro_export] #[allow_internal_unstable(edition_panic)]
macro_rules! debug_verify { ($($arg:tt)*) => { if true { $crate::verify!($($arg)*); } } }
#[macro_export]
macro_rules! old_verify { ($($arg:tt)*) => { $crate::verify!($($arg)*) } }
pub const LIMIT: u32 = 7;
#[macro_export]
macro_rules! limit_verify { ($e:expr) => { $crate::verify!($e < $crate::LIMIT) } }
pub mod panicking { pub const fn panic(_: &'static str) -> ! { loop {} } }
pub mod panic { pub macro panic_2021($($t:tt)*) { $crate::panicking::panic("modern") } }
"#;

/// The pin writes `if !cond { panic }` with the panic names of the declaring crate.
/// The first expansion without `edition_panic` selects the panic macro, and an earlier edition
/// calls the `panic!` in scope at the invocation. The edition of the caller alone gives the wrong
/// macro for `old_verify!`. The edition of the definition alone gives the wrong one for `debug_verify!`.
/// The pin prints a foreign `$crate` with a crate name that the plan lacks.
#[test]
fn assertion_paths() {
    let user = r#"
        macro_rules! panic { ($($t:tt)*) => { loop { break 2015; } } }
        pub fn f(v: bool, n: u32) {
            renamed::verify!(v);
            renamed::verify!(v, "direct {}", 1);
            renamed::debug_verify!(v, "debug");
            renamed::old_verify!(v, "old");
            renamed::limit_verify!(n);
        }
    "#;
    let old = "if ! ( v ) { loop { break 2015 ; } } ;";
    let modern = r#"if ! ( v ) { crate : : panicking : : panic ( "modern" ) } ;"#;
    for (origin, caller, direct, forwarded) in [
        (Edition::E2018, Edition::E2018, old, old),
        (Edition::E2018, Edition::E2021, modern, old),
        (Edition::E2024, Edition::E2018, old, modern),
        (Edition::E2024, Edition::E2024, modern, modern),
    ] {
        let files = Files(&[("origin.rs", VERIFY), ("lib.rs", user)]);
        let mut units = [unit("origin", "origin.rs", &[]), unit("user", "lib.rs", RENAMED)];
        units[0].input.edition = origin;
        units[1].input.edition = caller;
        let project = Project::read(&units, &files, || false).expect("project");
        let view = project.view("user").expect("user");
        let body = tokens(&project, "user").join(" ");
        let want = format!(
            r#"pub fn f ( v : bool , n : u32 ) {{ if ! ( v ) {{ crate : : panicking : : panic ( "assertion failed: v" ) }} ; {direct} if true {{ {direct} }} ; {forwarded} crate : : verify ! ( ( n ) < crate : : LIMIT ) ; }}"#
        );
        assert!(body.ends_with(&want), "{origin:?} {caller:?}\n{body}");
        let [gap] = view.gaps() else {
            panic!("one foreign crate name")
        };
        assert_eq!(
            (&*gap.name, &gap.reason),
            ("crate::verify", &Error::Unsupported("assert".into()))
        );
        let panic = binding(&project, "user", "panicking::panic", Namespace::Value).expect("panic function");
        assert_eq!(panic.unit, "origin");
        assert!(
            VERIFY
                .get(panic.source.range)
                .expect("declaration")
                .starts_with("pub const fn panic")
        );
    }
}

/// `panic!` and `unreachable!` call `$crate::panic::NAME!` of the declaring crate. The first expansion without
/// `edition_panic` selects the name. A built-in declaration without it gives its edition to the `panic!` of its
/// expansion: `plain_verify!` from a 2024 crate panics as 2021 in a 2018 caller. Deferring to the call site of
/// each compiler operation selects 2015 there.
#[test]
fn panic_paths() {
    let origin = r#"
        #![feature(rustc_attrs, allow_internal_unstable, decl_macro)]
        #[rustc_builtin_macro(core_panic)] #[macro_export] #[allow_internal_unstable(edition_panic)]
        macro_rules! fail { ($($t:tt)*) => {()} }
        #[rustc_builtin_macro(unreachable)] #[macro_export] #[allow_internal_unstable(edition_panic)]
        macro_rules! never { ($($t:tt)*) => {()} }
        #[rustc_builtin_macro(core_panic)] #[macro_export]
        macro_rules! plain_fail { ($($t:tt)*) => {()} }
        #[macro_export] #[allow_internal_unstable(edition_panic)]
        macro_rules! debug_fail { ($($arg:tt)*) => { $crate::fail!($($arg)*) } }
        #[macro_export]
        macro_rules! old_fail { ($($arg:tt)*) => { $crate::fail!($($arg)*) } }
        #[rustc_builtin_macro(assert)] #[macro_export] #[allow_internal_unstable(edition_panic)]
        macro_rules! verify { ($($t:tt)*) => {()} }
        #[rustc_builtin_macro(assert)] #[macro_export]
        macro_rules! plain_verify { ($($t:tt)*) => {()} }
        pub mod panic {
            pub macro panic_2015($($t:tt)*) { 2015 }
            pub macro panic_2021($($t:tt)*) { 2021 }
            pub macro unreachable_2015($($t:tt)*) { 12015 }
            pub macro unreachable_2021($($t:tt)*) { 12021 }
        }
    "#;
    let user = r#"
        use renamed::fail as panic;
        pub fn f(v: bool) {
            let direct = renamed::fail!("direct {}", 1);
            let never = renamed::never!();
            let plain = renamed::plain_fail!();
            let debug = renamed::debug_fail!("debug");
            let old = renamed::old_fail!("old");
            renamed::verify!(v, "marked");
            renamed::plain_verify!(v, "plain");
        }
    "#;
    for (declared, caller, [direct, never, plain, debug, old, marked, strict]) in [
        (
            Edition::E2018,
            Edition::E2018,
            [2015, 12015, 2015, 2015, 2015, 2015, 2015],
        ),
        (
            Edition::E2018,
            Edition::E2021,
            [2021, 12021, 2021, 2021, 2015, 2021, 2021],
        ),
        (
            Edition::E2024,
            Edition::E2018,
            [2015, 12015, 2015, 2015, 2021, 2015, 2021],
        ),
        (
            Edition::E2024,
            Edition::E2024,
            [2021, 12021, 2021, 2021, 2021, 2021, 2021],
        ),
    ] {
        let files = Files(&[("origin.rs", origin), ("lib.rs", user)]);
        let mut units = [unit("origin", "origin.rs", &[]), unit("user", "lib.rs", RENAMED)];
        units[0].input.edition = declared;
        units[1].input.edition = caller;
        let project = Project::read(&units, &files, || false).expect("project");
        assert_eq!(project.view("user").expect("user").gaps(), &[]);
        // The reader writes each invisible group as parentheses.
        let mut body = tokens(&project, "user");
        body.retain(|token| token != "(" && token != ")");
        let want = format!(
            "let direct = {direct} ; let never = {never} ; let plain = {plain} ; let debug = {debug} ; \
             let old = {old} ; if ! v {{ {marked} }} ; if ! v {{ {strict} }} ; }}"
        );
        assert!(body.join(" ").ends_with(&want), "{declared:?} {caller:?}\n{body:?}");
    }
}

/// The value of the default message in one statement of `f`.
fn failure(statement: &str) -> Result<String, Vec<Error>> {
    let source = format!(
        r"
        #[rustc_builtin_macro(assert)] macro_rules! verify {{ ($($t:tt)*) => {{()}} }}
        macro_rules! fwd {{ ($e:expr) => {{ verify!($e) }} }}
        macro_rules! fwd2 {{ ($e:expr) => {{ fwd!($e) }} }}
        macro_rules! mul {{ ($e:expr) => {{ verify!($e * 2 == 4) }} }}
        macro_rules! rmul {{ ($e:expr) => {{ verify!(2 * $e == 4) }} }}
        macro_rules! sub {{ ($e:expr) => {{ verify!(9 - $e == 4) }} }}
        macro_rules! lsub {{ ($e:expr) => {{ verify!($e - 9 == 4) }} }}
        macro_rules! not {{ ($e:expr) => {{ verify!(!$e) }} }}
        macro_rules! neg {{ ($e:expr) => {{ verify!(-$e == 1) }} }}
        macro_rules! meth {{ ($e:expr) => {{ verify!($e.is_positive()) }} }}
        macro_rules! call {{ ($e:expr) => {{ verify!($e(1)) }} }}
        macro_rules! arg {{ ($e:expr) => {{ verify!(f($e, [$e], ($e,), ($e))) }} }}
        macro_rules! cast {{ ($e:expr) => {{ verify!($e as u8 == 1) }} }}
        macro_rules! cmp {{ ($a:expr, $b:expr) => {{ verify!($a == $b) }} }}
        macro_rules! and {{ ($a:expr, $b:expr) => {{ verify!($a && $b) }} }}
        macro_rules! rng {{ ($a:expr, $b:expr) => {{ verify!(($a..$b).is_empty()) }} }}
        macro_rules! ty {{ ($t:ty) => {{ verify!(<$t>::BITS == 8 && size_of::<$t>() == 1 && 1 as $t == 1) }} }}
        macro_rules! lit {{ ($l:literal) => {{ verify!($l == 1) }} }}
        macro_rules! path {{ ($p:path) => {{ verify!($p == 1) }} }}
        macro_rules! id {{ ($i:ident, $t:tt) => {{ verify!($i::MAX.ilog10() < $t) }} }}
        macro_rules! fld {{ ($e:expr) => {{ verify!($e.f == 1 && $e.0 == 1 && $e? && $e[0] == 1) }} }}
        macro_rules! shl {{ ($e:expr) => {{ verify!($e << 1 == 2 && $e < 3) }} }}
        fn f() {{ {statement} }}
    "
    );
    let files = Files(&[("lib.rs", &source)]);
    let units = [unit("u", "lib.rs", &[])];
    let project = Project::read(&units, &files, || false).expect("project");
    let view = project.view("u").expect("view");
    if !view.gaps().is_empty() {
        return Err(view.gaps().iter().map(|g| g.reason.clone()).collect());
    }
    let literal = tokens(&project, "u")
        .into_iter()
        .rfind(|t| t.starts_with('"'))
        .expect("message");
    Ok(rsc_syntax::Literal::Str.string_value(&literal).expect("string"))
}

/// The default message holds the condition in the text of the pin: fixed spaces, no last comma and
/// type paths without `::`. A captured expression gets parentheses only by precedence.
/// The written spelling gives a different panic text. A longer line or a form without a checked
/// rule must stay a named gap.
#[test]
fn assertion_text() {
    let fit = format!("{} == {}", "a".repeat(36), "b".repeat(38));
    for (statement, text) in [
        ("verify!(v==true);", "v == true"),
        ("verify!(x.0>char::MAX as u32,);", "x.0 > char::MAX as u32"),
        (
            "verify!(size_of::<T>()==f(&mut *p,-1,(a,b),[1;2],(a,),()));",
            "size_of::<T>() == f(&mut *p, -1, (a, b), [1; 2], (a,), ())",
        ),
        (
            "verify!(<T as U>::X==<Vec<u8>>::new().len());",
            "<T as U>::X == <Vec<u8>>::new().len()",
        ),
        ("verify!(&raw const x==&raw mut y);", "&raw const x == &raw mut y"),
        ("verify!(- -x== --y);", "--x == --y"),
        ("verify!(a  .  b  (  c  ));", "a.b(c)"),
        (
            "verify!(::std::mem::size_of::<Vec::<u8>>()==0);",
            "::std::mem::size_of::<Vec<u8>>() == 0",
        ),
        ("verify!(x as *const u8 as usize==0);", "x as *const u8 as usize == 0"),
        (
            "verify!(f::<'static,&'a mut [u8;4],(A,),!,_,3,>());",
            "f::<'static, &'a mut [u8; 4], (A,), !, _, 3>()",
        ),
        (r##"verify!(r#type==r#"x"#.len());"##, r##"r#type == r#"x"#.len()"##),
        ("verify!(b'0'<1_000u32&&0xFF>1e3);", "b'0' < 1_000u32 && 0xFF > 1e3"),
        ("verify!((a..b).contains(&x));", "(a..b).contains(&x)"),
        ("verify!(a<<b>>c&d|e^f);", "a << b >> c & d | e ^ f"),
        ("verify!(x.y::<T>(z)[..=1]);", "x.y::<T>(z)[..=1]"),
        ("verify!([a,b,][0]==((a,b).0.1));", "[a, b][0] == ((a, b).0.1)"),
        ("verify!(-1.abs()>0&&&mut&v==w);", "-1.abs() > 0 && &mut &v == w"),
        ("verify!((a.f)(b)&&a?.b.await);", "(a.f)(b) && a?.b.await"),
        (&format!("verify!({fit});"), &fit),
        // The limit counts bytes. These 42 columns hold 78 bytes.
        (
            "verify!(éééééééééééééééééééééééééééééééééééé == bb);",
            "éééééééééééééééééééééééééééééééééééé == bb",
        ),
        ("fwd2!(a == b || c);", "a == b || c"),
        ("fwd!((a == b));", "(a == b)"),
        ("mul!(1 + 1);", "(1 + 1) * 2 == 4"),
        ("mul!(1 * 1);", "1 * 1 * 2 == 4"),
        ("mul!(-a);", "-a * 2 == 4"),
        ("mul!(a as u8);", "a as u8 * 2 == 4"),
        ("mul!(a..b);", "(a..b) * 2 == 4"),
        ("rmul!(1 * 1);", "2 * (1 * 1) == 4"),
        ("sub!(1 - 1);", "9 - (1 - 1) == 4"),
        ("lsub!(1 - 1);", "1 - 1 - 9 == 4"),
        ("not!(a == b);", "!(a == b)"),
        ("not!(a.b());", "!a.b()"),
        ("not!(a as bool);", "!(a as bool)"),
        ("neg!(1 + 1);", "-(1 + 1) == 1"),
        ("meth!(-1);", "(-1).is_positive()"),
        ("meth!(a.b);", "a.b.is_positive()"),
        ("meth!(a as i8);", "(a as i8).is_positive()"),
        ("call!(a.b);", "(a.b)(1)"),
        ("call!(a.0);", "a.0(1)"),
        ("call!(a.b());", "a.b()(1)"),
        ("arg!(1 + 1);", "f(1 + 1, [1 + 1], (1 + 1,), (1 + 1))"),
        ("cast!(1 + 1);", "(1 + 1) as u8 == 1"),
        ("cast!(-1);", "-1 as u8 == 1"),
        ("cast!(a as u16);", "a as u16 as u8 == 1"),
        ("cmp!(a == b, c);", "(a == b) == c"),
        ("cmp!(a, b == c);", "a == (b == c)"),
        ("cmp!(a + b, c & d);", "a + b == c & d"),
        ("and!(a || b, c || d);", "(a || b) && (c || d)"),
        ("and!(a && b, c && d);", "a && b && (c && d)"),
        ("rng!(a + 1, b || c);", "(a + 1..b || c).is_empty()"),
        ("rng!(a..b, c);", "((a..b)..c).is_empty()"),
        (
            "ty!((u8));",
            "<(u8)>::BITS == 8 && size_of::<(u8)>() == 1 && 1 as (u8) == 1",
        ),
        (
            "ty!(Vec::<u8>);",
            "<Vec<u8>>::BITS == 8 && size_of::<Vec<u8>>() == 1 && 1 as Vec<u8> == 1",
        ),
        ("id!(u64, 100);", "u64::MAX.ilog10() < 100"),
        (
            "fld!(a + b);",
            "(a + b).f == 1 && (a + b).0 == 1 && (a + b)? && (a + b)[0] == 1",
        ),
        ("shl!(a as u8);", "(a as u8) << 1 == 2 && (a as u8) < 3"),
        ("shl!(a + b);", "a + b << 1 == 2 && a + b < 3"),
    ] {
        assert_eq!(
            failure(statement),
            Ok(format!("assertion failed: {text}")),
            "{statement}"
        );
    }
    for statement in [
        &format!("verify!({fit}b);"),
        "verify!(ééééééééééééééééééééééééééééééééééééé == b);",
        "verify!(x.iter().all(|&v|v==0));",
        "verify!(mem::offset_of!(T, 0)==0);",
        "verify!({let n=1;n==1});",
        "verify!(0. .abs()>1.);",
        "verify!(S{a:1,..b}==s);",
        "verify!(a=b);",
        "verify!(f::<{N}>());",
        "verify!(x as fn(u8)->u8==y);",
        "fwd!(fwd!(a));",
        "rng!(a, ..b);",
        "lit!(-1);",
        "path!(a::b);",
    ] {
        assert_eq!(
            failure(statement),
            Err(vec![Error::Unsupported("assert".into())]),
            "{statement}"
        );
    }
}

/// Contract: an import that binds only a function has no gap, also when its unit has a private module of that name.
/// An import of a private module alone keeps its cause.
/// Catches an expansion round that reports an import before it resolves the values.
/// Oracle: the pinned rustc accepts the first import and gives E0603 for the second.
#[test]
fn value_import() {
    let files = Files(&[
        (
            "dep.rs",
            "mod parse {} mod hide {} pub fn parse() -> u8 { 7 }
            #[macro_export] macro_rules! make { ($($t:tt)*) => { $($t)* } }",
        ),
        ("user.rs", "use dep::parse; dep::make!(pub fn f() -> u8 { parse() });"),
        ("denied.rs", "use dep::hide; dep::make!(pub fn f() -> u8 { 1 });"),
    ]);
    let links = &[Link {
        name: "dep",
        unit: "dep",
    }];
    let units = [
        unit("dep", "dep.rs", &[]),
        unit("user", "user.rs", links),
        unit("denied", "denied.rs", links),
    ];
    let project = Project::read(&units, &files, || false).unwrap();
    for (key, expected) in [("user", vec![]), ("denied", vec![Error::Private("hide".into())])] {
        let view = project.view(key).unwrap();
        assert_eq!(view.calls().len(), 1);
        assert_eq!(
            view.gaps().iter().map(|g| g.reason.clone()).collect::<Vec<_>>(),
            expected
        );
    }
}
