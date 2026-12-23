//! The rules on the adapters of an iterator.

use super::super::maps::{Use, arms, usage};
use super::*;
use references::prefix;
use rsc_analysis::Typed;

/// What a standard iterator gives.
#[derive(Clone, Copy)]
struct Ends {
    /// Its items from both ends.
    double: bool,
    /// Its length.
    exact: bool,
    /// Its last item without a read of each item.
    last: bool,
}

impl<'a> Body<'_, '_, 'a> {
    /// The type of the items of an iterator.
    fn item(&self, iterator: Node<'a>) -> Option<Ty> {
        self.typed.ty(iterator)?.peeled().items().cloned()
    }

    // Whether the items of an iterator are `Copy`. Number literals state no type, but each number is `Copy`.
    pub(super) fn copies_items(&self, iterator: Node<'a>) -> bool {
        let number = |n: Node<'a>| self.typed.digits(n).is_some();
        let n = unwrapped(iterator);
        self.item(iterator).is_some_and(|ty| self.typed.copy(&ty))
            || n.kind() == N::Range && n.child_nodes().any(number)
            || first(n).is_some_and(|f| self.foreign(f, "iter::once")) && arg(n).is_some_and(number)
    }

    // The closure of an argument, also through a local.
    fn closure(&self, f: Node<'a>) -> Option<Closure<'a>> {
        Closure::of(self.initial(f))
    }

    // Whether code changes a place, or can change one in a macro or in a method that is not known.
    fn changes(&self, code: Node<'a>) -> bool {
        code.descendants().any(|n| match n.kind() {
            N::Binary => binary(n).is_some_and(|[_, o, _]| equal::assigns(o)),
            N::Prefix => src(n).starts_with("&mut"),
            N::Postfix => Call::any(n).is_some_and(|c| {
                let kind = self
                    .typed
                    .ty(c.receiver)
                    .and_then(|ty| self.typed.receives(&ty, c.name));
                !matches!(
                    kind,
                    Some(rsc_analysis::SelfKind::Shared | rsc_analysis::SelfKind::Value)
                )
            }),
            _ => called(n).is_some(),
        })
    }

    // Whether a function of an adapter captures no mutable access.
    fn reads(&self, f: Node<'a>) -> bool {
        let Some(closure) = self.closure(f) else {
            return unwrapped(f).kind() == N::Path && self.declaration(f).is_none();
        };
        let locals = self.typed.locals();
        let outer = |index: usize| {
            locals
                .get(index)
                .is_some_and(|l| l.name.start < closure.node.range().start)
        };
        locals
            .within(closure.body.range())
            .filter(|(_, index)| outer(*index))
            .all(|(at, _)| {
                let ty = self.typed.place(at.start, slice(closure.body, at.clone()), &[]);
                matches!(usage(self.typed, closure.body, &at), Use::Shared | Use::Value)
                    && ty.is_some_and(|ty| {
                        !matches!(ty, Ty::Ref(true, _)) && self.typed.interior(ty.peeled()) == Some(false)
                    })
            })
    }

    // What the standard iterator of an expression gives. An iterator with mutable access to a place gives no answer.
    fn ends(&self, n: Node<'a>) -> Option<Ends> {
        let source = Ends {
            double: true,
            exact: true,
            last: true,
        };
        let types = self.typed.types();
        if let Some(own) = self
            .typed
            .ty(n)
            .filter(|ty| types.implements(ty, "iter::DoubleEndedIterator"))
        {
            let kept = self.typed.interior(&own) == Some(false) && self.typed.borrows(&own) == Some(false);
            let mut code = types
                .implementations(&own, "iter::Iterator")
                .into_iter()
                .flat_map(|(_, i)| i.child_nodes());
            let last = code.any(|m| function(m) && title(m).is_some_and(|r| slice(m, r) == "last"));
            return kept.then_some(Ends {
                exact: false,
                last,
                ..source
            });
        }
        let at = self.typed.origin(n)?;
        if at.kind() == N::Range {
            // `0..` has no end, and a range of 64-bit integers can be longer than a `usize`.
            let long = matches!(
                self.item(at),
                None | Some(Ty::Std("i64" | "u64" | "i128" | "u128", _) | Ty::Unknown)
            );
            let exact = !long && !src(at).contains("..=");
            return (at.child_nodes().count() == 3).then_some(Ends { exact, ..source });
        }
        let Some(call) = Call::any(at) else {
            let made = ["iter::once", "iter::empty"]
                .iter()
                .any(|f| first(at).is_some_and(|p| self.foreign(p, f)));
            return made.then_some(Ends { last: false, ..source });
        };
        let ty = self.typed.ty(call.receiver)?;
        if let Some(item) = ty.items() {
            self.typed.interior(item.peeled()).filter(|cell| !cell)?;
            let inner = self.ends(call.receiver)?;
            let known = Ends {
                double: inner.double && inner.exact,
                last: false,
                ..inner
            };
            return Some(match (call.name, &call.args[..]) {
                ("map" | "inspect", [f]) if self.reads(*f) => Ends { last: false, ..inner },
                ("filter" | "filter_map", [f]) if self.reads(*f) => Ends {
                    exact: false,
                    last: false,
                    ..inner
                },
                ("cloned" | "rev", []) => Ends { last: false, ..inner },
                ("copied" | "fuse" | "peekable", []) => Ends { last: true, ..inner },
                ("enumerate", []) | ("take" | "step_by", [_]) => known,
                ("skip", [_]) => Ends { last: true, ..known },
                ("zip", [other]) => {
                    let other = self.ends(*other)?;
                    Ends {
                        double: known.double && other.double && other.exact,
                        exact: inner.exact && other.exact,
                        last: false,
                    }
                }
                _ => return None,
            });
        }
        let own = self.typed.method(&ty, call.name)?.own;
        let shared = |parts: &[Ty]| parts.iter().all(|p| self.typed.interior(p.peeled()) == Some(false));
        let parts = match &own {
            Ty::Slice(item) | Ty::Array(item, _) => vec![(**item).clone()],
            Ty::Std(_, args) => args.clone(),
            _ => return None,
        };
        let list = matches!(&own, Ty::Slice(_) | Ty::Array(..) | Ty::Std("Vec" | "VecDeque", _));
        let tree = matches!(&own, Ty::Std("BTreeMap" | "BTreeSet", _));
        match (call.name, &call.args[..]) {
            _ if !shared(&parts) => None,
            ("iter" | "into_iter", []) if matches!(ty, Ty::Ref(true, _)) && call.name == "into_iter" => None,
            ("iter" | "into_iter", []) if list || tree => Some(source),
            ("keys" | "values" | "into_keys" | "into_values", []) if tree => Some(source),
            ("drain", [_]) if list => Some(Ends { last: false, ..source }),
            ("bytes", []) if matches!(own, Ty::Std("str", _)) => Some(source),
            ("chars" | "char_indices" | "lines" | "split_whitespace" | "split_ascii_whitespace", []) => {
                Some(Ends { exact: false, ..source })
            }
            ("split" | "rsplit" | "split_terminator" | "rsplit_terminator" | "matches" | "rmatches", [pattern])
                if matches!(own, Ty::Std("str", _)) =>
            {
                // A pattern of the type `&str` finds its matches from one end only.
                let single = match self.closure(*pattern) {
                    Some(_) => self.reads(*pattern),
                    None => match self.typed.ty(*pattern)?.peeled() {
                        Ty::Std("char", _) => true,
                        Ty::Slice(item) | Ty::Array(item, _) => **item == Ty::Std("char", Vec::new()),
                        _ => false,
                    },
                };
                single.then_some(Ends {
                    exact: false,
                    last: false,
                    ..source
                })
            }
            _ => None,
        }
    }

    // Whether a closure only borrows its parameter, so that it also takes a reference to the item.
    fn lends(&self, f: Node<'a>) -> bool {
        let Some(closure) = Closure::of(f) else { return false };
        let [pattern] = closure.parameters[..] else {
            return false;
        };
        let locals = self.typed.locals();
        let moved = |at: &Span| {
            let mut inside = closure.body.descendants();
            inside.any(|n| n.kind() == N::Expression && word(n, "move") && n.range().contains(&at.start))
        };
        !pattern.tokens().any(|(_, r)| slice(pattern, r) == "mut")
            && bound(pattern).iter().all(|(name, _)| {
                locals.at(name.start).is_some_and(|index| {
                    let mut uses = locals.names(index).filter(|r| closure.body.range().start <= r.start);
                    uses.all(|at| !moved(&at) && usage(self.typed, closure.body, &at) == Use::Shared)
                })
            })
    }

    // Whether a function gives an `Option`.
    fn optional(&self, f: Node<'a>) -> Option<bool> {
        match self.typed.output(f) {
            Ty::Unknown => None,
            ty => Some(matches!(ty, Ty::Std("Option", _))),
        }
    }
}

/// The pinned `map_flatten`.
pub(super) fn flattened<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, map: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let (owner, method) = match body.standard(map.receiver) {
        Some(owner @ ("Option" | "Result")) => (owner, Some("and_then")),
        _ if body.iterates(map.receiver, "map") => {
            let method = |optional| if optional { "filter_map" } else { "flat_map" };
            ("Iterator", body.optional(f).map(method))
        }
        _ => return,
    };
    let hit = out.add(
        "clippy::map_flatten",
        format!("called `map(..).flatten()` on `{owner}`"),
        map.member.start..body.span(call.node).end,
    );
    if let Some(method) = method {
        hit.replace(MACHINE, format!("{method}({})", src(f)));
    }
}

