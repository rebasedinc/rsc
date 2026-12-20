//! Compare the native `unreachable_pub` with rustc on one crate of three files.
//! The expected rows are the findings of the pinned rustc for the same item forms (remote run 35, probe `visibility`).

use rsc_lint::clippy::verified::unreachable_pub;
use rsc_lint::resolve::{Crate, Input};
use rsc_syntax::Edition;

const LIB: &str = r#"pub mod open;
mod closed;
pub use closed::Exported;
pub use inline::{f as root_f};
pub use glob_cycle_a::B as ReexportB;

mod inline {
    pub fn f() {}
    pub struct S {
        pub field: u8,
    }
    pub(crate) fn g() {}
    pub mod inner {
        pub fn h() {}
    }
    pub use self::inner::h as h2;
    impl S {
        pub fn method(&self) {}
    }
    extern "C" {
        pub fn ext(x: i32) -> i32;
    }
    pub fn generic<T: Clone>(x: T) -> T
    where
        T: Copy,
    {
        x
    }
    pub const C: u8 = 1;
    pub trait Bounded: Clone {}
}

mod uses {
    pub use crate::inline::{C, S as S2};
}

mod hidden {
    pub struct Returned;
    pub struct Unused;
    pub type PrivAlias = Target;
    pub struct Target;
}

pub fn returns() -> hidden::Returned {
    hidden::Returned
}
pub fn via_alias() -> hidden::PrivAlias {
    hidden::Target
}
pub struct Holder {
    private: hidden::Unused,
}

pub mod outer {
    mod middle {
        pub fn f() {}
        pub mod leaf {
            pub fn g() {}
        }
    }
    pub fn use_it() {
        middle::f();
        middle::leaf::g();
    }
}

fn body() {
    pub struct InBody;
}

mod glob_cycle_a {
    pub use super::glob_cycle_b::*;
    pub struct A;
}
mod glob_cycle_b {
    pub use super::glob_cycle_a::*;
    pub struct B;
}

mod bounded {
    pub trait Static: Clone + 'static {}
}

mod holder {
    pub mod gone;
}

mod shadow {
    pub const V: u8 = 0;
}
pub use shadow::*;
pub use V;

mod ghost {
    pub enum E {
        W,
    }
}
mod values {
    pub use crate::ghost::E::W;
}
pub type W = u8;
pub use values::*;

mod traits {
    pub trait Assert {}
}
pub use core::assert as Assert;
pub use traits::Assert;

mod seen {
    pub struct Seen;
}
macro_rules! inner_items {
    () => {
        pub fn seen() -> seen::Seen {
            seen::Seen
        }
    };
}
macro_rules! outer_items {
    () => {
        inner_items!();
    };
}
outer_items!();
"#;

const OPEN: &str = "pub struct OpenItem;
mod private_in_open {
    pub fn x() {}
}
pub fn call() {
    private_in_open::x();
}
";

const CLOSED: &str = "pub struct Exported;
pub struct NotExported;
";

