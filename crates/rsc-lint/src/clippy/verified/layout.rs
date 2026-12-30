use super::*;

fn bytes(s: &str) -> Option<u64> {
    if s == "u8" {
        return Some(1);
    }
    s.strip_prefix("[u8;")
        .or_else(|| s.strip_prefix("[0u8;"))?
        .strip_suffix(']')?
        .trim()
        .parse()
        .ok()
}

pub(super) const ROWS: &[Row] = &[
    Row("large_const_arrays", Check::Node(&[Form::Const], constant)),
    Row(
        "default_union_representation trailing_empty_array",
        Check::Node(&[Form::Struct, Form::Union], represented),
    ),
    Row(
        "enum_clike_unportable_variant large_enum_variant",
        Check::Node(&[Form::Enum], variants),
    ),
    Row(
        "boxed_local large_types_passed_by_value trivially_copy_pass_by_ref unnecessary_box_returns",
        Check::Node(&[Form::Fn], passed),
    ),
    Row("large_stack_arrays", Check::Node(&[Form::Aggregate], stacked)),
    Row("size_of_in_element_count", Check::Node(&[Form::Call], counted)),
    Row("unnecessary_box_pin", Check::Node(&[Form::Statement], pinned)),
];

fn constant<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let limit = cx.limit("array-size-threshold") as u64;
    if cx.item.is_none()
        && child(i, N::Type).and_then(|t| bytes(src(t))).is_some_and(|s| s > limit)
        && let Some(r) = token(i, "const")
    {
        out.add("clippy::large_const_arrays", "large array defined as const", i.range())
            .edit(r, MACHINE, "static");
    }
}

fn represented<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let stated = |a: Node<'_>| a.kind() == N::Attribute && src(a).starts_with("#[repr(");
    if cx.item.is_some() || i.child_nodes().any(stated) {
        return;
    }
    if form(i) == Form::Union {
        out.add(
            "clippy::default_union_representation",
            "this union has the default representation",
            i.range(),
        );
    } else if fields(i)
        .last()
        .and_then(|f| child(f, N::Type))
        .and_then(|t| bytes(src(t)))
        == Some(0)
    {
        out.add(
            "clippy::trailing_empty_array",
            "trailing zero-sized array in a struct which is not marked with a `repr` attribute",
            i.range(),
        );
    }
}

// A primitive and an array of that primitive have exact sizes. A local type can have the same name.
fn field_bytes(cx: &Cx<'_>, item: Node<'_>, ty: Node<'_>) -> Option<u64> {
    let (element, count) = if word(ty, "[") {
        (child(ty, N::Type)?, integer(child(ty, N::Literal)?)?)
    } else {
        (ty, 1)
    };
    let name = rsc_analysis::store::PRIMS
        .into_iter()
        .find(|&name| name == src(element))?;
    let Krate { facts, types, .. } = cx.krate;
    if facts.named(cx.file, item.range().start, &[name], false)? != rsc_resolve::Named::Free {
        return None;
    }
    let pointer = facts.pointer();
    if pointer.is_none() && matches!(name, "usize" | "isize") {
        return None;
    }
    let size = types.size(&rsc_analysis::Ty::Std(name, Vec::new()), pointer.unwrap_or(2));
    (size.bytes > 0).then_some(size.bytes)?.checked_mul(count)
}

// The gap needs an upper bound for every competing variant. One unknown field can hide a tie.
fn variant_gap<'a>(cx: &Cx<'a>, i: Node<'a>) -> Option<(Node<'a>, u64)> {
    let active = |n: Node<'_>| cx.krate.facts.active(cx.file, &n.range());
    let (mut first, mut second, mut count, mut largest) = (0, 0, 0, None);
    for variant in fields(i) {
        if !active(variant)? {
            continue;
        }
        let mut size = 0u64;
        for field in fields(variant) {
            if active(field)? {
                size = size.checked_add(field_bytes(cx, i, child(field, N::Type)?)?)?;
            }
        }
        if size > first {
            largest = Some(variant);
            std::mem::swap(&mut first, &mut size);
        }
        second = second.max(size);
        count += 1;
    }
    (count > 1).then_some((largest?, first - second))
}

// An unqualified Box must name the standard type. A module can disable its inherited prelude.
fn standard_box(cx: &Cx<'_>, item: Node<'_>) -> bool {
    use rsc_resolve::Named;
    let facts = cx.krate.facts;
    let start = item.range().start;
    match facts.named(cx.file, start, &["Box"], false) {
        Some(Named::Foreign(path)) => return matches!(path.as_str(), "std::boxed::Box" | "alloc::boxed::Box"),
        Some(Named::Free | Named::Glob(true)) => {}
        _ => return false,
    }
    // Each declaring module is in an earlier file.
    std::iter::successors(Some((cx.file, start)), |(file, _)| facts.declaration(*file))
        .take(cx.file + 1)
        .all(|(file, offset)| {
            let Some(n) = cx.definition(file, offset) else {
                return false;
            };
            let parents = &cx.krate.files[file].parents;
            !std::iter::successors(Some(n), |i| i.parent(parents)).any(|i| {
                i.child_nodes().any(|a| {
                    a.kind() == N::Attribute
                        && token(a, "no_implicit_prelude").is_some()
                        && facts.active(file, &a.range()) != Some(false)
                })
            })
        })
}