/// The pinned `iter_overeager_cloned` and `redundant_iter_cloned`: a clone of each item, before a method that drops items
/// or that needs no clone.
pub(super) fn copied<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, cloned: &Call<'a>, out: &mut Output) {
    let Some(Ty::Ref(false, item)) = body.item(cloned.receiver).filter(certain) else {
        return;
    };
    // `flatten` also needs `IntoIterator` for a reference to the item.
    let listed = matches!(
        *item,
        Ty::Slice(_)
            | Ty::Array(..)
            | Ty::Std(
                "Option" | "Result" | "Vec" | "VecDeque" | "HashMap" | "HashSet" | "BTreeMap" | "BTreeSet",
                _
            )
    );
    if body.typed.copy(&item) || call.name == "flatten" && !listed || !body.iterates(cloned.receiver, "cloned") {
        return;
    }
    let whole = body.span(call.node);
    let after = slice(call.node, call.receiver.range().end..whole.end);
    let (mode, late, text) = match (call.name, &call.args[..]) {
        ("count", _) => (MACHINE, false, after.to_owned()),
        ("filter" | "find", [f]) => {
            let f = if closure(unwrapped(*f)) {
                src(*f).replacen('|', "|&", 1)
            } else {
                format!("|&x| {}(x)", src(*f))
            };
            (MACHINE, true, format!(".{}({f})", call.name))
        }
        ("all" | "any" | "for_each" | "map", [f]) if body.lends(*f) => (REVIEW, false, after.to_owned()),
        ("all" | "any" | "for_each" | "map", _) => return,
        _ => (MACHINE, true, after.to_owned()),
    };
    let span = cloned.receiver.range().end..whole.end;
    if late {
        out.add(
            "clippy::iter_overeager_cloned",
            "unnecessarily eager cloning of iterator items",
            whole,
        )
        .edit(span, mode, text + ".cloned()");
    } else {
        out.add(
            "clippy::redundant_iter_cloned",
            "unneeded cloning of iterator items",
            whole,
        )
        .edit(span, mode, text);
    }
}

