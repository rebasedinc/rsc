use super::*;

pub(super) fn run(
    root: Node<'_>,
    out: &mut Output,
    limit: usize,
    rename: (&str, &str),
    crates: &[&str],
    exports: Exports<'_>,
) {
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
        // Clippy reports an item with the scope of the crate root in a module that the crate does not export.
        for item in nodes(i, N::Item) {
            let (Some(v), Some(facts)) = (child(item, N::Visibility), exports.item(item)) else {
                continue;
            };
            let module = exports.krate.facts.module(facts.module);
            if facts.nominal == rsc_resolve::Visibility::Restricted(0)
                && facts.owner == rsc_resolve::Owner::Module
                && !facts.macros
                && exports.private(item)
                && module.is_some_and(|m| {
                    m.largest
                        .is_none_or(|e| e.reexported != rsc_resolve::Visibility::Public)
                })
            {
                // An item ends with its name. A `use` item with a group or a glob has no name and ends with `;`.
                let full = item.range().end;
                let end = if word(item, "use") {
                    full - usize::from(src(item).ends_with(';') && !word(item, "{") && !word(item, "*"))
                } else if word(item, "crate") {
                    ident_last(item)
                } else {
                    title(item).map_or(full, |r| r.end)
                };
                late.add(
                    "clippy::redundant_pub_crate",
                    format!("pub(crate) {} inside private module", kind_name(item)),
                    declared(item).start..end,
                )
                .edit(v.range(), MACHINE, "pub");
            }
        }
        // An implementation in a module or a function belongs to the item that holds it.
        for imp in nodes(i, N::Item).filter(|n| word(*n, "impl")) {
            use_self(root, imp, &mut late);
        }
        // A `use`, a visibility and the name of a macro hold no path that Clippy checks.
        let skipped: Vec<Span> = nodes(i, N::Item)
            .filter(|u| word(*u, "use"))
            .chain(nodes(i, N::Visibility))
            .map(|n| n.range())
            .chain(
                nodes(i, N::Expression)
                    .filter(|e| child(*e, N::TokenTree).is_some())
                    .filter_map(first)
                    .map(|n| n.range()),
            )
            .collect();
        for p in nodes(i, N::Path).filter(|p| {
            !skipped
                .iter()
                .any(|r| r.start <= p.range().start && p.range().end <= r.end)
        }) {
            if let Some(span) = absolute(root, p, limit, crates) {
                late.add(
                    "clippy::absolute_paths",
                    "consider bringing this path into scope with the `use` keyword",
                    span,
                );
            }
        }
    }
    out.0.extend(late.0);
}

// `use_self` as the pinned rule reads the file: in an implementation without generics for a struct, an enum or a
// union of the file, each type and each path that names that type, also in a generic argument. An inner item and a
// macro keep the name. A trait of the file can name the type in a signature, so the check leaves those signatures alone.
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
    // A tuple variant that no call follows is a function value. Its type is not `Self`, and the pinned rule compares
    // the type of the expression (toml_edit: `.map(Item::Value)`).
    let tuples: Vec<&str> = nodes(root, N::Item)
        .filter(|d| named(*d, &["enum"]))
        .flat_map(|d| d.child_nodes().filter(|f| f.kind() == N::Field))
        .filter(|f| {
            title(*f).is_some_and(|r| {
                f.source()
                    .get(r.end..f.range().end)
                    .is_some_and(|t| t.trim_ascii_start().starts_with(b"("))
            })
        })
        .filter_map(name)
        .collect();
    let mut seen = Vec::new();
    for m in items(i) {
        let inner: Vec<Span> = nodes(m, N::Item)
            .filter(|x| x.range() != m.range())
            .map(|x| x.range())
            .collect();
        let typed: Vec<usize> = nodes(m, N::Postfix)
            .filter(|c| method_name(*c).is_none() && src(*c).ends_with(')'))
            .filter_map(first)
            .chain(nodes(m, N::Pattern).flat_map(|q| q.child_nodes()))
            .filter(|x| x.kind() == N::Path)
            .map(|x| x.range().start)
            .collect();
        let head = signature(m);
        for p in nodes(m, N::Path) {
            let r = p.range();
            if inner.iter().any(|x| x.start <= r.start && r.end <= x.end)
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
            if !typed.contains(&r.start)
                && src(p)
                    .strip_prefix(key)
                    .and_then(|v| v.strip_prefix("::"))
                    .is_some_and(|v| tuples.contains(&v))
            {
                continue;
            }
            seen.push(r.start);
            out.add("clippy::use_self", "unnecessary structure name repetition", at)
                .replace(MACHINE, "Self");
        }
    }
}

