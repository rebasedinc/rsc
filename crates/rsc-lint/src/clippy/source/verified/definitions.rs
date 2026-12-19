use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, exports: Exports<'_>, minor: u32) {
    let mut impls = std::collections::BTreeMap::new();
    let mut late = Output::default();
    let mut empty = Vec::new();
    for i in root.descendants().filter(|n| n.kind() == N::Item) {
        if word(i, "struct") || word(i, "enum") {
            declaration(i, exports, out, &mut empty);
        } else if word(i, "mod") {
            for nested in items(i).filter(|m| word(*m, "mod") && name(*m) == name(i)) {
                out.add(
                    "clippy::module_inception",
                    "module has the same name as its containing module",
                    nested.range(),
                );
            }
        } else if word(i, "impl") {
            implementation(root, i, exports, minor, out);
            if !word(i, "for")
                && let Some(t) = child(i, N::Type)
                && let Some(first) = impls.insert(src(t), i)
            {
                late.add(
                    "clippy::multiple_inherent_impl",
                    "multiple implementations of this structure",
                    i.range(),
                )
                .also(first.range());
            }
        } else if word(i, "fn") {
            if let (Some(attr), Some(key)) = (child(i, N::Attribute), name(i))
                && src(attr) == "#[inline]"
                && child(i, N::Block).is_none()
            {
                let end = first_after(i, attr.range().end);
                out.add(
                    "clippy::inline_fn_without_body",
                    format!("use of `#[inline]` on trait method `{key}` which has no body"),
                    attr.range(),
                )
                .edit(attr.range().start..end, MACHINE, "");
            }
            if params(i).filter(is_bool).count() > 3 {
                out.add(
                    "clippy::fn_params_excessive_bools",
                    "more than 3 bools in function parameters",
                    i.range(),
                );
            }
            for expr in i
                .descendants()
                .filter(|n| matches!(n.kind(), N::Aggregate | N::Postfix))
            {
                constructor(root, expr, out);
            }
        }
        if let Some(key) = name(i)
            && child(i, N::Visibility).is_some()
            && let Some(id) = ident(i)
            && items(root).any(|m| {
                word(m, "mod")
                    && name(m).is_some_and(|p| key.len() > p.len() && key.to_lowercase().starts_with(p))
                    && items(m).any(|n| n.range() == i.range())
            })
        {
            out.add(
                "clippy::module_name_repetitions",
                "item name starts with its containing module's name",
                id,
            );
        }
    }
    out.0.extend(late.0);
    for r in empty {
        out.add(
            "clippy::empty_enum_variants_with_brackets",
            "enum variant has empty brackets",
            r,
        )
        .replace(REVIEW, "");
    }
}

fn first_after(n: Node<'_>, start: usize) -> usize {
    let text = slice(n, start..n.range().end);
    n.range().end - text.trim_start().len()
}
fn is_bool(n: &Node<'_>) -> bool {
    child(*n, N::Type).is_some_and(|t| src(t) == "bool")
}