/// The pinned `filter_next`, `skip_while_next` and `manual_next_back`: a method that `next` or `next_back` follows.
pub(super) fn first_item<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, before: &Call<'a>, out: &mut Output) {
    if !body.iterates(before.receiver, before.name) {
        return;
    }
    let whole = body.span(call.node);
    match (before.name, &before.args[..]) {
        ("filter", [f]) => {
            let (owner, method) = if call.name == "next" {
                ("Iterator", "find")
            } else {
                ("DoubleEndedIterator", "rfind")
            };
            // `find` needs a `mut` binding.
            let mode = if body.immutable(before.receiver).is_some() {
                UNSPECIFIED
            } else {
                MACHINE
            };
            out.add(
                "clippy::filter_next",
                format!("called `filter(..).{}()` on an `{owner}`", call.name),
                whole,
            )
            .replace(mode, format!("{}.{method}({})", src(before.receiver), src(*f)));
        }
        ("skip_while", [_]) if call.name == "next" => {
            out.add(
                "clippy::skip_while_next",
                "called `skip_while(<p>).next()` on an `Iterator`",
                whole,
            );
        }
        ("rev", []) if call.name == "next" => out
            .add(
                "clippy::manual_next_back",
                "manual backwards iteration",
                before.receiver.range().end..whole.end,
            )
            .replace(MACHINE, ".next_back()"),
        _ => {}
    }
}

