use super::*;

pub(super) const ROWS: &[Row] = &[
    Row(
        "empty_enum_variants_with_brackets empty_enums empty_structs_with_brackets exhaustive_enums \
         exhaustive_structs pub_underscore_fields struct_excessive_bools",
        Check::Node(&[Form::Struct, Form::Enum], declaration),
    ),
    Row(
        "derivable_impls empty_drop new_without_default",
        Check::Node(&[Form::Impl], implementation),
    ),
    Row("multiple_inherent_impl", Check::Node(&[Form::Impl], repeated)),
    Row(
        "fn_params_excessive_bools inline_fn_without_body",
        Check::Node(&[Form::Fn], signature),
    ),
    Row(
        "inconsistent_struct_constructor init_numbered_fields",
        Check::Node(&[Form::Aggregate], constructor),
    ),
    Row("redundant_field_names", Check::Node(&[Form::Aggregate], shorthand)),
    Row(
        "field_scoped_visibility_modifiers partial_pub_fields",
        Check::Node(&[Form::Struct], visible),
    ),
    Row(
        "needless_pub_self pub_with_shorthand pub_without_shorthand",
        Check::Node(&[Form::Visibility], restricted),
    ),
    Row(
        "default_constructed_unit_structs",
        Check::Body(&[Form::Call], super::defaults::unit),
    ),
];

fn repeated<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let own = |i: Node<'a>| {
        child(i, N::Type)
            .map(src)
            .filter(|_| form(i) == Form::Impl && !word(i, "for"))
    };
    let Some(name) = own(i) else { return };
    let mut before = cx.krate.files[cx.file]
        .items
        .iter()
        .take_while(|(n, _)| n.range().start < i.range().start);
    if before.any(|(other, _)| own(*other) == Some(name)) {
        out.add(
            "clippy::multiple_inherent_impl",
            "multiple implementations of this structure",
            i.range(),
        );
    }
}

fn signature<'a>(_: &Cx<'a>, i: Node<'a>, out: &mut Output) {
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
}

fn first_after(n: Node<'_>, start: usize) -> usize {
    let text = slice(n, start..n.range().end);
    n.range().end - text.trim_start().len()
}
fn is_bool(n: &Node<'_>) -> bool {
    child(*n, N::Type).is_some_and(|t| src(t) == "bool")
}

fn declaration<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some(id) = ident(i) else { return };
    let fields: Vec<_> = i.child_nodes().filter(|f| f.kind() == N::Field).collect();
    let enumeration = word(i, "enum");
    if enumeration && fields.is_empty() {
        out.add("clippy::empty_enums", "enum with no variants", declared(i));
    }
    if let Some(public) = open(i, cx) {
        let start = public.range().start;
        if !i
            .child_nodes()
            .any(|c| c.kind() == N::Attribute && src(c) == "#[non_exhaustive]")
            // Each field must be public: `pub(crate)` keeps the struct closed (tinystr).
            && (enumeration
                || fields
                    .iter()
                    .all(|f| child(*f, N::Visibility).is_some_and(|v| src(v) == "pub")))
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
    for f in &fields {
        let Some(r) = ident(*f) else { continue };
        let value = slice(*f, r.clone());
        if enumeration && src(*f).ends_with("{}") {
            out.add(
                "clippy::empty_enum_variants_with_brackets",
                "enum variant has empty brackets",
                r.end..f.range().end,
            )
            .replace(REVIEW, "");
        }
        if !enumeration && child(*f, N::Visibility).is_some() && value.starts_with('_') {
            out.add(
                "clippy::pub_underscore_fields",
                "field marked as public but also inferred as unused because it's prefixed with `_`",
                f.range().start..r.end,
            );
        }
    }
}

