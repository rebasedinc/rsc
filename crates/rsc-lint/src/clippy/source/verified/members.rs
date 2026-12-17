use super::*;

fn docs(out: &mut Output, n: Node<'_>, what: &str) {
    // Clippy omits a test function and a hidden item.
    if child(n, N::Visibility).is_none()
        && !n
            .child_nodes()
            .any(|a| a.kind() == N::Attribute && matches!(src(a), "#[test]" | "#[doc(hidden)]"))
        && !src(n).starts_with("///")
        && let Some(r) = ident(n)
    {
        out.add(
            "clippy::missing_docs_in_private_items",
            format!("missing documentation for {what}"),
            r,
        );
    }
}
pub(super) fn run(root: Node<'_>, out: &mut Output) {
    let mut late = Output::default();
    let hidden = hidden(root);
    for i in items(root) {
        if word(i, "struct") {
            docs(out, i, "a struct");
            if child(i, N::Visibility).is_some()
                && fields(i).any(|f| child(f, N::Visibility).is_some())
                && let Some(f) = fields(i).find(|f| child(*f, N::Visibility).is_none() && src(*f).ends_with(":()"))
            {
                out.add(
                    "clippy::manual_non_exhaustive",
                    "this seems like a manual implementation of the non-exhaustive pattern",
                    i.range(),
                )
                .also(f.range());
            }
            for f in fields(i) {
                docs(out, f, "a field");
            }
        } else if word(i, "trait") {
            docs(out, i, "a trait");
            for m in items(i) {
                docs(out, m, "a method");
            }
        } else if word(i, "impl") {
            let Some(t) = child(i, N::Type) else { continue };
            if !word(i, "for") {
                for m in items(i).filter(|m| function(*m)) {
                    method_item(root, m, Some(src(t)), &hidden, out);
                }
            } else if let Some(ty) = i.child_nodes().filter(|x| x.kind() == N::Type).nth(1) {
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
        } else if function(i) {
            method_item(root, i, None, &hidden, out);
        }
    }
    out.0.extend(late.0);
}
fn method_item(root: Node<'_>, m: Node<'_>, owner: Option<&str>, hidden: &[Span], out: &mut Output) {
    let receiver = params(m).find(|p| src(*p) == "&self");
    docs(
        out,
        m,
        match (owner, receiver) {
            (None, _) => "a function",
            (_, Some(_)) => "a method",
            _ => "an associated function",
        },
    );
    let returns = child(m, N::Type).is_some_and(|t| src(t) == "Self");
    if open(m, hidden).is_some() {
        if !src(m).contains("#[inline") {
            out.add(
                "clippy::missing_inline_in_public_items",
                "missing `#[inline]` on a publicly callable function",
                declared(m),
            );
        }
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
            if let Some((pat, v)) = binding(pair[0])
                && src(v).ends_with("::default()")
                && let Some(k) = src(pat).strip_prefix("mut ")
                && src(pair[1]).starts_with(&format!("{k}."))
                && one(pair[1]).and_then(|n| op(n, "=")).is_some()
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