/// The pinned `unnecessary_filter_map` and `unnecessary_find_map`.
pub(super) fn sifted<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let Some(closure) = Closure::of(f).filter(|_| body.iterates(call.receiver, call.name)) else {
        return;
    };
    let [pattern] = closure.parameters[..] else { return };
    let name = closure.parameter();
    // Each `return` outside an inner closure gives a value too. A `?` can give another `None`.
    let mut results = vec![closure.body];
    let inner = closure
        .body
        .descendants()
        .filter(|n| self::closure(*n))
        .map(|n| n.range());
    let inner: Vec<_> = inner.collect();
    for n in closure
        .body
        .descendants()
        .filter(|n| !inner.iter().any(|r| r.contains(&n.range().start)))
    {
        match n.kind() {
            N::Postfix if src(n).ends_with('?') => return,
            N::Expression if word(n, "return") => results.extend(one(n)),
            _ if equal::unread(n) => return,
            _ => {}
        }
    }
    let (mut maps, mut filters) = (false, false);
    for n in results {
        let (mapped, filtered) = body.result(n, name);
        maps |= mapped;
        filters |= filtered;
    }
    let find = call.name == "find_map";
    let method = match (maps, filters) {
        (_, false) if !find && Call::any(closure.body).is_none() && body.passed(closure.body) => {
            out.add(
                "clippy::unnecessary_filter_map",
                "this call to `.filter_map(..)` is unnecessary",
                call.tail(),
            );
            return;
        }
        (_, false) if find => "map(..).next()",
        (_, false) => "map(..)",
        (false, true) if name.is_some_and(|x| src(pattern) == x && mentions(closure.body, x)) => {
            if !body.copies_items(call.receiver) {
                return;
            }
            if find { "find(..)" } else { "filter(..)" }
        }
        _ => return,
    };
    let rule = if find {
        "clippy::unnecessary_find_map"
    } else {
        "clippy::unnecessary_filter_map"
    };
    out.add(
        rule,
        format!("this `.{}(..)` can be written more simply using `.{method}`", call.name),
        call.tail(),
    );
}

impl<'a> Body<'_, '_, 'a> {
    // Whether an expression is `Some` of a path.
    fn passed(&self, n: Node<'a>) -> bool {
        self.constructed(n)
            .and_then(|c| c.value.filter(|_| c.variant == "Some"))
            .is_some_and(|v| unwrapped(v).kind() == N::Path)
    }

    // Whether a value of a closure can hold another item than its parameter `name`, and whether it can be `None`.
    fn result(&self, n: Node<'a>, name: Option<&str>) -> (bool, bool) {
        let n = unwrapped(n);
        let own = |v: Node<'a>| name.is_some_and(|name| names(v, name));
        let each = |parts: Vec<Node<'a>>| {
            let all = parts.into_iter().map(|p| self.result(p, name));
            all.fold((false, false), |(a, b), (c, d)| (a || c, b || d))
        };
        if let Some(made) = self.constructed(n) {
            return match (made.variant, made.value) {
                ("None", _) => (false, true),
                ("Some", Some(value)) => (!own(value), false),
                _ => (true, true),
            };
        }
        if let Some(call) = Call::any(n) {
            let kept = call.name == "then_some" && matches!(call.args[..], [v] if own(v));
            return (!(kept && self.standard(call.receiver) == Some("bool")), true);
        }
        if n.kind() == N::Block {
            let last = n.child_nodes().last();
            let value = last.filter(|s| s.kind() == N::Statement && !src(*s).ends_with(';') && !word(*s, "let"));
            return each(value.and_then(one).into_iter().collect());
        }
        if let Some((_, then, Some(other))) = branches(n) {
            return each(vec![then, other]);
        }
        match arms(n).filter(|_| n.kind() == N::Expression && word(n, "match")) {
            Some(all) => each(all.into_iter().map(|arm| arm.body).collect()),
            None => (true, true),
        }
    }
}

