use super::*;

pub(super) const ROWS: &[Row] = &[
    Row("derive_partial_eq_without_eq", Check::Node(&[Form::Struct], equality)),
    Row("default_trait_access", Check::Node(&[Form::Statement], defaulted)),
    Row(
        "error_impl_error expl_impl_clone_on_copy fallible_impl_from from_over_into infallible_try_from \
         missing_trait_methods partialeq_ne_impl to_string_trait_impl try_from_instead_of_from_str",
        Check::Node(&[Form::Impl], check),
    ),
];

fn equality<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    if cx.item.is_none()
        && let Some(r) = has_derive(i, "PartialEq")
        && has_derive(i, "Eq").is_none()
        && fields(i).all(|f| !src(f).contains("f32") && !src(f).contains("f64"))
    {
        out.add(
            "clippy::derive_partial_eq_without_eq",
            "you are deriving `PartialEq` and can implement `Eq`",
            r,
        )
        .replace(MACHINE, "PartialEq, Eq");
    }
}

fn defaulted<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((_, v)) = binding(n)
        && first(v).is_some_and(|p| src(p) == "Default::default")
        && v.child_nodes().count() == 1
        && let Some(t) = child(n, N::Type)
    {
        let key = src(t);
        out.add(
            "clippy::default_trait_access",
            format!("calling `{key}::default()` is more clear than this expression"),
            v.range(),
        )
        .replace(UNSPECIFIED, format!("{key}::default()"));
    }
}

/// The pinned `try_from_instead_of_from_str` reads an implementation of `TryFrom<&str>` with one type and one function
/// for a type without `FromStr`. A named lifetime of `&str` must not appear in the error type, the self type or a
/// bound. The edit writes the `FromStr` implementation. Before, the native rule read only a struct of the file and the
/// exact text `TryFrom<&str>`, and it reported types with `FromStr` (corpus run 74: http, ipnetwork, 12 findings).
fn try_from_str(root: Node<'_>, i: Node<'_>, tr: &str, key: &str, out: &mut Output) {
    let Some(arg) = tr
        .rsplit_once("TryFrom<")
        .filter(|(path, _)| path.is_empty() || path.ends_with("::"))
        .and_then(|(_, arg)| arg.strip_suffix('>')?.trim().strip_prefix('&'))
    else {
        return;
    };
    let (lifetime, target) = match arg.trim_start().strip_prefix('\'') {
        Some(rest) => rest.split_once(char::is_whitespace).unwrap_or(("", rest)),
        None => ("", arg),
    };
    let members: Vec<_> = items(i).collect();
    let (Some(ty), Some(f)) = (
        members.iter().find(|m| word(**m, "type")),
        members.iter().find(|m| function(**m)),
    ) else {
        return;
    };
    let inputs: Vec<_> = params(*f).collect();
    let (Some(err), Some(body), [param]) = (child(*ty, N::Type), child(*f, N::Block), inputs.as_slice()) else {
        return;
    };
    let Some(arg) = child(*param, N::Pattern) else { return };
    // A lifetime `'a` counts in `'a`, `'a>` or `'a,`, but not in `'ab`.
    let uses = |text: &str| {
        text.match_indices(&format!("'{lifetime}")).any(|(at, m)| {
            !text
                .get(at + m.len()..)
                .unwrap_or_default()
                .starts_with(|c: char| c.is_alphanumeric() || c == '_')
        })
    };
    let generics = child(i, N::Generics).map_or("", src);
    let bound = generics.contains(&format!("'{lifetime}:")) || generics.contains(&format!(": '{lifetime}"));
    let named = !matches!(lifetime, "" | "_" | "static");
    let from_str = items(root).any(|m| {
        let mut types = m.child_nodes().filter(|n| n.kind() == N::Type);
        word(m, "impl")
            && types
                .next()
                .is_some_and(|t| src(t).rsplit("::").next() == Some("FromStr"))
            && types.next().is_some_and(|t| src(t) == key)
    });
    if target.trim() != "str"
        || members.len() != 2
        || from_str
        || named && (uses(src(err)) || uses(key) || bound || child(i, N::Where).is_some_and(|w| uses(src(w))))
    {
        return;
    }
    let span = declared(i);
    out.add(
        "clippy::try_from_instead_of_from_str",
        "`TryFrom<str>` could be `FromStr`",
        span,
    )
    .replace(
        UNSPECIFIED,
        format!(
            "impl{generics} core::str::FromStr for {key} {{\n    type Err = {};\n\n    fn from_str({}: &str) -> Result<Self, Self::Err> {}\n}}",
            src(err),
            src(arg),
            src(body)
        ),
    );
}
fn check<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let root = cx.root;
    let mut types = i.child_nodes().filter(|n| n.kind() == N::Type);
    let Some(first) = types.next().filter(|_| cx.item.is_none()) else {
        return;
    };
    let (tr, key) = types.next().map_or_else(|| ("", src(first)), |t| (src(first), src(t)));
    try_from_str(root, i, tr, key, out);
    from_over_into(root, i, tr, out);
    let Some(def) = items(root).find(|m| name(*m) == Some(key) && word(*m, "struct")) else {
        return;
    };
    let defaults: &[&str] = match tr {
        "Ord" => &["max", "min", "clamp"],
        "PartialOrd" => &["lt", "le", "gt", "ge"],
        "Clone" => {
            if has_derive(def, "Copy").is_some() {
                out.add(
                    "clippy::expl_impl_clone_on_copy",
                    "you are implementing `Clone` explicitly on a `Copy` type",
                    i.range(),
                );
            }
            &["clone_from"]
        }
        "std::error::Error" => &["source", "description", "cause"],
        _ => &[],
    };
    let missing = |key: &str| !items(i).any(|m| name(m) == Some(key));
    for method in defaults.iter().filter(|s| missing(s)) {
        out.add(
            "clippy::missing_trait_methods",
            format!("missing trait method provided by default: `{method}`"),
            signature(i),
        );
    }
    if let Some(t) = items(root).find(|t| name(*t) == Some(tr) && word(*t, "trait")) {
        for m in items(t).filter(|m| child(*m, N::Block).is_some()) {
            if let Some(k) = name(m)
                && missing(k)
            {
                out.add(
                    "clippy::missing_trait_methods",
                    format!("missing trait method provided by default: `{k}`"),
                    signature(i),
                );
            }
        }
    }
    match tr {
        "std::error::Error" if key == "Error" && child(def, N::Visibility).is_some() => {
            if let Some(r) = ident(def) {
                out.add(
                    "clippy::error_impl_error",
                    "exported type named `Error` that implements `Error`",
                    r,
                );
            }
        }
        "ToString" => {
            out.add(
                "clippy::to_string_trait_impl",
                "direct implementation of `ToString`",
                i.range(),
            );
        }
        t if t.starts_with("From<") => {
            if nodes(i, N::Postfix).any(|n| method(n, "unwrap").is_some()) {
                out.add(
                    "clippy::fallible_impl_from",
                    "consider implementing `TryFrom` instead",
                    i.range(),
                );
            }
        }
        t if t.starts_with("TryFrom<") && sub(i, "std::convert::Infallible").is_some() => {
            out.add(
                "clippy::infallible_try_from",
                "infallible TryFrom impl; consider implementing From instead",
                signature(i),
            );
        }
        _ => {}
    }
    if tr == "PartialEq"
        && let Some(m) = items(i).find(|m| function(*m) && name(*m) == Some("ne"))
    {
        out.add(
            "clippy::partialeq_ne_impl",
            "re-implementing `PartialEq::ne` is unnecessary",
            signature(m),
        );
    }
}

