//! The rules on calls that take an iterator.

use super::super::maps::arms;
use super::*;
use references::prefix;

/// The pinned `iter_kv_map`: a closure that takes only the key or only the value of each entry of a map.
pub(super) fn entries<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let Some(iter) = Call::of(call.receiver).filter(|c| matches!(c.name, "iter" | "into_iter") && c.args.is_empty())
    else {
        return;
    };
    let (Some(closure), true) = (Closure::of(f), iter.name == "iter" || body.minor >= 54) else {
        return;
    };
    let [entry] = closure.parameters[..] else { return };
    let (true, [key, value]) = (
        src(entry).starts_with('('),
        &entry.child_nodes().collect::<Vec<_>>()[..],
    ) else {
        return;
    };
    let unused = |p: Node<'_>| {
        src(p) == "_" || named(p).is_some_and(|name| name.starts_with('_') && !mentions(closure.body, name))
    };
    let (part, kept, name) = match (named(*key), named(*value)) {
        (_, Some(name)) if unused(*key) => ("value", *value, name),
        (Some(name), _) if unused(*value) => ("key", *key, name),
        _ => return,
    };
    let Some(map) = body.owner(iter.receiver, &["HashMap", "BTreeMap"]) else {
        return;
    };
    // `into_iter` on a reference gives the same items as `iter` or `iter_mut`.
    let mut place = &map;
    while let Ty::Ref(_, inner) = place
        && inner.is_ref()
    {
        place = inner;
    }
    let (before, after) = match place {
        _ if iter.name == "iter" => ("", ""),
        Ty::Ref(true, _) if part == "value" => ("", "_mut"),
        Ty::Ref(..) => ("", ""),
        _ => ("into_", ""),
    };
    let source = format!("{}.{before}{part}s{after}()", src(iter.receiver));
    let text = match call.name {
        "map" if names(closure.body, name) => source,
        "flat_map" if names(closure.body, name) => format!("{source}.flatten()"),
        method => {
            let moved = if word(closure.node, "move") { "move " } else { "" };
            format!("{source}.{method}({moved}|{}| {})", src(kept), src(closure.body))
        }
    };
    out.add(
        "clippy::iter_kv_map",
        format!("iterating on a map's {part}s"),
        body.span(call.node),
    )
    .replace(MACHINE, text);
}

/// The pinned `unnecessary_fold`: a `fold` with the meaning of a shorter method.
pub(super) fn fold<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, args: [Node<'a>; 2], out: &mut Output) {
    if body.iterates(call.receiver, "fold") && !reduced(body, call, args, out) {
        optional(body, call, args, out);
    }
}

const FOLD: (&str, &str) = (
    "clippy::unnecessary_fold",
    "this `.fold` can be written more succinctly using another method",
);

// A fold that `any`, `all`, `sum` or `product` states.
fn reduced<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, [init, f]: [Node<'a>; 2], out: &mut Output) -> bool {
    let start = body.typed.value(init).filter(|_| init.kind() == N::Literal);
    let (method, operator, function) = match (src(init), start) {
        ("false", _) => ("any", "||", None),
        ("true", _) => ("all", "&&", None),
        (_, Some(0)) => ("sum", "+", Some(("Add", "add"))),
        (_, Some(1)) => ("product", "*", Some(("Mul", "mul"))),
        _ => return false,
    };
    let edit = if let Some(closure) = Closure::of(f) {
        let [a, b] = closure.parameters[..] else { return false };
        let (Some(sum), Some(item)) = (named(referent(a)), named(referent(b))) else {
            return false;
        };
        let Some((left, right)) = op(unwrapped(unblocked(closure.body)), operator) else {
            return false;
        };
        let takes = |total, other| names(total, sum) && (function.is_none() || names(other, item));
        let test = match (takes(left, right), takes(right, left)) {
            (true, _) => right,
            (_, true) => left,
            _ => return false,
        };
        match function {
            Some(_) => body.summed(call, method),
            None => (!mentions(test, sum)).then(|| format!("{method}(|{}| {})", src(b), src(test))),
        }
    } else if function.is_some_and(|(owner, name)| body.operator(f, owner, name)) {
        body.summed(call, method)
    } else {
        return false;
    };
    let hit = out.add(FOLD.0, FOLD.1, call.tail());
    if let Some(text) = edit {
        // `any` and `all` stop at the first item that decides.
        hit.replace(if function.is_none() { REVIEW } else { MACHINE }, text);
    }
    true
}

