use super::*;
use rsc_analysis::{Ty, Typed};

/// Each way to remove an element that passes a check: the collection, the method that reads the element, the method
/// that removes it, the method that does both and the minor version of the last one.
const REMOVALS: [(&str, &str, &str, &str, u32); 4] = [
    ("Vec", "last", "pop", "pop_if", 86),
    ("VecDeque", "back", "pop_back", "pop_back_if", 93),
    ("VecDeque", "front", "pop_front", "pop_front_if", 93),
    // An unstable method. The rule reads the feature instead of a version.
    ("BinaryHeap", "peek", "pop", "pop_if", 0),
];

pub(super) const ROWS: &[Row] = &[
    Row(&["clippy::manual_retain"], Check::Body(&[Form::Binary], retained)),
    Row(&["clippy::manual_pop_if"], Check::Body(&[Form::If], removal)),
    Row(
        &["clippy::map_entry", "clippy::set_contains_or_insert"],
        Check::Node(&[Form::If], inserted),
    ),
    Row(&["clippy::assert_is_empty"], Check::Node(&[Form::Macro], asserted)),
    Row(
        &["clippy::collection_is_never_read"],
        Check::Node(&[Form::Statement], |cx, n, out| {
            if let Some((p, v)) = binding(n)
                && src(v) == "Vec::new()"
                && let Some(key) = src(p).strip_prefix("mut ")
                && let Some(f) = cx.inner
                && two_uses(f, key).is_some()
                && src(f).contains(&format!("{key}.push("))
            {
                out.add(
                    "clippy::collection_is_never_read",
                    "collection is never read",
                    n.range(),
                );
            }
        }),
    ),
    Row(
        &["clippy::zero_sized_map_values"],
        Check::Node(&[Form::Path], |_, n, out| {
            if src(n).starts_with("HashMap::<")
                && let Some(t) = src(n).strip_suffix("::new")
                && t.ends_with(",()>")
            {
                out.add(
                    "clippy::zero_sized_map_values",
                    "map with zero-sized value type",
                    n.range().start..n.range().start + t.len(),
                );
            }
        }),
    ),
    Row(
        &["clippy::same_length_and_capacity"],
        Check::Node(&[Form::Call], |_, n, out| {
            if direct_call(n, "Vec::from_raw_parts").is_some()
                && let [_, _, len, cap] = n.child_nodes().collect::<Vec<_>>().as_slice()
                && src(*len) == src(*cap)
            {
                out.add(
                    "clippy::same_length_and_capacity",
                    "usage of `Vec::from_raw_parts` with the same expression for length and capacity",
                    n.range(),
                );
            }
        }),
    ),
    Row(
        &["clippy::tuple_array_conversions"],
        Check::Node(&[Form::Aggregate], |cx, n, out| {
            let len = n.child_nodes().count();
            if let Some(key) = first(n).and_then(first).map(src)
                && len > 1
                && n.child_nodes()
                    .enumerate()
                    .all(|(i, v)| src(v) == format!("{key}[{i}]"))
                && cx
                    .inner
                    .and_then(|f| ty(f, key))
                    .is_some_and(|t| t.ends_with(&format!(";{len}]")))
            {
                out.add(
                    "clippy::tuple_array_conversions",
                    "it looks like you're trying to convert an array to a tuple",
                    n.range(),
                );
            }
        }),
    ),
];

fn inserted<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((c, b, None)) = branches(n)
        && let Some(call) = inner(b)
        && let Some(test) = arg(c).filter(|_| src(c).starts_with('!'))
        && let Some(dst) = method(call, "insert")
        && let Some(key) = arg(call)
        && arg(test).is_some_and(|k| src(k) == format!("&{}", src(key)))
    {
        let (r, k) = (src(dst), src(key));
        if method(test, "contains_key").is_some_and(|v| src(v) == r)
            && let Some(v) = call.child_nodes().nth(2)
        {
            out.add(
                "clippy::map_entry",
                "usage of `contains_key` followed by `insert` on a `HashMap`",
                n.range(),
            )
            .replace(MACHINE, format!("{r}.entry({k}).or_insert({});", src(v)));
        } else if method(test, "contains").is_some_and(|v| src(v) == r) {
            out.add(
                "clippy::set_contains_or_insert",
                "usage of `HashSet::insert` after `HashSet::contains`",
                test.range().start + r.len() + 1..test.range().end,
            );
        }
    }
}

