//! The pinned casts between numbers and between raw pointers.

use super::*;
use rsc_analysis::Ty;

pub(super) const ROWS: &[Row] = &[
    Row("cast_possible_truncation", Check::Body(&[Form::Argument], captured)),
    Row("as_conversions", Check::Node(&[Form::Binary], conversion)),
    Row(
        "cast_abs_to_unsigned cast_lossless cast_possible_truncation cast_possible_wrap cast_precision_loss cast_sign_loss \
         fn_to_numeric_cast fn_to_numeric_cast_any fn_to_numeric_cast_with_truncation",
        Check::Body(&[Form::Binary], cast),
    ),
    Row(
        "borrow_as_ptr cast_ptr_alignment cast_slice_different_sizes cast_slice_from_raw_parts ptr_as_ptr ptr_cast_constness ref_as_ptr",
        Check::Body(&[Form::Binary], pointers),
    ),
    Row(
        "cast_ptr_alignment ptr_cast_constness",
        Check::Body(&[Form::Method], pointer_method),
    ),
    Row("borrow_as_ptr", Check::Body(&[Form::Prefix], implicit)),
    Row("cast_slice_from_raw_parts", Check::Body(&[Form::Call], implicit_slice)),
];

// This restriction covers the cast itself, even when inference supplies the destination.
fn conversion<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if op(n, "as").is_some() && cx.active(n) {
        out.add(
            "clippy::as_conversions",
            "using a potentially dangerous silent `as` conversion",
            cx.span(n),
        );
    }
}

const BORROW: &str = "clippy::borrow_as_ptr";
const ALIGNMENT: &str = "clippy::cast_ptr_alignment";
const CONSTNESS: &str = "clippy::ptr_cast_constness";

// A null constructor needs a new type argument. A following method call can lose the inferred type.
fn null_path<'a>(body: &Body<'a>, value: Node<'a>, mutable: bool) -> Option<&'a str> {
    let call = unwrapped(value);
    let path = one(call).filter(|_| call.kind() == N::Postfix && src(call).ends_with(')'))?;
    let name = if mutable { "ptr::null_mut" } else { "ptr::null" };
    body.foreign(path, name).then(|| src(path))
}

fn opposite_null(body: &Body<'_>, path: &str, mutable: bool) -> Option<String> {
    let (_, args) = path.split_once("::<")?;
    let name = if mutable { "null" } else { "null_mut" };
    Some(format!("{}::ptr::{name}::<{args}()", body.krate.facts.library()?))
}

fn pointer_method<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let mutable = match method_name(n) {
        Some("cast") => {
            if let Some(args) = first(n).and_then(|p| child(p, N::Generics))
                && let Some(target) = nodes(args, N::Type).next()
                && src(target) != "_"
                && child(target, N::Path).is_none_or(|p| body.gated(p) == Some(false))
                && let Some(value) = n.method_receiver()
                && let (Some(from), Some(to)) = (body.typed.ty(value), body.typed.ty(n))
            {
                alignment(body, n, &from, &to, out);
            }
            return;
        }
        Some("cast_const") => true,
        Some("cast_mut") => false,
        _ => return,
    };
    if arg(n).is_none()
        && let Some(value) = n.method_receiver()
        && let Some(path) = null_path(body, value, mutable)
        && let Some(edit) = opposite_null(body, path, mutable)
    {
        out.add(CONSTNESS, "changing constness of a null pointer", body.span(n))
            .replace(MACHINE, edit);
    }
}

// The size of a struct can be a lower bound. Use only exact primitive layouts.
fn primitive(ty: &Ty) -> Option<&'static str> {
    let Ty::Std(name, _) = ty else { return None };
    (integer_type(name) || matches!(*name, "bool" | "char" | "f32" | "f64")).then_some(*name)
}

