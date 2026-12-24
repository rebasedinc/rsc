//! The rules on numbers, raw pointers, conversions and locks.

use super::*;
use references::prefix;
use std::cmp::Ordering;

/// The pinned `unnecessary_min_or_max`: `min` or `max` with a limit of the type, or on two known numbers.
pub(super) fn limited<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, other: Node<'a>, out: &mut Output) {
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
pub(super) fn saturating<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, checked: &Call<'a>, out: &mut Output) {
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
        Some(n) if !matches!(n.kind(), N::Literal | N::Path | N::Prefix) || body.typed.constant(n) => return,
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

/// A side of `mem::swap`: the text of a place, or a temporary value.
enum Side<'a> {
    Place(String),
    Temporary(Node<'a>),
}

/// The pinned `swap_with_temporary`.
pub(super) fn swapped<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, [a, b]: [Node<'a>; 2], out: &mut Output) {
    let mutable = |n| prefix(unwrapped(n)).filter(|(sign, _)| *sign == "&mut").map(|(_, v)| v);
    // The first argument gives the type of both values. The second one can be an owner of such a value.
    let ty = match mutable(a) {
        Some(value) => body.typed.ty(value),
        None => match body.typed.ty(a) {
            Some(Ty::Ref(true, inner)) => Some(*inner),
            _ => None,
        },
    };
    let side = |n: Node<'a>, wanted: Option<&Ty>| {
        let Some(value) = mutable(n) else {
            return called(unwrapped(n))
                .is_none()
                .then(|| Side::Place(format!("*{}", src(n))));
        };
        let at = unwrapped(value);
        let written = called(at).is_none_or(|m| matches!(m, "vec" | "format"));
        let place = match at.kind() {
            N::Path => true,
            N::Prefix => src(at).starts_with('*'),
            N::Postfix => !src(at).ends_with(')') && !src(at).ends_with('?') && !src(at).ends_with(".await"),
            _ => false,
        };
        let Some(wanted) = wanted.filter(|_| written && !place) else {
            return written.then(|| {
                if place {
                    Side::Place(src(value).into())
                } else {
                    Side::Temporary(at)
                }
            });
        };
        if at.kind() == N::Literal {
            return Some(Side::Temporary(at));
        }
        let mut own = body.typed.ty(at)?;
        let alike = |own: &Ty| match (own, wanted) {
            (Ty::Std(a, _), Ty::Std(b, _)) => a == b,
            _ => own == wanted,
        };
        let mut stars = String::new();
        // Each step enters a part of the type.
        while !alike(&own) {
            own = body.typed.deref(&own);
            if own == Ty::Unknown || stars.len() > 8 {
                return None;
            }
            stars.push('*');
        }
        Some(if stars.is_empty() {
            Side::Temporary(at)
        } else {
            Side::Place(format!("{stars}{}", src(value)))
        })
    };
    let Some(left) = side(a, None) else { return };
    let right = match (mutable(b), &ty) {
        (Some(value), None) if !place(unwrapped(value)) => None,
        _ => side(b, ty.as_ref()),
    };
    let (place, value) = match (left, right) {
        (Side::Temporary(_), Some(Side::Temporary(_))) => {
            out.add(
                "clippy::swap_with_temporary",
                "swapping temporary values has no effect",
                body.span(n),
            );
            return;
        }
        (Side::Place(place), Some(Side::Temporary(value))) | (Side::Temporary(value), Some(Side::Place(place))) => {
            (place, value)
        }
        _ => return,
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

/// The pinned `unnecessary_fallible_conversions` for the method `try_into`.
pub(super) fn converted<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let Some(from) = body.typed.ty(call.receiver) else {
        return;
    };
    if body.typed.method(&from, "try_into").is_none() {
        let names = [(call.member.clone(), "into")];
        conversion(
            body,
            call.node,
            [Some(from), body.converted(call.node)],
            (call.member.clone(), "into", &names),
            out,
        );
    }
}

