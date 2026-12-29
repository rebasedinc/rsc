//! The rules on slices, `Vec` and the other collections, and on the first calls of their iterators.

use super::*;
use iterators::referent;
use references::prefix;

/// The collections that know their length.
const COUNTED: [&str; 8] = [
    "BTreeMap",
    "BTreeSet",
    "BinaryHeap",
    "HashMap",
    "HashSet",
    "LinkedList",
    "Vec",
    "VecDeque",
];

// Whether the type that has a method is a slice. A `Vec` and an array share those methods.
fn sliced(ty: Option<&Ty>) -> bool {
    matches!(ty, Some(Ty::Slice(_) | Ty::Array(..) | Ty::Std("Vec", _)))
}

impl<'a> Body<'a> {
    // Whether the type of an expression is one of these standard types, and not a reference to one.
    fn owns(&self, n: Node<'a>, names: &[&str]) -> Option<&'static str> {
        self.standard(n).filter(|name| names.contains(name))
    }

    /// The number that an integer literal states.
    pub(super) fn number(&self, n: Node<'a>) -> Option<u128> {
        self.typed.value(n).filter(|_| n.kind() == N::Literal)
    }

    // The node that takes the value of an expression, when no other branch and no `break` gives that node a value.
    pub(super) fn site(&self, n: Node<'a>) -> Option<Node<'a>> {
        let (above, at) = self.typed.outlet(n)?;
        let user = *above.last()?;
        let mut inside = self.around(n).take_while(|p| p.range().len() <= at.range().len());
        let branched = inside.any(|p| {
            branches(p).is_some_and(|(_, _, other)| other.is_some())
                || word(p, "match") && p.child_nodes().filter(|c| c.kind() == N::Pattern).count() != 1
        });
        (!branched && !word(user, "break")).then_some(user)
    }

    /// Whether a range takes each element of the local or the expression that holds them.
    pub(super) fn full(&self, container: Node<'a>, range: Node<'a>) -> bool {
        let (operator, bounds): (Vec<_>, Vec<_>) = range.child_nodes().partition(|c| c.kind() == N::Operator);
        let starts = |n: Node<'a>| n.range().start == range.range().start;
        let length = |n| {
            Call::any(n).is_some_and(|c| c.name == "len" && identifier(container) && src(c.receiver) == src(container))
        };
        range.kind() == N::Range
            && bounds.into_iter().all(|b| {
                if starts(b) {
                    self.number(b) == Some(0)
                } else {
                    operator.first().is_some_and(|o| src(*o) == "..") && length(b)
                }
            })
    }
}

/// The pinned `into_iter_on_ref`.
pub(super) fn borrowed<'a>(body: &Body<'a>, call: &Call<'a>, out: &mut Output) {
    let Some(mut ty) = body.typed.ty(call.receiver) else {
        return;
    };
    let mut mutable = None;
    let (kind, mutable) = loop {
        let kind = match &ty {
            Ty::Slice(_) => Some("slice"),
            // Before the edition 2021, `into_iter` borrows an array.
            Ty::Array(..) if mutable.is_none() && call.node.edition() >= rsc_syntax::Edition::E2021 => return,
            Ty::Array(..) => Some("array"),
            Ty::Std("PathBuf", _) => Some("PathBuf"),
            Ty::Std(name @ ("Option" | "Result" | "Path"), _) if mutable.is_some() => Some(*name),
            Ty::Std(name, _) if mutable.is_some() && COUNTED.contains(name) => Some(*name),
            _ => None,
        };
        if let Some(kind) = kind {
            break (kind, mutable.unwrap_or(false));
        }
        (ty, mutable) = match ty {
            Ty::Ref(exclusive, inner) => (*inner, Some(exclusive)),
            Ty::Std("Rc" | "Arc", _) => (body.typed.deref(&ty), Some(false)),
            _ => return,
        };
    };
    let method = if mutable { "iter_mut" } else { "iter" };
    out.add(
        "clippy::into_iter_on_ref",
        format!("this `.into_iter()` call is equivalent to `.{method}()` and will not consume the `{kind}`"),
        call.member.clone(),
    )
    .replace(MACHINE, method);
}

/// The pinned `iter_count`: `x.iter().count()` on a collection.
pub(super) fn count<'a>(body: &Body<'a>, call: &Call<'a>, iter: &Call<'a>, out: &mut Output) {
    let owner = match body.slice(iter.receiver) {
        Some(_) => Some("slice"),
        None => body.owns(iter.receiver, &COUNTED),
    };
    let Some(owner) = owner else { return };
    out.add(
        "clippy::iter_count",
        format!("called `.{}().count()` on a `{owner}`", iter.name),
        body.span(call.node),
    )
    .proved(body.trusted(iter.receiver, iter.name) && body.trusted(iter.receiver, "len"))
    .replace(MACHINE, format!("{}.len()", src(iter.receiver)));
}

