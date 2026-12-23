use super::*;
use rsc_analysis::{INTEGERS, Ty};
use rsc_syntax::{Base, Literal};
use std::collections::HashMap;

const SINGLE_RANGE: &str = "clippy::single_range_in_vec_init";

pub(super) fn run(root: Node<'_>, out: &mut Output, exports: Exports<'_>) {
    ranges(root, exports, out);
    // A method and a function of an inline module hold values too.
    for item in functions(root) {
        let Some(block) = child(item, N::Block) else { continue };
        let mut body = block.children().filter_map(|part| match part {
            Element::Node(n) => Some(n),
            Element::Token(..) => None,
        });
        let mut edits = HashMap::new();
        let mut reserve: Option<(Option<&str>, Report)> = None;
        let mut checked = 0;
        while let Some(s) = body.next() {
            if s.range().start < checked {
                continue;
            }
            // A reserve sequence finishes at the next unrelated statement, after its local checks.
            let pending = reserve.take_if(|(_, r)| r.finding.range.end <= s.range().start);
            if let Some(p) = child(s, N::Pattern)
                && let Some(init) = s.child_nodes().last()
            {
                if let Some(key) = src(p).strip_prefix("mut ") {
                    checked = sequence(s, key, init, body.clone(), &mut edits, &mut reserve, out).unwrap_or_default();
                }
                if child(s, N::Type).is_some_and(|t| src(t).starts_with("Box<"))
                    && src(init) == "Box::new(String::new())"
                {
                    out.add("clippy::box_default", "`Box::new(_)` of default value", init.range())
                        .replace(MACHINE, "Box::default()");
                }
            }
            if let Some(entry) = pending {
                record(entry, &mut edits, out);
            }
            // A checked literal initializer and its calls contain no nested work.
            if s.range().start < checked {
                continue;
            }
            // A later read can expose capacity. Cancel the edit even for a raw name or a macro argument.
            if !edits.is_empty() {
                for (kind, span) in s.tokens() {
                    if matches!(kind, Kind::Ident | Kind::RawIdent) {
                        edits.remove(symbol(slice(s, span)));
                    }
                }
            }
            for n in s.descendants() {
                match n.kind() {
                    N::Postfix => call(root, item, n, exports, out),
                    N::Binary => {
                        if let Some((a, b)) = op(n, "=")
                            && ty(item, src(a)).is_some_and(|t| t.starts_with("Box<"))
                            && first(b).is_some_and(|v| src(v) == "Box::new")
                            && let Some(v) = arg(b)
                        {
                            out.add("clippy::replace_box", "creating a new box", n.range())
                                .replace(MACHINE, format!("*{} = {}", src(a), src(v)));
                        }
                    }
                    N::Expression if src(n).starts_with("vec![") => vector(root, n, s, out),
                    _ => {}
                }
            }
        }
        if let Some(entry) = reserve {
            record(entry, &mut edits, out);
        }
        if !edits.is_empty() {
            replacements(block, edits, out);
        }
    }
}

fn record<'a>((key, hit): (Option<&'a str>, Report), edits: &mut HashMap<&'a str, usize>, out: &mut Output) {
    if let Some(name) = key {
        edits.insert(symbol(name), out.0.len());
    }
    out.0.push(hit);
}

// Construct text only for vectors with no later use. Consume each matching run once.
fn replacements(block: Node<'_>, mut edits: HashMap<&str, usize>, out: &mut Output) {
    let mut body = block.child_nodes().peekable();
    while let Some(s) = body.next() {
        let Some(key) = child(s, N::Pattern).and_then(|p| src(p).strip_prefix("mut ")) else {
            continue;
        };
        let Some(&i) = edits.get(symbol(key)) else { continue };
        let hit = &mut out.0[i];
        if s.range().start != hit.finding.range.start {
            continue;
        }
        edits.remove(symbol(key));
        let value = |stmt| one(stmt).and_then(arg).map(src).expect("verified vector argument");
        let mut calls = std::iter::from_fn(|| body.next_if(|n| n.range().end <= hit.finding.range.end));
        let first = value(calls.next().expect("first vector call"));
        let text = if hit.finding.rule == "clippy::vec_init_then_push" {
            let mut text = format!("let {key} = Vec::from([{first}");
            for call in calls {
                text.push_str(", ");
                text.push_str(value(call));
            }
            text.push_str("]);");
            text
        } else {
            let path = src(s.child_nodes().last().expect("initializer"))
                .strip_suffix("::new()")
                .expect("constructor");
            format!("let {key} = {path}::with_capacity({first});")
        };
        hit.replace(REVIEW, text);
        if edits.is_empty() {
            break;
        }
    }
}

