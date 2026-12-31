//! The macros that read their input only as Rust.

use rsc_syntax::{Edition, Kind, lex};

/// The macros of the standard prelude that an item of the file binds to another macro. That macro can read tokens
/// that the standard one does not read. A glob import or another file can also bind one, as for rustfmt.
#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) struct Rebound {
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
        self.select |= name == b"cfg_select";
        if let Ok(at) = STANDARD.binary_search(&name) {
            self.calls |= 1 << at;
        }
    }

    /// Add the names that an outer scope binds.
    pub(super) fn join(&mut self, outer: Self) {
        self.calls |= outer.calls;
        self.select |= outer.select;
    }

    /// Note the names that an import binds. `tree` is the text behind `use`. The standard library binds its own macros.
    pub(super) fn import(&mut self, tree: &[u8], edition: Edition) {
        let mut words = lex(tree, edition)
            .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
            .peekable();
        // The open lists, and those of them without a name in front.
        let (mut lists, mut roots) = (0_usize, 0_usize);
        // Does the path start with a crate of the standard library?
        let mut standard = None;
        while let Some(t) = words.next() {
            let text = &tree[t.range];
            match t.kind {
                Kind::Punct(b'{') => {
                    lists += 1;
                    roots += usize::from(standard.is_none());
                }
                Kind::Punct(b'}') => {
                    lists = lists.saturating_sub(1);
                    roots = roots.min(lists);
                }
                Kind::Punct(b',') if lists == roots => standard = None,
                Kind::Ident | Kind::RawIdent | Kind::Keyword => {
                    let is_standard = *standard.get_or_insert(matches!(text, b"std" | b"core" | b"alloc"));
                    // A name before `::` is a path segment, and a name before `as` gets another name.
                    let next = words.peek().map(|n| &tree[n.range.clone()]);
                    if !is_standard && !matches!(next, Some(b":" | b"as")) {
                        self.bind(text);
                    }
                }
                _ => {}
            }
        }
    }

    /// Is this path a macro of the standard library that reads its input only as Rust?
    pub(super) fn standard_call(self, path: &[u8]) -> bool {
        let root = path.strip_prefix(b"::").unwrap_or(path);
        let krate = [b"std::".as_slice(), b"core::", b"alloc::"];
        match krate.iter().find_map(|k| root.strip_prefix(*k)) {
            Some(name) => STANDARD.binary_search(&name).is_ok(),
            // A parent file can define a vector macro that distinguishes a trailing comma.
            None if path == b"vec" => false,
            None => STANDARD.binary_search(&path).is_ok_and(|at| self.calls & 1 << at == 0),
        }
    }
}
