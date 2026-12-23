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

pub(super) fn run(
    root: Node<'_>,
    out: &mut Output,
    files: &[(&str, &str)],
    limit: usize,
    braces: &[(&str, char)],
    ordering: &[&str],
    exports: Exports<'_>,
) {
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
            // The driver reads the source before the expansion, where an argument of a macro is no call.
            && !ancestors(root, e).iter().any(|p| p.kind() == N::TokenTree)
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
    }
    after_tests(root, out, exports);
    let mut last = None;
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
        order(i, ordering, &mut last, out);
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

const ORDERING: &str = "clippy::arbitrary_source_item_ordering";
const ALPHABETICAL: &str = "incorrect ordering of items (must be alphabetically ordered)";

// `arbitrary_source_item_ordering` as the pinned rule reads it, for one item of a module. `kinds` holds the package
// setting `source-item-ordering`. The other settings keep their defaults: seven module groupings without an order
// inside a grouping, `const`, `type` and `fn` for associated items, and the alphabetical order in each
// implementation. `last` holds the grouping of the previous item of the module. An item with `#[repr]` keeps its
// layout. A macro can make items, so a list of members with a macro call stays unchecked.
fn order(i: Node<'_>, kinds: &[&str], last: &mut Option<(usize, Span)>, out: &mut Output) {
    if test(i) {
        return;
    }
    // The build can leave out an item under `cfg`. The check then cannot tell the previous item.
    if gated(i) {
        *last = None;
    } else if kinds.contains(&"module")
        && let Some((rank, at)) = grouping(i)
    {
        if let Some((before, previous)) = last.take()
            && rank < before
        {
            out.add(
                ORDERING,
                "incorrect ordering of items (module item groupings specify another order)",
                at.clone(),
            )
            .also(previous);
        }
        *last = Some((rank, at));
    }
    if word(i, "mod") {
        let mut inner = None;
        for m in items(i) {
            order(m, kinds, &mut inner, out);
        }
    } else {
        // The list of nodes starts with the item itself.
        for n in nodes(i, N::Item) {
            members(n, kinds, out);
        }
    }
}

// A test item is not part of the build that Clippy checks.
fn test(i: Node<'_>) -> bool {
    i.child_nodes()
        .any(|a| a.kind() == N::Attribute && matches!(src(a), "#[cfg(test)]" | "#[test]"))
}
fn gated(i: Node<'_>) -> bool {
    i.child_nodes()
        .any(|a| a.kind() == N::Attribute && src(a).starts_with("#[cfg("))
}

// The members of an enum, a struct with named fields, a trait or an implementation.
fn members(i: Node<'_>, kinds: &[&str], out: &mut Output) {
    let on = |k: &str| kinds.contains(&k);
    if i.child_nodes()
        .any(|a| a.kind() == N::Attribute && src(a).starts_with("#[repr("))
    {
        return;
    }
    if on("enum") && word(i, "enum") || on("struct") && word(i, "struct") {
        // A tuple struct has no names. Clippy reads a struct with named fields only.
        let names: Option<Vec<Span>> = fields(i).map(ident).collect();
        for pair in names.unwrap_or_default().windows(2) {
            if symbol(slice(i, pair[0].clone())) > symbol(slice(i, pair[1].clone())) {
                out.add(ORDERING, ALPHABETICAL, pair[1].clone()).also(pair[0].clone());
            }
        }
    } else if on("trait") && word(i, "trait") && !word(i, "auto") || on("impl") && word(i, "impl") {
        let rank = |m: Node<'_>| {
            if word(m, "fn") {
                Some((2, signature(m)))
            } else {
                // Clippy reports a constant up to its type and an associated type up to its name.
                let end = child(m, N::Type)
                    .filter(|_| word(m, "const"))
                    .map_or(ident(m)?.end, |t| t.range().end);
                let r = declared(m).start..end;
                if word(m, "type") {
                    Some((1, r))
                } else {
                    word(m, "const").then_some((0, r))
                }
            }
        };
        let list: Option<Vec<_>> = items(i).filter(|m| !test(*m)).map(|m| Some((m, rank(m)?))).collect();
        let what = if word(i, "trait") { "trait" } else { "impl" };
        // A member under `cfg` breaks the list, because the build can leave it out.
        let list = list.unwrap_or_default();
        for pair in list.windows(2).filter(|p| !gated(p[0].0) && !gated(p[1].0)) {
            let ((a, (ka, ra)), (b, (kb, rb))) = (&pair[0], &pair[1]);
            if ka == kb
                && let (Some(x), Some(y)) = (ident(*a), ident(*b))
                && symbol(slice(i, x.clone())) > symbol(slice(i, y.clone()))
            {
                out.add(ORDERING, ALPHABETICAL, y).also(x);
            } else if ka > kb {
                let message = format!("incorrect ordering of {what} items (defined order: [Const, Type, Fn])");
                out.add(ORDERING, message, rb.clone()).also(ra.clone());
            }
        }
    }
}

