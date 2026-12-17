use super::*;

// The opening delimiter that Clippy takes as standard for each of these macros.
const DELIMITERS: [(&str, char); 13] = [
    ("assert_matches", '('),
    ("cfg_select", '{'),
    ("debug_assert_matches", '('),
    ("eprint", '('),
    ("eprintln", '('),
    ("format", '('),
    ("format_args", '('),
    ("matches", '('),
    ("print", '('),
    ("println", '('),
    ("vec", '['),
    ("write", '('),
    ("writeln", '('),
];

pub(super) fn run(root: Node<'_>, out: &mut Output, files: &[(&str, &str)], limit: usize, braces: &[(&str, char)]) {
    let top = items(root).collect::<Vec<_>>();
    // A macro statement with braces has no semicolon. Another delimiter needs one, unless the statement is last.
    let unclosed: Vec<_> = nodes(root, N::Block)
        .flat_map(|b| {
            let mut statements: Vec<_> = b.child_nodes().collect();
            statements.pop();
            statements
        })
        .filter(|s| !src(*s).ends_with(';'))
        .filter_map(one)
        .map(|e| e.range())
        .collect();
    for e in nodes(root, N::Expression) {
        // A setting of the package replaces the standard delimiter of a macro.
        if let (Some(key), Some(tokens)) = (called(e), child(e, N::TokenTree))
            && let Some(&(_, wanted)) = braces.iter().chain(&DELIMITERS).find(|(k, _)| *k == key)
            && !src(tokens).starts_with(wanted)
            && let Some(inner) = src(tokens).get(1..src(tokens).len().saturating_sub(1))
        {
            let close = match wanted {
                '(' => ')',
                '[' => ']',
                _ => '}',
            };
            let end = if unclosed.contains(&e.range()) { ";" } else { "" };
            out.add(
                "clippy::nonstandard_macro_braces",
                format!("use of irregular braces for `{key}!` macro"),
                e.range(),
            )
            .replace(MACHINE, format!("{key}!{wanted}{inner}{close}{end}"));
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
    // Clippy reads each exported `macro_rules!` item for the first `crate::` without `$`.
    for i in nodes(root, N::Item).filter(|i| name(*i) == Some("macro_rules")) {
        let tokens: Vec<_> = i
            .tokens()
            .filter(|(k, _)| !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
            .map(|(_, r)| r)
            .collect();
        let text = |r: &Span| slice(i, r.clone());
        if i.child_nodes()
            .any(|a| a.kind() == N::Attribute && src(a).starts_with("#[macro_export"))
            && let Some(found) = tokens
                .windows(4)
                .find(|w| text(&w[0]) != "$" && text(&w[1]) == "crate" && text(&w[2]) == ":" && text(&w[3]) == ":")
        {
            out.add(
                "clippy::crate_in_macro_def",
                "`crate` references the macro call's crate",
                found[1].clone(),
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