// Arrays and slices keep the alignment of their elements.
fn alignment<'a>(body: &Body<'a>, n: Node<'a>, from: &Ty, to: &Ty, out: &mut Output) {
    let Some(width) = body.krate.facts.pointer() else {
        return;
    };
    let align = |ty: &Ty| {
        let Ty::Std("*const" | "*mut", args) = ty else {
            return None;
        };
        let mut target = args.first()?;
        if let Ty::Slice(element) = target {
            target = element;
        }
        while let Ty::Array(element, Some(count)) = target {
            if *count == 0 {
                return None;
            }
            target = element;
        }
        if matches!(target, Ty::Std("*mut" | "*const", _)) {
            return Some(width);
        }
        primitive(target)?;
        let size = body.krate.types.size(target, width);
        (size.bytes == size.align).then_some(size.align)
    };
    if !body.on(ALIGNMENT, n.range().start) {
        return;
    }
    let (Some(a), Some(b)) = (align(from), align(to)) else {
        return;
    };
    if a >= b {
        return;
    }
    // Skip the receiver or first argument of an operation that accepts unaligned pointers.
    let same = |v| unwrapped(v).range() == n.range();
    for p in body.around(n).take(2).filter(|p| p.kind() == N::Postfix) {
        let unaligned = |f| {
            [
                "ptr::read_unaligned",
                "ptr::write_unaligned",
                "intrinsics::unaligned_volatile_load",
                "intrinsics::unaligned_volatile_store",
            ]
            .iter()
            .any(|name| body.foreign(f, name))
        };
        if matches!(method_name(p), Some("read_unaligned" | "write_unaligned")) && p.method_receiver().is_some_and(same)
            || arg(p).is_some_and(same) && first(p).is_some_and(unaligned)
        {
            return;
        }
    }
    if let (Some(from), Some(to)) = (body.typed.display_paths(from), body.typed.display_paths(to)) {
        out.add(
            ALIGNMENT,
            format!("casting from `{from}` to a more-strictly-aligned pointer (`{to}`) ({a} < {b} bytes)"),
            body.span(n),
        );
    }
}

// Only an addressable place can become a raw borrow. A call or a literal can need lifetime extension.
fn borrowed<'a>(body: &Body<'a>, value: Node<'a>) -> Option<(bool, Node<'a>)> {
    let value = unwrapped(value);
    let mut parts = value.child_nodes();
    let op = parts.next()?;
    if value.kind() != N::Prefix || !word(op, "&") || word(op, "raw") {
        return None;
    }
    let operand = parts.next()?;
    references::addressable(body, operand)?.then_some((word(op, "mut"), operand))
}

fn implicit<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    if body.minor >= 82
        && src(n).starts_with('&')
        && let Some(Ty::Std(pointer @ ("*const" | "*mut"), args)) = body.typed.placed(n)
        && let Some(Ty::Ref(_, own)) = body.typed.ty(n)
        && args.first() == Some(&own)
        && !body.around(n).next().is_some_and(|p| op(p, "as").is_some())
        && let Some((_, place)) = borrowed(body, n)
    {
        let span = body.span(n);
        let prefix = n.range().start..place.range().start;
        let edit = if pointer == "*mut" { "&raw mut " } else { "&raw const " };
        out.add(BORROW, "implicit borrow as raw pointer", span)
            .edit(prefix, MACHINE, edit);
    }
}

// Both rules keep a written pointee. An inferred target needs no type argument.
fn arguments(target: Node<'_>) -> Option<String> {
    match child(target, N::Type) {
        Some(t) if src(t) != "_" => Some(format!("::<{}>", src(t))),
        Some(_) => Some(String::new()),
        None if src(target) == "_" => Some(String::new()),
        None => None,
    }
}

