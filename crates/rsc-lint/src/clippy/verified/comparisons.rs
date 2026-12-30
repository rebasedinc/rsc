//! The pinned rules for a comparison with a constant: `len_zero`, `comparison_to_empty`, `bool_comparison` and
//! `partialeq_to_none`. Each needs the type of the other side. A side without a known type gives no finding.

use super::*;
use references::prefix;
use rsc_analysis::{Ty, Typed};
use text::Text;

const EMPTY: &str = "clippy::comparison_to_empty";

pub(super) const ROWS: &[Row] = &[
    Row(
        "bool_comparison comparison_to_empty len_zero partialeq_to_none",
        Check::Body(&[Form::Binary], operator),
    ),
    Row("comparison_to_empty", Check::Body(&[Form::Let], pattern)),
    Row("comparison_to_empty", Check::Body(&[Form::Method], call)),
];

fn operator<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    if let Some([a, o, b]) = binary(n)
        && matches!(src(o), "==" | "!=" | "<" | ">" | "<=" | ">=")
    {
        lengths(body, n, [a, o, b], out);
        truths(body, n, [a, o, b], out);
        absent(body, n, [a, o, b], out);
    }
}

fn pattern<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    if let Some(pattern) = child(n, N::Pattern)
        && let Some(value) = n.child_nodes().last()
        && !word(pattern, "&")
        && (nothing(pattern) || one(pattern).is_some_and(nothing))
    {
        let message = "comparison to empty slice using `if let`";
        empty(body.typed, n.range(), value, message, Some(""), out);
    }
}

fn call<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let not = match method_name(n) {
        Some("eq") => "",
        Some("ne") => "!",
        _ => return,
    };
    let typed = body.typed;
    if let Some(value) = n.method_receiver()
        && arg(n).is_some_and(|other| nothing(bare(dereferenced(typed, other))))
        && typed.ty(value).is_some_and(|ty| !matches!(ty.peeled(), Ty::Local(..)))
    {
        empty(typed, body.span(n), value, "comparison to empty slice", Some(not), out);
    }
}

// `""` or `[]`.
fn nothing(n: Node<'_>) -> bool {
    match n.kind() {
        N::Literal => src(n).trim_start_matches('r').trim_matches('#') == "\"\"",
        N::Aggregate | N::Pattern => word(n, "[") && n.child_nodes().next().is_none(),
        _ => false,
    }
}

// The pinned `peel_ref_operators`: the expression without `&`, and without `*` on a reference. A method call adds them.
pub(super) fn dereferenced<'a>(typed: &Typed<'_>, n: Node<'a>) -> Node<'a> {
    let mut n = n;
    while let Some((operator, value)) = prefix(bare(n))
        && (operator.starts_with('&') || operator == "*" && typed.ty(value).is_some_and(|ty| ty.is_ref()))
    {
        n = value;
    }
    n
}

// The pinned `len_zero` and the operators of `comparison_to_empty`. The body of an `is_empty` method can compare its
// length.
fn lengths<'a>(body: &Body<'a>, n: Node<'a>, [a, o, b]: [Node<'a>; 3], out: &mut Output) {
    let typed = body.typed;
    // For each operator: whether the value stands on the left, the negation, and the number.
    let forms: &[(bool, &str, u64)] = match src(o) {
        "==" => &[(true, "", 0), (false, "", 0)],
        "!=" => &[(true, "!", 0), (false, "!", 0)],
        ">" => &[(true, "!", 0), (false, "", 1)],
        "<" => &[(true, "", 1), (false, "!", 0)],
        ">=" => &[(true, "!", 1)],
        _ => &[(false, "!", 1)],
    };
    for &(left, not, number) in forms {
        let (value, constant) = if left { (a, b) } else { (b, a) };
        let (call, constant) = (bare(value), bare(constant));
        let queried = call.method_receiver().filter(|_| arg(call).is_none());
        if nothing(constant) {
            // The driver reads a call before a string as a length. Its edit for the other orderings is wrong: no
            // string is below an empty one.
            if called(call).is_none() && (constant.kind() != N::Literal || queried.is_none()) {
                let not = (number == 0).then_some(not);
                empty(typed, n.range(), value, "comparison to empty slice", not, out);
            }
            continue;
        }
        if let Some(receiver) = queried.filter(|_| method_name(call) == Some("len"))
            && name(body.function) != Some("is_empty")
            && length_bound(body, constant) == Some(number.into())
            && typed.ty(receiver).is_some_and(|t| typed.has_is_empty(&t))
        {
            // The compiler expands a range expression. A named range keeps its original span.
            let mode = if unwrapped(receiver).kind() == N::Range {
                REVIEW
            } else {
                MACHINE
            };
            out.add(
                "clippy::len_zero",
                format!("length comparison to {}", if number == 0 { "zero" } else { "one" }),
                n.range(),
            )
            .replace(mode, format!("{not}{}.is_empty()", src(receiver)));
        }
    }
}

