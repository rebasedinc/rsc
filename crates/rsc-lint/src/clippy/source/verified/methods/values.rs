//! The rules on numbers, raw pointers, conversions and locks.

use super::*;
use references::prefix;
use std::cmp::Ordering;

/// The pinned `unnecessary_min_or_max`: `min` or `max` with a limit of the type, or on two known numbers.
pub(super) fn limited<'a>(body: &Body<'_, 'a>, call: &Call<'a>, other: Node<'a>, out: &mut Output) {
    let known = [call.receiver, other].map(|n| body.counted(n));
    // A literal without a suffix takes the type of the other side.
    let ty = match body.typed.ty(call.receiver) {
        None if known[0].is_some() => body.typed.ty(other),
        ty => ty,
    };
    let integer = matches!(&ty, Some(Ty::Std(name, _)) if integer_type(name));
    let limits = ty.as_ref().and_then(|ty| body.typed.limits(ty));
    let extreme = |n| match limits? {
        _ if ty == Some(Ty::Std("isize", Vec::new())) => None,
        // The driver has no value for the negation of the literal of the least value.
        (least, _) if least != 0 && prefix(unwrapped(n)).is_some_and(|(_, v)| v.kind() == N::Literal) => None,
        (least, _) if body.typed.integer(n) == Some(least) => Some(Ordering::Less),
        (_, greatest) if body.typed.value(n) == Some(greatest) => Some(Ordering::Greater),
        _ => None,
    };
    let order = match known {
        [Some(a), Some(b)] if integer || ty.is_none() => a.cmp(&b),
        _ if integer => match extreme(call.receiver).or_else(|| extreme(other).map(Ordering::reverse)) {
            Some(order) => order,
            None => return,
        },
        _ => return,
    };
    let kept = match (call.name, order) {
        ("min", Ordering::Less) | ("max", Ordering::Greater) => call.receiver,
        _ => other,
    };
    let compared = if order == Ordering::Less { "greater" } else { "smaller" };
    let [left, right] = [call.receiver, other].map(src);
    out.add(
        "clippy::unnecessary_min_or_max",
        format!("`{left}` is never {compared} than `{right}` and has therefore no effect"),
        body.span(call.node),
    )
    .replace(MACHINE, src(kept).to_owned());
}

/// The pinned `manual_saturating_arithmetic`: a checked operation with the limit in the place of `None`.
pub(super) fn saturating<'a>(body: &Body<'_, 'a>, call: &Call<'a>, checked: &Call<'a>, out: &mut Output) {
    let (Some(operator), [operand], Some((least, greatest))) = (
        checked.name.strip_prefix("checked_"),
        &checked.args[..],
        body.typed.ty(checked.receiver).and_then(|ty| body.typed.limits(&ty)),
    ) else {
        return;
    };
    let signed = least < 0;
    let limit = call.args.first().map(|n| unwrapped(*n));
    let most = match limit {
        None => signed,
        Some(n) if src(n).ends_with("::max_value()") => true,
        Some(n) if src(n).ends_with("::min_value()") => false,
        Some(n)
            if !matches!(n.kind(), N::Literal | N::Path)
                && prefix(n).is_none_or(|(sign, v)| sign != "-" || v.kind() != N::Literal) =>
        {
            return;
        }
        Some(n) if body.typed.constant(n) => return,
        // The driver does not know the constants of the old modules, such as `std::u32::MAX`.
        Some(n) if defaults::words(n).len() > 2 => return,
        Some(n) if body.typed.value(n) == Some(greatest) => true,
        Some(n) if body.typed.integer(n) == Some(least) => false,
        Some(_) => return,
    };
    let number = unwrapped(*operand);
    let (negative, number) = match prefix(number) {
        Some((sign, value)) => (sign == "-", unwrapped(value)),
        None => (false, number),
    };
    let fits = match (operator, most) {
        _ if limit.is_none() && (signed || operator != "sub") => false,
        ("add", _) if signed => number.kind() == N::Literal && most != negative,
        ("sub", _) if signed => number.kind() == N::Literal && most == negative,
        ("add" | "mul", true) | ("sub", false) => !signed,
        _ => false,
    };
    if fits {
        out.add(
            "clippy::manual_saturating_arithmetic",
            "manual saturating arithmetic",
            body.span(call.node),
        )
        .replace(
            MACHINE,
            format!("{}.saturating_{operator}({})", src(checked.receiver), src(*operand)),
        );
    }
}

