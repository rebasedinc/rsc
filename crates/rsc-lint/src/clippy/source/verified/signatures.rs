use super::*;
use std::collections::BTreeMap;

// `wanted` tells which of the two optional rules for a missing `#[must_use]` or a missing reason are on.
pub(super) fn run<'a>(
    root: Node<'a>,
    out: &mut Output,
    wanted: [bool; 2],
    exports: Exports<'a>,
    config: &ClippyConfig,
) {
    let arguments = config.integer("too-many-arguments-threshold").unwrap_or(7);
    let max_lines = config.integer("too-many-lines-threshold").unwrap_or(100);
    let large = config.integer("large-error-threshold").unwrap_or(128);
    let ignored = config.strings("large-error-ignored");
    // Without the target, a pointer has the smallest size that Rust supports.
    let Krate { facts, types, .. } = exports.krate;
    let pointer = facts.pointer().unwrap_or(2);
    let functions = || root.descendants().filter(|n| n.kind() == N::Item && word(*n, "fn"));
    for f in functions() {
        for p in params(f).filter_map(first) {
            if let Some(key) = src(p).strip_prefix('_')
                // The pinned rule reads the parameters in order: `x` must stand before `_x` (siphasher).
                && let Some(other) = params(f)
                    .filter_map(first)
                    .take_while(|q| q.range() != p.range())
                    .find(|q| src(*q) == key)
            {
                out.add(
                    "clippy::duplicate_underscore_argument",
                    format!(
                        "`{key}` already exists, having another argument having almost the same name makes code comprehension and documentation more difficult"
                    ),
                    other.range(),
                );
            }
        }
    }
    // The item whose body holds a function. A function in the body of another function has none.
    let holders: BTreeMap<usize, Node<'_>> = nodes(root, N::Item)
        .flat_map(|holder| items(holder).map(move |i| (i.range().start, holder)))
        .collect();
    for f in functions() {
        let holder = holders.get(&f.range().start).copied();
        let (Some(id), Some(body)) = (ident(f), child(f, N::Block)) else {
            must_use::check(f, holder, exports, wanted, out);
            continue;
        };
        let start = declared(f).start;
        let span = start..start + slice(f, start..body.range().start).trim_end().len();
        // A trait fixes the signature of each method in its implementation.
        let fixed = holder.is_some_and(|h| word(h, "impl") && word(h, "for"));
        let count = params(f).count();
        // The pinned rule skips another ABI, such as `extern "C" fn`.
        if u64::try_from(count).is_ok_and(|count| count > arguments) && !fixed && !word(f, "extern") {
            out.add(
                "clippy::too_many_arguments",
                format!("this function has too many arguments ({count}/{arguments})"),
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
        if u64::try_from(lines).is_ok_and(|lines| lines > max_lines) {
            out.add(
                "clippy::too_many_lines",
                format!("this function has too many lines ({lines}/{max_lines})"),
                span,
            );
        }
        must_use::check(f, holder, exports, wanted, out);
        // The pinned rule reads the layout of the error type. A lower bound of the size decides here, so a type that
        // the crate does not state stays silent. A type of the `large-error-ignored` list stays silent too.
        if !fixed
            && ignored.is_empty()
            && let Some(t) = child(f, N::Type)
            && let Some(rsc_analysis::Ty::Std("Result", args)) = exports.typed(f).map(|d| d.result())
            && let Some(error) = args.get(1)
            && types
                .largest_variant(error, pointer)
                .unwrap_or_else(|| types.size(error, pointer).bytes)
                >= large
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
                && open(f, exports).is_some()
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
