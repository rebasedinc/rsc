use super::*;
use rsc_resolve::{Named, Visibility};

/// A generic parameter of an item.
pub(super) struct Parameter<'a> {
    pub(super) name: &'a str,
    /// The type that stands for the parameter when a use states none.
    pub(super) default: Option<Node<'a>>,
    ty: bool,
    /// The name of a type or a lifetime, or a whole constant.
    range: Span,
    /// The end of the parameter with its bounds.
    end: usize,
    bounds: Vec<Node<'a>>,
    /// A predicate of the `where` clause bounds the parameter.
    clause: bool,
}

/// The pinned `extra_unused_type_parameters`: a function with a body that does not use a type parameter. A bound of the
/// parameter itself is no use. A trait that is not exported can be a marker for the caller, so its bound keeps the
/// parameter.
pub(super) fn unused<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let body = child(f, N::Block).filter(|b| b.child_nodes().any(|n| n.kind() != N::Attribute));
    let (Some(list), Some(body)) = (child(f, N::Generics), body) else {
        return;
    };
    // A trait fixes the parameters of its methods, and a setting keeps the parameters of an exported function.
    let fixed = |o| form(o) == Form::Trait || form(o) == Form::Impl && word(o, "for");
    let api = cx.config.boolean("avoid-breaking-exported-api") == Some(true);
    if cx.item.is_some_and(fixed) || api && !cx.private(f) {
        return;
    }
    let mut all = parameters(list);
    let mut declared: Vec<Span> = all.iter().map(|p| p.range.clone()).collect();
    let mut subject = None;
    for n in child(f, N::Where).into_iter().flat_map(|w| w.child_nodes()) {
        match n.kind() {
            N::Type => {
                let mut own = n;
                while let Some(inner) = child(own, N::Type).filter(|_| src(own).starts_with('&')) {
                    own = inner;
                }
                subject = all.iter().position(|p| p.ty && p.name == src(own));
                if let Some(p) = subject.and_then(|i| all.get_mut(i)) {
                    p.clause = true;
                    declared.push(own.range());
                }
            }
            N::Path => {
                if let Some(p) = subject.and_then(|i| all.get_mut(i)) {
                    p.bounds.push(n);
                }
            }
            _ => {}
        }
    }
    // A nested item cannot name the parameters of the function.
    let nested: Vec<Span> = nodes(body, N::Item).map(|i| i.range()).collect();
    let used = |p: &Parameter<'_>| {
        occurrences(f, p.name)
            .any(|r| !declared.contains(&r) && !nested.iter().any(|n| n.start <= r.start && r.end <= n.end))
    };
    let extra: Vec<usize> = (0..all.len())
        .filter(|i| {
            let p = &all[*i];
            p.ty && !used(p) && p.bounds.iter().all(|b| exported(*b, f, cx))
        })
        .collect();
    let Some(&first) = extra.first() else { return };
    let names: Vec<&str> = extra.iter().map(|i| all[*i].name).collect();
    let message = if extra.len() == 1 {
        format!(
            "type parameter `{}` goes unused in function definition",
            all[first].name
        )
    } else {
        format!("type parameters go unused in function definition: {}", names.join(", "))
    };
    let whole = |p: &Parameter<'_>| p.range.start..p.end;
    // An edit would leave the predicates of the `where` clause.
    let edit = !extra.iter().any(|i| all[*i].clause);
    let spans: Vec<Span> = if !edit {
        extra.iter().map(|i| whole(&all[*i])).collect()
    } else if extra.len() == all.len() {
        vec![list.range()]
    } else {
        // Each range ends at the next parameter that stays, or starts after the last one that stays.
        let mut end = None;
        let mut ranges: Vec<Span> = extra
            .iter()
            .rev()
            .map(|&i| match all.get(i + 1) {
                Some(next) if end != Some(i + 1) => all[i].range.start..next.range.start,
                _ => {
                    end = Some(i);
                    let before = i.checked_sub(1).map_or(all[i].range.start, |b| all[b].end);
                    before..all[i].end
                }
            })
            .collect();
        ranges.reverse();
        ranges
    };
    let hit = out.add("clippy::extra_unused_type_parameters", message, spans[0].clone());
    if edit {
        hit.parts(REVIEW, spans.into_iter().map(|r| (r, String::new())).collect());
    }
}

pub(super) fn parameters(list: Node<'_>) -> Vec<Parameter<'_>> {
    let mut all: Vec<Parameter<'_>> = Vec::new();
    let (mut constant, mut open) = (None, false);
    for c in list.children() {
        let range = match &c {
            Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => continue,
            Element::Token(_, r) => r.clone(),
            Element::Node(n) => n.range(),
        };
        let mut start = |name, ty, range: Span| {
            open = true;
            all.push(Parameter {
                name,
                default: None,
                ty,
                end: range.end,
                range,
                bounds: Vec::new(),
                clause: false,
            });
        };
        match c {
            Element::Token(Kind::Punct(b',' | b'>'), _) => open = false,
            Element::Token(Kind::Keyword, r) if slice(list, r.clone()) == "const" => constant = Some(r.start),
            Element::Token(Kind::Ident, r) if constant.is_some() => {
                let at = constant.take().unwrap_or(r.start);
                start(slice(list, r.clone()), false, at..r.end);
            }
            Element::Node(n) if matches!(n.kind(), N::TypeParameter | N::LifetimeParameter) => {
                start(src(n), n.kind() == N::TypeParameter, n.range());
            }
            Element::Node(n) if n.kind() == N::Path => {
                if let Some(p) = all.last_mut().filter(|_| open) {
                    p.bounds.push(n);
                }
            }
            Element::Node(n) if n.kind() == N::Type => {
                if let Some(p) = all.last_mut().filter(|p| open && p.ty) {
                    p.default = Some(n);
                }
            }
            _ => {}
        }
        if let Some(p) = all.last_mut().filter(|_| open) {
            p.end = p.end.max(range.end);
        }
    }
    all
}

// Whether the trait of a bound is of another crate or exported. A trait that the facts do not know counts as private.
fn exported(bound: Node<'_>, f: Node<'_>, cx: &Cx<'_>) -> bool {
    let names = defaults::words(bound);
    match cx.krate.facts.named(cx.file, f.range().start, &names, false) {
        None => false,
        Some(Named::Local(file, start)) => cx
            .definition(file, start)
            .and_then(|t| cx.krate.facts.item(file, t)?.effective)
            .is_some_and(|e| e.reexported == Visibility::Public),
        Some(_) => true,
    }
}
