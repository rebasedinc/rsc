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

pub(super) const ROWS: &[Row] = &[
    Row("nonstandard_macro_braces", Check::Node(&[Form::Macro], braces)),
    Row("crate_in_macro_def", Check::Node(&[Form::MacroRules], definition)),
    Row("duplicate_mod", Check::Node(&[Form::Mod], duplicate)),
    Row("inline_modules", Check::Node(&[Form::Mod], inline)),
    Row(
        "items_after_test_module",
        Check::Node(&[Form::File, Form::Mod], after_tests),
    ),
    Row(
        "redundant_test_prefix tests_outside_test_module",
        Check::Node(&[Form::Fn], tests),
    ),
    Row(
        "arbitrary_source_item_ordering",
        Check::Node(&[Form::File, Form::Mod], sequence),
    ),
    Row(
        "arbitrary_source_item_ordering",
        Check::Node(&[Form::Enum, Form::Struct, Form::Trait, Form::Impl], members),
    ),
];

fn braces<'a>(cx: &Cx<'a>, e: Node<'a>, out: &mut Output) {
    let (Some(key), Some(tokens)) = (called(e), child(e, N::TokenTree)) else {
        return;
    };
    // A setting of the package replaces the standard delimiter of a macro.
    let stated = cx.config.pairs("standard-macro-braces");
    let stated = stated
        .iter()
        .find(|[name, _]| *name == key)
        .and_then(|[_, open]| open.chars().next());
    let known = || DELIMITERS.iter().find(|(name, _)| *name == key).map(|(_, open)| *open);
    if let Some(wanted) = stated.or_else(known)
        && !src(tokens).starts_with(wanted)
        // The driver reads the source before the expansion, where an argument of a macro is no call.
        && !cx.parents(e).any(|p| p.kind() == N::TokenTree)
        && let Some(inner) = src(tokens).get(1..src(tokens).len().saturating_sub(1))
    {
        let close = match wanted {
            '(' => ')',
            '[' => ']',
            _ => '}',
        };
        // A macro statement with braces has no semicolon. Another delimiter needs one, unless the statement is last.
        let mut around = cx.parents(e);
        let open = around
            .next()
            .filter(|s| s.kind() == N::Statement && !src(*s).ends_with(';'));
        let last = around.next().and_then(|b| b.child_nodes().last());
        let end = match (open, last) {
            (Some(s), Some(last)) if last.range() != s.range() => ";",
            _ => "",
        };
        out.add(
            "clippy::nonstandard_macro_braces",
            format!("use of irregular braces for `{key}!` macro"),
            e.range(),
        )
        .replace(MACHINE, format!("{key}!{wanted}{inner}{close}{end}"));
    }
}

// Clippy reads each exported `macro_rules!` item for the first `crate::` without `$`.
fn definition<'a>(_: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let exported = |a: Node<'_>| a.kind() == N::Attribute && src(a).starts_with("#[macro_export");
    if !i.child_nodes().any(exported) {
        return;
    }
    let tokens: Vec<_> = i
        .tokens()
        .filter(|(k, _)| !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
        .map(|(_, r)| r)
        .collect();
    let text = |r: &Span| slice(i, r.clone());
    if let Some(found) = tokens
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

fn duplicate<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let path = child(i, N::Attribute).and_then(|a| src(a).strip_prefix("#[path=\"")?.strip_suffix("\"]"));
    if let Some(file) = path.filter(|_| cx.item.is_none())
        && let Some(first) = items(cx.root)
            .take_while(|t| t.range().start < i.range().start)
            .find(|t| form(*t) == Form::Mod && name(*t) == file.strip_suffix(".rs"))
    {
        out.add(
            "clippy::duplicate_mod",
            format!("file is loaded as a module multiple times: `{file}`"),
            first.range(),
        );
    }
}

fn tests<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    if let Some(r) = token(i, "fn").filter(|_| cx.item.is_none() && src(i).starts_with("#[test]")) {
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

const ORDERING: &str = "clippy::arbitrary_source_item_ordering";
const ALPHABETICAL: &str = "incorrect ordering of items (must be alphabetically ordered)";

// Whether `arbitrary_source_item_ordering` reads this kind of item. The other settings keep their defaults: seven module
// groupings without an order inside a grouping, `const`, `type` and `fn` for associated items, and the alphabetical order
// in each implementation. A test item is not part of the build that Clippy checks.
fn ordered(cx: &Cx<'_>, n: Node<'_>, kind: &str) -> bool {
    let test = |i: Node<'_>| i.kind() == N::Item && test(i);
    cx.config.strings("source-item-ordering").contains(&kind) && !test(n) && !cx.parents(n).any(test)
}

// The driver reads the lint level of the module or the item that holds the list.
fn misplaced(cx: &Cx<'_>, list: Node<'_>, message: impl Into<Cow<'static, str>>, at: Span, out: &mut Output) {
    out.add(ORDERING, message, at).definition = Some((cx.file, list.range().end - 1));
}

// The order of the items of a module. The build can leave out an item under `cfg`. The check then cannot tell the
// previous item.
fn sequence<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if !ordered(cx, n, "module") {
        return;
    }
    let mut last = 0;
    for i in items(n).filter(|i| !test(*i)) {
        if gated(i) {
            last = 0;
        } else if let Some((rank, at)) = grouping(i) {
            if rank < last {
                let message = "incorrect ordering of items (module item groupings specify another order)";
                misplaced(cx, n, message, at, out);
            }
            last = rank;
        }
    }
}