// The module grouping of an item and the range that Clippy reports: modules, `use`, macros, constants and
// statics, types, and functions. Clippy skips a `use` with `*`, a name that starts with `_`, an implementation of
// a type without a name, a foreign block and a macro call.
fn grouping(i: Node<'_>) -> Option<(usize, Span)> {
    let named = |rank| {
        title(i)
            .filter(|r| !slice(i, r.clone()).starts_with('_'))
            .map(|r| (rank, r))
    };
    if word(i, "fn") {
        named(6)
    } else if word(i, "impl") {
        let types: Vec<_> = i.child_nodes().filter(|t| t.kind() == N::Type).collect();
        let own = types.get(usize::from(word(i, "for")))?;
        src(*own)
            .starts_with(|c: char| c.is_alphabetic() || c == '_' || c == ':')
            .then(|| (5, declared(i)))
    } else if word(i, "mod") || word(i, "extern") && word(i, "crate") {
        named(0)
    } else if word(i, "use") {
        // Clippy skips a `use` list and a `use` with `*`. It reports the last name of another `use`.
        let text = src(i);
        let last = i
            .tokens()
            .filter(|(k, _)| matches!(k, Kind::Ident))
            .map(|(_, r)| r)
            .last();
        if text.contains('{') || text.trim_end_matches(';').trim_end().ends_with('*') {
            None
        } else {
            last.map(|r| (1, r))
        }
    } else if word(i, "macro_rules") {
        named(2)
    } else if word(i, "static") || word(i, "const") {
        named(4)
    } else if ["type", "enum", "struct", "union", "trait"].iter().any(|k| word(i, k)) {
        named(5)
    } else {
        None
    }
}

// The pinned `items_after_test_module` reads the items after the first `#[cfg(test)]` module with a body, in the file and
// in each inline module. Another module or a macro call after it keeps the rule silent.
fn after_tests(root: Node<'_>, out: &mut Output, exports: Exports<'_>) {
    let marked = |a: Node<'_>, text: &str| a.kind() == N::Attribute && src(a).split_whitespace().eq([text]);
    let test = |a: Node<'_>| marked(a, "#[cfg(test)]");
    for list in std::iter::once(root).chain(nodes(root, N::Item).filter(|i| word(*i, "mod"))) {
        let tests = |i: &Node<'_>| word(*i, "mod") && word(*i, "{") && i.child_nodes().any(test);
        // The rule reads the items of a test build. A build without tests removes the module, and the crate check then
        // drops the finding.
        let built = |i: &Node<'_>| i.child_nodes().any(|a| test(a) || marked(a, "#[test]"));
        // `#[test]` and `#[bench]` also add a hidden constant beside their function.
        let expanded = |i: Node<'_>| {
            i.child_nodes()
                .filter(|a| a.kind() == N::Attribute)
                .filter_map(|a| src(child(a, N::Path)?).rsplit("::").next())
                .any(|last| matches!(last, "test" | "bench"))
        };
        let active: Vec<_> = items(list).filter(|i| built(i) || exports.active(*i)).collect();
        let Some(at) = active.iter().position(tests) else {
            continue;
        };
        let (before, rest) = active.split_at(at);
        let Some((module, after)) = rest.split_first() else {
            continue;
        };
        let Some(last) = after.last() else { continue };
        if after
            .iter()
            .any(|i| word(*i, "mod") || expanded(*i) || word(*i, "!") && name(*i) != Some("macro_rules"))
        {
            continue;
        }
        let hit = out.add(
            "clippy::items_after_test_module",
            "items after a test module",
            header(*module),
        );
        for i in after {
            hit.also(header(*i));
        }
        if let Some(prev) = before.last() {
            let moved = module.range().end..last.range().end;
            hit.parts(
                MACHINE,
                vec![
                    (end_of(*prev), slice(*module, moved.clone()).into()),
                    (moved, String::new()),
                ],
            );
        }
    }
}

// The part of an item that the compiler shows for it: up to the result of a function, the type of a constant, the bounds
// of an implementation, or the name and the parameters of another item.
fn header(n: Node<'_>) -> Span {
    if word(n, "use")
        && let Some(path) = child(n, N::Path)
    {
        return path.range();
    }
    let r = declared(n);
    let end = if word(n, "fn") || word(n, "impl") || word(n, "trait") {
        signature(n).end
    } else if (word(n, "const") || word(n, "static"))
        && let Some(ty) = child(n, N::Type)
    {
        ty.range().end
    } else {
        child(n, N::Generics)
            .map(|g| g.range())
            .or_else(|| ident(n))
            .map_or(r.end, |r| r.end)
    };
    r.start..end
}
