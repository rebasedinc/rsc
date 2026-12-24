//! The versions since which the items of the standard library are stable, from the `rust-src` of the pinned toolchain
//! (`cargo xtask std-stability`). An answer is the attribute of the definition, as the pinned Clippy reads it.

use std::collections::BTreeMap;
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

// Each name with the module path or the `@` owner of each definition.
fn rows() -> &'static BTreeMap<&'static str, Vec<(&'static str, Stable)>> {
    static ROWS: OnceLock<BTreeMap<&'static str, Vec<(&'static str, Stable)>>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let mut rows: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for line in TABLE.lines().filter(|l| !l.starts_with('#')) {
            let mut parts = line.split('\t');
            let (Some(owner), Some(Ok(since)), Some(constant), Some(names)) =
                (parts.next(), parts.next().map(str::parse), parts.next(), parts.next())
            else {
                continue;
            };
            let stable = Stable {
                since,
                constant: constant.parse().ok(),
            };
            for name in names.split(' ') {
                rows.entry(name).or_default().push((owner, stable));
            }
        }
        rows
    })
}

// The answer when each definition agrees.
fn single<'r>(mut found: impl Iterator<Item = &'r (&'static str, Stable)>) -> Option<Stable> {
    let (_, first) = *found.next()?;
    found.all(|(_, s)| *s == first).then_some(first)
}

/// The stability of the inherent method or associated item `name` of a standard type. `owner` names the type of
/// the implementation: `slice`, `array`, `str`, `uint` for each unsigned integer, `int` for each signed one, or a
/// type name such as `Option`. `None` when the table holds no single answer.
#[must_use]
pub fn method(owner: &str, name: &str) -> Option<Stable> {
    single(
        rows()
            .get(name)?
            .iter()
            .filter(|(o, _)| o.strip_prefix('@') == Some(owner)),
    )
}

// Whether an implementation in the library gives the standard type `owner` the method or the associated item `name`.
pub(crate) fn inherent(owner: &str, name: &str) -> bool {
    let holds = |o: &str| match o.strip_prefix('@') {
        Some("uint") => owner.starts_with('u') && crate::INTEGERS.contains(&owner),
        Some("int") => owner.starts_with('i') && crate::INTEGERS.contains(&owner),
        Some("$") => crate::INTEGERS.contains(&owner),
        found => found == Some(owner),
    };
    rows().get(name).is_some_and(|all| all.iter().any(|(o, _)| holds(o)))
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
    let found: Vec<_> = rows()
        .get(*name)?
        .iter()
        .filter(|(o, _)| !o.starts_with('@') && o.starts_with("core::arch") == arch)
        .collect();
    let module = module.join("::");
    let below = |(o, _): &&(&str, Stable)| {
        let own = o.split_once("::").map_or("", |(_, m)| m);
        own == module || own.strip_prefix(module.as_str()).is_some_and(|m| m.starts_with("::"))
    };
    single(found.into_iter().filter(|f| arch || below(f)))
}