// A fold over the items of an `Option`, which `map_or` states.
fn optional<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, [init, f]: [Node<'a>; 2], out: &mut Output) {
    if !(init.kind() == N::Literal || init.kind() == N::Path && body.copied(init) && !body.argument(init)) {
        return;
    }
    let Some(iter) = Call::of(call.receiver).filter(|c| c.args.is_empty()) else {
        return;
    };
    let adapter = match iter.name {
        "iter" => "as_ref().",
        "iter_mut" => "as_mut().",
        "into_iter" => "",
        _ => return,
    };
    let (Some(Ty::Std("Option", _)), Some(closure)) = (body.typed.ty(iter.receiver), Closure::of(f)) else {
        return;
    };
    let [total, item] = closure.parameters[..] else { return };
    let sum = referent(total);
    let uses = match src(sum) {
        "_" => Vec::new(),
        // The function can assign to a `mut` binding.
        name if named(sum) == Some(symbol(name)) => match body.uses(sum, closure.body) {
            Some(uses) => uses,
            None => return,
        },
        _ => return,
    };
    let mut parts = vec![
        (
            iter.receiver.range().end..init.range().start,
            format!(".{adapter}map_or("),
        ),
        (total.range().start..item.range().start, String::new()),
    ];
    parts.extend(uses.into_iter().map(|r| (r, src(init).to_owned())));
    out.add(FOLD.0, FOLD.1, call.tail()).parts(MACHINE, parts);
}

