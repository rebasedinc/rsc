//! The rules on the values that the patterns of a `match` take: `match_overlapping_arm`, `match_str_case_mismatch`,
//! `match_ref_pats`, `wildcard_in_or_patterns`, the rules on the wildcard for an enum,
//! `rest_pat_in_fully_bound_structs` and `significant_drop_in_scrutinee`.

use super::*;
use rsc_analysis::INTEGERS;
use rsc_resolve::Named;

/// `match_overlapping_arm`: two arms without guards that take one number.
pub(super) fn overlap<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, out: &mut Output) {
    // The order of the bounds of one number.
    const EXCLUDED: u8 = 0;
    const START: u8 = 1;
    const INCLUDED: u8 = 2;
    let typed = body.typed;
    let ty = typed.ty(m.scrutinee);
    let integral = match &ty {
        Some(ty) => matches!(ty, Ty::Std(name, _) if INTEGERS.contains(name)),
        None => typed.digits(m.scrutinee).is_some(),
    };
    if !integral {
        return;
    }
    let limits = ty.and_then(|ty| typed.limits(&ty));
    let limits = limits.map_or((i128::MIN, i128::MAX), |(least, most)| {
        (least, i128::try_from(most).unwrap_or(i128::MAX))
    });
    let mut bounds = Vec::new();
    for pattern in m.arms.iter().filter(|a| a.guard.is_none()).filter_map(|a| a.pattern) {
        let pattern = held(pattern);
        if let Some((from, to, included)) = numbers(body, pattern, limits) {
            bounds.push((from, START, pattern));
            bounds.push((to, if included { INCLUDED } else { EXCLUDED }, pattern));
        }
    }
    bounds.sort_by_key(|(number, kind, _)| (*number, *kind));
    let mut open: Vec<Node<'a>> = Vec::new();
    for (_, kind, pattern) in bounds {
        if kind == START {
            open.push(pattern);
            continue;
        }
        let mut other = None;
        while let Some(last) = open.pop().filter(|p| p.range() != pattern.range()) {
            other = Some(last);
        }
        if let Some(other) = other {
            out.add("clippy::match_overlapping_arm", "some ranges overlap", pattern.range())
                .also(other.range());
            return;
        }
    }
}

/// The first number and the last one of a pattern, and whether it takes the last one. `limits` gives the open ends.
fn numbers<'a>(body: &Body<'_, '_, 'a>, pattern: Node<'a>, limits: (i128, i128)) -> Option<(i128, i128, bool)> {
    if !matches!(shape(pattern), Shape::Literal(_) | Shape::Path(_) | Shape::Range) {
        return None;
    }
    let (mut ends, mut dots, mut negative) = ([None, None], false, false);
    for c in pattern.children() {
        match c {
            Element::Node(n) => {
                let byte = || character(n).map(|c| i128::from(u32::from(c)));
                let number = body.typed.integer(n).or_else(byte)?;
                ends[usize::from(dots)] = Some(if negative { number.checked_neg()? } else { number });
                negative = false;
            }
            Element::Token(_, r) => match slice(pattern, r) {
                "-" => negative = true,
                "." => dots = true,
                _ => {}
            },
        }
    }
    let [from, to] = ends;
    if !dots {
        return from.map(|number| (number, number, true));
    }
    // An open end holds the greatest number.
    Some((
        from.unwrap_or(limits.0),
        to.unwrap_or(limits.1),
        closed(pattern) || to.is_none(),
    ))
}

