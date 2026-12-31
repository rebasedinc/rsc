use super::*;
use rsc_analysis::{INTEGERS, Ty, Typed};

// Whether a safety comment stands on the line above a node.
fn safety(n: Node<'_>) -> bool {
    let last = slice(n, 0..n.range().start).trim_end().lines().next_back();
    last.is_some_and(|l| l.trim_start().starts_with("// SAFETY:"))
}
// A safety comment above the line of `at`, below the line that opens the body.
// Clippy accepts blank lines and attributes between the comment and the code.
fn documented(source: &str, floor: usize, at: usize) -> bool {
    let line = source.get(..at).and_then(|s| s.rfind('\n')).map_or(0, |i| i + 1);
    let Some((_, text)) = source.get(floor..line).and_then(|s| s.split_once('\n')) else {
        return false;
    };
    let attribute = |l: &str| (l.starts_with("#[") || l.starts_with("#![")) && l.trim_end().ends_with(']');
    let marked = |s: &str| s.to_ascii_uppercase().contains("SAFETY:");
    let mut lines = text
        .lines()
        .rev()
        .map(str::trim_start)
        .filter(|l| !(l.is_empty() || attribute(l)));
    let Some(last) = lines.next() else { return false };
    if last.starts_with("//") {
        return std::iter::once(last)
            .chain(lines)
            .take_while(|l| l.starts_with("//"))
            .any(marked);
    }
    // A comment after code on the line above.
    let trailing = [last.find("//"), last.find("/*")].into_iter().flatten().min();
    if trailing.and_then(|i| last.get(i + 2..)).is_some_and(|rest| {
        rest.trim_start()
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("SAFETY:"))
    }) {
        return true;
    }
    // A block comment that starts a line and ends the text above.
    text.rmatch_indices("/*")
        .find(|(i, _)| {
            text.get(..*i)
                .is_some_and(|before| before.rsplit('\n').next().is_some_and(|l| l.trim().is_empty()))
        })
        .and_then(|(i, _)| text.get(i..)?.split_once("*/"))
        .is_some_and(|(comment, after)| marked(comment) && after.trim().is_empty())
}

// Clippy reports an unsafe block without a safety comment above it, above its statement or at its start.
fn undocumented<'a>(cx: &Cx<'a>, block: Node<'a>, out: &mut Output) {
    // The comment above a constant counts for its value, so the rule reads only functions.
    let Some(owner) = cx.item.filter(|_| cx.inner.is_some()) else {
        return;
    };
    if !word(block, "unsafe") || child(block, N::Block).is_none() {
        return;
    }
    let source = src(cx.root);
    let branchy = |n: Node<'_>| ["if", "match", "loop", "while", "for"].iter().any(|k| word(n, k));
    let at = block.range();
    let inner = src(block)
        .strip_prefix("unsafe")
        .and_then(|s| s.trim_start().strip_prefix('{'))
        .map(str::trim_start)
        .and_then(|s| s.strip_prefix("//").or_else(|| s.strip_prefix("/*")))
        .is_some_and(|s| s.trim_start().to_ascii_uppercase().starts_with("SAFETY:"));
    // The search starts below the line that opens the nearest function body.
    let floor = child(owner, N::Block).unwrap_or(owner).range().start;
    // The comment can stand above the statement. A match arm, a struct field and a branch keep it at the block.
    let mut within = Vec::new();
    let statement = cx.between(owner, block).find(|n| {
        within.push(*n);
        n.kind() == N::Statement && n.range() != at
    });
    let held = |(i, n): (usize, &Node<'a>)| {
        let scrutinee = |s: Node<'_>| i > 0 && within.get(i - 1).is_some_and(|n| n.range() == s.range());
        n.kind() == N::Aggregate && src(*n).ends_with('}') || word(*n, "match") && !first(*n).is_some_and(scrutinee)
    };
    let statement = statement
        .filter(|s| (word(*s, "let") || !one(*s).is_some_and(branchy)) && !within.iter().enumerate().any(held));
    if inner
        || documented(source, floor, at.start)
        || statement.is_some_and(|s| documented(source, floor, s.range().start))
    {
        return;
    }
    let end = src(block).find('\n').map_or(at.end, |i| at.start + i);
    out.add(
        "clippy::undocumented_unsafe_blocks",
        "unsafe block missing a safety comment",
        at.start..end,
    );
}

