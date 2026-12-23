//! The pinned checks of the closure of an adapter by the value that it gives.

use super::super::maps::{Use, usage};
use super::*;

/// A range with the white space before it, as the pinned `with_leading_whitespace` gives it. Text after the range on its
/// line cannot follow a line comment.
fn leading(root: Node<'_>, range: Span) -> Span {
    let before = root.tokens().take_while(|(_, r)| r.end <= range.start);
    let last = before.filter(|(kind, _)| *kind != Kind::Whitespace).last();
    let rest = slice(root, range.end..root.range().end)
        .lines()
        .next()
        .unwrap_or_default();
    match last {
        Some((Kind::LineComment(_), _)) if !rest.trim().is_empty() => range,
        Some((_, r)) => r.end..range.end,
        None => range,
    }
}

/// The pinned `map_with_unused_argument_over_ranges`: a `map` over a range whose closure ignores each number.
pub(super) fn counted<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let (range, Some(closure)) = (unwrapped(call.receiver), Closure::of(f)) else {
        return;
    };
    let parts: Vec<_> = range.child_nodes().collect();
    let (N::Range, [start, sign, end], [parameter]) = (range.kind(), &parts[..], &closure.parameters[..]) else {
        return;
    };
    let number = |n: Node<'a>| integer(unwrapped(n)).map(u128::from);
    let (Some(low), closed, true) = (number(*start), src(*sign) == "..=", closure.constant()) else {
        return;
    };
    let count = match number(*end) {
        Some(high) if high < low => "0".to_owned(),
        Some(high) => match (high - low).checked_add(u128::from(closed)) {
            Some(count) => count.to_string(),
            None => return,
        },
        None if unwrapped(*end).kind() == N::Literal => return,
        None => match (text::receiver(*end), low, closed) {
            (end, 0, true) => format!("{end} + 1"),
            (end, 0, false) => end.into_owned(),
            (end, _, _) => format!("{end} - {}", low - u128::from(closed)),
        },
    };
    let value = src(closure.body);
    let eager = eager::eager(closure.body, None, Some(body.typed));
    if eager != Some(true) && body.minor < 28 {
        return;
    }
    let span = body.span(call.node);
    let hit = out.add(
        "clippy::map_with_unused_argument_over_ranges",
        "map of a closure that does not depend on its parameter over a range",
        span.clone(),
    );
    let (name, edit) = match eager {
        Some(true) if body.minor >= 82 => ("repeat_n", (f.range(), format!("{value}, {count}"))),
        Some(true) => ("repeat", (f.range(), value.to_owned())),
        Some(false) => {
            let stated = params(closure.node).next().unwrap_or(*parameter).range();
            ("repeat_with", (stated, String::new()))
        }
        None => return,
    };
    let mut edits = vec![
        (span.start..call.member.end, format!("{}::iter::{name}", body.library())),
        edit,
    ];
    if name != "repeat_n" {
        edits.push((span.end..span.end, format!(".take({count})")));
    }
    hit.parts(REVIEW, edits);
}

/// The pinned `map_err_ignore`: a closure that ignores the error that it replaces.
pub(super) fn ignored<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let closure = Closure::of(f).filter(|c| matches!(c.parameters[..], [p] if src(p) == "_") && !word(c.node, "move"));
    if let (Some(closure), Some(Ty::Std("Result", _))) = (closure, body.own(call)) {
        let start = closure.node.range().start;
        out.add(
            "clippy::map_err_ignore",
            "`map_err(|_|...` wildcard pattern discards the original error",
            start..start + closure.header().len(),
        );
    }
}

/// The pinned `format_collect`: a `String` for each item of an iterator.
pub(super) fn formatted<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let mut value = Closure::of(f).map(|c| unwrapped(c.body));
    // Each step enters a child, so the depth of the tree bounds the loop.
    while let Some(block) = value.filter(|v| v.kind() == N::Block) {
        value = result(block).map(unwrapped);
    }
    if value.and_then(called) == Some("format") && body.value(call.node) == Some(Ty::Std("String", Vec::new())) {
        out.add(
            "clippy::format_collect",
            "use of `format!` to build up a string from an iterator",
            body.span(call.node),
        );
    }
}

