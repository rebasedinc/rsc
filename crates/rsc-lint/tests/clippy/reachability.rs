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
#[test]
fn unreachable_items() {
    let files = [("lib.rs", LIB), ("open.rs", OPEN), ("closed.rs", CLOSED)];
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
        row("open.rs", "pub fn x()", "pub(super)", true),
    ];
    assert_eq!(found, expected);
}
