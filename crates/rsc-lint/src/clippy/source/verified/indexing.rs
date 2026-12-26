//! An index expression that can panic, by the type of the value that it indexes. An unknown type gives no finding.

use rsc_analysis::{Ty, Typed};

use super::*;

// What the source tells about an index.
#[derive(Clone, Copy)]
enum Index {
    Known(u128),
    // A constant whose value the types do not tell.
    Constant,
    Variable,
}

pub(super) const ROWS: &[Row] = &[Row(
    &[
        "clippy::indexing_slicing",
        "clippy::out_of_bounds_indexing",
        "clippy::string_slice",
    ],
    Check::Body(&[Form::Index], check),
)];

fn check<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let typed = body.typed;
    // The rule does not read constants yet.
    let (Some(value), Some(at), true) = (first(n), n.child_nodes().last(), function(body.function)) else {
        return;
    };
    let Some(ty) = typed.ty(value) else { return };
    let own = ty.peeled();
    if matches!(own, Ty::Std("str" | "String", _)) {
        out.add(
            "clippy::string_slice",
            "indexing into a string may panic if the index is within a UTF-8 character",
            n.range(),
        );
        return;
    }
    // The pinned rule needs a slice, an array, or an inherent `get` that gives an option of a type parameter.
    let checked = match own {
        Ty::Std("HashMap" | "BTreeMap", _) => true,
        Ty::Local(..) if getter(own, body) => true,
        _ => typed.first_element(&ty).is_some(),
    };
    if !checked {
        return;
    }
    if at.kind() == N::Range {
        slicing(n, at, own, typed, out);
        return;
    }
    if let Ty::Array(_, size) = own {
        // The compiler checks a `const` block.
        if at.kind() == N::Expression && word(at, "const") {
            return;
        }
        match index(at, typed) {
            Index::Known(i) => {
                // The compiler rejects an index that does not fit in `usize`.
                if i <= u128::from(u64::MAX) && size.is_some_and(|s| i >= s) {
                    out.add("clippy::out_of_bounds_indexing", "index is out of bounds", n.range());
                }
                return;
            }
            Index::Constant => return,
            Index::Variable => {}
        }
    }
    out.add("clippy::indexing_slicing", "indexing may panic", n.range());
}

fn slicing(n: Node<'_>, range: Node<'_>, own: &Ty, typed: &Typed<'_>, out: &mut Output) {
    let parts: Vec<_> = range.child_nodes().collect();
    let Some(sign) = parts.iter().position(|p| p.kind() == N::Operator) else {
        return;
    };
    let (start, end) = (parts[..sign].first().copied(), parts.get(sign + 1).copied());
    if start.is_none() && end.is_none() {
        return;
    }
    if let Ty::Array(_, size) = own {
        let Some(size) = *size else { return };
        let from = start.map_or(Index::Known(0), |s| index(s, typed));
        let to = match end.map_or(Index::Known(size), |e| index(e, typed)) {
            Index::Known(e) if src(parts[sign]) == "..=" => Index::Known(e.saturating_add(1)),
            other => other,
        };
        for (bound, at) in [(from, start), (to, end)] {
            if matches!(bound, Index::Known(v) if v > size) {
                let at = at.unwrap_or(n);
                out.add("clippy::out_of_bounds_indexing", "range is out of bounds", at.range());
                return;
            }
        }
        if !matches!(from, Index::Variable) && !matches!(to, Index::Variable) {
            return;
        }
    }
    out.add("clippy::indexing_slicing", "slicing may panic", n.range());
}

fn index(n: Node<'_>, typed: &Typed<'_>) -> Index {
    if let Some(value) = typed.value(n) {
        return Index::Known(value);
    }
    let constant = |p: Node<'_>| {
        src(p)
            .rsplit("::")
            .next()
            .is_some_and(|w| w.contains(char::is_uppercase) && !w.contains(char::is_lowercase))
    };
    let mut names = nodes(n, N::Path).peekable();
    if names.peek().is_some() && names.all(constant) && nodes(n, N::Postfix).next().is_none() {
        Index::Constant
    } else {
        Index::Variable
    }
}

// Whether the type of the crate has an inherent `get` whose result is an option of a type parameter.
fn getter(own: &Ty, cx: &Cx<'_>) -> bool {
    let types = cx.krate.types;
    let [(_, get)] = types.associated(own, "get")[..] else {
        return false;
    };
    let Some(result) = child(get, N::Type) else {
        return false;
    };
    let Some(target) = src(result)
        .strip_prefix("Option<")
        .and_then(|t| t.strip_suffix('>'))
        .map(|t| t.trim_start_matches('&').trim())
    else {
        return false;
    };
    let holder = types.declaration(own).and_then(|(_, item)| child(item, N::Generics));
    [child(get, N::Generics), holder].into_iter().flatten().any(|g| {
        g.child_nodes()
            .any(|p| p.kind() == N::TypeParameter && src(p) == target)
    }) || target.starts_with("Self::")
}