// The methods of `Vec` that take `&mut self`.
const MUTATING: &[&str] = &[
    "append",
    "clear",
    "dedup",
    "drain",
    "extend",
    "extend_from_slice",
    "first_mut",
    "get_mut",
    "insert",
    "iter_mut",
    "last_mut",
    "pop",
    "push",
    "remove",
    "reserve",
    "resize",
    "retain",
    "reverse",
    "sort",
    "sort_by",
    "sort_by_key",
    "sort_unstable",
    "split_off",
    "swap",
    "swap_remove",
    "truncate",
];

fn sequence<'a>(
    s: Node<'_>,
    key: &'a str,
    init: Node<'_>,
    mut rest: impl Iterator<Item = Node<'a>>,
    edits: &mut HashMap<&'a str, usize>,
    reserve: &mut Option<(Option<&'a str>, Report)>,
    out: &mut Output,
) -> Option<usize> {
    let next = rest.next()?;
    let call = one(next)?;
    if !src(init).starts_with("Vec::") || src(call.method_receiver()?) != key {
        return None;
    }
    match method_name(call) {
        Some(method_name @ ("push" | "reserve")) if src(init).ends_with("::new()") => {
            let push = method_name == "push";
            let valid = |call| arg(call).is_some_and(|v| v.kind() == N::Literal || (!push && identifier(v)));
            let mut simple = valid(call)
                && if push {
                    src(init) == "Vec::new()"
                } else {
                    src(init)
                        .strip_prefix("Vec::<")
                        .and_then(|t| t.strip_suffix(">::new()"))
                        .is_some_and(integer_type)
                };
            let (mut end, mut found, mut later) = (next.range().end, 1, None);
            for stmt in rest.by_ref() {
                let Some(v) = one(stmt).filter(|v| method(*v, method_name).is_some_and(|r| src(r) == key)) else {
                    later = Some(stmt);
                    break;
                };
                simple &= push && valid(v);
                end = stmt.range().end;
                found += 1;
            }
            // The pinned rule keeps up to three pushes when a later use borrows the vector mutably, as a stack
            // does (petgraph, serde_yaml).
            if push
                && found <= 3
                && later.into_iter().chain(rest).any(|stmt| {
                    nodes(stmt, N::Postfix).any(|c| {
                        rsc_analysis::method_name(c).is_some_and(|m| MUTATING.contains(&m))
                            && c.method_receiver().is_some_and(|r| src(r) == key)
                    }) || nodes(stmt, N::Prefix).any(|b| src(b).strip_prefix("&mut ") == Some(key))
                })
            {
                return None;
            }
            let candidate = (simple && child(s, N::Type).is_none() && child(s, N::Attribute).is_none()).then_some(key);
            let span = s.range().start..end;
            if push {
                let hit = Report::new(
                    "clippy::vec_init_then_push",
                    "calls to `push` immediately after creation",
                    span,
                );
                record((candidate, hit), edits, out);
            } else {
                let hit = Report::new(
                    "clippy::reserve_after_initialization",
                    "call to `reserve` immediately after creation",
                    span,
                );
                *reserve = Some((candidate, hit));
            }
            return candidate.map(|_| end);
        }
        Some("resize") if src(init).contains("::with_capacity(") => {
            if let (Some(x), Some(y)) = (arg(init), arg(call))
                && x.text() == y.text()
                && call.child_nodes().nth(2).is_some_and(|z| src(z) == "0")
            {
                out.add(
                    "clippy::slow_vector_initialization",
                    "slow zero-filling initialization",
                    init.range().start..call.range().end,
                )
                .replace(MACHINE, format!("vec![0; {}]", src(x)));
            }
        }
        _ => {}
    }
    None
}