fn reference<'a>(body: &Body<'a>, n: Node<'a>, value: Node<'a>, target: Node<'a>, to: &str, out: &mut Output) {
    let Some(lib) = body.krate.facts.library() else { return };
    let mut span = body.span(n);
    if let Some((mutable, place)) = borrowed(body, value) {
        if body.minor >= 51 && body.on(BORROW, span.start) && child(target, N::Type).is_some_and(|t| !word(t, "dyn")) {
            let edit = if body.minor >= 82 {
                // Keep the parentheses that let the result receive a method call.
                if span != n.range() {
                    span = span.start + 1..span.end - 1;
                }
                let kind = if mutable { "mut" } else { "const" };
                format!("&raw {kind} {}", src(place))
            } else {
                let name = if mutable { "addr_of_mut" } else { "addr_of" };
                format!("{lib}::ptr::{name}!({})", src(place))
            };
            out.add(BORROW, "borrow as raw pointer", span).replace(MACHINE, edit);
            return;
        }
    } else if unwrapped(value).kind() == N::Prefix
        && (body.compiled(n) || body.around(n).next().is_some_and(|p| word(p, "let")))
    {
        return;
    }
    if let Some(args) = arguments(target) {
        let name = if to == "*mut" { "from_mut" } else { "from_ref" };
        out.add("clippy::ref_as_ptr", "reference as raw pointer", span)
            .replace(MACHINE, format!("{lib}::ptr::{name}{args}({})", src(value)));
    }
}

fn raw_slice(ty: &Ty) -> Option<(&'static str, &Ty)> {
    let Ty::Std(kind @ ("*const" | "*mut"), args) = ty else {
        return None;
    };
    let [Ty::Slice(element)] = args.as_slice() else {
        return None;
    };
    Some((*kind, element))
}

fn implicit_slice<'a>(body: &Body<'a>, call: Node<'a>, out: &mut Output) {
    if call.child_nodes().count() == 3
        && let Some(target) = body.typed.placed(call)
        && raw_slice(&target).is_some()
        && !body
            .around(call)
            .next()
            .is_some_and(|parent| op(parent, "as").is_some())
    {
        slice_parts(body, call, call, &target, out);
    }
}

fn slice_parts<'a>(body: &Body<'a>, n: Node<'a>, value: Node<'a>, target: &Ty, out: &mut Output) {
    let value = unwrapped(value);
    let block = child(value, N::Block).filter(|_| value.kind() == N::Expression && word(value, "unsafe"));
    let call = unblocked(block.unwrap_or(value));
    if form(call) != Form::Call {
        return;
    }
    let mut nodes = call.child_nodes();
    let (Some(path), Some(ptr), Some(len), None) = (nodes.next(), nodes.next(), nodes.next(), nodes.next()) else {
        return;
    };
    let (name, kind) = if body.foreign(path, "slice::from_raw_parts") {
        ("from_raw_parts", "*const")
    } else if body.foreign(path, "slice::from_raw_parts_mut") {
        ("from_raw_parts_mut", "*mut")
    } else {
        return;
    };
    let Some(ty) = body.typed.display_paths(target) else {
        return;
    };
    let msg = if n.range() == call.range() {
        format!("implicitly casting the result of `{name}` to `{ty}`")
    } else {
        format!("casting the result of `{name}` to {ty}")
    };
    let hit = out.add("clippy::cast_slice_from_raw_parts", msg, body.span(n));
    // Dropping an unsafe block can leave an unsafe argument outside its context.
    let safe = |arg: Node<'a>| {
        matches!(arg.single_token(), Some(Kind::Literal(_))) || identifier(arg) && body.declaration(arg).is_some()
    };
    if block.is_some() && !(safe(ptr) && safe(len))
        || child(path, N::Generics).is_some()
        || raw_slice(target).is_none_or(|(to, _)| to != kind)
    {
        return;
    }
    if let Some(lib) = body.krate.facts.library() {
        hit.replace(MACHINE, format!("{lib}::ptr::slice_{name}({}, {})", src(ptr), src(len)));
    }
}

