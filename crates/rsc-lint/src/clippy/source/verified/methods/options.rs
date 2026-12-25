//! The rules on calls that take an `Option`, a `Result` or a `bool`.

use super::super::options::wrapped;
use super::*;
use eager::eager;

/// The pinned `unnecessary_lazy_evaluations`: a closure whose value costs so little that the method without a closure
/// can take it. `method` is the name of that method, and `generic` tells that it takes the type of the value.
pub(super) fn lazy<'a>(
    body: &Body<'_, 'a>,
    call: &Call<'a>,
    argument: Node<'a>,
    method: &str,
    generic: bool,
    out: &mut Output,
) -> bool {
    let Some(mut own) = body.typed.ty(call.receiver) else {
        return false;
    };
    let other = call.args.get(1);
    if other.is_some() {
        own = own.peeled().clone();
    }
    let (message, value) = match &own {
        Ty::Std("Option", args) => (
            "unnecessary closure used to substitute value for `Option::None`",
            args.first(),
        ),
        Ty::Std("Result", args) => (
            "unnecessary closure used to substitute value for `Result::Err`",
            args.first(),
        ),
        Ty::Std("bool", _) => ("unnecessary closure used with `bool::then`", None),
        _ => return false,
    };
    let Some(closure) = Closure::of(argument).filter(Closure::constant) else {
        return false;
    };
    // The pinned form for two functions stays silent beside code that a macro makes.
    if other.is_some_and(|map| called(*map).is_some() || called(closure.body).is_some()) {
        return false;
    }
    // The type that the method, or the place of the call, states for the value of the closure.
    let expected = body.typed.expected(call.node).map(|e| e.ty);
    let place = match (call.name, &own, &expected) {
        _ if closure.result.is_some() => None,
        ("unwrap_or_else" | "get_or_insert_with", ..) => value,
        ("or_else", Ty::Std("Option", _), _) if certain(&own) => Some(&own),
        ("and_then" | "or_else" | "map_or_else", _, Some(ty)) => Some(ty),
        ("then", _, Some(Ty::Std("Option", args))) => args.first(),
        ("ok_or_else", _, Some(Ty::Std("Result", args))) => args.get(1),
        _ => None,
    };
    if eager(closure.body, Some(place.unwrap_or(&Ty::Unknown)), Some(body.typed)) != Some(true) {
        return false;
    }
    let (arguments, cast) = match closure.result.map(src) {
        Some(ty) if generic => (format!("::<{ty}>"), String::new()),
        Some(ty) => (String::new(), format!(" as {ty}")),
        None => Default::default(),
    };
    let value = src(closure.body);
    let (stated, text) = match other {
        Some(map) => {
            let stated = closure.result.is_some() || params(closure.node).any(|p| child(p, N::Type).is_some());
            (stated, format!("{method}({value}, {})", src(*map)))
        }
        None => (false, format!("{method}{arguments}({value}{cast})")),
    };
    let mode = if closure.plain() && !stated { MACHINE } else { REVIEW };
    out.add("clippy::unnecessary_lazy_evaluations", message, body.span(call.node))
        .edit(call.tail(), mode, text);
    true
}

/// The pinned `bind_instead_of_map`: a closure that wraps each of its values in the variant of the receiver.
pub(super) fn bind<'a>(
    body: &Body<'_, 'a>,
    call: &Call<'a>,
    argument: Node<'a>,
    variant: &str,
    out: &mut Output,
) -> bool {
    const RULE: &str = "clippy::bind_instead_of_map";
    let owner = if variant == "Some" { "Option" } else { "Result" };
    let good = if variant == "Err" { "map_err" } else { "map" };
    if !matches!(body.typed.ty(call.receiver), Some(Ty::Std(name, _)) if name == owner) {
        return false;
    }
    let (bad, whole) = (call.name, body.span(call.node));
    if body.typed.variant(argument) == Some(variant) {
        out.add(
            RULE,
            format!("using `{owner}.{bad}({variant})`, which is a no-op"),
            whole,
        )
        .replace(MACHINE, src(call.receiver).to_owned());
        return true;
    }
    let Some(closure) = Closure::of(argument) else {
        return false;
    };
    let message =
        format!("using `{owner}.{bad}(|x| {variant}(y))`, which is more succinctly expressed as `{good}(|x| y)`");
    let value = unblocked(closure.body);
    if let Some(Constructed {
        variant: v,
        value: Some(inner),
        ..
    }) = body.constructed(value)
        && v == variant
        && !returns(inner, "")
    {
        let text = format!("{}.{good}({} {})", src(call.receiver), closure.header(), src(inner));
        out.add(RULE, message, whole).replace(MACHINE, text);
        return true;
    }
    let mut found = Vec::new();
    if !wrapped(value, variant, true, &mut found) || found.is_empty() || found.iter().any(|(_, v)| returns(*v, "")) {
        return false;
    }
    let mut parts = vec![(call.member.clone(), good.to_owned())];
    parts.extend(found.into_iter().map(|(span, v)| (span, src(v).to_owned())));
    out.add(RULE, message, whole).parts(MACHINE, parts);
    true
}