/// The pinned `filter_map_bool_then`.
pub(super) fn conditional<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let Some(closure) = Closure::of(f).filter(|_| body.iterates(call.receiver, call.name)) else {
        return;
    };
    let ([pattern], Some(then)) = (&closure.parameters[..], Call::any(unblocked(closure.body))) else {
        return;
    };
    let (Some(kept), "then", true) = (
        then.args.first().and_then(|f| Closure::of(*f)),
        then.name,
        body.copies_items(call.receiver),
    ) else {
        return;
    };
    let (mut ty, mut stars) = (body.typed.ty(then.receiver), String::new());
    while let Some(own) = ty.filter(|_| stars.len() < 8) {
        if own == Ty::Std("bool", Vec::new()) {
            break;
        }
        ty = Some(body.typed.deref(&own)).filter(|t| *t != Ty::Unknown);
        stars.push('*');
        if ty.is_none() {
            return;
        }
    }
    let hit = out.add(
        "clippy::filter_map_bool_then",
        "usage of `bool::then` in `filter_map`",
        call.tail(),
    );
    // The test cannot move into its own closure when it leaves the function, or when the other closure changes a local
    // that it reads.
    let locals = body.typed.locals();
    let uses = |code: Node<'a>| {
        let outer = |index: usize| {
            locals
                .get(index)
                .is_some_and(|l| l.name.start < closure.node.range().start)
        };
        let all = locals.within(code.range()).filter(move |(_, index)| outer(*index));
        all.map(|(at, index)| (index, usage(body.typed, code, &at)))
            .collect::<Vec<_>>()
    };
    let (test, value) = (uses(then.receiver), uses(kept.body));
    let clash = test.iter().any(|(index, a)| {
        let changed = |u: &Use| matches!(u, Use::Exclusive | Use::Unknown);
        value
            .iter()
            .any(|(other, b)| index == other && (changed(a) || changed(b)))
    });
    if !clash && !options::returns(then.receiver, "") {
        let parameter = src(params(closure.node).next().unwrap_or(*pattern));
        hit.replace(
            MACHINE,
            format!(
                "filter(|&{parameter}| {stars}{}).map(|{parameter}| {})",
                src(then.receiver),
                src(unblocked(kept.body))
            ),
        );
    }
}

/// The pinned checks of `map` before a method that reads each result: `map_all_any_identity`, `map_collect_result_unit`
/// and `suspicious_map`.
pub(super) fn mapped<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, map: &Call<'a>, f: Node<'a>, out: &mut Output) {
    if !body.iterates(map.receiver, "map") {
        return;
    }
    let whole = body.span(call.node);
    match (call.name, &call.args[..]) {
        ("all" | "any", [test]) if body.identity(*test, &Ty::Std("bool", Vec::new())).is_some() => out
            .add(
                "clippy::map_all_any_identity",
                format!("usage of `.map(...).{}(identity)`", call.name),
                map.member.start..call.tail().end,
            )
            .replace(MACHINE, format!("{}({})", call.name, src(f))),
        ("collect", []) => {
            let types = [body.typed.ty(call.node), body.typed.expected(call.node).map(|e| e.ty)];
            let unit =
                |ty: &Ty| matches!(ty, Ty::Std("Result", parts) if parts.first() == Some(&Ty::Tuple(Vec::new())));
            if types.iter().flatten().any(unit) {
                out.add(
                    "clippy::map_collect_result_unit",
                    "`.map().collect()` can be replaced with `.try_for_each()`",
                    whole,
                )
                .replace(MACHINE, format!("{}.try_for_each({})", src(map.receiver), src(f)));
            }
        }
        ("count", []) => {
            let unit = |code: Node<'a>| match body.typed.ty(code) {
                Some(ty) if ty != Ty::Unknown => ty == Ty::Tuple(Vec::new()),
                _ => !matches!(code.kind(), N::Binary | N::Literal) || body.changes(code),
            };
            if body
                .closure(f)
                .is_some_and(|c| !unit(unwrapped(c.body)) && !body.changes(c.body))
            {
                out.add(
                    "clippy::suspicious_map",
                    "this call to `map()` won't have an effect on the call to `count()`",
                    whole,
                );
            }
        }
        _ => {}
    }
}