fn declaration(i: Node<'_>, exports: Exports<'_>, out: &mut Output, empty: &mut Vec<Span>) {
    let Some(id) = ident(i) else { return };
    let key = slice(i, id.clone());
    let fields: Vec<_> = i.child_nodes().filter(|f| f.kind() == N::Field).collect();
    let enumeration = word(i, "enum");
    if enumeration && fields.is_empty() {
        out.add("clippy::empty_enums", "enum with no variants", declared(i));
    }
    if let Some(public) = open(i, exports) {
        let start = public.range().start;
        if !i
            .child_nodes()
            .any(|c| c.kind() == N::Attribute && src(c) == "#[non_exhaustive]")
            // Each field must be public: `pub(crate)` keeps the struct closed (tinystr).
            && (enumeration || fields.iter().all(|f| child(*f, N::Visibility).is_some_and(|v| src(v) == "pub")))
        {
            let span = start..i.range().end;
            let hit = if enumeration {
                out.add(
                    "clippy::exhaustive_enums",
                    "exported enums should not be exhaustive",
                    span,
                )
            } else {
                out.add(
                    "clippy::exhaustive_structs",
                    "exported structs should not be exhaustive",
                    span,
                )
            };
            hit.edit(start..start, REVIEW, format!("#[non_exhaustive]\n{}", indent(public)));
        }
    } else if key.len() > 2
        && key.bytes().all(|c| c.is_ascii_uppercase())
        && let Some(rest) = key.get(1..)
    {
        out.add(
            "clippy::upper_case_acronyms",
            format!("name `{key}` contains a capitalized acronym"),
            id.clone(),
        )
        .replace(
            REVIEW,
            format!("{}{}", key.get(..1).unwrap_or_default(), rest.to_lowercase()),
        );
    }
    if !enumeration {
        if fields.is_empty() && src(i).ends_with("{}") {
            out.add(
                "clippy::empty_structs_with_brackets",
                "found empty brackets on struct declaration",
                id.end..i.range().end,
            )
            .replace(UNSPECIFIED, ";");
        }
        if fields.iter().copied().filter(is_bool).count() > 3 {
            out.add(
                "clippy::struct_excessive_bools",
                "more than 3 bools in a struct",
                declared(i),
            );
        }
    }
    let prefix = key.to_lowercase();
    for f in &fields {
        let Some(r) = ident(*f) else { continue };
        let value = slice(*f, r.clone());
        if enumeration && src(*f).ends_with("{}") {
            empty.push(r.end..f.range().end);
        }
        if !enumeration && child(*f, N::Visibility).is_some() && value.starts_with('_') {
            out.add(
                "clippy::pub_underscore_fields",
                "field marked as public but also inferred as unused because it's prefixed with `_`",
                f.range().start..r.end,
            );
        }
        if child(i, N::Visibility).is_none() && !enumeration && value.split_once('_').is_some_and(|(s, _)| s == prefix)
        {
            out.add(
                "clippy::struct_field_names",
                "field name starts with the struct's name",
                f.range(),
            );
        }
    }
    if fields.len() >= 3 && child(i, N::Visibility).is_none() {
        if enumeration {
            if let Some(message) = affix(fields.iter().filter_map(|f| name(*f))) {
                out.add("clippy::enum_variant_names", message, declared(i));
            }
        } else if fields
            .iter()
            .all(|f| name(*f).is_some_and(|v| v.starts_with(&format!("{prefix}_"))))
        {
            out.add(
                "clippy::struct_field_names",
                format!("all fields have the same prefix: `{prefix}`"),
                i.range(),
            );
        }
    }
}