/// The pattern under each `&`.
pub(super) fn referent(pattern: Node<'_>) -> Node<'_> {
    let mut at = pattern;
    // Each step enters a child, so the depth of the tree bounds the loop.
    while let Some(inner) = one(at).filter(|p| src(at).starts_with('&') && p.kind() == N::Pattern) {
        at = inner;
    }
    at
}

/// The pinned `filter_map` checks: `filter` or `find` with a test, and a `map` that takes the value of that test.
pub(super) fn filtered<'a>(
    body: &Body<'_, '_, 'a>,
    call: &Call<'a>,
    filter: &Call<'a>,
    [test, f]: [Node<'a>; 2],
    out: &mut Output,
) {
    let iterator = body.iterates(filter.receiver, filter.name);
    let span = filter.member.start..call.node.range().end;
    if filter.name == "filter" && calls(f, "unwrap") {
        let option = || matches!(body.typed.ty(filter.receiver), Some(Ty::Std("Option", _)));
        let found = if calls(test, "is_some") && (iterator || option()) {
            Some(("clippy::option_filter_map", "Some"))
        } else if calls(test, "is_ok") && iterator {
            Some(("clippy::result_filter_map", "Ok"))
        } else {
            None
        };
        if let Some((rule, variant)) = found {
            out.add(rule, format!("`filter` for `{variant}` followed by `unwrap`"), span)
                .replace(MACHINE, "flatten()");
            return;
        }
    }
    let (Some(test), Some(map), true) = (Closure::of(test), Closure::of(f), iterator) else {
        return;
    };
    let ([x], Some(y)) = (&test.parameters[..], map.parameter()) else {
        return;
    };
    let value = one(*x).filter(|_| src(*x).starts_with('&')).unwrap_or(*x);
    let Some(x_name) = named(value) else { return };
    let Some((mode, edit)) = body
        .merged(&test, &map, x_name, y, value.range() != x.range())
        .or_else(|| destructured(&test, &map, x_name, y).map(|text| (MACHINE, Some(text))))
    else {
        return;
    };
    let (name, rule) = if filter.name == "find" {
        ("find", "clippy::manual_find_map")
    } else {
        ("filter", "clippy::manual_filter_map")
    };
    let message = format!("`{name}(..).map(..)` can be simplified as `{name}_map(..)`");
    let hit = out.add(rule, message, span);
    if let Some(text) = edit {
        hit.replace(mode, format!("{name}_map(|{y}| {text})"));
    }
}

// Whether a function is this method, by its path or by a closure that calls it on its parameter.
fn calls(f: Node<'_>, method: &str) -> bool {
    let Some(closure) = Closure::of(f) else {
        return leaf(unwrapped(f)) == Some(method);
    };
    Call::of(unblocked(closure.body)).is_some_and(|c| {
        c.name == method
            && closure
                .parameters
                .first()
                .and_then(|p| named(*p))
                .is_some_and(|x| names(c.receiver, x))
    })
}

// `matches!(x, Path(_))` and the code that takes the value of that variant.
fn destructured(test: &Closure<'_>, map: &Closure<'_>, x: &str, y: &str) -> Option<String> {
    let tree = child(test.body, N::TokenTree).filter(|_| called(test.body) == Some("matches"))?;
    let (scrutinee, pattern) = src(tree).get(1..src(tree).len() - 1)?.split_once(',')?;
    let (path, rest) = pattern.trim().trim_end_matches(',').split_once('(')?;
    // Another test in the pattern, or a guard, has no place in the edit.
    let open = rest
        .strip_suffix(')')?
        .chars()
        .all(|c| matches!(c, '_' | '.' | ',') || c.is_whitespace());
    let (value, taken, body, other) = if let Some((condition, then, other)) = branches(map.body) {
        let mut parts = condition.child_nodes().filter(|_| condition.kind() == N::Let);
        (parts.nth(1)?, first(condition)?, then, other?)
    } else {
        let [some, other] = &arms(map.body).filter(|_| word(map.body, "match"))?[..] else {
            return None;
        };
        if some.guard.is_some() || other.guard.is_some() || src(other.pattern?) != "_" {
            return None;
        }
        (first(map.body)?, some.pattern?, some.body, other.body)
    };
    let kept = arg(taken).filter(|_| taken.child_nodes().count() == 2)?;
    (open
        && scrutinee.trim() == x
        && names(value, y)
        && src(first(taken)?) == path.trim_end()
        && names(unblocked(body), named(kept)?)
        && matches!(called(unblocked(other)), Some("panic" | "unreachable")))
    .then(|| {
        format!(
            "match {y} {{ {} => Some({}), _ => None }}",
            src(taken),
            named(kept).unwrap_or_default()
        )
    })
}

impl<'a> Body<'_, '_, 'a> {
    /// Whether a method of this name on this receiver is the method of `Iterator`.
    pub(super) fn iterates(&self, receiver: Node<'a>, name: &str) -> bool {
        match self.typed.ty(receiver) {
            Some(ty) if ty.peeled().items().is_some() => true,
            Some(ty) if matches!(ty.peeled(), Ty::Local(..)) => {
                self.typed.types().implements(ty.peeled(), "iter::Iterator") && self.typed.inherent(&ty, name).is_none()
            }
            _ => self.typed.traits(receiver).iter().any(|path| {
                let name = ["std::iter::", "core::iter::"]
                    .iter()
                    .find_map(|m| path.strip_prefix(m));
                matches!(
                    name.unwrap_or(path),
                    "Iterator" | "DoubleEndedIterator" | "ExactSizeIterator" | "FusedIterator"
                )
            }),
        }
    }

    /// The type of a receiver whose method belongs to one of these standard types, also behind a standard owner.
    fn owner(&self, receiver: Node<'a>, names: &[&str]) -> Option<Ty> {
        let ty = self.typed.ty(receiver)?;
        let mut at = ty.clone();
        // Each step enters a part of the type.
        while let Ty::Ref(..) | Ty::Std("Box" | "Rc" | "Arc" | "Cow", _) = at {
            at = self.typed.deref(&at);
        }
        matches!(&at, Ty::Std(name, _) if names.contains(name)).then_some(ty)
    }

    /// Whether the type of a path is `Copy`.
    fn copied(&self, n: Node<'a>) -> bool {
        self.typed.ty(n).is_some_and(|ty| self.typed.copy(&ty)) || self.typed.digits(n).is_some()
    }

    /// Whether a path names a parameter of a closure.
    fn argument(&self, n: Node<'a>) -> bool {
        let locals = self.typed.locals();
        let Some(local) = locals.at(n.range().start).and_then(|i| locals.get(i)) else {
            return false;
        };
        local.kind == rsc_analysis::LocalKind::Binding
            && nodes(self.function, N::Parameter)
                .any(|p| p.range().start <= local.name.start && local.name.end <= p.range().end)
    }

    /// Each use in `code` of the name that a pattern binds. A use in a macro gives none.
    fn uses(&self, pattern: Node<'a>, code: Node<'a>) -> Option<Vec<Span>> {
        let locals = self.typed.locals();
        let index = locals.at(pattern.range().start)?;
        locals
            .names(index)
            .filter(|r| code.range().start <= r.start)
            .map(|r| nodes(code, N::Path).any(|n| n.range() == r).then_some(r))
            .collect()
    }

    /// Whether a path names this function of an operator trait, by the trait or by a number type.
    fn operator(&self, path: Node<'a>, owner: &str, name: &str) -> bool {
        let names = defaults::words(path);
        let Some((last, [.., before])) = names.split_last() else {
            return false;
        };
        let owners = if integer_type(before) {
            &[owner][..]
        } else {
            &names[..names.len() - 1]
        };
        let found = self.typed.named(path.range().start, owners, false);
        path.kind() == N::Path
            && *last == name
            && matches!(found, Some(rsc_resolve::Named::Foreign(whole)) if whole.ends_with(&format!("::ops::{owner}")))
    }

    /// The edit from `fold` to `sum` or `product`, with the type of the result where its place does not state it. The
    /// result of an integer sum has the type of the items.
    fn summed(&self, call: &Call<'a>, method: &str) -> Option<String> {
        if self.settled(call.node)? {
            return Some(format!("{method}()"));
        }
        let ty = self.typed.ty(call.receiver)?;
        match ty.peeled().items()?.peeled() {
            Ty::Std(name, _) if rsc_analysis::INTEGERS.contains(name) => Some(format!("{method}::<{name}>()")),
            _ => None,
        }
    }

    /// Whether the place of a value states its type, as the pinned `needs_turbofish` reads it: a `let` with a type, an
    /// argument whose parameter is no generic type, or the result of a function without an opaque type.
    fn settled(&self, n: Node<'a>) -> Option<bool> {
        let above = ancestors(self.function, n);
        let parent = above.iter().rev().find(|p| bare(**p).range() == p.range())?;
        let expected = self.typed.expected(n);
        match parent.kind() {
            _ if expected.as_ref().is_some_and(|e| e.returned) => {
                let opaque =
                    child(self.function, N::Type).is_some_and(|t| t.tokens().any(|(_, r)| slice(t, r) == "impl"));
                Some(!opaque && !word(self.function, "async"))
            }
            N::Statement if word(*parent, "let") => Some(child(*parent, N::Type).is_some()),
            N::Postfix if method_name(*parent).is_none() && src(*parent).ends_with(')') => match expected {
                Some(e) if e.inferred => Some(false),
                Some(e) if e.ty != Ty::Unknown => Some(true),
                Some(_) => self.generic(*parent, n).filter(|generic| *generic).map(|_| false),
                None => first(*parent).and_then(|f| self.typed.variant(f)).map(|_| false),
            },
            _ if expected.is_some() => None,
            _ => Some(false),
        }
    }

    // Whether the parameter of the function of the crate that takes an argument has a generic parameter as its type.
    fn generic(&self, call: Node<'a>, argument: Node<'a>) -> Option<bool> {
        let (file, start) = self.typed.function(first(call)?)?;
        let item = self.exports.definition(file, start)?;
        let index = call
            .child_nodes()
            .skip(1)
            .position(|a| unwrapped(a).range() == argument.range())?;
        let stated = child(params(item).nth(index)?, N::Type)?;
        let names = child(item, N::Generics)?;
        Some(nodes(names, N::TypeParameter).any(|name| src(name) == src(stated)))
    }

    // The mode and the text of a closure for a test `RECV.is_some()` or `RECV.is_ok()` and a map `RECV.unwrap()`.
    fn merged(
        &self,
        test: &Closure<'a>,
        map: &Closure<'a>,
        x: &str,
        y: &str,
        dereferenced: bool,
    ) -> Option<(&'static str, Option<String>)> {
        let tested = Call::of(test.body).filter(|c| c.args.is_empty())?;
        let taken = Call::of(map.body).filter(|c| matches!(c.name, "unwrap" | "expect" | "unwrap_or"))?;
        let option = match (tested.name, self.typed.ty(tested.receiver)?.peeled()) {
            ("is_some", Ty::Std("Option", _)) => true,
            ("is_ok", Ty::Std("Result", _)) => false,
            _ => return None,
        };
        let value = Call::of(taken.receiver)
            .filter(|c| {
                c.args.is_empty()
                    && matches!(
                        c.name,
                        "clone" | "as_ref" | "copied" | "cloned" | "as_deref" | "as_mut" | "as_deref_mut" | "to_owned"
                    )
            })
            .map_or(taken.receiver, |c| c.receiver);
        // The test takes a reference to the item. A field access and a method of the type look through it.
        let same = |a: Node<'_>, b: Node<'_>| {
            let starred = prefix(a)
                .filter(|(sign, _)| *sign == "*" && !dereferenced)
                .map(|(_, v)| v);
            names(starred.unwrap_or(a), x)
                && names(b, y)
                && (dereferenced || starred.is_some() || {
                    let above = ancestors(test.body, a);
                    match &above[..] {
                        [.., call, member] if member.kind() == N::Postfix && ident(*member).is_some() => {
                            method_name(*call)
                                .filter(|_| first(*call).is_some_and(|m| m.range() == member.range()))
                                .is_none_or(|name| {
                                    self.typed
                                        .ty(b)
                                        .is_some_and(|ty| self.typed.inherent(&ty, name).is_some())
                                })
                        }
                        _ => false,
                    }
                })
        };
        if !(names(tested.receiver, x) && names(value, y)) && !equal::matching(tested.receiver, value, &same) {
            return None;
        }
        let mode = if effects(tested.receiver) { REVIEW } else { MACHINE };
        let text = src(taken.receiver);
        if !option {
            return Some((mode, Some(format!("{text}.ok()"))));
        }
        // The value of the closure is the `Option` behind each reference and each owner.
        let mut ty = self.typed.ty(taken.receiver);
        let mut depth = 0;
        while let Some(own) = ty.as_ref().filter(|t| !matches!(t, Ty::Std("Option", _))) {
            ty = Some(self.typed.deref(own)).filter(|t| *t != Ty::Unknown);
            depth += 1;
        }
        Some((mode, ty.map(|_| format!("{}{text}", "*".repeat(depth)))))
    }
}

/// The pinned `iter_filter_is_some` and `iter_filter_is_ok`: a filter that `flatten` contains.
pub(super) fn kept<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let (rule, message, own, test) = match body.typed.ty(call.receiver).as_ref().and_then(|ty| ty.peeled().items()) {
        Some(Ty::Std("Option", _)) => (
            "clippy::iter_filter_is_some",
            "`filter` for `is_some` on iterator over `Option`",
            "Option",
            "is_some",
        ),
        Some(Ty::Std("Result", _)) => (
            "clippy::iter_filter_is_ok",
            "`filter` for `is_ok` on iterator over `Result`s",
            "Result",
            "is_ok",
        ),
        _ => return,
    };
    let path = |p: Node<'a>| {
        p.kind() == N::Path
            && leaf(p) == Some(test)
            && matches!(body.typed.qualifier(p), Ty::Std(name, _) if name == own)
    };
    let closed = |c: Closure<'a>| {
        let parameter = |n: Node<'a>| {
            identifier(unwrapped(n))
                && c.parameters
                    .iter()
                    .any(|p| named_behind(*p).is_some_and(|name| names(n, name)))
        };
        let value = unwrapped(unblocked(unwrapped(c.body)));
        match Call::any(value) {
            Some(tested) => tested.name == test && parameter(tested.receiver),
            None => first(value).is_some_and(path) && arg(value).is_some_and(parameter),
        }
    };
    let span = body.tail(call);
    let commented = body.function.tokens().any(|(kind, r)| {
        matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)) && span.start <= r.start && r.end <= span.end
    });
    let mapped = body
        .next(call.node)
        .is_some_and(|next| next.name == "map" && next.args.len() == 1);
    if (path(unwrapped(f)) || Closure::of(f).is_some_and(closed)) && !commented && !mapped {
        out.add(rule, message, span).replace(PLACEHOLDERS, "flatten()");
    }
}

