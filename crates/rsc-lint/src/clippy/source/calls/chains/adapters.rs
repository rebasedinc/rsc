use super::{
    Hit, MACHINE, Method, N, REVIEW, ResultHit, SyntaxNode, argument, array_len, at, base, binary, body, closure,
    comparison, function, member, method_name, number, pair, parts, quoted, related, text, two_params, type_argument,
    unary,
};

/// Proven initial iterator source. Use standard iterators with no custom adapters or method overrides.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sequence {
    /// A slice of unsigned 32-bit integers, with primitive arithmetic and pure map closures.
    Numbers,
    /// A byte slice.
    Bytes,
    /// A slice of strings with nontrivial clones.
    Strings,
    /// A slice of copyable options.
    Options,
    /// An owning iterator over options.
    OwnedOptions,
    /// An owning iterator over results.
    Results,
    /// A reference to a map.
    Map,
    /// An array literal, excluding repeat syntax.
    Array,
    /// A range with a usize length for repetition.
    Range,
    /// A standard repeat constructor.
    Repeat,
    /// An iterator parameter.
    Iterator,
}

pub(super) fn check(m: &Method<'_>, kind: Sequence) -> ResultHit {
    let recv = m.receiver;
    let inner = method_name(recv);
    let input = text(recv)?;
    Ok(Some(match (kind, m.name) {
        (Sequence::Iterator, "peek") if inner == Some("peekable") && method_name(base(recv)?) == Some("by_ref") => {
            let start = base(base(recv)?)?.range().end;
            m.hit(
                "clippy::by_ref_peekable_peek",
                concat!(
                    "calling `.by_ref().peekable().peek()` will advance the underlying iterator ",
                    "and consume its first output",
                ),
            )
            .suggest(start..m.node.range().end, REVIEW, ".next().as_ref()")
        }
        (Sequence::Iterator, "for_each")
            if inner == Some("inspect")
                && m.arg()?.text().starts_with(b"|_|")
                && body(m.arg()?).is_some_and(|n| n.text() == b"()") =>
        {
            at(
                "clippy::inspect_for_each",
                "called `inspect(..).for_each(..)` on an `Iterator`",
                m.chain()?,
            )
        }
        (Sequence::Numbers | Sequence::Strings | Sequence::Bytes | Sequence::Options, "into_iter")
            if recv.kind() == N::Path =>
        {
            at(
                "clippy::into_iter_on_ref",
                "this `.into_iter()` call is equivalent to `.iter()` and will not consume the `slice`",
                m.member.clone(),
            )
            .replace(MACHINE, "iter")
        }
        (Sequence::Numbers | Sequence::Bytes, "cloned") if inner == Some("iter") => at(
            "clippy::cloned_instead_of_copied",
            "used `cloned` where `copied` could be used instead",
            m.member.clone(),
        )
        .replace(MACHINE, "copied"),
        (Sequence::Strings, "count" | "take") if inner == Some("cloned") => {
            let span = base(recv)?.range().end..m.node.range().end;
            if m.name == "count" {
                m.hit("clippy::redundant_iter_cloned", "unneeded cloning of iterator items")
                    .suggest(span, MACHINE, ".count()")
            } else {
                m.hit(
                    "clippy::iter_overeager_cloned",
                    "unnecessarily eager cloning of iterator items",
                )
                .suggest(span, MACHINE, format!(".take({}).cloned()", text(m.arg()?)?))
            }
        }
        (Sequence::Numbers, "filter_map" | "find_map" | "flat_map") => return mapping(m),
        (Sequence::Numbers, "count") if inner == Some("map") => m.hit(
            "clippy::suspicious_map",
            "this call to `map()` won't have an effect on the call to `count()`",
        ),
        (Sequence::Numbers, "len") if inner == Some("collect") && type_argument(recv) == Some("Vec<_>") => at(
            "clippy::needless_collect",
            "avoid using `collect()` when not needed",
            m.chain()?,
        )
        .replace(MACHINE, "count()"),
        (Sequence::Numbers, "all" | "any")
            if inner == Some("map")
                && closure(m.arg()?).is_some_and(|(x, v)| x == v)
                && let Some(f) = argument(recv) =>
        {
            let name = m.name;
            Hit::new(
                "clippy::map_all_any_identity",
                m.chain()?,
                format!("usage of `.map(...).{name}(identity)`"),
            )
            .replace(MACHINE, format!("{name}({})", text(f)?))
        }
        (Sequence::Numbers, "fold") => return fold(m),
        (Sequence::Numbers, "collect") if inner == Some("map") => return collect(m),
        (Sequence::Map, "map") if inner == Some("iter") && values_only(m.arg()?) => m
            .hit("clippy::iter_kv_map", "iterating on a map's values")
            .replace(MACHINE, format!("{}.values()", text(base(recv)?)?)),
        (Sequence::Numbers, "zip")
            if inner == Some("iter")
                && let Some(end) = range_end(m.arg()?)
                && method_name(end) == Some("len")
                && base(end)?.text() == base(recv)?.text() =>
        {
            m.hit("clippy::range_zip_with_len", "using `.zip()` with a range and `.len()`")
                .replace(REVIEW, format!("{input}.enumerate()"))
        }
        (Sequence::Range, "map")
            if recv.kind() == N::Aggregate
                && let Some(range) = recv.child_nodes().next()
                && let Some(end) = range_end(range)
                && m.arg()?.text().starts_with(b"|_|")
                && let Some(v) = body(m.arg()?)
                && v.kind() == N::Literal =>
        {
            parts(
                m.hit(
                    "clippy::map_with_unused_argument_over_ranges",
                    "map of a closure that does not depend on its parameter over a range",
                ),
                REVIEW,
                vec![
                    (recv.range().start..m.member.end, "std::iter::repeat_n".into()),
                    (m.arg()?.range(), format!("{}, {}", text(v)?, text(end)?)),
                ],
            )
        }
        (Sequence::Repeat, "take") if let Some(item) = unary(recv, "std::iter::repeat") => m
            .hit(
                "clippy::manual_repeat_n",
                "this `repeat().take()` can be written more concisely",
            )
            .replace(
                MACHINE,
                format!("std::iter::repeat_n({}, {})", text(item)?, text(m.arg()?)?),
            ),
        (Sequence::Repeat, "collect")
            if inner == Some("take")
                && type_argument(m.node) == Some("String")
                && let Some(item) = unary(base(recv)?, "std::iter::repeat")
                && quoted(item).is_some()
                && let Some(n) = argument(recv) =>
        {
            m.hit(
                "clippy::manual_str_repeat",
                "manual implementation of `str::repeat` using iterators",
            )
            .replace(MACHINE, format!("{}.repeat({})", text(item)?, text(n)?))
        }
        (Sequence::Array, "into_iter") => match array_len(recv) {
            Some(0) => m
                .hit(
                    "clippy::iter_on_empty_collections",
                    "`into_iter` call on an empty collection",
                )
                .replace(REVIEW, "std::iter::empty()"),
            Some(1) if let Some(value) = recv.child_nodes().next() => m
                .hit(
                    "clippy::iter_on_single_items",
                    "`into_iter` call on a collection with only one item",
                )
                .replace(REVIEW, format!("std::iter::once({})", text(value)?)),
            _ => return Ok(None),
        },
        (Sequence::Array, "skip")
            if inner == Some("iter")
                && let Some(size) = array_len(base(recv)?)
                && number(m.arg()?).is_some_and(|n| n > size) =>
        {
            m.hit(
                "clippy::iter_out_of_bounds",
                "this `.skip()` call skips more items than the iterator will produce",
            )
        }
        (Sequence::Bytes, "count")
            if inner == Some("filter")
                && let Some(f) = argument(recv)
                && comparison(f, "**", b"==").is_some() =>
        {
            m.hit(
                "clippy::naive_bytecount",
                "you appear to be counting bytes the naive way",
            )
        }
        (_, "map") if matches!(inner, Some("filter" | "find")) => return filtered(m, kind),
        _ => return Ok(None),
    }))
}