/// The pinned `manual_inspect`: a `map` whose closure reads its parameter and gives it back.
pub(super) fn inspected<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let typed = body.typed;
    let own = matches!(body.own(call), Some(Ty::Std("Option" | "Result", _)));
    let Some(closure) = Closure::of(f).filter(|c| c.body.kind() == N::Block) else {
        return;
    };
    let ([pattern], Some(name), Some(value)) = (&closure.parameters[..], closure.parameter(), result(closure.body))
    else {
        return;
    };
    let start = pattern.range().start;
    let statements = closure.body.range().start..value.range().start;
    let Some(index) = typed.locals().at(start) else { return };
    if !(own && body.minor >= 76 || call.name == "map" && body.iterates(call.receiver, "map"))
        || word(*pattern, "mut")
        || !names(value, name)
        || one(closure.body).is_some()
    {
        return;
    }
    // An unsuffixed number states no type, but each number is `Copy` and has no interior mutability.
    let made = body.constructed(call.receiver).and_then(|made| made.value);
    let list = Call::any(call.receiver).filter(|c| c.name == "into_iter");
    let number = made.is_some_and(|v| typed.digits(v).is_some())
        || list.is_some_and(|c| typed.literals(c.receiver))
        || body.copies_items(call.receiver);
    let ty = typed.ty(value);
    let reference = matches!(ty, Some(Ty::Ref(..)));
    if ty.is_none() && !number || matches!(ty, Some(Ty::Ref(true, _))) {
        return;
    }
    let code = || {
        closure
            .body
            .child_nodes()
            .take_while(|s| s.range().end <= value.range().start)
    };
    if code().any(|s| options::returns(s, name) || s.descendants().any(equal::unread)) {
        return;
    }
    // The body can need a copy of the parameter, or the value behind the new reference.
    let (mut copied, mut valued) = (false, false);
    let (mut parts, mut borrows) = (Vec::new(), Vec::new());
    for at in typed.locals().names(index).filter(|r| statements.contains(&r.start)) {
        // An inline argument of a format string and a field `S { x }` have no path.
        let Some((path, parent)) = spanning(body.function, &at).and_then(|p| Some((p, body.around(p).next()?))) else {
            valued = true;
            continue;
        };
        let (text, base) = (src(parent), first(parent).is_some_and(|b| unwrapped(b).range() == at));
        let mut inner = body.around(path).take_while(|p| p.range() != closure.node.range());
        match parent.kind() {
            N::TokenTree => valued = true,
            N::Prefix if text.starts_with("&mut") || text.starts_with("&raw") => return,
            N::Prefix if text.starts_with('&') => {
                borrows.push((parent.range().start..parent.range().start + 1, String::new()))
            }
            N::Postfix if base && reference => {}
            N::Postfix if base && text.ends_with(')') => return,
            N::Postfix if base && !text.ends_with(']') => match usage(typed, closure.body, &at) {
                Use::Shared => {}
                Use::Unknown if !number => return,
                Use::Exclusive => return,
                Use::Value | Use::Unknown => copied = true,
            },
            N::Expression if word(parent, "return") && !inner.any(super::closure) => {
                if reference {
                    return;
                }
                parts.push((leading(body.function, body.span(path)), String::new()));
            }
            // An arithmetic operator takes the reference itself.
            N::Binary
                if reference
                    && binary(parent).is_some_and(|[_, o, _]| {
                        matches!(src(o), "+" | "-" | "*" | "/" | "%" | "&" | "|" | "^" | "<<" | ">>")
                    }) =>
            {
                valued = true;
            }
            _ if reference => match typed.coerces(path) {
                Some(coerced) => valued |= !coerced,
                None => return,
            },
            _ => valued = true,
        }
    }
    let kept =
        |ty: &Ty| (!copied && !valued || typed.copy(ty)) && (!valued || reference || typed.interior(ty) == Some(false));
    if !number && !ty.as_ref().is_some_and(kept) {
        return;
    }
    if valued {
        parts.push((start..start, "&".to_owned()));
    } else {
        parts.extend(borrows);
    }
    let adapter = if call.name == "map" { "inspect" } else { "inspect_err" };
    parts.push((call.member.clone(), adapter.to_owned()));
    parts.push((leading(body.function, body.span(value)), String::new()));
    out.add(
        "clippy::manual_inspect",
        format!("using `{}` over `{adapter}`", call.name),
        call.member.clone(),
    )
    .parts(MACHINE, parts);
}
