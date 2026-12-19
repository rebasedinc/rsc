use super::*;

// Clippy reports an item, a field or a variant without documentation that the crate does not export.
// It omits a test function and a hidden item. The compiler reports an exported item.
fn docs(out: &mut Output, n: Node<'_>, what: &str, private: bool) {
    let marked = |start: &str| {
        n.child_nodes()
            .any(|a| a.kind() == N::Attribute && src(a).starts_with(start))
    };
    if private
        && !["///", "/**", "#[doc", "#[test]"].into_iter().any(marked)
        && let Some(r) = title(n).filter(|r| slice(n, r.clone()) != "_")
    {
        out.add(
            "clippy::missing_docs_in_private_items",
            format!("missing documentation for {what}"),
            r,
        );
    }
}
pub(super) fn run(root: Node<'_>, out: &mut Output, exports: Exports<'_>) {
    let mut late = Output::default();
    // Each item of the file and of its inline modules, in source order.
    let mut all = Vec::new();
    let mut next: Vec<_> = items(root).collect();
    next.reverse();
    while let Some(i) = next.pop() {
        all.push(i);
        if word(i, "mod") {
            let inner: Vec<_> = items(i).collect();
            next.extend(inner.into_iter().rev());
        }
    }
    for i in all {
        let private = exports.private(i);
        if function(i) {
            method_item(root, i, None, exports, out);
        } else if word(i, "struct") || word(i, "union") {
            docs(out, i, if word(i, "union") { "a union" } else { "a struct" }, private);
            // The pinned rule takes an exported struct with more than one field whose only field outside the API has
            // the type `()` (http: `_priv: ()`). It reports the struct without its attributes and docs.
            let all: Vec<_> = fields(i).collect();
            let mut closed = all
                .iter()
                .filter(|f| child(**f, N::Visibility).is_none_or(|v| src(v) != "pub"));
            if word(i, "struct")
                && open(i, exports).is_some()
                && all.len() > 1
                && let (Some(f), None) = (closed.next(), closed.next())
                && child(*f, N::Type).is_some_and(|t| src(t).replace(' ', "") == "()")
            {
                out.add(
                    "clippy::manual_non_exhaustive",
                    "this seems like a manual implementation of the non-exhaustive pattern",
                    declared(i),
                )
                .also(f.range())
                .edit(
                    declared(i).start..declared(i).start,
                    REVIEW,
                    format!("#[non_exhaustive]\n{}", indent(i)),
                );
            }
            for f in fields(i) {
                docs(out, f, "a field", exports.private(f));
            }
        } else if word(i, "enum") {
            docs(out, i, "an enum", private);
            hidden_variant(root, i, exports, out);
            for v in fields(i) {
                docs(out, v, "a variant", exports.private(v));
                for f in fields(v) {
                    docs(out, f, "a field", exports.private(f));
                }
            }
        } else if word(i, "trait") {
            docs(out, i, "a trait", private);
            for m in items(i) {
                docs(out, m, member(m), exports.private(m));
                if function(m) {
                    convention(m, true, supertrait_copy(i), out);
                }
                // Clippy reports an exported method with a body.
                if exports.public(m) && function(m) && child(m, N::Block).is_some() {
                    inline(m, out);
                }
            }
        } else if word(i, "mod") {
            // The file of a module can hold its documentation. A declaration alone does not show it.
            let body = src(i).split_once('{').map(|(_, body)| body.trim_start());
            if body.is_some_and(|b| !["//!", "/*!", "#![doc"].iter().any(|start| b.starts_with(start))) {
                docs(out, i, "a module", private);
            }
        } else if word(i, "impl") {
            let Some(t) = child(i, N::Type) else { continue };
            if !word(i, "for") {
                // `to_*` reads whether the type is `Copy`: a derive or an `impl Copy` of this file.
                let key = src(t).split('<').next().unwrap_or_default().trim();
                // A derive on a generic type gives `Copy` only for `Copy` parameters, which the impl may not bound.
                let copy = items(root)
                    .find(|d| (word(*d, "struct") || word(*d, "enum")) && name(*d) == Some(key))
                    .filter(|d| child(*d, N::Generics).is_none_or(|g| nodes(g, N::TypeParameter).next().is_none()))
                    .map(|d| {
                        has_derive(d, "Copy").is_some()
                            || items(root).any(|x| {
                                word(x, "impl")
                                    && src(x).split('{').next().is_some_and(|h| h.contains("Copy for"))
                                    && x.child_nodes()
                                        .filter(|n| n.kind() == N::Type)
                                        .last()
                                        .is_some_and(|n| src(n).split('<').next() == Some(key))
                            })
                    });
                for m in items(i) {
                    if function(m) {
                        method_item(root, m, Some(src(t)), exports, out);
                        // The default `avoid-breaking-exported-api` keeps an exported method as it is.
                        if exports.private(m) {
                            convention(m, false, copy, out);
                        }
                    } else {
                        docs(out, m, member(m), exports.private(m));
                    }
                }
            } else if let Some(ty) = i.child_nodes().filter(|x| x.kind() == N::Type).nth(1) {
                // The crate exports a method of a trait implementation when it exports the trait and the type.
                for m in items(i).filter(|m| function(*m) && exports.public(*m)) {
                    inline(m, out);
                }
                if src(t) == "std::fmt::Debug"
                    && let Some(def) = items(root).find(|m| name(*m) == Some(src(ty)))
                {
                    for f in fields(def).filter(|f| name(*f).is_some_and(|k| !src(i).contains(&format!("self.{k}")))) {
                        out.add(
                            "clippy::missing_fields_in_debug",
                            "manual `Debug` impl does not include all fields",
                            i.range(),
                        )
                        .also(f.range());
                    }
                }
                for own in items(root)
                    .filter(|n| {
                        word(*n, "impl") && !word(*n, "for") && child(*n, N::Type).is_some_and(|x| src(x) == src(ty))
                    })
                    .flat_map(items)
                {
                    if let Some(m) = items(i).find(|n| name(*n) == name(own)) {
                        late.add(
                            "clippy::same_name_method",
                            "method's name is the same as an existing method in a trait",
                            signature(own),
                        )
                        .also(signature(m));
                    }
                }
            }
        } else if let Some(what) = [
            ("const", "a constant"),
            ("static", "a static"),
            ("type", "a type alias"),
            ("macro_rules", "a macro"),
        ]
        .into_iter()
        .find_map(|(key, what)| word(i, key).then_some(what))
        {
            // Only `#[macro_export]` exports a macro. The module facts hold no other macro.
            let exported = i
                .child_nodes()
                .any(|a| a.kind() == N::Attribute && src(a).starts_with("#[macro_export"));
            docs(out, i, what, (private || word(i, "macro_rules")) && !exported);
        }
    }
    out.0.extend(late.0);
}

