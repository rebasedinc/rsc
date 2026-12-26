//! The pinned rules on references and the types of the crate: a borrow that the compiler removes again
//! (`needless_borrow`) and a dereference that it adds itself (`explicit_auto_deref`).

use rsc_analysis::{SelfKind, Ty, Typed};

use super::*;

const DEREFERENCED: &str = "this expression creates a reference which is immediately dereferenced by the compiler";
const BORROWED: &str = "this expression borrows a value the compiler would automatically borrow";

// The operator of a prefix expression and its operand.
pub(super) fn prefix(n: Node<'_>) -> Option<(&str, Node<'_>)> {
    let operand = n.child_nodes().last().filter(|_| n.kind() == N::Prefix)?;
    Some((slice(n, n.range().start..operand.range().start).trim(), operand))
}

// The expression with the parentheses around it, and the nodes above them. rustc gives a parenthesized expression the
// range of its parentheses and no node of its own.
pub(super) fn enclosed<'a, 'b>(above: &'b [Node<'a>], n: Node<'a>) -> (Node<'a>, &'b [Node<'a>]) {
    let parentheses = above
        .iter()
        .rev()
        .take_while(|p| bare(**p).range() != p.range())
        .count();
    let (up, own) = above.split_at(above.len() - parentheses);
    (own.first().copied().unwrap_or(n), up)
}

/// The range of the expression `n` of `item` with the parentheses around it.
pub(super) fn spanned(item: Node<'_>, n: Node<'_>) -> Span {
    enclosed(&ancestors(item, n), n).0.range()
}

/// The number of references around a type.
pub(super) fn layers(ty: &Ty) -> usize {
    std::iter::successors(Some(ty), |t| match t {
        Ty::Ref(_, inner) => Some(&**inner),
        _ => None,
    })
    .count()
        - 1
}

/// Check the chain of `&` and `*` that starts at the prefix expression `n` of function `f`. With `auto`, report
/// `explicit_auto_deref`, else `needless_borrow`.
///
/// The driver counts the dereferences that the compiler adds to `&x`. Two of them make the borrow needless, and on the
/// receiver of an inherent method, one is enough. `&*x` and `*x` are needless where the stated type lets the compiler
/// dereference by itself.
pub(super) fn check(typed: &Typed<'_>, f: Node<'_>, n: Node<'_>, auto: bool, out: &mut Output) {
    let above = ancestors(f, n);
    let Some((head, value)) = prefix(n) else { return };
    let chained = |p: &Node<'_>| prefix(*p).is_some_and(|(o, _)| matches!(o, "&" | "&mut" | "*"));
    if !matches!(head, "&" | "&mut" | "*") || above.last().is_some_and(chained) {
        return;
    }
    // The dereferences below the head, outermost first. The depth of the tree bounds the loop.
    let mut operand = value;
    let mut stars: Vec<Node<'_>> = if head == "*" { vec![n] } else { Vec::new() };
    while let Some(("*", next)) = prefix(unwrapped(operand)) {
        stars.push(unwrapped(operand));
        operand = next;
    }
    let (outer, up) = enclosed(&above, n);
    let stated = typed.expected(outer);
    let raw = |t: &Ty| matches!(t, Ty::Std("*const" | "*mut", _));
    if auto {
        let Some(stated) = stated.filter(rsc_analysis::Expected::deref_stable) else {
            return;
        };
        // The type of the operand of each dereference.
        let operands: Option<Vec<Ty>> = stars
            .iter()
            .map(|s| prefix(*s).and_then(|(_, x)| typed.ty(x)))
            .collect();
        let Some(operands) = operands else { return };
        let (Some(first), Some(last)) = (operands.first(), operands.last()) else {
            return;
        };
        // The compiler never dereferences a raw pointer itself, nor the value of a block for a type with a size.
        let sized = matches!(&stated.ty, Ty::Ref(_, t) if typed.holds(t, "marker::Sized") != Some(false));
        if operands.iter().any(raw) || sized && blocklike(unwrapped(operand)) {
            return;
        }
        let sliced = matches!(&stated.ty, Ty::Ref(_, t) if matches!(**t, Ty::Slice(_)));
        let fires = if head == "*" {
            // An array behind two references does not unsize after the automatic dereference.
            first.is_ref() && !(sliced && matches!(last.peeled(), Ty::Array(..)) && layers(last) >= 2)
        } else {
            // `&*x` on a reference is a reborrow. A dereference that gives a reference is a needless borrow.
            let target = stars.first().and_then(|s| typed.ty(*s));
            (stars.len() > 1 || !first.is_ref())
                && target.is_some_and(|t| !t.is_ref() && !(sliced && matches!(t, Ty::Array(..))))
        };
        let lead = match (last.is_ref(), head) {
            (true, _) => "",
            (false, "&mut") => "&mut ",
            _ => "&",
        };
        if fires && (lead.is_empty() || atom(operand)) {
            out.add(
                "clippy::explicit_auto_deref",
                "deref which would be done by auto-deref",
                outer.range(),
            )
            .replace(MACHINE, format!("{lead}{}", src(operand)));
        }
        return;
    }
    // A borrow of the place behind a raw pointer stays, because rustc warns about one that it adds itself.
    let mut operand = value;
    if head == "*" || prefix(unwrapped(value)).is_some_and(|(o, p)| o == "*" && typed.ty(p).is_none_or(|t| raw(&t))) {
        return;
    }
    let Some((count, mutable)) = typed.dereferences(outer) else {
        return;
    };
    let same = |r: Node<'_>| r.range() == outer.range();
    let receiver = match up {
        [.., call, _] => Some(*call).filter(|c| c.method_receiver().is_some_and(same)),
        _ => None,
    };
    // The compiler borrows a receiver by itself. Another place needs one reference, or two where a new `&mut` of the
    // same value can move it. A method of a trait can select another method without the borrow.
    let needed = match receiver {
        Some(call) => {
            let Some(ty) = typed.ty(outer) else { return };
            if method_name(call).and_then(|name| typed.inherent(&ty, name)).is_none() {
                return;
            }
            1
        }
        None if mutable && !stated.is_some_and(|e| e.ty.is_ref()) => 3,
        None => 2,
    };
    let Some(mut removable) = count.checked_sub(needed) else {
        return;
    };
    let message = if (count, needed) == (1, 1) {
        BORROWED
    } else {
        DEREFERENCED
    };
    while let Some(("&" | "&mut", next)) = prefix(operand).filter(|_| removable > 0) {
        operand = next;
        removable -= 1;
    }
    // A receiver, an argument of a method and a field value bind tighter than a prefix or a binary expression.
    let tight = receiver.is_some()
        || up.last().is_some_and(|p| match p.kind() {
            N::Postfix => method_name(*p).is_some(),
            N::Aggregate => word(*p, "{"),
            _ => false,
        });
    let text = if tight && !atom(operand) {
        format!("({})", src(operand))
    } else {
        src(operand).to_owned()
    };
    out.add("clippy::needless_borrow", message, outer.range())
        .replace(MACHINE, text);
}