fn implementation<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let types = cx.krate.types;
    let written = i.child_nodes().filter(|n| n.kind() == N::Type).last().map(src);
    let (Some(t), Some(own)) = (written, types.implementor(cx.file, i.range().start)) else {
        return;
    };
    if word(i, "for") {
        let def = types.declaration(&own).filter(|(file, _)| *file == cx.file);
        let Some(def) = def.map(|(_, def)| def) else { return };
        let whole = declared(i);
        let derive = || {
            let attr = if word(i, "const") {
                cx.krate.facts.feature("derive_const").then_some("derive_const")?
            } else {
                "derive"
            };
            let at = declared(def).start;
            Some((at..at, format!("#[{attr}(Default)]\n{}", indent(def))))
        };
        // The pinned `check_enum` needs `#[default]` on a variant, stable since Rust 1.62.
        if cx.minor >= 62
            && let Some(v) = default_variant(def, i)
            && let Some(derive) = derive()
        {
            let at = declared(v).start;
            let mark = (at..at, format!("#[default]\n{}", indent(v)));
            out.add("clippy::derivable_impls", "this `impl` can be derived", whole.clone())
                .parts(MACHINE, vec![(whole, String::new()), derive, mark]);
            return;
        }
        if !word(def, "struct") || name(def) != Some(t) {
            return;
        }
        let Some(body) = items(i).next().and_then(|m| child(m, N::Block)) else {
            return;
        };
        match child(i, N::Type).map(src) {
            Some("Drop") if first(body).is_none() => out
                .add("clippy::empty_drop", "empty drop implementation", whole)
                .replace(REVIEW, ""),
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
                let Some(derive) = derive() else { return };
                out.add("clippy::derivable_impls", "this `impl` can be derived", whole.clone())
                    .parts(MACHINE, vec![(whole, String::new()), derive]);
            }
            _ => {}
        }
        return;
    }
    for m in items(i).filter(|m| open(*m, cx).is_some()) {
        if child(m, N::Block).is_none() {
            continue;
        }
        match name(m) {
            // The pinned rule skips a generic, unsafe or hidden `new`, and reads `-> Self` and `-> Name` alike. It
            // reports the method without its docs (csv, globset, headers).
            Some("new")
                if params(m).next().is_none()
                    && child(m, N::Type).map(src).is_some_and(|r| r == "Self" || r == t)
                    && child(m, N::Generics).is_none()
                    && !word(m, "unsafe")
                    && !hidden_item(m)
                    && !types.implements(&own, "default::Default") =>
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

fn constructor<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let path = first(n).filter(|p| p.kind() == N::Path && src(n).ends_with('}') && cx.inner.is_some());
    let Some(t) = path.map(src) else { return };
    let Some(def) = items(cx.root).find(|i| name(*i) == Some(t) && word(*i, "struct")) else {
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

// The pinned `check_enum`: the unit variant that `default` gives in an `impl Default` for an enum, with one item, no docs
// on the impl and no attribute on the item (asn1-rs-derive, darling, git2).
fn default_variant<'a>(def: Node<'a>, i: Node<'_>) -> Option<Node<'a>> {
    let mut members = items(i);
    let (Some(m), None) = (members.next(), members.next()) else {
        return None;
    };
    let head = slice(i, i.range().start..declared(i).start);
    if !word(def, "enum")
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
    if !matches!(owner, "" | "Self") && Some(owner) != name(def) {
        return None;
    }
    fields(def).find(|f| {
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
}

// `S { x: x }` is `S { x }`.
fn shorthand<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if cx.minor < 17 || !src(n).ends_with('}') {
        return;
    }
    for part in parts(n).windows(3) {
        if let [(field, name), (":", _), (value, end)] = part
            && !field.starts_with(|c: char| c.is_ascii_digit())
            && symbol(field) == symbol(value)
        {
            out.add(
                "clippy::redundant_field_names",
                "redundant field names in struct initialization",
                name.start..end.end,
            )
            .replace(MACHINE, (*field).to_owned());
        }
    }
}

fn visible<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let public = |f: Node<'_>| exported(f).is_some();
    // The first field decides, and only the first other one counts.
    let usual = fields(n).next().is_some_and(public);
    if let Some(odd) = fields(n).find(|f| public(*f) != usual) {
        let start = declared(odd).start;
        out.add(
            "clippy::partial_pub_fields",
            "mixed usage of pub and non-pub fields",
            child(odd, N::Visibility).map_or(start..start, |v| v.range()),
        );
    }
    for scope in fields(n).filter_map(|f| child(f, N::Visibility)) {
        if src(scope) != "pub" && token(scope, "self").is_none() {
            out.add(
                "clippy::field_scoped_visibility_modifiers",
                "scoped visibility modifier on a field",
                scope.range(),
            );
        }
    }
}

fn restricted<'a>(cx: &Cx<'a>, v: Node<'a>, out: &mut Output) {
    let mut around = cx.parents(v);
    let item = around.next().filter(|i| i.kind() == N::Item);
    let owner = around.find(|i| i.kind() == N::Item).map(form);
    if item.is_none() || matches!(owner, Some(Form::Impl | Form::Trait | Form::ExternBlock)) {
        return;
    }
    let words: Vec<_> = tokens(v).map(|(w, _)| w).collect();
    let (long, scope) = match words[..] {
        ["pub", "(", "in", scope @ ("self" | "super" | "crate"), ")"] => (true, scope),
        ["pub", "(", scope @ ("self" | "super" | "crate"), ")"] => (false, scope),
        _ => return,
    };
    if scope == "self" {
        let message = format!("unnecessary `pub({}self)`", if long { "in " } else { "" });
        out.add("clippy::needless_pub_self", message, v.range())
            .replace(MACHINE, "");
    }
    let (rule, message, text) = if long {
        (
            "clippy::pub_without_shorthand",
            "usage of `pub` with `in`",
            format!("pub({scope})"),
        )
    } else {
        (
            "clippy::pub_with_shorthand",
            "usage of `pub` without `in`",
            format!("pub(in {scope})"),
        )
    };
    out.add(rule, message, v.range()).replace(MACHINE, text);
}
