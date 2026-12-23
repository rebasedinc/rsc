//! `redundant_pattern_matching`: a pattern that only asks which variant a value has, which a method answers, and a
//! pattern `true` or `false` in the place of a condition.

use super::*;
use temporaries::Kept;

/// A variant and the method that asks for it.
struct Variant {
    name: &'static str,
    /// The path in the standard library. The prelude holds the variants without one.
    path: &'static str,
    method: &'static str,
}

const fn variant(name: &'static str, path: &'static str, method: &'static str) -> Variant {
    Variant { name, path, method }
}

/// The two variants of each type.
const PAIRS: [[Variant; 2]; 4] = [
    [variant("Ok", "", "is_ok()"), variant("Err", "", "is_err()")],
    [variant("Some", "", "is_some()"), variant("None", "", "is_none()")],
    [
        variant("Ready", "task::Poll::Ready", "is_ready()"),
        variant("Pending", "task::Poll::Pending", "is_pending()"),
    ],
    [
        variant("V4", "net::IpAddr::V4", "is_ipv4()"),
        variant("V6", "net::IpAddr::V6", "is_ipv6()"),
    ],
];

/// The variant that a path names, and the other variant of its type.
fn named<'a>(body: &Body<'_, '_, 'a>, path: Node<'a>) -> Option<[&'static Variant; 2]> {
    let name = leaf(path)?;
    let [a, b] = PAIRS.iter().find(|pair| pair.iter().any(|v| v.name == name))?;
    let pair = if a.name == name { [a, b] } else { [b, a] };
    let found = match pair[0].path {
        "" => body.typed.variant(path) == Some(name),
        whole => body.foreign(path, whole),
    };
    found.then_some(pair)
}

/// The value without the reference that a method call adds again. The compiler drops the parentheses around a macro call.
fn viewed<'a>(value: Node<'a>, operators: &[&str]) -> Node<'a> {
    let own = unwrapped(value);
    let inner = prefix(own).filter(|(operator, _)| operators.contains(operator));
    let plain = if called(own).is_some() { own } else { value };
    inner.map_or(plain, |(_, inner)| inner)
}

/// An arm with the body `true` or `false`.
pub(super) struct Side<'a> {
    pub(super) pattern: Node<'a>,
    /// The condition of the guard.
    pub(super) guard: Option<Node<'a>>,
    pub(super) value: bool,
}

/// Check a `match` with the bodies `true` and `false`, or a call of `matches!`, which has no second pattern.
pub(super) fn matched<'a>(
    body: &Body<'_, '_, 'a>,
    n: Node<'a>,
    value: Node<'a>,
    (first, second): (&Side<'a>, Option<&Side<'a>>),
    out: &mut Output,
) {
    // The path of a variant whose value the pattern does not read.
    let asked = |pattern: Node<'a>| match shape(pattern) {
        Shape::Variant(path, parts) => {
            matches!(parts.as_slice(), [part] if matches!(shape(*part), Shape::Wild)).then_some(path)
        }
        Shape::Path(path) => Some(path),
        _ => None,
    };
    let Some((path, [own, other])) = asked(first.pattern).and_then(|p| Some((p, named(body, p)?))) else {
        return;
    };
    let both = match second.map(|s| (s, shape(s.pattern))) {
        // The pinned rule reads the first name of the path only.
        None | Some((_, Shape::Wild)) => defaults::words(path).first() == Some(&own.name),
        Some((s, _)) => asked(s.pattern)
            .and_then(|p| named(body, p))
            .is_some_and(|[v, _]| v.name == other.name),
    };
    // The value of the other variant can come from the guard: `Some(_) if test => false, _ => true`.
    if !both || !first.value && first.guard.is_some() {
        return;
    }
    let method = if first.value { own.method } else { other.method };
    let guard = first.guard.filter(|_| first.value);
    if guard.is_some_and(|g| {
        g.descendants_pruned(|k| k == N::Item)
            .any(|p| matches!(p.kind(), N::Let | N::LetChain))
    }) {
        return;
    }
    let mut text = format!("{}.{method}", receiver(viewed(value, &["&", "&mut"])));
    if let Some(guard) = guard {
        text = format!("{text} && {}", receiver(guard));
        // The value of the call goes into an operator that binds tighter than `&&`.
        let tight = body.around(n).next().is_some_and(|p| match p.kind() {
            N::Binary => binary(p)
                .is_some_and(|[_, o, _]| !matches!(src(o), "&&" | "||") && (src(o) == "as" || !equal::assigns(o))),
            N::Prefix => true,
            N::Postfix => first_of(p, n) && !src(p).ends_with(')'),
            _ => false,
        });
        if tight {
            text = format!("({text})");
        }
    }
    let span = if second.is_some() { body.span(n) } else { n.range() };
    out.add(REDUNDANT, "redundant pattern matching", span)
        .replace(MACHINE, text);
}