/// rustc reports each `pub` item that no other crate can reach. It proposes `pub(super)` when the reachable scope is
/// the grandparent module, and help to export only for items outside implementations.
/// A defect in the module tree, an import chain, a glob cycle or the reachable level of an interface changes a row.
/// The last forms came from the corpus: a lifetime bound ends a trait range, an inner `cfg` removes a module file,
/// an import can name the glob binding that it shadows, a unit variant is a value, and a local import wins its name.
/// A macro body that another macro body calls can name an item, so `Seen` gives no report.
#[test]
fn unreachable_items() {
    let files = [
        ("lib.rs", LIB),
        ("open.rs", OPEN),
        ("closed.rs", CLOSED),
        ("holder/gone.rs", "#![cfg(any())]\npub fn hidden() {}\n"),
    ];
    let crates: [&str; 0] = [];
    let input = Input {
        edition: Edition::E2021,
        crates: &crates,
        cfg: &|_: &str, _: Option<&str>| Some(false),
    };
    let facts = Crate::read("lib.rs", &input, &mut |p: &str| {
        files.iter().find(|f| f.0 == p).map(|f| f.1.as_bytes())
    });
    assert_eq!(facts.partial(), None);
    let paths: Vec<&str> = facts.files().map(|(p, _)| p).collect();
    // The driver never reads a file that its inner `cfg` removes, so the file has no tree. Its `//!` docs gave findings.
    assert!(!paths.contains(&"holder/gone.rs"), "{paths:?}");
    let mut rows: Vec<_> = unreachable_pub(&facts)
        .into_iter()
        .map(|(file, report)| {
            let source = files.iter().find(|f| f.0 == paths[file]).map_or("", |f| f.1);
            let help = report.finding.advice.is_some();
            let range = report.finding.range.clone();
            let edits: Vec<_> = report
                .finding
                .edits()
                .into_iter()
                .map(|(r, mode, text)| (source.get(r).unwrap_or_default(), mode, text))
                .collect();
            (
                paths[file],
                range.start,
                source.get(range).unwrap_or_default(),
                edits,
                help,
            )
        })
        .collect();
    rows.sort_by_key(|row| (row.0, row.1));
    let found: Vec<_> = rows
        .into_iter()
        .map(|(path, _, text, edits, help)| (path, text, edits, help))
        .collect();
    let row = |path, text, scope: &str, help| (path, text, vec![("pub", "MachineApplicable", scope.to_owned())], help);
    let expected = [
        row("closed.rs", "pub struct NotExported", "pub(crate)", true),
        row("lib.rs", "pub struct S", "pub(crate)", true),
        row("lib.rs", "pub mod inner", "pub(crate)", true),
        row("lib.rs", "pub fn h()", "pub(crate)", true),
        row("lib.rs", "self::inner::h", "pub(crate)", true),
        row("lib.rs", "pub fn method(&self)", "pub(crate)", false),
        row("lib.rs", "pub fn ext(x: i32) -> i32;", "pub(crate)", true),
        row(
            "lib.rs",
            "pub fn generic<T: Clone>(x: T) -> T\n    where\n        T: Copy,",
            "pub(crate)",
            true,
        ),
        row("lib.rs", "pub const C: u8", "pub(crate)", true),
        row("lib.rs", "pub trait Bounded: Clone", "pub(crate)", true),
        row("lib.rs", "crate::inline", "pub(crate)", true),
        row("lib.rs", "pub struct Unused", "pub(crate)", true),
        row("lib.rs", "pub type PrivAlias", "pub(crate)", true),
        row("lib.rs", "pub fn f()", "pub(super)", true),
        row("lib.rs", "pub mod leaf", "pub(super)", true),
        row("lib.rs", "pub fn g()", "pub(crate)", true),
        row("lib.rs", "pub struct InBody", "pub(crate)", true),
        row("lib.rs", "pub struct A", "pub(crate)", true),
        row("lib.rs", "super::glob_cycle_a", "pub(crate)", true),
        row("lib.rs", "pub trait Static: Clone + 'static", "pub(crate)", true),
        row("open.rs", "pub fn x()", "pub(super)", true),
    ];
    assert_eq!(found, expected);
}