fn implementation(root: Node<'_>, i: Node<'_>, exports: Exports<'_>, minor: u32, out: &mut Output) {
    let Some(t) = i.child_nodes().filter(|n| n.kind() == N::Type).last().map(src) else {
        return;
    };
    // The pinned `check_enum` needs `#[default]` on a variant, stable since Rust 1.62.
    // The pinned edit removes the impl, derives `Default` and marks the variant with `#[default]`.
    if minor >= 62
        && let Some((def, v)) = enum_default(root, i, t)
    {
        let (at, mark) = (declared(def).start, declared(v).start);
        out.add("clippy::derivable_impls", "this `impl` can be derived", declared(i))
            .parts(
                MACHINE,
                vec![
                    (declared(i), String::new()),
                    (at..at, format!("#[derive(Default)]\n{}", indent(def))),
                    (mark..mark, format!("#[default]\n{}", indent(v))),
                ],
            );
        return;
    }
    let base = t.split('<').next().unwrap_or_default().trim();
    let exact = items(root).find(|d| word(*d, "struct") && name(*d) == Some(t));
    // An inherent impl can name a type of the file with its generic arguments (futures-intrusive, git2).
    let local = items(root).any(|d| ["struct", "enum", "union"].iter().any(|k| word(d, k)) && name(d) == Some(base));
    if exact.is_none() && (word(i, "for") || !local) {
        return;
    }
    let mut span = i.range();
    if i.source().get(span.end) == Some(&b'\n') {
        span.end += 1;
    }
    if word(i, "for")
        && let Some(def) = exact
    {
        let Some(body) = items(i).next().and_then(|m| child(m, N::Block)) else {
            return;
        };
        match child(i, N::Type).map(src) {
            Some("Drop") if first(body).is_none() => out
                .add("clippy::empty_drop", "empty drop implementation", i.range())
                .edit(span, REVIEW, ""),
            // The pinned rule skips an impl with docs and a `default` method with an attribute (idna, fxhash).
            Some("Default")
                if [i, items(i).next().unwrap_or(i)]
                    .iter()
                    .all(|n| slice(*n, n.range().start..declared(*n).start).trim().is_empty())
                    && inner(body).is_some_and(|v| {
                        v.kind() == N::Aggregate
                            && v.child_nodes().count() > 1
                            && v.child_nodes().skip(1).all(|c| matches!(src(c), "false" | "0"))
                    }) =>
            {
                let pos = def.range().start;
                out.add("clippy::derivable_impls", "this `impl` can be derived", i.range())
                    .parts(
                        MACHINE,
                        vec![(span, String::new()), (pos..pos, "#[derive(Default)]\n".into())],
                    );
            }
            _ => {}
        }
        return;
    }
    for m in items(i).filter(|m| open(*m, exports).is_some()) {
        if child(m, N::Block).is_none() {
            continue;
        }
        match name(m) {
            Some("len")
                if exact.is_some()
                    && params(m).count() == 1
                    && !items(root)
                        .filter(|x| word(*x, "impl") && child(*x, N::Type).map(src) == Some(t))
                        .any(|x| items(x).any(|f| name(f) == Some("is_empty"))) =>
            {
                // The driver reports the signature without docs and attributes (aho-corasick).
                out.add(
                    "clippy::len_without_is_empty",
                    format!("struct `{t}` has a public `len` method, but no `is_empty` method"),
                    signature(m),
                );
            }
            // The pinned rule skips a generic, unsafe or hidden `new`, and reads `-> Self` and `-> Name` alike. It
            // reports the method without its docs (csv, globset, headers).
            Some("new")
                if params(m).next().is_none()
                    && child(m, N::Type).map(src).is_some_and(|r| r == "Self" || r == t)
                    && child(m, N::Generics).is_none()
                    && !word(m, "unsafe")
                    && !hidden_item(m)
                    && without_default(root, t) =>
            {
                // The driver copies each `cfg` of `new` and indents the impl as the original one. Another attribute,
                // also a doc comment, makes the edit `MaybeIncorrect` (csv, globset: 12 edits).
                let pos = i.range().end;
                let attrs: Vec<_> = m.child_nodes().filter(|a| a.kind() == N::Attribute).collect();
                let cfg = |a: &Node<'_>| src(*a).starts_with("#[cfg(");
                let mode = if attrs.iter().all(cfg) { MACHINE } else { REVIEW };
                let start = declared(i).start;
                let source = i.source();
                let line = source
                    .get(..start)
                    .and_then(|b| b.iter().rposition(|c| *c == b'\n'))
                    .map_or(0, |at| at + 1);
                let indent = source
                    .get(line..start)
                    .and_then(|b| str::from_utf8(b).ok())
                    .filter(|t| t.chars().all(|c| c == ' ' || c == '\t'))
                    .unwrap_or_default();
                let mut cfgs = String::new();
                for a in attrs.iter().filter(|a| cfg(a)) {
                    cfgs.push_str(src(*a));
                    cfgs.push('\n');
                }
                // The pinned edit repeats the generics and the `where` clause of the impl.
                let generics = child(i, N::Generics).map_or("", src);
                let clause = child(i, N::Where).map_or_else(String::new, |w| format!("\n{}\n", src(w)));
                let text = format!(
                    "{cfgs}impl{generics} Default for {t}{clause} {{\n    fn default() -> Self {{\n        Self::new()\n    }}\n}}"
                );
                let body: Vec<String> = text.lines().map(|l| format!("{indent}{l}")).collect();
                out.add(
                    "clippy::new_without_default",
                    format!("you should consider adding a `Default` implementation for `{t}`"),
                    declared(m).start..m.range().end,
                )
                .edit(pos..pos, mode, format!("\n\n{}", body.join("\n")));
            }
            _ => {}
        }
    }
}

