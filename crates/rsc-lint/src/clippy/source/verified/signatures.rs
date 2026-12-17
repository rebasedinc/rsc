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
        .map(|n| (n.range(), word(n, "for"), n))
        .collect();
    let hidden = hidden(root);
    for f in functions() {
        let (Some(id), Some(body)) = (ident(f), child(f, N::Block)) else {
            continue;
        };
        let start = declared(f).start;
        let span = start..start + slice(f, start..body.range().start).trim_end().len();
        let holder = impls.iter().find(|(r, ..)| r.start < start && f.range().end < r.end);
        let owner = holder.map(|(_, fixed, _)| *fixed);
        let count = params(f).count();
        if count > 7 && owner != Some(true) {
            out.add(
                "clippy::too_many_arguments",
                format!("this function has too many arguments ({count}/7)"),
                span.clone(),
            );
        }
        // Clippy counts each line of the body that has code outside a comment.
        let inner = src(body)
            .strip_prefix('{')
            .and_then(|s| s.strip_suffix('}'))
            .unwrap_or_default();
        let mut comment = false;
        let lines = inner
            .trim()
            .lines()
            .filter(|line| {
                let (mut rest, mut code) = (line.trim_start(), false);
                while !rest.is_empty() {
                    let skip = if comment {
                        let Some(end) = rest.find("*/") else { break };
                        comment = false;
                        end
                    } else {
                        let (block, single) = (rest.find("/*"), rest.find("//"));
                        code |= block != Some(0) && single != Some(0);
                        let Some(start) = block.filter(|b| single.is_none_or(|s| *b < s)) else {
                            break;
                        };
                        comment = true;
                        start
                    };
                    rest = rest.get(skip + 2..).unwrap_or_default().trim_start();
                }
                code
            })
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
            && !params(f).any(|p| changing(root, f, holder.map(|(.., i)| *i), p))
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
                // Clippy leaves a parameter that the implementation marks as unused.
                if let (Some(a), Some(b)) = (first(p), first(q))
                    && a.text() != b.text()
                    && !a.text().starts_with(b"_")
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
    } else {
        getter(root, t, f, key, body, out);
    }
}

// The value of a block with one expression and no statement.
fn result(block: Node<'_>) -> Option<Node<'_>> {
    one(block).filter(|s| !s.text().ends_with(b";")).and_then(one)
}

// A getter has only a receiver and returns one field of its type. Clippy compares the types of both fields.
fn getter(root: Node<'_>, owner: &str, f: Node<'_>, key: &str, body: Node<'_>, out: &mut Output) {
    let mut receivers = params(f).map(src);
    let (Some(receiver), None, Some(mut value)) = (receivers.next(), receivers.next(), result(body)) else {
        return;
    };
    // `a_mut` and `a_unchecked` name the field `a`.
    let exclusive = receiver.starts_with('&') && receiver.contains("mut ");
    let Some(field) =
        (if exclusive { key.strip_suffix("_mut") } else { Some(key) }).filter(|_| receiver.ends_with("self"))
    else {
        return;
    };
    let field = field
        .strip_suffix("_unchecked")
        .filter(|_| word(f, "unsafe"))
        .unwrap_or(field);
    if word(value, "unsafe")
        && let Some(nested) = child(value, N::Block).and_then(result)
    {
        value = nested;
    }
    let text = src(value);
    let access = text
        .strip_prefix("&mut ")
        .or_else(|| text.strip_prefix('&'))
        .unwrap_or(text);
    let Some(used) = access
        .strip_prefix("self.")
        .filter(|used| *used != field && used.chars().all(|c| c.is_alphanumeric() || c == '_'))
    else {
        return;
    };
    let owner = owner.split('<').next().unwrap_or(owner);
    let kind = |key: &str| {
        let definition = items(root).find(|n| name(*n) == Some(owner))?;
        fields(definition)
            .find(|v| name(*v) == Some(key))
            .map(|v| child(v, N::Type).map(src))
    };
    if let (Some(wanted), Some(given)) = (kind(field), kind(used))
        && wanted == given
    {
        out.add(
            "clippy::misnamed_getters",
            "getter function appears to return the wrong field",
            declared(f),
        )
        .edit(
            value.range(),
            REVIEW,
            format!("{}{field}", text.strip_suffix(used).unwrap_or(text)),
        );
    }
}

// Whether Clippy takes the parameter `p` as one that the function can change. It then gives no finding.
// The file shows a type parameter, `impl Trait`, a trait object and a function pointer, also behind `&` and in an
// array. `self` has such a type when a field of its struct has the type of a type parameter.
// Each other type needs the type facts of the host: a field can hold a cell.
fn changing(root: Node<'_>, f: Node<'_>, holder: Option<Node<'_>>, p: Node<'_>) -> bool {
    let generic = |owner: Option<Node<'_>>, key: &str| {
        owner
            .and_then(|o| child(o, N::Generics))
            .is_some_and(|g| nodes(g, N::TypeParameter).any(|t| src(t) == key))
    };
    let Some(t) = child(p, N::Type) else {
        // The receiver has the type of the implementation.
        let Some(key) = holder
            .and_then(|i| i.child_nodes().filter(|t| t.kind() == N::Type).last())
            .and_then(|t| src(t).split('<').next())
        else {
            return false;
        };
        let mut found = nodes(root, N::Item).filter(|d| word(*d, "struct") && name(*d) == Some(key));
        let def = found.next().filter(|_| found.next().is_none());
        return def.is_some_and(|d| fields(d).any(|x| child(x, N::Type).is_some_and(|t| generic(Some(d), src(t)))));
    };
    // Clippy does not read a parameter without a name.
    if child(p, N::Pattern).is_some_and(|k| src(k) == "_") {
        return false;
    }
    let written = src(t);
    let text = target(written).map_or(written, |(inner, _)| inner);
    let text = text
        .strip_prefix('[')
        .map_or(text, |inner| inner.split([';', ']']).next().unwrap_or_default().trim());
    let head = text.split("::").next().unwrap_or_default();
    ["impl ", "dyn ", "fn("].iter().any(|start| text.starts_with(start))
        || generic(Some(f), head)
        || generic(holder, head)
}
