use super::*;

const FN: &[Form] = &[Form::Fn];

pub(super) const ROWS: &[Row] = &[
    Row("duplicate_underscore_argument", Check::Node(FN, underscore)),
    Row("too_many_arguments", Check::Node(FN, arguments)),
    Row("too_many_lines", Check::Node(FN, lines)),
    Row("result_large_err", Check::Node(FN, large_error)),
    Row("impl_trait_in_params", Check::Node(&[Form::Parameter], impl_trait)),
    Row("not_unsafe_ptr_arg_deref", Check::Node(FN, pointer)),
    Row("needless_arbitrary_self_type", Check::Node(FN, explicit)),
    Row("inline_trait_bounds multiple_bound_locations", Check::Node(FN, bounds)),
    Row(
        "misnamed_getters renamed_function_params",
        Check::Node(FN, implementation),
    ),
];

fn underscore<'a>(_: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let names: Vec<_> = params(f).filter_map(first).collect();
    for (i, p) in names.iter().enumerate() {
        if let Some(key) = src(*p).strip_prefix('_')
            // The pinned rule reads the parameters in order: `x` must stand before `_x` (siphasher).
            && let Some(other) = names[..i].iter().find(|q| src(**q) == key)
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

// Whether a trait fixes the signature: a method in an implementation of one.
pub(super) fn fixed(cx: &Cx<'_>, f: Node<'_>) -> bool {
    cx.parents(f)
        .next()
        .is_some_and(|h| form(h) == Form::Impl && word(h, "for"))
}

fn arguments<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let limit = cx.limit("too-many-arguments-threshold");
    let count = params(f).count();
    // The pinned rule skips another ABI, such as `extern "C" fn`.
    if count > limit && child(f, N::Block).is_some() && !fixed(cx, f) && !word(f, "extern") {
        out.add(
            "clippy::too_many_arguments",
            format!("this function has too many arguments ({count}/{limit})"),
            signature(f),
        );
    }
}

fn lines<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let limit = cx.limit("too-many-lines-threshold");
    let body = child(f, N::Block).map(src).unwrap_or_default();
    // Clippy counts each line of the body that has code outside a comment.
    let inner = body
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .unwrap_or_default();
    let mut comment = false;
    let code = |line: &&str| {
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
    };
    let lines = inner.trim().lines().filter(code).count();
    if lines > limit {
        out.add(
            "clippy::too_many_lines",
            format!("this function has too many lines ({lines}/{limit})"),
            signature(f),
        );
    }
}

// The pinned rule reads the layout of the error type. A lower bound of the size decides here, so a type that the crate
// does not state stays silent. A type of the `large-error-ignored` list stays silent too.
fn large_error<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let Some(t) = child(f, N::Type).filter(|_| child(f, N::Block).is_some() && !fixed(cx, f)) else {
        return;
    };
    // Without the target, a pointer has the smallest size that Rust supports.
    let Krate { facts, types, .. } = cx.krate;
    let pointer = facts.pointer().unwrap_or(2);
    if cx.config.strings("large-error-ignored").is_empty()
        && let Some(rsc_analysis::Ty::Std("Result", args)) = cx.typed(f).map(|d| d.result())
        && let Some(error) = args.get(1)
        && types
            .largest_variant(error, pointer)
            .unwrap_or_else(|| types.size(error, pointer).bytes)
            >= cx.config.integer("large-error-threshold").unwrap_or(u64::MAX)
    {
        out.add(
            "clippy::result_large_err",
            "the `Err`-variant returned from this function is very large",
            t.range(),
        );
    }
}

// Clippy reads the visibility of the function alone.
fn impl_trait<'a>(cx: &Cx<'a>, p: Node<'a>, out: &mut Output) {
    if let Some(t) = child(p, N::Type).filter(|t| src(*t).starts_with("impl "))
        && cx
            .parents(p)
            .next()
            .is_some_and(|f| function(f) && child(f, N::Block).is_some() && exported(f).is_some())
    {
        out.add(
            "clippy::impl_trait_in_params",
            "`impl Trait` used as a function parameter",
            t.range(),
        );
    }
}

fn pointer<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let pointers = params(f).filter(|p| child(*p, N::Type).is_some_and(|t| src(t).starts_with('*')));
    let pointers: Vec<_> = pointers.filter_map(first).map(src).collect();
    let Some(body) = child(f, N::Block).filter(|_| !pointers.is_empty()) else {
        return;
    };
    if word(f, "unsafe") || open(f, cx).is_none() {
        return;
    }
    for v in nodes(body, N::Prefix)
        .filter(|n| src(*n).starts_with('*'))
        .filter_map(arg)
    {
        if pointers.contains(&src(v)) {
            out.add(
                "clippy::not_unsafe_ptr_arg_deref",
                "this public function might dereference a raw pointer but is not marked `unsafe`",
                v.range(),
            );
        }
    }
}

