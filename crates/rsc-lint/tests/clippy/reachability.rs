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
        patch: 0,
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

// The findings of one rule on a crate of one file for a 64-bit target, with the text of each span and its message.
fn crate_findings(lib: &'static str, rule: &'static str, minor: u32) -> Vec<(String, String)> {
    use rsc_lint::{
        Level,
        clippy::{
            config::ClippyConfig,
            verified::{Package, check_crate},
        },
    };
    let input = Input {
        edition: Edition::E2024,
        crates: &[],
        cfg: &|k: &str, v: Option<&str>| Some(k == "target_pointer_width" && v == Some("64")),
    };
    let facts = Crate::read("lib.rs", &input, &mut |p: &str| {
        (p == "lib.rs").then_some(lib.as_bytes())
    });
    let config = ClippyConfig::default();
    let package = Package {
        minor,
        patch: 0,
        config: &config,
        crates: &[],
        macros: &[],
    };
    let level = |e: rsc_lint::catalog::Entry<'static>| if e.name == rule { Level::Warn } else { Level::Allow };
    check_crate(&facts, &package, level)
        .into_iter()
        .filter_map(|(_, found)| found.ok())
        .map(|(_, hit)| {
            (
                lib.get(hit.range.clone()).unwrap_or_default().to_owned(),
                hit.message.to_string(),
            )
        })
        .collect()
}

/// Contract: `result_large_err` reads a lower bound of the layout of the error type on the target: the fields of a
/// struct with their padding, the tag beside an enum whose fields hold no niche, the tag of `Option` without a niche,
/// no padding under `packed`, and the largest variant of an enum error (probe `large141`, run 141: the driver gives
/// exactly these 12 findings). Defect: the 51 corpus findings passed without a finding, and a generic error, a
/// `packed` struct, a trait impl and an error below 128 bytes are the controls.
#[test]
fn large_errors_by_a_lower_bound_of_the_layout() {
    const LIB: &str = "//! Probe: result_large_err on a lower bound of the layout (run 141).\n#![allow(dead_code)]\n\npub struct Position {\n    pub offset: usize,\n    pub line: usize,\n    pub column: usize,\n}\npub struct Span {\n    pub start: Position,\n    pub end: Position,\n}\n// No field has a niche, so the enum needs a tag: 56 bytes.\npub enum Kind {\n    A,\n    B { original: Span },\n    C(u32),\n}\n// 56 + 24 + 48 = 128 bytes, the default threshold.\npub struct Error {\n    kind: Kind,\n    pattern: String,\n    span: Span,\n}\ntype Result<T> = core::result::Result<T, Error>;\n\npub fn p00() -> Result<()> {\n    Ok(())\n}\npub fn p01(x: u8) -> core::result::Result<u8, Error> {\n    Ok(x)\n}\n// 120 bytes: below the threshold.\npub struct Small {\n    pattern: String,\n    span: Span,\n    more: Span,\n}\npub fn p02() -> core::result::Result<(), Small> {\n    Ok(())\n}\n// A niche in a field holds the tag: 49 bytes padded to 56, so 128 bytes.\npub enum Niched {\n    A,\n    B { original: Span, flag: bool },\n}\npub struct NichedError {\n    kind: Niched,\n    pattern: String,\n    span: Span,\n}\npub fn p03() -> core::result::Result<(), NichedError> {\n    Ok(())\n}\n// An enum error: the largest variant holds 144 bytes.\npub enum Large {\n    A(Span, Span, Span),\n    B,\n}\npub fn p04() -> core::result::Result<(), Large> {\n    Ok(())\n}\n// An enum error whose largest variant holds 96 bytes: silent.\npub enum Medium {\n    A(Span, Span),\n    B,\n}\npub fn p05() -> core::result::Result<(), Medium> {\n    Ok(())\n}\n// Methods of an inherent impl and of a trait, but not of a trait impl.\npub struct S;\nimpl S {\n    pub fn p06(&self) -> Result<u8> {\n        Ok(1)\n    }\n}\npub trait T {\n    fn p07(&self) -> Result<u8> {\n        Ok(1)\n    }\n}\nimpl T for S {\n    fn p07(&self) -> Result<u8> {\n        Ok(2)\n    }\n}\n// A generic error: its size depends on the argument.\npub struct Wrap<E> {\n    inner: E,\n    span: Span,\n}\npub fn p08() -> core::result::Result<(), Wrap<[u8; 100]>> {\n    Ok(())\n}\npub fn p09<E>() -> core::result::Result<(), Wrap<E>> {\n    Ok(())\n}\n// Option without a niche adds a tag.\npub struct Opt {\n    a: Option<u64>,\n    b: [u64; 14],\n}\npub fn p10() -> core::result::Result<(), Opt> {\n    Ok(())\n}\n// A packed struct has no padding: 1 + 8 * 15 = 121 bytes, silent.\n#[repr(packed)]\npub struct Packed {\n    a: u8,\n    b: [u64; 15],\n}\npub fn p11() -> core::result::Result<(), Packed> {\n    Ok(())\n}\n// The same fields without `packed`: 128 bytes.\npub struct Unpacked {\n    a: u8,\n    b: [u64; 15],\n}\npub fn p12() -> core::result::Result<(), Unpacked> {\n    Ok(())\n}\npub async fn p13() -> Result<()> {\n    Ok(())\n}\npub fn p14() -> core::result::Result<(), (Span, Span, Position, u64)> {\n    Ok(())\n}\npub fn p15() -> core::result::Result<(), [Box<str>; 8]> {\n    Ok(())\n}\npub fn p16() -> core::result::Result<(), &'static [u8; 1000]> {\n    Ok(())\n}\n";
    let found: Vec<String> = crate_findings(LIB, "clippy::result_large_err", u32::MAX)
        .into_iter()
        .map(|(at, _)| at)
        .collect();
    assert_eq!(
        found,
        [
            "Result<()>",
            "core::result::Result<u8, Error>",
            "core::result::Result<(), NichedError>",
            "core::result::Result<(), Large>",
            "Result<u8>",
            "Result<u8>",
            "core::result::Result<(), Wrap<[u8; 100]>>",
            "core::result::Result<(), Opt>",
            "core::result::Result<(), Unpacked>",
            "Result<()>",
            "core::result::Result<(), (Span, Span, Position, u64)>",
            "core::result::Result<(), [Box<str>; 8]>",
        ]
    );
}