fn call(root: Node<'_>, item: Node<'_>, n: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    let Some(callee) = first(n) else { return };
    if callee.kind() != N::Path || !n.text().ends_with(b")") {
        return;
    }
    let Some(v) = arg(n) else { return };
    let path = src(callee);
    match path {
        "mem::replace"
        | "std::mem::replace"
        | "core::mem::replace"
        | "::std::mem::replace"
        | "::core::mem::replace" => {
            // A `&mut self` receiver is a destination too (num-bigint-dig: `mem::replace(self, BigInt::zero())`).
            let own = src(v) == "self" && params(item).next().is_some_and(|p| src(p).starts_with("&mut self"));
            if let Some(dest) = src(v).strip_prefix("&mut ").or_else(|| own.then_some("self"))
                && let Some(value) = n.child_nodes().nth(2)
            {
                match src(value) {
                    "None" => out
                        .add(
                            "clippy::mem_replace_option_with_none",
                            "replacing an `Option` with `None`",
                            n.range(),
                        )
                        .replace(MACHINE, format!("{dest}.take()")),
                    // The pinned rule takes a used call whose value equals the default of a type that is not a plain
                    // primitive: an empty `vec![]`, `&mut []`, a standard `new()` or `default()` (alloc-no-stdlib,
                    // proptest). A crate with `#![no_std]` takes `core::mem::take`.
                    x if default_value(root, x, ty(item, dest)) && used(item, n) => {
                        // The crate root states `#![no_std]` (alloc-no-stdlib, proptest).
                        let top = if exports.no_std() == Some(true) { "core" } else { "std" };
                        out.add(
                            "clippy::mem_replace_with_default",
                            "replacing a value of type `T` with `T::default()`",
                            n.range(),
                        )
                        .replace(MACHINE, format!("{top}::mem::take({})", src(v)));
                    }
                    "mem::uninitialized()" => {
                        out.add(
                            "clippy::mem_replace_with_uninit",
                            "replacing with `mem::uninitialized()`",
                            n.range(),
                        );
                    }
                    _ => {
                        if first(value).is_some_and(|f| src(f) == "Some")
                            && let Some(x) = arg(value)
                        {
                            out.add(
                                "clippy::mem_replace_option_with_some",
                                "replacing an `Option` with `Some(..)`",
                                n.range(),
                            )
                            .replace(MACHINE, format!("{dest}.replace({})", src(x)));
                        }
                    }
                }
            }
        }
        _ if matches!(
            path.trim_start_matches("std::").trim_start_matches("core::"),
            "drop" | "mem::drop" | "mem::forget"
        ) =>
        {
            // The pinned driver needs a struct that is not `Copy`, has no destructor and no field with one.
            // `drop` also needs a struct without `#[must_use]`, and a call that is not the body of a match arm.
            let plain = |t: &str| integer_type(t) || t.starts_with('&') || matches!(t, "f32" | "f64" | "bool" | "char");
            let arm = ancestors(item, n).last().is_some_and(|m| word(*m, "match")) && v.kind() == N::Postfix;
            if let Some(ctor) = first(v)
                && let Some(def) = items(root).find(|i| word(*i, "struct") && name(*i) == Some(src(ctor)))
                && has_derive(def, "Copy").is_none()
                && !items(root).any(|i| word(i, "impl") && token(i, "Drop").is_some() && token(i, src(ctor)).is_some())
                && nodes(def, N::Type).all(|t| plain(src(t)))
                && (path.ends_with("forget") || !(arm || src(def).contains("#[must_use")))
            {
                let report = if !path.ends_with("forget") {
                    out.add("clippy::drop_non_drop", "call to `std::mem::drop` with a value that does not implement `Drop`. Dropping such a type only extends its contained lifetimes",n.range())
                } else {
                    out.add("clippy::forget_non_drop", "call to `std::mem::forget` with a value that does not implement `Drop`. Forgetting such a type is the same as dropping it",n.range())
                };
                report.also(v.range());
            }
        }
        _ if path.starts_with("Vec::") && path.ends_with("::with_capacity") && src(v) == "0" => {
            out.add(
                "clippy::with_capacity_zero",
                "calling `with_capacity(0)` is equivalent to `new()`",
                n.range(),
            )
            .edit(
                callee.range().end - "with_capacity".len()..n.range().end,
                MACHINE,
                "new()",
            );
        }
        _ if path.ends_with("::from") => {
            if let Some(t) = ty(item, src(v))
                && path.strip_suffix("::from") == Some(t)
            {
                out.add(
                    "clippy::useless_conversion",
                    format!("useless conversion to the same type: `{t}`"),
                    n.range(),
                )
                .replace(MACHINE, src(v).to_owned());
            }
        }
        _ if src(v).starts_with("&vec![") => {
            if items(root).any(|f| {
                name(f) == Some(path)
                    && params(f)
                        .next()
                        .and_then(|p| child(p, N::Type))
                        .is_some_and(|t| src(t).starts_with("&["))
            }) && let Some(array) = src(v).strip_prefix("&vec!")
                && !array.contains(';')
            {
                out.add("clippy::useless_vec", "useless use of `vec!`", v.range())
                    .replace(MACHINE, format!("&{array}"));
            }
        }
        _ => {}
    }
}

