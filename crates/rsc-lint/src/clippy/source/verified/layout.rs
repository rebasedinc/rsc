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
pub(super) fn run(root: Node<'_>, out: &mut Output, frames: &[(&str, u64)], limits: [u64; 4]) {
    let [array, stack, by_value, variant] = limits;
    for i in items(root) {
        if word(i, "const")
            && child(i, N::Type).and_then(|t| bytes(src(t))).is_some_and(|s| s > array)
            && let Some(r) = token(i, "const")
        {
            out.add("clippy::large_const_arrays", "large array defined as const", i.range())
                .edit(r, MACHINE, "static");
        }
        if !src(i).contains("#[repr(") {
            if word(i, "struct")
                && fields(i)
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
            // `union` is a contextual keyword: `mod union;` and a path through a module `union` declare no union.
            if name(i) == Some("union") && title(i).is_some() && !word(i, "use") {
                out.add(
                    "clippy::default_union_representation",
                    "this union has the default representation",
                    i.range(),
                );
            }
        }
        if word(i, "enum") {
            let mut sizes = fields(i)
                .filter_map(|v| Some((bytes(src(child(v, N::Field)?))?, v)))
                .collect::<Vec<_>>();
            sizes.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
            if let [(a, big), (b, small), ..] = sizes.as_slice()
                && a - b > variant
            {
                out.add(
                    "clippy::large_enum_variant",
                    "large size difference between variants",
                    i.range(),
                )
                .also(big.range())
                .also(small.range());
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
        if !function(i) {
            continue;
        }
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
            if let Some(size) = items(root)
                .find(|d| name(*d) == Some(key) && has_derive(*d, "Copy").is_some())
                .and_then(|d| fields(d).next())
                .and_then(|x| bytes(src(x)))
                && size > by_value
            {
                out.add(
                    "clippy::large_types_passed_by_value",
                    format!(
                        "this argument ({size} byte) is passed by value, but might be more efficient if passed by reference (limit: {by_value} byte)"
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
        if let Some(label) = name(i)
            && let Some((_, size)) = frames.iter().find(|(key, n)| *key == label && *n > stack)
            && let Some(r) = ident(i)
        {
            let hit = out.add(
                "clippy::large_unopt_stack_frames",
                format!("this function may allocate {size} bytes on the stack"),
                r,
            );
            if let Some((p, _)) = nodes(i, N::Statement)
                .filter_map(binding)
                .find(|(_, v)| bytes(src(*v)).is_some_and(|n| n > array))
                && let Some(last) = occurrences(i, src(p)).last()
            {
                hit.also(last);
            }
        }
        for n in i.descendants() {
            if n.kind() == N::Aggregate && bytes(src(n)).is_some_and(|n| n > array) {
                out.add(
                    "clippy::large_stack_arrays",
                    format!("allocating a local array larger than {array} bytes"),
                    n.range(),
                );
            }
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
            if let Some((p, v)) = binding(n)
                && direct_call(v, "Box::pin").is_some_and(|x| word(x, "async"))
                && let Some(k) = src(p).strip_prefix("mut ")
                && src(i).contains(&format!("{k}.as_mut().await"))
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
    }
}
