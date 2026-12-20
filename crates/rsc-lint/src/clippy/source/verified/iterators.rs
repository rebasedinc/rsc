use super::*;

// The pinned `get_first`, and the pinned `chunks_exact_to_as_chunks`: `chunks_exact` or `chunks_exact_mut` on a slice
// with a constant size, from Rust 1.88. The receiver needs a known slice, array or `Vec` type. The size is a literal or a constant of the crate.
// The driver gives an edit in a `for` loop and before an `Iterator` method, and a help text in another place.
fn chunks(root: Node<'_>, minor: u32, exports: Exports<'_>, out: &mut Output) {
    const ADAPTERS: [&str; 16] = [
        "map",
        "zip",
        "enumerate",
        "rev",
        "for_each",
        "filter",
        "filter_map",
        "flat_map",
        "take",
        "skip",
        "chain",
        "all",
        "any",
        "fold",
        "count",
        "collect",
    ];
    for f in functions(root) {
        let Some(typed) = exports.typed(f) else { continue };
        for call in nodes(f, N::Postfix) {
            get_first(&typed, call, out);
            unwrap_or_default(&typed, call, minor, out);
            let Some(method) = method_name(call).filter(|m| matches!(*m, "chunks_exact" | "chunks_exact_mut")) else {
                continue;
            };
            let (Some(receiver), Some(member), Some(size), None) = (
                call.method_receiver(),
                first(call),
                arg(call),
                call.child_nodes().nth(2),
            ) else {
                continue;
            };
            let constant = match size.kind() {
                N::Literal => integer(size).is_some(),
                N::Path => typed.constant(size),
                _ => false,
            };
            let sliced = typed.ty(receiver).is_some_and(|t| {
                matches!(
                    t.peeled(),
                    rsc_analysis::Ty::Slice(_) | rsc_analysis::Ty::Array(..) | rsc_analysis::Ty::Std("Vec", _)
                )
            });
            let above = ancestors(f, call);
            let (Some(start), Some(parent)) = (ident(member).map(|r| r.start), above.last().copied()) else {
                continue;
            };
            // The value of a branch takes a type from the other branch. The driver skips that place.
            let placed = match parent.kind() {
                N::Statement => src(parent).ends_with(';'),
                N::Postfix => true,
                N::Expression => word(parent, "for"),
                _ => false,
            };
            if !(constant && sliced && placed && minor >= 88) {
                continue;
            }
            let (chunked, iter) = if method == "chunks_exact" {
                ("as_chunks", "iter")
            } else {
                ("as_chunks_mut", "iter_mut")
            };
            let hit = out.add(
                "clippy::chunks_exact_to_as_chunks",
                format!("using `{method}` with a constant chunk size"),
                start..call.range().end,
            );
            let outer = above.len().checked_sub(2).and_then(|i| above.get(i)).copied();
            let adapted = first(parent).is_some_and(|r| r.range() == call.range())
                && outer.and_then(method_name).is_some_and(|m| ADAPTERS.contains(&m));
            if parent.kind() == N::Expression {
                hit.edit(
                    start..call.range().end,
                    MACHINE,
                    format!("{chunked}::<{}>().0", src(size)),
                );
            } else if adapted {
                hit.edit(
                    start..call.range().end,
                    MACHINE,
                    format!("{chunked}::<{}>().0.{iter}()", src(size)),
                );
            }
        }
    }
}

// The pinned `get_first`: `x.get(0)` where the call selects the `get` of a slice or of a `VecDeque`. The receiver needs
// a known type that is a slice, an array, a `Vec` or a `VecDeque`, also behind `Deref`.
fn get_first(typed: &rsc_analysis::Typed<'_, '_>, call: Node<'_>, out: &mut Output) {
    if method_name(call) == Some("get")
        && let (Some(receiver), Some(index), None) = (call.method_receiver(), arg(call), call.child_nodes().nth(2))
        && index.kind() == N::Literal
        && src(index)
            .split(['u', 'i'])
            .next()
            .is_some_and(|d| d.replace('_', "") == "0")
        && let Some(element) = typed.ty(receiver).and_then(|t| typed.first_element(&t))
    {
        out.add(
            "clippy::get_first",
            format!("accessing first element with `{}.get(0)`", src(receiver)),
            call.range(),
        )
        .replace(MACHINE, format!("{}.{element}()", src(receiver)));
    }
}