fn first_of(parent: Node<'_>, n: Node<'_>) -> bool {
    first(parent).is_some_and(|c| unwrapped(c).range() == n.range())
}

/// Check the pattern of `matches!(value, true)`.
pub(super) fn constant(call: Node<'_>, value: Node<'_>, pattern: Node<'_>, out: &mut Output) {
    condition(value, pattern, call.range(), "matches!", out);
}

fn condition(value: Node<'_>, pattern: Node<'_>, span: Span, form: &str, out: &mut Output) -> bool {
    let Some(yes) = boolean(src(held(pattern))) else {
        return false;
    };
    let text = Text::of(value, None);
    let text = if yes { text } else { Text::Not(Box::new(text)) };
    out.add(REDUNDANT, format!("using `{form}` to pattern match a bool"), span)
        .replace(MACHINE, text.to_string());
    true
}

/// Check the `let` of an `if` or a `while`.
pub(super) fn tested<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, test: Node<'a>, out: &mut Output) {
    let (Some(pattern), Some(value)) = (first(test), arg(test)) else {
        return;
    };
    if condition(value, pattern, test.range(), "if let", out) {
        return;
    }
    let pattern = held(pattern);
    let own = match shape(pattern) {
        Shape::Reference(inner) => shape(inner),
        own => own,
    };
    let (path, empty) = match own {
        Shape::Variant(path, parts) => match parts.first().map(|p| shape(*p)) {
            Some(Shape::Wild) => (path, false),
            Some(Shape::Rest) if parts.len() == 1 => (path, false),
            _ => return,
        },
        Shape::Path(path) => (path, true),
        _ => return,
    };
    let Some([variant, _]) = named(body, path) else { return };
    let looped = word(n, "while");
    let typed = body.typed;
    // `while_let_on_iterator` reports the loop.
    if looped
        && let Some(receiver) = method(unwrapped(value), "next")
        && arg(unwrapped(value)).is_none()
        && typed
            .ty(receiver)
            .and_then(|ty| typed.method(&ty, "next"))
            .is_none_or(|m| !m.inherent)
    {
        return;
    }
    // The last expression of a block drops its value after the locals of the block.
    let whole = child(n, N::Block).is_some_and(|b| n.child_nodes().last().is_some_and(|l| l.range() != b.range()))
        || !looped
            && body
                .around(n)
                .nth(1)
                .is_some_and(|b| b.kind() == N::Block && result(b).is_some_and(|v| v.range() == n.range()));
    let ordered = if empty && !whole || variant.path.starts_with("net::") {
        Some(false)
    } else {
        // The type of `Ready(x)` holds only the type of `x`.
        let ready = first(unwrapped(value)).is_some_and(|p| body.foreign(p, "task::Poll::Ready"));
        let held = arg(unwrapped(value)).filter(|_| ready).unwrap_or(value);
        let own = typed.ty(held);
        let part = match (&own, variant.name) {
            (Some(Ty::Std("Result", args)), "Ok") if !whole => args.first(),
            (Some(Ty::Std("Result", args)), "Err") if !whole => args.get(1),
            (own, _) => own.as_ref(),
        };
        let known = part.and_then(|ty| typed.ordered_drop(ty));
        known.or_else(|| temporaries::numeric(typed, held).then_some(false))
    };
    let kept = || temporaries::kept(typed, value, Kept::Ordered);
    let mode = if ordered == Some(false) && kept() == Some(false) {
        MACHINE
    } else {
        REVIEW
    };
    let keyword = if looped { "while" } else { "if" };
    let text = receiver(viewed(value, &["&", "&mut", "*"]));
    out.add(REDUNDANT, "redundant pattern matching", pattern.range()).edit(
        n.range().start..test.range().end,
        mode,
        format!("{keyword} {text}.{}", variant.method),
    );
}