// The pinned rule asks whether the type implements `Default`. The file decides only for a type that it defines
// without `derive(Default)` and without an `impl` of `Default`, in any path form. Another type stays silent.
// The type of the file has no `Default`. A generic type is named without its arguments (futures-intrusive, git2).
fn without_default(root: Node<'_>, t: &str) -> bool {
    let base = |t: &str| t.split('<').next().unwrap_or_default().trim().to_owned();
    let own = base(t);
    let defined = root.descendants().find(|x| {
        x.kind() == N::Item
            && (word(*x, "struct") || word(*x, "enum") || word(*x, "union"))
            && name(*x) == Some(own.as_str())
    });
    defined.is_some_and(|d| has_derive(d, "Default").is_none())
        && !root.descendants().any(|x| {
            let mut types = x.child_nodes().filter(|n| n.kind() == N::Type);
            x.kind() == N::Item
                && word(x, "impl")
                && word(x, "for")
                && types
                    .next()
                    .is_some_and(|tr| src(tr).rsplit("::").next() == Some("Default"))
                && types.next().is_some_and(|ty| base(src(ty)) == own)
        })
}

fn constructor(root: Node<'_>, n: Node<'_>, out: &mut Output) {
    if let Some(t) = src(n).strip_suffix("::default()")
        // A `#[non_exhaustive]` struct keeps its constructor (aws-config).
        && items(root).any(|i| {
            name(i) == Some(t)
                && word(i, "struct")
                && src(i).ends_with(';')
                && child(i, N::Field).is_none()
                && !i.child_nodes().any(|a| a.kind() == N::Attribute && src(a) == "#[non_exhaustive]")
        })
    {
        out.add(
            "clippy::default_constructed_unit_structs",
            "use of `default` to create a unit struct",
            n.range(),
        )
        .edit(n.range().start + t.len()..n.range().end, MACHINE, "");
    }
    if n.kind() != N::Aggregate {
        return;
    }
    let Some(t) = first(n).map(src) else { return };
    let Some(def) = items(root).find(|i| word(*i, "struct") && name(*i) == Some(t)) else {
        return;
    };
    let Some((_, rest)) = src(n).split_once('{') else {
        return;
    };
    let Some(body) = rest.strip_suffix('}').map(str::trim) else {
        return;
    };
    let fields: Vec<_> = def.child_nodes().filter(|f| f.kind() == N::Field).collect();
    if fields.is_empty() {
        return;
    }
    if fields.iter().all(|f| ident(*f).is_none())
        && body
            .split(',')
            .enumerate()
            .all(|(i, f)| f.trim_start().starts_with(&format!("{i}:")))
    {
        let values = n.child_nodes().skip(1).map(src).collect::<Vec<_>>();
        if fields.len() == values.len() {
            out.add(
                "clippy::init_numbered_fields",
                "used a field initializer for a tuple struct",
                n.range(),
            )
            .replace(MACHINE, format!("{t}({})", values.join(", ")));
        }
    } else if let Some(names) = fields.iter().copied().map(name).collect::<Option<Vec<_>>>() {
        // Each shorthand field with its file offset and its place in the declaration.
        let mut at = n.range().end - rest.len();
        let mut given = Vec::new();
        for part in rest.strip_suffix('}').unwrap_or(rest).split(',') {
            let key = part.trim();
            let start = at + part.len() - part.trim_start().len();
            at += part.len() + 1;
            // A final comma adds no field. Clippy leaves the base of a struct update in place.
            if key.is_empty() || key.starts_with("..") {
                continue;
            }
            let Some(order) = names.iter().position(|declared| *declared == key) else {
                return;
            };
            given.push((order, start..start + key.len()));
        }
        let (Some((_, head)), Some((_, last))) = (given.first(), given.last()) else {
            return;
        };
        if given.is_sorted_by_key(|(order, _)| *order) {
            return;
        }
        // Clippy keeps the text between the fields and moves only the names.
        let mut sorted = given.clone();
        sorted.sort_by_key(|(order, _)| *order);
        let mut proposal = String::new();
        for (i, (_, moved)) in sorted.iter().enumerate() {
            proposal.push_str(slice(n, moved.clone()));
            if let (Some((_, this)), Some((_, next))) = (given.get(i), given.get(i + 1)) {
                proposal.push_str(slice(n, this.end..next.start));
            }
        }
        out.add(
            "clippy::inconsistent_struct_constructor",
            "struct constructor field order is inconsistent with struct definition field order",
            head.start..last.end,
        )
        .replace(MACHINE, proposal);
    }
}

