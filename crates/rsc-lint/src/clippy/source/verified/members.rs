use rsc_resolve::Named;
use rsc_syntax::Edition;

use super::{defaults::words, *};

pub(super) const ROWS: &[Row] = &[
    Row(
        &["clippy::missing_docs_in_private_items"],
        Check::Node(
            &[
                Form::Fn,
                Form::Const,
                Form::Static,
                Form::Struct,
                Form::Enum,
                Form::Union,
                Form::Trait,
                Form::Mod,
                Form::Alias,
                Form::MacroRules,
                Form::Field,
            ],
            docs,
        ),
    ),
    Row(&["clippy::manual_non_exhaustive"], Check::Node(&[Form::Struct], closed)),
    Row(
        &["clippy::manual_non_exhaustive"],
        Check::Node(&[Form::Enum], hidden_variant),
    ),
    Row(&["clippy::new_ret_no_self"], Check::Node(&[Form::Fn], constructor)),
    Row(&["clippy::should_implement_trait"], Check::Node(&[Form::Fn], confused)),
    Row(&["clippy::wrong_self_convention"], Check::Node(&[Form::Fn], convention)),
    Row(
        &[
            "clippy::missing_inline_in_public_items",
            "clippy::return_self_not_must_use",
        ],
        Check::Node(&[Form::Fn], exported_function),
    ),
    Row(
        &["clippy::self_named_constructors", "clippy::unused_self"],
        Check::Node(&[Form::Fn], method_item),
    ),
    Row(
        &["clippy::missing_fields_in_debug", "clippy::same_name_method"],
        Check::Node(&[Form::Impl], implementation),
    ),
    Row(
        &["clippy::field_reassign_with_default"],
        Check::Body(&[Form::Statement], super::defaults::check),
    ),
    Row(
        &["clippy::needless_update", "clippy::unnecessary_struct_initialization"],
        Check::Node(&[Form::Aggregate], updated),
    ),
    Row(
        &["clippy::used_underscore_items"],
        Check::Node(&[Form::Path], |cx, n, out| {
            // The rule reads free functions and inherent methods, and no method of a trait yet.
            let own = |f| {
                let holder = cx.parents(f).next();
                holder.is_none_or(|h| form(h) != Form::Trait && (form(h) != Form::Impl || inherent(h)))
            };
            if src(n).starts_with('_') && cx.outer.is_some_and(own) && items(cx.root).any(|m| name(m) == Some(src(n))) {
                out.add(
                    "clippy::used_underscore_items",
                    "used underscore-prefixed item",
                    n.range(),
                );
            }
        }),
    ),
    Row(
        &["clippy::unneeded_struct_pattern"],
        Check::Node(&[Form::Pattern], |_, n, out| {
            if src(n) == "None{}" {
                out.add(
                    "clippy::unneeded_struct_pattern",
                    "struct pattern is not needed for a unit variant",
                    n.range().end - 2..n.range().end,
                )
                .replace(MACHINE, "");
            }
        }),
    ),
];

// Whether an implementation has no trait.
fn inherent(i: Node<'_>) -> bool {
    form(i) == Form::Impl && !word(i, "for")
}

// Clippy reports an item, a field or a variant without documentation that the crate does not export.
// It omits a test function and a hidden item. The compiler reports an exported item.
fn docs<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    // The pinned rule does not read an extern block. This one does not read the items in a block yet.
    if cx.item.is_some_and(|i| form(i) == Form::ExternBlock) || cx.parents(n).any(|p| p.kind() == N::Block) {
        return;
    }
    let marked = |start: &str| {
        n.child_nodes()
            .any(|a| a.kind() == N::Attribute && src(a).starts_with(start))
    };
    let own = form(n);
    let what = match own {
        Form::Fn | Form::Const | Form::Alias if cx.item.is_some_and(|i| form(i) == Form::Trait || inherent(i)) => {
            member(n)
        }
        _ if cx.item.is_some_and(|i| form(i) == Form::Impl) => return,
        Form::Fn => "a function",
        Form::Const => "a constant",
        Form::Static => "a static",
        Form::Struct => "a struct",
        Form::Enum => "an enum",
        Form::Union => "a union",
        Form::Trait => "a trait",
        Form::Alias => "a type alias",
        Form::MacroRules => "a macro",
        // The file of a module can hold its documentation. A declaration alone does not show it.
        Form::Mod => {
            let body = src(n).split_once('{').map(|(_, body)| body.trim_start());
            if body.is_none_or(|b| ["//!", "/*!", "#![doc"].iter().any(|start| b.starts_with(start))) {
                return;
            }
            "a module"
        }
        _ if cx.parents(n).next().is_some_and(|p| form(p) == Form::Enum) => "a variant",
        _ => "a field",
    };
    // Only `#[macro_export]` exports a macro. The module facts hold no other macro.
    let private = if own == Form::MacroRules {
        !marked("#[macro_export")
    } else {
        cx.private(n)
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

// The pinned rule takes an exported struct with more than one field whose only field outside the API has the type `()`
// (http: `_priv: ()`). It reports the struct without its attributes and docs.
fn closed<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let mut closed = fields(i).filter(|f| child(*f, N::Visibility).is_none_or(|v| src(v) != "pub"));
    if let (Some(f), None) = (closed.next(), closed.next())
        && child(f, N::Type).is_some_and(|t| src(t).replace(' ', "") == "()")
        && fields(i).nth(1).is_some()
        && open(i, cx).is_some()
    {
        manual(i, out);
    }
}