// The driver compares the endpoints of a cast chain, including the final value of each block.
fn slice_sizes<'a>(body: &Body<'a>, n: Node<'a>, value: Node<'a>, target: &Ty, out: &mut Output) {
    let Some((kind, to)) = raw_slice(target) else { return };
    let mut parents = body.around(n).peekable();
    if parents.peek().is_some_and(|p| op(*p, "as").is_some()) {
        return;
    }
    let mut start = value;
    let mut preserves_statements = true;
    // Each step enters a child. Removing a block with other statements would discard their effects.
    loop {
        let mut cast = unwrapped(start);
        let mut simple = true;
        while cast.kind() == N::Block
            && let Some(last) = result(cast)
        {
            simple &= one(cast).is_some();
            cast = unwrapped(last);
        }
        let Some((inner, _)) = op(cast, "as") else { break };
        if body.typed.ty(inner).as_ref().and_then(raw_slice).is_none() {
            break;
        }
        preserves_statements &= simple;
        start = inner;
    }
    let Some(source) = body.typed.ty(start) else { return };
    let Some((_, from)) = raw_slice(&source) else { return };
    let size = |ty: &Ty| {
        let name = primitive(ty)?;
        let bytes = body.krate.types.size(ty, body.krate.facts.pointer()?).bytes;
        (bytes != 0).then_some((name, bytes))
    };
    if let (Some((a, left)), Some((b, right))) = (size(from), size(to))
        && left != right
    {
        let mut site = n;
        // A tail cast belongs to its block. The driver reports each enclosing block unless it feeds a cast.
        loop {
            let parent = parents.next();
            if parent.is_some_and(|p| op(p, "as").is_some()) {
                break;
            }
            let block = parent
                .filter(|p| p.kind() == N::Statement)
                .and_then(|_| parents.next())
                .filter(|b| b.kind() == N::Block && result(*b).is_some_and(|v| unwrapped(v).range() == site.range()));
            if block.is_none() || site.kind() == N::Block {
                let msg = format!(
                    "casting between raw pointers to `[{a}]` (element size {left}) and `[{b}]` (element size {right}) does not adjust the count"
                );
                let hit = out.add("clippy::cast_slice_different_sizes", msg, body.span(site));
                if preserves_statements {
                    let suffix = if kind == "*mut" { "_mut" } else { "" };
                    hit.replace(
                        PLACEHOLDERS,
                        format!(
                            "core::ptr::slice_from_raw_parts{suffix}({} as {kind} {b}, ..)",
                            src(start)
                        ),
                    );
                }
            }
            let Some(next) = block else { break };
            preserves_statements &= one(next).is_some();
            site = next;
        }
    }
}

fn pointers<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some((value, target)) = op(n, "as") else { return };
    let typed = body.typed;
    let to_ty = typed.ty(n);
    let Some(to_ty @ Ty::Std(to @ ("*const" | "*mut"), targets)) = &to_ty else {
        return;
    };
    if matches!(targets.as_slice(), [Ty::Slice(_)]) {
        slice_parts(body, n, value, to_ty, out);
        slice_sizes(body, n, value, to_ty, out);
    }
    let from_ty = typed.ty(value);
    if matches!(from_ty, Some(Ty::Ref(..))) {
        return reference(body, n, value, target, to, out);
    }
    let Some(from_ty @ Ty::Std(from @ ("*const" | "*mut"), sources)) = &from_ty else {
        return;
    };
    alignment(body, n, from_ty, to_ty, out);
    let ([source], [pointee]) = (&sources[..], &targets[..]) else {
        return;
    };
    let mutable = *from == "*mut";
    if from == to {
        if typed.holds(pointee, "marker::Sized") != Some(true) {
            return;
        }
        let Some(args) = arguments(target) else { return };
        let edit = if let Some(path) = null_path(body, value, mutable) {
            format!("{}{args}()", path.split("::<").next().unwrap_or(path))
        } else {
            format!("{}.cast{args}()", text::receiver(value))
        };
        out.add(
            "clippy::ptr_as_ptr",
            "`as` casting between raw pointers without changing their constness",
            body.span(n),
        )
        .replace(MACHINE, edit);
    } else if source == pointee && typed.borrows(pointee) == Some(false) {
        if let Some(path) = null_path(body, value, mutable)
            && let Some(edit) = opposite_null(body, path, mutable)
        {
            let (a, b) = if mutable {
                ("mutable", "const")
            } else {
                ("const", "mutable")
            };
            out.add(
                CONSTNESS,
                format!("`as` casting to make a {a} null pointer into a {b} null pointer"),
                body.span(n),
            )
            .replace(MACHINE, edit);
            return;
        }
        // Resolve the inner placeholder first. A method on `*const _` cannot infer the pointee.
        let receiver = if let Some((v, t)) = op(unwrapped(value), "as")
            && child(t, N::Type).is_some_and(|p| src(p) == "_")
        {
            let Some(ty) = platform::annotation(body, n, from_ty) else {
                return;
            };
            format!("({} as {ty})", src(v)).into()
        } else {
            text::receiver(value)
        };
        let method = if mutable { "cast_const" } else { "cast_mut" };
        out.add(
            CONSTNESS,
            "`as` casting between raw pointers while changing only its constness",
            body.span(n),
        )
        .since(65)
        .replace(MACHINE, format!("{receiver}.{method}()"));
    }
}