/// The pinned `lines_filter_map_ok`: an adapter that drops each error of `lines`, also when the reader gives no other item.
pub(super) fn endless<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let ok = |f: Node<'a>| match Closure::of(f) {
        Some(closure) => {
            let ok = Call::any(closure.body).filter(|c| c.name == "ok" && c.args.is_empty());
            ok.is_some_and(|c| closure.parameter().is_some_and(|x| names(c.receiver, x)))
        }
        None => leaf(unwrapped(f)) == Some("ok") && matches!(body.typed.qualifier(unwrapped(f)), Ty::Std("Result", _)),
    };
    if body.minor >= 57 && body.standard(call.receiver) == Some("Lines") && call.args.iter().all(|f| ok(*f)) {
        out.add(
            "clippy::lines_filter_map_ok",
            format!(
                "`{}()` will run forever if the iterator repeatedly produces an `Err`",
                call.name
            ),
            call.tail(),
        )
        .replace(REVIEW, "map_while(Result::ok)");
    }
}

/// The pinned `double_ended_iterator_last`.
pub(super) fn last<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    if !body.ends(call.receiver).is_some_and(|ends| ends.double && !ends.last) {
        return;
    }
    let item = body.item(call.receiver).unwrap_or(Ty::Unknown);
    let mut parts = vec![(call.tail(), "next_back()".to_owned())];
    if let Some(name) = body.immutable(call.receiver) {
        parts.push((name.start..name.start, "mut ".to_owned()));
    }
    // The other method drops the items in another order.
    let mode = match body.typed.significant_drop(&item) {
        Some(false) => MACHINE,
        _ => REVIEW,
    };
    out.add(
        "clippy::double_ended_iterator_last",
        "called `Iterator::last` on a `DoubleEndedIterator`; this will needlessly iterate the entire iterator",
        body.span(call.node),
    )
    .parts(mode, parts);
}

/// The pinned `manual_repeat_n`: `repeat(x).take(n)`.
pub(super) fn taken<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, count: Node<'a>, out: &mut Output) {
    let repeat = unwrapped(call.receiver);
    let (Some(path), Some(value), true) = (first(repeat), arg(repeat), body.minor >= 82) else {
        return;
    };
    if body.foreign(path, "iter::repeat") && body.site(call.node).is_some() {
        out.add(
            "clippy::manual_repeat_n",
            "this `repeat().take()` can be written more concisely",
            body.span(call.node),
        )
        .replace(
            MACHINE,
            format!("{}::iter::repeat_n({}, {})", body.library(), src(value), src(count)),
        );
    }
}

