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
#[test]
fn combined_sources() {
    let root = r#"
        const TEXT:&str=include_str!(concat!("sub/", "value"));
        const BYTES:&[u8]=include_bytes!("sub/value");
    "#;
    let files = Files(&[("lib.rs", root), ("sub/value", "a\n\"")]);
    let project = Project::read(&[unit("reader", "lib.rs", &[])], &files, || false).expect("reader");
    let view = project.view("reader").expect("view");
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let source = facts.files().next().expect("root").1.source();
    let id = view.file("sub/value").expect("input");
    let outputs: Vec<_> = view.uses("lib.rs", id, 1).map(|o| &source[o.range]).collect();
    assert_eq!(outputs, [br#""a\n\"""#.as_slice(), br#"b"a\n\"""#.as_slice()]);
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
