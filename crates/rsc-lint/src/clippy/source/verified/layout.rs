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
    Row(&["clippy::large_const_arrays"], Check::Node(&[Form::Const], constant)),
    Row(
        &["clippy::default_union_representation", "clippy::trailing_empty_array"],
        Check::Node(&[Form::Struct, Form::Union], represented),
    ),
    Row(
        &["clippy::enum_clike_unportable_variant", "clippy::large_enum_variant"],
        Check::Node(&[Form::Enum], variants),
    ),
    Row(
        &[
            "clippy::boxed_local",
            "clippy::large_types_passed_by_value",
            "clippy::trivially_copy_pass_by_ref",
            "clippy::unnecessary_box_returns",
        ],
        Check::Node(&[Form::Fn], passed),
    ),
    Row(
        &["clippy::large_stack_arrays"],
        Check::Node(&[Form::Aggregate], stacked),
    ),
    Row(
        &["clippy::size_of_in_element_count"],
        Check::Node(&[Form::Call], counted),
    ),
    Row(
        &["clippy::unnecessary_box_pin"],
        Check::Node(&[Form::Statement], pinned),
    ),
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

fn variants<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    if cx.item.is_some() {
        return;
    }
    let mut sizes: Vec<_> = fields(i).filter_map(|v| bytes(src(child(v, N::Field)?))).collect();
    sizes.sort_unstable_by_key(|size| std::cmp::Reverse(*size));
    if let [a, b, ..] = sizes[..]
        && a - b > cx.limit("enum-variant-size-threshold") as u64
    {
        out.add(
            "clippy::large_enum_variant",
            "large size difference between variants",
            i.range(),
        );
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
