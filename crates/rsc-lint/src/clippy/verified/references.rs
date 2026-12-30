//! The pinned rules on references and the types of the crate: a borrow that the compiler removes again
//! (`needless_borrow`), a borrow that the callee does not need (`needless_borrows_for_generic_args`) and a dereference
//! that the compiler adds itself (`explicit_auto_deref`).

use rsc_analysis::{SelfKind, Ty, Typed};

use super::*;

pub(super) const ROWS: &[Row] = &[
    Row(
        "explicit_auto_deref",
        Check::Body(&[Form::Prefix], |body, n, out| check(body, n, true, out)),
    ),
    Row(
        "needless_borrow",
        Check::Body(&[Form::Prefix], |body, n, out| check(body, n, false, out)),
    ),
    Row(
        "needless_borrows_for_generic_args",
        Check::Body(&[Form::Prefix], borrowed_argument),
    ),
    Row("borrow_deref_ref", Check::Body(&[Form::Prefix], reborrow)),
    Row("deref_addrof", Check::Node(&[Form::Prefix], deref_addrof)),
];

const DEREFERENCED: &str = "this expression creates a reference which is immediately dereferenced by the compiler";
const BORROWED: &str = "this expression borrows a value the compiler would automatically borrow";

// The operator of a prefix expression and its operand.
pub(super) fn prefix(n: Node<'_>) -> Option<(&str, Node<'_>)> {
    let operand = n.child_nodes().last().filter(|_| n.kind() == N::Prefix)?;
    Some((slice(n, n.range().start..operand.range().start).trim(), operand))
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

/// Check the chain of `&` and `*` that starts at a prefix expression. With `auto`, report
/// `explicit_auto_deref`, else `needless_borrow`.
///
/// The driver counts the dereferences that the compiler adds to `&x`. Two of them make the borrow needless, and on the
/// receiver of an inherent method, one is enough. `&*x` and `*x` are needless where the stated type lets the compiler
/// dereference by itself.
fn check<'a>(body: &Body<'a>, n: Node<'a>, auto: bool, out: &mut Output) {
    let typed = body.typed;
    let Some((head, value)) = prefix(n) else { return };
    let chained = |p| prefix(p).is_some_and(|(o, _)| matches!(o, "&" | "&mut" | "*"));
    // The driver reads no borrow and no dereference that the rules of a macro use directly.
    if !matches!(head, "&" | "&mut" | "*")
        || body.parents(n).next().is_some_and(chained)
        || body.around(n).next().is_some_and(|p| p.kind() == N::Argument)
    {
        return;
    }
    // The dereferences below the head, outermost first. The depth of the tree bounds the loop.
    let mut operand = value;
    let mut stars: Vec<Node<'_>> = if head == "*" { vec![n] } else { Vec::new() };
    while let Some(("*", next)) = prefix(unwrapped(operand)) {
        stars.push(unwrapped(operand));
        operand = next;
    }
    let outer = body.enclosed(n);
    let parent = body.parents(outer).next();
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
    let call = body.parents(outer).nth(1);
    let receiver = call.filter(|c| c.method_receiver().is_some_and(|r| r.range() == outer.range()));
    // The compiler borrows a receiver by itself. Another place needs one reference, or two where a new `&mut` of the
    // same value can move it.
    // Removing the last reference can select a different method that takes `self`.
    let auto_borrow = receiver.and_then(|call| {
        let ty = typed.ty(outer)?;
        let name = method_name(call)?;
        let selected = typed.method(&ty, name)?;
        Some(typed.borrows_receiver(call)? && (selected.inherent || typed.method(ty.peeled(), name)? == selected))
    });
    let needed = match auto_borrow {
        Some(true) => 1,
        _ if mutable && !stated.is_some_and(|e| e.ty.is_ref()) => 3,
        _ => 2,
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
        || parent.is_some_and(|p| match p.kind() {
            N::Postfix => method_name(p).is_some(),
            N::Aggregate => word(p, "{"),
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

/// The pinned `needless_borrows_for_generic_args`: the callee of `f(&x)` takes `x` too, and the call leaves the code its
/// value, because `x` is a copy or the result of another call.
fn borrowed_argument<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let typed = body.typed;
    let calls = |n: Node<'_>| n.kind() == N::Postfix && src(n).ends_with(')');
    let function = body.parents(n).next().filter(|p| calls(*p)).and_then(first);
    // The written arguments of the function can name the type of the reference.
    if function.is_none_or(|f| f.range() == n.range() || src(f).ends_with('>')) {
        return;
    }
    let mut value = n;
    while let Some(("&" | "&mut", next)) = prefix(value) {
        let Some(ty) = typed.ty(next) else { break };
        let inner = unwrapped(next);
        let macros = &body.krate.types;
        let made = calls(inner)
            || called(inner).is_some_and(|name| matches!(name, "format" | "vec") && !macros.defines_macro(name));
        // A value with a `Drop` keeps its fields.
        let kept = base(inner).filter(|_| !word(inner, "[")).is_some_and(|holder| {
            let holder = typed.ty(holder);
            holder.is_none_or(|ty| typed.holds(&ty, "ops::Drop") != Some(false))
        });
        // An array is an iterator since Rust 1.53.
        let early = matches!(ty, Ty::Array(..)) && body.minor < 53;
        if kept || early || !(made || typed.copy(&ty)) || !typed.takes(n, &ty) {
            break;
        }
        value = next;
    }
    if value.range() != n.range() {
        out.add(
            "clippy::needless_borrows_for_generic_args",
            "the borrowed expression implements the required traits",
            n.range(),
        )
        .replace(MACHINE, src(value).to_owned());
    }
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

/// The pinned `borrow_deref_ref`: `&*x` of a shared reference `x`.
fn reborrow<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let typed = body.typed;
    let Some(("&", target)) = prefix(n) else { return };
    let Some(("*", value)) = prefix(unwrapped(target)) else {
        return;
    };
    let operand = unwrapped(value);
    if matches!(prefix(operand), Some(("*", _))) {
        return;
    }
    let Some(Ty::Ref(false, inner)) = typed.ty(operand) else {
        return;
    };
    let outer = body.enclosed(n);
    let parent = body.parents(outer).next();
    let locals = typed.locals();
    let root = std::iter::successors(Some(operand), |v| base(*v).map(unwrapped)).last();
    let local = root
        .and_then(|r| locals.at(r.range().start))
        .and_then(|i| locals.get(i));
    // Without the reborrow, a closure keeps the borrow of a local that it captures, and `&mut` or `ref mut` gives access
    // to the reference itself.
    let captured = body.parents(outer).find(|p| closure(*p)).map(|c| c.range().start);
    let exclusive = match parent {
        None => false,
        Some(p) => match prefix(p) {
            Some(("*", _)) if body.on("clippy::deref_addrof", p.range().start) => return,
            Some(("&mut", _)) => operand.kind() == N::Path || base(operand).is_some(),
            _ => {
                child(p, N::Pattern).is_some_and(|pat| pat.descendants().any(|b| word(b, "ref") && word(b, "mut")))
                    && addressable(body, operand) != Some(false)
            }
        },
    };
    let adjusted = typed.dereferences(n).is_some_and(|(_, mutable)| mutable);
    if local.is_some_and(|l| {
        captured.is_some_and(|c| l.name.start < c) || adjusted && body.binding_mutable(&l.name) != Some(true)
    }) || exclusive
        || typed.coerces(n).is_none()
    {
        return;
    }
    let hit = out.add(
        "clippy::borrow_deref_ref",
        "deref on an immutable reference",
        outer.range(),
    );
    let text = src(value);
    if typed.holds(&inner, "ops::Deref") == Some(true) {
        hit.alternatives = true;
        hit.finding.edits = vec![
            (outer.range(), MACHINE, text.to_owned()),
            (outer.range(), REVIEW, format!("&**{text}")),
        ];
    } else {
        hit.replace(MACHINE, text);
    }
}

/// The pinned `deref_addrof`: `*&x`, also with `&mut` and with a raw borrow. A list of elements stays, because `*&[a, b]` reads static memory.
///
/// A place in a union takes no implicit `DerefMut` of a `ManuallyDrop`. Where the expression takes one, the edit states
/// it. Where a later field or index takes one, the borrow stays. An unknown type in `unsafe` code gives no finding.
fn deref_addrof<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let (Some(item), Some(("*", borrow))) = (cx.item, prefix(n)) else {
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
    let typed = cx.typed(item);
    let outer = cx.enclosed(n);
    let explicit = match in_union(typed, value, cx) {
        Some(false) => false,
        Some(true) => match typed
            .and_then(|t| Some((t, t.ty(value)?)))
            .and_then(|(t, ty)| implicit(t, cx, n, ty))
        {
            Some(None) => false,
            Some(Some(0)) => true,
            _ => return,
        },
        None if token(item, "unsafe").is_some() => return,
        None => false,
    };
    let operand = cx
        .parents(outer)
        .next()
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

/// Whether an expression names a place. A field of a temporary stays temporary unless its base is dereferenced.
pub(super) fn addressable<'a>(body: &Body<'a>, n: Node<'a>) -> Option<bool> {
    let mut at = unwrapped(n);
    while let Some(parent) = base(at) {
        at = unwrapped(parent);
        if body.typed.dereferences(at).is_some_and(|(count, _)| count > 0) || body.typed.ty(at)?.is_ref() {
            return Some(true);
        }
    }
    if at.kind() == N::Path {
        if src(at) == "self" || body.declaration(at).is_some() {
            return Some(true);
        }
        let rsc_resolve::Named::Local(file, start) = body.typed.named(at.range().start, &defaults::words(at), true)?
        else {
            return None;
        };
        return Some(word(body.definition(file, start)?, "static"));
    }
    Some(matches!(prefix(at), Some(("*", _))))
}

// Whether a field or an index of the place reads a union. `None` when the type of a base is unknown.
fn in_union(typed: Option<&Typed<'_>>, place: Node<'_>, cx: &Cx<'_>) -> Option<bool> {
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
            cx.krate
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
fn implicit(typed: &Typed<'_>, cx: &Cx<'_>, n: Node<'_>, ty: Ty) -> Option<Option<usize>> {
    let (mut at, mut ty, mut found, mut depth) = (n, Some(ty), None, 0);
    let mut parents = cx.parents(n).peekable();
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