// Whether two patterns are the same except for the names that they bind. The list gets each pair of names, with
// whether a `&` pattern holds them.
fn mirrored<'a>(a: Node<'a>, b: Node<'a>, borrowed: bool, pairs: &mut Vec<(&'a str, &'a str, bool)>) -> bool {
    if let (Some(x), Some(y)) = (named(a), named(b)) {
        pairs.push((x, y, borrowed));
        return true;
    }
    let borrowed = borrowed || src(a).starts_with('&');
    let parts = |n: Node<'a>| {
        n.children()
            .filter(|c| {
                !matches!(
                    c,
                    Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _)
                )
            })
            .collect::<Vec<_>>()
    };
    let (left, right) = (parts(a), parts(b));
    left.len() == right.len()
        && left.into_iter().zip(right).all(|parts| match parts {
            (Element::Node(x), Element::Node(y)) if x.kind() == y.kind() => match x.kind() {
                N::Path => src(x) == src(y),
                _ => mirrored(x, y, borrowed, pairs),
            },
            (Element::Token(_, x), Element::Token(_, y)) => slice(a, x) == slice(b, y),
            _ => false,
        })
}

// Whether two expressions are the same after each name of one pattern takes its place in the other pattern.
fn mirrors(a: Node<'_>, b: Node<'_>, pairs: &[(&str, &str)]) -> bool {
    let (a, b) = (unwrapped(a), unwrapped(b));
    let same = |a: Node<'_>, b: Node<'_>| mirrors(a, b, pairs);
    let each = |a: Node<'_>, b: Node<'_>| a.child_nodes().zip(b.child_nodes()).all(|(a, b)| same(a, b));
    match (prefix(a), prefix(b)) {
        (Some(("&", a)), Some(("&", b))) => return same(a, b),
        (_, Some(("&", b))) => return same(a, b),
        (Some(("&", a)), _) => return same(a, b),
        (Some((x, a)), Some((y, b))) => return x == y && x != "&mut" && same(a, b),
        _ => {}
    }
    match (a.kind(), b.kind()) {
        (N::Literal, N::Literal) => src(a) == src(b),
        (N::Path, N::Path) => {
            let (x, y) = (symbol(src(a)), symbol(src(b)));
            let bound = |word: &str| pairs.iter().any(|(x, y)| [*x, *y].contains(&word));
            pairs.contains(&(x, y)) || equal::code(a, b) && !a.tokens().any(|(_, r)| bound(slice(a, r)))
        }
        (N::Aggregate, N::Aggregate) => src(a).starts_with(['(', '[']) && !word(a, ";") && each(a, b),
        (N::Binary, N::Binary) => match (binary(a), binary(b)) {
            (Some([a, x, c]), Some([b, y, d])) => src(x) == src(y) && same(a, b) && (src(x) == "as" || same(c, d)),
            _ => false,
        },
        (N::Postfix, N::Postfix) => match (Call::any(a), Call::any(b)) {
            (Some(x), Some(y)) => {
                let args = x.args.iter().zip(&y.args).all(|(a, b)| same(*a, *b));
                x.name == y.name && args && same(x.receiver, y.receiver)
            }
            (None, None) if src(a).ends_with(')') => src(b).ends_with(')') && each(a, b),
            (None, None) => {
                let field = |n| first(n).map(|v| slice(n, v.range().end..n.range().end).trim_start().to_owned());
                field(a) == field(b)
                    && field(a).is_some_and(|name| name.starts_with('.'))
                    && first(a).zip(first(b)).is_some_and(|(a, b)| same(a, b))
            }
            _ => false,
        },
        _ => false,
    }
}

