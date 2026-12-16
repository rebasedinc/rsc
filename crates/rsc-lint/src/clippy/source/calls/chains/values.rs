use super::{
    Hit, Kind, MACHINE, Method, N, Position, REVIEW, ResultHit, SyntaxNode, UNSPECIFIED, at, base, binary, function,
    member, method_name, number, pair, parts, related, text, unary,
};

/// Verified facts for direct value operations. Supply a fact only for the matching type and context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value {
    /// An unsigned integer with its primitive type name.
    Unsigned(&'static str),
    /// A standard vector.
    Vector,
    /// A reference-counted pointer to a byte.
    RcByte,
    /// A copy-on-write string.
    CowStr,
    /// A shared task waker.
    Waker,
    /// A string slice with an unchanged reference type.
    Str,
    /// A standard conversion with a proven From implementation and the same inferred target.
    Infallible,
    /// A byte pointer. Resolve the operand of any explicit cast to usize.
    Pointer,
    /// A pointer to a zero-sized type.
    ZeroSized,
    /// A boxed Any value.
    BoxAny,
    /// A unit value.
    Unit,
    /// A MaybeUninit payload for which uninitialized storage is invalid.
    InitializedType,
    /// A mutable reference to a mutex.
    Mutex,
    /// A read-write lock whose guard has only shared uses.
    ReadOnly,
    /// A standard function call.
    Standard,
    /// A direct inherent function on a non-Copy type. Protect exported signatures.
    Inherent,
}

pub(super) fn check(node: SyntaxNode<'_>, method: Option<&Method<'_>>, kind: Value, position: Position) -> ResultHit {
    if kind == Value::Inherent && node.kind() == N::Item {
        return definition(node);
    }
    if kind == Value::Standard
        && position == Position::Constant
        && node.kind() == N::Expression
        && node.text().starts_with(b"unsafe")
        && let Some(block) = node.child_nodes().next()
        && block.kind() == N::Block
        && block.child_nodes().count() == 1
        && let Some(statement) = block.child_nodes().next()
        && let Some(call) = statement.child_nodes().next()
        && statement.range() == call.range()
        && let Some(n) = unary(call, "NonZeroU32::new_unchecked")
        && number(n).is_some_and(|v| v != 0 && u32::try_from(v).is_ok())
    {
        return Ok(Some(
            at(
                "clippy::useless_nonzero_new_unchecked",
                "`NonZeroU32::new()` and `Option::unwrap()` can be safely used in a `const` context",
                node.range(),
            )
            .replace(MACHINE, format!("NonZeroU32::new({}).unwrap()", text(n)?)),
        ));
    }
    if kind == Value::Standard
        && function(node) == Some("std::mem::swap")
        && let Some([a, b]) = pair(node)
        && a.text().starts_with(b"&mut ")
        && b.text().starts_with(b"&mut ")
        && let (Some(place), Some(value)) = (a.child_nodes().last(), b.child_nodes().last())
        && place.kind() == N::Path
        && value.kind() == N::Literal
    {
        return Ok(Some(related(
            at(
                "clippy::swap_with_temporary",
                "swapping with a temporary value is inefficient",
                node.range(),
            )
            .replace(MACHINE, format!("{} = {}", text(place)?, text(value)?)),
            value,
            "this expression returns a temporary value",
        )));
    }
    let Some(m) = method else { return Ok(None) };
    let recv = m.receiver;
    let input = text(recv)?;
    let inner = method_name(recv);
    Ok(Some(match (kind, m.name) {
        (Value::Unsigned(ty), "clone") => Hit::new(
            "clippy::clone_on_copy",
            node.range(),
            format!("using `clone` on type `{ty}` which implements the `Copy` trait"),
        )
        .replace(MACHINE, input.to_owned()),
        (Value::RcByte, "clone") => m
            .hit("clippy::clone_on_ref_ptr", "using `.clone()` on a ref-counted pointer")
            .replace(UNSPECIFIED, format!("std::rc::Rc::<u8>::clone(&{input})")),
        (Value::Vector, "to_vec") => m
            .hit(
                "clippy::implicit_clone",
                "implicitly cloning a `Vec` by calling `to_vec` on its dereferenced type",
            )
            .replace(MACHINE, format!("{input}.clone()")),
        // One alternative moves the Cow. Do not assume that it has no later uses.
        (Value::CowStr, "to_owned") => m.hit(
            "clippy::suspicious_to_owned",
            "this `to_owned` call clones the `Cow<'_, str>` itself and does not cause its contents to become owned",
        ),
        (Value::Waker, "wake") if inner == Some("clone") => m
            .hit("clippy::waker_clone_wake", "cloning a `Waker` only to wake it")
            .replace(MACHINE, format!("{}.wake_by_ref()", text(base(recv)?)?)),
        (Value::Str, "as_ref") => m
            .hit("clippy::useless_asref", "this call to `as_ref` does nothing")
            .replace(MACHINE, input.to_owned()),
        (Value::Unsigned(ty), "unwrap_or")
            if inner == Some("checked_add")
                && text(m.arg()?)? == format!("{ty}::MAX")
                && let Some(value) = super::argument(recv) =>
        {
            m.hit("clippy::manual_saturating_arithmetic", "manual saturating arithmetic")
                .replace(
                    MACHINE,
                    format!("{}.saturating_add({})", text(base(recv)?)?, text(value)?),
                )
        }
        (Value::Unsigned(ty), "min") if text(m.arg()?)? == format!("{ty}::MAX") => Hit::new(
            "clippy::unnecessary_min_or_max",
            node.range(),
            format!("`{input}` is never greater than `{ty}::MAX` and has therefore no effect"),
        )
        .replace(MACHINE, input.to_owned()),
        (Value::Infallible, "unwrap") if inner == Some("try_into") => parts(
            at(
                "clippy::unnecessary_fallible_conversions",
                "use of a fallible conversion when an infallible one could be used",
                m.chain()?,
            ),
            MACHINE,
            vec![
                (member(recv).ok_or_else(|| recv.range())?, "into".into()),
                (m.suffix(), String::new()),
            ],
        ),
        (Value::Standard, "unwrap_unchecked") if function(recv) == Some("std::str::from_utf8") =>
        // A conversion alone cannot establish the validity of the bytes.
        {
            m.hit(
                "clippy::unnecessary_unwrap_unchecked",
                "usage of `unwrap_unchecked` when an `_unchecked` variant of the function exists",
            )
        }
        (Value::Pointer, "offset") => return offset(m),
        (Value::ZeroSized, "add" | "offset") => m.hit("clippy::zst_offset", "offset calculation on zero-sized value"),
        (Value::BoxAny, "type_id") if recv.kind() == N::Path => m
            .hit("clippy::type_id_on_box", "calling `.type_id()` on `Box<dyn Any>`")
            .suggest(recv.range(), REVIEW, format!("(*{input})")),
        (Value::Unit, "hash") if input == "()" => m
            .hit(
                "clippy::unit_hash",
                "this call to `hash` on the unit type will do nothing",
            )
            .replace(REVIEW, format!("0_u8.hash({})", text(m.arg()?)?)),
        (Value::InitializedType, "assume_init") if function(recv).is_some_and(|f| f.ends_with("::uninit")) => m.hit(
            "clippy::uninit_assumed_init",
            "this call for this type may be undefined behavior",
        ),
        (Value::Mutex, "lock") => at(
            "clippy::mut_mutex_lock",
            "calling `&mut Mutex::lock` unnecessarily locks an exclusive (mutable) reference",
            m.member.clone(),
        )
        .replace(REVIEW, "get_mut"),
        (Value::ReadOnly, "write") => m
            .hit(
                "clippy::readonly_write_lock",
                "this write lock is used only for reading",
            )
            .replace(REVIEW, format!("{input}.read()")),
        _ => return Ok(None),
    }))
}

