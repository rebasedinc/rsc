//! The pinned `unnecessary_map_or`: `map_or` and `map_or_else` on an `Option` or a `Result` that give a `bool`.

use super::*;
use eager::{all, eager};
use options::mentions;
use rsc_analysis::{Ty, Typed};

const RULE: &str = "clippy::unnecessary_map_or";

pub(super) fn run(root: Node<'_>, minor: u32, exports: Exports<'_>, out: &mut Output) {
    let mut types = Inferred::new(exports);
    for f in nodes(root, N::Item).filter(|f| function(*f)) {
        let Some(body) = child(f, N::Block) else { continue };
        let calls: Vec<_> = body
            .descendants_pruned(|k| k == N::Item)
            .filter_map(|n| Some((n, method_name(n).filter(|m| matches!(*m, "map_or" | "map_or_else"))?)))
            .collect();
        if calls.is_empty() {
            continue;
        }
        let Some(typed) = types.of(f) else { continue };
        for (n, name) in calls {
            let (Some(receiver), Some(member)) = (n.method_receiver(), first(n).and_then(ident)) else {
                continue;
            };
            let [default, map] = *n.child_nodes().skip(1).collect::<Vec<_>>().as_slice() else {
                continue;
            };
            // The driver gives no finding for a method when a macro writes an operand.
            if [receiver, default, map].iter().any(|v| called(bare(*v)).is_some()) {
                continue;
            }
            let Some(ty) = typed.ty(receiver) else {
                // An unknown crate gives the receiver, so no edit is safe. A stated type can have its own `map_or`, and
                // a constant closure can be another finding.
                let constant = matches!(map.child_nodes().last().map(unblocked).map(src), Some("true" | "false"));
                let local = typed
                    .locals()
                    .at(receiver.range().start)
                    .filter(|_| identifier(receiver));
                let stated = local
                    .and_then(|i| typed.locals().get(i))
                    .is_some_and(|l| l.ty.is_some());
                if name == "map_or" && src(bare(default)) == "false" && !constant && !stated && minor >= 70 {
                    out.add(RULE, "this `map_or` can be simplified", n.range());
                }
                continue;
            };
            let Some(own) = typed.method(&ty, name).map(|m| m.own) else {
                continue;
            };
            let variant = match own {
                Ty::Std("Option", _) => "Some",
                Ty::Std("Result", _) => "Ok",
                _ => continue,
            };
            let constant = |c: Node<'_>| {
                let body = c.child_nodes().last().filter(|_| params(c).count() == 1)?;
                typed.truth(body)
            };
            let fallback = if name == "map_or" {
                typed.truth(default)
            } else {
                constant(default)
            };
            if variant == "Ok"
                && let (Some(fallback), Some(mapped)) = (fallback, constant(map))
                && fallback != mapped
            {
                // Without the call, the value and the temporaries of its receiver drop later.
                let kept = typed.ordered_drop(&own) == Some(false)
                    && temporaries::kept(typed, receiver, temporaries::Kept::Ordered) == Some(false);
                out.add(RULE, format!("this `{name}` can be simplified"), member.clone())
                    .edit(
                        member.start..n.range().end,
                        if kept { MACHINE } else { REVIEW },
                        if mapped { "is_ok()" } else { "is_err()" },
                    );
                continue;
            }
            let default_value = match src(bare(default)) {
                "false" => false,
                "true" => true,
                _ => continue,
            };
            if name != "map_or" {
                continue;
            }
            // A receiver behind a reference takes a dereference.
            let compared = if ty == own {
                compared(typed, &own, map, default_value)
            } else {
                Compared::Never
            };
            let method = match (default_value, variant) {
                (false, "Some") if minor >= 70 => Some("is_some_and"),
                (false, _) if minor >= 70 => Some("is_ok_and"),
                (true, "Some") if minor >= 82 => Some("is_none_or"),
                _ => None,
            };
            match (compared, method) {
                (Compared::With(other), _) => {
                    let operator = if default_value { "!=" } else { "==" };
                    let text = format!("{} {operator} {variant}({})", src(receiver), src(other));
                    let open = ancestors(f, n).last().is_some_and(|p| match p.kind() {
                        N::Binary => binary(*p).is_some_and(|[_, o, _]| !equal::assigns(o)),
                        N::Prefix | N::LetChain => true,
                        N::Postfix => first(*p).is_some_and(|r| r.range() == n.range()),
                        _ => false,
                    });
                    out.add(RULE, "this `map_or` can be simplified", n.range())
                        .replace(MACHINE, if open { format!("({text})") } else { text });
                }
                (compared, Some(method)) => {
                    let hit = out.add(RULE, "this `map_or` can be simplified", n.range());
                    if matches!(compared, Compared::Never) {
                        hit.parts(
                            MACHINE,
                            vec![
                                (member, method.to_owned()),
                                (default.range().start..map.range().start, String::new()),
                            ],
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

// Whether the call can become a comparison with the variant.
#[derive(Clone, Copy)]
enum Compared<'a> {
    Never,
    // A type or an evaluation order is unknown.
    Perhaps,
    With(Node<'a>),
}

// The closure `|x| x == y`, or `|x| x != y` for the default `true`, where `y` does not use `x` and has its `Copy` type.
// `recv == Some(y)` evaluates `y` for each receiver, so `y` must have no effect. `own` is the type of the receiver.
fn compared<'a>(typed: &Typed<'_>, own: &Ty, map: Node<'a>, default: bool) -> Compared<'a> {
    let parameters: Vec<_> = params(map).collect();
    let key = match parameters.as_slice() {
        [p] if closure(map) => child(*p, N::Pattern).map(|b| symbol(src(b).trim_start_matches("mut ").trim())),
        _ => None,
    };
    let sides = map.child_nodes().last().and_then(|v| binary(bare(unblocked(v))));
    let (Some(key), Some([left, operator, right])) = (key, sides) else {
        return Compared::Never;
    };
    let named = |n: Node<'_>| identifier(bare(n)) && symbol(src(bare(n))) == key;
    let other = match (named(left), named(right)) {
        (true, false) => right,
        (false, true) => left,
        _ => return Compared::Never,
    };
    if src(operator) != if default { "!=" } else { "==" } || mentions(other, key) {
        return Compared::Never;
    }
    let same = match (typed.ty(left).filter(certain), typed.ty(right).filter(certain)) {
        (Some(a), Some(b)) => Some(a == b && typed.copy(&a)),
        _ => None,
    };
    match all([
        eager(other, None, Some(typed)),
        same,
        typed.holds(own, "cmp::PartialEq"),
    ]) {
        Some(true) => Compared::With(other),
        Some(false) => Compared::Never,
        None => Compared::Perhaps,
    }
}