/// The pinned `swap_with_temporary` for two references to values of the type `own`.
pub(super) fn swapped<'a>(body: &Body<'_, 'a>, n: Node<'a>, own: &Ty, sides: [Node<'a>; 2], out: &mut Output) {
    // The place of a side with a `*` for each further dereference, or the temporary value behind its `&mut`.
    let side = |n: Node<'a>| {
        let Some((_, value)) = prefix(unwrapped(n)).filter(|(sign, _)| *sign == "&mut") else {
            return called(unwrapped(n)).is_none().then(|| Ok(format!("*{}", src(n))));
        };
        let (at, mut stars) = (unwrapped(value), String::new());
        let mut ty = body
            .typed
            .ty(at)
            .filter(|_| called(at).is_none_or(|m| matches!(m, "vec" | "format")))?;
        // A type can be its own target.
        while ty != *own {
            ty = body.typed.deref(&ty);
            if ty == Ty::Unknown || stars.len() > 8 {
                return None;
            }
            stars.push('*');
        }
        let place = match at.kind() {
            N::Path => !body.typed.constant(at),
            N::Prefix => src(at).starts_with('*'),
            N::Postfix => ![")", "?", ".await"].iter().any(|end| src(at).ends_with(end)),
            _ => false,
        };
        Some(if place || !stars.is_empty() {
            Ok(stars + src(value))
        } else {
            Err(value)
        })
    };
    let [Some(left), Some(right)] = sides.map(side) else {
        return;
    };
    let (place, value) = match (left, right) {
        (Ok(place), Err(value)) | (Err(value), Ok(place)) => (place, value),
        (Ok(_), Ok(_)) => return,
        (Err(_), Err(_)) => {
            out.add(
                "clippy::swap_with_temporary",
                "swapping temporary values has no effect",
                body.span(n),
            );
            return;
        }
    };
    let hit = out.add(
        "clippy::swap_with_temporary",
        "swapping with a temporary value is inefficient",
        body.span(n),
    );
    let mut around = body.around(n);
    if around
        .next()
        .is_some_and(|p| p.kind() == N::Statement && !word(p, "let"))
    {
        hit.replace(MACHINE, format!("{place} = {}", src(value)));
    }
}

/// The pinned `unnecessary_fallible_conversions` for a call of `try_into` or of a `path` to `try_from` or `try_into`.
pub(super) fn converted<'a>(body: &Body<'_, 'a>, n: Node<'a>, path: Option<Node<'a>>, out: &mut Output) {
    let selected = |name: &str| body.typed.selected(path.unwrap_or(n), &format!("convert::Try{name}"));
    let (title, short, types) = match (selected("From::try_from"), selected("Into::try_into")) {
        (Some(types), _) => ("From", "from", types),
        (_, Some(types)) => ("Into", "into", types),
        _ => return,
    };
    let [own, other] = &types[..] else { return };
    if own == other || body.typed.operates(own, &format!("convert::{title}"), other) != Some(true) {
        return;
    }
    let names = |path: Node<'_>| {
        let names = path.children().filter_map(|c| match c {
            Element::Token(Kind::Ident, range) => Some(range),
            _ => None,
        });
        names.collect::<Vec<_>>()
    };
    // Each name that changes. A path with more than two names has only a proposal.
    let (primary, parts) = match (path, Call::any(n)) {
        (Some(path), _) => {
            let mut all = child(path, N::Path).map(names).unwrap_or_default();
            all.extend(names(path));
            let parts = match &all[..] {
                [of, name] if slice(path, of.clone()).starts_with("Try") => {
                    vec![(of.clone(), title), (name.clone(), short)]
                }
                [.., of, _] if slice(path, of.clone()).starts_with("Try") => Vec::new(),
                all => all.last().map(|name| (name.clone(), short)).into_iter().collect(),
            };
            (path.range(), parts)
        }
        (None, Some(call)) => (call.member.clone(), vec![(call.member, short)]),
        _ => return,
    };
    let next = body.next(n).filter(|c| matches!(c.name, "unwrap" | "expect"));
    let end = next.as_ref().map_or(primary.end, |next| next.tail().end);
    let hit = out.add(
        "clippy::unnecessary_fallible_conversions",
        "use of a fallible conversion when an infallible one could be used",
        primary.start..end,
    );
    if next.is_some() && !parts.is_empty() {
        let mut parts: Vec<_> = parts.into_iter().map(|(r, name)| (r, name.to_owned())).collect();
        parts.push((body.span(n).end..end, String::new()));
        hit.parts(MACHINE, parts);
    } else {
        let whole = if path.is_some() {
            format!("{title}::{short}")
        } else {
            short.to_owned()
        };
        hit.edit(primary, UNSPECIFIED, whole);
    }
}