fn offset(m: &Method<'_>) -> ResultHit {
    let arg = m.arg()?;
    let (hit, change) = if number(arg).is_some_and(|v| isize::try_from(v).is_ok()) {
        (
            m.hit("clippy::ptr_offset_by_literal", "use of `offset` with a literal"),
            (arg.range(), text(arg)?.to_owned()),
        )
    } else if let Some([value, op, ty]) = binary(arg)
        && op.text() == b"as"
        && ty.text() == b"isize"
    {
        (
            m.hit(
                "clippy::ptr_offset_with_cast",
                "use of `offset` with a `usize` cast to an `isize`",
            ),
            (value.range().end..arg.range().end, String::new()),
        )
    } else {
        return Ok(None);
    };
    Ok(Some(parts(
        hit,
        MACHINE,
        vec![(m.member.clone(), "add".into()), change],
    )))
}

fn definition(node: SyntaxNode<'_>) -> ResultHit {
    let mut names = node.children().filter_map(|child| match child {
        rsc_syntax::Element::Token(Kind::Keyword | Kind::Ident, range) => Some(&node.source()[range]),
        _ => None,
    });
    let public = node
        .child_nodes()
        .any(|n| n.kind() == N::Visibility && n.text() == b"pub");
    let mut params = node.child_nodes().filter(|n| n.kind() == N::Parameter);
    let first = params.next();
    let output = node.child_nodes().find(|n| n.kind() == N::Type);
    let name = names.find(|s| *s == b"fn").and_then(|_| names.next());
    Ok(Some(match name {
        Some(b"new") if output.is_some_and(|v| matches!(v.text(), b"u8" | b"u16" | b"u32" | b"u64" | b"usize")) => at(
            "clippy::new_ret_no_self",
            "methods called `new` usually return `Self`",
            node.range(),
        ),
        Some(b"next")
            if public
                && first.is_some_and(|p| p.text() == b"&mut self")
                && params.next().is_none()
                && output.is_some_and(|v| v.text().starts_with(b"Option<")) =>
        {
            at(
                "clippy::should_implement_trait",
                "method `next` can be confused for the standard trait method `std::iter::Iterator::next`",
                node.range(),
            )
        }
        Some(n)
            if !public
                && n.starts_with(b"from_")
                && let Some(p) = first
                && p.text() == b"self" =>
        {
            at(
                "clippy::wrong_self_convention",
                "methods called `from_*` usually take no `self`",
                p.range(),
            )
        }
        _ => return Ok(None),
    }))
}