/// The pinned `iter_on_single_items` and `iter_on_empty_collections`: `once` or `empty` gives the same iterator. The
/// check stays silent where the place of the iterator can need its type.
pub(super) fn alone<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let list = unwrapped(call.receiver);
    let item = if list.kind() == N::Aggregate && src(list).starts_with('[') && !word(list, ";") {
        let items: Vec<_> = list.child_nodes().collect();
        match items[..] {
            [] => None,
            [item] => Some(item),
            _ => return,
        }
    } else {
        match body.constructed(list) {
            Some(Constructed { variant: "None", .. }) => None,
            Some(Constructed {
                variant: "Some", value, ..
            }) => value,
            _ => return,
        }
    };
    if body.unified(call.node) {
        return;
    }
    let (rule, held, text) = if let Some(item) = item {
        let borrow = match call.name {
            "iter" => "&",
            "iter_mut" => "&mut ",
            _ => "",
        };
        let text = format!("{}::iter::once({borrow}{})", body.library(), src(item));
        ("clippy::iter_on_single_items", "a collection with only one item", text)
    } else {
        let text = format!("{}::iter::empty()", body.library());
        ("clippy::iter_on_empty_collections", "an empty collection", text)
    };
    out.add(rule, format!("`{}` call on {held}", call.name), body.span(call.node))
        .replace(REVIEW, text);
}