// The pinned `unwrap_or_default`: `unwrap_or(F())` and `unwrap_or_else(F)` on an `Option`, or on a `Result` from Rust
// 1.16, where `F` gives the default value of its type. The receiver needs a known type without an unknown part, as the
// driver needs a type without inference.
fn unwrap_or_default(typed: &rsc_analysis::Typed<'_, '_>, call: Node<'_>, minor: u32, out: &mut Output) {
    use rsc_analysis::Ty;
    fn certain(t: &Ty) -> bool {
        match t {
            Ty::Unknown => false,
            Ty::Ref(_, inner) | Ty::Slice(inner) | Ty::Array(inner, _) => certain(inner),
            Ty::Tuple(parts) | Ty::Std(_, parts) | Ty::Local(_, _, parts) => parts.iter().all(certain),
            Ty::Param(_) => true,
        }
    }
    let (Some(name), Some(receiver), Some(value), None, Some(member)) = (
        method_name(call),
        call.method_receiver(),
        arg(call),
        call.child_nodes().nth(2),
        first(call),
    ) else {
        return;
    };
    // A call without arguments, or a path to a function.
    let function = match name {
        "unwrap_or" => first(value).filter(|p| {
            value.kind() == N::Postfix
                && p.kind() == N::Path
                && arg(value).is_none()
                && slice(value, p.range().end..value.range().end).trim() == "()"
        }),
        "unwrap_or_else" => Some(value).filter(|p| p.kind() == N::Path),
        _ => None,
    };
    let Some(function) = function else { return };
    let usable = typed.ty(receiver).is_some_and(|t| {
        certain(&t)
            && match t.peeled() {
                Ty::Std("Option", _) => true,
                Ty::Std("Result", _) => minor >= 16,
                _ => false,
            }
    });
    let Some(start) = ident(member).map(|r| r.start) else {
        return;
    };
    if usable && typed.default_function(function) {
        out.add(
            "clippy::unwrap_or_default",
            format!("use of `{name}` to construct default value"),
            start..call.range().end,
        )
        .replace(MACHINE, "unwrap_or_default()");
    }
}

