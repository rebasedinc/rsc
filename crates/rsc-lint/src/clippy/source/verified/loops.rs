use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    // A method and a function of an inline module have loops too.
    for f in functions(root) {
        let Some(block) = child(f, N::Block) else { continue };
        for n in block.descendants().filter(|n| n.kind() == N::Expression) {
            let Some(body) = child(n, N::Block) else { continue };
            if word(n, "for") {
                if let (Some(p), Some(v)) = (first(n), arg(n)) {
                    for_loop(f, n, p, v, body, out);
                }
            } else if word(n, "while") {
                if let Some(test) = first(n).and_then(one) {
                    while_loop(f, n, test, body, out);
                }
            } else if word(n, "loop") {
                if first(body).is_none() {
                    out.add("clippy::empty_loop", "empty `loop {}` wastes CPU cycles", n.range());
                } else if let Some(m) = inner(body)
                    && word(m, "match")
                    && m.child_nodes().last().is_some_and(|v| src(v) == "break")
                {
                    let hit = out.add(
                        "clippy::while_let_loop",
                        "this loop could be written as a `while let` loop",
                        n.range(),
                    );
                    if let Some((input, bound, action)) = option_match(m, "break")
                        && let Some(vector) = method(input, "pop")
                        && ty(f, src(vector)).is_some_and(|t| t.starts_with("Vec<"))
                        && action.kind() == N::Postfix
                        && src(n).starts_with("loop")
                        && nodes(n, N::Attribute).next().is_none()
                    {
                        hit.replace(
                            REVIEW,
                            format!("while let Some({}) = {} {{ {}; }}", src(bound), src(input), src(action)),
                        );
                    }
                } else if child(f, N::Type).is_none()
                    && !body
                        .descendants()
                        .any(|v| v.kind() == N::Expression && (word(v, "break") || word(v, "return")))
                {
                    let start = f.range().start;
                    let pos = start + slice(f, start..block.range().start).trim_end().len();
                    out.add("clippy::infinite_loop", "infinite loop detected", n.range())
                        .edit(pos..pos, REVIEW, " -> !");
                }
            }
        }
    }
}

fn for_loop(f: Node<'_>, n: Node<'_>, p: Node<'_>, v: Node<'_>, body: Node<'_>, out: &mut Output) {
    let header = n.range().start..v.range().end;
    let (key, x) = (src(p), src(v));
    if let Some(last) = body.child_nodes().last() {
        if let Some((counter, amount)) = one(last).and_then(|s| op(s, "+="))
            && src(amount) == "1"
            && let Some(parent) = child(f, N::Block)
            && parent
                .child_nodes()
                .take_while(|s| s.range().start < n.range().start)
                .any(|s| {
                    first(s).is_some_and(|b| src(b).strip_prefix("mut ") == Some(src(counter)))
                        && arg(s).map(src) == Some("0")
                })
        {
            out.add(
                "clippy::explicit_counter_loop",
                format!("the variable `{}` is used as a loop counter", src(counter)),
                header.clone(),
            );
        }
        if src(last) == "break;" {
            out.add("clippy::never_loop", "this loop never actually loops", n.range())
                .parts(
                    UNSPECIFIED,
                    vec![
                        (header, format!("if let Some({key}) = {x}.iter().next()")),
                        (last.range(), String::new()),
                    ],
                );
        }
    }
    // Clippy needs the type of the receiver: a loop over it must give the same items.
    // The file shows that type for a parameter that is a vector or an array, or a shared reference to one or to a slice.
    // A shared reference is `Copy`, so the loop takes it as it is. Clippy gives a `&mut` receiver no finding.
    let owned = |t: &str| t.starts_with("Vec<") || t.starts_with('[');
    let receiver = v
        .method_receiver()
        .filter(|b| identifier(*b))
        .and_then(|b| Some((b, ty(f, src(b))?)));
    match method_name(v) {
        Some("iter") => {
            let prefix = receiver.and_then(|(_, t)| {
                if owned(t) {
                    Some("&")
                } else {
                    target(t).filter(|&(r, m)| !m && owned(r)).map(|_| "")
                }
            });
            if let (Some((base, _)), Some(prefix)) = (receiver, prefix) {
                out.add("clippy::explicit_iter_loop", "it is more concise to loop over references to containers instead of using explicit iteration methods",v.range()).replace(MACHINE,format!("{prefix}{}",src(base)));
            }
        }
        Some("into_iter") => {
            if let Some((base, _)) = receiver.filter(|(_, t)| owned(t)) {
                out.add(
                    "clippy::explicit_into_iter_loop",
                    "it is more concise to loop over containers instead of using explicit iteration methods",
                    v.range(),
                )
                .replace(MACHINE, src(base).to_owned());
            }
        }
        Some("next") => {
            out.add("clippy::iter_next_loop", "you are iterating over `Iterator::next()` which is an Option; this will compile but is probably not what you want",v.range());
        }
        Some("enumerate") => enumerate(p, v, body, out),
        _ => {}
    }
    if let (Some(k), Some(value)) = (first(p), arg(p))
        && src(value) == "_"
        && ty(f, x).is_some_and(|t| t.contains("Map<"))
    {
        out.add(
            "clippy::for_kv_map",
            "you seem to want to iterate on a map's keys",
            v.range(),
        )
        .parts(
            MACHINE,
            vec![(p.range(), src(k).into()), (v.range(), format!("{x}.keys()"))],
        );
    }
    if v.kind() == N::Range {
        range_loop(f, n, p, v, body, out);
    }
    if v.kind() == N::Aggregate
        && x.starts_with('[')
        && let Some(val) = one(v)
        && !word(v, ";")
    {
        out.add(
            "clippy::single_element_loop",
            "for loop over a single element",
            n.range(),
        )
        .replace(
            MACHINE,
            format!(
                "{{\n{}let {key} = {};{}",
                indent(n),
                src(val),
                src(body).trim_start_matches('{')
            ),
        );
    }
    if let Some(nested) = inner(body)
        && let Some((test, yes, None)) = branches(nested)
    {
        if test.kind() == N::Let
            && arg(test).map(src) == Some(key)
            && let Some(pattern) = first(test)
            && first(pattern).map(src) == Some("Some")
            && let Some(y) = arg(pattern)
        {
            out.add(
                "clippy::manual_flatten",
                "unnecessary `if let` since only the `Some` variant of the iterator element is used",
                n.range(),
            )
            .also(nested.range())
            .parts(
                MACHINE,
                vec![
                    (v.range(), format!("{x}.into_iter().flatten()")),
                    (p.range(), src(y).into()),
                    (body.range(), src(yes).into()),
                ],
            );
        } else if let Some(ret) = inner(yes)
            && word(ret, "return")
            && one(ret).map(src) == Some(format!("Some({key})").as_str())
            && let Some(tail) = child(f, N::Block).and_then(|b| b.child_nodes().last())
            && src(tail) == "None"
        {
            out.add(
                "clippy::manual_find",
                "manual implementation of `Iterator::find`",
                n.range().start..tail.range().end,
            )
            .replace(
                MACHINE,
                format!("{x}.iter().find(|&{key}| {}).map(|v| v as _)", src(test)),
            );
        }
    }
}