/// The pinned `unnecessary_sort_by`: a comparison of two mirrored values, which `sort` or `sort_by_key` states.
pub(super) fn sorted<'a>(body: &Body<'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let Some(closure) = Closure::of(f).filter(|_| sliced(body.own(call).as_ref())) else {
        return;
    };
    let [pattern, other] = closure.parameters[..] else {
        return;
    };
    let mut names_of = Vec::new();
    let Some(compare) = Call::any(closure.body).filter(|c| c.name == "cmp") else {
        return;
    };
    let ([right], true) = (&compare.args[..], mirrored(pattern, other, false, &mut names_of)) else {
        return;
    };
    let (left, right) = (compare.receiver, *right);
    let pairs: Vec<_> = names_of.iter().map(|(x, y, _)| (*x, *y)).collect();
    let flipped: Vec<_> = pairs.iter().map(|(x, y)| (*y, *x)).collect();
    let (key, reverse) = if mirrors(left, right, &pairs) {
        (left, false)
    } else if mirrors(left, right, &flipped) {
        let key = prefix(right).filter(|(sign, _)| sign.starts_with('&'));
        (key.map_or(right, |(_, v)| v), true)
    } else {
        return;
    };
    let Some(ty) = body
        .typed
        .ty(left)
        .filter(|_| body.typed.selects(compare.node, "cmp::Ord::cmp"))
    else {
        return;
    };
    let suffix = if call.name == "sort_by" { "" } else { "_unstable" };
    let name = symbol(src(unwrapped(left)));
    let single = identifier(unwrapped(left));
    let mut report = |method: String, text: String, mode| {
        out.add(
            "clippy::unnecessary_sort_by",
            format!("consider using `{method}`"),
            body.span(call.node),
        )
        .edit(body.tail(call), mode, format!("{method}({text})"));
    };
    if single && named(pattern) == Some(name) && body.typed.holds(&ty, "cmp::Ord") == Some(true) {
        report(format!("sort{suffix}"), String::new(), MACHINE);
        return;
    }
    let Some(library) = body.krate.facts.library() else {
        return;
    };
    let mut value = src(unwrapped(key)).to_owned();
    // The value of a name that no `&` pattern holds is a reference to the key.
    let held = names_of.iter().any(|(x, _, borrowed)| *x == name && *borrowed);
    let target = match &ty {
        Ty::Ref(_, inner) if !held => inner,
        other => other,
    };
    if single && !reverse && body.typed.copy(target) {
        if !held {
            value = format!("*{value}");
        }
    } else {
        let mut place = left;
        while let Some(("&", inner)) = prefix(unwrapped(place)) {
            place = inner;
        }
        let place = unwrapped(place);
        let field = place.kind() == N::Postfix && !src(place).ends_with([')', ']', '?']);
        if ty.is_ref() || body.typed.borrows(&ty) != Some(false) || field && !body.typed.copy(&ty) {
            return;
        }
    }
    if reverse {
        value = format!("{library}::cmp::Reverse({value})");
    }
    let mode = if reverse { REVIEW } else { MACHINE };
    report(
        format!("sort{suffix}_by_key"),
        format!("|{}| {value}", src(pattern)),
        mode,
    );
}

impl<'a> Body<'a> {
    /// The crate that an edit names for an item of `core`.
    pub(super) fn library(&self) -> &'static str {
        if self.cx.krate.no_std == Some(true) {
            "core"
        } else {
            "std"
        }
    }
}

/// The pinned `stable_sort_primitive`.
pub(super) fn stable<'a>(body: &Body<'a>, call: &Call<'a>, out: &mut Output) {
    fn plain(ty: &Ty) -> bool {
        match ty {
            Ty::Ref(_, inner) => matches!(**inner, Ty::Std("str", _)),
            Ty::Slice(inner) | Ty::Array(inner, _) => plain(inner),
            Ty::Tuple(parts) => parts.iter().all(plain),
            Ty::Std(name, _) => integer_type(name) || matches!(*name, "bool" | "char" | "f32" | "f64" | "str"),
            _ => false,
        }
    }
    let item = body.own(call).and_then(|own| match own {
        Ty::Slice(item) | Ty::Array(item, _) => Some(*item),
        Ty::Std("Vec", args) => args.into_iter().next(),
        _ => None,
    });
    let Some(item) = item.filter(plain) else { return };
    let shown = match item.peeled() {
        Ty::Slice(_) => "slice",
        Ty::Array(..) => "array",
        Ty::Tuple(_) => "tuple",
        Ty::Std(name, _) => name,
        _ => return,
    };
    out.add(
        "clippy::stable_sort_primitive",
        format!("used `sort` on primitive type `{shown}`"),
        body.span(call.node),
    )
    .replace(MACHINE, format!("{}.sort_unstable()", src(call.receiver)));
}