fn test_function(i: Node<'_>) -> bool {
    i.child_nodes()
        .any(|a| a.kind() == N::Attribute && tokens(a).map(|(s, _)| s).eq(["#", "[", "test", "]"]))
}

impl Cx<'_> {
    pub(super) fn in_test_function(&self, n: Node<'_>) -> bool {
        self.parents(n).any(|p| form(p) == Form::Fn && test_function(p))
    }
}

// A test function or code that only a test build includes.
pub(super) fn test(i: Node<'_>) -> bool {
    test_function(i)
        || i.child_nodes().any(|a| {
            a.kind() == N::Attribute
                && tokens(a)
                    .map(|(s, _)| s)
                    .skip_while(|s| matches!(*s, "#" | "!"))
                    .eq(["[", "cfg", "(", "test", ")", "]"])
        })
}
fn gated(i: Node<'_>) -> bool {
    i.child_nodes()
        .any(|a| a.kind() == N::Attribute && src(a).starts_with("#[cfg("))
}

// The members of an enum, a struct with named fields, a trait or an implementation. An item with `#[repr]` keeps its
// layout. A macro can make items, so a list of members with a macro call stays unchecked.
fn members<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let kind = match form(i) {
        Form::Enum => "enum",
        Form::Struct => "struct",
        Form::Trait => "trait",
        _ => "impl",
    };
    let layout = |a: Node<'_>| a.kind() == N::Attribute && src(a).starts_with("#[repr(");
    if word(i, "auto") || i.child_nodes().any(layout) || !ordered(cx, i, kind) {
        return;
    }
    if matches!(kind, "enum" | "struct") {
        // A tuple struct has no names. Clippy reads a struct with named fields only.
        let names: Option<Vec<Span>> = fields(i).map(ident).collect();
        for pair in names.unwrap_or_default().windows(2) {
            if symbol(slice(i, pair[0].clone())) > symbol(slice(i, pair[1].clone())) {
                misplaced(cx, i, ALPHABETICAL, pair[1].clone(), out);
            }
        }
        return;
    }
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
    // A member under `cfg` breaks the list, because the build can leave it out.
    let list = list.unwrap_or_default();
    for pair in list.windows(2).filter(|p| !gated(p[0].0) && !gated(p[1].0)) {
        let ((a, (ka, _)), (b, (kb, rb))) = (&pair[0], &pair[1]);
        if ka == kb
            && let (Some(x), Some(y)) = (ident(*a), ident(*b))
            && symbol(slice(i, x)) > symbol(slice(i, y.clone()))
        {
            misplaced(cx, i, ALPHABETICAL, y, out);
        } else if ka > kb {
            let message = format!("incorrect ordering of {kind} items (defined order: [Const, Type, Fn])");
            misplaced(cx, i, message, rb.clone(), out);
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
            .next_back();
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
fn after_tests<'a>(cx: &Cx<'a>, list: Node<'a>, out: &mut Output) {
    let tests = |i: &Node<'_>| word(*i, "mod") && word(*i, "{") && test(*i);
    if !items(list).any(|i| tests(&i)) {
        return;
    }
    // The rule reads the items of a test build. A build without tests removes the module, and the crate check then drops
    // the finding.
    // `#[test]` and `#[bench]` also add a hidden constant beside their function.
    let expanded = |i: Node<'_>| {
        i.child_nodes()
            .filter(|a| a.kind() == N::Attribute)
            .filter_map(|a| src(child(a, N::Path)?).rsplit("::").next())
            .any(|last| matches!(last, "test" | "bench"))
    };
    let active: Vec<_> = items(list).filter(|i| test(*i) || cx.active(*i)).collect();
    let (before, rest) = active.split_at(active.iter().position(tests).unwrap_or(active.len()));
    let Some((module, after)) = rest.split_first() else {
        return;
    };
    let Some(last) = after.last() else { return };
    if after
        .iter()
        .any(|i| word(*i, "mod") || expanded(*i) || word(*i, "!") && name(*i) != Some("macro_rules"))
    {
        return;
    }
    let hit = out.add(
        "clippy::items_after_test_module",
        "items after a test module",
        header(*module),
    );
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

fn inline<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let test = |i: Node<'_>| form(i) == Form::Mod && i.child_nodes().any(|a| tokens(a).map(|(w, _)| w).eq(TEST));
    if src(n).ends_with('}') && !test(n) && !cx.parents(n).any(test) {
        out.add("clippy::inline_modules", "inline module found", declared(n));
    }
}

const TEST: [&str; 7] = ["#", "[", "cfg", "(", "test", ")", "]"];