// Whether a `?`, or a `return` of another value than the local `name`, leaves the expression outside each closure.
pub(super) fn returns(n: Node<'_>, name: &str) -> bool {
    let leaves = match n.kind() {
        N::Postfix => src(n).ends_with('?'),
        N::Expression => word(n, "return") && !first(n).is_some_and(|v| names(v, name)),
        N::TokenTree if opaque(n) => n.tokens().any(|(_, r)| matches!(slice(n, r), "return" | "?")),
        _ => false,
    };
    leaves || !closure(n) && n.child_nodes().any(|c| returns(c, name))
}

/// The pinned `obfuscated_if_else`: `then` or `then_some` on a `bool`, and a default value.
pub(super) fn obfuscated<'a>(body: &Body<'_, 'a>, call: &Call<'a>, then: &Call<'a>, out: &mut Output) {
    let ([value], true) = (
        then.args.as_slice(),
        body.typed.ty(then.receiver) == Some(Ty::Std("bool", Vec::new())),
    ) else {
        return;
    };
    let kept = if then.name == "then_some" {
        src(*value)
    } else if let Some(closure) = Closure::of(*value) {
        src(closure.body)
    } else {
        return;
    };
    let second = match (call.name, call.args.as_slice()) {
        ("unwrap_or", [v]) => src(*v).to_owned(),
        ("unwrap_or_default", []) => "Default::default()".to_owned(),
        ("unwrap_or_else", [f]) => match Closure::of(*f) {
            Some(closure) => src(closure.body).to_owned(),
            None if f.kind() == N::Path => format!("{}()", src(*f)),
            None => return,
        },
        _ => return,
    };
    // Each branch runs only when it gives the value, so an argument with an effect needs a review.
    let cheap = |v: Node<'_>| eager(v, Some(&Ty::Unknown), Some(body.typed)) == Some(true);
    let mode = if cheap(*value) && call.args.iter().all(|v| cheap(*v)) {
        MACHINE
    } else {
        REVIEW
    };
    let text = format!("if {} {{ {kept} }} else {{ {second} }}", written(then.receiver));
    // An `if` at the start of an operation reads as a statement.
    let whole = body.span(call.node);
    let left = spanning(body.function, &whole)
        .and_then(|n| ancestors(body.function, n).last().copied())
        .and_then(binary)
        .is_some_and(|[a, operator, _]| a.range() == whole && src(operator) != "as");
    out.add(
        "clippy::obfuscated_if_else",
        "this method chain can be written more clearly with `if .. else ..`",
        whole,
    )
    .replace(mode, if left { format!("({text})") } else { text });
}

