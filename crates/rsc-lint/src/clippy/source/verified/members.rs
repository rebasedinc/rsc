use rsc_resolve::Named;
use rsc_syntax::Edition;

use super::{defaults::words, *};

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
                    convention(m, true, supertrait_copy(i, exports.file, exports, 8), out);
                    constructor(m, None, exports, out);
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
                // `to_*` reads whether the type is `Copy`. A derive on a generic type gives `Copy` only for `Copy`
                // parameters, which the implementation may not bound.
                let own = exports
                    .types
                    .and_then(|types| types.implementor(exports.file, i.range().start));
                let copy = exports.types.zip(own.as_ref()).and_then(|(types, own)| {
                    let copy = types.implements(own, "marker::Copy");
                    let generic = types.declaration(own).is_some_and(|(_, d)| {
                        child(d, N::Generics).is_some_and(|g| child(g, N::TypeParameter).is_some())
                    });
                    (!copy || !generic).then_some(copy)
                });
                for m in items(i) {
                    if function(m) {
                        method_item(root, m, Some(src(t)), exports, out);
                        if let Some(own) = &own {
                            constructor(m, Some(own), exports, out);
                        }
                        // The default `avoid-breaking-exported-api` keeps an exported method as it is.
                        if exports.private(m) {
                            convention(m, false, copy, out);
                        } else if open(m, exports).is_some() {
                            confused(m, src(t), copy, out);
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

// Whether the supertraits of a trait make `Self` `Copy`. A bound without facts gives no answer.
fn supertrait_copy(t: Node<'_>, file: usize, exports: Exports<'_>, depth: usize) -> Option<bool> {
    let depth = depth.checked_sub(1)?;
    let stated = rsc_analysis::bounds(t);
    let stated = stated.iter().filter(|(ty, _)| *ty == "Self").map(|(_, bound)| *bound);
    let mut copy = false;
    for bound in t.child_nodes().filter(|n| n.kind() == N::Path).chain(stated) {
        let names = words(bound);
        copy |= match exports.facts.named(file, t.range().start, &names, false)? {
            Named::Local(file, start) => supertrait_copy(exports.definition(file, start)?, file, exports, depth)?,
            Named::Free | Named::Glob(true) => names == ["Copy"],
            Named::Foreign(whole) if ["std::", "core::", "alloc::"].iter().any(|l| whole.starts_with(l)) => {
                whole.ends_with("::Copy")
            }
            Named::Foreign(_) | Named::Glob(false) => return None,
        };
    }
    Some(copy)
}

// The pinned `new_ret_no_self`: a function `new` whose result cannot hold `Self`. `own` is the type of an inherent
// implementation, and a trait has none. An alias and a name without facts can hold the type.
fn constructor(m: Node<'_>, own: Option<&rsc_analysis::Ty>, exports: Exports<'_>, out: &mut Output) {
    let holds = |p: Node<'_>| match exports.facts.named(exports.file, m.range().start, &words(p), false) {
        Some(Named::Local(file, start)) => {
            matches!(own, Some(rsc_analysis::Ty::Local(f, s, _)) if (*f, *s) == (file, start))
                || exports.definition(file, start).is_none_or(|d| word(d, "type"))
        }
        Some(Named::Glob(false)) | None => true,
        Some(_) => false,
    };
    let result = child(m, N::Type);
    let opaque = word(m, "async") || result.is_some_and(|t| token(t, "impl").is_some());
    if name(m) == Some("new")
        && !(own.is_none() && opaque)
        && result.is_none_or(|t| {
            token(t, "Self").is_none()
                && nodes(t, N::TokenTree).next().is_none()
                && (own.is_none() || !nodes(t, N::Path).any(holds))
        })
    {
        out.add(
            "clippy::new_ret_no_self",
            "methods called `new` usually return `Self`",
            declared(m),
        );
    }
}

// The methods of the standard traits that the pinned `should_implement_trait` reads: the trait, the method, the number
// of its parameters, how the first one takes `Self`, and the result, where an empty text stands for each type.
const TRAITS: [(&str, &str, usize, &str, &str); 30] = [
    ("ops::Add", "add", 2, "value", ""),
    ("ops::BitAnd", "bitand", 2, "value", ""),
    ("ops::BitOr", "bitor", 2, "value", ""),
    ("ops::BitXor", "bitxor", 2, "value", ""),
    ("ops::Div", "div", 2, "value", ""),
    ("ops::Mul", "mul", 2, "value", ""),
    ("ops::Rem", "rem", 2, "value", ""),
    ("ops::Shl", "shl", 2, "value", ""),
    ("ops::Shr", "shr", 2, "value", ""),
    ("ops::Sub", "sub", 2, "value", ""),
    ("ops::Neg", "neg", 1, "value", ""),
    ("ops::Not", "not", 1, "value", ""),
    ("iter::IntoIterator", "into_iter", 1, "value", ""),
    ("clone::Clone", "clone", 1, "ref", ""),
    ("cmp::Ord", "cmp", 2, "ref", ""),
    ("cmp::PartialEq", "eq", 2, "ref", "bool"),
    ("hash::Hash", "hash", 2, "ref", "()"),
    ("convert::AsRef", "as_ref", 1, "ref", "&"),
    ("borrow::Borrow", "borrow", 1, "ref", "&"),
    ("ops::Deref", "deref", 1, "ref", "&"),
    ("ops::Index", "index", 2, "ref", "&"),
    ("convert::AsMut", "as_mut", 1, "mut", "&"),
    ("borrow::BorrowMut", "borrow_mut", 1, "mut", "&"),
    ("ops::DerefMut", "deref_mut", 1, "mut", "&"),
    ("ops::IndexMut", "index_mut", 2, "mut", "&"),
    ("ops::Drop", "drop", 1, "mut", "()"),
    ("iter::Iterator", "next", 1, "mut", ""),
    ("default::Default", "default", 0, "no", ""),
    ("iter::FromIterator", "from_iter", 1, "no", ""),
    ("str::FromStr", "from_str", 1, "no", ""),
];

// The pinned `should_implement_trait`: an exported method with the name and the form of a method of a standard trait.
// `own` is the type of the implementation, and `copy` tells whether it is `Copy` when the source shows it.
fn confused(m: Node<'_>, own: &str, copy: Option<bool>, out: &mut Output) {
    let Some((owner, key, count, takes, result)) = TRAITS.iter().find(|t| Some(t.1) == name(m)).copied() else {
        return;
    };
    // A generic parameter of the method can have the name of the type.
    let shadowed = child(m, N::Generics).is_some_and(|g| token(g, own).is_some());
    let kind = params(m).next().map(|p| {
        let stated = child(p, N::Type).map(src);
        let ty = stated.unwrap_or_else(|| src(p));
        let (ty, reference) = target(ty).map_or((ty, "value"), |(t, mutable)| (t, if mutable { "mut" } else { "ref" }));
        let boxed = ["Box<", "Rc<", "Arc<"]
            .iter()
            .find_map(|b| ty.strip_prefix(b)?.strip_suffix('>'));
        let inner = boxed.filter(|_| reference == "value").unwrap_or(ty);
        let same = inner == "Self" || inner == own && !shadowed || stated.is_none() && inner.ends_with("self");
        if same { reference } else { "no" }
    });
    let given = child(m, N::Type).map_or("()", src);
    let explicit = key == "next" && child(m, N::Generics).is_some_and(|g| src(g).contains('\''));
    if params(m).count() == count
        && kind.is_none_or(|k| k == takes || (takes, k, copy) == ("ref", "value", Some(true)))
        && (given == result || result.is_empty() || result == "&" && given.starts_with('&'))
        && !["const", "async", "unsafe", "extern"].iter().any(|w| word(m, w))
        && !explicit
        && (key != "from_iter" || m.edition() >= Edition::E2021)
    {
        out.add(
            "clippy::should_implement_trait",
            format!("method `{key}` can be confused for the standard trait method `std::{owner}::{key}`"),
            declared(m),
        );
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
    // The pinned rule reads each type in the result, as in `Result<Self, Error>`.
    if let (Some(ty), Some(key), Some(result)) = (owner, name(m), child(m, N::Type))
        && let Some(ty) = ty.split('<').next().map(str::trim)
        && (ty.to_lowercase() == key || ty.to_lowercase() == key.replace('_', ""))
        && !src(result).starts_with("impl")
        && (token(result, "Self").is_some() || token(result, ty).is_some())
        && !params(m)
            .next()
            .is_some_and(|p| p.tokens().any(|(_, r)| slice(p, r) == "self"))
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
    if src(m).contains("default()") {
        for f in m.descendants().filter(|n| function(*n)) {
            if let Some(typed) = exports.typed(f) {
                super::defaults::check(f, &typed, exports, out);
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