/// The most operations that decide the bits of one value.
const STEPS: u32 = 64;

/// A type of numbers, or `bool` with 1 bit.
struct Number {
    name: &'static str,
    /// The target gives the size of `isize` and `usize`.
    bits: u32,
    signed: bool,
    float: bool,
    pointer: bool,
}

impl Number {
    fn of(body: &Body<'_>, ty: Ty) -> Option<Self> {
        let Ty::Std(name, _) = ty else { return None };
        let bits = match name {
            "bool" => 1,
            "f32" => 32,
            "f64" => 64,
            _ => {
                let (least, greatest) = body.typed.limits(&ty)?;
                u128::BITS - greatest.leading_zeros() + u32::from(least < 0)
            }
        };
        Some(Self {
            name,
            bits,
            signed: name.starts_with('i'),
            float: name.starts_with('f'),
            pointer: name.ends_with("size"),
        })
    }
}

// An integer can hold the address of a thin pointer. A wide pointer also carries metadata.
fn casts_to_integer(body: &Body<'_>, ty: &Ty) -> bool {
    match ty {
        Ty::Std("*const" | "*mut", args) => args
            .first()
            .is_some_and(|t| body.typed.holds(t, "marker::Sized") == Some(true)),
        _ => primitive(ty).is_some(),
    }
}

// An address can come from an item or a pointer. Check the call separately from the warning.
fn address<'a>(body: &Body<'a>, n: Node<'a>, value: Node<'a>, name: &'static str, out: &mut Output) {
    if !integer_type(name) {
        return;
    }
    let Some(sig) = body.typed.function_signature(unwrapped(value)) else {
        return;
    };
    let msg = format!("casting function pointer `{}` to `{name}`", src(value));
    let to = Ty::Std(name, Vec::new());
    let any = "clippy::fn_to_numeric_cast_any";
    if body.on(any, n.range().start) {
        let hit = out.add(any, msg.clone(), body.span(n));
        if sig.safe_call
            && sig.inputs.is_empty()
            && casts_to_integer(body, &sig.output)
            && let Some(target) = platform::annotation(body, n, &to)
        {
            // Parenthesize a field to call its value rather than a method with its name.
            let text = src(value);
            let callee = if form(value) == Form::Member {
                format!("({text})").into()
            } else {
                text::receiver(value)
            };
            hit.replace(REVIEW, format!("{callee}() as {target}"));
        }
    }
    if name != "usize"
        && let Some(width) = body.krate.facts.pointer()
        && let Some(to) = Number::of(body, to)
    {
        let hit = if u64::from(to.bits) < width * 8 {
            out.add(
                "clippy::fn_to_numeric_cast_with_truncation",
                format!("{msg}, which truncates the value"),
                body.span(n),
            )
        } else {
            out.add("clippy::fn_to_numeric_cast", msg, body.span(n))
        };
        // A later use or a sibling array element can constrain a cast without an expected type here.
        if let Some(stmt) = body.around(n).next()
            && let Some((pattern, _)) = binding(stmt)
            && child(stmt, N::Type).is_none()
            && body.ignores(pattern)
            && let Some(target) = platform::annotation(body, n, &Ty::Std("usize", Vec::new()))
        {
            hit.replace(REVIEW, format!("{} as {target}", src(value)));
        }
    }
}