// The argument has already undergone coercion. Coercion of the result happens after the call.
fn transmutes<'a>(body: &Body<'a>, c: Node<'a>, out: &mut Output) {
    let (Some(callee), Some(value)) = (first(c).filter(|p| p.kind() == N::Path), arg(c)) else {
        return;
    };
    if !body.typed.selects(callee, "mem::transmute") || !body.active(c) {
        return;
    }
    let (types, krate) = (body.typed, body.krate.types);
    let (from, to) = (types.placed(value), types.ty(c));
    if let (Some(from), Some(to)) = (&from, &to)
        && certain(from)
        && certain(to)
        && transmute_types(body, c, value, from, to, out)
    {
        return;
    }
    // A type on the enclosing binding or function can supply an omitted argument.
    if let Some(args) = child(callee, N::Generics)
        && first(args).is_some()
        && args.child_nodes().all(|arg| src(arg) != "_")
    {
        return;
    }
    let mut around = krate.around(body.file, &c.range());
    let Some((_, mut own)) = around.next() else { return };
    // The first node around the call and around the blocks whose value it gives.
    let place = around.find_map(|(file, p)| {
        let text = slice(p, declared(p));
        let value = match p.kind() {
            N::Block => krate.result(file, p),
            N::Expression if text.starts_with("unsafe") || text.starts_with('{') => p.child_nodes().last(),
            N::Statement if !word(p, "let") => return None,
            _ => Some(bare(p)),
        };
        if value.is_none_or(|v| v.range() != own.range()) {
            return Some(p);
        }
        own = p;
        None
    });
    let typed = |s| child(s, N::Type).is_some_and(|t| src(t) != "_");
    let stated = |p| closure(p) || p.kind() == N::Item || p.kind() == N::Statement && typed(p);
    if place.is_none_or(stated) {
        return;
    }
    let Some(last) = last_ident(callee) else { return };
    let span = last.start..callee.range().end;
    let name = slice(callee, last);
    let found = out.add(
        "clippy::missing_transmute_annotations",
        "transmute used without annotations",
        span,
    );
    let path = |ty: Option<Ty>| annotation(body, c, &ty?);
    if let (Some(from), Some(to)) = (path(from), path(to)) {
        found.replace(REVIEW, format!("{name}::<{from}, {to}>"));
    }
}

type Printer<'a> = fn(&Typed<'a>, &Ty) -> Option<String>;

// Keep a valid diagnostic path. A module name can be out of scope inside the module itself.
pub(super) fn annotation<'a>(body: &Body<'a>, call: Node<'a>, ty: &Ty) -> Option<String> {
    let checked = |print: Printer<'a>| {
        let mut text = print(body.typed, ty)?;
        // A no_std crate can also import std. Clippy uses the prelude's re-export of architecture types.
        if body.krate.facts.library() == Some("core") && text.starts_with("std::arch::") {
            text.replace_range(..3, "core");
        }
        annotation_scope(body, call, ty, Some(&text), print)?;
        Some(text)
    };
    checked(Typed::display_paths).or_else(|| checked(Typed::source_paths))
}

// Each printed path must name the inferred definition at the call.
fn annotation_scope<'a>(
    body: &Body<'a>,
    call: Node<'a>,
    ty: &Ty,
    path: Option<&str>,
    print: Printer<'a>,
) -> Option<()> {
    use rsc_analysis::store::{LOCAL, PRIMS};
    use rsc_resolve::Named;
    let named = |names: &[&str]| {
        if body
            .cx
            .parents(call)
            .any(|i| i.kind() == N::Item && lifetimes::parameter(i, names))
        {
            return None;
        }
        body.typed.named(call.range().start, names, false)
    };
    let check = |arg: &Ty| annotation_scope(body, call, arg, None, print);
    let adt = || {
        let nested;
        let text = match path {
            Some(text) => text,
            None => {
                nested = print(body.typed, ty)?;
                &nested
            }
        };
        let names = text.split('<').next()?.split("::").collect::<Vec<_>>();
        body.krate.types.names_adt(&named(&names)?, ty).then_some(())
    };
    match ty {
        Ty::Std(name, _) if PRIMS.contains(name) => match named(&[name])? {
            Named::Free | Named::Glob(true) => {}
            Named::Glob(false) if body.typed.globs_exclude_type(call.range().start, name) => {}
            _ => return None,
        },
        Ty::Unknown => return None,
        Ty::Ref(_, t) | Ty::Slice(t) | Ty::Array(t, _) => check(t)?,
        Ty::Tuple(args) | Ty::Std("*mut" | "*const", args) => args.iter().try_for_each(check)?,
        Ty::Param(_) => {}
        Ty::Local(_, _, args) | Ty::Std(_, args) => {
            adt()?;
            args.iter().try_for_each(check)?;
        }
        // Opaque types hide their arguments. A macro can define a type without a written item.
        Ty::Other(t) => {
            adt()?;
            let s = body.krate.types.store();
            if !s.t.args(*t).is_empty() || s.def(s.t.def(*t)).flags & LOCAL != 0 {
                return None;
            }
        }
    }
    Some(())
}