/// The pinned `range_zip_with_len`: `x.iter().zip(0..x.len())`.
pub(super) fn zipped<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, iter: &Call<'a>, range: Node<'a>, out: &mut Output) {
    let range = unwrapped(range);
    let list = unwrapped(iter.receiver);
    let bounded = range.child_nodes().count() == 3 && range.kind() == N::Range;
    if !bounded || list.kind() != N::Path || !body.full(list, range) {
        return;
    }
    // The pattern of the loop or of the closure that takes each pair.
    let taker = body.next(call.node).filter(|next| {
        matches!(
            next.name,
            "all"
                | "any"
                | "filter_map"
                | "find_map"
                | "flat_map"
                | "for_each"
                | "is_sorted_by_key"
                | "map"
                | "map_while"
                | "position"
                | "rposition"
                | "try_for_each"
        )
    });
    let looped = || {
        let user = body.around(call.node).next().filter(|p| word(*p, "for"))?;
        child(user, N::Pattern)
    };
    let pattern = match taker {
        Some(next) => match &next.args[..] {
            [f] => Closure::of(*f).and_then(|c| c.parameters.first().copied()),
            _ => None,
        },
        None => looped(),
    };
    let pair = pattern.and_then(|p| match p.child_nodes().collect::<Vec<_>>()[..] {
        [a, b] if src(p).starts_with('(') => Some([a, b]),
        _ => None,
    });
    let whole = body.span(call.node);
    let mut parts = vec![(whole.clone(), format!("{}.iter().enumerate()", src(iter.receiver)))];
    let mut mode = REVIEW;
    if let Some([a, b]) = pair {
        mode = MACHINE;
        parts.extend([(a.range(), src(b).to_owned()), (b.range(), src(a).to_owned())]);
    }
    out.add(
        "clippy::range_zip_with_len",
        "using `.zip()` with a range and `.len()`",
        whole,
    )
    .parts(mode, parts);
}

/// The pinned `inspect_for_each`.
pub(super) fn visited<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, inspect: &Call<'a>, out: &mut Output) {
    if body.iterates(inspect.receiver, "inspect") {
        out.add(
            "clippy::inspect_for_each",
            "called `inspect(..).for_each(..)` on an `Iterator`",
            inspect.member.start..body.span(call.node).end,
        );
    }
}

/// The pinned `by_ref_peekable_peek`.
pub(super) fn peeked<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, peekable: &Call<'a>, out: &mut Output) {
    let Some(lent) = Call::any(peekable.receiver).filter(|c| c.name == "by_ref") else {
        return;
    };
    if !body.iterates(lent.receiver, "by_ref") {
        return;
    }
    let whole = body.span(call.node);
    let span = lent.receiver.range().end..whole.end;
    let mut choices = Vec::new();
    let origin = prefix(unwrapped(lent.receiver)).map_or(lent.receiver, |(_, v)| v);
    // The iterator of a list of `Clone` items or of a text is `Clone`.
    let list = body.typed.origin(origin).and_then(Call::any);
    let cloneable = |n| body.typed.literals(n) || body.typed.ty(n).is_some_and(|ty| body.typed.cloneable(&ty));
    if list.is_some_and(|c| match c.name {
        "iter" | "into_iter" => cloneable(c.receiver),
        name => matches!(name, "chars" | "char_indices" | "bytes" | "lines"),
    }) {
        choices.push(vec![(span.clone(), ".clone().next().as_ref()".to_owned())]);
    }
    choices.push(vec![(span, ".next().as_ref()".to_owned())]);
    let locals = body.typed.locals();
    let local = locals
        .at(lent.receiver.range().start)
        .filter(|_| identifier(lent.receiver));
    if let Some(value) = local
        .and_then(|i| locals.get(i))
        .filter(|l| l.ty.is_none())
        .and_then(|l| l.value.clone())
        && let Some(init) = spanning(body.function, &value)
        && body.immutable(lent.receiver).is_none()
    {
        let text = if matches!(init.kind(), N::Binary | N::Range | N::Prefix) {
            format!("({}).peekable()", src(init))
        } else {
            format!("{}.peekable()", src(init))
        };
        choices.push(vec![
            (value, text),
            (lent.receiver.range().end..peekable.node.range().end, String::new()),
        ]);
    }
    out.add(
        "clippy::by_ref_peekable_peek",
        "calling `.by_ref().peekable().peek()` will advance the underlying iterator and consume its first output",
        whole,
    )
    .choices(REVIEW, choices);
}