// Traits of the standard library. A path through one of them names a trait item. `Error` is also a type of `io`.
pub(super) const TRAITS: &[&str] = &[
    "From",
    "Into",
    "TryFrom",
    "TryInto",
    "Default",
    "Clone",
    "Display",
    "Debug",
    "Write",
    "Read",
    "BufRead",
    "Seek",
    "Iterator",
    "IntoIterator",
    "DoubleEndedIterator",
    "ExactSizeIterator",
    "Extend",
    "FromIterator",
    "FromStr",
    "ToString",
    "ToOwned",
    "AsRef",
    "AsMut",
    "Borrow",
    "BorrowMut",
    "Hash",
    "Hasher",
    "BuildHasher",
    "PartialEq",
    "PartialOrd",
    "Ord",
    "Add",
    "Sub",
    "Mul",
    "Div",
    "Rem",
    "Neg",
    "Not",
    "Deref",
    "DerefMut",
    "Drop",
    "Any",
    "Future",
];

// The range of a path through the root of a crate with more segments than `limit`, as the pinned `absolute_paths`
// counts them. The variant of an enum and the item of a trait add no segment. Before an associated function or
// constant, the type is the path that rustc resolves, so Clippy reports the type alone.
fn absolute(root: Node<'_>, p: Node<'_>, limit: usize, crates: &[&str]) -> Option<Span> {
    let text = src(p);
    if text.starts_with('<') || text.contains("::<") {
        return None;
    }
    // Each segment, split at `::` outside generic arguments. A leading `::` names the root.
    let (mut parts, mut depth, mut start, mut prev) = (Vec::new(), 0_usize, 0, ' ');
    for (k, c) in text.char_indices() {
        match c {
            '<' => depth += 1,
            '>' if prev != '-' => depth = depth.saturating_sub(1),
            ':' if depth == 0 && prev == ':' => {
                parts.push(start..k - 1);
                start = k + 1;
            }
            _ => {}
        }
        prev = c;
    }
    parts.push(start..text.len());
    let name = |r: &Span| text.get(r.clone()).map(|s| s.split('<').next().unwrap_or(s).trim());
    let rooted = parts.first().is_some_and(Span::is_empty);
    let segments: Vec<&str> = parts.iter().skip(usize::from(rooted)).filter_map(name).collect();
    let [first, .., before, last] = segments[..] else {
        return None;
    };
    // A module of the file or an import can have the name of a crate.
    let shadowed = nodes(root, N::Item).any(|d| {
        let text = src(d).trim_end_matches(';');
        word(d, "mod") && name_of(d) == Some(first)
            || word(d, "use") && (text.ends_with(&format!("::{first}")) || text.ends_with(&format!(" as {first}")))
    });
    let external = ["std", "core", "alloc"].contains(&first) || crates.contains(&first);
    if !(rooted || first == "crate" || external && !shadowed) {
        return None;
    }
    let camel = |s: &str| s.starts_with(|c: char| c.is_ascii_uppercase());
    let upper = |s: &str| {
        s.chars()
            .all(|c| c.is_ascii_uppercase() || c == '_' || c.is_ascii_digit())
    };
    let named = nodes(root, N::Item).any(|d| word(d, "trait") && name_of(d) == Some(before));
    let (count, span) =
        if camel(before) && !upper(before) && (camel(last) && !upper(last) || TRAITS.contains(&before) || named) {
            (segments.len() - 1, p.range())
        } else if camel(before) && !upper(before) {
            // A type before an associated item: rustc resolves the path of the type.
            let end = p.range().start + parts.get(parts.len() - 2)?.end;
            (segments.len() - 1, p.range().start..end)
        } else {
            (segments.len(), p.range())
        };
    (count > limit).then_some(span)
}
fn name_of(n: Node<'_>) -> Option<&str> {
    title(n).map(|r| slice(n, r))
}

// The end of the last name of an item, such as the new name of an external crate.
fn ident_last(n: Node<'_>) -> usize {
    let full = n.range().end;
    n.children()
        .filter_map(|c| match c {
            Element::Token(Kind::Ident | Kind::RawIdent, r) => Some(r.end),
            _ => None,
        })
        .last()
        .unwrap_or(full)
}

// The description of the kind of an item that rustc gives.
fn kind_name(n: Node<'_>) -> &'static str {
    let names = [
        ("fn", "function"),
        ("use", "import"),
        ("mod", "module"),
        ("struct", "struct"),
        ("enum", "enum"),
        ("union", "union"),
        ("trait", "trait"),
        ("type", "type alias"),
        ("const", "constant"),
    ];
    match names.into_iter().find(|(w, _)| word(n, w)) {
        Some((_, name)) => name,
        None if word(n, "static") && word(n, "mut") => "mutable static",
        None if word(n, "static") => "static",
        None => "extern crate",
    }
}