/// Contract: `incompatible_msrv` reports a type, a path and an inherent method of the standard library whose
/// `#[stable]` version is newer than the minimum Rust version, and `#[rustc_const_stable]` for a call in a constant
/// context (probe `msrv141`, run 144: 14 driver findings). The type part of `LazyLock::new` is the one miss: the table
/// does not hold the kind of an item. Defect: the 63 corpus findings passed without a finding. A bound, an item stable
/// before 1.60 and code that a false `cfg` removes are the controls.
#[test]
fn newer_standard_items_by_the_stability_table() {
    const LIB: &str = "//! Probe: incompatible_msrv on the stability table of the standard library (run 143).\n#![feature(custom_inner_attributes)]\n#![clippy::msrv = \"1.60\"]\n#![allow(dead_code, unused_imports)]\nuse std::io::PipeReader;\nuse std::sync::LazyLock;\n\npub fn p00(r: PipeReader) -> PipeReader {\n    r\n}\npub fn p01(times: std::fs::FileTimes) -> std::io::Result<()> {\n    std::fs::set_times(\"x\", times)\n}\npub static P02: u64 = unsafe { std::mem::zeroed() };\npub fn p03() -> u64 {\n    unsafe { std::mem::zeroed() }\n}\npub fn p04(x: &[u8]) -> Option<&[u8; 1]> {\n    x.last_chunk::<1>()\n}\npub fn p05(x: u32) -> u32 {\n    x.div_ceil(2) + u32::BITS\n}\npub fn p06(x: Option<u8>) -> bool {\n    x.is_some_and(|v| v > 1)\n}\npub fn p07() -> usize {\n    std::iter::repeat_n(1, 2).count()\n}\npub static P08: LazyLock<u8> = LazyLock::new(|| 1);\npub fn p09<T: std::io::IsTerminal>(t: T) -> T {\n    t\n}\n// Controls: stable before 1.60.\npub fn p10() -> Vec<u8> {\n    let _ = std::fs::read(\"x\");\n    Vec::new()\n}\npub fn p11(x: u32) -> u32 {\n    x.pow(2).leading_zeros()\n}\n#[cfg(target_arch = \"aarch64\")]\npub mod arm {\n    use core::arch::aarch64 as arch;\n    use core::arch::aarch64::*;\n    pub unsafe fn p12(x: *const u8) -> uint8x16_t {\n        unsafe { vld1q_u8(x) }\n    }\n    pub fn p13(c: u32, d: u64) -> u32 {\n        unsafe { arch::__crc32d(c, d) }\n    }\n    pub unsafe fn p14(x: uint64x2_t) -> u64 {\n        unsafe { vgetq_lane_u64::<1>(x) }\n    }\n}\npub const fn p15(x: &[u8]) -> Option<&[u8; 1]> {\n    x.last_chunk::<1>()\n}\n";
    let since = |version: &str| {
        format!(
            "current MSRV (Minimum Supported Rust Version) is `1.60.0` but this item is stable since `1.{version}.0`"
        )
    };
    let constant = |version: &str| {
        format!(
            "current MSRV (Minimum Supported Rust Version) is `1.60.0` but this item is stable in a `const` context since `1.{version}.0`"
        )
    };
    let mut expected: Vec<(String, String)> = [
        ("PipeReader", since("87")),
        ("PipeReader", since("87")),
        ("std::fs::FileTimes", since("75")),
        ("std::fs::set_times", since("99")),
        ("std::mem::zeroed", constant("75")),
        ("last_chunk::<1>()", since("77")),
        ("div_ceil(2)", since("73")),
        ("is_some_and(|v| v > 1)", since("70")),
        ("std::iter::repeat_n", since("82")),
        ("LazyLock<u8>", since("80")),
        ("LazyLock::new", constant("80")),
        ("last_chunk::<1>()", constant("80")),
    ]
    .into_iter()
    .map(|(at, message)| (at.to_owned(), message))
    .collect();
    let mut found = crate_findings(LIB, "clippy::incompatible_msrv", 60);
    found.sort();
    expected.sort();
    assert_eq!(found, expected);
}