/// `match_str_case_mismatch`: a literal that the method on the case in the scrutinee never gives.
pub(super) fn cases<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, out: &mut Output) {
    const METHODS: [&str; 4] = [
        "to_lowercase",
        "to_uppercase",
        "to_ascii_lowercase",
        "to_ascii_uppercase",
    ];
    let typed = body.typed;
    if !matches!(typed.ty(m.scrutinee), Some(Ty::Ref(_, ty)) if matches!(*ty, Ty::Std("str", _))) {
        return;
    }
    let altered = |n: Node<'a>| {
        let (name, receiver) = (method_name(n)?, n.method_receiver()?);
        let text = matches!(typed.ty(receiver)?.peeled(), Ty::Std("str" | "String", _));
        METHODS
            .into_iter()
            .find(|m| *m == name)
            .filter(|_| text && arg(n).is_none())
    };
    let Some(method) = m.scrutinee.descendants_pruned(|k| k == N::Parameter).find_map(altered) else {
        return;
    };
    let convert = |value: &str| match method {
        "to_lowercase" => value.to_lowercase(),
        "to_uppercase" => value.to_uppercase(),
        "to_ascii_lowercase" => value.to_ascii_lowercase(),
        _ => value.to_ascii_uppercase(),
    };
    let literals = m.arms.iter().filter_map(|a| a.pattern).flat_map(|p| match shape(p) {
        Shape::Or(parts) => parts,
        _ => vec![p],
    });
    for literal in literals {
        let Shape::Literal(literal) = shape(literal) else {
            continue;
        };
        let Some(value) = text::unescape(src(literal)) else {
            continue;
        };
        let converted = convert(&value);
        if converted == value {
            continue;
        }
        let message = "this `match` arm has a differing case than its expression";
        let hit = out.add("clippy::match_str_case_mismatch", message, literal.range());
        // The text holds the value without its escapes.
        if !converted.contains(['"', '\\', '\r']) {
            hit.replace(MACHINE, format!("\"{converted}\""));
        }
        return;
    }
}

/// `match_ref_pats`: a `&` before each pattern.
pub(super) fn references<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, out: &mut Output) {
    let mut parts = Vec::new();
    for pattern in m.arms.iter().filter_map(|a| a.pattern).map(held) {
        match shape(pattern) {
            Shape::Reference(inner) => parts.push((pattern.range(), src(held(inner)).to_owned())),
            Shape::Wild => {}
            _ => return,
        }
    }
    let scrutinee = unwrapped(m.scrutinee);
    // `*` cannot read a value of the type `!`.
    let jump = matches!(
        called(scrutinee),
        Some("panic" | "todo" | "unimplemented" | "unreachable")
    );
    if parts.len() < 2 || jump || word(scrutinee, "loop") || never(body, scrutinee) {
        return;
    }
    let (text, message) = match prefix(scrutinee) {
        Some(("&", value)) => (
            text::written(value).into_owned(),
            "you don't need to add `&` to both the expression and the patterns",
        ),
        _ => (
            format!("*{}", receiver(scrutinee)),
            "you don't need to add `&` to all patterns",
        ),
    };
    parts.insert(0, (m.scrutinee.range(), text));
    out.add("clippy::match_ref_pats", message, body.span(m.node))
        .parts(MACHINE, parts);
}

/// `wildcard_in_or_patterns`: a `_` beside other patterns.
pub(super) fn alternatives<'a>(body: &Body<'_, '_, 'a>, arms: &[Arm<'a>], out: &mut Output) {
    for pattern in arms.iter().filter_map(|a| a.pattern).map(held) {
        if let Shape::Or(parts) = shape(pattern)
            && parts.len() > 1
            && parts.iter().any(|p| matches!(shape(*p), Shape::Wild))
            && arms.iter().filter_map(|a| a.pattern).any(|p| exhaustive(body, p))
        {
            out.add(
                "clippy::wildcard_in_or_patterns",
                "wildcard pattern covers any other pattern as it will match anyway",
                pattern.range(),
            );
        }
    }
}

/// Whether a pattern shows a type without `#[non_exhaustive]`. A type of another crate can have it.
fn exhaustive<'a>(body: &Body<'_, '_, 'a>, pattern: Node<'a>) -> bool {
    match shape(pattern) {
        Shape::Literal(_) | Shape::Range | Shape::Tuple(_) | Shape::Slice(_) => true,
        Shape::Reference(inner) | Shape::Name(_, _, Some(inner)) => exhaustive(body, inner),
        Shape::Or(parts) => parts.into_iter().any(|p| exhaustive(body, p)),
        Shape::Path(path) | Shape::Variant(path, _) | Shape::Struct(path, _) => {
            let own = || body.typed.types().declaration(&body.typed.constructor(path)?.0);
            body.typed.variant(path).is_some() || own().is_some_and(|(_, item)| !extensible(item))
        }
        _ => false,
    }
}

/// Whether an item or a part of it can have `#[non_exhaustive]`.
fn extensible(item: Node<'_>) -> bool {
    nodes(item, N::Attribute).any(|a| src(a).contains("non_exhaustive"))
}