impl<'a> Body<'_, 'a> {
    // Whether a value of a type has no bytes.
    fn sizeless(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Tuple(parts) => parts.iter().all(|p| self.sizeless(p)),
            Ty::Array(item, length) => *length == Some(0) || self.sizeless(item),
            Ty::Local(..) => {
                let declared = self.typed.types().declaration(ty);
                declared.is_some_and(|(_, i)| word(i, "struct"))
                    && self.typed.types().fields(ty).iter().all(|f| self.sizeless(f))
            }
            _ => false,
        }
    }

    // Whether a type has no invalid value, so that a value without initial bytes is valid.
    fn uninitialized(&self, ty: &Ty) -> Option<bool> {
        let each = |parts: &[Ty]| eager::all(parts.iter().map(|p| self.uninitialized(p)));
        match ty {
            _ if self.sizeless(ty) => Some(true),
            Ty::Tuple(parts) => each(parts),
            Ty::Array(item, _) => self.uninitialized(item),
            Ty::Std("MaybeUninit", _) => Some(true),
            Ty::Std("ManuallyDrop" | "Cell", parts) => each(parts),
            Ty::Std(..) | Ty::Ref(..) | Ty::Param(_) => Some(false),
            Ty::Local(..) => {
                let (_, item) = self.typed.types().declaration(ty)?;
                if word(item, "enum") {
                    return Some(false);
                }
                word(item, "struct").then(|| each(&self.typed.types().fields(ty)))?
            }
            _ => None,
        }
    }

    // Whether a type implements `io::Seek`.
    fn seeks(&self, n: Node<'a>) -> bool {
        self.typed
            .ty(n)
            .is_some_and(|ty| self.typed.holds(&ty, "io::Seek") == Some(true))
    }
}

/// The pinned `useless_nonzero_new_unchecked`.
pub(super) fn nonzero<'a>(body: &Body<'_, 'a>, n: Node<'a>, path: Node<'a>, value: Node<'a>, out: &mut Output) {
    let Some((owner, _)) = src(path).rsplit_once("::") else {
        return;
    };
    if body.minor < 83 || !body.compiled(n) {
        return;
    }
    // An `unsafe` block with only this call goes too.
    let mut around = body.around(n);
    let alone = match (around.next(), around.next(), around.next()) {
        (Some(s), Some(b), Some(e)) => {
            (s.kind() == N::Statement && !src(s).ends_with(';') && one(b).is_some() && word(e, "unsafe")).then_some(e)
        }
        _ => None,
    };
    out.add(
        "clippy::useless_nonzero_new_unchecked",
        format!("`{owner}::new()` and `Option::unwrap()` can be safely used in a `const` context"),
        alone.map_or_else(|| body.span(n), |e| e.range()),
    )
    .replace(MACHINE, format!("{owner}::new({}).unwrap()", src(value)));
}

/// The pinned `zst_offset`, `ptr_offset_with_cast` and `ptr_offset_by_literal`.
pub(super) fn offset<'a>(body: &Body<'_, 'a>, call: &Call<'a>, by: Node<'a>, out: &mut Output) {
    let Some(ty) = body.typed.ty(call.receiver) else { return };
    let whole = body.span(call.node);
    if let Ty::Std("*const" | "*mut" | "NonNull", args) = &ty
        && args.first().is_some_and(|target| body.sizeless(target))
    {
        out.add(
            "clippy::zst_offset",
            "offset calculation on zero-sized value",
            whole.clone(),
        );
    }
    let raw = matches!(ty.peeled(), Ty::Std("*const" | "*mut", _));
    let Some(wrapping) = call.name.strip_suffix("offset").filter(|_| raw && body.minor >= 26) else {
        return;
    };
    let name = |method| (call.member.clone(), format!("{wrapping}{method}"));
    if let Some([value, operator, _]) = binary(unwrapped(by)) {
        if src(operator) == "as" && body.standard(value) == Some("usize") {
            out.add(
                "clippy::ptr_offset_with_cast",
                format!("use of `{}` with a `usize` cast to an `isize`", call.name),
                whole,
            )
            .parts(
                MACHINE,
                vec![name("add"), (value.range().end..by.range().end, String::new())],
            );
        }
        return;
    }
    let (negative, literal) = match prefix(unwrapped(by)) {
        Some(("-", value)) => (true, unwrapped(value)),
        _ => (false, unwrapped(by)),
    };
    let Some(number) = body.number(literal) else { return };
    if number == 0 {
        out.add(
            "clippy::ptr_offset_by_literal",
            format!("use of `{}` with zero", call.name),
            whole.clone(),
        )
        .edit(call.receiver.range().end..whole.end, MACHINE, "");
        return;
    }
    let text = src(literal).trim_end_matches("isize").trim_end_matches('_');
    out.add(
        "clippy::ptr_offset_by_literal",
        format!("use of `{}` with a literal", call.name),
        whole,
    )
    .parts(
        MACHINE,
        vec![
            name(if negative { "sub" } else { "add" }),
            (by.range(), text.to_owned()),
        ],
    );
}