/// The pinned `unnecessary_literal_unwrap`: a method takes the value out of a variant that the code writes.
#[expect(
    clippy::literal_string_with_formatting_args,
    reason = "the edits hold format strings"
)]
pub(super) fn literal<'a>(body: &Body<'_, 'a>, call: &Call<'a>, out: &mut Output) {
    let value = body.initial(call.receiver);
    let Some(Constructed {
        variant,
        value: payload,
        stated,
    }) = body.constructed(value)
    else {
        return;
    };
    let (whole, method) = (body.span(call.node), call.name);
    let hit = out.add(
        "clippy::unnecessary_literal_unwrap",
        format!("used `{method}()` on `{variant}` value"),
        whole.clone(),
    );
    // The value of a local stays where it is.
    if value.range() != unwrapped(call.receiver).range() {
        return;
    }
    let argument = call.args.first().copied();
    // Keep one part of the call, with this text around it.
    let keep = |part: Node<'_>, before: &str, after: &str| {
        vec![
            (whole.start..part.range().start, before.to_owned()),
            (part.range().end..whole.end, after.to_owned()),
        ]
    };
    let parts = match (variant, method, payload, argument) {
        ("None", "unwrap", ..) => vec![(whole.clone(), "panic!()".to_owned())],
        ("None", "expect", _, Some(message)) => keep(message, "panic!(", ")"),
        ("Some" | "Ok", "unwrap_unchecked", Some(payload), _) | ("Err", "unwrap_err_unchecked", Some(payload), _) => {
            let mut parts = keep(payload, "", "");
            // The value needs no `unsafe` block of its own.
            if let [.., around, block, statement] = ancestors(body.function, call.node).as_slice()
                && word(*around, "unsafe")
                && one(*block).is_some()
                && one(*statement).is_some()
                && !src(*statement).ends_with(';')
            {
                parts.push((around.range().start..whole.start, String::new()));
                parts.push((whole.end..around.range().end, String::new()));
            }
            parts
        }
        ("None", "unwrap_or_default", ..) => {
            let stated = match body.typed.ty(value) {
                Some(Ty::Std(_, mut args)) => args.pop().filter(|ty| *ty != Ty::Unknown),
                _ => None,
            };
            let name = match stated.or_else(|| Some(body.typed.expected(call.node)?.ty)) {
                None | Some(Ty::Unknown | Ty::Param(_)) => return,
                Some(ty @ Ty::Local(..)) => {
                    let text = body.typed.display(&ty);
                    text.and_then(|t| t.split('<').next().map(str::to_owned))
                }
                Some(Ty::Std(name, _)) if name.starts_with(char::is_uppercase) => Some(name.to_owned()),
                Some(_) => Some("Default".to_owned()),
            };
            let Some(name) = name else { return };
            vec![(whole.clone(), format!("{name}::default()"))]
        }
        ("Some" | "Ok", "unwrap_or" | "expect", _, Some(a)) | ("Err", "expect_err", _, Some(a)) if effects(a) => return,
        ("Err", "unwrap_or", Some(payload), _) if effects(payload) => return,
        ("None" | "Err", "unwrap_or", _, Some(a)) => keep(a, "", ""),
        ("Err", "expect_err", Some(payload), _) => keep(payload, "", ""),
        ("None", "unwrap_or_else", _, Some(f)) => match Closure::of(f) {
            Some(closure) => keep(closure.body, "", ""),
            None => return,
        },
        (_, _, Some(_), _) if stated => return,
        ("Ok", "unwrap_err", Some(payload), _) | ("Err", "unwrap", Some(payload), _) => {
            keep(payload, "panic!(\"{:?}\", ", ")")
        }
        ("Ok", "expect_err", Some(payload), Some(message)) | ("Err", "expect", Some(payload), Some(message)) => vec![
            (whole.start..payload.range().start, "panic!(\"{1}: {:?}\", ".to_owned()),
            (payload.range().end..message.range().start, ", ".to_owned()),
        ],
        (_, _, Some(payload), _) => keep(payload, "", ""),
        _ => return,
    };
    hit.parts(MACHINE, parts);
}

/// The pinned `option_map_or_none`, `result_map_or_into_option` and `manual_ok_or`: `map_or` or `map_or_else` with the
/// meaning of a method of one step.
pub(super) fn mapped<'a>(body: &Body<'_, 'a>, call: &Call<'a>, [other, f]: [Node<'a>; 2], out: &mut Output) {
    let (receiver, whole) = (src(call.receiver), body.span(call.node));
    let closure = Closure::of(f);
    let other = if call.name == "map_or" {
        other
    } else if let Some(closure) = Closure::of(other) {
        unblocked(closure.body)
    } else {
        return;
    };
    let Some(Constructed { variant, value, .. }) = body.constructed(other) else {
        return;
    };
    let wraps = |variant| {
        let value = |c: &Closure<'a>| body.constructed(c.body).filter(|v| v.variant == variant)?.value;
        body.typed.variant(f) == Some(variant)
            || closure
                .as_ref()
                .is_some_and(|c| c.parameter().zip(value(c)).is_some_and(|(x, v)| names(v, x)))
    };
    match (body.standard(call.receiver), call.name, variant, value) {
        (Some("Option"), "map_or", "None", _) => {
            let value = closure.as_ref().and_then(|c| {
                let value = body
                    .constructed(unblocked(c.body))
                    .filter(|v| v.variant == "Some")?
                    .value?;
                Some(format!("{receiver}.map({} {})", c.header(), src(value)))
            });
            out.add(
                "clippy::option_map_or_none",
                "called `map_or(None, ..)` on an `Option` value",
                whole,
            )
            .replace(
                MACHINE,
                value.unwrap_or_else(|| format!("{receiver}.and_then({})", src(f))),
            );
        }
        (Some("Result"), _, "None", _) if body.typed.variant(f) == Some("Some") => {
            let other = if call.name == "map_or" { "None" } else { "|_| None" };
            let message = format!("called `{}({other}, Some)` on a `Result` value", call.name);
            out.add("clippy::result_map_or_into_option", message, whole)
                .replace(MACHINE, format!("{receiver}.ok()"));
        }
        (Some("Option"), "map_or", "Err", Some(error)) if wraps("Ok") => {
            let error = super::super::options::reindent(src(error), indent(call.node).len() + 4);
            out.add(
                "clippy::manual_ok_or",
                "this pattern reimplements `Option::ok_or`",
                whole,
            )
            .replace(MACHINE, format!("{receiver}.ok_or({error})"));
        }
        _ => {}
    }
}