fn manual(i: Node<'_>, out: &mut Output) {
    let at = declared(i);
    out.add(
        "clippy::manual_non_exhaustive",
        "this seems like a manual implementation of the non-exhaustive pattern",
        at.clone(),
    )
    .edit(at.start..at.start, REVIEW, format!("#[non_exhaustive]\n{}", indent(i)));
}

fn implementation<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let mut types = i.child_nodes().filter(|x| x.kind() == N::Type);
    let (Some(t), Some(ty)) = (types.next(), types.next()) else {
        return;
    };
    if src(t) == "std::fmt::Debug"
        && let Some(def) = items(cx.root).find(|m| name(*m) == Some(src(ty)))
    {
        for _ in fields(def).filter(|f| name(*f).is_some_and(|k| !src(i).contains(&format!("self.{k}")))) {
            out.add(
                "clippy::missing_fields_in_debug",
                "manual `Debug` impl does not include all fields",
                i.range(),
            );
        }
    }
    let same = |n: &Node<'_>| inherent(*n) && child(*n, N::Type).is_some_and(|x| src(x) == src(ty));
    for own in items(cx.root).filter(same).flat_map(items) {
        if items(i).any(|n| name(n) == name(own)) {
            out.add(
                "clippy::same_name_method",
                "method's name is the same as an existing method in a trait",
                signature(own),
            );
        }
    }
}

// Whether the type of an inherent implementation is `Copy`. A derive on a generic type gives `Copy` only for `Copy`
// parameters, which the implementation may not bound.
fn copied(cx: &Cx<'_>, i: Node<'_>) -> Option<bool> {
    let types = cx.krate.types;
    let own = types.implementor(cx.file, i.range().start)?;
    let copy = types.implements(&own, "marker::Copy");
    let generic = types
        .declaration(&own)
        .is_some_and(|(_, d)| child(d, N::Generics).is_some_and(|g| child(g, N::TypeParameter).is_some()));
    (!copy || !generic).then_some(copy)
}

