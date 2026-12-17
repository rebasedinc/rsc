use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, reason: bool) {
    let functions = || root.descendants().filter(|n| n.kind() == N::Item && word(*n, "fn"));
    for f in functions() {
        for p in params(f).filter_map(first) {
            if let Some(key) = src(p).strip_prefix('_')
                && let Some(other) = params(f).filter_map(first).find(|q| src(*q) == key)
            {
                out.add("clippy::duplicate_underscore_argument",format!("`{key}` already exists, having another argument having almost the same name makes code comprehension and documentation more difficult"),other.range());
            }
        }
    }
    // A trait fixes the signature of each method in its implementation.
    let impls: Vec<_> = root
        .descendants()
        .filter(|n| n.kind() == N::Item && word(*n, "impl"))
        .map(|n| (n.range(), word(n, "for")))
        .collect();
    let hidden = hidden(root);
    for f in functions() {
        let (Some(id), Some(body)) = (ident(f), child(f, N::Block)) else {
            continue;
        };
        let start = declared(f).start;
        let span = start..start + slice(f, start..body.range().start).trim_end().len();
        let owner = impls
            .iter()
            .find(|(r, _)| r.start < start && f.range().end < r.end)
            .map(|(_, fixed)| *fixed);
        let count = params(f).count();
        if count > 7 && owner != Some(true) {
            out.add(
                "clippy::too_many_arguments",
                format!("this function has too many arguments ({count}/7)"),
                span.clone(),
            );
        }
        let lines = src(body)
            .lines()
            .skip(1)
            .filter(|line| !matches!(line.trim(), "" | "}") && !line.trim().starts_with("//"))
            .count();
        if lines > 100 {
            out.add(
                "clippy::too_many_lines",
                format!("this function has too many lines ({lines}/100)"),
                span.clone(),
            );
        }
        let result = child(f, N::Type).map_or("()", src);
        // An alias such as `io::Result` names the same type.
        let fallible = result
            .split('<')
            .next()
            .is_some_and(|path| path == "Result" || path.ends_with("::Result"));
        let must_use = f
            .child_nodes()
            .find(|a| a.kind() == N::Attribute && src(*a).starts_with("#[must_use"));
        if let Some(a) = must_use.filter(|a| src(*a) == "#[must_use]") {
            // Another attribute or documentation can follow. Remove only this attribute and its line break.
            let rest = slice(f, a.range().end..f.range().end);
            let cut = a.range().start..a.range().end + rest.len() - rest.trim_start().len();
            if result == "()" {
                out.add(
                    "clippy::must_use_unit",
                    "this unit-returning function has a `#[must_use]` attribute",
                    span,
                )
                .edit(cut, MACHINE, "");
            } else if fallible {
                out.add("clippy::double_must_use", "this function has a `#[must_use]` attribute with no message, but returns a type already considered as `#[must_use]`",span).edit(cut,MACHINE,"");
            } else {
                out.add(
                    "clippy::must_use_without_reason",
                    "`#[must_use]` attribute without a reason",
                    a.range(),
                );
            }
        } else if must_use.is_none()
            && open(f, &hidden).is_some()
            && result != "()"
            && !fallible
            && !params(f).any(|p| src(p).contains("&mut "))
        {
            let kind = if owner.is_some() { "method" } else { "function" };
            let hit = out.add(
                "clippy::must_use_candidate",
                format!("this {kind} could have a `#[must_use]` attribute"),
                id.clone(),
            );
            if !reason {
                hit.edit(start..start, MACHINE, "#[must_use]\n");
            }
        }
        if result.starts_with("Result<")
            && let Some(t) = child(f, N::Type)
            && let Some((_, size)) = result.rsplit_once("[u8;")
            && size
                .strip_suffix("]>")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .is_some_and(|s| s > 128)
        {
            out.add(
                "clippy::result_large_err",
                "the `Err`-variant returned from this function is very large",
                t.range(),
            );
        }
        for p in params(f) {
            let Some(t) = child(p, N::Type) else { continue };
            // Clippy reads the visibility of the function alone for this rule.
            if src(t).starts_with("impl ") && exported(f).is_some() {
                out.add(
                    "clippy::impl_trait_in_params",
                    "`impl Trait` used as a function parameter",
                    t.range(),
                );
            }
            if src(t).starts_with('*')
                && open(f, &hidden).is_some()
                && !word(f, "unsafe")
                && let Some(key) = first(p)
            {
                for deref in body
                    .descendants()
                    .filter(|n| n.kind() == N::Prefix && src(*n).starts_with('*'))
                {
                    if let Some(v) = arg(deref)
                        && v.text() == key.text()
                    {
                        out.add(
                            "clippy::not_unsafe_ptr_arg_deref",
                            "this public function might dereference a raw pointer but is not marked `unsafe`",
                            v.range(),
                        );
                    }
                }
            }
        }
        if let Some(owner) = items(root).find(|i| word(*i, "impl") && items(*i).any(|m| m.range() == f.range())) {
            implementation(root, owner, f, slice(f, id), body, out);
        }
    }
}

fn implementation(root: Node<'_>, owner: Node<'_>, f: Node<'_>, key: &str, body: Node<'_>, out: &mut Output) {
    let Some(t) = child(owner, N::Type).map(src) else {
        return;
    };
    if word(owner, "for") {
        if let Some(tr) = items(root).find(|n| word(*n, "trait") && name(*n) == Some(t))
            && let Some(decl) = items(tr).find(|m| name(*m) == Some(key))
        {
            for (p, q) in params(f).zip(params(decl)) {
                if let (Some(a), Some(b)) = (first(p), first(q))
                    && a.text() != b.text()
                {
                    out.add(
                        "clippy::renamed_function_params",
                        "renamed function parameter of trait impl",
                        a.range(),
                    )
                    .replace(UNSPECIFIED, src(b).to_owned());
                }
            }
        }
    } else if let Some(expr) = inner(body)
        && let Some(field) = src(expr).strip_prefix("self.")
        && field != key
        && items(root)
            .any(|n| name(n) == Some(t) && n.child_nodes().any(|v| v.kind() == N::Field && name(v) == Some(key)))
    {
        out.add(
            "clippy::misnamed_getters",
            "getter function appears to return the wrong field",
            f.range(),
        )
        .edit(expr.range(), REVIEW, format!("self.{key}"));
    }
}