/// The pinned `ok_expect`, `err_expect` and `or_then_unwrap`: two calls with the meaning of one.
pub(super) fn pair<'a>(body: &Body<'_, 'a>, call: &Call<'a>, before: &Call<'a>, out: &mut Output) {
    let Some(Ty::Std(owner, args)) = body.typed.ty(before.receiver) else {
        return;
    };
    // `io::Result` states no type of its error, which implements `Debug`.
    let shown = |i: usize| {
        let shows = |ty| body.typed.holds(ty, "fmt::Debug") == Some(true);
        owner == "Result" && args.get(i).map_or(i == 1 && args.len() == 1, shows)
    };
    match (before.name, call.name, before.args.as_slice()) {
        ("ok", "expect", []) if shown(1) => {
            let start = before.receiver.range().end;
            let text = slice(call.node, before.node.range().end..call.node.range().end);
            let end = before.node.range().end + text.len() - text.trim_start().len();
            out.add(
                "clippy::ok_expect",
                "called `ok().expect()` on a `Result` value",
                body.span(call.node),
            )
            .edit(start..end, MACHINE, "");
        }
        ("err", "expect", []) if shown(0) => out
            .add(
                "clippy::err_expect",
                "called `.err().expect()` on a `Result` value",
                before.member.start..call.member.end,
            )
            .since(17)
            .replace(MACHINE, "expect_err"),
        ("or", "unwrap", [other]) => {
            let variant = if owner == "Option" { "Some" } else { "Ok" };
            if let Some(Constructed {
                variant: v,
                value: Some(value),
                ..
            }) = body.constructed(*other)
                && v == variant
                && matches!(owner, "Option" | "Result")
            {
                out.add(
                    "clippy::or_then_unwrap",
                    format!("found `.or({variant}(…)).unwrap()`"),
                    before.member.start..call.node.range().end,
                )
                .replace(MACHINE, format!("unwrap_or({})", src(value)));
            }
        }
        _ => {}
    }
}

/// The pinned `needless_option_take` and `needless_option_as_deref`: a call that gives back its receiver.
pub(super) fn unchanged<'a>(body: &Body<'_, 'a>, call: &Call<'a>, out: &mut Output) {
    let whole = body.span(call.node);
    let receiver = unwrapped(call.receiver);
    let place = match receiver.kind() {
        N::Prefix => src(receiver).starts_with('*'),
        N::Postfix => !src(receiver).ends_with([')', '?']) && !word(receiver, "await"),
        kind => kind == N::Path,
    };
    if call.name == "take" {
        let mut source = receiver;
        // Each step enters a child, so the depth of the tree bounds the loop.
        while let Some((_, value)) = references::prefix(source).filter(|(sign, _)| sign.starts_with('&')) {
            source = unwrapped(value);
        }
        let called = source.kind() == N::Postfix && src(source).ends_with(')');
        if !place && called && body.standard(call.receiver) == Some("Option") {
            out.add(
                "clippy::needless_option_take",
                "called `Option::take()` on a temporary value",
                whole.clone(),
            )
            .edit(call.receiver.range().end..whole.end, MACHINE, "");
        }
        return;
    }
    // The reference to the target of a reference is that reference.
    let exclusive = call.name == "as_deref_mut";
    let same = match body.typed.ty(call.receiver) {
        Some(Ty::Std("Option", args)) => match args.first() {
            Some(Ty::Ref(mutable, _)) => *mutable == exclusive,
            _ => {
                let value = body.typed.origin(receiver).and_then(|v| body.constructed(v)?.value);
                let sign = value.and_then(references::prefix).map(|(sign, _)| sign);
                sign == Some(if exclusive { "&mut" } else { "&" })
            }
        },
        _ => false,
    };
    if same && !(exclusive && place && body.used_after(receiver)) {
        out.add(
            "clippy::needless_option_as_deref",
            "derefed type is same as origin",
            whole,
        )
        .replace(MACHINE, src(call.receiver).to_owned());
    }
}

