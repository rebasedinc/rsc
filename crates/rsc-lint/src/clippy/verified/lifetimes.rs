use super::*;
use rsc_resolve::{Named, PRELUDE};

pub(super) const ROWS: &[Row] = &[
    Row(
        "elidable_lifetime_names extra_unused_lifetimes needless_lifetimes",
        Check::Node(&[Form::Fn], lifetime),
    ),
    Row(
        "elidable_lifetime_names extra_unused_lifetimes needless_lifetimes",
        Check::Node(&[Form::Impl], impl_lifetimes),
    ),
    Row(
        "extra_unused_type_parameters",
        Check::Node(&[Form::Fn], parameters::unused),
    ),
    Row(
        "needless_maybe_sized trait_duplication_in_bounds type_repetition_in_bounds",
        Check::Node(&[Form::Fn], bounds),
    ),
    Row("mismatching_type_param_order", Check::Node(&[Form::Impl], order)),
    Row(
        "implied_bounds_in_impls unnecessary_literal_bound",
        Check::Node(&[Form::Fn], results),
    ),
    Row(
        "redundant_static_lifetimes",
        Check::Node(&[Form::Const, Form::Static], constant),
    ),
    Row(
        "single_char_lifetime_names",
        Check::Node(&[Form::LifetimeParameter], |_, n, out| {
            if n.range().len() == 2 {
                out.add(
                    "clippy::single_char_lifetime_names",
                    "single-character lifetime names are likely uninformative",
                    n.range(),
                );
            }
        }),
    ),
];

fn order<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some(t) = child(i, N::Type).filter(|_| child(i, N::Generics).is_some()) else {
        return;
    };
    let Some((key, _)) = src(t).split_once('<') else { return };
    let declared = items(cx.root).find(|s| name(*s) == Some(key));
    let Some(decl) = declared.and_then(|s| child(s, N::Generics)) else {
        return;
    };
    let order = src(decl)
        .trim_matches(['<', '>'])
        .split(',')
        .map(str::trim)
        .filter(|p| !p.starts_with('\'') && !p.starts_with("const "))
        .map(|p| p.split([':', '=']).next().unwrap_or_default().trim())
        .collect::<Vec<_>>();
    // Only a direct argument counts. `R` in `FileReader<BufReader<R>>` is no argument (arrow-ipc).
    let mut end = 0;
    let direct = nodes(t, N::Type).skip(1).filter(|n| {
        let outer = n.range().start >= end;
        if outer {
            end = n.range().end;
        }
        outer
    });
    for (idx, n) in direct.enumerate() {
        let v = src(n);
        if order.contains(&v) && order.get(idx) != Some(&v) {
            out.add(
                "clippy::mismatching_type_param_order",
                format!(
                    "`{key}` has a similarly named generic type parameter `{v}` in its declaration, but in a different order"
                ),
                n.range(),
            );
        }
    }
}

fn results<'a>(_: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some(t) = child(i, N::Type) else { return };
    if src(t) == "&str" && tail(i).is_some_and(|x| x.kind() == N::Literal && src(x).starts_with('"')) {
        out.add(
            "clippy::unnecessary_literal_bound",
            "returning a `str` unnecessarily tied to the lifetime of arguments",
            t.range(),
        )
        .replace(MACHINE, "&'static str");
    }
    if let Some(bound) = src(t)
        .strip_prefix("impl ")
        .and_then(|s| s.strip_suffix(" + ExactSizeIterator"))
        && let Some(generics) = bound.strip_prefix("Iterator")
        && generics.starts_with("<Item=")
        && let Some(r) = sub(t, bound)
    {
        out.add(
            "clippy::implied_bounds_in_impls",
            "this bound is already specified as the supertrait of `ExactSizeIterator`",
            r.clone(),
        )
        .parts(
            MACHINE,
            vec![(r.start..r.end + 3, String::new()), (end_of(t), generics.into())],
        );
    }
}