/// The pinned `manual_try_fold`.
pub(super) fn attempted<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, [init, f]: [Node<'a>; 2], out: &mut Output) {
    let (Some(start), Some(closure)) = (body.constructed(init).and_then(|c| c.value), Closure::of(f)) else {
        return;
    };
    if body.minor >= 27 && body.iterates(call.receiver, "fold") {
        let bars = closure.node.children().filter_map(|c| match c {
            Element::Token(_, r) if slice(closure.node, r.clone()) == "|" => Some(r),
            _ => None,
        });
        let bars: Vec<_> = bars.take(2).collect();
        let [open, close] = &bars[..] else { return };
        let parameters = slice(closure.node, open.start..close.end);
        out.add(
            "clippy::manual_try_fold",
            "usage of `Iterator::fold` on a type that implements `Try`",
            call.tail(),
        )
        .replace(PLACEHOLDERS, format!("try_fold({}, {parameters} ...)", src(start)));
    }
}

// Whether the pinned evaluator has the value of an item of a list.
fn known(n: Node<'_>, typed: &Typed<'_, '_>) -> bool {
    let n = unwrapped(n);
    if n.kind() == N::Aggregate {
        !n.child_nodes().any(|c| c.kind() == N::Path || !known(c, typed))
    } else {
        eager::constant(n, Some(typed))
    }
}

/// The pinned `const_is_empty`.
pub(super) fn vacant<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let value = body.initial(call.receiver);
    let held = |n: Node<'a>| {
        n.child_nodes()
            .any(|a| a.kind() == N::Attribute && src(a).starts_with("#[cfg"))
    };
    let moved = value.range() != unwrapped(call.receiver).range();
    if moved && (held(body.function) || body.around(value).any(held)) {
        return;
    }
    let value = child(value, N::Block)
        .filter(|_| word(value, "const"))
        .map_or(value, |b| unwrapped(unblocked(b)));
    let text = src(value);
    let empty = match value.kind() {
        N::Literal => {
            let text = text.trim_start_matches(['b', 'c', 'r']);
            text.starts_with(['"', '#']).then(|| text.trim_matches('#') == "\"\"")
        }
        N::Aggregate if text.starts_with('[') => match body.typed.ty(value) {
            Some(Ty::Array(_, Some(length))) if word(value, ";") => Some(length == 0),
            _ if word(value, ";") => None,
            _ => {
                let mut items = value.child_nodes();
                items.all(|n| known(n, body.typed)).then(|| first(value).is_none())
            }
        },
        _ => None,
    };
    if let Some(empty) = empty {
        out.add(
            "clippy::const_is_empty",
            format!("this expression always evaluates to {empty}"),
            body.span(call.node),
        );
    }
}

/// The pinned `flat_map_option`: an `Option` for each item is the input of `filter_map`.
pub(super) fn optional<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let gives = body.typed.variant(unwrapped(f)) == Some("Some")
        || matches!(body.typed.output(body.initial(f)), Ty::Std("Option", _));
    if gives && body.iterates(call.receiver, "flat_map") {
        out.add(
            "clippy::flat_map_option",
            "used `flat_map` where `filter_map` could be used instead",
            call.member.clone(),
        )
        .replace(MACHINE, "filter_map");
    }
}

/// The pinned `filter_map_next`.
pub(super) fn found<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, map: &Call<'a>, f: Node<'a>, out: &mut Output) {
    if body.iterates(map.receiver, "filter_map") {
        out.add(
            "clippy::filter_map_next",
            "called `filter_map(..).next()` on an `Iterator`",
            body.span(call.node),
        )
        .replace(MACHINE, format!("{}.find_map({})", src(map.receiver), src(f)));
    }
}

/// The pinned `unnecessary_join`: `collect` to a `String` joins the parts.
pub(super) fn united<'a>(
    body: &Body<'_, '_, 'a>,
    call: &Call<'a>,
    collect: &Call<'a>,
    between: Node<'a>,
    out: &mut Output,
) {
    let text = Ty::Std("String", Vec::new());
    if strings::string(between).is_some_and(|s| s.is_empty())
        && matches!(body.typed.ty(collect.node), Some(Ty::Std("Vec", args)) if args == [text])
    {
        out.add(
            "clippy::unnecessary_join",
            "called `.collect::<Vec<String>>().join(\"\")` on an iterator",
            collect.member.start..body.span(call.node).end,
        )
        .replace(MACHINE, "collect::<String>()");
    }
}
