//! The pinned rules for a name that repeats the name around it: `enum_variant_names`, `struct_field_names`,
//! `module_inception` and `module_name_repetitions`. `upper_case_acronyms` reads the same names.

use super::*;

const VARIANTS: &str = "clippy::enum_variant_names";
const FIELDS: &str = "clippy::struct_field_names";

pub(super) const ROWS: &[Row] = &[
    Row(
        "module_inception module_name_repetitions",
        Check::File(|cx, out| {
            if let Some(declaration) = cx.declaring() {
                module(cx, declaration, cx.root, out);
            }
        }),
    ),
    Row(
        "module_inception module_name_repetitions",
        Check::Node(&[Form::Mod], |cx, i, out| module(cx, i, i, out)),
    ),
    Row("enum_variant_names", Check::Node(&[Form::Enum], enumeration)),
    Row("struct_field_names", Check::Node(&[Form::Struct], structure)),
    Row(
        "upper_case_acronyms",
        Check::Node(&[Form::Struct, Form::Enum, Form::Trait, Form::Alias], acronyms),
    ),
];

// The settings keep a name that the crate exports. Partial facts prove no private name.
fn kept(cx: &Cx<'_>, n: Node<'_>) -> bool {
    cx.config.boolean("avoid-breaking-exported-api") == Some(true) && exported(n).is_some() && !cx.private(n)
}

// The items of a module: `declaration` is its `mod` item, and `content` is this item or its file.
fn module(cx: &Cx<'_>, declaration: Node<'_>, content: Node<'_>, out: &mut Output) {
    let Some((_, module)) = label(declaration) else { return };
    let public = exported(declaration).is_some();
    let private = cx.config.boolean("allow-private-module-inception") == Some(true);
    let own = camel(module);
    for i in items(content) {
        if form(i) == Form::Mod && label(i).is_some_and(|(_, name)| name == module) && (public || !private) {
            let message = "module has the same name as its containing module";
            out.add("clippy::module_inception", message, declared(i));
        }
        if !public || exported(i).is_none() || word(i, "macro") {
            continue;
        }
        for (span, name) in defined(i) {
            let item = camel(name);
            let starts = |c: char| c == '_' || c.is_uppercase() || c.is_numeric();
            let allowed = |rest| {
                cx.config
                    .strings("allowed-prefixes")
                    .into_iter()
                    .any(|p| camel(p) == rest)
            };
            let place = if item == own {
                if cx.config.boolean("allow-exact-repetitions") == Some(true) {
                    continue;
                }
                "is the same as"
            } else if item.strip_prefix(&own).is_some_and(|rest| rest.starts_with(starts)) {
                "starts with"
            } else if item.strip_suffix(&own).is_some_and(|rest| !allowed(rest)) {
                "ends with"
            } else {
                continue;
            };
            let message = format!("item name {place} its containing module's name");
            out.add("clippy::module_name_repetitions", message, span);
        }
    }
}

fn enumeration<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some((_, own)) = label(i) else { return };
    let variants = members(cx, i);
    if kept(cx, i) || variants.len() < cx.limit("enum-variant-name-threshold") {
        return;
    }
    for &(v, name) in &variants {
        // A variant such as `Error(module::Error)` has the name of its only field.
        if only_path(v).is_some_and(|path| super::defaults::words(path).contains(&name)) {
            continue;
        }
        let mut rest = name.strip_prefix(own).into_iter().flat_map(str::chars);
        if rest.next().is_some_and(|c| !c.is_lowercase()) && rest.next().is_some_and(|c| !c.is_numeric()) {
            out.add(VARIANTS, "variant name starts with the enum's name", declared(v));
        }
        if name.ends_with(own) {
            out.add(VARIANTS, "variant name ends with the enum's name", declared(v));
        }
    }
    let Some((start, end)) = shared(variants.iter().map(|(_, name)| camel_words(name))) else {
        return;
    };
    let (place, words) = if start.iter().any(|w| !matches!(*w, "" | "_")) {
        ("prefix", start)
    } else {
        ("postfix", end)
    };
    if !words.is_empty() {
        let message = format!("all variants have the same {place}: `{}`", words.concat());
        out.add(VARIANTS, message, declared(i));
    }
}

fn structure<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some((_, own)) = label(i).filter(|_| word(i, "{")) else {
        return;
    };
    let fields = members(cx, i);
    if fields.len() < cx.limit("struct-field-name-threshold") {
        return;
    }
    let own = snake(own);
    let own: Vec<_> = own.split('_').collect();
    for &(f, name) in &fields {
        let words: Vec<_> = name.split('_').collect();
        if kept(cx, f) {
            continue;
        }
        if words.starts_with(&own) {
            out.add(FIELDS, "field name starts with the struct's name", declared(f));
        }
        if words.len() > own.len() && words.ends_with(&own) {
            out.add(FIELDS, "field name ends with the struct's name", declared(f));
        }
    }
    let boolean = |f: Node<'_>| child(f, N::Type).is_some_and(|ty| src(ty) == "bool");
    if fields.len() < 2 || fields.iter().any(|(f, _)| kept(cx, *f)) || fields.iter().all(|(f, _)| boolean(*f)) {
        return;
    }
    let Some((start, end)) = shared(fields.iter().map(|(_, name)| name.split('_').collect())) else {
        return;
    };
    let (place, value) = if start.iter().any(|w| !w.is_empty()) {
        ("prefix", start.join("_"))
    } else if end.last() == Some(&"") {
        ("postfix", end.join("_") + "_")
    } else {
        ("postfix", end.join("_"))
    };
    if !value.is_empty() {
        out.add(
            FIELDS,
            format!("all fields have the same {place}: `{value}`"),
            declared(i),
        );
    }
}

