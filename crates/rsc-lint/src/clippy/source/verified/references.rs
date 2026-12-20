//! The pinned `dereference` pass on the types of the crate: a borrow that the compiler removes again
//! (`needless_borrow`) and a dereference that it adds itself (`explicit_auto_deref`).

use rsc_analysis::{SelfKind, Ty, Typed};

use super::*;

const DEREFERENCED: &str = "this expression creates a reference which is immediately dereferenced by the compiler";
const BORROWED: &str = "this expression borrows a value the compiler would automatically borrow";

// The operator of a prefix expression and its operand.
fn prefix(n: Node<'_>) -> Option<(&str, Node<'_>)> {
    let operand = n.child_nodes().last().filter(|_| n.kind() == N::Prefix)?;
    Some((slice(n, n.range().start..operand.range().start).trim(), operand))
}

// The number of references around a type.
fn layers(ty: &Ty) -> usize {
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
/// The driver counts the dereferences that the compiler adds to `&x`. In an argument, a field value, a typed `let` or
/// a result, two of them make the borrow needless: `x` is a reference, and the stated type is a reference to a type
/// that is no reference and needs no inference. On the receiver of an inherent method with `&self` or `&mut self`,
/// one is enough. `&*x` and `*x` are needless where the stated type lets the compiler dereference by itself.
pub(super) fn check(typed: &Typed<'_, '_>, f: Node<'_>, n: Node<'_>, auto: bool, out: &mut Output) {
    let above = ancestors(f, n);
    let Some((head, mut operand)) = prefix(n) else { return };
    let chained = |p: &Node<'_>| prefix(*p).is_some_and(|(o, _)| matches!(o, "&" | "&mut" | "*"));
    if !matches!(head, "&" | "&mut" | "*") || above.last().is_some_and(chained) {
        return;
    }
    // The dereferences below the head, outermost first. The depth of the tree bounds the loop.
    let mut stars: Vec<Node<'_>> = if head == "*" { vec![n] } else { Vec::new() };
    while let Some(("*", next)) = prefix(operand) {
        stars.push(operand);
        operand = next;
    }
    // rustc gives a parenthesized expression the range of its parentheses.
    let wrapped = above
        .last()
        .copied()
        .filter(|p| p.kind() == N::Aggregate && src(*p).starts_with('(') && one(*p).is_some() && !word(*p, ","));
    let outer = wrapped.unwrap_or(n);
    let up = above
        .get(..above.len() - usize::from(wrapped.is_some()))
        .unwrap_or_default();
    let stated = typed.expected(outer);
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
        let sliced = matches!(&stated.ty, Ty::Ref(_, t) if matches!(**t, Ty::Slice(_)));
        let fires = if head == "*" {
            // An array behind two references does not unsize after the automatic dereference.
            first.is_ref() && !(sliced && matches!(last.peeled(), Ty::Array(_)) && layers(last) >= 2)
        } else {
            // `&*x` on a reference is a reborrow. A dereference that gives a reference is a needless borrow.
            let target = stars.first().and_then(|s| typed.ty(*s));
            (stars.len() > 1 || !first.is_ref())
                && target.is_some_and(|t| !t.is_ref() && !(sliced && matches!(t, Ty::Array(_))))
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
    if head == "*" || !stars.is_empty() {
        return;
    }
    let Some(ty) = typed.ty(operand) else { return };
    let references = layers(&ty);
    let receiver = match up {
        [.., call, member] => Some(*call).filter(|c| {
            let same = |r: Node<'_>| r.range() == outer.range();
            c.method_receiver().is_some_and(same) && first(*member).is_some_and(same)
        }),
        _ => None,
    };
    // The borrows that the edit removes after this one, and the message.
    let (message, mut removable) = if let Some(call) = receiver {
        let kind = method_name(call).and_then(|name| typed.inherent(&ty, name));
        if !matches!(kind, Some(SelfKind::Shared | SelfKind::Exclusive)) {
            return;
        }
        (if references == 0 { BORROWED } else { DEREFERENCED }, references)
    } else {
        let rigid = stated
            .is_some_and(|e| matches!(&e.ty, Ty::Ref(_, target) if !matches!(**target, Ty::Unknown | Ty::Ref(..))));
        if references == 0 || !rigid {
            return;
        }
        (DEREFERENCED, references - 1)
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

// An expression that needs no parentheses as a receiver or after a prefix operator.
fn atom(n: Node<'_>) -> bool {
    matches!(n.kind(), N::Path | N::Postfix | N::Literal | N::Aggregate)
}