/// The pinned `naive_bytecount`: a filter that counts one byte.
pub(super) fn bytes<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, filter: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let (Some(closure), Some(iter)) = (Closure::of(f), Call::any(filter.receiver).filter(|c| c.name == "iter")) else {
        return;
    };
    let [parameter] = closure.parameters[..] else { return };
    let (Some(name), Some([a, o, b])) = (named_behind(parameter), binary(unwrapped(closure.body))) else {
        return;
    };
    let own = |n: Node<'a>| {
        let mut n = unwrapped(unblocked(n));
        // Each step enters a child, so the depth of the tree bounds the loop.
        while let Some(("*" | "&", inner)) = references::prefix(n) {
            n = unwrapped(inner);
        }
        names(n, name)
    };
    let needle = match (own(a), own(b)) {
        (true, _) => b,
        (_, true) => a,
        _ => return,
    };
    let byte = body.sliced(iter.receiver) == Some(Ty::Std("u8", Vec::new()));
    if src(o) == "==" && byte && !mentions(needle, name) {
        out.add(
            "clippy::naive_bytecount",
            "you appear to be counting bytes the naive way",
            body.span(call.node),
        )
        .replace(
            REVIEW,
            format!("bytecount::count({}, {})", src(iter.receiver), src(needle)),
        );
    }
}