// Whether the supertraits of a trait make `Self` `Copy`. A bound without facts gives no answer.
fn supertrait_copy(t: Node<'_>, file: usize, cx: &Cx<'_>, depth: usize) -> Option<bool> {
    let depth = depth.checked_sub(1)?;
    let stated = rsc_analysis::bounds(t);
    let stated = stated.iter().filter(|(ty, _)| *ty == "Self").map(|(_, bound)| *bound);
    let mut copy = false;
    for bound in t.child_nodes().filter(|n| n.kind() == N::Path).chain(stated) {
        let names = words(bound);
        copy |= match cx.krate.facts.named(file, t.range().start, &names, false)? {
            Named::Local(file, start) => supertrait_copy(cx.definition(file, start)?, file, cx, depth)?,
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
fn constructor<'a>(cx: &Cx<'a>, m: Node<'a>, out: &mut Output) {
    let Some(i) = cx.item.filter(|_| name(m) == Some("new")) else {
        return;
    };
    let own = match form(i) {
        Form::Trait => None,
        _ if inherent(i) => match cx.krate.types.implementor(cx.file, i.range().start) {
            None => return,
            own => own,
        },
        _ => return,
    };
    let holds = |p: Node<'_>| match cx.krate.facts.named(cx.file, m.range().start, &words(p), false) {
        Some(Named::Local(file, start)) => {
            matches!(&own, Some(rsc_analysis::Ty::Local(f, s, _)) if (*f, *s) == (file, start))
                || cx.definition(file, start).is_none_or(|d| word(d, "type"))
        }
        Some(Named::Glob(false)) | None => true,
        Some(_) => false,
    };
    let result = child(m, N::Type);
    let opaque = word(m, "async") || result.is_some_and(|t| token(t, "impl").is_some());
    if !(own.is_none() && opaque)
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
fn confused<'a>(cx: &Cx<'a>, m: Node<'a>, out: &mut Output) {
    let Some((owner, key, count, takes, result)) = TRAITS.iter().find(|t| Some(t.1) == name(m)).copied() else {
        return;
    };
    let Some(i) = cx
        .item
        .filter(|i| inherent(*i) && !cx.private(m) && open(m, cx).is_some())
    else {
        return;
    };
    let own = child(i, N::Type).map_or("", src);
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
        && kind.is_none_or(|k| k == takes || (takes, k) == ("ref", "value") && copied(cx, i) == Some(true))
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
// of a trait declaration and each method of an inherent impl. A method of a trait impl follows its trait. Where the source
// shows that `Self` is `Copy`, `self` by value counts as `self` by reference.
fn convention<'a>(cx: &Cx<'a>, m: Node<'a>, out: &mut Output) {
    let (Some(i), Some(key), Some(receiver)) = (cx.item, name(m), params(m).next()) else {
        return;
    };
    let trait_item = form(i) == Form::Trait;
    // The default `avoid-breaking-exported-api` keeps an exported method as it is.
    let checked = || trait_item || inherent(i) && cx.private(m);
    let copy = || {
        if trait_item {
            supertrait_copy(i, cx.file, cx, 8)
        } else {
            copied(cx, i)
        }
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
        && let Some(copy) = copy()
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
    if allowed.contains(&kind) || !checked() || by_reference && copy() != Some(false) {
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

fn exported_function<'a>(cx: &Cx<'a>, m: Node<'a>, out: &mut Output) {
    // The crate exports a method of a trait implementation when it exports the trait and the type. Clippy reports an
    // exported method of a trait with a body.
    let (exported, own) = match cx.item.map(|i| (form(i), i)) {
        Some((Form::Trait, _)) => (child(m, N::Block).is_some() && cx.public(m), false),
        Some((Form::Impl, i)) if word(i, "for") => (cx.public(m), false),
        // The pinned rules do not read an extern block.
        Some((Form::ExternBlock, _)) => return,
        _ => (open(m, cx).is_some(), true),
    };
    if !exported {
        return;
    }
    let consumes = params(m)
        .next()
        .is_some_and(|p| p.tokens().any(|(_, r)| slice(p, r) == "self"));
    if own && consumes && child(m, N::Type).is_some_and(|t| src(t) == "Self") && !src(m).contains("#[must_use") {
        out.add(
            "clippy::return_self_not_must_use",
            "missing `#[must_use]` attribute on a method returning `Self`",
            declared(m),
        );
    }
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

fn method_item<'a>(cx: &Cx<'a>, m: Node<'a>, out: &mut Output) {
    let Some(i) = cx.item.filter(|i| inherent(*i)) else {
        return;
    };
    // The pinned rule reads each type in the result, as in `Result<Self, Error>`.
    if let (Some(ty), Some(key), Some(result)) = (child(i, N::Type), name(m), child(m, N::Type))
        && let Some(ty) = src(ty).split('<').next().map(str::trim)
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
        && let Some(p) = params(m).find(|p| src(*p) == "&self")
        && single_use(m, "self").is_some()
    {
        out.add("clippy::unused_self", "unused `self` argument", p.range());
    }
}

fn updated<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((key, tail)) = src(n).split_once('{')
        && let Some((before, base)) = tail.trim_end_matches('}').split_once("..")
        && let Some(def) = items(cx.root).find(|d| name(*d) == Some(key))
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
}

// The pinned rule takes an exported enum without `#[non_exhaustive]`, with more than one variant and exactly one unit
// variant with `#[doc(hidden)]` that the crate never builds (criterion, git2). The file stands in for the crate.
fn hidden_variant<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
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
    let patterns: Vec<usize> = nodes(cx.root, N::Pattern)
        .flat_map(|p| p.child_nodes())
        .filter(|p| p.kind() == N::Path)
        .map(|p| p.range().start)
        .collect();
    // A bare name after `use E::*` builds the variant too (tungstenite). A derived `Deserialize`, or `Clone` without
    // `Copy`, builds each variant (cargo_metadata).
    let built = nodes(cx.root, N::Path).any(|p| {
        !patterns.contains(&p.range().start)
            && src(p).rsplit_once("::").map_or_else(
                || src(p) == variant,
                |(owner, last)| last == variant && (owner == key || owner == "Self"),
            )
    }) || has_derive(i, "Deserialize").is_some()
        || (has_derive(i, "Clone").is_some() && has_derive(i, "Copy").is_none());
    if open(i, cx).is_some()
        && variants.len() > 1
        && !i
            .child_nodes()
            .any(|a| a.kind() == N::Attribute && src(a) == "#[non_exhaustive]")
        && !built
    {
        manual(i, out);
    }
}