// A name of capitals only. With the setting, a name that holds an acronym too.
fn acronyms<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let associated = |p| matches!(form(p), Form::Trait | Form::Impl | Form::ExternBlock);
    if kept(cx, i) || cx.parents(i).next().is_some_and(associated) {
        return;
    }
    let capital = |c: char| c.is_ascii_uppercase();
    let each = cx.config.boolean("upper-case-acronyms-aggressive") == Some(true);
    let variants = fields(i).filter(|v| form(i) == Form::Enum && cx.active(*v));
    for (span, name) in std::iter::once(i).chain(variants).filter_map(label) {
        let own = name.trim_start_matches('_');
        let runs: Vec<_> = own.split(|c| !capital(c)).map(str::len).collect();
        let holds = own.starts_with(capital) && (runs.iter().any(|n| *n > 2) || runs.last() == Some(&2));
        if !(holds && each || name.len() > 2 && name.chars().all(capital)) {
            continue;
        }
        // A capital behind a capital becomes lowercase when a capital or the end of the name follows it.
        let (mut before, mut letters, mut text) = (false, name.chars().peekable(), String::new());
        while let Some(c) = letters.next() {
            let inner = std::mem::replace(&mut before, capital(c)) && letters.peek().is_none_or(|c| capital(*c));
            text.push(if inner { c.to_ascii_lowercase() } else { c });
        }
        let message = format!("name `{name}` contains a capitalized acronym");
        out.add("clippy::upper_case_acronyms", message, span)
            .replace(REVIEW, text);
    }
}

// The active variants or fields of a type with their names.
fn members<'a>(cx: &Cx<'_>, i: Node<'a>) -> Vec<(Node<'a>, &'a str)> {
    fields(i)
        .filter(|f| cx.active(*f))
        .filter_map(|f| Some((f, label(f)?.1)))
        .collect()
}

// The name of an item, a variant or a field, without `r#`.
fn label(n: Node<'_>) -> Option<(Span, &str)> {
    defined(n).into_iter().next()
}

// Each name that an item defines. An import defines one for each entry of its lists, except for `*`.
fn defined(n: Node<'_>) -> Vec<(Span, &str)> {
    let import = word(n, "use");
    // The name before each open list, for its entry `self`.
    let mut lists = Vec::new();
    let mut names = Vec::new();
    let mut last = None;
    for c in n.children() {
        let Element::Token(kind, r) = c else { continue };
        let text = slice(n, r.clone());
        match (kind, text) {
            (Kind::Ident | Kind::RawIdent, _) => {
                let name = Some((r, text.strip_prefix("r#").unwrap_or(text)));
                // `union` and `macro_rules` stand before the name, and a name stands behind `as`.
                if import || last.is_none() || word(n, "crate") || matches!(last, Some((_, "union" | "macro_rules"))) {
                    last = name;
                }
            }
            (_, "{") if import => lists.push(last.take()),
            (_, "self") if import => last = lists.last().cloned().flatten(),
            (_, "*" | "_") if import => last = None,
            (_, "," | "}") if import => {
                names.extend(last.take());
                if text == "}" {
                    lists.pop();
                }
            }
            _ => {}
        }
    }
    names.extend(last);
    names
}

// The type of a variant with one unnamed field, when it is a path.
fn only_path(v: Node<'_>) -> Option<Node<'_>> {
    let mut fields = fields(v).filter(|_| word(v, "("));
    let field = fields.next().filter(|_| fields.next().is_none())?;
    one(child(field, N::Type)?).filter(|path| path.kind() == N::Path)
}

// The words that all names share at the start and at the end. A name of one word shares none.
fn shared<'a>(names: impl Iterator<Item = Vec<&'a str>>) -> Option<(Vec<&'a str>, Vec<&'a str>)> {
    let mut common: Option<(Vec<&str>, Vec<&str>)> = None;
    for words in names {
        if words.len() == 1 {
            return None;
        }
        let (start, end) = common.get_or_insert_with(|| (words.clone(), words.clone()));
        let equal = start.iter().zip(&words).take_while(|(a, b)| a == b).count();
        start.truncate(equal);
        let equal = end
            .iter()
            .rev()
            .zip(words.iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        end.drain(..end.len() - equal);
    }
    common
}

// The pinned `camel_case_split`. A name whose last character is not lowercase is one word (termcolor:
// `InvalidAnsi256`), and a character that is neither upper- nor lowercase stops the backward scan.
fn camel_words(s: &str) -> Vec<&str> {
    let start = |from: usize| {
        let mut chars = s.char_indices().rev();
        if !chars.next().is_some_and(|(_, c)| c.is_lowercase()) {
            return s.len();
        }
        let mut last = s.len();
        for (i, c) in chars.take_while(|(i, _)| *i >= from) {
            if c.is_uppercase() {
                last = i;
            } else if !c.is_lowercase() {
                return last;
            }
        }
        last
    };
    let mut offsets = vec![0];
    let mut at = start(0);
    while at < s.len() {
        offsets.push(at);
        at = start(at + 1);
    }
    offsets.push(at);
    offsets.dedup();
    offsets.windows(2).filter_map(|w| s.get(w[0]..w[1])).collect()
}

// The pinned `to_camel_case`. A name with an uppercase letter stays.
fn camel(name: &str) -> String {
    if name.chars().any(char::is_uppercase) {
        return name.to_owned();
    }
    let mut text = String::new();
    for word in name.split('_') {
        let mut rest = word.chars();
        text.extend(rest.next().into_iter().flat_map(char::to_uppercase));
        text.push_str(rest.as_str());
    }
    text
}

// The pinned `to_snake_case`: each uppercase letter starts a word.
fn snake(name: &str) -> String {
    let mut text = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            text.push('_');
        }
        text.extend(c.to_lowercase());
    }
    text
}