// A method of a top-level implementation.
fn implementation<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let owner = cx.parents(f).next().filter(|o| form(*o) == Form::Impl);
    if let Some(owner) = owner.filter(|o| cx.top.is_some_and(|t| t.range() == o.range()))
        && let Some(t) = child(owner, N::Type).map(src)
        && let (Some(key), Some(body)) = (name(f), child(f, N::Block))
    {
        if word(owner, "for") {
            renamed(cx.root, t, f, key, out);
        } else {
            getter(cx.root, t, f, key, body, out);
        }
    }
}

fn renamed(root: Node<'_>, t: &str, f: Node<'_>, key: &str, out: &mut Output) {
    if let Some(tr) = items(root).find(|n| form(*n) == Form::Trait && name(*n) == Some(t))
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

// `self: &Self` is `&self`.
fn explicit<'a>(_: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let Some(p) = params(f).next() else { return };
    let start = declared(p).start;
    let words: Vec<_> = tokens(p).filter(|(_, r)| r.start >= start).collect();
    let (name, prefix, last) = match &words[..] {
        [("mut", _), ("self", name), (":", _), ("Self", last)] => (name, String::new(), last),
        [("self", name), (":", _), borrow @ .., ("Self", last)] => {
            let lifetime = |l: &str| l.starts_with('\'');
            let prefix = match borrow {
                [] => String::new(),
                [("&", _)] => "&".to_owned(),
                [("&", _), (mode, _)] if *mode == "mut" || lifetime(mode) => format!("&{mode} "),
                [("&", _), (l, _), ("mut", _)] if lifetime(l) => format!("&{l} mut "),
                _ => return,
            };
            (name, prefix, last)
        }
        _ => return,
    };
    let mut edits = vec![(name.end..last.end, String::new())];
    if !prefix.is_empty() {
        edits.push((start..start, prefix));
    }
    out.add(
        "clippy::needless_arbitrary_self_type",
        "the type of the `self` parameter does not need to be arbitrary",
        start..last.end,
    )
    .parts(MACHINE, edits);
}

// The bounds of a parameter list, and a parameter that also has bounds in the `where` clause.
fn bounds<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let Some(generics) = child(f, N::Generics) else { return };
    let clause = child(f, N::Where).map(parts).unwrap_or_default();
    let list = parts(generics);
    let comma = |p: &(&str, Span)| p.0 == ",";
    let (mut predicates, mut edits, mut safe) = (Vec::new(), Vec::new(), true);
    for part in list.get(1..list.len() - 1).unwrap_or_default().split(comma) {
        let attributes = part.iter().take_while(|(text, _)| text.starts_with(['#', '/']));
        let (attributes, rest) = part.split_at(attributes.count());
        let [(name, span), (":", colon), rest @ ..] = rest else {
            continue;
        };
        let bounds = rest.split(|p| p.0 == "=").next().unwrap_or_default();
        let ([(_, first), ..], [.., (plus, last)]) = (bounds, bounds) else {
            continue;
        };
        for predicate in clause.get(1..).unwrap_or_default().split(comma) {
            // `where T:` without a bound counts only below a `for<..>`.
            let subject = predicate.iter().position(|p| p.0 == ":").and_then(|i| i.checked_sub(1));
            let subject = subject
                .filter(|i| predicate.len() > i + 2 || predicate[0].0 == "for")
                .and_then(|i| predicate.get(i));
            if subject.is_some_and(|(text, _)| *text == symbol(name)) {
                out.add(
                    "clippy::multiple_bound_locations",
                    "bound is defined in more than one place",
                    span.clone(),
                );
            }
        }
        // `cfg` can remove the parameter and not the predicate. A last `+` would stay behind the deletion.
        safe &= *plus != "+" && !attributes.iter().any(|(text, _)| text.starts_with("#[cfg"));
        predicates.push(format!("{name}: {}", slice(f, first.start..last.end)));
        edits.push((colon.start..last.end, String::new()));
    }
    let foreign = cx.item.is_some_and(|i| form(i) == Form::ExternBlock);
    let derived = |i: Node<'_>| i.child_nodes().any(|a| gaps::path(a) == Some("automatically_derived"));
    if edits.is_empty() || foreign || derived(f) || cx.parents(f).any(derived) {
        return;
    }
    let hit = out.add(
        "clippy::inline_trait_bounds",
        "inline trait bounds used",
        generics.range(),
    );
    let close = f.children().filter_map(|c| match c {
        Element::Token(Kind::Punct(b')'), r) => Some(r.end),
        Element::Node(n) if n.kind() == N::Type => Some(n.range().end),
        _ => None,
    });
    let end = clause.iter().rfind(|p| !comma(p)).map(|(_, r)| r.end);
    let Some(at) = end.or_else(|| close.last()).filter(|_| safe) else {
        return;
    };
    let joint = match clause.len() {
        0 => " where ",
        1 => " ",
        _ => ", ",
    };
    edits.push((at..at, format!("{joint}{}", predicates.join(", "))));
    hit.parts(MACHINE, edits);
}