/// Whether the configuration can remove a field or a variant of an item.
fn conditional(item: Node<'_>) -> bool {
    nodes(item, N::Attribute).any(|a| src(a).contains("cfg"))
}

/// `match_wildcard_for_single_variants` and `wildcard_enum_match_arm`: a `_` or a name for variants of an enum of the crate.
pub(super) fn variants<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, out: &mut Output) {
    let typed = body.typed;
    let (mut last, mut others) = (None, false);
    for arm in &m.arms {
        let Some(pattern) = arm.pattern.map(held) else { return };
        match (shape(behind(pattern).0), arm.guard) {
            (Shape::Wild, None) => last = Some((pattern, "")),
            (Shape::Name(_, _, None), None) => last = Some((pattern, src(pattern))),
            (Shape::Name(_, _, None), Some(_)) => {}
            _ => others = true,
        }
    }
    let Some((wildcard, name)) = last.filter(|_| others) else {
        return;
    };
    let mut covered = Vec::new();
    let mut prefixes = Vec::new();
    let mut own = typed.ty(m.scrutinee).map(|ty| ty.peeled().clone());
    for arm in &m.arms {
        for pattern in arm.pattern.map(flat).unwrap_or_default() {
            let (path, parts) = match shape(pattern) {
                Shape::Path(path) => (path, Vec::new()),
                Shape::Variant(path, parts) => (path, parts),
                Shape::Struct(path, fields) => {
                    (path, fields.into_iter().filter_map(|f| child(f, N::Pattern)).collect())
                }
                _ => continue,
            };
            let Some((ty, Some(variant))) = typed.constructor(path) else {
                if typed.constant(path) {
                    continue;
                }
                return;
            };
            own = Some(ty);
            let mut names = defaults::words(path);
            names.pop();
            prefixes.push(names);
            if arm.guard.is_none() && parts.into_iter().all(|p| irrefutable(body, p)) {
                covered.push(variant);
            }
        }
    }
    let item = own.and_then(|ty| typed.types().declaration(&ty));
    let Some((file, item)) = item.filter(|(_, i)| word(*i, "enum") && !conditional(*i)) else {
        return;
    };
    // The name of the enum, or the first path to it.
    let short: Vec<_> = self::name(item).into_iter().collect();
    let here = || typed.named(wildcard.range().start, &short, false) == Some(Named::Local(file, item.range().start));
    if prefixes.is_empty() && here() {
        prefixes.push(short.clone());
    }
    let path = prefixes
        .iter()
        .find(|names| **names == short)
        .or_else(|| prefixes.first());
    let path = path.map(|names| names.iter().map(|n| format!("{n}::")).collect::<String>());
    let missing: Vec<_> = fields(item)
        .filter_map(|v| Some((v, self::name(v)?)))
        .filter(|(_, n)| !covered.contains(n))
        .map(|(v, n)| {
            let parts = match (word(v, "("), word(v, "{")) {
                (true, _) if fields(v).count() == 1 => "(_)",
                (true, _) => "(..)",
                (_, true) => " { .. }",
                _ => "",
            };
            let at = if name.is_empty() { "" } else { " @ " };
            format!("{name}{at}{}{n}{parts}", path.as_deref().unwrap_or_default())
        })
        .collect();
    let open = item
        .child_nodes()
        .any(|a| a.kind() == N::Attribute && src(a).contains("non_exhaustive"));
    let (rule, message) = match missing.len() {
        0 => return,
        1 if !open => (
            "clippy::match_wildcard_for_single_variants",
            "wildcard matches only a single variant and will also match any future added variants",
        ),
        _ if open => (
            "clippy::wildcard_enum_match_arm",
            "wildcard matches known variants and will also match future added variants",
        ),
        _ => (
            "clippy::wildcard_enum_match_arm",
            "wildcard match will also match any future added variants",
        ),
    };
    let hit = out.add(rule, message, wildcard.range());
    if path.is_some() {
        hit.replace(
            REVIEW,
            format!("{}{}", missing.join(" | "), if open { " | _" } else { "" }),
        );
    }
}