// The pinned `check_enum_common_affix`: the camel-case words that all variants share at the start, else at the end.
// A variant of one word ends the check (ron: `Range`).
fn affix<'a>(names: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut names = names.peekable();
    let first = camel_words(names.peek()?);
    let (mut pre, mut post) = (first.clone(), first.into_iter().rev().collect::<Vec<_>>());
    for v in names {
        let words = camel_words(v);
        if words.len() == 1 {
            return None;
        }
        pre = pre
            .iter()
            .zip(&words)
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| *a)
            .collect();
        post = post
            .iter()
            .zip(words.iter().rev())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| *a)
            .collect();
    }
    if !pre.iter().all(|p| p.is_empty() || *p == "_") {
        Some(format!("all variants have the same prefix: `{}`", pre.concat()))
    } else if post.is_empty() {
        None
    } else {
        post.reverse();
        Some(format!("all variants have the same postfix: `{}`", post.concat()))
    }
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

// The pinned `check_enum`: `impl Default` for an enum of the file whose `default` gives a unit variant, with one item,
// no docs on the impl and no attribute on the item (asn1-rs-derive, darling, git2).
fn enum_default<'a>(root: Node<'a>, i: Node<'_>, t: &str) -> Option<(Node<'a>, Node<'a>)> {
    let base = t.split('<').next().unwrap_or_default().trim();
    let mut members = items(i);
    let (Some(m), None) = (members.next(), members.next()) else {
        return None;
    };
    let head = slice(i, i.range().start..declared(i).start);
    if !word(i, "for")
        || !child(i, N::Type)
            .is_some_and(|x| matches!(src(x), "Default" | "std::default::Default" | "core::default::Default"))
        || head.contains("///")
        || head.contains("/**")
        || head.contains("#[doc")
        || !slice(m, m.range().start..declared(m).start).trim().is_empty()
    {
        return None;
    }
    let v = child(m, N::Block).and_then(inner).filter(|v| v.kind() == N::Path)?;
    let (owner, variant) = src(v).rsplit_once("::").unwrap_or_else(|| ("", src(v)));
    if !matches!(owner, "" | "Self") && owner != base {
        return None;
    }
    let def = items(root).find(|d| word(*d, "enum") && name(*d) == Some(base))?;
    def.child_nodes()
        .filter(|f| f.kind() == N::Field)
        .find(|f| {
            name(*f) == Some(variant)
                && !f
                    .child_nodes()
                    .any(|a| a.kind() == N::Attribute && src(a) == "#[non_exhaustive]")
                && title(*f).is_some_and(|r| {
                    f.source().get(r.end..f.range().end).is_some_and(|rest| {
                        let rest = rest.trim_ascii();
                        rest.is_empty() || rest == b"," || rest.starts_with(b"=")
                    })
                })
        })
        .map(|f| (def, f))
}