fn truncation<'a>(body: &Body<'a>, value: Node<'a>, from: &Number, to: &Number) -> Option<String> {
    let bits = || {
        let mut steps = STEPS;
        let bits = width(body, from, value, &mut steps);
        // Without the fact that decides, no bits give no finding.
        if steps == 0 { 0 } else { bits }
    };
    let truncated = match (from.pointer, to.pointer) {
        _ if from.float => (!to.float || from.bits > to.bits).then_some(""),
        _ if from.name == "bool" || to.float => None,
        (true, false) if to.bits == 32 => Some(" on targets with 64-bit wide pointers"),
        (true, false) => (to.bits < 32).then_some(""),
        (false, true) => (bits() == 64).then_some(" on targets with 32-bit wide pointers"),
        _ => (to.bits < bits()).then_some(""),
    };
    truncated.map(|suffix| {
        format!(
            "casting `{}` to `{}` may truncate the value{suffix}",
            from.name, to.name
        )
    })
}

// A local template can cast a captured expression. The caller supplies the value and the lint level.
// The template cannot use a local name from the caller in a replacement.
fn captured<'a>(body: &Body<'a>, argument: Node<'a>, out: &mut Output) {
    let rule = "clippy::cast_possible_truncation";
    let mut around = body.krate.types.around(body.file, &argument.range());
    let Some((_, inner)) = around.next() else { return };
    if let Some((file, cast)) = around.find(|(_, n)| bare(*n).range() == n.range())
        && let Some((operand, target)) = op(cast, "as")
        && unwrapped(operand).range() == unwrapped(inner).range()
        && let Some((span, ty)) = body.typed.template(file, cast)
        && let Some(to) = Number::of(body, ty)
        && src(target) == to.name
        && let Some(value) = one(argument)
        && let Some(from) = body.typed.ty(value).and_then(|ty| Number::of(body, ty))
        && let Some(message) = truncation(body, value, &from, &to)
    {
        out.add(rule, message, span).level_at = argument.range().start;
    }
}

