//! The macros and attributes that can show their input to external Rust code.

use rsc_syntax::{Edition, Kind, lex};

/// The macros of the standard prelude that an item of the file binds to another macro. That macro can read tokens
/// that the standard one does not read. A glob import or another file can also bind one, as for rustfmt.
#[derive(Clone, Copy, Default)]
pub(super) struct Rebound {
    /// A `use` item or a `macro_rules!` definition binds `derive`.
    pub(super) derive: bool,
    /// A `use` item or a `macro_rules!` definition binds `test` or `bench`.
    pub(super) test: bool,
    /// A bit for each name in `STANDARD` that a `use` item or a `macro_rules!` definition binds.
    pub(super) calls: u32,
    /// A `use` item or a `macro_rules!` definition binds `cfg_select`.
    pub(super) select: bool,
}

/// The macros of the standard library that read their input only as Rust. They cannot see a comma at the end of a
/// list, or whether two marks touch.
const STANDARD: [&[u8]; 21] = [
    b"assert",
    b"assert_eq",
    b"assert_ne",
    b"dbg",
    b"debug_assert",
    b"debug_assert_eq",
    b"debug_assert_ne",
    b"eprint",
    b"eprintln",
    b"format",
    b"format_args",
    b"matches",
    b"panic",
    b"print",
    b"println",
    b"todo",
    b"unimplemented",
    b"unreachable",
    b"vec",
    b"write",
    b"writeln",
];

impl Rebound {
    /// Note that the file binds a name.
    pub(super) fn bind(&mut self, name: &[u8]) {
        let name = name.strip_prefix(b"r#").unwrap_or(name);
        self.derive |= name == b"derive";
        self.test |= standard_test(name);
        self.select |= name == b"cfg_select";
        if let Ok(at) = STANDARD.binary_search(&name) {
            self.calls |= 1 << at;
        }
    }

    /// Add the names that an outer scope binds.
    pub(super) fn join(&mut self, outer: Self) {
        self.derive |= outer.derive;
        self.test |= outer.test;
        self.calls |= outer.calls;
        self.select |= outer.select;
    }

    /// Note the names that an import binds. `tree` is the text behind `use`. The standard library binds its own macros.
    pub(super) fn import(&mut self, tree: &[u8], edition: Edition) {
        let root = tree.strip_prefix(b"::").unwrap_or(tree);
        if [b"std::".as_slice(), b"core::", b"alloc::"]
            .iter()
            .any(|k| root.starts_with(k))
        {
            return;
        }
        // A name before `::` is a path segment, and a name before `as` gets another name.
        let mut words = lex(tree, edition)
            .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
            .peekable();
        while let Some(t) = words.next() {
            if matches!(t.kind, Kind::Ident | Kind::RawIdent)
                && !words
                    .peek()
                    .is_some_and(|n| matches!(&tree[n.range.clone()], b":" | b"as"))
            {
                self.bind(&tree[t.range]);
            }
        }
    }

    /// Is this path a macro of the standard library that reads its input only as Rust?
    pub(super) fn standard_call(self, path: &[u8]) -> bool {
        let root = path.strip_prefix(b"::").unwrap_or(path);
        let krate = [b"std::".as_slice(), b"core::", b"alloc::"];
        match krate.iter().find_map(|k| root.strip_prefix(*k)) {
            Some(name) => STANDARD.binary_search(&name).is_ok(),
            None => STANDARD.binary_search(&path).is_ok_and(|at| self.calls & 1 << at == 0),
        }
    }
}

/// The standard `test` and `bench` attributes read the signature of their function and no other token.
pub(super) fn standard_test(name: &[u8]) -> bool {
    matches!(name, b"test" | b"bench")
}

/// These built-in attributes have no procedural macro entry point, and an import cannot shadow them. `test`, `derive`
/// and `global_allocator` are macros of the standard prelude, so an import can replace them. Unknown paths retain the
/// full token contract. The compiler gives the attributes of these tools to no macro.
pub(super) fn inert(path: &[u8]) -> bool {
    const TOOLS: [&[u8]; 4] = [b"clippy::", b"diagnostic::", b"rustfmt::", b"rust_analyzer::"];
    TOOLS.iter().any(|tool| path.starts_with(tool))
        || matches!(
            path,
            b"cfg"
                | b"doc"
                | b"allow"
                | b"warn"
                | b"deny"
                | b"forbid"
                | b"expect"
                | b"no_std"
                | b"no_main"
                | b"feature"
                | b"repr"
                | b"inline"
                | b"track_caller"
                | b"macro_export"
                | b"macro_use"
                | b"windows_subsystem"
                | b"cold"
                | b"must_use"
                | b"deprecated"
                | b"path"
                | b"target_feature"
                | b"naked"
                | b"no_mangle"
                | b"export_name"
                | b"link"
                | b"link_name"
                | b"link_section"
                | b"link_ordinal"
                | b"no_link"
                | b"used"
                | b"non_exhaustive"
                | b"automatically_derived"
                | b"ignore"
                | b"should_panic"
                | b"panic_handler"
                | b"no_builtins"
                | b"instruction_set"
                | b"debugger_visualizer"
                | b"collapse_debuginfo"
                | b"recursion_limit"
                | b"type_length_limit"
                | b"crate_name"
                | b"crate_type"
                | b"no_implicit_prelude"
                | b"proc_macro"
                | b"proc_macro_derive"
                | b"proc_macro_attribute"
        )
}