/// The pinned `get_first` and `get_last_with_len`.
pub(super) fn ends<'a>(body: &Body<'a>, call: &Call<'a>, index: Node<'a>, out: &mut Output) {
    let source = src(call.receiver);
    let Some(front) = body
        .typed
        .ty(call.receiver)
        .and_then(|ty| body.typed.first_element(&ty))
    else {
        return;
    };
    let (rule, message, method) = if body.number(index) == Some(0) {
        (
            "clippy::get_first",
            format!("accessing first element with `{source}.get(0)`"),
            front,
        )
    } else if let Some((length, one)) = op(unwrapped(index), "-")
        && body.number(unwrapped(one)) == Some(1)
        && let Some(length) = Call::any(length).filter(|c| c.name == "len" && c.args.is_empty())
        && equal::code(unwrapped(length.receiver), unwrapped(call.receiver))
        && !effects(call.receiver)
    {
        (
            "clippy::get_last_with_len",
            format!("accessing last element with `{source}.get({source}.len() - 1)`"),
            if front == "first" { "last" } else { "back" },
        )
    } else {
        return;
    };
    // A trait can supply a different length. Subtraction can panic on an empty sequence.
    let safe = method == front || body.least(call.receiver) > 0 && body.trusted(call.receiver, "len");
    out.add(rule, message, body.span(call.node))
        .proved(safe && body.trusted(call.receiver, method))
        .replace(MACHINE, format!("{source}.{method}()"));
}

/// The pinned `iter_next_slice`: `x.iter().next()`.
pub(super) fn head<'a>(body: &Body<'a>, call: &Call<'a>, iter: &Call<'a>, out: &mut Output) {
    let mut around = body
        .around(call.node)
        .take_while(|p| !matches!(p.kind(), N::Statement | N::Block | N::Item));
    if around.any(|p| word(p, "for")) {
        return;
    }
    let (method, get) = match iter.name {
        "iter_mut" => ("first_mut", "get_mut"),
        _ => ("first", "get"),
    };
    let source = unwrapped(iter.receiver);
    let mut correction = None;
    let (place, safe, text) = if body.slice(source).is_some() {
        let index = arg(source).filter(|r| src(source).ends_with(']') && r.kind() == N::Range);
        let start = index.filter(|r| src(*r).ends_with("..")).and_then(first);
        let start = start.and_then(|n| body.number(n));
        let (Some(start), Some(value)) = (start, first(source)) else {
            return;
        };
        // Only a nonzero index needs a length check. Check the method that the edit calls.
        let safe = if start == 0 {
            body.trusted(value, method)
        } else {
            start <= body.least(value) && body.trusted(value, get)
        };
        let value = src(value);
        // The driver proposes a shared borrow for each index.
        correction = (safe && start > 0 && get != "get").then(|| format!("{value}.{get}({start})"));
        (
            "a Slice without end index",
            safe,
            if start == 0 {
                format!("{value}.{method}()")
            } else {
                format!("{value}.get({start})")
            },
        )
    } else {
        match body.typed.ty(source) {
            Some(Ty::Std("Vec", _)) => {}
            Some(ty) if matches!(ty.peeled(), Ty::Array(..)) => {}
            _ => return,
        }
        (
            "an array",
            body.trusted(iter.receiver, iter.name) && body.trusted(iter.receiver, method),
            format!("{}.{method}()", src(iter.receiver)),
        )
    };
    let hit = out.add(
        "clippy::iter_next_slice",
        format!("using `.{}.next()` on {place}", iter.name),
        body.span(call.node),
    );
    hit.finding.correction = correction;
    hit.proved(safe).replace(MACHINE, text);
}