// As the pinned `is_block_like`. `?` and `.await` expand to a `match`.
fn blocklike(n: Node<'_>) -> bool {
    let holds = |words: &[&str]| words.iter().any(|w| word(n, w));
    match n.kind() {
        N::Block => true,
        N::Postfix => src(n).ends_with('?') || holds(&["await"]),
        N::Expression => holds(&["if", "match", "loop", "while", "for", "unsafe", "const"]),
        _ => false,
    }
}

/// The pinned `borrow_deref_ref` on the prefix expression `n` of function `f`: `&*x` of a shared reference `x`.
pub(super) fn reborrow(typed: &Typed<'_>, f: Node<'_>, n: Node<'_>, out: &mut Output) {
    let Some(("&", target)) = prefix(n) else { return };
    let Some(("*", value)) = prefix(unwrapped(target)) else {
        return;
    };
    let operand = unwrapped(value);
    let again = matches!(prefix(operand), Some(("*", _)));
    if again || !matches!(typed.ty(operand), Some(Ty::Ref(false, _))) {
        return;
    }
    let above = ancestors(f, n);
    let (outer, up) = enclosed(&above, n);
    let locals = typed.locals();
    let root = std::iter::successors(Some(operand), |v| base(*v).map(unwrapped)).last();
    let local = root
        .and_then(|r| locals.at(r.range().start))
        .and_then(|i| locals.get(i));
    // Without the reborrow, a closure keeps the borrow of a local that it captures, and `&mut` or `ref mut` gives access
    // to the reference itself.
    let captured = up.iter().rev().find(|p| closure(**p)).map(|c| c.range().start);
    let place = operand.kind() == N::Path || base(operand).is_some();
    let mutable = |at| slice(f, f.range().start..at).trim_end().ends_with("mut");
    let exclusive = match up.last().and_then(|p| prefix(*p)) {
        Some(("*", _)) => return,
        Some(("&mut", _)) => true,
        _ => up
            .last()
            .is_some_and(|p| child(*p, N::Pattern).is_some_and(|p| word(p, "ref"))),
    };
    let adjusted = typed.dereferences(n).is_some_and(|(_, mutable)| mutable);
    if local.is_some_and(|l| captured.is_some_and(|c| l.name.start < c) || adjusted && !mutable(l.name.start))
        || exclusive && place
        || typed.coerces(n).is_none()
    {
        return;
    }
    out.add(
        "clippy::borrow_deref_ref",
        "deref on an immutable reference",
        outer.range(),
    )
    .replace(MACHINE, src(value).to_owned());
}

