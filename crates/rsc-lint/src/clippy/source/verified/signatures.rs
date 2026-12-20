use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, reason: bool, exports: Exports<'_>, config: &ClippyConfig) {
    let arguments = config.integer("too-many-arguments-threshold").unwrap_or(7);
    let max_lines = config.integer("too-many-lines-threshold").unwrap_or(100);
    let large = config.integer("large-error-threshold").unwrap_or(128);
    let ignored = config.strings("large-error-ignored");
    // Without the target, a pointer has the smallest size that Rust supports.
    let pointer = exports.facts.pointer().unwrap_or(2);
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
    for f in functions() {
        let (Some(id), Some(body)) = (ident(f), child(f, N::Block)) else {
            continue;
        };
        let start = declared(f).start;
        let span = start..start + slice(f, start..body.range().start).trim_end().len();
        let holder = impls.iter().find(|(r, ..)| r.start < start && f.range().end < r.end);
        let owner = holder.map(|(_, fixed, _)| *fixed);
        let count = params(f).count();
        // The pinned rule skips another ABI, such as `extern "C" fn`.
        if u64::try_from(count).is_ok_and(|count| count > arguments) && owner != Some(true) && !word(f, "extern") {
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
                span.clone(),
            );
        }
        let result = child(f, N::Type).map_or("()", src);
        // An alias such as `io::Result` names the same type. An associated type such as `Self::Result` can be any
        // type (iri-string).
        let fallible = result
            .split('<')
            .next()
            .is_some_and(|path| path == "Result" || (path.ends_with("::Result") && !path.starts_with("Self::")));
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
            && open(f, exports).is_some()
            && result != "()"
            && !fallible
            && !marked(root, holder.map(|(.., i)| *i), result)
            && !params(f).any(|p| src(p).contains("&mut "))
            && !params(f).any(|p| changing(root, holder.map(|(.., i)| *i), p))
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
        // The pinned rule reads the layout of the error type. A lower bound of the size decides here, so a type that
        // the crate does not state stays silent. A type of the `large-error-ignored` list stays silent too.
        if owner != Some(true)
            && ignored.is_empty()
            && let (Some(t), Some(types)) = (child(f, N::Type), exports.types)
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

// Whether Clippy takes the parameter `p` as one that the function can change. It then gives no finding.
// The file shows a type parameter, `impl Trait`, a trait object and a function pointer, also behind `&` and in an
// array. `self` has such a type when a field of its struct has the type of a type parameter.
// Each other type needs the type facts of the host: a field can hold a cell.
// Whether the result type can already be `#[must_use]`: a local declaration with the attribute, `Self` of such a
// declaration, or an alias whose name ends in `Result`, such as `SpannedResult<T>`. Clippy then has no candidate.
fn marked(root: Node<'_>, holder: Option<Node<'_>>, result: &str) -> bool {
    fn base(t: &str) -> &str {
        let path = target(t)
            .map_or(t, |(rest, _)| rest)
            .split('<')
            .next()
            .unwrap_or_default();
        path.rsplit("::").next().unwrap_or_default()
    }
    let mut key = base(result);
    if key == "Self"
        && let Some(t) = holder.and_then(|i| i.child_nodes().filter(|t| t.kind() == N::Type).last())
    {
        key = base(src(t));
    }
    key.ends_with("Result")
        || nodes(root, N::Item).any(|d| {
            (word(d, "struct") || word(d, "enum"))
                && name(d) == Some(key)
                && d.child_nodes()
                    .any(|a| a.kind() == N::Attribute && src(a).starts_with("#[must_use"))
        })
}

// Clippy skips a function with a parameter that can change through interior mutability, a type that the compiler
// cannot prove `Freeze`. Without types, a parameter changes unless its type is frozen, and a receiver changes unless
// its struct in this file has frozen fields alone. A parameter without a name is not read.
fn changing(root: Node<'_>, holder: Option<Node<'_>>, p: Node<'_>) -> bool {
    let Some(t) = child(p, N::Type) else {
        let Some(key) = holder
            .and_then(|i| i.child_nodes().filter(|t| t.kind() == N::Type).last())
            .and_then(|t| src(t).split('<').next())
        else {
            return true;
        };
        let mut found = nodes(root, N::Item).filter(|d| word(*d, "struct") && name(*d) == Some(key));
        let def = found.next().filter(|_| found.next().is_none());
        return !def.is_some_and(|d| fields(d).all(|x| child(x, N::Type).is_some_and(|t| frozen(src(t)))));
    };
    !child(p, N::Pattern).is_some_and(|k| src(k) == "_") && !frozen(src(t))
}

/// The types that hold no interior mutability for any argument of this list. A `*const` pointer is frozen when its
/// target is, so `const` counts too. A `*mut` pointer does not.
const FROZEN: &[&str] = &[
    "Box", "Option", "String", "Vec", "bool", "char", "const", "f32", "f64", "i8", "i16", "i32", "i64", "i128",
    "isize", "str", "u8", "u16", "u32", "u64", "u128", "usize",
];

/// Each name of the written type, after its module path, is a frozen type. `PhantomData` is frozen for any argument.
fn frozen(ty: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
    let mut rest = ty;
    while let Some(after) = rest.find(part).and_then(|start| rest.get(start..)) {
        let len = after.find(|c: char| !part(c)).unwrap_or(after.len());
        let (word, tail) = (
            after.get(..len).unwrap_or_default(),
            after.get(len..).unwrap_or_default(),
        );
        rest = tail;
        if word == "PhantomData" {
            let mut depth = 0usize;
            let end = tail.char_indices().find_map(|(i, c)| match c {
                '<' => {
                    depth += 1;
                    None
                }
                '>' => {
                    depth = depth.saturating_sub(1);
                    (depth == 0).then_some(i + 1)
                }
                _ => (depth == 0 && !c.is_whitespace()).then_some(i),
            });
            rest = tail.get(end.unwrap_or(tail.len())..).unwrap_or_default();
        } else if !(word.starts_with(['\'', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9'])
            || tail.trim_start().starts_with("::")
            || FROZEN.contains(&word))
        {
            return false;
        }
    }
    true
}