// The driver checks the literal after expansion. A block or an arithmetic expression can have the same value.
fn length_bound(body: &Body<'_>, constant: Node<'_>) -> Option<i128> {
    let constant = unwrapped(constant);
    if constant.kind() == N::Literal {
        return body.typed.integer(constant);
    }
    called(constant)?;
    let literal = unwrapped(body.krate.types.around(body.file, &constant.range()).next()?.1);
    (literal.kind() == N::Literal).then(|| numbers::value(literal))?
}

// Report `value`, which code compares with `""` or `[]`, when its type has `is_empty`. `not` is the operator before the
// call, and `None` when no call gives the result.
fn empty(typed: &Typed<'_>, span: Span, value: Node<'_>, message: &'static str, not: Option<&str>, out: &mut Output) {
    if typed.ty(value).is_some_and(|t| typed.has_is_empty(&t)) {
        let hit = out.add(EMPTY, message, span);
        if let Some(not) = not {
            let value = receiver(dereferenced(typed, value));
            hit.replace(MACHINE, format!("{not}{value}.is_empty()"));
        }
    }
}

/// The value of `true` or `false`, also in blocks.
pub(super) fn truth(n: Node<'_>) -> Option<bool> {
    match src(bare(unblocked(bare(n)))) {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

// The pinned `bool_comparison`. Another type can compare with `true` through `PartialEq<bool>`.
fn truths<'a>(body: &Body<'a>, n: Node<'a>, [a, o, b]: [Node<'a>; 3], out: &mut Output) {
    let typed = body.typed;
    let constants = (truth(a), truth(b));
    let boolean = |v| typed.ty(v).is_some_and(|ty| matches!(ty, Ty::Std("bool", _)));
    let known = |v, constant: Option<bool>| constant.is_some() || boolean(v);
    // A configuration can change the value of `cfg!`.
    if [a, b].iter().any(|v| called(bare(*v)) == Some("cfg"))
        || matches!(
            (src(o), constants),
            ("==" | "!=", (None, None)) | ("<=" | ">=", _) | (_, (Some(_), Some(_)))
        )
        || !known(a, constants.0)
        || !known(b, constants.1)
    {
        return;
    }
    let (value, constant, left) = match constants {
        (Some(constant), _) => (b, constant, true),
        (_, Some(constant)) => (a, constant, false),
        _ => {
            let [low, high] = if src(o) == "<" { [a, b] } else { [b, a] };
            let mut sides = [
                (low, Text::of(low, Some(typed)).not()),
                (high, Text::of(high, Some(typed))),
            ];
            sides.sort_by_key(|(side, _)| side.range().start);
            let [left, right] = sides.map(|(_, text)| match text {
                Text::Operation([_, _, operator, ..], _) if operator != "&" => text.enclosed(),
                text => text.to_string().into(),
            });
            out.add(
                "clippy::bool_comparison",
                "order comparisons between booleans can be simplified",
                n.range(),
            )
            .replace(MACHINE, format!("{left} & {right}"));
            return;
        }
    };
    let (negative, message) = match (src(o), constant, left) {
        ("==", true, _) => (false, "equality checks against true are unnecessary"),
        ("==", false, _) => (true, "equality checks against false can be replaced by a negation"),
        ("!=", true, _) => (true, "inequality checks against true can be replaced by a negation"),
        ("!=", false, _) => (false, "inequality checks against false are unnecessary"),
        ("<", false, true) | (">", false, false) => (false, "greater than checks against false are unnecessary"),
        ("<", true, false) | (">", true, true) => {
            (true, "less than comparison against true can be replaced by a negation")
        }
        _ => return,
    };
    let text = Text::of(value, Some(typed));
    let text = if negative { text.not() } else { text };
    // `(a || b) == true && c` must keep its groups. Clippy writes `a || b && c`.
    let conjunction = |p| binary(p).is_some_and(|[_, o, _]| src(o) == "&&");
    let grouped =
        matches!(text, Text::Operation([_, _, "||", ..], _)) && body.parents(n).next().is_some_and(conjunction);
    let text = if grouped {
        text.enclosed().into_owned()
    } else {
        text.to_string()
    };
    out.add("clippy::bool_comparison", message, n.range())
        .replace(MACHINE, text);
}

// The pinned `partialeq_to_none`: an `Option` or a reference to one against the literal `None`.
fn absent<'a>(body: &Body<'a>, n: Node<'a>, [a, o, b]: [Node<'a>; 3], out: &mut Output) {
    let typed = body.typed;
    let query = match src(o) {
        "==" => "is_none()",
        "!=" => "is_some()",
        _ => return,
    };
    let none = |v: Node<'_>| {
        let mut v = bare(v);
        while let Some((_, inner)) = prefix(v).filter(|(o, _)| o.starts_with('&')) {
            v = bare(inner);
        }
        typed.variant(v) == Some("None")
    };
    let value = match (none(a), none(b)) {
        (true, false) => b,
        (false, true) => a,
        _ => return,
    };
    if typed
        .ty(value)
        .is_some_and(|t| matches!(t.peeled(), Ty::Std("Option", _)))
    {
        let text = receiver(dereferenced(typed, value));
        out.add(
            "clippy::partialeq_to_none",
            "binary comparison to literal `Option::None`",
            body.span(n),
        )
        .replace(MACHINE, format!("{text}.{query}"));
    }
}