fn cast<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some([value, _, target]) = binary(n).filter(|[_, o, _]| src(*o) == "as") else {
        return;
    };
    let Some(to @ Ty::Std(name, _)) = body.typed.ty(n) else {
        return;
    };
    if !integer_type(name) && !matches!(name, "f32" | "f64") {
        return;
    }
    let gated = child(target, N::Path).is_some_and(|p| body.gated(p) != Some(false));
    if gated || exact(value, src(target)) {
        return;
    }
    let Some(from) = body.typed.ty(value).and_then(|ty| Number::of(body, ty)) else {
        return address(body, n, value, name, out);
    };
    let Some(to) = Number::of(body, to) else { return };
    let (span, truth) = (body.span(n), from.name == "bool");
    let casting = format!("casting `{}` to `{}`", from.name, to.name);
    let shown = || match unwrapped(value) {
        inner if src(inner).starts_with('-') => text::written(inner),
        _ => text::written(value),
    };
    // The types differ only in the sign.
    let twins = !from.float && from.name.get(1..) == to.name.get(1..);
    let resign = |found: &mut Report| {
        if twins && body.minor >= 87 {
            let sign = if to.signed { "signed" } else { "unsigned" };
            found.replace(REVIEW, format!("{}.cast_{sign}()", text::receiver(value)));
        }
    };

    if let Some(message) = truncation(body, value, &from, &to) {
        let found = out.add("clippy::cast_possible_truncation", message, span.clone());
        if !from.float && body.constant(n).is_none() && !body.compiled(n) {
            let edit = match src(target) {
                "_" => format!("{}.try_into()", text::receiver(value)),
                ty => format!("{ty}::try_from({})", shown()),
            };
            found.replace(UNSPECIFIED, edit);
        }
    }

    if to.signed && !from.signed && !from.float && !truth {
        let suffix = match (from.pointer, to.pointer) {
            (true, false) if to.bits >= 16 => Some(to.bits),
            (false, true) if from.bits >= 16 => Some(from.bits),
            _ => None,
        };
        let suffix = suffix.filter(|bits| *bits <= 64);
        if suffix.is_some() || from.pointer == to.pointer && from.bits == to.bits {
            let suffix = suffix.map_or(String::new(), |bits| {
                format!(" on targets with {bits}-bit wide pointers")
            });
            let message = format!("{casting} may wrap around the value{suffix}");
            resign(out.add("clippy::cast_possible_wrap", message, span.clone()));
        }
    }

    let unsigned = !to.signed && !to.float;
    if unsigned && (from.float || from.signed && !positive(body, value) && !hidden(body, value)) {
        let message = format!("{casting} may lose the sign of the value");
        resign(out.add("clippy::cast_sign_loss", message, span.clone()));
    }

    if to.float && !from.float && (from.pointer || from.bits >= to.bits) {
        let bits = if from.pointer {
            "can be up to 64 bits wide depending on the target architecture".to_owned()
        } else {
            format!("is {} bits wide", from.bits)
        };
        let mantissa = if to.bits == 64 { 52 } else { 23 };
        let message = format!(
            "{casting} may cause a loss of precision (`{}` {bits}, but `{}`'s mantissa is only {mantissa} bits wide)",
            from.name, to.name
        );
        out.add("clippy::cast_precision_loss", message, span.clone());
    }

    let call = unwrapped(value);
    if from.signed
        && unsigned
        && let Some(own) = method(call, "abs").filter(|_| arg(call).is_none())
    {
        // Another size keeps the cast.
        let span = if twins { span.clone() } else { value.range() };
        let message = format!("casting the result of `{}::abs()` to {}", from.name, to.name);
        out.add("clippy::cast_abs_to_unsigned", message, span)
            .replace(MACHINE, format!("{}.unsigned_abs()", text::receiver(own)));
    }

    let wider = !from.pointer && !to.pointer && from.bits < to.bits;
    let lossless = if truth {
        body.minor >= 28
    } else if from.float {
        wider && to.float
    } else {
        wider && !(from.signed && unsigned)
    };
    if lossless {
        let edit = match (src(target), shown()) {
            ("_", _) => format!("{}.into()", text::receiver(value)),
            (ty, value) if ty.contains('<') => format!("<{ty}>::from({value})"),
            (ty, value) => format!("{ty}::from({value})"),
        };
        let message = format!(
            "casts from `{}` to `{}` can be expressed infallibly using `From`",
            from.name, to.name
        );
        out.add("clippy::cast_lossless", message, span).replace(MACHINE, edit);
    }
}

/// Whether a value is a decimal integer that the float holds exactly. `unnecessary_cast` owns this cast.
pub(super) fn exact(value: Node<'_>, float: &str) -> bool {
    let mantissa = match float {
        "f32" => 23,
        "f64" => 52,
        _ => return false,
    };
    let decimal = !["0x", "0o", "0b"].iter().any(|radix| src(value).contains(radix));
    let number = numbers::value(value).filter(|v| decimal && *v != 0);
    number.is_some_and(|v| u128::BITS - v.unsigned_abs().leading_zeros() <= mantissa)
}

/// Whether a macro call or a constant that only the compiler reads decides a part of a value.
fn hidden<'a>(body: &Body<'a>, n: Node<'a>) -> bool {
    nodes(n, N::Expression).any(|m| called(m).is_some()) || body.typed.opaque(n)
}