/// The pinned `iter_nth` and `iter_nth_zero`.
pub(super) fn nth<'a>(body: &Body<'a>, call: &Call<'a>, iter: Option<&Call<'a>>, index: Node<'a>, out: &mut Output) {
    if let Some(iter) = iter {
        let owner = match body.typed.ty(iter.receiver).as_ref().map(Ty::peeled) {
            Some(Ty::Std("Vec", _)) => Some("`Vec`"),
            Some(Ty::Std("VecDeque", _)) => Some("`VecDeque`"),
            _ => sliced(body.own(iter).as_ref()).then_some("slice"),
        };
        if let Some(owner) = owner {
            let method = if iter.name == "iter_mut" { "get_mut" } else { "get" };
            out.add(
                "clippy::iter_nth",
                format!("called `.{}().nth()` on a {owner}", iter.name),
                body.span(call.node),
            )
            .proved(body.trusted(iter.receiver, iter.name) && body.trusted(iter.receiver, method))
            .edit(iter.member.start..call.member.end, MACHINE, method);
            return;
        }
    }
    let free = body
        .facts(body.function)
        .is_some_and(|i| i.owner == rsc_resolve::Owner::Module);
    if free && body.counted(index) == Some(0) && body.iterates(call) {
        out.add(
            "clippy::iter_nth_zero",
            "called `.nth(0)` on a `std::iter::Iterator`, when `.next()` is equivalent",
            body.span(call.node),
        )
        .proved(body.lent(call.receiver))
        .replace(MACHINE, format!("{}.next()", src(call.receiver)));
    }
}

/// The pinned `iter_out_of_bounds` and `iter_skip_zero`: `skip` or `take` with more items than the iterator has.
pub(super) fn beyond<'a>(body: &Body<'a>, call: &Call<'a>, n: Node<'a>, out: &mut Output) {
    if !body.iterates(call) {
        return;
    }
    if call.name == "skip" && body.counted(n) == Some(0) {
        out.add("clippy::iter_skip_zero", "usage of `.skip(0)`", n.range())
            .replace(REVIEW, "1");
        return;
    }
    let (Some(taken), Some(length)) = (body.number(body.initial(n)), body.length(call.receiver)) else {
        return;
    };
    if taken > length {
        let (verb, items) = if call.name == "skip" {
            ("skips", "items than the iterator will produce")
        } else {
            ("takes", "items than the iterator will produce")
        };
        out.add(
            "clippy::iter_out_of_bounds",
            format!("this `.{}()` call {verb} more {items}", call.name),
            body.span(call.node),
        );
    }
}