/// The pinned `unnecessary_fallible_conversions` for a path to `try_from` or `try_into`.
pub(super) fn convert<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, path: Node<'a>, value: Node<'a>, out: &mut Output) {
    let Some(name) = path
        .children()
        .filter_map(|c| match c {
            Element::Token(Kind::Ident, r) => Some(r),
            _ => None,
        })
        .last()
    else {
        return;
    };
    let from = src(path).ends_with("try_from");
    let (whole, short, upper) = if from {
        ("From::from", "from", "From")
    } else {
        ("Into::into", "into", "Into")
    };
    let stated = |n: Option<Node<'a>>| body.typed.ty(n?);
    let (own, other, names) = match (child(path, N::Type), child(path, N::Path)) {
        // `<T as TryFrom<U>>::try_from`
        (Some(own), Some(of)) => {
            let Some(title) = ident(of).filter(|_| src(of).starts_with("Try")) else {
                return;
            };
            let other = stated(child(of, N::Generics).and_then(|g| child(g, N::Type)));
            (stated(Some(own)), other, vec![(title, upper), (name, short)])
        }
        (None, None) if body.typed.function(path).is_none() => {
            (Some(body.typed.qualifier(path)), None, vec![(name, short)])
        }
        _ => return,
    };
    let types = if from {
        [other.or_else(|| body.typed.ty(value)), own]
    } else {
        [own, other.or_else(|| body.converted(n))]
    };
    conversion(body, n, types, (path.range(), whole, &names), out);
}

fn conversion<'a>(
    body: &Body<'_, '_, 'a>,
    n: Node<'a>,
    types: [Option<Ty>; 2],
    (primary, whole, names): (Span, &str, &[(Span, &str)]),
    out: &mut Output,
) {
    let [Some(from), Some(to)] = types else { return };
    if !body.typed.types().converts(&from, &to) {
        return;
    }
    let mut span = primary.clone();
    let next = body.next(n).filter(|c| matches!(c.name, "unwrap" | "expect"));
    if let Some(next) = &next {
        span.end = next.tail().end;
    }
    let hit = out.add(
        "clippy::unnecessary_fallible_conversions",
        "use of a fallible conversion when an infallible one could be used",
        span,
    );
    if let Some(next) = next {
        let mut parts: Vec<_> = names.iter().map(|(r, name)| (r.clone(), (*name).to_owned())).collect();
        parts.push((body.span(n).end..next.tail().end, String::new()));
        hit.parts(MACHINE, parts);
    } else {
        hit.edit(primary, UNSPECIFIED, whole);
    }
}

impl<'a> Body<'_, '_, 'a> {
    // The type in the `Result` of a conversion, from the method or the operator that takes the value out of it, or from
    // its place.
    fn converted(&self, n: Node<'a>) -> Option<Ty> {
        let unwraps = |c: &Call<'a>| matches!(c.name, "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else");
        let taken = self.next(n).filter(unwraps).map(|c| c.node);
        let question = || {
            self.around(n)
                .next()
                .filter(|p| p.kind() == N::Postfix && src(*p).ends_with('?'))
        };
        if let Some(value) = taken.or_else(question) {
            return self.value(value);
        }
        match self.value(n)? {
            Ty::Std("Result", args) => args.into_iter().next(),
            _ => None,
        }
    }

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
        match self.typed.ty(n).as_ref().map(Ty::peeled) {
            Some(Ty::Std("File", _)) => true,
            Some(Ty::Std("BufReader", parts)) => matches!(parts[..], [Ty::Std("File", _)]),
            Some(ty @ Ty::Local(..)) => self.typed.types().implements(ty, "io::Seek"),
            _ => self.typed.traits(n).iter().any(|t| t == "std::io::Seek"),
        }
    }
}

/// The pinned `useless_nonzero_new_unchecked`.
pub(super) fn nonzero<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, path: Node<'a>, value: Node<'a>, out: &mut Output) {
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
pub(super) fn offset<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, by: Node<'a>, out: &mut Output) {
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
pub(super) fn hashed<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, state: Node<'a>, out: &mut Output) {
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
pub(super) fn assumed<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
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
pub(super) fn locked<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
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
pub(super) fn woken<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, clone: &Call<'a>, out: &mut Output) {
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
pub(super) fn sought<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, to: Node<'a>, out: &mut Output) {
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
    body: &Body<'_, '_, 'a>,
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
