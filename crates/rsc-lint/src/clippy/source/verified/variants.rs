//! The pinned `unnecessary_map_or`: `map_or` and `map_or_else` on an `Option` or a `Result` that give a `bool`.

use super::*;
use options::{eager, mentions};
use rsc_analysis::{Ty, Typed, Types};

const RULE: &str = "clippy::unnecessary_map_or";

/// The standard types that are never `Copy`.
pub(super) const OWNERS: [&str; 14] = [
    "String",
    "Vec",
    "Box",
    "HashMap",
    "HashSet",
    "BTreeMap",
    "BTreeSet",
    "VecDeque",
    "BinaryHeap",
    "Rc",
    "Arc",
    "PathBuf",
    "OsString",
    "Cow",
];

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
        let declared = rsc_analysis::Declared::of(root, f);
        let typed = types.of(f).zip(exports.types);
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
            let own = typed.and_then(|(t, _)| t.ty(receiver));
            let variant = typed
                .zip(own.as_ref())
                .and_then(|((typed, types), ty)| variant(typed, types, ty))
                .or_else(|| stated(&declared, receiver));
            if variant == Some("Ok")
                && let Some((typed, _)) = typed
            {
                let constant = |c: Node<'_>| {
                    let body = c.child_nodes().last().filter(|_| params(c).count() == 1)?;
                    typed.truth(body)
                };
                let fallback = if name == "map_or" {
                    typed.truth(default)
                } else {
                    constant(default)
                };
                if let (Some(fallback), Some(mapped)) = (fallback, constant(map))
                    && fallback != mapped
                {
                    // Without the call, the value and the temporaries of its receiver drop later.
                    let ordered = own.as_ref().is_none_or(|ty| typed.significant_drop(ty) != Some(false));
                    out.add(RULE, format!("this `{name}` can be simplified"), member.clone())
                        .edit(
                            member.start..n.range().end,
                            if ordered || borrows(receiver) { REVIEW } else { MACHINE },
                            if mapped { "is_ok()" } else { "is_err()" },
                        );
                    continue;
                }
            }
            let default_value = match src(bare(default)) {
                "false" => false,
                "true" => true,
                _ => continue,
            };
            // Without the type, a constant closure can be a query of a `Result` with another finding.
            let constant = matches!(map.child_nodes().last().map(unblocked).map(src), Some("true" | "false"));
            if name != "map_or" || variant == Some("") || constant && variant.is_none() {
                continue;
            }
            let compared = compared(typed, own.as_ref(), receiver, map, default_value);
            let method = match (default_value, variant) {
                (false, Some("Some")) if minor >= 70 => Some("is_some_and"),
                (false, Some(_)) if minor >= 70 => Some("is_ok_and"),
                (false, None) if minor >= 70 => Some(""),
                (true, Some("Some")) if minor >= 82 => Some("is_none_or"),
                _ => None,
            };
            match (compared, variant, method) {
                (Compared::With(other), Some(variant), _) => {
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
                (compared, _, Some(method)) => {
                    let hit = out.add(RULE, "this `map_or` can be simplified", n.range());
                    if matches!(compared, Compared::Never) && !method.is_empty() {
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

// The variant that holds the value of a receiver of this type, also behind `Deref`. A type with its own `map_or` gives
// an empty name.
fn variant(typed: &Typed<'_, '_>, types: &Types<'_>, ty: &Ty) -> Option<&'static str> {
    let mut at = ty.clone();
    for _ in 0..16 {
        if !types.associated(at.peeled(), "map_or").is_empty() {
            return Some("");
        }
        at = match &at {
            Ty::Std("Option", _) => return Some("Some"),
            Ty::Std("Result", _) => return Some("Ok"),
            other => match typed.deref(other) {
                Ty::Unknown => return (certain(other) && !types.implements(other, "ops::Deref")).then_some(""),
                target => target,
            },
        };
    }
    None
}

// The variant by the syntax: the stated type of a local, a field or a call of a function of the file, and the standard
// methods with an `Option` or a `Result`, also through an adapter such as `as_ref`. Another stated type gives an empty
// name. `next` and `peek` of a parser can return a `Result`.
fn stated<'a>(d: &rsc_analysis::Declared<'a>, recv: Node<'a>) -> Option<&'static str> {
    if let Some(rsc_analysis::Type::Stated(t)) = d.ty(recv) {
        let t = target(t).map_or(t, |(t, _)| t);
        return match t.split('<').next()?.rsplit("::").next()?.trim() {
            "Option" => Some("Some"),
            "Result" => Some("Ok"),
            _ => Some(""),
        };
    }
    let count = recv.child_nodes().count().saturating_sub(1);
    match (method_name(recv)?, count) {
        ("as_ref" | "as_mut" | "as_deref" | "as_deref_mut" | "copied" | "cloned", 0) => {
            stated(d, recv.method_receiver()?).filter(|v| !v.is_empty())
        }
        ("ok" | "err" | "first" | "last", 0)
        | (
            "get" | "find" | "position" | "strip_prefix" | "strip_suffix" | "checked_add" | "checked_sub"
            | "checked_mul" | "checked_div",
            1,
        ) => Some("Some"),
        ("parse", 0) => Some("Ok"),
        _ => None,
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
// `recv == Some(y)` evaluates `y` for each receiver, so `y` must have no effect.
fn compared<'a>(
    typed: Option<(&Typed<'_, '_>, &Types<'_>)>,
    own: Option<&Ty>,
    receiver: Node<'a>,
    map: Node<'a>,
    default: bool,
) -> Compared<'a> {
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
    // A receiver behind a reference takes a dereference.
    let parts = match own {
        Some(Ty::Std("Option" | "Result", args)) => args.as_slice(),
        Some(_) => return Compared::Never,
        None => &[],
    };
    let number = |n: Node<'_>| {
        let digits = references::prefix(bare(n))
            .filter(|(o, _)| *o == "-")
            .map_or(n, |(_, v)| v);
        numbers::unsuffixed(digits)
    };
    // `Some(1)` holds a number of the same type as the other literal.
    let constructed = first(receiver).is_some_and(|c| c.kind() == N::Path) && arg(receiver).is_some_and(number);
    let same = match (parts.first(), typed) {
        // A standard owner is not `Copy`, whatever it holds.
        (Some(Ty::Std(name, _)), _) if OWNERS.contains(name) => Some(false),
        (Some(ty), Some((typed, _))) if certain(ty) => {
            if !typed.copy(ty) {
                Some(false)
            } else if number(other) {
                Some(true)
            } else {
                typed.ty(other).filter(certain).map(|o| o == *ty)
            }
        }
        _ => (constructed && number(other)).then_some(true),
    };
    let error = match (parts.get(1), typed) {
        (Some(ty), Some((_, types))) => comparable(types, ty),
        _ => Some(true),
    };
    let tests = [eager(other), same, error];
    if tests.contains(&Some(false)) {
        Compared::Never
    } else if tests.contains(&None) {
        Compared::Perhaps
    } else {
        Compared::With(other)
    }
}

// The answer for a type with these parts: `false` when one part says so.
fn joined(parts: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let found: Vec<_> = parts.collect();
    if found.contains(&Some(false)) {
        Some(false)
    } else if found.contains(&None) {
        None
    } else {
        Some(true)
    }
}

// Whether a type implements `PartialEq` with itself.
fn comparable(types: &Types<'_>, ty: &Ty) -> Option<bool> {
    let all = |parts: &[Ty]| joined(parts.iter().map(|p| comparable(types, p)));
    match ty {
        Ty::Ref(_, inner) | Ty::Slice(inner) | Ty::Array(inner, _) => comparable(types, inner),
        Ty::Tuple(parts) => all(parts),
        Ty::Std("BinaryHeap", _) => Some(false),
        Ty::Std("Iterator", _) | Ty::Param(_) | Ty::Unknown => None,
        Ty::Std(_, parts) => all(parts),
        Ty::Local(_, _, parts) if types.implements(ty, "cmp::PartialEq") => all(parts),
        Ty::Local(..) => Some(false),
    }
}

// Whether an expression can borrow a temporary value: it takes a reference to a call or calls a method on one.
fn borrows(n: Node<'_>) -> bool {
    n.descendants().any(|d| {
        let value = match d.kind() {
            N::Prefix => references::prefix(d)
                .filter(|(o, _)| o.starts_with('&'))
                .map(|(_, v)| v),
            _ => d.method_receiver(),
        };
        value.is_some_and(|v| !place(bare(v)))
    })
}