fn last_ident(n: Node<'_>) -> Option<Span> {
    n.children()
        .filter_map(|e| match e {
            Element::Token(Kind::Ident | Kind::RawIdent, r) => Some(r),
            _ => None,
        })
        .last()
}

fn raw_pointer(ty: &Ty) -> Option<(&'static str, &Ty)> {
    let Ty::Std(pointer @ ("*const" | "*mut"), args) = ty else {
        return None;
    };
    Some((pointer, args.first()?))
}

// The pinned driver accepts an integer zero for a function pointer. For a reference it checks a null pointer.
fn null<'a>(types: &Typed<'a>, value: Node<'a>, function: bool) -> bool {
    let mut v = unblocked(unwrapped(value));
    while let Some((inner, _)) = op(v, "as") {
        v = unwrapped(inner);
        if !function {
            return types.integer(v) == Some(0);
        }
    }
    if function && integer(v) == Some(0) {
        return true;
    }
    let Some(f) = first(v).filter(|_| form(v) == Form::Call) else {
        return false;
    };
    types.selects(f, "ptr::null")
        || !function
            && (types.selects(f, "ptr::without_provenance") || types.selects(f, "ptr::without_provenance_mut"))
            && arg(v).and_then(|a| types.integer(a)) == Some(0)
}

// For primitive elements the size is exact. A lower bound for a compound type cannot prove a mismatch.
fn element_size(body: &Body<'_>, args: &[Ty]) -> Option<u64> {
    let [ty @ Ty::Std(name, _)] = args else { return None };
    if !rsc_analysis::store::PRIMS.contains(name) {
        return None;
    }
    let size = body.krate.types.size(ty, body.krate.facts.pointer()?).bytes;
    (size > 0).then_some(size)
}

