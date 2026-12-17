use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, limit: usize, rename: (&str, &str)) {
    let mut late = Output::default();
    for i in items(root) {
        if let Some(path) = src(i).strip_prefix("use ").and_then(|s| s.strip_suffix(';'))
            && let Some(r) = sub(i, path)
        {
            let (original, alias) = path
                .split_once(" as ")
                .map_or((path, None), |(item, name)| (item, Some(name)));
            if original == rename.0 && alias != Some(rename.1) {
                out.add(
                    "clippy::missing_enforced_import_renames",
                    "this import should be renamed",
                    r.clone(),
                )
                .replace(MACHINE, format!("{original} as {}", rename.1));
            }
            if path == "std::fmt::Write"
                && nodes(root, N::Postfix).any(|m| method(m, "write_str").is_some())
                && single_use(root, "Write").is_some()
            {
                out.add(
                    "clippy::unused_trait_names",
                    "importing trait that is only used anonymously",
                    r.end - 5..r.end,
                )
                .edit(r.end..r.end, MACHINE, " as _");
            }
            match original {
                "std::collections::BTreeMap" | "std::vec::Vec" => late
                    .add(
                        "clippy::std_instead_of_alloc",
                        "used import from `std` instead of `alloc`",
                        r.start..r.start + 3,
                    )
                    .replace(MACHINE, "alloc"),
                "std::fmt::Write" | "std::fmt::Display" => late
                    .add(
                        "clippy::std_instead_of_core",
                        "used import from `std` instead of `core`",
                        r.start..r.start + 3,
                    )
                    .replace(MACHINE, "core"),
                "alloc::fmt::Display" | "alloc::fmt::Write" => late
                    .add(
                        "clippy::alloc_instead_of_core",
                        "used import from `alloc` instead of `core`",
                        r.start..r.start + 5,
                    )
                    .replace(MACHINE, "core"),
                _ => {
                    if let Some(prefix) = path.strip_suffix("::*")
                        && let Some(def) = items(root).find(|d| name(*d) == Some(prefix))
                    {
                        let used: Vec<_> = items(def)
                            .chain(fields(def))
                            .filter_map(name)
                            .filter(|s| occurrences(root, s).nth(1).is_some())
                            .collect();
                        if used.is_empty() {
                            continue;
                        }
                        let msg = if word(def, "enum") {
                            late.add("clippy::enum_glob_use", "usage of wildcard import for enum variants", r)
                        } else {
                            late.add("clippy::wildcard_imports", "usage of wildcard import", r)
                        };
                        let names = if used.len() == 1 {
                            used[0].to_owned()
                        } else {
                            format!("{{{}}}", used.join(", "))
                        };
                        msg.replace(MACHINE, format!("{prefix}::{names}"));
                    }
                }
            }
        }
        if word(i, "mod") && child(i, N::Visibility).is_none() {
            for item in items(i) {
                if let Some(v) = child(item, N::Visibility)
                    && src(v) == "pub(crate)"
                {
                    late.add(
                        "clippy::redundant_pub_crate",
                        "pub(crate) struct inside private module",
                        item.range().start..item.range().end - usize::from(src(item).ends_with(';')),
                    )
                    .edit(v.range(), MACHINE, "pub");
                }
            }
        }
        // An implementation in a module or a function belongs to the item that holds it.
        for imp in nodes(i, N::Item).filter(|n| word(*n, "impl")) {
            use_self(root, imp, &mut late);
        }
        for p in nodes(i, N::Path) {
            if let Some(base) = src(p).strip_suffix("::new")
                && base.starts_with("std::")
                && base.split("::").count() > limit
            {
                late.add(
                    "clippy::absolute_paths",
                    "consider bringing this path into scope with the `use` keyword",
                    p.range().start..p.range().start + base.len(),
                );
            }
        }
    }
    out.0.extend(late.0);
}

// `use_self` as the pinned rule reads the file: in an implementation without generics for a struct, an enum or a
// union of the file, each type and each path that names that type. A generic argument, an inner item and a macro
// keep the name. A trait of the file can name the type in a signature, so the check leaves those signatures alone.
fn use_self(root: Node<'_>, i: Node<'_>, out: &mut Output) {
    let types: Vec<_> = i.child_nodes().filter(|t| t.kind() == N::Type).collect();
    let trait_impl = word(i, "for");
    let Some(&own) = types.get(usize::from(trait_impl)) else {
        return;
    };
    let key = src(own);
    let named =
        |d: Node<'_>, kinds: &[&str]| kinds.iter().any(|k| word(d, k)) && title(d).is_some_and(|r| slice(d, r) == key);
    if child(i, N::Generics).is_some()
        || !identifier(own)
        || !nodes(root, N::Item).any(|d| named(d, &["struct", "enum", "union"]))
    {
        return;
    }
    let local = types
        .first()
        .filter(|_| trait_impl)
        .map(|t| src(*t).rsplit("::").next().unwrap_or_default());
    let fixed = local.is_some_and(|t| {
        nodes(root, N::Item).any(|d| {
            word(d, "trait") && title(d).is_some_and(|r| slice(d, r) == t) && occurrences(d, key).next().is_some()
        })
    });
    let mut seen = Vec::new();
    for m in items(i) {
        let inner: Vec<Span> = nodes(m, N::Item)
            .filter(|x| x.range() != m.range())
            .map(|x| x.range())
            .collect();
        let head = signature(m);
        for p in nodes(m, N::Path) {
            let r = p.range();
            let generic = ancestors(m, p).into_iter().any(|a| {
                matches!(a.kind(), N::Type | N::Path) && slice(a, a.range().start..r.start).contains(['<', '('])
            });
            if generic
                || inner.iter().any(|x| x.start <= r.start && r.end <= x.end)
                || fixed && word(m, "fn") && head.start <= r.start && r.end <= head.end
                || seen.contains(&r.start)
            {
                continue;
            }
            let at = if src(p) == key {
                r.clone()
            } else if src(p).strip_prefix(key).is_some_and(|rest| rest.starts_with("::")) {
                r.start..r.start + key.len()
            } else {
                continue;
            };
            seen.push(r.start);
            out.add("clippy::use_self", "unnecessary structure name repetition", at)
                .replace(MACHINE, "Self");
        }
    }
}