fn read(files: &[(&str, &'static str)]) -> Crate<'static> {
    let input = Input {
        edition: Edition::E2021,
        crates: &[],
        cfg: &|_: &str, _: Option<&str>| Some(false),
    };
    Crate::read("lib.rs", &input, &mut |p: &str| {
        files.iter().find(|f| f.0 == p).map(|f| f.1.as_bytes())
    })
}

/// The pinned `single_component_path_imports` skips each module below a `mod` item written `pub`, at any depth. A
/// `pub(crate)` module keeps its finding. Before, the file check reported each module file (corpus run 101:
/// core-foundation, euclid, fs_extra, proptest, secp256k1, 6 findings).
#[test]
fn single_imports_in_public_modules() {
    use rsc_lint::clippy::{SINGLE_COMPONENT_PATH_IMPORTS, SourceChecks, verified::Exports};
    let lib = "pub mod a;\npub(crate) mod b;\npub mod c {\n    mod d;\n}\n";
    let used = "use std;\n";
    let facts = read(&[("lib.rs", lib), ("a.rs", used), ("b.rs", used), ("c/d.rs", used)]);
    let mut found = Vec::new();
    for (file, (path, tree)) in facts.files().enumerate() {
        let mut checks = SourceChecks::default()
            .exports(Exports::new(&facts, file))
            .select(|rule| rule == SINGLE_COMPONENT_PATH_IMPORTS);
        for node in tree.root().descendants() {
            checks.visit(node, |_, _| true, |_| found.push(path));
        }
    }
    assert_eq!(found, ["b.rs"]);
}

/// `check_crate` gives a host the result of the driver for one crate build without tests. The host level of a rule
/// applies below the attributes of the crate root, of the `mod` item above a file and of the file. Code that a false
/// `cfg` removes and a `#[test]` function give no finding. A file with a syntax error gives its error and no finding.
/// A defect in the level order, in code removal or in the error of a file changes a row.
#[test]
fn crate_check() {
    use rsc_lint::{
        CheckError, Level,
        clippy::{
            config::ClippyConfig,
            verified::{Package, check_crate},
        },
    };
    const ROOT: &str = "#[allow(clippy::needless_return)]\nmod quiet;\nmod loud;\nmod broken;\n#[cfg(feature = \"off\")]\nfn gone() -> u32 {\n    return 1;\n}\n#[test]\nfn t() -> Result<(), ()> {\n    return Ok(());\n}\npub fn f() -> u32 {\n    return 1;\n}\n";
    const BODY: &str = "pub fn g() -> u32 {\n    return 1;\n}\n";
    let facts = read(&[
        ("lib.rs", ROOT),
        ("quiet.rs", BODY),
        ("loud.rs", BODY),
        ("broken.rs", "fn f( {}\n"),
    ]);
    let config = ClippyConfig::default();
    let package = Package {
        minor: u32::MAX,
        config: &config,
        crates: &[],
        macros: &[],
    };
    let rule = "clippy::needless_return";
    let level = |e: rsc_lint::catalog::Entry<'static>| if e.name == rule { Level::Deny } else { Level::Allow };
    let paths: Vec<&str> = facts.files().map(|(p, _)| p).collect();
    let mut found: Vec<_> = check_crate(&facts, &package, level)
        .into_iter()
        .map(|(file, r)| {
            let r = r.map(|(level, hit)| (level, hit.rule, hit.range.start));
            (paths[file], r.map_err(|e| matches!(e, CheckError::Syntax(_))))
        })
        .collect();
    found.sort_by_key(|row| row.0);
    let at = |text: &str| text.rfind("return 1;").unwrap_or_default();
    assert_eq!(
        found,
        [
            ("broken.rs", Err(true)),
            ("lib.rs", Ok((Level::Deny, rule, at(ROOT)))),
            ("loud.rs", Ok((Level::Deny, rule, at(BODY)))),
        ]
    );
}

/// The facts of a crate whose root file the loader cannot supply are partial and give no report.
/// Before, the facts read the module table of a crate without a root and panicked.
#[test]
fn missing_root() {
    let facts = read(&[]);
    assert_eq!(facts.partial(), Some("module file"));
    assert!(unreachable_pub(&facts).is_empty());
}

/// A macro can declare a module file whose `pub use` exports an item that no macro token names.
/// rustc then reaches `f`, so the facts are partial and give no report. Before, the check reported `pub fn f()`.
#[test]
fn macro_module() {
    let lib = "macro_rules! load {\n    ($m:ident) => {\n        pub mod $m;\n    };\n}\nload!(hidden);\nmod private {\n    pub fn f() {}\n}\n";
    let facts = read(&[("lib.rs", lib), ("hidden.rs", "pub use crate::private::f;\n")]);
    assert_eq!(facts.partial(), Some("macro module"));
    assert!(unreachable_pub(&facts).is_empty());
}

/// The selected branch of `cfg_if!` or `cfg_select!` adds its items and module files, so the facts stay complete.
/// The glob of the `else` branch exports `exported`, and rustc reports `x` of the default branch with its edit.
/// An inactive branch adds nothing: `unix.rs` is absent and `w` has no report. Before, the facts were partial.
#[test]
fn selected_branches() {
    let lib = "cfg_if::cfg_if! {\n    if #[cfg(unix)] {\n        mod unix;\n        pub use unix::*;\n    } else {\n        mod other;\n        pub use other::*;\n    }\n}\nmod private {\n    cfg_select! {\n        windows => { pub fn w() {} }\n        _ => { pub fn x() {} }\n    }\n}\n";
    let facts = read(&[("lib.rs", lib), ("other.rs", "pub fn exported() {}\n")]);
    assert_eq!(facts.partial(), None);
    let paths: Vec<&str> = facts.files().map(|(p, _)| p).collect();
    let found: Vec<_> = unreachable_pub(&facts)
        .into_iter()
        .map(|(file, r)| {
            let range = r.finding.range.clone();
            let edits: Vec<_> = r
                .finding
                .edits()
                .into_iter()
                .map(|(at, _, text)| (lib.get(at), text))
                .collect();
            (paths[file], lib.get(range), edits)
        })
        .collect();
    assert_eq!(
        found,
        [(
            "lib.rs",
            Some("pub fn x()"),
            vec![(Some("pub"), "pub(crate)".to_owned())]
        )]
    );
}

/// An attribute macro can rewrite a foreign function into a method, as `#[wasm_bindgen(static_method_of = X)]` does.
/// Two definitions of `f` in one scope keep one binding. The other one counts as macro output, so `f` gives no report.
/// Before, the check reported the first `f`: js-sys gave 297 reports that rustc does not give. `g` is the control.
#[test]
fn duplicate_name() {
    let lib = "#[bind]\nextern \"C\" {\n    pub fn f();\n}\n#[bind]\nextern \"C\" {\n    #[bind(static_method_of = X)]\n    pub fn f();\n}\nmod private {\n    pub fn g() {}\n}\n";
    let facts = read(&[("lib.rs", lib)]);
    assert_eq!(facts.partial(), None);
    let found: Vec<_> = unreachable_pub(&facts)
        .into_iter()
        .map(|(_, r)| lib.get(r.finding.range))
        .collect();
    assert_eq!(found, [Some("pub fn g()")]);
}

/// Each module file and macro branch names the tree and the item that add it, so a host can apply the attributes
/// of `#[allow(...)] mod a;` to the file `a.rs`. The crate root has none.
#[test]
fn declarations() {
    let lib = "#[allow(dead_code)]\nmod a;\ncfg_select! {\n    _ => { mod b; }\n}\n";
    let facts = read(&[("lib.rs", lib), ("a.rs", "pub fn f() {}\n"), ("b.rs", "")]);
    let paths: Vec<&str> = facts.files().map(|(p, _)| p).collect();
    let mut rows: Vec<_> = (0..paths.len())
        .map(|i| (paths[i], facts.declaration(i).map(|(f, at)| (paths[f], at))))
        .collect();
    rows.sort();
    let call = lib.find("cfg_select").unwrap_or_default();
    let inner = lib.find("mod b").unwrap_or_default();
    assert_eq!(
        rows,
        [
            ("a.rs", Some(("lib.rs", 0))),
            ("b.rs", Some(("lib.rs", inner))),
            ("lib.rs", None),
            ("lib.rs", Some(("lib.rs", call)))
        ]
    );
}