fn range_end(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let [start, op, end] = binary(node)?;
    (node.kind() == N::Range && number(start) == Some(0) && op.text() == b"..").then_some(end)
}

fn values_only(f: SyntaxNode<'_>) -> bool {
    let Some(pattern) = f.child_nodes().next().and_then(|p| p.child_nodes().next()) else {
        return false;
    };
    let Some(result) = body(f) else { return false };
    pattern.text().starts_with(b"(")
        && result.kind() == N::Path
        && pattern
            .child_nodes()
            .map(|n| n.text())
            .eq([b"_".as_slice(), result.text()])
}

fn mapping(m: &Method<'_>) -> ResultHit {
    let f = m.arg()?;
    let (Some((x, _)), Some(value)) = (closure(f), body(f)) else {
        return Ok(None);
    };
    Ok(Some(match m.name {
        "flat_map" if method_name(value) == Some("checked_add") && text(base(value)?)? == x => at(
            "clippy::flat_map_option",
            "used `flat_map` where `filter_map` could be used instead",
            m.member.clone(),
        )
        .replace(MACHINE, "filter_map"),
        "filter_map" if unary(value, "Some").is_some() => at(
            "clippy::unnecessary_filter_map",
            "this `.filter_map(..)` can be written more simply using `.map(..)`",
            m.tail(),
        ),
        "find_map" if unary(value, "Some").is_some() => at(
            "clippy::unnecessary_find_map",
            "this `.find_map(..)` can be written more simply using `.map(..).next()`",
            m.tail(),
        ),
        "filter_map"
            if method_name(value) == Some("then")
                && let Some(thunk) = argument(value)
                && thunk.text().starts_with(b"||")
                && let Some(expr) = body(thunk) =>
        {
            let test = text(base(value)?)?;
            at(
                "clippy::filter_map_bool_then",
                "usage of `bool::then` in `filter_map`",
                m.tail(),
            )
            .replace(MACHINE, format!("filter(|&{x}| {test}).map(|{x}| {})", text(expr)?))
        }
        _ => return Ok(None),
    }))
}