/// The pinned `unit_hash`.
pub(super) fn hashed<'a>(body: &Body<'_, 'a>, call: &Call<'a>, state: Node<'a>, out: &mut Output) {
    if body.typed.ty(call.receiver) == Some(Ty::Tuple(Vec::new())) {
        out.add(
            "clippy::unit_hash",
            "this call to `hash` on the unit type will do nothing",
            body.span(call.node),
        )
        .replace(REVIEW, format!("0_u8.hash({})", src(state)));
    }
}

/// The pinned `uninit_assumed_init`: `MaybeUninit::uninit().assume_init()`.
pub(super) fn assumed<'a>(body: &Body<'_, 'a>, call: &Call<'a>, out: &mut Output) {
    let uninit = unwrapped(call.receiver);
    let path = first(uninit).filter(|p| p.kind() == N::Path && src(uninit).ends_with("()"));
    if path.is_some_and(|p| leaf(p) == Some("uninit"))
        && let Some(Ty::Std("MaybeUninit", args)) = body.typed.ty(uninit)
        && let Some(ty) = args
            .into_iter()
            .next()
            .filter(certain)
            .or_else(|| body.value(call.node))
        && body.uninitialized(&ty) == Some(false)
    {
        out.add(
            "clippy::uninit_assumed_init",
            "this call for this type may be undefined behavior",
            body.span(call.node),
        );
    }
}

/// The pinned `mut_mutex_lock`: a lock through `&mut`, which no other owner can hold.
pub(super) fn locked<'a>(body: &Body<'_, 'a>, call: &Call<'a>, out: &mut Output) {
    let ty = body.typed.ty(call.receiver);
    let mut at = ty.as_ref().filter(|ty| ty.is_ref());
    // Each step enters a part of the type.
    while let Some(Ty::Ref(true, inner)) = at {
        at = Some(inner);
    }
    if matches!(at, Some(Ty::Std("Mutex", _))) {
        out.add(
            "clippy::mut_mutex_lock",
            "calling `&mut Mutex::lock` unnecessarily locks an exclusive (mutable) reference",
            call.member.clone(),
        )
        .replace(REVIEW, "get_mut");
    }
}

/// The pinned `waker_clone_wake`.
pub(super) fn woken<'a>(body: &Body<'_, 'a>, call: &Call<'a>, clone: &Call<'a>, out: &mut Output) {
    if body.standard(call.receiver) == Some("Waker") {
        out.add(
            "clippy::waker_clone_wake",
            "cloning a `Waker` only to wake it",
            body.span(call.node),
        )
        .replace(MACHINE, format!("{}.wake_by_ref()", src(clone.receiver)));
    }
}

/// The pinned `seek_from_current` and `seek_to_start_instead_of_rewind`.
pub(super) fn sought<'a>(body: &Body<'_, 'a>, call: &Call<'a>, to: Node<'a>, out: &mut Output) {
    let to = unwrapped(to);
    let (Some(path), true) = (first(to), arg(to).is_some_and(|n| src(unwrapped(n)) == "0")) else {
        return;
    };
    if body.foreign(path, "io::SeekFrom::Current") && body.minor >= 51 && body.seeks(call.receiver) {
        out.add(
            "clippy::seek_from_current",
            "using `SeekFrom::Current` to start from current position",
            body.span(call.node),
        )
        .replace(MACHINE, format!("{}.stream_position()", src(call.receiver)));
    }
    let unused = || {
        let mut around = body.around(call.node);
        around
            .next()
            .is_some_and(|p| p.kind() == N::Statement && src(p).ends_with(';') && !word(p, "let"))
    };
    if body.foreign(path, "io::SeekFrom::Start") && body.minor >= 55 && unused() && body.seeks(call.receiver) {
        out.add(
            "clippy::seek_to_start_instead_of_rewind",
            "used `seek` to go to the start of the stream",
            body.tail(call),
        )
        .replace(MACHINE, "rewind()");
    }
}

/// The pinned `io_other_error`: `io::Error::new(ErrorKind::Other, error)`.
pub(super) fn failed<'a>(
    body: &Body<'_, 'a>,
    n: Node<'a>,
    path: Node<'a>,
    [kind, error]: [Node<'a>; 2],
    out: &mut Output,
) {
    if body.minor >= 74
        && body.foreign(path, "io::Error::new")
        && body.foreign(body.initial(kind), "io::ErrorKind::Other")
        && let Some(name) = path.range().end.checked_sub(3)
    {
        out.add(
            "clippy::io_other_error",
            "this can be `std::io::Error::other(_)`",
            body.span(n),
        )
        .parts(
            MACHINE,
            vec![
                (name..path.range().end, "other".into()),
                (kind.range().start..error.range().start, String::new()),
            ],
        );
    }
}