/// The most bits that a value can have, as the pinned rule reads its operations. No step is left when the values of
/// locals repeat too many operations, or when the fact that decides is hidden.
fn width<'a>(body: &Body<'a>, from: &Number, n: Node<'a>, steps: &mut u32) -> u32 {
    let n = body.initial(n);
    *steps = if called(n).is_some() {
        0
    } else {
        steps.saturating_sub(1)
    };
    if *steps == 0 {
        return 0;
    }
    let mut number = |n| {
        let value = body.typed.value(n);
        if value.is_none() && hidden(body, n) {
            *steps = 0;
        }
        value
    };
    let mut constant = |n| number(n).map(|v| u128::BITS - v.leading_zeros());
    let block = if word(n, "unsafe") {
        child(n, N::Block)
    } else {
        Some(n).filter(|n| n.kind() == N::Block)
    };
    if let Some(block) = block {
        return result(block).map_or(from.bits, |v| width(body, from, v, steps));
    }
    if let (Some(name), Some(own)) = (method_name(n), n.method_receiver()) {
        let args: Vec<_> = n.child_nodes().skip(1).collect();
        return match (name, &args[..]) {
            ("signum", []) => 0,
            (_, [limit]) if !from.signed => {
                let most = if name == "min" { constant(*limit) } else { None };
                width(body, from, own, steps).min(most.unwrap_or(u32::MAX))
            }
            ("clamp", [least, most]) => match (constant(*least), constant(*most)) {
                (Some(least), Some(most)) => least.max(most),
                _ => from.bits,
            },
            _ => from.bits,
        };
    }
    let Some([a, o, b]) = binary(n) else { return from.bits };
    match src(o) {
        "as" => width(body, from, a, steps),
        "/" if from.signed => width(body, from, a, steps),
        "/" => {
            let less = constant(b).map_or(0, |b| b.saturating_sub(1));
            width(body, from, a, steps).saturating_sub(less)
        }
        "%" => {
            let most = constant(b).unwrap_or(u32::MAX);
            width(body, from, a, steps).min(most)
        }
        "&" => {
            let most = [constant(a), constant(b)]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(u32::MAX);
            let sides = width(body, from, a, steps).min(width(body, from, b, steps));
            sides.min(most)
        }
        ">>" => {
            let shift = number(b).and_then(|s| u32::try_from(s).ok());
            width(body, from, a, steps).saturating_sub(shift.unwrap_or(0))
        }
        _ => from.bits,
    }
}

/// Whether the pinned rule knows that a signed value is not negative. It ignores an overflow.
fn positive<'a>(body: &Body<'a>, n: Node<'a>) -> bool {
    let signs = |operators: &[&str]| {
        let mut parts = Vec::new();
        operands(n, operators, &mut parts);
        parts.into_iter().map(|p| sign(body, p)).collect::<Option<Vec<_>>>()
    };
    sign(body, n) == Some(true)
        || signs(&["*", "/"]).is_some_and(|all| all.iter().filter(|s| !**s).count() % 2 == 0)
        || signs(&["+"]).is_some_and(|all| all.iter().all(|s| *s))
}

/// The operands of a chain of operators. The left side of `%` and `>>` decides the sign of a product.
fn operands<'a>(n: Node<'a>, operators: &[&str], out: &mut Vec<Node<'a>>) {
    match binary(unwrapped(n)) {
        Some([a, o, b]) if operators.contains(&src(o)) => {
            operands(a, operators, out);
            operands(b, operators, out);
        }
        Some([a, o, _]) if matches!(src(o), "%" | ">>") && operators.contains(&"*") => out.push(a),
        _ => out.push(n),
    }
}

/// `true` for zero or a positive value, `false` for a negative value.
fn sign<'a>(body: &Body<'a>, n: Node<'a>) -> Option<bool> {
    if let Some(value) = body.typed.integer(n) {
        return Some(value >= 0);
    }
    let call = unwrapped(n);
    if src(call).ends_with("::max_value()") {
        return Some(true);
    }
    let (mut name, own) = (method_name(call)?, call.method_receiver()?);
    let mut at = own;
    // Each step enters a receiver, so the depth of the tree bounds the loop.
    while matches!(name, "unwrap" | "unwrap_unchecked" | "expect" | "into_ok")
        && let Some((below, next)) = method_name(unwrapped(at)).zip(unwrapped(at).method_receiver())
    {
        (name, at) = (below, next);
    }
    match name {
        "pow" | "saturating_pow" | "checked_pow" if let Some(exponent) = arg(call) => {
            let (base, even) = (sign(body, own), body.typed.value(exponent).map(|v| v % 2 == 0));
            match (base, even) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            }
        }
        "checked_abs"
        | "saturating_abs"
        | "isqrt"
        | "checked_isqrt"
        | "rem_euclid"
        | "checked_rem_euclid"
        | "wrapping_rem_euclid" => Some(true),
        _ => None,
    }
}
