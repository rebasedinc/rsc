use super::*;

const FN: &[Form] = &[Form::Fn];

pub(super) const ROWS: &[Row] = &[
    Row(&["clippy::duplicate_underscore_argument"], Check::Node(FN, underscore)),
    Row(&["clippy::too_many_arguments"], Check::Node(FN, arguments)),
    Row(&["clippy::too_many_lines"], Check::Node(FN, lines)),
    Row(&["clippy::result_large_err"], Check::Node(FN, large_error)),
    Row(
        &["clippy::impl_trait_in_params"],
        Check::Node(&[Form::Parameter], impl_trait),
    ),
    Row(&["clippy::not_unsafe_ptr_arg_deref"], Check::Node(FN, pointer)),
    Row(
        &["clippy::misnamed_getters", "clippy::renamed_function_params"],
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
fn fixed(cx: &Cx<'_>, f: Node<'_>) -> bool {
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