// The pinned `from_over_into`: `impl Into<T> for U` of the standard trait with one item and a target that is not
// `impl Trait`, for any self type (ahash, alloc-stdlib).
fn from_over_into(root: Node<'_>, i: Node<'_>, tr: &str, out: &mut Output) {
    if let Some(target) = ["Into<", "std::convert::Into<", "core::convert::Into<"]
        .iter()
        .find_map(|p| tr.strip_prefix(p))
        && !target.starts_with("impl ")
        && items(i).count() == 1
        && !items(root).any(|t| name(t) == Some("Into") && word(t, "trait"))
    {
        let hit = out.add(
            "clippy::from_over_into",
            "an implementation of `From` is preferred since it gives you `Into<_>` for free where the reverse isn't true",
            signature(i),
        );
        if let Some(parts) = converted(i) {
            hit.parts(MACHINE, parts);
        }
    }
}

// The edit of an `impl Into<T> for U` to `impl From<U> for T`. A `Self` in the target, a `Self` for a type that is no
// path and a second `val` in the body allow none.
fn converted(i: Node<'_>) -> Option<Vec<(Span, String)>> {
    let mut types = i.child_nodes().filter(|n| n.kind() == N::Type);
    let (path, own) = (child(types.next()?, N::Path)?, types.next()?);
    let into = path.child_nodes().filter(|n| n.kind() == N::Generics).last()?;
    let target = child(into, N::Type)?;
    let f = items(i).next().filter(|f| function(*f))?;
    let mut inputs = params(f);
    let (receiver, body) = (inputs.next().filter(|_| inputs.next().is_none())?, child(f, N::Block)?);
    let names = |n: Node<'_>| tokens(n).any(|(t, _)| t == "Self");
    if names(target) || names(body) && child(own, N::Path).is_none() || tokens(body).any(|(t, _)| t == "val") {
        return None;
    }
    let trait_name = tokens(path).filter(|(t, _)| *t == "Into").last()?.1;
    let start = tokens(receiver).find(|(t, _)| *t == "self")?.1.start;
    let mut parts = vec![
        (trait_name, "From".to_owned()),
        (target.range(), src(own).to_owned()),
        (own.range(), src(target).to_owned()),
        (ident(f)?, "from".to_owned()),
        (start..receiver.range().end, format!("val: {}", src(own))),
    ];
    parts.extend(child(f, N::Type).map(|t| (t.range(), "Self".to_owned())));
    parts.extend(tokens(body).filter_map(|(t, r)| match t {
        "self" => Some((r, "val".to_owned())),
        "Self" => Some((r, src(own).to_owned())),
        _ => None,
    }));
    Some(parts)
}