// Only a useless transmute or rustc's integer-to-pointer check excludes the other rules.
fn transmute_types<'a>(body: &Body<'a>, call: Node<'a>, value: Node<'a>, from: &Ty, to: &Ty, out: &mut Output) -> bool {
    let types = body.typed;
    let span = call.range();
    let useless = "clippy::useless_transmute";
    if from == to && types.borrows(from) == Some(false) {
        if let Some(ty) = types.display_paths(from) {
            out.add(useless, format!("transmute from a type (`{ty}`) to itself"), span);
        }
        return true;
    }
    match (from, to) {
        (_, Ty::Ref(..)) if null(types, value, false) => {
            out.add(
                "clippy::transmuting_null",
                "transmuting a known null pointer into a reference",
                span.clone(),
            );
        }
        (_, Ty::Other(t))
            if body.krate.types.store().t.kind(*t) == rsc_analysis::store::K::FnPtr && null(types, value, true) =>
        {
            out.add(
                "clippy::transmute_null_to_fn",
                "transmuting a known null pointer into a function pointer",
                span.clone(),
            );
        }
        (Ty::Std("Vec", a), Ty::Std("Vec", b))
            if let (Some(x), Some(y)) = (element_size(body, a), element_size(body, b))
                && x != y
                && let (Some(a), Some(b)) = (types.display_paths(from), types.display_paths(to)) =>
        {
            let msg = format!("transmute from `{a}` to `{b}` with mismatched layout is unsound");
            out.add("clippy::unsound_collection_transmute", msg, span.clone());
        }
        _ => {}
    }
    let (source, target) = (raw_pointer(from), raw_pointer(to));
    if let Some((pointer, pointee)) = target {
        match from {
            Ty::Std(name, _) if INTEGERS.contains(name) => return true,
            Ty::Ref(mutable, inner) => {
                if types.borrows(inner) == Some(false) {
                    let hit = out.add(useless, "transmute from a reference to a pointer", span);
                    let kind = if *mutable { "*mut" } else { "*const" };
                    if let (Some(to), Some(ty)) = (annotation(body, call, to), annotation(body, call, inner)) {
                        let arg = text::written(value);
                        let edit = if pointer == kind && pointee == inner.as_ref() {
                            format!("{arg} as {to}")
                        } else {
                            format!("{arg} as {kind} {ty} as {to}")
                        };
                        hit.replace(UNSPECIFIED, edit);
                    }
                }
                return true;
            }
            _ => {}
        }
    }
    if let Ty::Std(name @ ("char" | "f16" | "f32" | "f64" | "f128"), _) = from
        && (target.is_some() || to.is_ref())
    {
        out.add(
            "clippy::wrong_transmute",
            format!("transmute from a `{name}` to a pointer"),
            span.clone(),
        );
    }
    let direction = if source.is_some_and(|(_, ty)| ty == to) {
        Some("the type that it points to")
    } else if target.is_some_and(|(_, ty)| ty == from) {
        Some("a pointer to that type")
    } else {
        None
    };
    if let Some(direction) = direction
        && let (Some(a), Some(b)) = (types.display_paths(from), types.display_paths(to))
    {
        let message = format!("transmute from a type (`{a}`) to {direction} (`{b}`)");
        out.add("clippy::crosspointer_transmute", message, span.clone());
    }
    match (from, to) {
        (Ty::Ref(..), Ty::Ref(..)) if from != to => transmute_references(body, call, value, from, to, out),
        _ if (source.is_some() || matches!(from, Ty::Local(..))) && (target.is_some() || to.is_ref()) => {
            transmute_pointer(body, call, value, from, to, out);
        }
        (Ty::Std(t @ ("u8" | "i8"), _), Ty::Std("bool", _)) => {
            let msg = format!("transmute from a `{t}` to a `bool`");
            out.add("clippy::transmute_int_to_bool", msg, span)
                .replace(UNSPECIFIED, format!("{} != 0", text::written(value)));
        }
        (Ty::Std(t, _), Ty::Std("NonZero", args))
            if INTEGERS.contains(t) && args.as_slice() == std::slice::from_ref(from) =>
        {
            let msg = format!("transmute from a `{t}` to a `NonZero<{t}>`");
            let hit = out.add("clippy::transmute_int_to_non_zero", msg, span);
            // The primitive aliases can be in scope without the generic type.
            if body.minor >= 79
                && let Some(rsc_resolve::Named::Foreign(path)) = types.named(call.range().start, &["NonZero"], false)
                && matches!(path.as_str(), "std::num::NonZero" | "core::num::NonZero")
            {
                hit.replace(UNSPECIFIED, format!("NonZero::new_unchecked({})", text::written(value)));
            }
        }
        _ => {}
    }
    false
}

// The checked UTF-8 conversion is not a const function on all supported versions.
fn transmute_references<'a>(body: &Body<'a>, call: Node<'a>, value: Node<'a>, from: &Ty, to: &Ty, out: &mut Output) {
    let (Ty::Ref(a, source), Ty::Ref(b, target)) = (from, to) else {
        return;
    };
    let Some(constant) = body.krate.types.in_constant(body.file, call.range().start) else {
        return;
    };
    if a == b
        && let Ty::Slice(byte) = source.as_ref()
        && matches!(byte.as_ref(), Ty::Std("u8", _))
        && matches!(target.as_ref(), Ty::Std("str", _))
        && let Some(lib) = body.krate.facts.library()
    {
        let since = match (constant, *a) {
            (true, true) => 83,
            (true, false) => 55,
            (false, true) => 20,
            (false, false) if lib == "core" => 6,
            (false, false) => 0,
        };
        if body.minor >= since {
            let path = if body.minor >= 87 {
                "str"
            } else if lib == "core" {
                "core::str"
            } else {
                "std::str"
            };
            let (unsafe_name, check) = if constant {
                ("_unchecked", "")
            } else {
                ("", ".unwrap()")
            };
            let (borrow, suffix) = if *a { ("&mut ", "_mut") } else { ("&", "") };
            let msg = format!("transmute from a `{borrow}[u8]` to a `{borrow}str`");
            let edit = format!(
                "{path}::from_utf8{unsafe_name}{suffix}({}){check}",
                text::written(value)
            );
            out.add("clippy::transmute_bytes_to_str", msg, call.range())
                .replace(REVIEW, edit);
            return;
        }
    }
    if constant {
        return;
    }
    let hit = out.add(
        "clippy::transmute_ptr_to_ptr",
        "transmute from a reference to a reference",
        call.range(),
    );
    if !*a && *b {
        return;
    }
    if let (Some(from), Some(to)) = (annotation(body, call, source), annotation(body, call, target)) {
        let source = if *a { "*mut" } else { "*const" };
        let (borrow, target) = if *b { ("&mut *", "*mut") } else { ("&*", "*const") };
        hit.replace(
            UNSPECIFIED,
            format!("{borrow}({} as {source} {from} as {target} {to})", text::written(value)),
        );
    }
}