fn fold(m: &Method<'_>) -> ResultHit {
    let Some([initial, f]) = pair(m.node) else {
        return Ok(None);
    };
    let Some((sum, x, expr)) = two_params(f) else {
        return Ok(None);
    };
    if number(initial) == Some(0)
        && let Some([left, op, right]) = binary(expr)
        && op.text() == b"+"
        && text(left)? == sum
        && text(right)? == x
    {
        return Ok(Some(
            at(
                "clippy::unnecessary_fold",
                "this `.fold` can be written more succinctly using another method",
                m.tail(),
            )
            .replace(MACHINE, "sum::<u32>()"),
        ));
    }
    let Some(init) = unary(initial, "Some") else {
        return Ok(None);
    };
    if method_name(expr) != Some("checked_add") || text(base(expr)?)?.strip_suffix('?') != Some(sum) {
        return Ok(None);
    }
    let mut hit = at(
        "clippy::manual_try_fold",
        "usage of `Iterator::fold` on a type that implements `Try`",
        m.tail(),
    );
    // Early exit must only skip reads from the original slice.
    if method_name(m.receiver) == Some("iter")
        && base(m.receiver)?.kind() == N::Path
        && init.kind() == N::Literal
        && let Some(value) = argument(expr)
        && text(value)?.strip_prefix('*') == Some(x)
    {
        hit = hit.replace(
            REVIEW,
            format!("try_fold({}, |{sum}, {x}| {sum}.checked_add(*{x}))", text(init)?),
        );
    }
    Ok(Some(hit))
}

fn collect(m: &Method<'_>) -> ResultHit {
    let Some(f) = argument(m.receiver) else { return Ok(None) };
    let Some(expr) = body(f) else { return Ok(None) };
    Ok(Some(match type_argument(m.node) {
        Some("String") if expr.kind() == N::Expression && expr.text().starts_with(b"format!(") => {
            let mut hit = m
                .hit(
                    "clippy::format_collect",
                    "use of `format!` to build up a string from an iterator",
                )
                .advice("... and use the `write!` macro here");
            hit.related = Some((
                member(m.receiver).ok_or_else(|| m.receiver.range())?,
                "call `fold` instead",
            ));
            hit
        }
        Some("Result<(), _>") if function(expr).is_some_and(|p| p.starts_with("Ok::<")) => m
            .hit(
                "clippy::map_collect_result_unit",
                "`.map().collect()` can be replaced with `.try_for_each()`",
            )
            .replace(
                MACHINE,
                format!("{}.try_for_each({})", text(base(m.receiver)?)?, text(f)?),
            ),
        _ => return Ok(None),
    }))
}

fn filtered(m: &Method<'_>, kind: Sequence) -> ResultHit {
    let Some(test) = argument(m.receiver) else {
        return Ok(None);
    };
    let f = m.arg()?;
    let (Some((a, _)), Some((b, _)), Some(predicate), Some(unwrap)) = (closure(test), closure(f), body(test), body(f))
    else {
        return Ok(None);
    };
    if method_name(unwrap) != Some("unwrap") {
        return Ok(None);
    }
    let filter = method_name(m.receiver) == Some("filter");
    let option = method_name(predicate) == Some("is_some");
    if !option && method_name(predicate) != Some("is_ok") {
        return Ok(None);
    }
    let (left, right) = (base(predicate)?, base(unwrap)?);
    if text(left)? == a && text(right)? == b {
        return Ok(Some(match (kind, filter, option) {
            (Sequence::Options | Sequence::OwnedOptions, true, true) => at(
                "clippy::option_filter_map",
                "`filter` for `Some` followed by `unwrap`",
                m.chain()?,
            )
            .replace(MACHINE, "flatten()"),
            (Sequence::Results, true, false) => at(
                "clippy::result_filter_map",
                "`filter` for `Ok` followed by `unwrap`",
                m.chain()?,
            )
            .replace(MACHINE, "flatten()"),
            (Sequence::Options, false, true) => at(
                "clippy::manual_find_map",
                "`find(..).map(..)` can be simplified as `find_map(..)`",
                m.chain()?,
            )
            .replace(MACHINE, format!("find_map(|{a}| *{a})")),
            _ => return Ok(None),
        }));
    }
    if filter
        && option
        && let Some(path) = function(left)
        && let Some(input) = unary(left, path)
        && let Some(output) = unary(right, path)
        && text(input)? == format!("*{a}")
        && text(output)? == b
    {
        return Ok(Some(related(
            at(
                "clippy::manual_filter_map",
                "`filter(..).map(..)` can be simplified as `filter_map(..)`",
                m.chain()?,
            ),
            left,
            concat!(
                "the suggestion might change the behavior of the program when merging `filter` and `map`, ",
                "because this expression potentially contains side effects and will only execute once",
            ),
        )));
    }
    Ok(None)
}
