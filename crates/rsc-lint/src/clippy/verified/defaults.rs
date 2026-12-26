use super::*;
use rsc_analysis::Ty;
use rsc_resolve::{Named, Visibility};

/// The pinned `field_reassign_with_default`: a binding with the value of `Default::default`, and assignments to its
/// fields in the next statements. The type must be a struct of the crate whose fields this code can name. A struct with
/// a `Drop` implementation counts only when each field is `Copy`.
pub(super) fn check<'a>(body: &Body<'a>, s: Node<'a>, out: &mut Output) {
    let (typed, types, facts) = (body.typed, body.krate.types, body.krate.facts);
    let Some((pattern, value)) = binding(s).filter(|_| !word(s, "else")) else {
        return;
    };
    let default = |p: Node<'_>| src(p).ends_with("::default") && typed.default_function(p);
    if value.kind() != N::Postfix || arg(value).is_some() || !first(value).is_some_and(default) {
        return;
    }
    let name = src(pattern);
    let key = name.strip_prefix("mut ").unwrap_or(name).trim();
    let later = body
        .parents(s)
        .next()
        .into_iter()
        .flat_map(|b| b.child_nodes())
        .filter(|n| {
            matches!(n.kind(), N::Statement | N::Item)
                && n.range().start >= s.range().end
                && facts.active(body.file, &n.range()) != Some(false)
        });
    let mut start = None;
    for next in later {
        let Some((base, value)) = assignment(next, key) else {
            break;
        };
        if options::mentions(value, key) {
            return;
        }
        start = start.or(Some((next, base)));
    }
    let Some((next, base)) = start else { return };
    let Some(ty @ Ty::Local(file, ..)) = typed.ty(base) else {
        return;
    };
    let Some((_, item)) = types.declaration(&ty).filter(|(_, item)| word(*item, "struct")) else {
        return;
    };
    let own = body.facts(body.function).map(|i| i.module);
    let reachable = fields(item).all(|field| {
        facts.item(file, field).is_some_and(|i| match i.nominal {
            Visibility::Public => true,
            Visibility::Restricted(module) => std::iter::successors(own, |m| facts.parent(*m)).any(|m| m == module),
        })
    });
    if reachable && (!types.implements(&ty, "ops::Drop") || types.fields(&ty).iter().all(|t| typed.copy(t))) {
        out.add(
            "clippy::field_reassign_with_default",
            "field assignment outside of initializer for an instance created with Default::default()",
            declared(next),
        );
    }
}

// The local and the value of the statement `local.field = value;`.
fn assignment<'a>(s: Node<'a>, key: &str) -> Option<(Node<'a>, Node<'a>)> {
    let n = s.child_nodes().find(|n| n.kind() != N::Attribute)?;
    let [place, operator, value] = binary(n).filter(|_| s.kind() == N::Statement && src(s).ends_with(';'))?;
    let mut parts = place.child_nodes().filter(|_| place.kind() == N::Postfix);
    let (Some(base), Some(dot), None) = (parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    (src(operator) == "=" && src(dot) == "." && base.kind() == N::Path && src(base) == key).then_some((base, value))
}

/// The pinned `default_constructed_unit_structs` on the call `n`: `S::default()` or `<S>::default()` of a unit struct of
/// the crate or of `PhantomData`, where the function is the one of `Default`. An alias of the type, the form
/// `<S as Default>::default()`, a `_` in the type and a `#[non_exhaustive]` struct keep the call.
pub(super) fn unit<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some(path) = one(n).filter(|p| p.kind() == N::Path && src(*p).ends_with("default")) else {
        return;
    };
    let (typed, types) = (body.typed, body.krate.types);
    let mut names = words(path);
    if names.pop() != Some("default") || token(path, "_").is_some() {
        return;
    }
    let bracketed = child(path, N::Type);
    let base = match bracketed {
        Some(ty) if names.is_empty() => {
            names = one(ty).filter(|p| p.kind() == N::Path).map(words).unwrap_or_default();
            ty.range()
        }
        Some(_) => return,
        None => {
            let before = src(path).rsplit_once("::").map_or("", |(before, _)| before.trim_end());
            path.range().start..path.range().start + before.len()
        }
    };
    let unit = |ty: Ty| {
        let open = |item: Node<'_>| ["(", "{", "union", "enum", "type"].iter().any(|w| word(item, w));
        let exhaustive = |item: Node<'_>| {
            !item
                .child_nodes()
                .any(|a| a.kind() == N::Attribute && token(a, "non_exhaustive").is_some())
        };
        types
            .declaration(&ty)
            .is_some_and(|(_, item)| !open(item) && exhaustive(item))
            && types.associated(&ty, "default").is_empty()
            && types.implements(&ty, "default::Default")
    };
    let found = match names.as_slice() {
        [] => false,
        ["Self"] => typed.default_function(path) && typed.ty(n).is_some_and(unit),
        names => match typed.named(path.range().start, names, false) {
            Some(Named::Local(file, start)) => unit(Ty::Local(file, start, Vec::new())),
            Some(Named::Foreign(whole)) => {
                matches!(whole.as_str(), "std::marker::PhantomData" | "core::marker::PhantomData")
            }
            _ => false,
        },
    };
    if found {
        let mut removed = vec![(base.end..n.range().end, String::new())];
        if base.start > n.range().start {
            removed.insert(0, (n.range().start..base.start, String::new()));
        }
        out.add(
            "clippy::default_constructed_unit_structs",
            "use of `default` to create a unit struct",
            n.range(),
        )
        .parts(MACHINE, removed);
    }
}

// The names of a path, without its generic arguments.
pub(super) fn words(path: Node<'_>) -> Vec<&str> {
    path.children()
        .filter_map(|c| match c {
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, r) => Some(slice(path, r)),
            _ => None,
        })
        .collect()
}