pub(super) fn run(root: Node<'_>, out: &mut Output, minor: u32, exports: Exports<'_>) {
    map_or(root, minor, out);
    chunks(root, minor, exports, out);
    // A method and a function of an inline module have bodies too.
    for (i, top) in units(root) {
        if let Some(r) = has_derive(i, "Hash")
            && let Some(key) = name(i)
            && ["str", "[u8]"]
                .iter()
                .all(|t| items(root).any(|m| src(m).starts_with(&format!("impl std::borrow::Borrow<{t}> for {key}{{"))))
        {
            out.add("clippy::impl_hash_borrow_with_str_and_bytes", "the semantics of `Borrow<T>` around `Hash` can't be satisfied when both `Borrow<str>` and `Borrow<[u8]>` are implemented",r);
        }
        if word(i, "impl")
            && let Some(t) = child(i, N::Type)
        {
            if src(t) == "Iterator"
                && let Some(dst) = i.child_nodes().filter(|s| s.kind() == N::Type).nth(1)
                && items(root).any(|def| name(def) == Some(src(dst)) && has_derive(def, "Copy").is_some())
            {
                out.add(
                    "clippy::copy_iterator",
                    "you are implementing `Iterator` on a `Copy` type",
                    i.range(),
                );
            }
            // The pinned rule wants `iter` for `&T` and `iter_mut` for `&mut T`, in `T` or in its `Deref` chain. The
            // type must stand in the file, where its inherent methods and its `Deref` can be read (arrow, sdd).
            if src(t) == "IntoIterator"
                && let Some(r) = i.child_nodes().filter(|x| x.kind() == N::Type).nth(1)
                && src(r).starts_with('&')
                && let Some(base) = child(r, N::Type).and_then(self_type)
                && items(root).any(|d| ["struct", "enum", "union"].iter().any(|k| word(d, k)) && name(d) == Some(base))
            {
                let wanted = if word(r, "mut") { "iter_mut" } else { "iter" };
                if !items(root).any(|m| {
                    word(m, "impl")
                        && m.child_nodes()
                            .filter(|x| x.kind() == N::Type)
                            .nth(usize::from(word(m, "for")))
                            .and_then(self_type)
                            == Some(base)
                        && (items(m).any(|a| name(a) == Some(wanted))
                            || (word(m, "for")
                                && child(m, N::Type).is_some_and(|x| src(x).rsplit("::").next() == Some("Deref"))))
                }) {
                    out.add(
                        "clippy::into_iter_without_iter",
                        format!("`IntoIterator` implemented for a reference type without an `{wanted}` method"),
                        i.range(),
                    );
                }
            }
            for m in items(i).filter(|m| name(*m) == Some("iter")) {
                if child(m, N::Type).is_some_and(|r| src(r).contains("::Iter<")) {
                    let key = src(t);
                    if !items(root).any(|n| src(n).contains("IntoIterator for &") && token(n, key).is_some()) {
                        out.add(
                            "clippy::iter_without_into_iter",
                            format!("`iter` method without an `IntoIterator` impl for `&{key}`"),
                            m.range(),
                        );
                    }
                } else if !word(i, "for")
                    && child(m, N::Type).map(src).is_none_or(|r| {
                        // A shared reference and these standard types never implement `Iterator`.
                        r.starts_with('&') && !r.starts_with("&mut")
                            || matches!(
                                r.split('<').next(),
                                Some(
                                    "()" | "bool"
                                        | "char"
                                        | "u8"
                                        | "u16"
                                        | "u32"
                                        | "u64"
                                        | "u128"
                                        | "usize"
                                        | "i8"
                                        | "i16"
                                        | "i32"
                                        | "i64"
                                        | "i128"
                                        | "isize"
                                        | "f32"
                                        | "f64"
                                        | "String"
                                        | "Vec"
                                        | "Option"
                                        | "Result"
                                )
                            )
                    })
                {
                    out.add(
                        "clippy::iter_not_returning_iterator",
                        "this method is named `iter` but its return type does not implement `Iterator`",
                        signature(m),
                    );
                }
            }
        }
        if !function(i) {
            continue;
        }
        for p in params(i).filter(|_| top) {
            if let Some(t) =
                nodes(p, N::Type).find(|x| src(*x).starts_with("HashMap<") && src(*x).matches(',').count() == 1)
            {
                if child(i, N::Visibility).is_some() {
                    out.add(
                        "clippy::implicit_hasher",
                        "parameter of type `HashMap` should be generalized over different hashers",
                        t.range(),
                    );
                }
                if let Some(key) = first(p) {
                    for e in nodes(i, N::Expression)
                        .filter(|e| src(*e).starts_with("for ") && src(*e).contains(&format!(" in {} ", src(key))))
                    {
                        out.add(
                            "clippy::iter_over_hash_type",
                            "iteration over unordered hash-based type",
                            e.range(),
                        );
                    }
                }
            }
        }
        let Some(b) = child(i, N::Block) else { continue };
        for seq in b.child_nodes().collect::<Vec<_>>().windows(3) {
            // `BuildHasher::hash_one` is stable since Rust 1.71 (dashmap, ordered-multimap).
            if minor >= 71
                && let Some((p, v)) = binding(seq[0])
                && let Some(builder) = method(v, "build_hasher")
                && let Some(key) = one(seq[1]).and_then(|x| method(x, "hash"))
                && let Some(z) = one(seq[2])
                && let Some(h) = method(z, "finish")
                && src(p).strip_prefix("mut ") == Some(src(h))
                && src(seq[1]).contains(&format!("&mut {}", src(h)))
            {
                out.add(
                    "clippy::manual_hash_one",
                    "manual implementation of `BuildHasher::hash_one`",
                    z.range(),
                )
                .parts(
                    MACHINE,
                    vec![
                        (seq[0].range(), String::new()),
                        (seq[1].range(), String::new()),
                        (z.range(), format!("{}.hash_one(&{})", src(builder), src(key))),
                    ],
                );
            }
        }
        for (p, v) in b.child_nodes().filter_map(binding) {
            if method(v, "peekable").is_some()
                && let Some(k) = src(p).strip_prefix("mut ")
                && !src(b).contains(&format!("{k}.peek"))
                && let Some(r) = token(p, k)
            {
                out.add(
                    "clippy::unused_peekable",
                    "`peek` never called on `Peekable` iterator",
                    r,
                );
            }
        }
        for n in b.descendants() {
            if n.kind() == N::Postfix
                && let Some(t) = src(n)
                    .strip_prefix("std::iter::Empty::")
                    .and_then(|s| s.strip_suffix("::default()"))
            {
                out.add(
                    "clippy::default_instead_of_iter_empty",
                    "`std::iter::empty()` is the more idiomatic way",
                    n.range(),
                )
                .replace(MACHINE, format!("std::iter::empty::{t}()"));
            }
            if let Some(r) = method(n, "count") {
                if src(r).ends_with("..)") {
                    out.add("clippy::infinite_iter", "infinite iteration detected", n.range());
                }
                if method(r, "take_while").is_some_and(|s| src(s).ends_with("..)")) {
                    out.add(
                        "clippy::maybe_infinite_iter",
                        "possible infinite iteration detected",
                        n.range(),
                    );
                }
            }
            if n.kind() == N::Statement
                && let Some(call) = one(n)
                && let Some(r) = method(call, "for_each")
                && let Some(receiver) = method(r, "iter")
                // The pinned driver skips a longer chain such as `v.field.iter()` or `v.f().iter()`.
                && (receiver.kind() == N::Path
                    || receiver.kind() == N::Aggregate && src(receiver).starts_with('[')
                    || receiver.kind() == N::Postfix
                        && src(receiver).ends_with(')')
                        && first(receiver).is_some_and(|p| p.kind() == N::Path))
                // The pinned rule needs a closure (vsimd: `for_each(&mut f)`) and a standard receiver type with
                // `iter`. `self` is a type of the crate (ron).
                && src(receiver) != "self"
                && arg(call).is_some_and(|c| closure(c) && !child(c, N::Block).is_some_and(|b| word(b, "unsafe")))
            {
                let hit = out.add("clippy::needless_for_each", "needless use of `for_each`", n.range());
                if let Some(c) = arg(call)
                    && src(c).starts_with('|')
                    && let Some(param) = child(c, N::Parameter)
                    && identifier(param)
                    && let Some(body) = child(c, N::Block)
                    && ty(i, src(receiver)).is_some_and(|t| t.starts_with("Vec<") || t.starts_with("&["))
                    && nodes(n, N::Attribute).next().is_none()
                    && !body
                        .tokens()
                        .any(|(_, range)| matches!(slice(body, range), "return" | "?" | "break" | "continue"))
                {
                    hit.replace(REVIEW, format!("for {} in {} {}", src(param), src(r), src(body)));
                }
            }
        }
    }
}