// The driver can unwrap a struct with one accessible field. A tuple field has no written name.
fn pointer_field<'a>(body: &Body<'a>, ty: &Ty) -> Option<(Ty, &'a str)> {
    let types = body.krate.types;
    let facts = body.krate.facts;
    let (file, item) = types.declaration(ty).filter(|(_, item)| form(*item) == Form::Struct)?;
    let mut fields = fields(item);
    let field = fields.next()?;
    if fields.next().is_some() || !facts.accessible(body.facts(body.function)?.module, facts.item(file, field)?.nominal)
    {
        return None;
    }
    let label = last_ident(field).map_or("0", |r| slice(field, r));
    Some((types.fields(ty).pop()?, label))
}

// A method keeps the pointer's mutability. An explicit reference type can also fix the lifetime of its pointee.
fn transmute_pointer<'a>(body: &Body<'a>, call: Node<'a>, value: Node<'a>, from: &Ty, to: &Ty, out: &mut Output) {
    let field = pointer_field(body, from);
    let from = field.as_ref().map_or(from, |(ty, _)| ty);
    let Some((kind, inner)) = raw_pointer(from) else { return };
    let arg = match &field {
        Some((_, label)) => Cow::Owned(format!("{}.{label}", text::receiver(value))),
        None => text::receiver(value),
    };
    let types = body.typed;
    let can_cast = |ty| body.minor >= 38 && types.holds(ty, "marker::Sized") == Some(true);
    if let Some((pointer, target)) = raw_pointer(to) {
        let hit = out.add(
            "clippy::transmute_ptr_to_ptr",
            "transmute from a pointer to a pointer",
            call.range(),
        );
        if kind == pointer && can_cast(target) {
            if let Some(text) = annotation(body, call, target) {
                hit.replace(REVIEW, format!("{arg}.cast::<{text}>()"));
            }
        } else if kind != pointer && inner == target && body.minor >= 65 && types.borrows(inner) == Some(false) {
            let method = if pointer == "*mut" { "cast_mut" } else { "cast_const" };
            hit.replace(REVIEW, format!("{arg}.{method}()"));
        } else if let Some(ty) = annotation(body, call, to) {
            hit.replace(REVIEW, format!("{arg} as {ty}"));
        }
        return;
    }
    let Ty::Ref(mutable, target) = to else { return };
    let (Some(a), Some(b)) = (types.display_paths(from), types.display_paths(to)) else {
        return;
    };
    let msg = format!("transmute from a pointer type (`{a}`) to a reference type (`{b}`)");
    let hit = out.add("clippy::transmute_ptr_to_ref", msg, call.range());
    if *mutable && kind == "*const" {
        return;
    }
    let (borrow, cast) = if *mutable { ("&mut *", "*mut") } else { ("&*", "*const") };
    let explicit = first(call)
        .and_then(|p| child(p, N::Generics))
        .and_then(|g| nodes(g, N::Type).nth(1))
        .filter(|t| src(*t).starts_with('&'))
        .and_then(|t| child(t, N::Type));
    let Some(regions) = types.borrows(inner) else { return };
    let same = inner == target.as_ref();
    if explicit.is_none() && same && !regions {
        hit.replace(MACHINE, format!("{borrow}{arg}"));
        return;
    }
    let Some(ty) = explicit
        .map(|t| src(t).to_owned())
        .or_else(|| annotation(body, call, target))
    else {
        return;
    };
    if (explicit.is_some() || same) && can_cast(target) {
        hit.replace(MACHINE, format!("{borrow}{arg}.cast::<{ty}>()"));
    } else {
        let erased = regions && (explicit.is_some() || same);
        let sized = types.holds(target, "marker::Sized") == Some(true);
        let via = if erased && sized {
            format!(" as {cast} ()")
        } else {
            String::new()
        };
        let mode = if erased && !sized { REVIEW } else { MACHINE };
        hit.replace(mode, format!("{borrow}({arg}{via} as {cast} {ty})"));
    }
}

