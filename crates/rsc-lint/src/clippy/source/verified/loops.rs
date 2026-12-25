use rsc_analysis::{Ty, Typed};

use super::copies::Copies;
use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, exports: Exports<'_>) {
    let mut types = Inferred::new(exports);
    // A method and a function of an inline module have loops too.
    for f in functions(root) {
        let Some(block) = child(f, N::Block) else { continue };
        for n in block.descendants().filter(|n| n.kind() == N::Expression) {
            let Some(body) = child(n, N::Block) else { continue };
            if word(n, "for") {
                // The innermost function item that holds the loop gives its types.
                let own = holder(f, n.range().start).unwrap_or(f);
                let typed = types.of(own);
                if let (Some(p), Some(v)) = (first(n), arg(n)) {
                    for_loop(f, n, (p, v), body, typed, exports, out);
                }
                // The pinned driver tries the copy first, and a copy ends the rules on the index.
                if let Some(typed) = typed
                    && super::copies::check(own, n, typed, out) == Copies::No
                {
                    super::ranges::check(typed, own, n, out);
                }
            } else if word(n, "while") {
                if let Some(test) = first(n).and_then(one) {
                    while_loop((root, f, n), test, body, exports, out);
                }
            } else if word(n, "loop") {
                let whole = looped(f, n).0;
                if first(body).is_none() {
                    // A panic handler can only wait.
                    let handler = holder(f, n.range().start).is_some_and(|g| {
                        g.child_nodes()
                            .any(|a| a.kind() == N::Attribute && token(a, "panic_handler").is_some())
                    });
                    if !handler {
                        out.add("clippy::empty_loop", "empty `loop {}` wastes CPU cycles", whole);
                    }
                } else if let Some(m) = inner(body)
                    && word(m, "match")
                    && let [_, _, _, other, exit] = m.child_nodes().collect::<Vec<_>>()[..]
                    && src(exit) == "break"
                    // The pinned driver needs two arms without a guard. The pattern of the `break` arm must match
                    // each value that the other arm leaves: `_`, a binding, `None` or `Poll::Pending`.
                    && token(m, "if").is_none()
                    && (matches!(src(other), "_" | "None" | "Poll::Pending" | "std::task::Poll::Pending")
                        || identifier(other) && src(other).starts_with(|c: char| c.is_lowercase()))
                {
                    let hit = out.add(
                        "clippy::while_let_loop",
                        "this loop could be written as a `while let` loop",
                        whole,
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
                    out.add("clippy::infinite_loop", "infinite loop detected", whole)
                        .edit(pos..pos, REVIEW, " -> !");
                }
            }
        }
    }
}

// Whether a value is an iterator, by its type, by a trait that the type states or by the standard method that gives it.
// `dbg!` gives its argument.
fn iterates(n: Node<'_>, typed: Option<&Typed<'_, '_>>, exports: Exports<'_>) -> bool {
    let named = |path: &String| {
        let name = path
            .strip_prefix("std::iter::")
            .or_else(|| path.strip_prefix("core::iter::"));
        matches!(name, Some("Iterator" | "DoubleEndedIterator" | "ExactSizeIterator"))
    };
    match typed.and_then(|t| t.ty(n)) {
        Some(ty @ Ty::Local(..)) => exports.types.is_some_and(|t| t.implements(&ty, "iter::Iterator")),
        Some(ty) if ty.items().is_some() => true,
        _ if typed.is_some_and(|t| t.traits(n).iter().any(named)) => true,
        Some(_) => false,
        None if called(n) == Some("dbg") => {
            let value = child(n, N::TokenTree).and_then(one);
            value.is_some_and(|v| iterates(v, typed, exports))
        }
        None => method_name(n).is_some_and(sequence),
    }
}