fn asserted<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some(key) = src(n)
        .strip_prefix("assert!(")
        .and_then(|s| s.strip_suffix(".is_empty())"))
        && let Some(element) = cx
            .inner
            .and_then(|f| ty(f, key))
            .and_then(|s| s.strip_prefix("Vec<"))
            .and_then(|s| s.strip_suffix('>'))
    {
        let i = n.range().start + 6;
        out.add(
            "clippy::assert_is_empty",
            "used `assert!` to check that a value is empty",
            n.range(),
        )
        .parts(
            MACHINE,
            vec![
                (i..i, "_eq".into()),
                (i + 2..n.range().end - 1, format!("{key}, [] as [{element}; 0]")),
            ],
        );
    }
}

// The name of a plain binding, `x` or `mut x`.
fn plain(pattern: Node<'_>) -> Option<Span> {
    match bound(pattern).as_slice() {
        [(name, at)] if at.range() == pattern.range() && !word(pattern, "@") && !word(pattern, "ref") => {
            Some(name.clone())
        }
        _ => None,
    }
}

// The pattern of the only parameter of a closure, and its body.
fn predicate(n: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    let mut inputs = params(n).filter(|_| closure(n));
    let input = inputs.next().filter(|_| inputs.next().is_none())?;
    Some((child(input, N::Pattern)?, n.child_nodes().last()?))
}

fn retained<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((minor, text)) = retain(n, body.typed) {
        out.add(
            "clippy::manual_retain",
            "this expression can be written more simply using `.retain()`",
            n.range(),
        )
        .since(minor)
        .replace(MACHINE, text);
    }
}

// The minor version and the replacement of `c = c.into_iter().filter(p).collect()`, and of its forms with `iter` and
// `chars`. The collection keeps its type, so `collect` states none.
fn retain(n: Node<'_>, typed: &Typed<'_>) -> Option<(u32, String)> {
    let (left, collected) = op(n, "=").filter(|_| n.kind() == N::Binary)?;
    let outer = method(collected, "collect")
        .filter(|_| first(collected).is_some_and(|callee| child(callee, N::Generics).is_none()))?;
    let ty = typed.ty(left)?;
    let &Ty::Std(name, _) = ty.peeled() else { return None };
    let minor = match name {
        "Vec" | "VecDeque" => 0,
        "HashSet" | "HashMap" => 18,
        "String" => 26,
        "BTreeSet" | "BTreeMap" => 53,
        "BinaryHeap" => 70,
        _ => return None,
    };
    let map = matches!(name, "BTreeMap" | "HashMap");
    let (filter, start) = match method_name(outer)? {
        "filter" if name != "String" => (outer, "into_iter"),
        "copied" | "cloned" if !map && name != "String" => (outer.method_receiver()?, "iter"),
        "to_owned" if name == "String" => (outer.method_receiver()?, "chars"),
        _ => return None,
    };
    let owner = method(method(filter, "filter")?, start)?;
    let check = arg(filter)?;
    let (pattern, body) = predicate(check)?;
    if !equal::code(left, owner) {
        return None;
    }
    let pair: Vec<_> = pattern
        .child_nodes()
        .filter(|_| src(pattern).starts_with('(') && !src(pattern).contains(".."))
        .collect();
    let (left, body) = (src(left), src(body));
    let same = || format!("{left}.retain({})", src(check));
    let text = match (start, pair.as_slice()) {
        // `retain` of a map takes the key and the value apart.
        ("into_iter", [key, value]) if map => {
            let part = |p: Node<'_>| plain(p).map(|r| slice(p, r).to_owned());
            match (part(*key), part(*value)) {
                (Some(key), Some(value)) => format!("{left}.retain(|{key}, &mut {value}| {body})"),
                (Some(key), None) if src(*value) == "_" => format!("{left}.retain(|{key}, _| {body})"),
                (None, Some(value)) if src(*key) == "_" => format!("{left}.retain(|_, &mut {value}| {body})"),
                _ => return None,
            }
        }
        ("into_iter", _) => (!map).then(same)?,
        ("iter", [_, _]) => same(),
        // The items of `iter` and the input of `retain` differ by one reference.
        _ => {
            let item = child(pattern, N::Pattern).filter(|_| src(pattern).starts_with('&'))?;
            format!("{left}.retain(|{}| {body})", src(item))
        }
    };
    Some((minor, text))
}