pub(super) const ROWS: &[Row] = &[
    Row(
        "missing_transmute_annotations useless_transmute crosspointer_transmute wrong_transmute \
         transmute_int_to_bool transmute_int_to_non_zero transmute_ptr_to_ptr transmute_ptr_to_ref transmute_bytes_to_str \
         transmuting_null transmute_null_to_fn unsound_collection_transmute",
        Check::Body(&[Form::Call], transmutes),
    ),
    Row(
        "inline_asm_x86_att_syntax inline_asm_x86_intel_syntax undocumented_unsafe_blocks",
        Check::Node(&[Form::Macro], called_macro),
    ),
    Row(
        "macro_metavars_in_unsafe",
        Check::Node(&[Form::MacroRules], |cx, i, out| {
            for r in unsafe_groups(i).filter(|_| cx.item.is_none()) {
                out.add(
                    "clippy::macro_metavars_in_unsafe",
                    "this macro expands metavariables in an unsafe block",
                    r,
                );
            }
        }),
    ),
    Row(
        "mut_from_ref no_mangle_with_rust_abi uninhabited_references",
        Check::Node(&[Form::Fn], signatures),
    ),
    Row(
        "undocumented_unsafe_blocks",
        Check::Node(&[Form::Expression], undocumented),
    ),
    Row(
        "multiple_unsafe_ops_per_block pointers_in_nomem_asm_block",
        Check::Node(&[Form::Expression], unsafe_block),
    ),
    Row(
        "uninit_vec unnecessary_safety_comment",
        Check::Node(&[Form::Statement], statement),
    ),
    Row(
        "from_raw_with_void_ptr nonnull_unchecked_on_box_ptr strlen_on_c_strings swap_ptr_to_ref \
         volatile_composites",
        Check::Node(&[Form::Call], call),
    ),
];

// The content of each `unsafe` block with a metavariable in the text of a macro.
fn unsafe_groups(definition: Node<'_>) -> impl Iterator<Item = Span> {
    nodes(definition, N::TokenTree)
        .filter(|n| src(*n).starts_with("{unsafe {") && src(*n).contains('$'))
        .map(|n| n.range().start + 1..n.range().end - 1)
}

fn called_macro<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(key) = called(n) else { return };
    if src(n).starts_with("asm!(") {
        let (rule, message) = if token(n, "att_syntax").is_some() {
            ("clippy::inline_asm_x86_att_syntax", "AT&T x86 assembly syntax used")
        } else {
            ("clippy::inline_asm_x86_intel_syntax", "Intel x86 assembly syntax used")
        };
        out.add(rule, message, n.range());
    }
    // The block of a local macro counts at each call in a function.
    let named = |i: &Node<'_>| form(*i) == Form::MacroRules && title(*i).is_some_and(|r| slice(*i, r) == key);
    if let Some(r) = items(cx.root)
        .filter(|_| cx.inner.is_some())
        .filter(named)
        .flat_map(unsafe_groups)
        .next()
    {
        out.add(
            "clippy::undocumented_unsafe_blocks",
            "unsafe block missing a safety comment",
            r,
        );
    }
}

fn signatures<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some(b) = child(i, N::Block) else { return };
    if src(i).starts_with("#[unsafe(no_mangle)]")
        && !word(i, "extern")
        && let Some(v) = child(i, N::Visibility)
    {
        out.add(
            "clippy::no_mangle_with_rust_abi",
            "`#[unsafe(no_mangle)]` set on a function with the default (`Rust`) ABI",
            v.range().start..signature(i).end,
        );
    }
    let Some(t) = child(i, N::Type) else { return };
    // The pinned `check_mut_from_ref` needs an `unsafe` function or an `unsafe` block in the body (bumpalo).
    // A method of a trait impl takes its signature from the trait, and the pinned rule skips it (pyo3).
    if let Some(result) = mut_from_ref(i, t)
        && (word(i, "unsafe") || b.tokens().any(|(k, r)| k == Kind::Keyword && slice(b, r) == "unsafe"))
        && !cx.item.is_some_and(|m| form(m) == Form::Impl && word(m, "for"))
    {
        out.add("clippy::mut_from_ref", "mutable borrow from immutable input(s)", result);
    }
    if src(t).starts_with('&') && src(t).ends_with("::Infallible") {
        out.add(
            "clippy::uninhabited_references",
            "dereferencing a reference to an uninhabited type would be undefined behavior",
            t.range(),
        );
    }
}

