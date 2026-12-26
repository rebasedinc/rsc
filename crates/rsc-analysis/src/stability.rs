//! The versions since which the items of the standard library are stable, from the `rust-src` of the pinned toolchain
//! (`cargo xtask std-stability`). An answer is the attribute of the definition, as the pinned Clippy reads it.

use std::sync::OnceLock;

const TABLE: &str = include_str!("stability.tsv");

/// The Rust 1.x minor versions of `#[stable]` and of `#[rustc_const_stable]`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stable {
    /// The item is stable since Rust 1.`since`.0.
    pub since: u16,
    /// The item is stable in a `const` context since this minor version.
    pub constant: Option<u16>,
}

// Each definition, by its name and the module path or the `@` owner around it.
type Row = (&'static str, &'static str, Stable);

// The definitions of a name.
fn rows(name: &str) -> &'static [Row] {
    static ROWS: OnceLock<Vec<Row>> = OnceLock::new();
    let rows = ROWS.get_or_init(|| {
        let mut rows = Vec::new();
        for line in TABLE.lines().filter(|l| !l.starts_with('#')) {
            let mut parts = line.split('\t');
            let (Some(owner), Some(Ok(since)), Some(constant), Some(names)) =
                (parts.next(), parts.next().map(str::parse), parts.next(), parts.next())
            else {
                continue;
            };
            let constant = constant.parse().ok();
            rows.extend(names.split(' ').map(|name| (name, owner, Stable { since, constant })));
        }
        rows.sort_unstable_by_key(|r| (r.0, r.1));
        rows
    });
    let start = rows.partition_point(|r| r.0 < name);
    let own = &rows[start..];
    &own[..own.partition_point(|r| r.0 == name)]
}

// The answer when each definition agrees.
fn single<'r>(mut found: impl Iterator<Item = &'r Row>) -> Option<Stable> {
    let (.., first) = *found.next()?;
    found.all(|(.., s)| *s == first).then_some(first)
}

/// The stability of the inherent method or associated item `name` of a standard type. `owner` names the type of
/// the implementation: `slice`, `array`, `str`, `uint` for each unsigned integer, `int` for each signed one, or a
/// type name such as `Option`. `None` when the table holds no single answer.
#[must_use]
pub fn method(owner: &str, name: &str) -> Option<Stable> {
    single(rows(name).iter().filter(|(_, o, _)| o.strip_prefix('@') == Some(owner)))
}

/// The stability of the item at `path` below `std`, `core` or `alloc`, such as `std::io::PipeReader`. A re-export
/// keeps the stability of its definition, which stands in the module of the path or below it. An intrinsic of
/// `core::arch` can also stand in a module that several architectures share.
#[must_use]
pub fn item(path: &str) -> Option<Stable> {
    let segments: Vec<&str> = path.split("::").collect();
    let [krate, module @ .., name] = segments.as_slice() else {
        return None;
    };
    if !matches!(*krate, "std" | "core" | "alloc") {
        return None;
    }
    let arch = module.first() == Some(&"arch");
    let module = module.join("::");
    single(rows(name).iter().filter(|(_, o, _)| {
        let own = o.split_once("::").map_or("", |(_, m)| m);
        let below = own == module || own.strip_prefix(module.as_str()).is_some_and(|m| m.starts_with("::"));
        !o.starts_with('@') && o.starts_with("core::arch") == arch && (arch || below)
    }))
}
