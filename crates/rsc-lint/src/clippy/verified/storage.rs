use super::*;
use rsc_analysis::{INTEGERS, Ty};
use rsc_syntax::{Base, Literal};

const SINGLE_RANGE: &str = "clippy::single_range_in_vec_init";

pub(super) const ROWS: &[Row] = &[
    Row(
        "single_range_in_vec_init",
        Check::Node(&[Form::Aggregate, Form::Macro], ranges),
    ),
    Row("box_default", Check::Node(&[Form::Statement], boxed)),
    Row("replace_box", Check::Node(&[Form::Binary], replaced)),
    Row(
        "reserve_after_initialization slow_vector_initialization vec_init_then_push",
        Check::Node(&[Form::Statement], filled),
    ),
    Row(
        "drop_non_drop forget_non_drop mem_replace_option_with_none mem_replace_option_with_some \
         mem_replace_with_default mem_replace_with_uninit useless_conversion useless_vec with_capacity_zero",
        Check::Node(&[Form::Call], call),
    ),
    Row(
        "repeat_vec_with_capacity zero_repeat_side_effects",
        Check::Node(&[Form::Macro], vector),
    ),
];

fn boxed<'a>(_: &Cx<'a>, s: Node<'a>, out: &mut Output) {
    if let Some((_, init)) = binding(s)
        && src(init) == "Box::new(String::new())"
        && child(s, N::Type).is_some_and(|t| src(t).starts_with("Box<"))
    {
        out.add("clippy::box_default", "`Box::new(_)` of default value", init.range())
            .replace(MACHINE, "Box::default()");
    }
}

fn replaced<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((a, b)) = op(n, "=")
        && first(b).is_some_and(|v| src(v) == "Box::new")
        && let Some(v) = arg(b)
        && cx
            .outer
            .and_then(|f| ty(f, src(a)))
            .is_some_and(|t| t.starts_with("Box<"))
    {
        out.add("clippy::replace_box", "creating a new box", n.range())
            .replace(MACHINE, format!("*{} = {}", src(a), src(v)));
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

// A new vector in a `let`, with the statements after it that fill it.
fn filled<'a>(cx: &Cx<'a>, s: Node<'a>, out: &mut Output) {
    let Some((pattern, init)) = binding(s).filter(|(_, init)| src(*init).starts_with("Vec::")) else {
        return;
    };
    let (Some(key), Some((_, block))) = (src(pattern).strip_prefix("mut "), cx.owner(s)) else {
        return;
    };
    let after: Vec<_> = block
        .child_nodes()
        .skip_while(|n| n.range().start <= s.range().start)
        .collect();
    let of = |s: &Node<'a>| one(*s).filter(|c| c.method_receiver().is_some_and(|r| src(r) == key));
    let Some(call) = after.first().and_then(of) else { return };
    let created = src(init).ends_with("::new()");
    let (method, rule, message) = match method_name(call) {
        Some("push") if created => (
            "push",
            "clippy::vec_init_then_push",
            "calls to `push` immediately after creation",
        ),
        Some("reserve") if created => (
            "reserve",
            "clippy::reserve_after_initialization",
            "call to `reserve` immediately after creation",
        ),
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
            return;
        }
        _ => return,
    };
    let same = |s: &Node<'a>| of(s).filter(|c| method_name(*c) == Some(method));
    let calls: Vec<_> = after.iter().map_while(same).collect();
    let (run, later) = after.split_at(calls.len());
    // The pinned rule keeps up to three pushes when a later use borrows the vector mutably, as a stack does (petgraph,
    // serde_yaml).
    let borrows = |n: Node<'_>| match n.kind() {
        N::Postfix => {
            method_name(n).is_some_and(|m| MUTATING.contains(&m)) && n.method_receiver().is_some_and(|r| src(r) == key)
        }
        N::Prefix => src(n).strip_prefix("&mut ") == Some(key),
        _ => false,
    };
    if method == "push" && calls.len() <= 3 && later.iter().any(|s| s.descendants().any(borrows)) {
        return;
    }
    let end = run.last().unwrap_or(&s).range().end;
    let hit = out.add(rule, message, s.range().start..end);
    // A later use can read the capacity, also under a raw name or in a macro. Each argument must be a literal, or a name
    // as the only number of elements to reserve.
    let used = later.iter().any(|s| occurrences(*s, key).next().is_some());
    let stated = s.child_nodes().any(|n| matches!(n.kind(), N::Type | N::Attribute));
    let literal = |v: &Node<'_>| v.kind() == N::Literal || method == "reserve" && identifier(*v);
    let values: Option<Vec<_>> = calls.iter().map(|c| arg(*c).filter(literal).map(src)).collect();
    let Some(values) = values.filter(|_| !used && !stated) else {
        return;
    };
    let path = src(init).strip_suffix("::new()").unwrap_or_default();
    if method == "push" && path == "Vec" {
        hit.replace(REVIEW, format!("let {key} = Vec::from([{}]);", values.join(", ")));
    } else if let [count] = values[..]
        && let Some(t) = path.strip_prefix("Vec::<").and_then(|t| t.strip_suffix('>'))
        && method == "reserve"
        && integer_type(t)
    {
        hit.replace(REVIEW, format!("let {key} = {path}::with_capacity({count});"));
    }
}

