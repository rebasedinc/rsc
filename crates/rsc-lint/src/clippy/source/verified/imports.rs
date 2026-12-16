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
        if word(i, "impl")
            && let Some(t) = child(i, N::Type)
        {
            for m in items(i) {
                for path in nodes(m, N::Path).filter(|p| src(*p) == src(t)) {
                    late.add(
                        "clippy::use_self",
                        "unnecessary structure name repetition",
                        path.range(),
                    )
                    .replace(MACHINE, "Self");
                }
            }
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
