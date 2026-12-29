//! The rules on an assignment.

use super::comparisons::operands;
use super::*;

/// The operators whose operands can change places, on primitive types.
fn commutes(sign: &str) -> bool {
    matches!(sign, "+" | "*" | "&&" | "||" | "&" | "|" | "^")
}

/// The left side of an assignment is a place. The compiler turns a destructuring assignment such as `(a, b) = (a, b)`
/// or `E::V = E::V` into a `let` with a pattern, so the pinned rules see no assignment.
fn assignable(n: Node<'_>) -> bool {
    let n = unwrapped(n);
    match n.kind() {
        N::Path => {
            let name = leaf(n).unwrap_or_default();
            name != "_" && !(name.starts_with(char::is_uppercase) && name.contains(char::is_lowercase))
        }
        N::Postfix => !src(n).ends_with(')'),
        N::Prefix => true,
        _ => false,
    }
}

pub(super) fn assigned<'a>(body: &Body<'a>, o: &Operation<'a>, out: &mut Output) {
    if !assignable(o.left) {
        return;
    }
    if let Some((sign, other)) = operated(body, o) {
        out.add(
            "clippy::assign_op_pattern",
            "manual implementation of an assign operation",
            body.span(o.node),
        )
        .replace(MACHINE, format!("{} {sign}= {}", src(o.left), src(other)));
    }
    if equal::typed(body, o.left, o.right) {
        let message = format!("self-assignment of `{}` to `{}`", src(o.right), src(o.left));
        out.add("clippy::self_assignment", message, body.span(o.node));
    }
    if let Some(name) = emptied(body, o) {
        out.add(
            "clippy::new_instead_of_clear",
            "assigning a new empty collection",
            body.span(o.node),
        )
        .replace(REVIEW, format!("{name}.clear()"));
    }
}

/// The pinned `assign_op_pattern`: the operator and the other operand of `a = a + b`.
fn operated<'a>(body: &Body<'a>, o: &Operation<'a>) -> Option<(&'a str, Node<'a>)> {
    let value = unwrapped(o.right);
    let [a, sign, b] = binary(value)?;
    let sign = src(sign);
    let path = operation(sign).filter(|path| path.starts_with("ops::"))?;
    let equal = |n| equal::typed(body, o.left, n);
    let primitive = || body.typed.number(o.left).is_some() || body.standard(o.left) == Some("bool");
    let other = if equal(a) {
        b
    } else if commutes(sign) && equal(b) && primitive() {
        a
    } else {
        return None;
    };
    // The value holds the target once, outside closures. A macro group of tokens can hold it too.
    let base = o
        .left
        .tokens()
        .find(|(k, _)| matches!(k, Kind::Ident | Kind::Keyword))
        .map(|(_, r)| slice(o.left, r))?;
    let closures: Vec<_> = value.descendants().filter(|n| closure(*n)).map(|n| n.range()).collect();
    let open = |n: &Node<'a>| {
        let held = |r: &Span| r.start <= n.range().start && n.range().end <= r.end;
        bare(*n).range() == n.range() && !closures.iter().any(held)
    };
    let mut uses = value.descendants().filter(open).filter(|n| equal(*n));
    if uses.nth(1).is_some() || nodes(value, N::TokenTree).any(|g| opaque(g) && token(g, base).is_some()) {
        return None;
    }
    let Krate { types, facts, .. } = body.krate;
    let path = format!("{path}Assign");
    let [own, to] = operands(body, [o.left, other])?;
    let around = body.cx.parents(body.function).next();
    let inside = around.is_some_and(|i| types.of_trait(body.file, i, &path));
    let plain = |ty: &Ty| matches!(ty.peeled(), Ty::Std(name, _) if INTEGERS.contains(name) || matches!(*name, "bool" | "f32" | "f64"));
    // An index of a type of the library borrows the target, and the other operand can borrow it as well.
    let borrows = !(plain(&own) && plain(&to)) && src(o.left).contains(['[', '*']) && token(other, base).is_some();
    // Only an unstable feature lets an operator of the crate run in a constant.
    let in_impl = around.is_some_and(|i| form(i) == Form::Impl && word(i, "const"));
    let allowed = body.constant(o.node).is_none() && (!in_impl || primitive())
        || facts.feature("const_ops") && {
            let all = types.implementations(&to, &path);
            !all.is_empty() && all.iter().all(|(_, i)| word(*i, "const"))
        };
    let fits = body.typed.operates(&own, &path, &to) == Some(true);
    (fits && allowed && !inside && !borrows).then_some((sign, other))
}

