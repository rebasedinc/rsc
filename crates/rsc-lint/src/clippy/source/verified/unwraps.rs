//! The pinned `unnecessary_unwrap` and `panicking_unwrap`: a call of `unwrap`, `expect` or `unwrap_err` on a local, or on a
//! field of a local, in a branch of an `if` that checks the variant of the same place. The place must keep its value
//! between the check and the call. The parser limits the depth of a tree, so the recursion has a bound.

use super::*;
use rsc_analysis::{SelfKind, Ty, Typed};

/// The methods of `Option` and `Result` that take `&mut self`. The pinned rule does not count `as_mut`.
const EXCLUSIVE: [&str; 11] = [
    "as_deref_mut",
    "as_mut_slice",
    "get_or_insert",
    "get_or_insert_default",
    "get_or_insert_with",
    "get_or_try_insert_with",
    "insert",
    "iter_mut",
    "replace",
    "take",
    "take_if",
];

/// The macros of the crate `log`, which only read their arguments.
const LOGS: [&str; 6] = ["debug", "error", "info", "log", "trace", "warn"];

/// A check such as `x.is_some()` that holds in a branch.
struct Check<'a> {
    /// The local or its field.
    place: Node<'a>,
    call: Node<'a>,
    /// The start of the `if` when the check is its entire condition.
    whole: Option<usize>,
    /// The place holds `Some` or `Ok` in the branch.
    safe: bool,
    /// The branch follows `else`.
    inverted: bool,
    branch: Node<'a>,
}

pub(super) fn run(root: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    for f in nodes(root, N::Item).filter(|n| function(*n)) {
        let Some(body) = child(f, N::Block) else { continue };
        let text = src(body);
        let named = |words: &[&str]| words.iter().any(|w| text.contains(w));
        if named(&[".is_some(", ".is_none(", ".is_ok(", ".is_err("])
            && named(&[".unwrap", ".expect("])
            && let Some(typed) = exports.typed(f)
        {
            for n in body.child_nodes() {
                visit(n, &typed, &mut Vec::new(), out);
            }
        }
    }
}

fn visit<'a>(n: Node<'a>, typed: &Typed<'_, '_>, checks: &mut Vec<Check<'a>>, out: &mut Output) {
    // The driver reads each item and each closure on its own.
    if n.kind() == N::Item {
        return;
    }
    if closure(n) {
        for c in n.child_nodes() {
            visit(c, typed, &mut Vec::new(), out);
        }
        return;
    }
    if let Some((test, yes, no)) = branches(n) {
        visit(test, typed, checks, out);
        for (branch, inverted) in [(Some(yes), false), (no, true)] {
            let Some(branch) = branch else { continue };
            let before = checks.len();
            collect(test, inverted, (branch, inverted), Some(n.range().start), typed, checks);
            let mut at = 0;
            checks.retain(|c| {
                at += 1;
                at <= before || !(mutated(test, c.place, typed) || mutated(branch, c.place, typed))
            });
            // The pinned visitor reads the parts of an `else if`, but not its check.
            if branches(branch).is_some() {
                for part in branch.child_nodes() {
                    visit(part, typed, checks, out);
                }
            } else {
                visit(branch, typed, checks, out);
            }
            checks.truncate(before);
        }
        return;
    }
    report(n, typed, checks, out);
    for c in n.child_nodes() {
        visit(c, typed, checks, out);
    }
}

// The checks that hold when the condition is true, or false with `invert`.
fn collect<'a>(
    test: Node<'a>,
    invert: bool,
    (branch, inverted): (Node<'a>, bool),
    whole: Option<usize>,
    typed: &Typed<'_, '_>,
    found: &mut Vec<Check<'a>>,
) {
    let test = bare(test);
    let mut parts = test.child_nodes();
    if matches!(test.kind(), N::Binary | N::LetChain)
        && let (Some(a), Some(o), Some(b)) = (parts.next(), parts.next(), parts.next())
    {
        if matches!((invert, src(o)), (false, "&&" | "&") | (true, "||" | "|")) {
            collect(a, invert, (branch, inverted), None, typed, found);
            collect(b, invert, (branch, inverted), None, typed, found);
        }
    } else if test.kind() == N::Prefix
        && src(test).starts_with('!')
        && let Some(v) = arg(test)
    {
        collect(v, !invert, (branch, inverted), None, typed, found);
    } else if let Some(name) = method_name(test)
        && let Some((owner, holds)) = match name {
            "is_some" => Some(("Option", true)),
            "is_none" => Some(("Option", false)),
            "is_ok" => Some(("Result", true)),
            "is_err" => Some(("Result", false)),
            _ => None,
        }
        && arg(test).is_none()
        && let Some(at) = test.method_receiver()
        && local(at, typed)
        && matches!(typed.ty(at), Some(Ty::Std(name, _)) if name == owner)
    {
        found.push(Check {
            place: at,
            call: test,
            whole,
            safe: holds != invert,
            inverted,
            branch,
        });
    }
}

// A local or a field of a local. A static and the result of a call have another value at each use.
fn local(n: Node<'_>, typed: &Typed<'_, '_>) -> bool {
    place(n) && (src(n).split('.').next() == Some("self") || typed.locals().at(n.range().start).is_some())
}