// An `if` without `else` that checks an element of a collection and then removes it.
fn removal<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some((test, block, None)) = branches(n) else { return };
    let Some((read, name, check, block)) = checked(test, block, body.typed) else {
        return;
    };
    let Some(collection) = read.method_receiver().filter(|_| arg(read).is_none()) else {
        return;
    };
    let Some(&(owner, _, pop, both, minor)) = method_name(read).and_then(|m| REMOVALS.iter().find(|r| r.1 == m)) else {
        return;
    };
    if let Some((from, only)) = popped(block, pop)
        && equal::value(collection, from)
        && body
            .typed
            .ty(collection)
            .is_some_and(|t| matches!(t.peeled(), Ty::Std(name, _) if *name == owner))
        && (owner != "BinaryHeap" || body.krate.facts.feature("binary_heap_pop_if"))
    {
        let report = out
            .add(
                "clippy::manual_pop_if",
                format!("manual implementation of `{owner}::{both}`"),
                n.range().start..test.range().end,
            )
            .since(minor);
        if only && body.chained(n).is_none() {
            let text = format!("{}.{both}(|{name}| {});", src(collection), src(check));
            report.edit(n.range(), MACHINE, text);
        }
    }
}

// The call that reads the element, the name of the element, the check and the block that runs after it.
fn checked<'a>(test: Node<'a>, block: Node<'a>, typed: &Typed<'_>) -> Option<(Node<'a>, &'a str, Node<'a>, Node<'a>)> {
    // `let Some(x) = c.last()` with a use of `x` in the check.
    let bound = |n: Node<'a>, check: Node<'a>| {
        let pattern = child(n, N::Pattern).filter(|_| n.kind() == N::Let)?;
        let [path, element] = pattern.child_nodes().collect::<Vec<_>>().try_into().ok()?;
        let name = plain(element).filter(|_| src(path).rsplit("::").next() == Some("Some"))?;
        let locals = typed.locals();
        let used = locals
            .names(locals.at(name.start)?)
            .any(|r| check.range().contains(&r.start));
        used.then(|| Some((n.child_nodes().last()?, slice(n, name))))?
    };
    let test = bare(test);
    match test.kind() {
        N::Let => {
            let next = inner(block)?;
            let (check, yes, None) = branches(next)? else {
                return None;
            };
            let (read, name) = bound(test, check)?;
            Some((read, name, check, yes))
        }
        N::LetChain => {
            let [left, and, check] = test.child_nodes().collect::<Vec<_>>().try_into().ok()?;
            let (read, name) = bound(left, check).filter(|_| src(and) == "&&")?;
            Some((read, name, check, block))
        }
        _ => {
            let (read, closure) = match method_name(test)? {
                "is_some_and" => (test.method_receiver()?, arg(test)?),
                "unwrap_or" if arg(test).is_some_and(|v| src(v) == "false") => {
                    let mapped = test.method_receiver()?;
                    (method(mapped, "map")?, arg(mapped)?)
                }
                _ => return None,
            };
            let (pattern, check) = predicate(closure)?;
            Some((read, slice(pattern, plain(pattern)?), check, block))
        }
    }
}

// The collection of the first `c.pop().unwrap()` in a block, and whether the block holds nothing else. The code of a
// closure runs at another time.
fn popped<'a>(block: Node<'a>, pop: &str) -> Option<(Node<'a>, bool)> {
    let call = |n: Node<'a>| {
        let removed = n
            .method_receiver()
            .filter(|_| matches!(method_name(n), Some("unwrap" | "unwrap_unchecked" | "expect")))?;
        method(removed, pop).filter(|_| arg(removed).is_none())
    };
    if let Some(statement) = one(block)
        && let Some(value) = one(statement)
        && src(statement).ends_with(';')
    {
        let raw = child(value, N::Block)
            .filter(|_| value.kind() == N::Expression && word(value, "unsafe"))
            .filter(|b| one(*b).is_some_and(|s| !src(s).ends_with(';')))
            .and_then(inner);
        if let Some(from) = call(raw.unwrap_or(value)) {
            let only = src(block)
                .strip_prefix('{')
                .and_then(|t| t.strip_suffix('}'))
                .is_some_and(|t| t.trim() == src(statement));
            return Some((from, only));
        }
    }
    let mut end = 0;
    block
        .descendants_pruned(|k| k == N::Item)
        .filter(|n| {
            let outside = n.range().start >= end;
            if outside && closure(*n) {
                end = n.range().end;
            }
            outside && !closure(*n)
        })
        .find_map(call)
        .map(|from| (from, false))
}