impl<'a> Body<'a> {
    // The number of items of an iterator over an array or a `vec!`, of `empty()` or of `once(x)`.
    fn length(&self, iterator: Node<'a>) -> Option<u128> {
        let source = self.initial(iterator);
        let Some(iter) = Call::any(source) else {
            let path = self.initial(first(source)?);
            return if self.foreign(path, "iter::empty") {
                Some(0)
            } else {
                self.foreign(path, "iter::once").then_some(1)
            };
        };
        let ty = self.typed.ty(iter.receiver)?;
        match (iter.name, ty.peeled()) {
            ("into_iter", _) if ty.is_ref() || source.edition() < rsc_syntax::Edition::E2021 => None,
            ("iter" | "into_iter", Ty::Array(_, length)) => {
                // Another expression than the call itself gives a borrowed iterator.
                (iter.name == "into_iter" || unwrapped(iterator).range() == source.range())
                    .then_some(*length)
                    .flatten()
            }
            ("iter", _) if unwrapped(iterator).range() == source.range() => {
                let list = self.initial(iter.receiver);
                let tree = child(list, N::TokenTree).filter(|_| called(list) == Some("vec"))?;
                let parts: Vec<&str> = src(tree).get(1..src(tree).len() - 1)?.split(';').collect();
                match parts[..] {
                    [_, count] => {
                        let count = count.trim();
                        count.parse().ok()
                    }
                    [all] if !all.contains(['(', '[', '{', '<', '"', '|']) => {
                        u128::try_from(all.split(',').filter(|p| !p.trim().is_empty()).count()).ok()
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The fewest elements of an array or a slice. A return on the empty path proves one element of a local that keeps
    /// its length.
    fn least(&self, n: Node<'a>) -> u128 {
        let Some(ty) = self.typed.ty(n) else { return 0 };
        if let Ty::Array(_, length) = ty.peeled() {
            return length.unwrap_or(0);
        }
        let local = self.fixed(n);
        let kept = local.is_some() && !matches!(&ty, Ty::Ref(true, inner) if !matches!(**inner, Ty::Slice(_)));
        let guards = |statement: Node<'a>| {
            branches(one(statement).unwrap_or(statement)).is_some_and(|(test, then, _)| {
                Call::any(test).is_some_and(|c| {
                    c.name == "is_empty" && self.fixed(c.receiver) == local && self.trusted(c.receiver, c.name)
                }) && first(then).and_then(one).is_some_and(|e| word(e, "return"))
            })
        };
        let before = |block: Node<'a>| {
            let mut statements = block.child_nodes().take_while(|s| s.range().end <= n.range().start);
            statements.any(guards)
        };
        let mut around = self.around(n).filter(|b| b.kind() == N::Block);
        u128::from(kept && around.any(before))
    }

    /// The declaration without `mut` of the local that an expression names.
    fn fixed(&self, n: Node<'a>) -> Option<Span> {
        self.immutable(n).filter(|_| identifier(unwrapped(n)))
    }
}

/// The pinned `iter_skip_next`.
pub(super) fn skipped<'a>(body: &Body<'a>, call: &Call<'a>, skip: &Call<'a>, out: &mut Output) {
    let ([count], true) = (&skip.args[..], body.iterates(skip)) else {
        return;
    };
    let binding = body.fixed(skip.receiver);
    let mode = if binding.is_some() { UNSPECIFIED } else { MACHINE };
    let hit = out.add(
        "clippy::iter_skip_next",
        "called `skip(..).next()` on an iterator",
        body.span(skip.receiver).end..body.span(call.node).end,
    );
    hit.proved(body.lent(skip.receiver))
        .replace(mode, format!(".nth({})", src(*count)));
}

/// The pinned `iterator_step_by_zero`.
pub(super) fn stepped<'a>(body: &Body<'a>, call: &Call<'a>, step: Node<'a>, out: &mut Output) {
    if body.typed.value(step) == Some(0) && body.iterates(call) {
        out.add(
            "clippy::iterator_step_by_zero",
            "`Iterator::step_by(0)` will panic at runtime",
            body.span(call.node),
        );
    }
}

/// The pinned `manual_contains`: `x.iter().any(|p| *p == value)`.
pub(super) fn contains<'a>(body: &Body<'a>, call: &Call<'a>, iter: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let Some(closure) = Closure::of(f).filter(|_| iter.args.is_empty()) else {
        return;
    };
    let [pattern] = closure.parameters[..] else { return };
    let (Some(x), Some((left, right))) = (named(referent(pattern)), op(unwrapped(closure.body), "==")) else {
        return;
    };
    // The text of the value that a side compares, or none for the item itself.
    let side = |n: Node<'a>| -> Option<Option<(Node<'a>, String)>> {
        let n = unwrapped(n);
        match prefix(n) {
            _ if names(n, x) => Some(None),
            Some(("*", inner)) if unwrapped(inner).kind() == N::Path => {
                Some((!names(inner, x)).then(|| (n, src(inner).to_owned())))
            }
            Some(("*", _)) => None,
            _ if n.kind() == N::Path => Some(Some((n, format!("&{}", src(n))))),
            _ if eager::eager(n, None, Some(body.typed)) == Some(true) && !mentions(n, x) => {
                let text = src(n);
                let text = if matches!(n.kind(), N::Binary | N::Range) {
                    format!("&({text})")
                } else {
                    format!("&{text}")
                };
                Some(Some((n, text)))
            }
            _ => None,
        }
    };
    let ((Some(Some((value, text))), Some(None)) | (Some(None), Some(Some((value, text))))) = (side(left), side(right))
    else {
        return;
    };
    let (list, own) = (iter.receiver, body.typed.ty(value));
    let Some(item) = body.sliced(list).filter(|_| sliced(body.own(iter).as_ref())) else {
        return;
    };
    if certain(&item) && Some(item) == own {
        out.add(
            "clippy::manual_contains",
            "using `contains()` instead of `iter().any()` is more efficient",
            body.span(call.node),
        )
        .replace(MACHINE, format!("{}.contains({text})", src(list)));
    }
}

/// The pinned `unnecessary_as_slice`: a view of a `Vec` before a method that the `Vec` has.
pub(super) fn viewed<'a>(body: &Body<'a>, call: &Call<'a>, out: &mut Output) {
    let Some(next) = body
        .next(call.node)
        .filter(|c| !matches!(c.name, "as_ptr" | "as_mut_ptr"))
    else {
        return;
    };
    let inherent = || {
        let ty = body.typed.ty(call.node)?;
        body.typed.inherent(&ty, next.name)
    };
    if body.is(call.receiver, &["Vec"]) && inherent().is_some() {
        out.add(
            "clippy::unnecessary_as_slice",
            format!(
                "this `{}` is unnecessary because the following method (`{}`) can be called on `Vec` directly",
                call.name, next.name
            ),
            body.span(call.receiver).end..body.span(call.node).end,
        )
        .replace(MACHINE, "");
    }
}

