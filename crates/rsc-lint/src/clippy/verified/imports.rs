use super::*;
use rsc_syntax::Edition;

pub(super) const ROWS: &[Row] = &[
    Row(
        "alloc_instead_of_core enum_glob_use missing_enforced_import_renames std_instead_of_alloc \
         std_instead_of_core unused_trait_names wildcard_imports",
        Check::Node(&[Form::Use], import),
    ),
    Row(
        "pub_use",
        Check::Node(&[Form::Use], |_, i, out| {
            if exported(i).is_some() {
                out.add("clippy::pub_use", "using `pub use`", declared(i));
            }
        }),
    ),
    Row("unnecessary_self_imports", Check::Node(&[Form::Use], itself)),
    Row("unsafe_removed_from_name", Check::Node(&[Form::Use], renamed)),
    Row(
        "single_component_path_imports",
        Check::Node(&[Form::File, Form::Mod], component),
    ),
    Row("redundant_pub_crate", Check::Node(&[Form::Visibility], crate_visible)),
    Row("use_self", Check::Node(&[Form::Impl], use_self)),
    Row("absolute_paths", Check::Node(&[Form::Path], absolute)),
];

fn import<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let root = cx.root;
    let Some(path) = src(i).strip_prefix("use ").and_then(|s| s.strip_suffix(';')) else {
        return;
    };
    let Some(r) = sub(i, path).filter(|_| cx.item.is_none()) else {
        return;
    };
    let (original, alias) = path
        .split_once(" as ")
        .map_or((path, None), |(item, name)| (item, Some(name)));
    for [path, rename] in cx.config.pairs("enforced-import-renames") {
        if original == path && alias != Some(rename) {
            out.add(
                "clippy::missing_enforced_import_renames",
                "this import should be renamed",
                r.clone(),
            )
            .replace(MACHINE, format!("{original} as {rename}"));
        }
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
    let moved = match original {
        "std::collections::BTreeMap" | "std::vec::Vec" => Some((
            "clippy::std_instead_of_alloc",
            "used import from `std` instead of `alloc`",
            "alloc",
        )),
        "std::fmt::Write" | "std::fmt::Display" => Some((
            "clippy::std_instead_of_core",
            "used import from `std` instead of `core`",
            "core",
        )),
        "alloc::fmt::Display" | "alloc::fmt::Write" => Some((
            "clippy::alloc_instead_of_core",
            "used import from `alloc` instead of `core`",
            "core",
        )),
        _ => None,
    };
    if let Some((rule, message, name)) = moved {
        let end = r.start + path.find("::").unwrap_or(0);
        out.add(rule, message, r.start..end).replace(MACHINE, name);
    } else if let Some(prefix) = path.strip_suffix("::*")
        && let Some(def) = items(root).find(|d| name(*d) == Some(prefix))
    {
        let used: Vec<_> = items(def)
            .chain(fields(def))
            .filter_map(name)
            .filter(|s| occurrences(root, s).nth(1).is_some())
            .collect();
        let names = match used.as_slice() {
            [] => return,
            [name] => (*name).to_owned(),
            _ => format!("{{{}}}", used.join(", ")),
        };
        let (rule, message) = if word(def, "enum") {
            ("clippy::enum_glob_use", "usage of wildcard import for enum variants")
        } else {
            ("clippy::wildcard_imports", "usage of wildcard import")
        };
        out.add(rule, message, r).replace(MACHINE, format!("{prefix}::{names}"));
    }
}

// Clippy reports an item with the scope of the crate root in a module that the crate does not export.
fn crate_visible<'a>(cx: &Cx<'a>, v: Node<'a>, out: &mut Output) {
    let Some(item) = cx.parents(v).next().filter(|i| i.kind() == N::Item) else {
        return;
    };
    let Some(facts) = cx.facts(item) else { return };
    let module = cx.krate.facts.module(facts.module);
    if facts.nominal == rsc_resolve::Visibility::Restricted(0)
        && facts.owner == rsc_resolve::Owner::Module
        && !facts.macros
        && cx.private(item)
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
        out.add(
            "clippy::redundant_pub_crate",
            format!("pub(crate) {} inside private module", kind_name(item)),
            declared(item).start..end,
        )
        .edit(v.range(), MACHINE, "pub");
    }
}