// The variant that a receiver of `map_or` holds: `Some` for an `Option`, `Ok` for a `Result`, and an empty name for
// another stated type, which has its own `map_or`. A local, a field, a call of a function of the file and a standard
// method show it, also through an adapter such as `as_ref`. `next` and `peek` of a parser can return a `Result`.
fn variant_of<'a>(d: &rsc_analysis::Declared<'a>, recv: Node<'a>) -> Option<&'static str> {
    if let Some(rsc_analysis::Type::Stated(t)) = d.ty(recv) {
        let t = target(t).map_or(t, |(t, _)| t);
        return match t.split('<').next()?.rsplit("::").next()?.trim() {
            "Option" => Some("Some"),
            "Result" => Some("Ok"),
            _ => Some(""),
        };
    }
    let count = recv.child_nodes().count().saturating_sub(1);
    match (method_name(recv)?, count) {
        ("as_ref" | "as_mut" | "as_deref" | "as_deref_mut" | "copied" | "cloned", 0) => {
            variant_of(d, recv.method_receiver()?).filter(|v| !v.is_empty())
        }
        ("ok" | "err" | "first" | "last", 0)
        | (
            "get" | "find" | "position" | "strip_prefix" | "strip_suffix" | "checked_add" | "checked_sub"
            | "checked_mul" | "checked_div",
            1,
        ) => Some("Some"),
        ("parse", 0) => Some("Ok"),
        _ => None,
    }
}