/// The pinned `some_filter`: a test of `Some(x)` that does not read `x`.
pub(super) fn some<'a>(body: &Body<'_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let Some((
        Constructed {
            variant: "Some",
            value: Some(value),
            ..
        },
        closure,
    )) = body.constructed(call.receiver).zip(Closure::of(f))
    else {
        return;
    };
    if !matches!(&closure.parameters[..], [p] if src(*p) == "_") {
        return;
    }
    let commented = closure
        .body
        .tokens()
        .any(|(kind, _)| matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)));
    let test = if commented {
        closure.body
    } else {
        unblocked(closure.body)
    };
    let text = src(test);
    // A call, a path and a value in brackets need no parentheses before the method.
    let single = matches!(test.kind(), N::Postfix | N::Path | N::Literal | N::Aggregate | N::Block)
        || called(test).is_some()
        || ["if", "match", "unsafe", "loop", "while", "for"]
            .iter()
            .any(|w| word(test, w));
    let text = if single { text.to_owned() } else { format!("({text})") };
    out.add(
        "clippy::some_filter",
        "use of `Some(x).filter(|_| predicate)`",
        body.span(call.node),
    )
    .since(62)
    .replace(REVIEW, format!("{text}.then_some({})", src(value)));
}

/// The pinned `option_zip_none`: `Option::zip` with a side that is `None`.
pub(super) fn zip_none<'a>(
    body: &Body<'_, 'a>,
    n: Node<'a>,
    [a, b]: [Node<'a>; 2],
    tail: Option<Span>,
    out: &mut Output,
) {
    let none = |n| body.constructed(n).is_some_and(|c| c.variant == "None");
    let sides = (none(a), none(b));
    if !(sides.0 || sides.1) {
        return;
    }
    let hit = out.add(
        "clippy::option_zip_none",
        "calling `.zip()` on an `Option` where one side is `None` always returns `None`",
        body.span(n),
    );
    // The call of a path gets no edit.
    match (sides, tail) {
        ((true, false), Some(_)) => hit.replace(REVIEW, format!("{}.map(|n| ({}, n))", src(b), src(a))),
        ((false, true), Some(tail)) => hit.edit(tail, REVIEW, format!("map(|n| (n, {}))", src(b))),
        _ => {}
    }
}

/// The pinned `manual_option_zip`: `a.and_then(|x| b.map(|y| (x, y)))`.
pub(super) fn zipped<'a>(body: &Body<'_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let option = |n| body.standard(n) == Some("Option");
    let Some(outer) = Closure::of(f).filter(|_| option(call.receiver)) else {
        return;
    };
    let Some((x, map)) = outer
        .parameter()
        .zip(Call::of(unblocked(outer.body)).filter(|c| c.name == "map"))
    else {
        return;
    };
    let Some((y, pair)) = map
        .args
        .first()
        .and_then(|f| Closure::of(*f))
        .and_then(|c| Some((c.parameter()?, unblocked(c.body))))
    else {
        return;
    };
    let ([first, second], true) = (&pair.child_nodes().collect::<Vec<_>>()[..], src(pair).starts_with('(')) else {
        return;
    };
    let (a, b) = if names(*first, x) && names(*second, y) {
        (call.receiver, map.receiver)
    } else if names(*first, y) && names(*second, x) {
        (map.receiver, call.receiver)
    } else {
        return;
    };
    if option(map.receiver)
        && x != y
        && !mentions(map.receiver, x)
        && eager(map.receiver, Some(&Ty::Unknown), Some(body.typed)) == Some(true)
    {
        out.add(
            "clippy::manual_option_zip",
            "manual implementation of `Option::zip`",
            body.span(call.node),
        )
        .since(46)
        .replace(MACHINE, format!("{}.zip({})", src(a), src(b)));
    }
}