fn enumerate(p: Node<'_>, v: Node<'_>, body: Node<'_>, out: &mut Output) {
    let (Some(index), Some(value), Some(base)) = (first(p), arg(p), v.method_receiver()) else {
        return;
    };
    if src(index) == "_" {
        let suffix = base.range().end..v.range().end;
        out.add(
            "clippy::unused_enumerate_index",
            "you seem to use `.enumerate()` and immediately discard the index",
            suffix.clone(),
        )
        .parts(
            MACHINE,
            vec![
                (suffix, String::new()),
                (p.range().start..value.range().start, String::new()),
                (value.range().end..p.range().end, String::new()),
            ],
        );
    } else if let Some(s) = method(base, "chars") {
        for slice in body
            .descendants()
            .filter(|e| e.kind() == N::Postfix && first(*e).map(src) == Some(src(s)))
        {
            if let Some(i) = child(slice, N::Range).and_then(first)
                && i.text() == index.text()
            {
                out.add(
                    "clippy::char_indices_as_byte_indices",
                    "indexing into a string with a character position where a byte index is expected",
                    i.range(),
                )
                .also(index.range())
                .also(base.range().end + 1..v.range().end)
                .edit(s.range().end + 1..v.range().end, REVIEW, "char_indices()");
            }
        }
    }
}

