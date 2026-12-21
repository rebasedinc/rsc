//! The names that the items and the imports of one file bind at a byte.
use rsc_resolve::written;
use rsc_syntax::{Edition, parse};

const SOURCE: &str = "\
use std::collections::{HashMap, hash_map::{self, Entry as Slot}};
use ::core::fmt::*;
use std::io::Write as _;
struct Point;
impl Point { fn method(&self) {} }
mod inner {
    pub fn deep() { /*a*/ }
    const LIMIT: u8 = 1;
}
fn outer() {
    use std::mem::swap;
    fn helper() { /*b*/ }
    { static COUNT: u8 = 0; /*c*/ }
}
macro_rules! make { () => {} }
";

/// Contract: `written` gives each name that the items and the `use` items bind at a byte, as the file writes them:
/// the names of each block around the byte, the innermost block first, then the names of its module. The names around
/// a module do not reach its body, and the names of a block reach a function in it. A name of a block has its mark.
/// Catches a name of the file in an inline module, a function that loses the names of the block around it, a name of
/// a block that does not hold the byte, a `use` tree with a wrong path, alias, `self` or `::`, a name for `as _`, a
/// member of an `impl` as a name of its module, and a name of a module with the mark of a block.
/// Oracle: the Rust reference (Scopes, Use declarations), applied by hand to `SOURCE`.
#[test]
fn names_of_the_scopes_at_a_byte() {
    let tree = parse(SOURCE.as_bytes(), Edition::E2024);
    let at = |mark: &str| {
        let names = written(tree.root(), SOURCE.find(mark).expect("mark") + 1);
        let shown = names.iter().map(|w| {
            format!(
                "{}{} {} {}{}",
                if w.block { "block " } else { "" },
                w.keyword,
                w.name,
                if w.global { "::" } else { "" },
                w.path.join("::")
            )
        });
        shown.collect::<Vec<_>>()
    };
    let file = [
        "use HashMap std::collections::HashMap",
        "use hash_map std::collections::hash_map",
        "use Slot std::collections::hash_map::Entry",
        "use * ::core::fmt",
        "struct Point ",
        "mod inner ",
        "fn outer ",
        "macro_rules make ",
    ];
    let block = ["block use swap std::mem::swap", "block fn helper "];
    assert_eq!(at("/*a*/"), ["fn deep ", "const LIMIT "]);
    assert_eq!(at("/*b*/"), [&block[..], &file[..]].concat());
    assert_eq!(
        at("/*c*/"),
        [&["block static COUNT "][..], &block[..], &file[..]].concat()
    );
}