fn for_loop(
    f: Node<'_>,
    n: Node<'_>,
    (p, v): (Node<'_>, Node<'_>),
    body: Node<'_>,
    typed: Option<&Typed<'_, '_>>,
    exports: Exports<'_>,
    out: &mut Output,
) {
    let header = n.range().start..v.range().end;
    let (key, x) = (src(p), src(v));
    if let Some(last) = body.child_nodes().last() {
        // A `continue` starts the next pass, so the loop can loop.
        if src(last) == "break;" && !continues(body) {
            let hit = out.add("clippy::never_loop", "this loop never actually loops", n.range());
            if let Some(items) = iterated(f, v) {
                hit.parts(
                    UNSPECIFIED,
                    vec![
                        (header, format!("if let Some({key}) = {items}.next()")),
                        (last.range(), String::new()),
                    ],
                );
            }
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
            if let (Some((base, t)), Some(prefix)) = (receiver, prefix) {
                // `for` takes an array itself from Rust 1.53, and a reference to one of more than 32 elements from 1.47.
                let count = target(t)
                    .map_or(t, |(r, _)| r)
                    .strip_suffix(']')
                    .and_then(|t| Some(t.rsplit_once(';')?.1));
                let since = match count.filter(|n| !n.contains(']')) {
                    Some(_) if prefix == "&" => 53,
                    Some(n) if n.trim().parse::<u64>().is_ok_and(|n| n <= 32) => 0,
                    Some(_) => 47,
                    None => 0,
                };
                out.add(
                    "clippy::explicit_iter_loop",
                    "it is more concise to loop over references to containers instead of using explicit iteration methods",
                    v.range(),
                )
                .since(since)
                .replace(MACHINE, format!("{prefix}{}", src(base)));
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
        Some("next") if v.method_receiver().is_some_and(|r| iterates(r, typed, exports)) => {
            out.add(
                "clippy::iter_next_loop",
                "you are iterating over `Iterator::next()` which is an Option; this will compile but is probably not what you want",
                v.range(),
            );
        }
        Some("enumerate") if v.method_receiver().is_some_and(|r| iterates(r, typed, exports)) => {
            enumerate(p, v, body, out)
        }
        _ => {}
    }
    // The pinned driver needs a reference to a `HashMap` or a `BTreeMap`. The pattern `(_, v)` keeps the values.
    let kept = match (first(p), arg(p)) {
        (Some(k), Some(value)) if src(k) == "_" => Some((value, "value")),
        (Some(k), Some(value)) if src(value) == "_" => Some((k, "key")),
        _ => None,
    };
    if let Some((kept, kind)) = kept
        && let Some((map, unique)) = ty(f, x).and_then(target)
        && ["HashMap<", "BTreeMap<"]
            .iter()
            .any(|m| map.trim_start_matches("std::collections::").starts_with(m))
    {
        let suffix = if unique && kind == "value" { "_mut" } else { "" };
        out.add(
            "clippy::for_kv_map",
            format!("you seem to want to iterate on a map's {kind}s"),
            v.range(),
        )
        .parts(
            MACHINE,
            vec![
                (p.range(), src(kept).into()),
                (v.range(), format!("{x}.{kind}s{suffix}()")),
            ],
        );
    }
    if v.kind() == N::Range {
        range_loop(f, n, p, v, body, out);
    }
    // The pinned driver needs Rust 2021 for a bare array, a body that is not empty and no `break` or `continue`.
    if v.kind() == N::Aggregate
        && x.starts_with('[')
        && let Some(val) = one(v)
        && !word(v, ";")
        && v.edition() >= rsc_syntax::Edition::E2021
        && first(body).is_some()
        && !body
            .descendants()
            .any(|c| c.kind() == N::Expression && (word(c, "break") || word(c, "continue")))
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
        && test.kind() == N::Let
            && arg(test).map(src) == Some(key)
            && let Some(pattern) = first(test)
            && first(pattern).map(src) == Some("Some")
            && let Some(y) = arg(pattern)
            // The pinned driver needs an inner pattern that matches each value and no use of the element in the body.
            && (src(y) == "_" || identifier(y) && src(y).starts_with(|c: char| c.is_lowercase() || c == '_'))
            && !super::options::mentions(yes, key)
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
    }
    find(f, n, (p, v), body, typed, out);
}

// The pinned `manual_find`: the last loop of a function before its final `None` gives the first item with a property.
fn find(
    f: Node<'_>,
    n: Node<'_>,
    (p, v): (Node<'_>, Node<'_>),
    body: Node<'_>,
    typed: Option<&Typed<'_, '_>>,
    out: &mut Output,
) {
    let mut only = body;
    while only.kind() == N::Block {
        let Some(next) = inner(only) else { return };
        only = next;
    }
    let Some((test, yes, None)) = branches(only) else {
        return;
    };
    let given = one(yes).filter(|s| src(*s).ends_with(';')).and_then(returned);
    let Some(given) = given.filter(|g| src(*g).ends_with(')')) else {
        return;
    };
    let (Some(constructor), Some(item), None) = (first(given), arg(given), given.child_nodes().nth(2)) else {
        return;
    };
    let variant = |path: Node<'_>, name| match typed {
        Some(typed) => typed.variant(path) == Some(name),
        None => src(path) == name,
    };
    let bindings = bound(p);
    let [(name, holder)] = bindings.as_slice() else { return };
    if test.kind() == N::Let
        || !variant(constructor, "Some")
        || word(*holder, "mut")
        || word(*holder, "ref")
        || src(bare(item)) != slice(p, name.clone())
        || interrupted(test)
    {
        return;
    }
    let chain = ancestors(f, n);
    let [.., outer, block, statement] = chain.as_slice() else {
        return;
    };
    let whole = function(*outer) || outer.kind() == N::Expression && word(*outer, "|");
    if !whole || word(*outer, "async") || block.kind() != N::Block {
        return;
    }
    let mut rest = block
        .child_nodes()
        .filter(|s| s.range().start > statement.range().start);
    let (Some(end), None) = (rest.next(), rest.next()) else {
        return;
    };
    let last = if src(end).ends_with(';') {
        returned(end)
    } else {
        one(end).map(bare)
    };
    if !last.is_some_and(|l| variant(l, "None")) {
        return;
    }
    let hit = out.add(
        "clippy::manual_find",
        "manual implementation of `Iterator::find`",
        looped(f, n).0.start..end.range().end,
    );
    // The edit needs the iterator, the type of the item and whether the compiler adjusts the item in `Some(..)`.
    let Some(typed) = typed else { return };
    let (Some(items), Some(ty), Some(adjusted)) =
        (super::copies::iterator(v, typed), typed.ty(item), typed.coerces(item))
    else {
        return;
    };
    let reference = word(p, "&") && child(p, N::Pattern).is_some_and(|q| q.range() == holder.range());
    if !certain(&ty) || reference && word(p, "mut") {
        return;
    }
    let (item, test) = (src(item), src(test));
    let map = if reference || p.range() == holder.range() {
        String::new()
    } else {
        format!(".map(|{}| {item})", src(p))
    };
    let (mode, found) = match (typed.copy(&ty), reference) {
        (true, true) => (MACHINE, format!(".find(|&&{item}| {test}).copied()")),
        (true, false) => (MACHINE, format!(".find(|&{item}| {test})")),
        (false, _) => (REVIEW, format!(".find(|{item}| {test})")),
    };
    let cast = if adjusted { ".map(|v| v as _)" } else { "" };
    hit.replace(mode, format!("{items}{map}{found}{cast}"));
}