fn range_loop(f: Node<'_>, n: Node<'_>, p: Node<'_>, v: Node<'_>, body: Node<'_>, out: &mut Output) {
    if src(v).ends_with("..") {
        let end = v.range().end;
        out.add("clippy::for_unbounded_range", "for loop on unbounded range", n.range())
            .edit(end..end, REVIEW, "=i32::MAX");
        return;
    }
    let Some((start, end)) = op(v, "..") else { return };
    for s in body.child_nodes().filter_map(one) {
        if let Some((a, _)) = op(s, "=")
            && a.text() == end.text()
        {
            out.add(
                "clippy::mut_range_bound",
                "attempt to mutate range bound within loop",
                a.range(),
            );
        }
    }
    let Some(s) = inner(body) else { return };
    if src(p) == "_"
        && let Some(dest) = method(s, "push")
        && arg(s).is_some_and(|x| x.kind() == N::Literal)
    {
        out.add(
            "clippy::same_item_push",
            "it looks like the same item is being pushed into this `Vec`",
            dest.range(),
        );
    }
    if src(start) != "0" {
        return;
    }
    let indexed =
        |node: Node<'_>| node.kind() == N::Postfix && src(node).ends_with(']') && arg(node).map(src) == Some(src(p));
    let full = method(end, "len");
    if let Some((l, r)) = op(s, "=")
        && indexed(l)
        && let Some(dest) = first(l)
    {
        if indexed(r)
            && let Some(source) = first(r)
        {
            out.add(
                "clippy::manual_memcpy",
                "it looks like you're manually copying between slices",
                n.range(),
            )
            .replace(
                UNSPECIFIED,
                format!(
                    "{}[..{}].copy_from_slice(&{}[..{}]);",
                    src(dest),
                    src(end),
                    src(source),
                    src(end)
                ),
            );
        } else if full.map(src) == Some(src(dest)) && r.kind() == N::Literal {
            out.add("clippy::manual_slice_fill", "manually filling a slice", n.range())
                .replace(MACHINE, format!("{}.fill({});", src(dest), src(r)));
        }
    }
    if let Some(base) = full
        && let Some(index) = s
            .descendants()
            .find(|v| indexed(*v) && first(*v).map(src) == Some(src(base)))
        && s.descendants()
            .filter(|v| v.kind() == N::Path && v.text() == p.text())
            .count()
            == 1
    {
        let hit = out.add(
            "clippy::needless_range_loop",
            format!("the loop variable `{}` is only used to index `{}`", src(p), src(base)),
            v.range(),
        );
        hit.also(index.range());
        if ty(f, src(base))
            .and_then(|t| t.strip_prefix("&[")?.strip_suffix(']'))
            .is_some_and(integer_type)
            && identifier(p)
            && passes(s, index)
        {
            hit.parts(
                REVIEW,
                vec![
                    (p.range(), format!("&{}", src(p))),
                    (v.range(), src(base).into()),
                    (index.range(), src(p).into()),
                ],
            );
        }
    }
}

fn while_loop(f: Node<'_>, n: Node<'_>, test: Node<'_>, body: Node<'_>, out: &mut Output) {
    let header = n.range().start..test.range().end;
    if test.kind() == N::Let
        && let (Some(p), Some(it)) = (first(test), arg(test).and_then(|v| method(v, "next")))
        && first(p).map(src) == Some("Some")
        && let Some(v) = arg(p)
        // A body that uses the iterator cannot stand in a `for` loop, which holds the iterator.
        && it
            .tokens()
            .next()
            .is_some_and(|(_, r)| occurrences(body, slice(it, r)).next().is_none())
    {
        let hit = out.add(
            "clippy::while_let_on_iterator",
            "this loop could be written as a `for` loop",
            header,
        );
        // Clippy borrows an iterator that is a field, that has a `&mut` type or that the function uses after
        // the loop. Inside another loop that use depends on the flow, so the edit stays withheld there.
        let key = it.tokens().next().map_or("", |(_, r)| slice(it, r));
        let outer = ancestors(f, n)
            .into_iter()
            .any(|a| closure(a) || a.kind() == N::Expression && ["loop", "while", "for"].iter().any(|w| word(a, w)));
        if !outer {
            let later = occurrences(f, key).any(|r| r.start >= n.range().end);
            let borrowed = later || !identifier(it) || ty(f, key).is_some_and(|t| t.starts_with("&mut"));
            let by_ref = if borrowed { ".by_ref()" } else { "" };
            hit.replace(MACHINE, format!("for {} in {}{by_ref}", src(v), src(it)));
        }
    } else if test.kind() == N::Path
        && ty(f, src(test)) == Some("bool")
        && !body
            .descendants()
            .any(|n| n.kind() == N::Path && n.text() == test.text())
    {
        out.add(
            "clippy::while_immutable_condition",
            "variables in the condition are not mutated in the loop body",
            test.range(),
        );
    } else if let Some([a, _, _]) = binary(test)
        && matches!(ty(f, src(a)), Some("f32" | "f64"))
    {
        out.add("clippy::while_float", "while condition comparing floats", test.range());
    } else if let Some(v) = src(test).strip_prefix('!').and_then(|s| s.strip_suffix(".is_empty()"))
        && let Some(s) = first(body)
        && let Some(p) = child(s, N::Pattern)
        && let Some(pop) = arg(s).and_then(|a| method(a, "unwrap"))
        && method(pop, "pop").map(src) == Some(v)
    {
        out.add(
            "clippy::manual_while_let_some",
            "you seem to be trying to pop elements from a `Vec` in a loop",
            s.range(),
        )
        .parts(
            MACHINE,
            vec![
                (header, format!("while let Some({}) = {}", src(p), src(pop))),
                (s.range(), String::new()),
            ],
        );
    } else if let Some(flag) = method(test, "load")
        && first(body).is_none()
        && child(f, N::Block).is_some_and(|block| {
            block.child_nodes().any(|s| {
                first(s).map(src) == Some(src(flag)) && arg(s).is_some_and(|a| src(a).starts_with("AtomicBool::new("))
            })
        })
    {
        out.add(
            "clippy::missing_spin_loop",
            "busy-waiting loop should at least have a spin loop hint",
            body.range(),
        )
        .replace(MACHINE, "{ std::hint::spin_loop() }");
    }
}