// Whether `Self` of a trait is `Copy`: a `Copy` supertrait gives `Some(true)`, no supertrait and no `where` clause give
// `Some(false)`. Another supertrait can imply `Copy`, so it gives `None`.
fn supertrait_copy(t: Node<'_>) -> Option<bool> {
    let head = slice(t, declared(t)).split('{').next().unwrap_or_default();
    let bounds = head.split_once(':').map(|(_, b)| b);
    if bounds.is_some_and(|b| b.split(['+', ' ', ',']).any(|w| w.trim() == "Copy")) {
        Some(true)
    } else if bounds.is_none() && !head.contains("where") {
        Some(false)
    } else {
        None
    }
}

// The pinned `wrong_self_convention`: the receiver that the prefix of a method name suggests. It checks each method
// of a trait declaration and each method of an inherent impl; a method of a trait impl follows its trait. `copy` tells
// whether `Self` is `Copy` when the source shows it: `self` by value then counts as `self` by reference.
fn convention(m: Node<'_>, trait_item: bool, copy: Option<bool>, out: &mut Output) {
    let (Some(key), Some(receiver)) = (name(m), params(m).next()) else {
        return;
    };
    // The implicit receiver: `self`, `mut self`, `&self` or `&mut self`, also with a lifetime. `self: T` is not one.
    let text: String = src(receiver).split_whitespace().collect::<Vec<_>>().join(" ");
    let kind = match text.strip_prefix('&').map(|r| {
        let r = r.trim_start();
        r.strip_prefix('\'').map_or(r, |l| {
            l.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')
                .trim_start()
        })
    }) {
        None if text == "self" || text == "mut self" => "value",
        Some("self") => "ref",
        Some("mut self") => "mut",
        _ => return,
    };
    let starts = |p: &str| key.starts_with(p) && key != p;
    let ends = |p: &str| key.ends_with(p) && key != p;
    let (allowed, rule): (&[&str], String) = if key == "new" {
        (&["no"], "methods called `new`".into())
    } else if starts("as_") {
        (&["ref", "mut"], "methods called `as_*`".into())
    } else if starts("from_") {
        (&["no"], "methods called `from_*`".into())
    } else if starts("into_") {
        (&["value"], "methods called `into_*`".into())
    } else if starts("is_") {
        (&["mut", "ref", "no"], "methods called `is_*`".into())
    } else if key == "to_mut" {
        (&["mut"], "methods called `to_mut`".into())
    } else if starts("to_") && ends("_mut") {
        (
            &["mut"],
            "methods with the following characteristics: (`to_*` and `*_mut`)".into(),
        )
    } else if starts("to_")
        && !trait_item
        && let Some(copy) = copy
    {
        let not = if copy { "" } else { " not" };
        let kinds: &[&str] = if copy { &["value"] } else { &["ref"] };
        (
            kinds,
            format!("methods with the following characteristics: (`to_*` and `self` type is{not} `Copy`)"),
        )
    } else {
        return;
    };
    // A `Copy` type takes `self` by value where a reference is the convention. An unknown `Copy` stays silent.
    let by_reference = allowed.contains(&"ref") && kind == "value";
    if allowed.contains(&kind) || by_reference && copy != Some(false) {
        return;
    }
    let described: Vec<_> = allowed
        .iter()
        .map(|k| match *k {
            "value" => "`self` by value",
            "ref" => "`self` by reference",
            "mut" => "`self` by mutable reference",
            _ => "no `self`",
        })
        .collect();
    out.add(
        "clippy::wrong_self_convention",
        format!("{rule} usually take {}", described.join(" or ")),
        receiver.range(),
    );
}