fn vector(root: Node<'_>, n: Node<'_>, s: Node<'_>, out: &mut Output) {
    let Some(tree) = child(n, N::TokenTree).and_then(Node::parse_expression) else {
        return;
    };
    let group = tree.root();
    if word(group, ";")
        && let (Some(v), Some(count)) = (first(group), arg(group))
    {
        if src(v).starts_with("Vec::") && src(v).contains("::with_capacity(") && integer(count).is_some_and(|x| x > 1) {
            out.add(
                "clippy::repeat_vec_with_capacity",
                "repeating `Vec::with_capacity` using `vec![x; n]`, which does not retain capacity",
                n.range(),
            )
            .replace(
                REVIEW,
                format!("(0..{}).map(|_| {}).collect::<Vec<_>>()", src(count), src(v)),
            );
        } else if src(count) == "0"
            && v.kind() == N::Postfix
            && let Some(callee) = first(v)
            && let Some(t) = items(root)
                .find(|f| name(*f) == Some(src(callee)))
                .and_then(|f| child(f, N::Type))
            && first(s).is_some_and(|p| src(p) == "_")
        {
            out.add(
                "clippy::zero_repeat_side_effects",
                "expression with side effects as the initial value in a zero-sized array initializer",
                s.range(),
            )
            .replace(
                UNSPECIFIED,
                format!("{};\n{}let _: std::vec::Vec<{}> = vec![];", src(v), indent(s), src(t)),
            );
        }
    }
}

// An array or a vector whose one element is a range. The author can want the values of the range, or a length.
fn ranges(root: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    let mut types = Inferred::new(exports);
    for n in root.descendants() {
        let text = src(n);
        let array = n.kind() == N::Aggregate && text.starts_with('[');
        if !(array || n.kind() == N::Expression && text.starts_with("vec!")) || !text.contains("..") {
            continue;
        }
        let tree;
        // The nodes of a macro group count their offsets from its start.
        let (group, base) = if array {
            (n, 0)
        } else {
            let Some(input) = child(n, N::TokenTree) else { continue };
            let Some(parsed) = input.parse_expression() else {
                continue;
            };
            tree = parsed;
            (tree.root(), input.range().start)
        };
        let Some(element) = one(group) else { continue };
        let range = bare(element);
        if range.kind() != N::Range {
            continue;
        }
        let parts: Vec<_> = range.child_nodes().collect();
        let (start, operator, end) = match parts.as_slice() {
            [a, o, b] => (Some(*a), src(*o), Some(*b)),
            [o, b] if o.kind() == N::Operator => (None, src(*o), Some(*b)),
            [a, o] => (Some(*a), src(*o), None),
            [o] => (None, src(*o), None),
            _ => continue,
        };
        let name = match (start, operator, end) {
            (Some(_), "..", Some(_)) => "Range",
            (Some(_), "..=", Some(_)) => "RangeInclusive",
            (Some(_), "..", None) => "RangeFrom",
            (None, "..", Some(_)) => "RangeTo",
            (None, "..=", Some(_)) => "RangeToInclusive",
            (None, "..", None) => "RangeFull",
            _ => continue,
        };
        let kind = if array { "an array" } else { "a `Vec`" };
        let message = format!("{kind} of `{name}` that is only one element");
        let (Some(start), Some(end)) = (start, end) else {
            out.add(SINGLE_RANGE, message, n.range());
            continue;
        };
        // Only a range of integers or characters has values to collect.
        let above = ancestors(root, n);
        let typed = above.iter().rev().find(|a| function(**a)).and_then(|f| types.of(*f));
        let sides = [start, end].map(|side| step(side, base, typed));
        if sides.iter().all(Option::is_none) {
            continue;
        }
        // Nothing else decides the type of the literals in a statement of its own.
        let alone = above
            .last()
            .is_some_and(|s| s.kind() == N::Statement && !word(*s, "let") && word(*s, ";"))
            && sides.iter().all(|s| s.as_deref() == Some(""));
        let element_type = sides
            .into_iter()
            .flatten()
            .find(|t| !t.is_empty())
            .unwrap_or_else(|| if alone { "i32" } else { "_" }.to_owned());
        let mut choices = Vec::new();
        if exports.no_std() != Some(true) {
            let (a, b) = (src(start), src(end));
            // The ranges of this feature are no iterators.
            let text = if exports.facts.feature("new_range") {
                format!("std::vec::Vec::<{element_type}>::from_iter({a}{operator}{b})")
            } else {
                format!("({a}{operator}{b}).collect::<std::vec::Vec<{element_type}>>()")
            };
            choices.push((n.range(), text));
        }
        let length = bare(end);
        if operator == ".."
            && matches!(length.single_token(), Some(Kind::Literal(Literal::Integer(_))))
            && matches!(step(length, base, None).as_deref(), Some("" | "usize"))
        {
            let at = base + element.range().start;
            choices.push((at..at + element.range().len(), format!("{}; {}", src(start), src(end))));
        }
        out.add(SINGLE_RANGE, message, n.range()).alternatives(choices);
    }
}