// Types of other crates whose paths hold no hidden lifetime. Another type can hide one, as `Formatter` does.
const FREE: &[&str] = &[
    "Self",
    "String",
    "Vec",
    "Option",
    "Result",
    "Box",
    "Rc",
    "Arc",
    "HashMap",
    "HashSet",
    "BTreeMap",
    "BTreeSet",
    "VecDeque",
    "PathBuf",
    "OsString",
    "Cell",
    "RefCell",
    "Mutex",
    "RwLock",
    "PhantomData",
    "NonNull",
    "Duration",
    "bool",
    "char",
    "str",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "f32",
    "f64",
];

/// The lifetimes of signature types as the pinned `RefVisitor` collects them: each named, `'static` or `'_` lifetime
/// and the hidden lifetime of each reference, in order, with whether it follows `&`. A lifetime inside `Fn(..)` or
/// `fn(..)` belongs to a nested elision site. A trait object with its own lifetime stops the check. A type or a trait
/// that can hide a lifetime makes the count uncertain.
#[derive(Default)]
struct Lifetimes<'a> {
    lts: Vec<(&'a str, Span, bool)>,
    nested: Vec<&'a str>,
    object: bool,
    uncertain: bool,
}

impl<'a> Lifetimes<'a> {
    fn scan(&mut self, n: Node<'a>, i: Node<'_>, cx: &Cx<'_>) {
        // The path at its last name, with whether it names a trait.
        let paths: Vec<(usize, Node<'_>, bool)> = nodes(n, N::Type)
            .flat_map(|t| {
                let bounds = word(t, "dyn") || word(t, "impl");
                t.child_nodes()
                    .filter(|p| p.kind() == N::Path)
                    .filter_map(move |p| Some((last_name(p)?, p, bounds)))
            })
            .collect();
        let tokens: Vec<(Kind, Span, &str)> = n
            .tokens()
            .filter(|(k, _)| !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
            .map(|(k, r)| (k, r.clone(), slice(n, r)))
            .collect();
        let text = |k: usize| tokens.get(k).map_or("", |t| t.2);
        let mut depth = 0usize;
        // The bracket depth where a nested elision site starts, and whether its parameter list closed.
        let mut nested: Option<(usize, bool)> = None;
        for (k, (kind, r, t)) in tokens.iter().enumerate() {
            match *t {
                "(" | "[" | "<" => {
                    if *t == "("
                        && nested.is_none()
                        && matches!(text(k.wrapping_sub(1)), "Fn" | "FnMut" | "FnOnce" | "fn")
                    {
                        nested = Some((depth, false));
                    }
                    depth += 1;
                    continue;
                }
                ">" if text(k.wrapping_sub(1)) == "-" => continue,
                ")" | "]" | ">" => {
                    depth = depth.saturating_sub(1);
                    if let Some((start, _)) = nested {
                        if depth < start {
                            nested = None;
                        } else if depth == start {
                            nested = Some((start, true));
                        }
                    }
                    continue;
                }
                "," | "+" | "=" if nested.is_some_and(|(start, closed)| closed && depth == start) => {
                    nested = None;
                }
                _ => {}
            }
            let inner = nested.is_some();
            match kind {
                Kind::Lifetime => {
                    let by_ref = text(k.wrapping_sub(1)) == "&";
                    if inner {
                        self.nested.push(*t);
                    } else if text(k.wrapping_sub(1)) == "+" && tokens.iter().take(k).any(|x| x.2 == "dyn") {
                        self.object = true;
                    } else {
                        self.lts.push((*t, r.clone(), by_ref));
                    }
                }
                _ if *t == "&" && !inner && !matches!(tokens.get(k + 1), Some((Kind::Lifetime, ..))) => {
                    self.lts.push(("", r.clone(), true));
                }
                Kind::Ident if !inner => {
                    let path = text(k + 1) == ":" && text(k + 2) == ":";
                    let explicit = text(k + 1) == "<" && matches!(tokens.get(k + 2), Some((Kind::Lifetime, ..)));
                    let keyword = matches!(
                        *t,
                        "dyn" | "impl" | "mut" | "const" | "unsafe" | "extern" | "fn" | "for" | "as" | "self"
                    );
                    if !(path || explicit || keyword) {
                        self.uncertain |= match paths.iter().find(|(at, ..)| *at == r.start) {
                            Some((_, p, bounds)) => hides(*p, *bounds, i, cx),
                            None => !FREE.contains(t),
                        };
                    }
                }
                _ => {}
            }
        }
    }
}

// More types of the standard library without a lifetime. Another crate can use one of these names.
const STANDARD: [&str; 7] = ["CStr", "CString", "File", "Instant", "OsStr", "Path", "SystemTime"];

// The start of the last name of a path.
fn last_name(path: Node<'_>) -> Option<usize> {
    let names = path.children().filter_map(|c| match c {
        Element::Token(Kind::Ident | Kind::RawIdent, r) => Some(r.start),
        _ => None,
    });
    names.last()
}

/// Whether a path without a lifetime argument in the signature of `i` can hide a lifetime. The declaration of the crate
/// decides. No trait of the standard library has a lifetime parameter, and `bounds` tells that the path names a trait.
fn hides(path: Node<'_>, bounds: bool, i: Node<'_>, cx: &Cx<'_>) -> bool {
    let names = defaults::words(path);
    let known = names.last().is_some_and(|name| FREE.contains(name));
    match cx.krate.facts.named(cx.file, i.range().start, &names, false) {
        Some(Named::Local(file, start)) => cx
            .definition(file, start)
            .is_none_or(|d| child(d, N::Generics).is_some_and(|g| child(g, N::LifetimeParameter).is_some())),
        // A generic parameter or a name of the prelude.
        Some(Named::Free) => false,
        Some(Named::Glob(true)) => !known && !names.last().is_some_and(|name| PRELUDE.contains(name)),
        Some(Named::Foreign(whole)) if ["std::", "core::", "alloc::"].iter().any(|k| whole.starts_with(k)) => {
            !bounds && !known && !names.last().is_some_and(|name| STANDARD.contains(name))
        }
        Some(Named::Foreign(_)) if bounds => true,
        // The associated type of a type parameter or of `Self`, such as `T::Item`.
        None if names.len() == 2 && parameter(i, &names) => false,
        _ => !known,
    }
}

// Whether the first name of a path is `Self` or a type parameter of the function.
pub(super) fn parameter(i: Node<'_>, names: &[&str]) -> bool {
    let mut own = child(i, N::Generics)
        .into_iter()
        .flat_map(|g| g.child_nodes().filter(|n| n.kind() == N::TypeParameter));
    names
        .first()
        .is_some_and(|first| *first == "Self" || own.any(|p| src(p) == *first))
}

/// The pinned `needless_lifetimes` and `elidable_lifetime_names` follow `could_use_elision`. A lifetime parameter can
/// go when it occurs once among the input lifetimes, and either it is the only input lifetime or the output does not
/// use it. The input lifetimes include the hidden lifetime of each reference and of `&self`, `'_` and `'static`.
/// Elision is impossible with a lifetime in a bound or a `where` clause, a lifetime of the enclosing item, a trait
/// object with its own lifetime, an own lifetime in `impl`, `dyn` or `fn(..)`, or a named lifetime in the body.
/// The edit removes each elidable parameter and its comma, `'a ` after `&`, and turns other uses into `'_`.
fn lifetime<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    // The pinned rules read no function of an `extern` block.
    let foreign = cx.item.is_some_and(|o| form(o) == Form::ExternBlock);
    let Some(g) = child(i, N::Generics).filter(|_| !foreign) else {
        return;
    };
    let names: Vec<_> = g.child_nodes().filter(|n| n.kind() == N::LifetimeParameter).collect();
    if names.is_empty() {
        return;
    }
    let ids: Vec<&str> = names.iter().map(|n| src(*n)).collect();
    // `check_fn_inner` returns before both checks for a lifetime in a bound or a `where` clause (sqlx: `'q: 'e`).
    let bounded = g.tokens().any(|(k, r)| {
        matches!(k, Kind::Lifetime) && !names.iter().any(|n| n.range() == r) && !matches!(slice(g, r), "'static" | "'_")
    }) || names
        .iter()
        .any(|n| slice(g, n.range().end..g.range().end).trim_start().starts_with(':'))
        || child(i, N::Where).is_some_and(|w| w.tokens().any(|(k, _)| matches!(k, Kind::Lifetime)));
    if bounded {
        return;
    }
    // The result of an `async fn` captures each lifetime, so none is unused. The pinned rule reports no unused lifetime
    // of a method in a trait implementation.
    let explicit = cx.parents(i).any(|p| form(p) == Form::Impl && word(p, "for"));
    let unused: Vec<_> = names
        .iter()
        .filter(|n| {
            let id = src(**n);
            !explicit
                && !word(i, "async")
                && params(i).all(|p| occurrences(p, id).next().is_none())
                && occurrences(i, id).take(2).count() == 1
        })
        .collect();
    elide(i, g, &names, &ids, cx, out);
    for n in unused {
        out.add(
            "clippy::extra_unused_lifetimes",
            "this lifetime isn't used in the function definition",
            n.range(),
        );
    }
}

fn elide(i: Node<'_>, g: Node<'_>, names: &[Node<'_>], ids: &[&str], cx: &Cx<'_>, out: &mut Output) {
    let sig = signature(i);
    let uses_own = |n: Node<'_>| ids.iter().any(|id| occurrences(n, id).next().is_some());
    let foreign = i.tokens().any(|(k, r)| {
        matches!(k, Kind::Lifetime)
            && sig.contains(&r.start)
            && !matches!(slice(i, r.clone()), "'static" | "'_")
            && !ids.contains(&slice(i, r))
    });
    // An own lifetime in `impl Trait` of a parameter is a bound of a hidden type parameter. A result type such as
    // `impl Iterator<Item = &'a u8>` counts as output (driver probe lifetimes77).
    let wrapped = params(i).flat_map(|p| nodes(p, N::Type)).any(|t| {
        ["impl ", "fn(", "unsafe ", "extern "]
            .iter()
            .any(|k| src(t).starts_with(k))
            && uses_own(t)
    }) || nodes(i, N::Type).any(|t| {
        sig.contains(&t.range().start)
            && ["fn(", "unsafe ", "extern "].iter().any(|k| src(t).starts_with(k))
            && uses_own(t)
    });
    let explicit_self = params(i).any(|p| src(p).starts_with("self:") || src(p).starts_with("mut self:"));
    let body = child(i, N::Block).is_some_and(|b| {
        let tokens: Vec<_> = b
            .tokens()
            .filter(|(k, _)| !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
            .collect();
        tokens.iter().enumerate().any(|(k, (kind, r))| {
            let text = |at: usize| tokens.get(at).map_or("", |(_, r)| slice(b, r.clone()));
            matches!(kind, Kind::Lifetime)
                && !matches!(slice(b, r.clone()), "'static" | "'_")
                && text(k + 1) != ":"
                && !matches!(text(k.wrapping_sub(1)), "break" | "continue")
        })
    });
    if foreign || wrapped || explicit_self || body {
        return;
    }
    let mut inputs = Lifetimes::default();
    for p in params(i) {
        match child(p, N::Type) {
            Some(t) => inputs.scan(t, i, cx),
            // `&self`, `&'a self` or `&mut self`.
            None => inputs.scan(p, i, cx),
        }
    }
    let mut output = Lifetimes::default();
    if let Some(t) = child(i, N::Type) {
        output.scan(t, i, cx);
    }
    if inputs.object || output.object || inputs.nested.iter().chain(&output.nested).any(|n| ids.contains(n)) {
        return;
    }
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for (name, _, _) in &inputs.lts {
        if !ids.contains(name) {
            continue;
        }
        match counts.iter_mut().find(|(n, _)| *n == *name) {
            Some((_, c)) => *c += 1,
            None => counts.push((*name, 1)),
        }
    }
    let single = inputs.lts.len() == 1 && !inputs.uncertain;
    let elidable: Vec<&str> = counts
        .into_iter()
        .filter(|(name, c)| *c == 1 && (single || !output.lts.iter().any(|(n, ..)| n == name)))
        .map(|(name, _)| name)
        .collect();
    if elidable.is_empty() {
        return;
    }
    let uses: Vec<(Span, bool)> = inputs
        .lts
        .iter()
        .chain(&output.lts)
        .filter(|(name, ..)| elidable.contains(name))
        .map(|(_, r, by_ref)| (r.clone(), *by_ref))
        .collect();
    // The driver gives an `async fn` no edit, as its uses point at the declaration.
    report(i, g, names, &elidable, &uses, !word(i, "async"), out);
}

/// Report the elidable lifetimes of a function or an impl as `report_elidable_lifetimes` does. The spans are the
/// parameters, then each use. The edit removes the whole list, or each parameter with one comma, `'a ` after `&`, and
/// turns other uses into `'_`. A use other than a reference makes it `elidable_lifetime_names`.
fn report(
    i: Node<'_>,
    g: Node<'_>,
    names: &[Node<'_>],
    elidable: &[&str],
    uses: &[(Span, bool)],
    edit: bool,
    out: &mut Output,
) {
    // The generic parameters, split at the commas outside brackets.
    let inner = g.range().start + 1..g.range().end.saturating_sub(1);
    let mut list = Vec::new();
    let (mut depth, mut from) = (0usize, inner.start);
    for (_, r) in g.tokens() {
        if !inner.contains(&r.start) {
            continue;
        }
        match slice(g, r.clone()) {
            "<" | "(" | "[" => depth += 1,
            ">" | ")" | "]" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                list.push(from..r.start);
                from = r.end;
            }
            _ => {}
        }
    }
    list.push(from..inner.end);
    let params: Vec<Span> = list
        .into_iter()
        .filter_map(|r| {
            let text = slice(g, r.clone());
            let start = r.start + text.len() - text.trim_start().len();
            let end = r.start + text.trim_end().len();
            (start < end).then_some(start..end)
        })
        .collect();
    let defs: Vec<Span> = elidable
        .iter()
        .filter_map(|e| names.iter().find(|n| src(**n) == *e).map(|n| n.range()))
        .collect();
    let mut edits = Vec::new();
    if defs.len() == params.len() {
        edits.push((g.range(), String::new()));
    } else {
        let mut end: Option<usize> = None;
        for d in defs.iter().rev() {
            let Some(idx) = params.iter().position(|p| p.start == d.start) else {
                return;
            };
            match params.get(idx + 1) {
                Some(next) if end != Some(idx + 1) => edits.push((d.start..next.start, String::new())),
                _ => {
                    end = Some(idx);
                    let Some(prev) = idx.checked_sub(1).and_then(|p| params.get(p)) else {
                        return;
                    };
                    edits.push((prev.end..d.end, String::new()));
                }
            }
        }
    }
    let mut named = false;
    for (r, by_ref) in uses {
        if *by_ref {
            let gap = slice(i, r.end..i.range().end);
            edits.push((r.start..r.end + gap.len() - gap.trim_start().len(), String::new()));
        } else {
            named = true;
            edits.push((r.clone(), "'_".into()));
        }
    }
    let message = format!(
        "the following explicit lifetimes could be elided: {}",
        elidable.join(", ")
    );
    let rule = if named {
        "clippy::elidable_lifetime_names"
    } else {
        "clippy::needless_lifetimes"
    };
    let Some(first) = defs.into_iter().chain(uses.iter().map(|(r, _)| r.clone())).next() else {
        return;
    };
    let hit = out.add(rule, message, first);
    if edit {
        hit.parts(MACHINE, edits);
    }
}
/// The pinned `report_extra_impl_lifetimes` and `report_elidable_impl_lifetimes`. An impl lifetime that the impl uses
/// once, in its header and outside a bound or a `where` clause, can go (num-bigint-dig: `impl<'a> Not for &'a BigInt`,
/// fiat-crypto, ron, combine: 230 missed findings). A lifetime that the impl does not use is unused.
fn impl_lifetimes<'a>(_: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some(g) = child(i, N::Generics) else { return };
    let names: Vec<_> = g.child_nodes().filter(|n| n.kind() == N::LifetimeParameter).collect();
    if names.is_empty() {
        return;
    }
    // The header ends at the body of the impl.
    let end = i.range().end;
    let header = i
        .children()
        .find_map(|c| match c {
            Element::Token(_, r) if slice(i, r.clone()) == "{" => Some(r.start),
            _ => None,
        })
        .unwrap_or(end);
    let clause = child(i, N::Where).map(|w| w.range());
    let bound = |r: &Span| g.range().contains(&r.start) || clause.as_ref().is_some_and(|w| w.contains(&r.start));
    let (mut elidable, mut uses) = (Vec::new(), Vec::new());
    for n in &names {
        let id = src(*n);
        // `'b: 'a` uses `'b` in a predicate too, so it stays.
        if slice(g, n.range().end..g.range().end).trim_start().starts_with(':') {
            continue;
        }
        let all: Vec<Span> = occurrences(i, id).filter(|r| *r != n.range()).collect();
        match all.as_slice() {
            [] => {
                out.add(
                    "clippy::extra_unused_lifetimes",
                    "this lifetime isn't used in the impl",
                    n.range(),
                );
            }
            [only] if !bound(only) && only.start < header => {
                let by_ref = i.source().get(..only.start).is_some_and(|b| b.ends_with(b"&"));
                elidable.push(id);
                uses.push((only.clone(), by_ref));
            }
            _ => {}
        }
    }
    if !elidable.is_empty() {
        report(i, g, &names, &elidable, &uses, true, out);
    }
}
fn bounds<'a>(_: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some(g) = child(i, N::Generics) else { return };
    let Some(param) = child(g, N::TypeParameter) else {
        return;
    };
    let key = src(param);
    let Some((_, bounds)) = src(g).trim_matches(['<', '>']).split_once(':') else {
        return;
    };
    if let Some(w) = child(i, N::Where) {
        for v in src(w).trim_start_matches("where ").split(',').map(str::trim) {
            if v.strip_prefix(key).is_some_and(|s| s.starts_with(':'))
                && let Some(r) = sub(w, v)
            {
                out.add(
                    "clippy::type_repetition_in_bounds",
                    format!("type `{key}` has already been used as a bound predicate"),
                    r,
                );
            }
        }
    }
    if let (Some(r), Some(_), Some(edit)) = (sub(g, "?Sized"), token(g, "Copy"), sub(g, " + ?Sized")) {
        out.add(
            "clippy::needless_maybe_sized",
            "`?Sized` bound is ignored because of a `Sized` requirement",
            r,
        )
        .edit(edit, REVIEW, "");
    }
    let mut seen = Vec::new();
    let mut duplicate = false;
    for bound in bounds.split('+').map(str::trim) {
        if seen.contains(&bound) {
            duplicate = true
        } else {
            seen.push(bound);
        }
    }
    if duplicate && let Some(r) = sub(g, bounds) {
        out.add(
            "clippy::trait_duplication_in_bounds",
            "these bounds contain repeated elements",
            r,
        )
        .replace(MACHINE, seen.join(" + "));
    }
}

// A reference in the type of a constant or a static is `'static` without a lifetime.
fn constant<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let member = |o: Node<'_>| matches!(form(o), Form::Impl | Form::Trait | Form::ExternBlock);
    if cx.minor < 17 || cx.item.is_some_and(member) {
        return;
    }
    let kind = if form(i) == Form::Const { "constants" } else { "statics" };
    if let Some(ty) = child(i, N::Type) {
        borrowed(ty, kind, out);
    }
}

// Only a reference, a tuple and an array give the lifetime to the types in them.
fn borrowed(ty: Node<'_>, kind: &str, out: &mut Output) {
    let list = |t: Node<'_>| src(t).starts_with('[') || src(t).starts_with('(') && (word(t, ",") || first(t).is_none());
    if let Some(target) = child(ty, N::Type).filter(|_| src(ty).starts_with('&')) {
        let mut words = tokens(ty).skip(1);
        let path = first(target).is_some_and(|p| p.kind() == N::Path && p.range() == target.range());
        if let Some(("'static", span)) = words.next()
            && (path || list(target))
        {
            let mode = if words.next().is_some_and(|(w, _)| w == "mut") {
                "mut "
            } else {
                ""
            };
            out.add(
                "clippy::redundant_static_lifetimes",
                format!("{kind} have by default a `'static` lifetime"),
                span,
            )
            .edit(ty.range(), MACHINE, format!("&{mode}{}", src(target)));
        }
        borrowed(target, kind, out);
    } else if list(ty) {
        for part in ty.child_nodes().filter(|n| n.kind() == N::Type) {
            borrowed(part, kind, out);
        }
    }
}