fn statement<'a>(cx: &Cx<'a>, s: Node<'a>, out: &mut Output) {
    let Some((p, v)) = binding(s) else { return };
    if v.kind() == N::Literal && safety(s) {
        out.add(
            "clippy::unnecessary_safety_comment",
            "statement has unnecessary safety comment",
            s.range(),
        );
    }
    if src(v).starts_with("Vec::")
        && src(v).contains("::with_capacity(")
        && method_name(v).is_none()
        && let Some((_, block)) = cx.owner(s)
        && let Some(next) = block.child_nodes().find(|n| n.range().start >= s.range().end)
        && let Some(dst) = one(next).and_then(|call| method(call, "set_len"))
        && src(p).strip_prefix("mut ") == Some(src(dst))
    {
        out.add(
            "clippy::uninit_vec",
            "calling `set_len()` immediately after reserving a buffer creates uninitialized values",
            s.range(),
        );
    }
}

fn call<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(f) = cx.inner else { return };
    if let Some(receiver) = direct_call(n, "libc::strlen")
        .and_then(|x| method(x, "as_ptr"))
        .filter(|x| ty(f, src(*x)) == Some("&std::ffi::CStr"))
    {
        // An `unsafe` block that holds only the call.
        let block = cx.parents(n).nth(2).filter(|b| {
            let sole = child(*b, N::Block)
                .and_then(inner)
                .is_some_and(|v| v.range() == n.range());
            word(*b, "unsafe") && sole && token(*b, ";").is_none()
        });
        let hit = out.add(
            "clippy::strlen_on_c_strings",
            "using `libc::strlen` on a `CStr` value",
            block.unwrap_or(n).range(),
        );
        // Remove only an entire block with no other operations or safety comment.
        if block.is_some_and(|b| !safety(b)) {
            hit.replace(MACHINE, format!("{}.count_bytes()", src(receiver)));
        }
    }
    if direct_call(n, "Box::from_raw").is_some_and(|v| src(v).ends_with("::c_void")) {
        out.add(
            "clippy::from_raw_with_void_ptr",
            "creating a `Box` from a void raw pointer",
            n.range(),
        );
    }
    if let Some(value) =
        direct_call(n, "std::ptr::NonNull::new_unchecked").and_then(|v| direct_call(v, "Box::into_raw"))
    {
        let hit = out.add(
            "clippy::nonnull_unchecked_on_box_ptr",
            "use of `NonNull::new_unchecked` with `Box::into_raw`",
            n.range(),
        );
        if ty(f, src(value)).is_some_and(|t| t.starts_with("Box<")) {
            hit.replace(MACHINE, format!("Box::into_non_null({})", src(value)));
        }
    }
    // The pinned rule needs a raw pointer under `&mut *`. A guard or a box derefs to a place (aws-config).
    if let Some(left) = direct_call(n, "std::mem::swap").and_then(|x| src(x).strip_prefix("&mut *"))
        && ty(f, left).is_some_and(|t| t.starts_with("*mut ") || t.starts_with("*const "))
    {
        let hit = out.add(
            "clippy::swap_ptr_to_ref",
            "call to `core::mem::swap` with a parameter derived from a raw pointer",
            n.range(),
        );
        if let Some(right) = n.child_nodes().nth(2).and_then(|x| src(x).strip_prefix("&mut *"))
            && let Some(t) = ty(f, left)
            && t.starts_with("*mut ")
            && ty(f, right) == Some(t)
        {
            hit.replace(MACHINE, format!("core::ptr::swap({left}, {right})"));
        }
    }
    if direct_call(n, "std::ptr::read_volatile").is_some_and(|p| ty(f, src(p)) == Some("*const (u8,u8)")) {
        out.add(
            "clippy::volatile_composites",
            "type `(u8, u8)` is not volatile-compatible",
            n.range(),
        );
    }
}