/// The pinned `manual_clear` and `vec_resize_to_zero`.
pub(super) fn cleared<'a>(body: &Body<'a>, call: &Call<'a>, out: &mut Output) {
    let (rule, message, mode) = match (body.own(call), &call.args[..]) {
        (Some(Ty::Std("Vec" | "VecDeque" | "OsString" | "String", _)), [length])
            if call.name == "truncate" && body.number(*length) == Some(0) =>
        {
            ("clippy::manual_clear", "truncating to zero length", MACHINE)
        }
        (Some(Ty::Std("Vec", _)), [length, value])
            if call.name == "resize" && body.number(*length) == Some(0) && body.number(*value).is_some() =>
        {
            ("clippy::vec_resize_to_zero", "emptying a vector with `resize`", REVIEW)
        }
        _ => return,
    };
    out.add(rule, message, body.span(call.node))
        .edit(body.tail(call), mode, "clear()");
}

/// The pinned `drain_collect`: `x.drain(..).collect()` to a collection of the same type.
pub(super) fn drained<'a>(body: &Body<'a>, call: &Call<'a>, drain: &Call<'a>, out: &mut Output) {
    const TYPES: [&str; 6] = ["String", "HashMap", "HashSet", "BinaryHeap", "Vec", "VecDeque"];
    let Some(ty) = body.typed.ty(drain.receiver) else {
        return;
    };
    let own = match &ty {
        Ty::Ref(_, inner) => &**inner,
        own => own,
    };
    // An item of a collection goes to the same type again, so the names of two such types decide.
    let same = match (own, body.value(call.node).or_else(|| body.typed.ty(call.node))) {
        (Ty::Std(name, parts), Some(Ty::Std(result, all))) => {
            name == &result && parts.len() == all.len() && TYPES.contains(name)
        }
        _ => false,
    };
    let full = match drain.args[..] {
        [] => true,
        [range] => body.full(drain.receiver, range),
        _ => false,
    };
    if same && full {
        let borrow = if ty.is_ref() { "" } else { "&mut " };
        out.add(
            "clippy::drain_collect",
            "draining all elements of a collection into a new collection of the same type",
            body.span(call.node),
        )
        .replace(
            MACHINE,
            format!("{}::mem::take({borrow}{})", body.library(), src(drain.receiver)),
        );
    }
}

/// The pinned `extend_with_drain`: `x.extend(y.drain(..))`.
pub(super) fn appended<'a>(body: &Body<'a>, call: &Call<'a>, value: Node<'a>, out: &mut Output) {
    let Some(drain) = Call::any(value).filter(|c| c.name == "drain") else {
        return;
    };
    let full = match drain.args[..] {
        [] => &["BinaryHeap"][..],
        [range] if src(range) == ".." => &["Vec", "VecDeque"],
        _ => return,
    };
    let types = [call.receiver, drain.receiver].map(|n| body.typed.ty(n));
    if let [Some(to), Some(from)] = &types
        && let (Ty::Std(name, _), Ty::Std(other, _)) = (to.peeled(), from.peeled())
        && name == other
        && full.contains(name)
    {
        let borrow = if matches!(from, Ty::Ref(true, _)) { "" } else { "&mut " };
        out.add(
            "clippy::extend_with_drain",
            format!("use of `extend` instead of `append` for moving the full contents of a second `{name}`"),
            body.span(call.node),
        )
        .replace(
            MACHINE,
            format!("{}.append({borrow}{})", src(call.receiver), src(drain.receiver)),
        );
    }
}

/// The pinned `clear_with_drain` for a statement, and `iter_with_drain` for another place.
pub(super) fn emptied<'a>(body: &Body<'a>, call: &Call<'a>, out: &mut Output) {
    let statement = body
        .around(call.node)
        .next()
        .is_some_and(|p| p.kind() == N::Statement && src(p).ends_with(';') && !word(p, "let"));
    let (Some(name), range) = (body.standard(call.receiver), call.args.first()) else {
        return;
    };
    let full = range.is_none_or(|r| body.full(call.receiver, *r));
    let source = unwrapped(call.receiver);
    let field = source.kind() == N::Postfix && !src(source).ends_with([')', ']', '?']);
    let (rule, message, mode, text) = match (statement, range.is_some(), name) {
        (true, true, "Vec" | "VecDeque" | "String") | (true, false, "BinaryHeap" | "HashMap" | "HashSet") if full => (
            "clippy::clear_with_drain",
            format!("`drain` used to clear a `{name}`"),
            MACHINE,
            "clear()",
        ),
        (false, true, "Vec" | "VecDeque") if full && !field => (
            "clippy::iter_with_drain",
            format!("`drain(..)` used on a `{name}`"),
            REVIEW,
            "into_iter()",
        ),
        _ => return,
    };
    out.add(rule, message, body.tail(call)).replace(mode, text);
}