fn call<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let callee = first(n).filter(|f| f.kind() == N::Path);
    let (Some(item), Some(callee), Some(v)) = (cx.outer, callee, arg(n)) else {
        return;
    };
    let root = cx.root;
    let path = src(callee);
    match path {
        "mem::replace"
        | "std::mem::replace"
        | "core::mem::replace"
        | "::std::mem::replace"
        | "::core::mem::replace" => {
            let Some(types) = cx
                .inner
                .and_then(|f| cx.typed(f))
                .filter(|t| t.selects(callee, "mem::replace"))
            else {
                return;
            };
            // A mutable reference can be the receiver. Preserve the dereference of a smart pointer.
            let destination = || {
                if let Some(("&mut", place)) = references::prefix(v) {
                    if let Some(("*", inner)) = references::prefix(place)
                        && matches!(types.ty(inner), Some(Ty::Ref(true, _)))
                    {
                        return Some(inner);
                    }
                    return Some(place);
                }
                if src(v) == "self" && params(item).next().is_some_and(|p| src(p).starts_with("&mut self")) {
                    return Some(v);
                }
                let Ty::Ref(true, inner) = types.ty(v)? else {
                    return None;
                };
                (identifier(v) && matches!(*inner, Ty::Std("Option" | "String" | "Vec", _))).then_some(v)
            };
            if let Some(dest) = destination()
                && let Some(value) = n.child_nodes().nth(2)
            {
                match src(value) {
                    "None" if types.variant(value) == Some("None") => out
                        .add(
                            "clippy::mem_replace_option_with_none",
                            "replacing an `Option` with `None`",
                            n.range(),
                        )
                        .replace(MACHINE, format!("{}.take()", text::receiver(dest))),
                    // The pinned rule takes a used call whose value equals the default of a type that is not a plain
                    // primitive: an empty `vec![]`, `&mut []`, a standard `new()` or `default()` (alloc-no-stdlib,
                    // proptest). A crate with `#![no_std]` takes `core::mem::take`.
                    x if default_value(root, x, ty(item, src(dest))) && used(cx, n) => {
                        // The crate root states `#![no_std]` (alloc-no-stdlib, proptest).
                        let top = if cx.krate.no_std == Some(true) { "core" } else { "std" };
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
                        if first(value).and_then(|f| types.variant(f)) == Some("Some")
                            && let Some(x) = arg(value)
                        {
                            out.add(
                                "clippy::mem_replace_option_with_some",
                                "replacing an `Option` with `Some(..)`",
                                n.range(),
                            )
                            .replace(MACHINE, format!("{}.replace({})", text::receiver(dest), src(x)));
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
            let arm = cx.parents(n).next().is_some_and(|m| word(m, "match")) && v.kind() == N::Postfix;
            if let Some(ctor) = first(v)
                && let Some(def) = items(root).find(|i| name(*i) == Some(src(ctor)) && word(*i, "struct"))
                && has_derive(def, "Copy").is_none()
                && !items(root).any(|i| word(i, "impl") && token(i, "Drop").is_some() && token(i, src(ctor)).is_some())
                && nodes(def, N::Type).all(|t| plain(src(t)))
                && (path.ends_with("forget") || !(arm || src(def).contains("#[must_use")))
            {
                let (rule, message) = if path.ends_with("forget") {
                    (
                        "clippy::forget_non_drop",
                        "call to `std::mem::forget` with a value that does not implement `Drop`. Forgetting such a type is the same as dropping it",
                    )
                } else {
                    (
                        "clippy::drop_non_drop",
                        "call to `std::mem::drop` with a value that does not implement `Drop`. Dropping such a type only extends its contained lifetimes",
                    )
                };
                out.add(rule, message, n.range());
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

fn vector<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(group) = child(n, N::TokenTree).filter(|_| cx.outer.is_some() && src(n).starts_with("vec![")) else {
        return;
    };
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
            && let Some(s) = cx
                .parents(n)
                .next()
                .filter(|s| first(*s).is_some_and(|p| src(p) == "_"))
            && let Some(t) = items(cx.root)
                .find(|f| name(*f) == Some(src(callee)))
                .and_then(|f| child(f, N::Type))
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
fn ranges<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let text = src(n);
    let array = n.kind() == N::Aggregate && text.starts_with('[');
    if !(array || n.kind() == N::Expression && text.starts_with("vec!")) || !text.contains("..") {
        return;
    }
    let group = if array { Some(n) } else { child(n, N::TokenTree) };
    let Some(element) = group.and_then(one) else { return };
    let range = bare(element);
    if range.kind() != N::Range {
        return;
    }
    let parts: Vec<_> = range.child_nodes().collect();
    let (start, operator, end) = match parts.as_slice() {
        [a, o, b] => (Some(*a), src(*o), Some(*b)),
        [o, b] if o.kind() == N::Operator => (None, src(*o), Some(*b)),
        [a, o] => (Some(*a), src(*o), None),
        [o] => (None, src(*o), None),
        _ => return,
    };
    let name = match (start, operator, end) {
        (Some(_), "..", Some(_)) => "Range",
        (Some(_), "..=", Some(_)) => "RangeInclusive",
        (Some(_), "..", None) => "RangeFrom",
        (None, "..", Some(_)) => "RangeTo",
        (None, "..=", Some(_)) => "RangeToInclusive",
        (None, "..", None) => "RangeFull",
        _ => return,
    };
    let kind = if array { "an array" } else { "a `Vec`" };
    let message = format!("{kind} of `{name}` that is only one element");
    let (Some(start), Some(end)) = (start, end) else {
        out.add(SINGLE_RANGE, message, n.range());
        return;
    };
    // Only a range of integers or characters has values to collect.
    let typed = cx.inner.and_then(|f| cx.typed(f));
    let sides = [start, end].map(|side| step(side, typed));
    if sides.iter().all(Option::is_none) {
        return;
    }
    // Nothing else decides the type of the literals in a statement of its own.
    let around = cx.parents(n).next();
    let alone = around.is_some_and(|s| s.kind() == N::Statement && !word(s, "let") && word(s, ";"))
        && sides.iter().all(|s| s.as_deref() == Some(""));
    let element_type = sides
        .into_iter()
        .flatten()
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| if alone { "i32" } else { "_" }.to_owned());
    let mut choices = Vec::new();
    if cx.krate.no_std != Some(true) {
        let (a, b) = (src(start), src(end));
        // The ranges of this feature are no iterators.
        let text = if cx.krate.facts.feature("new_range") {
            format!("std::vec::Vec::<{element_type}>::from_iter({a}{operator}{b})")
        } else {
            format!("({a}{operator}{b}).collect::<std::vec::Vec<{element_type}>>()")
        };
        choices.push((n.range(), text));
    }
    let length = bare(end);
    if operator == ".."
        && matches!(length.single_token(), Some(Kind::Literal(Literal::Integer(_))))
        && matches!(step(length, None).as_deref(), Some("" | "usize"))
    {
        choices.push((element.range(), format!("{}; {}", src(start), src(end))));
    }
    out.add(SINGLE_RANGE, message, n.range()).alternatives(REVIEW, choices);
}

// The type of a side of a range that has values to collect: an integer type or `char`. An integer of unknown width has
// an empty name.
fn step(side: Node<'_>, typed: Option<&rsc_analysis::Typed<'_>>) -> Option<String> {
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
        return step(operand, typed);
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
    let typed = typed?;
    let local = || typed.place(side.range().start, text, &[]).filter(|_| identifier(side));
    match typed.ty(side).or_else(local)? {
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
fn used(cx: &Cx<'_>, n: Node<'_>) -> bool {
    let alone = |s: Node<'_>| s.kind() == N::Statement && src(s).ends_with(';') && one(s).is_some();
    !cx.parents(n).next().is_some_and(alone)
}
