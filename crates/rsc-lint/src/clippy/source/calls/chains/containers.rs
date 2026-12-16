use super::{
    Hit, MACHINE, Method, N, Position, REVIEW, ResultHit, SyntaxNode, argument, array_len, at, base, method_name,
    number, pair, text, two_params, type_argument,
};

/// Resolved collection and adjustment of the initial value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Collection {
    /// A vector with an integer element type.
    Vector(&'static str),
    /// A slice with a verified scalar index.
    Slice,
    /// An array literal.
    Array,
    /// An owned hash map.
    Map,
    /// A borrowed hash map.
    BorrowedMap,
}

fn full(node: SyntaxNode<'_>) -> bool {
    method_name(node) == Some("drain") && argument(node).is_some_and(|r| r.text() == b"..")
}

pub(super) fn check(m: &Method<'_>, kind: Collection, position: Position) -> ResultHit {
    let recv = m.receiver;
    let input = text(recv)?;
    let inner = method_name(recv);
    let vector = matches!(kind, Collection::Vector(_));
    Ok(Some(match (kind, m.name) {
        (Collection::Slice, "chunks_exact")
            if let Some(n) = number(m.arg()?)
                && n != 0 =>
        {
            at(
                "clippy::chunks_exact_to_as_chunks",
                "using `chunks_exact` with a constant chunk size",
                m.tail(),
            )
            .advice(format!("consider using `as_chunks::<{n}>()` instead"))
        }
        (_, "drain") if vector && full(m.node) => {
            if position == Position::Discarded {
                at("clippy::clear_with_drain", "`drain` used to clear a `Vec`", m.tail()).replace(MACHINE, "clear()")
            } else {
                // The vector can still have later uses. Consuming it would move the binding.
                at("clippy::iter_with_drain", "`drain(..)` used on a `Vec`", m.tail())
            }
        }
        (_, "truncate") if vector && number(m.arg()?) == Some(0) => m
            .hit("clippy::manual_clear", "truncating to zero length")
            .suggest(m.tail(), MACHINE, "clear()"),
        (_, "resize")
            if vector
                && let Some([size, value]) = pair(m.node)
                && number(size) == Some(0)
                && value.kind() == N::Literal =>
        {
            m.hit("clippy::vec_resize_to_zero", "emptying a vector with `resize`")
                .suggest(m.tail(), REVIEW, "clear()")
        }
        (_, "collect")
            if vector && full(recv) && type_argument(m.node) == Some("Vec<_>") && base(recv)?.kind() == N::Path =>
        {
            m.hit(
                "clippy::drain_collect",
                "draining all elements of a collection into a new collection of the same type",
            )
            .replace(MACHINE, format!("std::mem::take(&mut {})", text(base(recv)?)?))
        }
        (_, "extend") if vector && full(m.arg()?) && base(m.arg()?)?.kind() == N::Path => m
            .hit(
                "clippy::extend_with_drain",
                "use of `extend` instead of `append` for moving the full contents of a second `Vec`",
            )
            .replace(MACHINE, format!("{input}.append(&mut {})", text(base(m.arg()?)?)?)),
        (Collection::Slice, "unwrap")
            if inner == Some("get")
                && let Some(index) = argument(recv) =>
        {
            m.hit("clippy::get_unwrap", "called `.get().unwrap()` on a slice")
                .replace(MACHINE, format!("&{}[{}]", text(base(recv)?)?, text(index)?))
        }
        (Collection::Slice, "is_some") if inner == Some("first") => m
            .hit(
                "clippy::unnecessary_first_then_check",
                "unnecessary use of `first().is_some()` to check if slice is not empty",
            )
            .replace(MACHINE, format!("!{}.is_empty()", text(base(recv)?)?)),
        (Collection::Map, "is_some")
            if inner == Some("get")
                && let Some(key) = argument(recv) =>
        {
            let key = text(key)?;
            Hit::new(
                "clippy::unnecessary_get_then_check",
                m.chain()?,
                format!("unnecessary use of `get({key}).is_some()`"),
            )
            .replace(REVIEW, format!("contains_key({key})"))
        }
        (Collection::Vector(ty), "sort") => Hit::new(
            "clippy::stable_sort_primitive",
            m.node.range(),
            format!("used `sort` on primitive type `{ty}`"),
        )
        .replace(MACHINE, format!("{input}.sort_unstable()")),
        (_, "sort_by")
            if vector
                && let Some((a, b, call)) = two_params(m.arg()?)
                && method_name(call) == Some("cmp")
                && text(base(call)?)? == a
                && argument(call).is_some_and(|arg| arg.text() == b.as_bytes()) =>
        {
            m.hit("clippy::unnecessary_sort_by", "consider using `sort`")
                .suggest(m.tail(), MACHINE, "sort()")
        }
        (Collection::Array, "is_empty") if let Some(len) = array_len(recv) => Hit::new(
            "clippy::const_is_empty",
            m.node.range(),
            format!("this expression always evaluates to {}", len == 0),
        ),
        (_, "len" | "iter") if vector && inner == Some("as_slice") => {
            let name = m.name;
            let span = base(recv)?.range().end..recv.range().end;
            let message = format!(
                "this `as_slice` is unnecessary because the following method (`{name}`) can be called on `Vec` directly"
            );
            Hit::new("clippy::unnecessary_as_slice", span, message).replace(MACHINE, "")
        }
        _ => return Ok(None),
    }))
}