/// The pinned `new_instead_of_clear`: the local of `v = Vec::new()`.
fn emptied<'a>(body: &Body<'a>, o: &Operation<'a>) -> Option<&'a str> {
    let value = unwrapped(o.right);
    let empty = if called(value) == Some("vec") {
        let group = child(value, N::TokenTree)?;
        let mut parts = group.child_nodes();
        match (parts.next(), parts.next()) {
            (None, _) => true,
            (_, Some(count)) => word(group, ";") && body.typed.value(count) == Some(0) && count.kind() == N::Literal,
            _ => false,
        }
    } else {
        let path = first(value).filter(|p| src(value).ends_with(')') && p.kind() == N::Path && arg(value).is_none())?;
        let owner = match body.typed.qualifier(path) {
            Ty::Std(owner, _) => owner,
            _ => return None,
        };
        let names = defaults::words(path);
        let collection = matches!(
            owner,
            "Vec"
                | "HashMap"
                | "HashSet"
                | "VecDeque"
                | "BinaryHeap"
                | "BTreeMap"
                | "BTreeSet"
                | "LinkedList"
                | "String"
        );
        // The type before `new` can state the arguments of the collection, also through an alias.
        collection && matches!(names[..], [.., own, "new"] if own == owner) && child(path, N::Generics).is_none()
    };
    let local = dereferenced(body.typed, o.left);
    let locals = body.typed.locals();
    let named = locals.get(locals.at(local.range().start).filter(|_| empty && identifier(local))?)?;
    // A parameter and a binding of a pattern have a value from the start.
    let declared = slice(body.function, body.function.range().start..named.name.start).trim_end();
    let bound = named.value.is_some() || !declared.trim_end_matches("mut").trim_end().ends_with("let");
    bound.then(|| src(local))
}

/// The rules on `a op= b`.
pub(super) fn compound<'a>(body: &Body<'a>, o: &Operation<'a>, out: &mut Output) {
    arithmetic::decimal(
        body,
        &Operation {
            sign: o.sign.trim_end_matches('='),
            ..*o
        },
        out,
    );
    misplaced(body, o, out);
    arithmetic::remainder(body, o, out);
    arithmetic::divided(body, o, out);
}

/// The pinned `misrefactored_assign_op`: `a += a + 1`.
fn misplaced<'a>(body: &Body<'a>, o: &Operation<'a>, out: &mut Output) {
    let value = unwrapped(o.right);
    let Some([a, sign, b]) = binary(value).filter(|[_, s, _]| o.sign.strip_suffix('=') == Some(src(*s))) else {
        return;
    };
    let sign = src(sign);
    let equal = |n| equal::typed(body, o.left, n);
    let other = if equal(a) {
        b
    } else if commutes(sign) && equal(b) {
        a
    } else {
        return;
    };
    let target = src(o.left);
    // The value keeps its parentheses where the operator does not join from both sides.
    let value = if matches!(sign, "+" | "*" | "&" | "|" | "^") {
        written(o.right)
    } else {
        receiver(o.right)
    };
    out.add(
        "clippy::misrefactored_assign_op",
        "variable appears on both sides of an assignment operation",
        body.span(o.node),
    )
    .alternatives(
        REVIEW,
        vec![
            (body.span(o.node), format!("{target} {sign}= {}", src(other))),
            (body.span(o.node), format!("{target} = {target} {sign} {value}")),
        ],
    );
}