// `use_self` as the pinned rule reads the file: in an implementation without generics for a struct, an enum or a
// union of the file, each type and each path that names that type, also in a generic argument. An inner item and a
// macro keep the name. A trait of the file can name the type in a signature, so the check leaves those signatures alone.
fn use_self<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let root = cx.root;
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
fn absolute<'a>(cx: &Cx<'a>, p: Node<'a>, out: &mut Output) {
    let macro_name = |e: Node<'_>| child(e, N::TokenTree).is_some() && first(e).is_some_and(|f| f.range() == p.range());
    // A `use`, a visibility and the name of a macro hold no path that Clippy checks.
    if cx.item.is_none_or(|i| form(i) == Form::Use)
        || cx
            .parents(p)
            .any(|e| e.kind() == N::Visibility || e.kind() == N::Expression && macro_name(e))
    {
        return;
    }
    if let Some(span) = rooted(cx, p) {
        out.add(
            "clippy::absolute_paths",
            "consider bringing this path into scope with the `use` keyword",
            span,
        );
    }
}

fn rooted(cx: &Cx<'_>, p: Node<'_>) -> Option<Span> {
    let root = cx.root;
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
    let external = ["std", "core", "alloc"].contains(&first) || cx.krate.package.crates.contains(&first);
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
    (count > cx.limit("absolute-paths-max-segments")).then_some(span)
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

// The tokens of a `use` item behind its keyword, without the semicolon.
fn imported(i: Node<'_>) -> Vec<(&str, Span)> {
    let words = tokens(i).skip_while(|(w, _)| *w != "use").skip(1);
    words.filter(|(w, _)| *w != ";").collect()
}

// `use a::{self}` imports the module `a`. `use a` also imports each other item with that name.
fn itself<'a>(_: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let words = imported(i);
    for (at, part) in words.windows(5).enumerate() {
        let [(parent, name), (":", _), (":", _), ("{", _), ("self", _)] = part else {
            continue;
        };
        let (alias, rest) = match words.get(at + 5..).unwrap_or_default() {
            [("as", _), (alias, _), rest @ ..] => (Some(alias), rest),
            rest => (None, rest),
        };
        let ([("}", close), ..] | [(",", _), ("}", close), ..]) = rest else {
            continue;
        };
        // The path in a list of paths, or the whole item.
        let list = words.iter().take(at).rposition(|(w, _)| matches!(*w, "{" | ","));
        let start = list.and_then(|k| words.get(k + 1)).map(|(_, r)| r.start);
        let span = start.map_or_else(|| declared(i), |start| start..close.end);
        let (from, text) = match alias {
            Some(alias) => (name.start, format!("{parent} as {alias}")),
            None => (name.end, String::new()),
        };
        out.add(
            "clippy::unnecessary_self_imports",
            "import ending with `::{self}`",
            span,
        )
        .edit(from..close.end, REVIEW, text);
    }
}

fn renamed<'a>(_: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let marked = |name: &str| name.contains("unsafe") || name.contains("Unsafe");
    for part in imported(i).windows(3) {
        if let [(old, _), ("as", _), (new, _)] = part
            && marked(old)
            && !marked(new)
            && *new != "_"
        {
            let (old, new) = (symbol(old), symbol(new));
            let message = format!("removed `unsafe` from the name of `{old}` in use as `{new}`");
            out.add("clippy::unsafe_removed_from_name", message, declared(i));
        }
    }
}