/// The pinned `deref_addrof` on the prefix expression `n` of function or item `f`: `*&x`, also with `&mut` and with a
/// raw borrow. A list of elements stays, because `*&[a, b]` reads static memory.
///
/// A place in a union takes no implicit `DerefMut` of a `ManuallyDrop`. Where the expression takes one, the edit states
/// it. Where a later field or index takes one, the borrow stays. An unknown type in `unsafe` code gives no finding.
pub(super) fn deref_addrof(
    f: Node<'_>,
    typed: Option<&Typed<'_>>,
    n: Node<'_>,
    exports: Exports<'_>,
    out: &mut Output,
) {
    let (Some(borrow), above) = (prefix(n).filter(|(o, _)| *o == "*").map(|(_, v)| v), ancestors(f, n)) else {
        return;
    };
    let mut parts = std::iter::successors(Some(borrow), |v| Some(bare(*v)).filter(|b| b.range() != v.range()));
    let Some((_, target)) = parts.find_map(prefix).filter(|(o, _)| o.starts_with('&')) else {
        return;
    };
    let value = std::iter::successors(Some(target), |v| Some(bare(*v)).filter(|b| b.range() != v.range()))
        .last()
        .unwrap_or(target);
    if called(value).is_some() || (value.kind() == N::Aggregate && src(value).starts_with('[') && !word(value, ";")) {
        return;
    }
    let (outer, up) = enclosed(&above, n);
    let explicit = match in_union(typed, value, exports) {
        Some(false) => false,
        Some(true) => match typed
            .and_then(|t| Some((t, t.ty(value)?)))
            .and_then(|(t, ty)| implicit(t, &above, n, ty))
        {
            Some(None) => false,
            Some(Some(0)) => true,
            _ => return,
        },
        None if token(f, "unsafe").is_some() => return,
        None => false,
    };
    let operand = up
        .last()
        .is_some_and(|p| matches!(p.kind(), N::Prefix | N::Binary | N::Postfix));
    let text = match (explicit, outer.range() != n.range()) {
        (true, true) => format!("(*{})", src(target)),
        (true, false) => format!("*{}", src(target)),
        (false, true) => receiver(target).into_owned(),
        // The operator around the expression can bind tighter than the one in the target.
        (false, false) if operand => src(target).to_owned(),
        (false, false) => written(target).into_owned(),
    };
    out.add(
        "clippy::deref_addrof",
        "immediately dereferencing a reference",
        outer.range(),
    )
    .replace(MACHINE, text);
}

// The base of a field access or of an index.
fn base(n: Node<'_>) -> Option<Node<'_>> {
    let through =
        n.kind() == N::Postfix && (word(n, "[") || arg(n).is_some_and(|o| src(o) == ".") && !word(n, "await"));
    first(n).filter(|_| through)
}

// Whether a field or an index of the place reads a union. `None` when the type of a base is unknown.
fn in_union(typed: Option<&Typed<'_>>, place: Node<'_>, exports: Exports<'_>) -> Option<bool> {
    let mut known = true;
    for at in std::iter::successors(base(place), |at| base(bare(*at))) {
        let Some((typed, ty)) = typed.and_then(|t| Some((t, t.ty(at)?))) else {
            known = false;
            continue;
        };
        // The bound covers a type whose `Deref` target is the type itself.
        let mut targets =
            std::iter::successors(Some(ty), |t| Some(typed.deref(t)).filter(|t| *t != Ty::Unknown)).take(16);
        let union = |t: Ty| {
            exports
                .krate
                .types
                .declaration(&t)
                .is_some_and(|(_, item)| word(item, "union"))
        };
        if targets.any(union) {
            return Some(true);
        }
    }
    known.then_some(false)
}

// The number of fields and indexes after the expression `n` before the place takes an implicit `DerefMut` of a
// `ManuallyDrop`. The inner `None` stands for no such place, and the outer one for an unknown type or method.
fn implicit(typed: &Typed<'_>, above: &[Node<'_>], n: Node<'_>, ty: Ty) -> Option<Option<usize>> {
    let (mut at, mut ty, mut found, mut depth) = (n, Some(ty), None, 0);
    let mut parents = above.iter().rev().copied().peekable();
    while let Some(parent) = parents.next() {
        if bare(parent).range() != parent.range() {
            at = parent;
            continue;
        }
        let held = matches!(ty, Some(Ty::Std("ManuallyDrop", _)));
        if let Some(call) = parents
            .peek()
            .filter(|c| c.method_receiver().is_some_and(|r| r.range() == at.range()))
        {
            let kind = typed.inherent(ty.as_ref()?, method_name(*call)?)?;
            found = found.or_else(|| held.then_some(depth));
            return Some(found.filter(|_| kind == SelfKind::Exclusive));
        }
        if base(parent).is_none_or(|b| b.range() != at.range()) {
            let written = match binary(parent) {
                Some([to, operator, _]) => to.range() == at.range() && equal::assigns(operator),
                None => prefix(parent).is_some_and(|(o, _)| o.starts_with('&') && o.ends_with("mut")),
            };
            return Some(found.filter(|_| written));
        }
        found = found.or_else(|| held.then_some(depth));
        if ty.is_none() && found.is_none() {
            return None;
        }
        (at, ty, depth) = (parent, typed.ty(parent), depth + 1);
    }
    Some(None)
}

// An expression that needs no parentheses as a receiver or after a prefix operator.
fn atom(n: Node<'_>) -> bool {
    matches!(n.kind(), N::Path | N::Postfix | N::Literal | N::Aggregate)
}