fn inline(m: Node<'_>, out: &mut Output) {
    if !src(m).contains("#[inline") {
        out.add(
            "clippy::missing_inline_in_public_items",
            "missing `#[inline]` on a publicly callable function",
            declared(m),
        );
    }
}

// The name that Clippy gives a member of a trait or of an implementation.
fn member(m: Node<'_>) -> &'static str {
    let receiver = params(m)
        .next()
        .is_some_and(|p| p.tokens().any(|(_, r)| slice(p, r) == "self"));
    match (function(m), word(m, "const"), receiver) {
        (true, _, true) => "a method",
        (true, ..) => "an associated function",
        (_, true, _) => "an associated constant",
        _ => "an associated type",
    }
}
fn method_item(root: Node<'_>, m: Node<'_>, owner: Option<&str>, exports: Exports<'_>, out: &mut Output) {
    let receiver = params(m).find(|p| src(*p) == "&self");
    docs(
        out,
        m,
        if owner.is_some() { member(m) } else { "a function" },
        exports.private(m),
    );
    let returns = child(m, N::Type).is_some_and(|t| src(t) == "Self");
    if open(m, exports).is_some() {
        inline(m, out);
        let consumes = params(m)
            .next()
            .is_some_and(|p| p.tokens().any(|(_, r)| slice(p, r) == "self"));
        if returns && consumes && !src(m).contains("#[must_use") {
            out.add(
                "clippy::return_self_not_must_use",
                "missing `#[must_use]` attribute on a method returning `Self`",
                declared(m),
            );
        }
    }
    if returns
        && let (Some(ty), Some(key)) = (owner, name(m))
        && ty.eq_ignore_ascii_case(key)
    {
        out.add(
            "clippy::self_named_constructors",
            format!("constructor `{key}` has the same name as the type"),
            m.range(),
        );
    }
    if child(m, N::Visibility).is_none()
        && let Some(p) = receiver
        && single_use(m, "self").is_some()
    {
        out.add("clippy::unused_self", "unused `self` argument", p.range());
    }
    if let Some(block) = child(m, N::Block) {
        let stmts = block.child_nodes().collect::<Vec<_>>();
        for pair in stmts.windows(2) {
            // The pinned rule needs a struct whose fields this code can name: one of this file, not `Box` or an
            // external type with private fields or `#[non_exhaustive]` (miniz_oxide, aws-runtime). It assigns a
            // field, not an element of one (poly1305).
            if let Some((pat, v)) = binding(pair[0])
                && let Some(t) = src(v).strip_suffix("::default()")
                && let Some(t) = if t == "Self" { owner } else { Some(t) }
                && nodes(root, N::Item).any(|d| word(d, "struct") && name(d) == Some(t))
                && let Some(k) = src(pat).strip_prefix("mut ")
                && src(pair[1]).starts_with(&format!("{k}."))
                && one(pair[1])
                    .and_then(|n| op(n, "="))
                    .is_some_and(|(dest, _)| !src(dest).ends_with(']'))
            {
                out.add(
                    "clippy::field_reassign_with_default",
                    "field assignment outside of initializer for an instance created with Default::default()",
                    pair[1].range(),
                )
                .also(pair[0].range());
            }
        }
    }
    for n in m.descendants() {
        if n.kind() == N::Aggregate
            && let Some((key, tail)) = src(n).split_once('{')
            && let Some((before, base)) = tail.trim_end_matches('}').split_once("..")
            && let Some(def) = items(root).find(|d| name(*d) == Some(key))
        {
            if before.is_empty() {
                out.add(
                    "clippy::unnecessary_struct_initialization",
                    "unnecessary struct building",
                    n.range(),
                )
                .replace(MACHINE, base.to_owned());
            } else if fields(def).all(|f| name(f).is_some_and(|s| before.contains(&format!("{s}:"))))
                && let Some(p) = n.child_nodes().last()
            {
                out.add(
                    "clippy::needless_update",
                    "struct update has no effect, all the fields in the struct have already been specified",
                    p.range(),
                );
            }
        }
        if n.kind() == N::Path
            && src(n).starts_with('_')
            && let Some(def) = items(root).find(|m| name(*m) == Some(src(n)))
        {
            out.add(
                "clippy::used_underscore_items",
                "used underscore-prefixed item",
                n.range(),
            )
            .also(signature(def));
        }
        if n.kind() == N::Pattern && src(n) == "None{}" {
            out.add(
                "clippy::unneeded_struct_pattern",
                "struct pattern is not needed for a unit variant",
                n.range().end - 2..n.range().end,
            )
            .replace(MACHINE, "");
        }
    }
}

// The pinned rule takes an exported enum without `#[non_exhaustive]`, with more than one variant and exactly one unit
// variant with `#[doc(hidden)]` that the crate never builds (criterion, git2). The file stands in for the crate.
fn hidden_variant(root: Node<'_>, i: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    let Some(key) = name(i) else { return };
    let variants: Vec<_> = fields(i).collect();
    let unit = |v: Node<'_>| {
        title(v).is_some_and(|r| {
            v.source().get(r.end..v.range().end).is_some_and(|rest| {
                let rest = rest.trim_ascii();
                rest.is_empty() || rest == b"," || rest.starts_with(b"=")
            })
        })
    };
    let mut hidden = variants
        .iter()
        .filter(|v| unit(**v) && v.child_nodes().any(|a| a.kind() == N::Attribute && doc_hidden(a)));
    let (Some(v), None) = (hidden.next(), hidden.next()) else {
        return;
    };
    let Some(variant) = name(*v) else { return };
    let patterns: Vec<usize> = nodes(root, N::Pattern)
        .flat_map(|p| p.child_nodes())
        .filter(|p| p.kind() == N::Path)
        .map(|p| p.range().start)
        .collect();
    // A bare name after `use E::*` builds the variant too (tungstenite). A derived `Deserialize`, or `Clone` without
    // `Copy`, builds each variant (cargo_metadata).
    let built = nodes(root, N::Path).any(|p| {
        !patterns.contains(&p.range().start)
            && src(p).rsplit_once("::").map_or_else(
                || src(p) == variant,
                |(owner, last)| last == variant && (owner == key || owner == "Self"),
            )
    }) || has_derive(i, "Deserialize").is_some()
        || (has_derive(i, "Clone").is_some() && has_derive(i, "Copy").is_none());
    if open(i, exports).is_some()
        && variants.len() > 1
        && !i
            .child_nodes()
            .any(|a| a.kind() == N::Attribute && src(a) == "#[non_exhaustive]")
        && !built
    {
        out.add(
            "clippy::manual_non_exhaustive",
            "this seems like a manual implementation of the non-exhaustive pattern",
            declared(i),
        )
        .also(v.range())
        .edit(
            declared(i).start..declared(i).start,
            REVIEW,
            format!("#[non_exhaustive]\n{}", indent(i)),
        );
    }
}