// The value of a statement `return value;`.
fn returned(statement: Node<'_>) -> Option<Node<'_>> {
    one(statement).filter(|r| word(*r, "return")).and_then(one).map(bare)
}

// The pinned `contains_return_break_continue_macro`. The compiler writes `?`, `.await`, a range and a loop as macros.
fn interrupted(n: Node<'_>) -> bool {
    let exit = |w: &&str| word(n, w);
    match n.kind() {
        N::Item => false,
        N::Range | N::TokenTree => true,
        N::Expression if word(n, "|") || word(n, "async") => false,
        N::Expression if ["return", "break", "continue", "for", "while"].iter().any(exit) => true,
        N::Postfix if src(n).ends_with('?') || word(n, "await") => true,
        _ => n.child_nodes().any(interrupted),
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
    if let Some(start) = src(v).strip_suffix("..") {
        // The pinned driver takes a loop that a pass can leave as finite. The edit names the type of the start.
        if !finite(body) {
            let hit = out.add("clippy::for_unbounded_range", "for loop on unbounded range", n.range());
            let suffix = start.trim_start_matches(|c: char| c.is_ascii_digit() || c == '_');
            let typ = if start.starts_with('\'') {
                Some("char")
            } else {
                Some(suffix).filter(|t| integer_type(t))
            };
            if let Some(typ) = typ.or_else(|| ty(f, start).filter(|t| integer_type(t) || *t == "char")) {
                let end = v.range().end;
                hit.edit(end..end, REVIEW, format!("={typ}::MAX"));
            }
        }
        return;
    }
    let Some((_, end)) = op(v, "..") else { return };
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
    // The pinned rule needs a `Vec`: a local that a `let` creates as one, or a parameter of that type. `String`
    // has a `push` method too.
    let vector = |dest: Node<'_>| {
        ty(f, src(dest)).is_some_and(|t| t.trim_start_matches("&mut ").starts_with("Vec<"))
            || nodes(f, N::Statement).any(|st| {
                binding(st).is_some_and(|(k, v)| {
                    let init = src(v);
                    let made = child(st, N::Type).map_or(init, src);
                    src(k).trim_start_matches("mut ") == src(dest)
                        && ["Vec<", "Vec::", "vec!"].iter().any(|p| made.starts_with(p))
                })
            })
    };
    if src(p) == "_"
        && let Some(dest) = method(s, "push")
        && arg(s).is_some_and(|x| x.kind() == N::Literal)
        && vector(dest)
    {
        out.add(
            "clippy::same_item_push",
            "it looks like the same item is being pushed into this `Vec`",
            dest.range(),
        );
    }
}

// The pinned rule needs `Iterator::next`. The syntax shows it for a stated `impl` or `dyn` iterator or a standard
// iterator type, or for a local whose value ends in a standard method that returns one. A type with an inherent `next`
// gets no finding (aho-corasick, git2, html5ever).
fn iterator(d: &rsc_analysis::Declared<'_>, it: Node<'_>) -> bool {
    if let Some(rsc_analysis::Type::Stated(t)) = d.ty(it) {
        let t = target(t).map_or(t, |(r, _)| r);
        let path = t.split('<').next().unwrap_or(t).trim();
        let bound = t
            .strip_prefix("impl ")
            .or_else(|| t.strip_prefix("dyn "))
            .map(str::trim_start);
        return bound.is_some_and(|b| {
            ["Iterator", "DoubleEndedIterator", "ExactSizeIterator"]
                .iter()
                .any(|i| b.starts_with(i))
        }) || matches!(
            path.rsplit("::").next(),
            Some(
                "Iter"
                    | "IterMut"
                    | "IntoIter"
                    | "Chars"
                    | "CharIndices"
                    | "Bytes"
                    | "Lines"
                    | "SplitWhitespace"
                    | "Peekable"
                    | "Enumerate"
                    | "Rev"
                    | "Drain"
                    | "Keys"
                    | "Values"
            )
        );
    }
    let locals = d.locals();
    !locals.partial()
        && locals
            .at(it.range().start)
            .and_then(|i| d.node(locals.get(i)?.value.as_ref()?))
            .and_then(rsc_analysis::method_name)
            .is_some_and(sequence)
}

// A standard method whose result is an iterator.
fn sequence(name: &str) -> bool {
    matches!(
        name,
        "iter"
            | "iter_mut"
            | "into_iter"
            | "chars"
            | "char_indices"
            | "bytes"
            | "lines"
            | "split_whitespace"
            | "peekable"
            | "enumerate"
            | "rev"
            | "drain"
    )
}

// A binding, `_`, or a tuple or a reference of them always matches (sysinfo: `Some(Ok(line))`).
fn irrefutable(p: Node<'_>) -> bool {
    p.tokens().all(|(k, r)| match k {
        Kind::Ident => slice(p, r).starts_with(|c: char| c.is_lowercase() || c == '_'),
        Kind::Keyword => matches!(slice(p, r), "mut" | "ref"),
        Kind::Punct(b'(' | b')' | b',' | b'&' | b'_')
        | Kind::Whitespace
        | Kind::LineComment(_)
        | Kind::BlockComment(_) => true,
        _ => false,
    })
}

fn while_loop<'a>(
    (root, f, n): (Node<'a>, Node<'a>, Node<'a>),
    test: Node<'a>,
    body: Node<'a>,
    exports: Exports<'_>,
    out: &mut Output,
) {
    let header = n.range().start..test.range().end;
    if test.kind() == N::Let
        && let (Some(p), Some(next)) = (first(test), arg(test))
        && let Some(it) = method(next, "next")
        // `Iterator::next` takes no argument. The pinned rule needs a local or a field as the iterator.
        && src(next).ends_with("()")
        && place(it)
        && first(p).map(src) == Some("Some")
        && let Some(v) = arg(p)
        && irrefutable(v)
        // A body that uses the iterator cannot stand in a `for` loop, which holds the iterator.
        && it
            .tokens()
            .next()
            .is_some_and(|(_, r)| occurrences(body, slice(it, r)).next().is_none())
        && iterator(&exports.declared(root, f), it)
    {
        let hit = out.add(
            "clippy::while_let_on_iterator",
            "this loop could be written as a `for` loop",
            header,
        );
        // Clippy borrows an iterator that is a field, that has a `&mut` type or that the function uses after
        // the loop. Inside another loop that use depends on the flow, so the edit stays withheld there.
        let key = it.tokens().next().map_or("", |(_, r)| slice(it, r));
        let outer = ancestors(f, n).into_iter().any(|a| closure(a) || looping(a));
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

fn looping(n: Node<'_>) -> bool {
    n.kind() == N::Expression && ["loop", "while", "for"].iter().any(|w| word(n, w))
}
fn labeled(n: Node<'_>) -> bool {
    n.tokens().any(|(k, _)| matches!(k, Kind::Lifetime | Kind::RawLifetime))
}
fn within(spans: &[Span], n: Node<'_>) -> bool {
    spans
        .iter()
        .any(|r| r.start < n.range().start && n.range().end <= r.end)
}
// The ranges of each closure and each inner loop of a loop body.
fn nested(body: Node<'_>) -> (Vec<Span>, Vec<Span>) {
    let ranges = |keep: fn(Node<'_>) -> bool| body.descendants().filter(|n| keep(*n)).map(|n| n.range()).collect();
    (ranges(closure), ranges(looping))
}
// Whether a pass can start the next one: a `continue` outside each inner loop and closure, or a labeled one.
fn continues(body: Node<'_>) -> bool {
    let (closures, loops) = nested(body);
    body.descendants()
        .filter(|c| c.kind() == N::Expression && word(*c, "continue") && !within(&closures, *c))
        .any(|c| labeled(c) || !within(&loops, c))
}
// The pinned `LoopVisitor` takes a loop as finite when a pass can leave it: a `break` outside each inner loop,
// a labeled `break` or `continue`, a `return`, a `?` or a call that never returns. A closure keeps its exits.
// A macro other than a print or a format can hold each of them, so the check takes it as an exit too.
fn finite(body: Node<'_>) -> bool {
    let (closures, loops) = nested(body);
    let plain = [
        "print", "println", "eprint", "eprintln", "format", "write", "writeln", "vec", "dbg", "matches",
    ];
    let diverging = ["exit", "abort", "panic_any", "resume_unwind"];
    body.descendants()
        .filter(|c| !within(&closures, *c))
        .any(|c| match c.kind() {
            N::Expression if word(c, "break") => labeled(c) || !within(&loops, c),
            N::Expression if word(c, "continue") => labeled(c),
            N::Expression if word(c, "return") => true,
            N::Expression => called(c).is_some_and(|m| !plain.contains(&m)),
            N::Postfix => {
                src(c).ends_with('?')
                    || first(c).is_some_and(|p| {
                        p.kind() == N::Path && src(p).rsplit("::").next().is_some_and(|f| diverging.contains(&f))
                    })
            }
            _ => false,
        })
}
// The iterator that a loop makes of a parameter, as the pinned `make_iterator_snippet` writes it.
// A reference to a standard collection gives `iter` or `iter_mut`, and an owned vector or array gives `into_iter`.
// Each other value needs its type.
fn iterated(f: Node<'_>, v: Node<'_>) -> Option<String> {
    let (x, t) = (src(v), ty(f, src(v))?);
    let collection = |t: &str| {
        t.starts_with('[')
            || ["Vec<", "VecDeque<", "HashMap<", "HashSet<", "BTreeMap<", "BTreeSet<"]
                .iter()
                .any(|c| t.trim_start_matches("std::collections::").starts_with(c))
    };
    match target(t) {
        Some((inner, unique)) if collection(inner) => {
            Some(format!("{x}.{}()", if unique { "iter_mut" } else { "iter" }))
        }
        None if t.starts_with("Vec<") || t.starts_with('[') => Some(format!("{x}.into_iter()")),
        _ => None,
    }
}