fn report(n: Node<'_>, typed: &Typed<'_, '_>, checks: &[Check<'_>], out: &mut Output) {
    let Some(name @ ("unwrap" | "expect" | "unwrap_err")) = method_name(n) else {
        return;
    };
    let Some(receiver) = n.method_receiver() else { return };
    let (value, borrow) = match (method_name(receiver), receiver.method_receiver()) {
        (Some("as_ref"), Some(v)) if arg(receiver).is_none() => (v, "&"),
        (Some("as_mut"), Some(v)) if arg(receiver).is_none() => (v, "&mut "),
        _ => (receiver, ""),
    };
    let same = |c: &&Check<'_>| {
        let locals = typed.locals();
        src(c.place) == src(value) && locals.at(c.place.range().start) == locals.at(value.range().start)
    };
    let Some(check) = checks.iter().find(same) else { return };
    let wants = name != "unwrap_err";
    if wants != check.safe {
        out.add(
            "clippy::panicking_unwrap",
            format!("this call to `{name}()` will always panic"),
            n.range(),
        )
        .also(check.call.range());
        return;
    }
    let key = src(check.place);
    let tested = method_name(check.call).unwrap_or_default();
    let hit = out.add(
        "clippy::unnecessary_unwrap",
        format!("called `{name}` on `{key}` after checking its variant with `{tested}`"),
        n.range(),
    );
    let Some(start) = check.whole else {
        hit.also(check.call.range());
        return;
    };
    // The pattern names the value of the first branch, so it cannot replace a check for the other one.
    if check.inverted {
        return;
    }
    // The only use of an integer in the branch can take the name of the local.
    let number =
        |t: &Ty| matches!(t, Ty::Std("Option", args) if matches!(args.first(), Some(Ty::Std(t, _)) if integer_type(t)));
    if (tested, name, borrow) == ("is_some", "unwrap", "")
        && identifier(check.place)
        && typed.ty(check.place).is_some_and(|t| number(&t))
        && inner(check.branch).is_some_and(|call| passes(call, n))
    {
        hit.parts(
            REVIEW,
            vec![
                (start..check.call.range().end, format!("if let Some({key}) = {key}")),
                (n.range(), key.into()),
            ],
        );
        return;
    }
    let pattern = match (tested, wants) {
        ("is_some" | "is_none", true) => "Some(<item>)",
        ("is_some" | "is_none", false) => "None",
        (_, true) => "Ok(<item>)",
        (_, false) => "Err(<item>)",
    };
    hit.edit(
        start..check.call.range().end,
        UNSPECIFIED,
        format!("if let {pattern} = {borrow}{key}"),
    );
}

// The local and the fields of a place, up to the first index.
fn fields_of(n: Node<'_>) -> Vec<&str> {
    let text = src(n).trim_start_matches(['*', '(', ' ']);
    let end = text
        .split(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '.')))
        .next();
    end.unwrap_or_default().split('.').filter(|s| !s.is_empty()).collect()
}

// The code can change the place or a value that holds it. A change of another field does not count.
pub(super) fn mutated(code: Node<'_>, place: Node<'_>, typed: &Typed<'_, '_>) -> bool {
    let own = fields_of(place);
    let holds = |n: Node<'_>| {
        let parts = fields_of(n);
        !parts.is_empty() && own.starts_with(&parts)
    };
    let outer = |n: Node<'_>| holds(n) && fields_of(n).len() < own.len();
    code.descendants().any(|n| match n.kind() {
        N::Binary => binary(n).is_some_and(|[a, o, _]| {
            equal::assigns(o) && (holds(a) || a.kind() == N::Aggregate && a.descendants().any(holds))
        }),
        N::Prefix => src(n).starts_with("&mut ") && n.child_nodes().last().is_some_and(holds),
        N::Pattern | N::PatternField => word(n, "ref") && word(n, "mut"),
        N::Postfix if src(n).ends_with(')') => {
            // A parent that is a mutable reference lends its fields to the function.
            let lent = |a: Node<'_>| outer(a) && matches!(typed.ty(a), None | Some(Ty::Ref(true, _)));
            n.child_nodes().skip(1).any(lent)
                || n.method_receiver().is_some_and(|r| {
                    let name = method_name(n).unwrap_or_default();
                    let shared = || {
                        let kind = typed.ty(r).and_then(|t| typed.inherent(t.peeled(), name));
                        matches!(kind, Some(SelfKind::Shared | SelfKind::Value))
                    };
                    if outer(r) {
                        !shared()
                    } else {
                        holds(r) && EXCLUSIVE.contains(&name)
                    }
                })
        }
        N::Expression | N::Item if let Some(group) = child(n, N::TokenTree) => {
            let name = called(n).unwrap_or_default();
            if opaque(group) {
                let holds = |w: &str| group.tokens().any(|(_, r)| slice(group, r) == w);
                let reads = LOGS.contains(&name) && !holds("mut");
                !reads && own.first().is_some_and(|key| holds(key))
            } else {
                name.starts_with("write") && first(group).is_some_and(holds)
            }
        }
        _ => false,
    })
}