/// The pinned `chunks_exact_to_as_chunks`: chunks of a constant size.
pub(super) fn chunks<'a>(body: &Body<'a>, call: &Call<'a>, size: Node<'a>, out: &mut Output) {
    // A parameter alone is a valid const argument. An associated constant such as `Size::<N>::WIDTH` is not.
    let constant = |n| {
        body.typed.parameter(n)
            || (body.typed.value(n).is_some() || body.typed.constant(n))
                && !nodes(n, N::Path).any(|p| body.typed.parameter(p))
    };
    // The size of a type without a parameter.
    let measured = |n: Node<'a>| {
        let path = first(n).filter(|p| n.kind() == N::Postfix && src(n).ends_with("()") && p.kind() == N::Path)?;
        let known = nodes(child(path, N::Generics)?, N::Type).all(|ty| {
            let parameter = matches!(body.typed.ty(ty), None | Some(Ty::Param(_) | Ty::Unknown));
            !parameter && !child(ty, N::Path).is_some_and(|p| body.typed.parameter(p))
        });
        (known && ["mem::size_of", "mem::align_of"].iter().any(|f| body.foreign(path, f))).then_some(())
    };
    let block = child(size, N::Block).filter(|_| word(size, "const") || word(size, "unsafe"));
    let value = unblocked(block.unwrap_or(size));
    let Some(user) = body
        .site(call.node)
        .filter(|_| sliced(body.own(call).as_ref()) && (constant(value) || measured(value).is_some()))
    else {
        return;
    };
    let (chunked, iter) = if call.name == "chunks_exact" {
        ("as_chunks", "iter")
    } else {
        ("as_chunks_mut", "iter_mut")
    };
    let mut text = src(size).to_owned();
    if !(size.kind() == N::Literal || identifier(size) || size.kind() == N::Block) {
        text = format!("{{ {text} }}");
    }
    let edit = if word(user, "for") {
        Some(format!("{chunked}::<{text}>().0"))
    } else {
        let next = body.next(call.node).filter(|next| !next.name.ends_with("remainder"));
        let next = next.filter(|next| body.iterates(next));
        next.map(|_| format!("{chunked}::<{text}>().0.{iter}()"))
    };
    let hit = out.add(
        "clippy::chunks_exact_to_as_chunks",
        format!("using `{}` with a constant chunk size", call.name),
        call.tail(),
    );
    if let Some(edit) = edit {
        hit.replace(MACHINE, edit);
    }
}

/// The pinned `get_unwrap`: `x.get(i).unwrap()`.
pub(super) fn indexed<'a>(body: &Body<'a>, call: &Call<'a>, get: &Call<'a>, index: Node<'a>, out: &mut Output) {
    let exclusive = get.name == "get_mut";
    let owner = match body.slice(get.receiver) {
        Some(_) => "slice",
        None => match body.standard(get.receiver) {
            Some(name @ ("Vec" | "VecDeque")) => name,
            Some(name @ ("HashMap" | "BTreeMap")) if !exclusive => name,
            _ => return,
        },
    };
    let mut span = body.span(call.node);
    let parent = body.around(call.node).next();
    let borrow = match parent {
        Some(p) if prefix(p).is_some_and(|(sign, _)| sign == "*") => {
            span = body.span(p);
            ""
        }
        Some(p) if p.kind() == N::Postfix && first(p).is_some_and(|v| unwrapped(v).range() == call.node.range()) => {
            if src(p).ends_with('?') {
                "&"
            } else {
                ""
            }
        }
        // The arguments of a method.
        Some(p) if method_name(p).is_some() => "",
        _ if exclusive => "&mut ",
        _ => "&",
    };
    out.add(
        "clippy::get_unwrap",
        format!("called `.{}().unwrap()` on a {owner}", get.name),
        span.clone(),
    )
    // The driver keeps an edit with a range for a review.
    .edit(
        span,
        if index.kind() == N::Range { REVIEW } else { MACHINE },
        format!("{borrow}{}[{}]", src(get.receiver), src(index)),
    );
}
