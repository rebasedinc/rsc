//! The rules on a function that gives back its argument.

use super::*;

impl<'a> Body<'_, 'a> {
    /// The pinned `is_expr_identity_function`: `identity`, or a closure that gives back its parameter. The answer tells
    /// whether the function states its type. `input` is the type of the parameter.
    pub(super) fn identity(&self, f: Node<'a>, input: &Ty) -> Option<bool> {
        let f = unwrapped(f);
        let Some(closure) = Closure::of(f) else {
            return self
                .foreign(f, "convert::identity")
                .then(|| child(f, N::Generics).is_some());
        };
        let [mut pattern] = closure.parameters[..] else {
            return None;
        };
        // A stated result can adjust a reference.
        if closure.result.is_some() && matches!(input, Ty::Ref(..) | Ty::Unknown) {
            return None;
        }
        let returned = |n: Node<'a>| one(n).filter(|_| n.kind() == N::Expression && word(n, "return"));
        let mut at = unwrapped(closure.body);
        // Each step enters a child, so the depth of the tree bounds the loop.
        loop {
            at = if let Some(value) = returned(at) {
                unwrapped(value)
            } else if let Some(block) = Some(at).filter(|b| b.kind() == N::Block) {
                let statements: Vec<_> = block.child_nodes().collect();
                let (last, before) = statements.split_last()?;
                for statement in before {
                    let (next, value) = binding(*statement)?;
                    if !self.gives(pattern, value, input) {
                        return None;
                    }
                    pattern = next;
                }
                let value = one(*last).filter(|_| !word(*last, "let"))?;
                unwrapped(if src(*last).ends_with(';') {
                    returned(value)?
                } else {
                    value
                })
            } else {
                break;
            };
        }
        let stated = params(closure.node).any(|p| child(p, N::Type).is_some_and(|t| src(t) != "_"));
        self.gives(pattern, at, input).then_some(stated)
    }

    // Whether an expression gives back the value that a pattern takes apart, and the compiler adjusts no part of it. The
    // parts of a reference are references, so a pattern with parts needs a type that is none.
    fn gives(&self, pattern: Node<'a>, value: Node<'a>, ty: &Ty) -> bool {
        let value = unwrapped(value);
        if let Some(name) = named(pattern) {
            return names(value, name) && self.typed.coerces(value) == Some(false);
        }
        let (left, right): (Vec<_>, Vec<_>) = (pattern.child_nodes().collect(), value.child_nodes().collect());
        let same = |types: &dyn Fn(usize) -> Ty| {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(&right)
                    .enumerate()
                    .all(|(i, (p, v))| self.gives(*p, *v, &types(i)))
        };
        let form =
            |open| src(pattern).starts_with(open) && value.kind() == N::Aggregate && src(value).starts_with(open);
        match ty {
            Ty::Tuple(types) if form('(') => same(&|i| types.get(i).cloned().unwrap_or(Ty::Unknown)),
            Ty::Array(item, _) if form('[') => same(&|_| (**item).clone()),
            // The pattern of a parameter takes each value, so the enum of a variant has no other one.
            Ty::Local(..) if self.typed.ty(value).as_ref() == Some(ty) => {
                let list = |n: Node<'a>, open, close| {
                    let mut names = src(n)
                        .split_once(open)?
                        .1
                        .strip_suffix(close)?
                        .split(',')
                        .map(str::trim);
                    let mut all = Vec::new();
                    names.try_for_each(|entry| {
                        let (field, name) = entry.split_once(':').unwrap_or((entry, entry));
                        let word = |t: &str| t.chars().all(|c| c.is_alphanumeric() || c == '_');
                        all.push((field, name.trim_start()));
                        (word(field) && word(name.trim_start())).then_some(())
                    })?;
                    all.retain(|(field, _)| !field.is_empty());
                    Some(all)
                };
                let sorted = |n| {
                    let mut all = list(n, '{', '}')?;
                    all.sort_unstable();
                    Some(all)
                };
                let same = |a: Option<Vec<_>>, b| a.is_some() && a == b;
                same(sorted(pattern), sorted(value)) || same(list(pattern, '(', ')'), list(value, '(', ')'))
            }
            _ => false,
        }
    }
}

/// The pinned `map_identity`, `flat_map_identity` and `filter_map_identity`.
pub(super) fn adapter<'a>(body: &Body<'_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let own = body.typed.ty(call.receiver);
    let input = match &own {
        Some(Ty::Std("Option", args)) if call.name == "map" => args.first(),
        Some(Ty::Std("Result", args)) if call.name.starts_with("map") => args.get(usize::from(call.name == "map_err")),
        _ if body.iterates(call) => own.as_ref().and_then(|ty| ty.peeled().items()),
        _ => return,
    };
    let Some(stated) = body.identity(f, input.unwrap_or(&Ty::Unknown)) else {
        return;
    };
    let message = format!("use of `{}` with an identity function", call.name);
    match (call.name, stated) {
        ("filter_map", _) => {
            // An empty array states no type of its items.
            let empty = |n: Node<'_>| src(n).strip_prefix('[').is_some_and(|rest| rest.trim() == "]");
            if !call.receiver.method_receiver().is_some_and(empty) {
                out.add("clippy::filter_map_identity", message, call.tail())
                    .replace(if stated { UNSPECIFIED } else { MACHINE }, "flatten()");
            }
        }
        ("flat_map", false) => out
            .add("clippy::flat_map_identity", message, call.tail())
            .replace(MACHINE, "flatten()"),
        ("map" | "map_err", false) => {
            let span = call.receiver.range().end..body.span(call.node).end;
            // The code can use a `Copy` receiver again. A standard iterator is not `Copy`.
            let moved = own
                .as_ref()
                .is_none_or(|ty| ty.items().is_some() || certain(ty) && !body.typed.copy(ty));
            let mut parts = vec![(span.clone(), String::new())];
            if let Some(local) = body.immutable(call.receiver).filter(|_| body.exclusive(call.node)) {
                parts.push((local.start..local.start, "mut ".to_owned()));
            }
            out.add("clippy::map_identity", "unnecessary map of the identity function", span)
                .parts(if moved { MACHINE } else { UNSPECIFIED }, parts);
        }
        _ => {}
    }
}

/// The pinned `map_or_identity`, `unnecessary_option_map_or_else` and `unnecessary_result_map_or_else`: a default value
/// and a function that gives back the value.
pub(super) fn default<'a>(body: &Body<'_, 'a>, call: &Call<'a>, [other, f]: [Node<'a>; 2], out: &mut Output) {
    let ty = body.typed.ty(call.receiver);
    let Some(Ty::Std(owner @ ("Option" | "Result"), args)) = ty.as_ref().map(Ty::peeled) else {
        return;
    };
    if body.identity(f, args.first().unwrap_or(&Ty::Unknown)).is_none() {
        return;
    }
    let (rule, message, method) = if call.name == "map_or" {
        let message = format!("expression can be simplified using `{owner}::unwrap_or()`");
        ("clippy::map_or_identity", message, "unwrap_or")
    } else {
        let message = format!("unused \"map closure\" when calling `{owner}::map_or_else` value");
        let rule = if *owner == "Option" {
            "clippy::unnecessary_option_map_or_else"
        } else {
            "clippy::unnecessary_result_map_or_else"
        };
        (rule, message, "unwrap_or_else")
    };
    out.add(rule, message, body.span(call.node))
        .edit(call.tail(), MACHINE, format!("{method}({})", src(other)));
}