/// The alternatives of a pattern, also behind `&`.
fn flat(pattern: Node<'_>) -> Vec<Node<'_>> {
    match shape(pattern) {
        Shape::Or(parts) => parts.into_iter().flat_map(flat).collect(),
        Shape::Reference(inner) => flat(inner),
        _ => vec![pattern],
    }
}

/// `rest_pat_in_fully_bound_structs`: a `..` beside all fields of a struct of the crate. The driver does not read `Self`.
pub(super) fn rest<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, out: &mut Output) {
    let typed = body.typed;
    if let Shape::Struct(path, parts) = shape(n)
        && src(path) != "Self"
        && let Some(dots) = parts.iter().find(|f| src(**f) == "..")
        && let Some((ty, None)) = typed.constructor(path)
        && let Some((_, item)) = typed.types().declaration(&ty)
        && fields(item).count() + 1 == parts.len()
        && !extensible(item)
        && !conditional(item)
    {
        out.add(
            "clippy::rest_pat_in_fully_bound_structs",
            "unnecessary use of `..` pattern in struct binding. All fields were already bound",
            n.range(),
        )
        .edit(dots.range(), MACHINE, "");
    }
}

/// `try_err`: `Err(..)?`, which always returns.
pub(super) fn returned<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, out: &mut Output) {
    let typed = body.typed;
    let Some(value) = first(n)
        .map(unwrapped)
        .filter(|v| v.kind() == N::Postfix && src(*v).ends_with(')'))
    else {
        return;
    };
    let Some(error) = arg(value).filter(|_| first(value).and_then(|p| typed.variant(p)) == Some("Err")) else {
        return;
    };
    let hit = out.add(
        "clippy::try_err",
        "returning an `Err(_)` with the `?` operator",
        n.range(),
    );
    let result = match body
        .around(n)
        .find(|p| closure(*p) || word(*p, "async") || word(*p, "try"))
    {
        Some(p) if closure(p) => typed.output(p),
        Some(_) => return,
        None => typed.result(),
    };
    let (before, after, stated) = match &result {
        Ty::Std("Result", args) => ("Err(", ")", args.get(1)),
        Ty::Std("Poll", args) => match args.first() {
            Some(Ty::Std("Result", args)) => ("Poll::Ready(Err(", "))", args.get(1)),
            Some(Ty::Std("Option", args)) => match args.first() {
                Some(Ty::Std("Result", args)) => ("Poll::Ready(Some(Err(", ")))", args.get(1)),
                _ => return,
            },
            _ => return,
        },
        _ => return,
    };
    let own = typed.ty(error).filter(certain);
    let number = stated.is_some_and(|ty| matches!(ty, Ty::Std(name, _) if INTEGERS.contains(name)));
    let same = match (&own, stated) {
        (Some(own), Some(stated)) if certain(stated) => own == stated,
        (Some(Ty::Std(own, _)), Some(Ty::Std(stated, _))) if own != stated => false,
        (Some(Ty::Ref(..)), Some(Ty::Std(..) | Ty::Local(..))) => false,
        (None, Some(_)) if number && typed.digits(error).is_some() => true,
        _ => return,
    };
    let returns = body
        .around(n)
        .next()
        .is_some_and(|p| p.kind() == N::Expression && word(p, "return"));
    let keyword = if returns { "" } else { "return " };
    let into = if same { "" } else { ".into()" };
    hit.replace(MACHINE, format!("{keyword}{before}{}{into}{after}", src(error)));
}

/// `significant_drop_in_scrutinee`. The rule reads the drop code of each temporary, so only one form has a port:
/// `match x.lock().unwrap().len()` with two arms, the last one `_`.
pub(super) fn locked(m: &Match<'_>, out: &mut Output) {
    let guard = method(m.scrutinee, "len")
        .and_then(|v| method(v, "unwrap"))
        .and_then(|v| method(v, "lock"));
    let [first, last] = m.arms.as_slice() else { return };
    if guard.is_some() && first.guard.is_none() && last.guard.is_none() && last.pattern.map(src) == Some("_") {
        let end = m.node.range().end;
        out.add(
            "clippy::significant_drop_in_scrutinee",
            "temporary with significant `Drop` in `match` scrutinee will live until the end of the `match` expression",
            m.scrutinee.range(),
        )
        .also(end..end);
    }
}