/// The pinned `unnecessary_get_then_check` and `unnecessary_first_then_check`: `is_some` or `is_none` on the element of
/// a collection.
pub(super) fn checked<'a>(body: &Body<'_, 'a>, call: &Call<'a>, before: &Call<'a>, out: &mut Output) {
    let some = call.name == "is_some";
    let both = before.member.start..call.node.range().end;
    let (text, owner) = (slice(call.node, both.clone()), src(before.receiver));
    let whole = before.receiver.range().start..both.end;
    match (before.name, before.args.as_slice()) {
        ("get", [key]) => {
            let method = match body.standard(before.receiver) {
                Some("HashSet" | "BTreeSet") => "contains",
                Some("HashMap" | "BTreeMap") => "contains_key",
                _ => return,
            };
            let stated = first(before.node).and_then(|m| child(m, N::Generics));
            let stated = stated.map_or(String::new(), |g| format!("::{}", src(g)));
            let with = format!("{method}{stated}({})", src(*key));
            let hit = out.add(
                "clippy::unnecessary_get_then_check",
                format!("unnecessary use of `{text}`"),
                both,
            );
            if some {
                hit.replace(REVIEW, with);
            } else {
                hit.edit(whole, REVIEW, format!("!{owner}.{with}"));
            }
        }
        ("first", []) if body.sliced(before.receiver).is_some() => {
            let state = if some { "is not empty" } else { "is empty" };
            let message = format!("unnecessary use of `{text}` to check if slice {state}");
            let (span, with) = if some {
                (whole, format!("!{owner}.is_empty()"))
            } else {
                (both, "is_empty()".to_owned())
            };
            out.add("clippy::unnecessary_first_then_check", message, span)
                .replace(MACHINE, with);
        }
        _ => {}
    }
}

/// The pinned `option_as_ref_deref`: `as_ref` or `as_mut`, and a `map` that dereferences the value.
pub(super) fn dereferenced<'a>(body: &Body<'_, 'a>, call: &Call<'a>, before: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let Some(Ty::Std("Option", args)) = body.typed.ty(before.receiver) else {
        return;
    };
    // A method that only dereferences a value of this type.
    let plain = |ty: &Ty, name: &str| match ty {
        Ty::Std("String", _) => matches!(name, "as_str" | "as_mut_str"),
        Ty::Std("Vec", _) => matches!(name, "as_slice" | "as_mut_slice"),
        Ty::Std("PathBuf", _) => name == "as_path",
        Ty::Std("OsString", _) => name == "as_os_str",
        Ty::Std("CString", _) => name == "as_c_str",
        _ => false,
    };
    let exclusive = before.name == "as_mut";
    let whole = args.first().unwrap_or(&Ty::Unknown);
    let same = if let Some(closure) = Closure::of(f) {
        let Some(x) = closure.parameter() else { return };
        let value = unblocked(closure.body);
        if let Some(inner) = Call::of(value).filter(|c| c.args.is_empty() && names(c.receiver, x)) {
            plain(whole, inner.name)
                || matches!(inner.name, "deref" | "deref_mut")
                    && body.typed.deref(whole) != Ty::Unknown
                    && body.typed.inherent(whole, inner.name).is_none()
        } else {
            let sign = if exclusive { "&mut" } else { "&" };
            let target =
                |n: Node<'a>, sign: &str| Some(unwrapped(references::prefix(n).filter(|(s, _)| *s == sign)?.1));
            let value = target(value, sign)
                .and_then(|n| target(n, "*"))
                .and_then(|n| target(n, "*"));
            value.is_some_and(|n| names(n, x))
        }
    } else {
        let f = unwrapped(f);
        body.foreign(f, "ops::Deref::deref")
            || body.foreign(f, "ops::DerefMut::deref_mut")
            || leaf(f).is_some_and(|name| plain(&body.typed.qualifier(f), name))
    };
    if !same {
        return;
    }
    let method = if exclusive { "as_deref_mut" } else { "as_deref" };
    out.add(
        "clippy::option_as_ref_deref",
        format!("called `.{}().map({})` on an `Option` value", before.name, src(f)),
        body.span(call.node),
    )
    .since(40)
    .replace(MACHINE, format!("{}.{method}()", src(before.receiver)));
}