// `use name;` of another crate, whose paths work without it. The pass reads no module below a `mod` item written `pub`.
fn component<'a>(cx: &Cx<'a>, module: Node<'a>, out: &mut Output) {
    let public = |i: Node<'_>| form(i) == Form::Mod && exported(i).is_some();
    if module.edition() == Edition::E2015 || cx.public_module() || public(module) || cx.parents(module).any(public) {
        return;
    }
    let (mut macros, mut needed, mut found) = (Vec::new(), Vec::new(), Vec::new());
    for i in items(module) {
        if form(i) == Form::MacroRules {
            macros.extend(title(i).map(|r| slice(i, r)));
        }
        if form(i) != Form::Use || exported(i).is_some() {
            continue;
        }
        let words = imported(i);
        let mut depth = 0;
        let paths = match &words[..] {
            [("self", _), _, _, (name, _), ..] => {
                needed.push(symbol(name));
                continue;
            }
            [("{", _), list @ .., ("}", _)] => list,
            all => all,
        };
        for path in paths.split(|(w, _)| {
            depth += i32::from(*w == "{") - i32::from(*w == "}");
            depth == 0 && *w == ","
        }) {
            // A macro in front of the import has its name.
            if let [(name, r)] = path
                && !macros.contains(name)
            {
                let whole = paths.len() == words.len();
                found.push((
                    symbol(name),
                    if whole { declared(i) } else { r.clone() },
                    whole.then_some(i),
                ));
            }
        }
    }
    // A path `self::name` in the module needs the import.
    let owned = |name: &str| {
        nodes(module, N::Path).any(|p| {
            let words: Vec<_> = tokens(p).take(4).map(|(w, _)| symbol(w)).collect();
            words == ["self", ":", ":", name]
        })
    };
    for (name, span, item) in found {
        if needed.contains(&name) || owned(name) {
            continue;
        }
        let hit = out.add(
            "clippy::single_component_path_imports",
            "this import is redundant",
            span.clone(),
        );
        // An attribute of a removed item would belong to the next one.
        if item.is_some_and(|i| i.range() == span) && !reached(cx, module, name) {
            let lines = slice(module, 0..span.start).is_empty() || slice(module, 0..span.start).ends_with('\n');
            let rest = slice(module, span.end..module.source().len());
            let ending = ["\r\n", "\n"].into_iter().find(|e| lines && rest.starts_with(e));
            hit.edit(span.start..span.end + ending.map_or(0, str::len), MACHINE, "");
            hit.proved(shown(cx));
        }
    }
}

// Whether a path of the module from `self`, `crate` or `super` has this name behind it.
fn reached(cx: &Cx<'_>, module: Node<'_>, name: &str) -> bool {
    let local = |w: &&str| matches!(*w, "self" | "crate" | "super");
    module
        .descendants()
        .filter(|n| matches!(form(*n), Form::Path | Form::Use))
        .filter(|n| marks(*n).flatten().skip_while(|w| !local(w)).any(|w| symbol(w) == name))
        .filter_map(|n| cx.parents(n).find(|p| matches!(form(*p), Form::File | Form::Mod)))
        .any(|m| m.range() == module.range())
}

// Whether the text of a crate of one file shows each path that can use an import. A macro, a condition or another file
// can add a path. A path from the root, from a parent or to all names of a module can use an import without its name.
fn shown(cx: &Cx<'_>) -> bool {
    let mut files = cx.krate.facts.files();
    let (Some((_, tree)), None) = (files.next(), files.next()) else {
        return false;
    };
    let indirect = |n| ["crate", "super", "*"].iter().any(|w| word(n, w));
    let mut nodes = tree.root().descendants_pruned(|kind| kind == N::Attribute);
    tree.diagnostics().is_empty()
        && nodes.all(|n| match form(n) {
            Form::Attribute => matches!(
                child(n, N::Path).map(src),
                Some("allow" | "warn" | "deny" | "forbid" | "expect" | "doc")
            ),
            Form::TokenTree | Form::Error => false,
            Form::Path | Form::Use => !indirect(n),
            Form::Mod => !src(n).ends_with(';'),
            _ => true,
        })
}