// The type of a side of a range that has values to collect: an integer type or `char`. An integer of unknown width has
// an empty name. A node of a macro group counts its offset from `base`.
fn step(side: Node<'_>, base: usize, typed: Option<&rsc_analysis::Typed<'_, '_>>) -> Option<String> {
    let known = |t: &str| {
        INTEGERS
            .iter()
            .chain(&["char"])
            .find(|k| **k == t)
            .map(|k| (*k).to_owned())
    };
    let side = bare(side);
    if let Some([_, o, t]) = binary(side)
        && src(o) == "as"
    {
        return known(src(t));
    }
    if let Some(("-", operand)) = references::prefix(side) {
        return step(operand, base, typed);
    }
    let text = src(side);
    match side.single_token() {
        Some(Kind::Literal(Literal::Integer(radix))) => {
            let float = radix == Base::Decimal && ["f32", "f64"].iter().any(|t| text.ends_with(t));
            let suffix = INTEGERS.iter().find(|t| text.ends_with(**t));
            return (!float).then(|| suffix.map_or_else(String::new, |t| (*t).to_owned()));
        }
        Some(Kind::Literal(Literal::Char)) => return known("char"),
        Some(Kind::Literal(Literal::Byte)) => return known("u8"),
        _ => {}
    }
    let ty = if base == 0 {
        typed?.ty(side)?
    } else if identifier(side) {
        typed?.place(base + side.range().start, text, &[])?
    } else {
        return None;
    };
    match ty {
        Ty::Std(name, _) => known(name),
        _ => None,
    }
}

// A value that equals the default of its type, as the pinned `is_default_equivalent` reads it. `Default::default()`
// needs a destination that is not a stated primitive, which the pinned rule skips.
fn default_value(root: Node<'_>, value: &str, dest: Option<&str>) -> bool {
    let compact: String = value.chars().filter(|c| !c.is_whitespace()).collect();
    let primitive = dest.is_some_and(|t| integer_type(t) || matches!(t, "f32" | "f64" | "bool" | "char"));
    matches!(compact.as_str(), "vec![]" | "&mut[]" | "&[]" | "[]")
        || compact.strip_suffix("::new()").is_some_and(|t| {
            matches!(
                t.rsplit("::").next(),
                Some(
                    "String"
                        | "Vec"
                        | "VecDeque"
                        | "HashMap"
                        | "HashSet"
                        | "BTreeMap"
                        | "BTreeSet"
                        | "BinaryHeap"
                        | "LinkedList"
                )
            )
        })
        || compact
            .strip_suffix("::default()")
            .is_some_and(|t| !t.is_empty() && !integer_type(t) && !primitive)
        || compact
            .strip_suffix("()")
            .and_then(|p| p.rsplit_once("::"))
            .is_some_and(|(owner, f)| !primitive && default_call(root, owner, f))
}

// `X::f()` gives the default when the `Default` impl of `X` in the file returns a call of `f` without arguments
// (num-bigint-dig: `BigInt::zero()` beside `fn default() -> BigInt { Zero::zero() }`).
fn default_call(root: Node<'_>, owner: &str, f: &str) -> bool {
    nodes(root, N::Item).any(|i| {
        let mut types = i.child_nodes().filter(|t| t.kind() == N::Type);
        word(i, "impl")
            && word(i, "for")
            && types
                .next()
                .is_some_and(|t| src(t).rsplit("::").next() == Some("Default"))
            && types
                .next()
                .is_some_and(|t| src(t).split('<').next().map(str::trim) == Some(owner))
            && items(i)
                .find(|m| name(*m) == Some("default"))
                .and_then(|m| child(m, N::Block))
                .and_then(inner)
                .is_some_and(|e| {
                    let call: String = src(e).chars().filter(|c| !c.is_whitespace()).collect();
                    call.strip_suffix("()").and_then(|p| p.rsplit("::").next()) == Some(f)
                })
    })
}

// The result of the call is used: it is not the whole expression of a statement that ends with `;`.
fn used(item: Node<'_>, n: Node<'_>) -> bool {
    !nodes(item, N::Statement).any(|s| src(s).ends_with(';') && one(s).is_some_and(|e| e.range() == n.range()))
}
