use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, files: &[(&str, &str)], limit: usize) {
    let top = items(root).collect::<Vec<_>>();
    for e in nodes(root, N::Expression) {
        if let Some(args) = src(e).strip_prefix("print!(").and_then(|s| s.strip_suffix(')')) {
            out.add(
                "clippy::nonstandard_macro_braces",
                "use of irregular braces for `print!` macro",
                e.range(),
            )
            .replace(MACHINE, format!("print!{{{args}}}"));
        }
    }
    for &(file, text) in files {
        if let Some(key) = file.strip_suffix("/mod.rs")
            && top.iter().any(|m| word(*m, "mod") && name(*m) == Some(key))
        {
            out.add(
                "clippy::mod_module_files",
                format!("`mod.rs` files are not allowed, found `{file}`"),
                0..0,
            )
            .included = true;
        } else if let Some(key) = file.strip_suffix(".rs")
            && top.iter().any(|m| word(*m, "mod") && name(*m) == Some(key))
            && text.lines().any(|l| l.contains("mod ") && l.ends_with(';'))
        {
            out.add(
                "clippy::self_named_module_files",
                format!("`mod.rs` files are required, found `{file}`"),
                0..0,
            )
            .included = true;
        }
    }
    for &i in &top {
        if src(i).contains("macro_rules!")
            && src(i).contains("crate::")
            && !src(i).contains("$crate::")
            && let Some(r) = token(i, "crate")
        {
            out.add(
                "clippy::crate_in_macro_def",
                "`crate` references the macro call's crate",
                r,
            )
            .replace(MACHINE, "$crate");
        }
    }
    for (idx, &i) in top.iter().enumerate() {
        if !word(i, "mod") {
            continue;
        }
        if let Some(a) = child(i, N::Attribute)
            && let Some(file) = src(a).strip_prefix("#[path=\"").and_then(|s| s.strip_suffix("\"]"))
            && let Some(first) = top[..idx]
                .iter()
                .find(|t| name(**t) == file.strip_suffix(".rs") && word(**t, "mod"))
        {
            out.add(
                "clippy::duplicate_mod",
                format!("file is loaded as a module multiple times: `{file}`"),
                first.range(),
            )
            .also(i.range());
        }
        if src(i).starts_with("#[cfg(test)]")
            && let Some(m) = token(i, "mod")
            && let Some(id) = ident(i)
            && let Some(after) = top.get(idx + 1)
            && let Some(prev) = idx.checked_sub(1).and_then(|j| top.get(j))
        {
            let hit = out
                .add(
                    "clippy::items_after_test_module",
                    "items after a test module",
                    m.start..id.end,
                )
                .also(signature(*after));
            if idx + 2 == top.len() {
                let moved = i.range().end..after.range().end;
                hit.parts(
                    MACHINE,
                    vec![(end_of(*prev), slice(i, moved.clone()).into()), (moved, String::new())],
                );
            }
        }
    }
    for i in top {
        if let Some(e) = child(i, N::Expression)
            && let Some(path) = src(e)
                .strip_prefix("include_str!(\"")
                .and_then(|s| s.strip_suffix("\")"))
            && files.iter().any(|(k, v)| *k == path && v.len() > limit)
        {
            out.add(
                "clippy::large_include_file",
                "attempted to include a large file",
                e.range(),
            );
        }
        if word(i, "enum") {
            for p in fields(i).collect::<Vec<_>>().windows(2) {
                // Clippy reports the name of the variant and points to the name before it.
                if name(p[0]) > name(p[1])
                    && let (Some(at), Some(before)) = (ident(p[1]), ident(p[0]))
                {
                    out.add(
                        "clippy::arbitrary_source_item_ordering",
                        "incorrect ordering of items (must be alphabetically ordered)",
                        at,
                    )
                    .also(before);
                }
            }
        }
        if function(i)
            && src(i).starts_with("#[test]")
            && let Some(r) = token(i, "fn")
        {
            out.add(
                "clippy::tests_outside_test_module",
                "this function marked with `#[test]` is outside a `#[cfg(test)]` module",
                r.start..i.range().end,
            );
            if let Some(k) = name(i).and_then(|s| s.strip_prefix("test_"))
                && let Some(id) = ident(i)
            {
                out.add(
                    "clippy::redundant_test_prefix",
                    "redundant `test_` prefix in test function name",
                    id,
                )
                .replace(REVIEW, k.to_owned());
            }
        }
    }
}