fn unsafe_block<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(f) = cx.inner.filter(|_| word(n, "unsafe")) else {
        return;
    };
    let reads = nodes(n, N::Postfix)
        .filter(|c| method(*c, "read").is_some_and(|v| ty(f, src(v)).is_some_and(|t| t.starts_with('*'))))
        .count();
    if reads > 1 {
        out.add(
            "clippy::multiple_unsafe_ops_per_block",
            format!("this `unsafe` block contains {reads} unsafe operations, expected only one"),
            n.range(),
        );
    }
    for a in nodes(n, N::Expression).filter(|x| src(*x).starts_with("asm!(") && token(*x, "nomem").is_some()) {
        for p in params(f)
            .filter(|p| child(*p, N::Type).is_some_and(|t| src(t).starts_with('*')))
            .filter_map(first)
        {
            if let Some(r) = sub(a, &format!("in(reg) {}", src(p))) {
                out.add(
                    "clippy::pointers_in_nomem_asm_block",
                    "passing pointers to nomem asm block",
                    r,
                );
            }
        }
    }
}

// The first `&mut` of the result `t` when shared references among the inputs give its lifetime, as the pinned
// `check_mut_from_ref` reads them. An input that gives the lifetime to `&mut` or to another type ends the check. An
// elided lifetime comes from `&self`, else from the one lifetime of the inputs.
fn mut_from_ref(i: Node<'_>, t: Node<'_>) -> Option<Span> {
    let words = |n: Node<'_>| {
        n.tokens()
            .filter(|(k, _)| !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
            .collect::<Vec<_>>()
    };
    let result = words(t);
    let word_at = |k: usize| result.get(k).map(|(_, r)| slice(t, r.clone()));
    // The arguments of `Fn(..)` sugar have their own lifetimes (hashbrown: `impl FnMut(&mut Self)`).
    let mut sugar = Vec::new();
    let mut inside = vec![false; result.len()];
    for (k, open) in inside.iter_mut().enumerate() {
        match word_at(k) {
            Some("(") => sugar.push(
                k.checked_sub(1)
                    .and_then(word_at)
                    .is_some_and(|w| matches!(w, "Fn" | "FnMut" | "FnOnce")),
            ),
            Some(")") => {
                sugar.pop();
            }
            _ => {}
        }
        *open = sugar.contains(&true);
    }
    let at = (0..result.len()).find(|k| {
        !inside.get(*k).copied().unwrap_or_default()
            && word_at(*k) == Some("&")
            && (word_at(k + 1) == Some("mut") || word_at(k + 2) == Some("mut"))
    })?;
    let life = result
        .get(at + 1)
        .filter(|(k, _)| *k == Kind::Lifetime)
        .map(|(_, r)| slice(t, r.clone()));
    if life == Some("'static") {
        return None;
    }
    let start = result.get(at)?.1.start;
    let r = nodes(t, N::Type).find(|r| r.range().start == start)?;
    let mut positions = 0;
    for p in params(i) {
        let tokens = words(p);
        let text = |k: usize| tokens.get(k).map(|(_, r)| slice(p, r.clone()));
        for (k, (kind, range)) in tokens.iter().enumerate() {
            let here = slice(p, range.clone());
            let lifetime = *kind == Kind::Lifetime && here != "'static";
            let counts = match life {
                Some(l) => lifetime && here == l,
                None => lifetime || (here == "&" && text(k + 1).is_none_or(|n| !n.starts_with('\''))),
            };
            if !counts {
                continue;
            }
            positions += 1;
            // A lifetime gives a reference after `&`. The next token marks `&mut`.
            let borrow = !lifetime || k.checked_sub(1).and_then(text) == Some("&");
            if !borrow || text(k + 1) == Some("mut") {
                return None;
            }
        }
    }
    // An elided result takes the lifetime of `&self`, else needs exactly one input lifetime.
    let own = params(i)
        .next()
        .filter(|p| src(*p).trim_start_matches('&').trim_start().ends_with("self"));
    if life.is_none()
        && let Some(p) = own
    {
        let text = src(p);
        return (text.starts_with('&') && !text.contains("mut ")).then(|| r.range());
    }
    (positions == 1 || positions > 1 && life.is_some()).then(|| r.range())
}