/// The name that a pattern binds behind `&`, as `x` in `&x` or `&&x`.
fn named_behind(pattern: Node<'_>) -> Option<&str> {
    let text = src(pattern).trim_start_matches(['&', ' ']);
    plain_binding(text.strip_prefix("ref ").unwrap_or(text)).map(symbol)
}

impl<'a> Body<'_, '_, 'a> {
    // Whether the place of an expression can need its type: another branch, a call, or the result of the function.
    fn unified(&self, n: Node<'a>) -> bool {
        let mut at = n;
        for parent in self.around(n) {
            let first = first(parent).is_some_and(|c| c.range() == at.range());
            match parent.kind() {
                N::Statement if word(parent, "let") => return child(parent, N::Type).is_some(),
                N::Statement if word(parent, ";") => return false,
                N::Statement | N::Block => {}
                N::Expression if word(parent, "match") && first => return false,
                N::Expression if word(parent, "match") => {
                    let arms = parent.child_nodes().filter(|c| c.kind() == N::Pattern).count();
                    if arms > 1 {
                        return true;
                    }
                }
                // The value of a call, or an argument of a method. These methods give the type to a closure.
                N::Postfix if src(parent).ends_with(')') && !first => {
                    const SHARED: [&str; 5] = ["fold", "map_or", "rfold", "try_fold", "try_rfold"];
                    let call = Call::any(parent);
                    return call.is_none_or(|c| SHARED.contains(&c.name) || self.own(&c).is_none());
                }
                N::Postfix => return src(parent).ends_with('?'),
                N::Expression | N::Item | N::Condition | N::Error => return true,
                _ => return false,
            }
            at = parent;
        }
        true
    }
}