fn variants<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    if cx.item.is_some() {
        return;
    }
    let limit = cx.limit("enum-variant-size-threshold") as u64;
    if child(i, N::Generics).is_none()
        && let Some((largest, mut gap)) = variant_gap(cx, i)
        && gap > limit
    {
        let hit = out.add(
            "clippy::large_enum_variant",
            "large size difference between variants",
            declared(i),
        );
        let ty = rsc_analysis::Ty::Local(cx.file, i.range().start, Vec::new());
        if cx.krate.no_std == Some(false) && !cx.krate.types.implements(&ty, "marker::Copy") && standard_box(cx, i) {
            // The driver boxes the largest fields first, starting with the last field of each size.
            let mut parts: Vec<_> = fields(largest)
                .filter(|f| cx.active(*f))
                .filter_map(|f| child(f, N::Type))
                .map(|t| (field_bytes(cx, i, t).expect("variant_gap checked every field"), t))
                .collect();
            parts.sort_by_key(|(size, _)| *size);
            for (size, t) in parts.into_iter().rev() {
                if gap <= limit {
                    break;
                }
                gap = gap.saturating_sub(size);
                hit.finding.edits.push((t.range(), REVIEW, format!("Box<{}>", src(t))));
            }
        }
    }
    if src(i).starts_with("#[repr(usize)]") {
        for v in fields(i).filter(|f| {
            child(*f, N::Literal)
                .and_then(integer)
                .is_some_and(|n| u32::try_from(n).is_err())
        }) {
            out.add(
                "clippy::enum_clike_unportable_variant",
                "C-like enum variant discriminant is not portable to 32-bit targets",
                v.range(),
            );
        }
    }
}

fn passed<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    if cx.item.is_some() {
        return;
    }
    let limit = cx.limit("pass-by-value-size-limit") as u64;
    for p in params(i) {
        let (Some(v), Some(t)) = (first(p), child(p, N::Type)) else {
            continue;
        };
        let key = src(t);
        if key.starts_with("Box<") && tail(i).is_some_and(|x| src(x) == format!("*{}", src(v))) {
            out.add(
                "clippy::boxed_local",
                "local variable doesn't need to be boxed here",
                v.range(),
            );
        }
        if key == "&u8" {
            out.add(
                "clippy::trivially_copy_pass_by_ref",
                "this argument (1 byte) is passed by reference, but would be more efficient if passed by value (limit: 8 byte)",
                t.range(),
            );
        }
        if identifier(t)
            && let Some(size) = items(cx.root)
                .find(|d| name(*d) == Some(key) && has_derive(*d, "Copy").is_some())
                .and_then(|d| fields(d).next())
                .and_then(|x| bytes(src(x)))
            && size > limit
        {
            out.add(
                "clippy::large_types_passed_by_value",
                format!(
                    "this argument ({size} byte) is passed by value, but might be more efficient if passed by reference (limit: {limit} byte)"
                ),
                t.range(),
            )
            .replace(REVIEW, format!("&{key}"));
        }
    }
    if let Some(t) = child(i, N::Type)
        && src(t) == "Box<u32>"
        && tail(i).and_then(|x| direct_call(x, "Box::new")).is_some()
    {
        out.add(
            "clippy::unnecessary_box_returns",
            "boxed return of the sized type `u32`",
            t.range(),
        );
    }
}

fn stacked<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let limit = cx.limit("array-size-threshold") as u64;
    if bytes(src(n)).is_some_and(|n| n > limit) {
        out.add(
            "clippy::large_stack_arrays",
            format!("allocating a local array larger than {limit} bytes"),
            n.range(),
        );
    }
}

fn counted<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if direct_call(n, "std::ptr::copy_nonoverlapping").is_some()
        && let Some(x) = n.child_nodes().nth(3)
        && op(x, "*").is_some_and(|(_, b)| src(b).starts_with("std::mem::size_of::<"))
    {
        out.add(
            "clippy::size_of_in_element_count",
            "found a count of bytes instead of a count of elements of `T`",
            x.range(),
        );
    }
}

fn pinned<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((p, v)) = binding(n)
        && direct_call(v, "Box::pin").is_some_and(|x| form(x) == Form::Async)
        && let Some(k) = src(p).strip_prefix("mut ")
        && cx.top.is_some_and(|i| src(i).contains(&format!("{k}.as_mut().await")))
        && let Some(path) = first(v)
    {
        out.add(
            "clippy::unnecessary_box_pin",
            "pinning a value with `Box::pin` when local pinning suffices",
            v.range(),
        )
        .edit(path.range(), MACHINE, "std::pin::pin!");
    }
}