// The value of a closure body without blocks around it.
fn closure_value(c: Node<'_>) -> Option<Node<'_>> {
    let mut v = c.child_nodes().last()?;
    while v.kind() == N::Block
        && let Some(stmt) = one(v)
        && !src(stmt).ends_with(';')
        && let Some(x) = one(stmt)
    {
        v = x;
    }
    Some(v)
}

// The pinned `unnecessary_map_or` (globset, ignore, pulldown-cmark). `map_or` exists on `Option` and `Result` only.
// `map_or(false, f)` gives `is_some_and` or `is_ok_and` from Rust 1.70, and `map_or(true, f)` on an `Option` gives
// `is_none_or` from Rust 1.82. The pinned rule gives `recv == Some(y)` for `|x| x == y` when one side is the bare
// closure parameter and the other side does not use it. That edit needs the types, so it is withheld. Each other closure
// takes the method edit. A constant closure on a `Result` is another query. The edit needs the variant.
fn map_or(root: Node<'_>, minor: u32, out: &mut Output) {
    for f in functions(root) {
        let calls: Vec<_> = f.descendants().filter(|n| method_name(*n) == Some("map_or")).collect();
        if calls.is_empty() {
            continue;
        }
        let declared = rsc_analysis::Declared::of(root, f);
        for n in calls {
            let (Some(recv), Some(member)) = (n.method_receiver(), first(n)) else {
                continue;
            };
            let [def, map] = *n.child_nodes().skip(1).collect::<Vec<_>>().as_slice() else {
                continue;
            };
            let default = match src(def) {
                "false" => false,
                "true" => true,
                _ => continue,
            };
            let variant = variant_of(&declared, recv);
            let value = closure(map).then(|| closure_value(map)).flatten();
            if variant == Some("")
                || value.is_some_and(|v| matches!(src(v), "true" | "false")) && variant != Some("Some")
            {
                continue;
            }
            let param = match params(map).collect::<Vec<_>>().as_slice() {
                [p] => child(*p, N::Pattern).map(|b| src(b).trim_start_matches("mut ")),
                _ => None,
            }
            .filter(|b| b.chars().all(|c| c.is_alphanumeric() || c == '_'));
            let uses = |n: Node<'_>, b: &str| n.tokens().any(|(_, r)| slice(n, r) == b);
            let compares = value
                .and_then(|v| binary(v).filter(|_| v.kind() == N::Binary))
                .zip(param)
                .is_some_and(|([l, o, r], b)| {
                    let (left, right) = (src(l) == b, src(r) == b);
                    src(o) == if default { "!=" } else { "==" } && left != right && !uses(if left { r } else { l }, b)
                });
            let name = match (default, variant) {
                (false, Some("Some")) if minor >= 70 => "is_some_and",
                (false, Some(_)) if minor >= 70 => "is_ok_and",
                (false, None) if minor >= 70 => "",
                (true, Some("Some")) if minor >= 82 => "is_none_or",
                _ => continue,
            };
            let hit = out.add(
                "clippy::unnecessary_map_or",
                "this `map_or` can be simplified",
                n.range(),
            );
            if let Some(r) = ident(member).filter(|_| !compares && !name.is_empty()) {
                hit.parts(
                    MACHINE,
                    vec![
                        (r, name.to_owned()),
                        (def.range().start..map.range().start, String::new()),
                    ],
                );
            }
        }
    }
}

// The name of a type without its generic arguments.
fn self_type(t: Node<'_>) -> Option<&str> {
    src(t).split('<').next().map(str::trim)
}
