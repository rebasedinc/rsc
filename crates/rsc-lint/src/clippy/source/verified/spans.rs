use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, exports: Exports<'_>) {
    // The types of each function, in the order of the source.
    let known: Vec<_> = functions(root).filter_map(|f| Some((f, exports.typed(f)?))).collect();
    // The function that holds a node, with its types.
    let around = |n: Node<'_>| {
        let at = known.partition_point(|(f, _)| f.range().end <= n.range().start);
        known.get(at).filter(|(f, _)| f.range().start <= n.range().start)
    };
    for item in items(root) {
        for n in item.descendants() {
            match n.kind() {
                N::Expression if word(n, "for") => {
                    if let Some(r) = child(n, N::Range)
                        && let Some([lo, sep, end]) = binary(r)
                        && let Some([hi, s, one]) = binary(end)
                        && src(one) == "1"
                    {
                        let (a, b) = (src(lo), src(hi));
                        match (src(sep), src(s)) {
                            ("..=", "-") => out
                                .add(
                                    "clippy::range_minus_one",
                                    "an exclusive range would be more readable",
                                    r.range(),
                                )
                                .replace(MACHINE, format!("{a}..{b}")),
                            ("..", "+") => out
                                .add(
                                    "clippy::range_plus_one",
                                    "an inclusive range would be more readable",
                                    r.range(),
                                )
                                .replace(MACHINE, format!("{a}..={b}")),
                            _ => {}
                        }
                    }
                }
                N::Range => {
                    if let Some((a, b)) = op(n, "..")
                        && integer(a).zip(integer(b)).is_some_and(|(l, h)| l > h)
                    {
                        out.add(
                            "clippy::reversed_empty_ranges",
                            "this range is empty so it will yield no values",
                            n.range(),
                        )
                        .replace(REVIEW, format!("({}..{}).rev()", src(b), src(a)));
                    }
                }
                N::Prefix => {
                    borrow(item, n, out);
                    if let Some((f, typed)) = around(n) {
                        references::check(typed, *f, n, false, out);
                    }
                }
                N::Postfix => {
                    postfix(root, item, n, out);
                    if let Some((f, typed)) = around(n) {
                        references::clone_on_copy(typed, *f, n, out);
                    }
                }
                N::Binary => comparison(item, n, out),
                _ => {}
            }
        }
    }
}

/// A shared reference type such as `&T` or `&'a T`. The pinned `borrow_deref_ref` skips `&mut T`, where `&*x` is a
/// shared reborrow that the code needs (num-bigint-dig, matrixmultiply: 11 findings).
fn shared(t: &str) -> bool {
    t.strip_prefix('&').is_some_and(|rest| {
        let rest = rest.trim_start();
        let rest = match rest.strip_prefix('\'') {
            Some(named) => named
                .trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')
                .trim_start(),
            None => rest,
        };
        !rest.starts_with("mut ")
    })
}

fn borrow(item: Node<'_>, n: Node<'_>, out: &mut Output) {
    let Some(x) = arg(n) else { return };
    if let Some(v) = src(n).strip_prefix("*&")
        && x.kind() == N::Prefix
    {
        out.add(
            "clippy::deref_addrof",
            "immediately dereferencing a reference",
            n.range(),
        )
        .replace(MACHINE, v.to_owned());
    } else if let Some(v) = src(n).strip_prefix("&*")
        && ty(item, v).is_some_and(shared)
    {
        out.add("clippy::borrow_deref_ref", "deref on an immutable reference", n.range())
            .replace(MACHINE, v.to_owned());
    } else if let Some(v) = src(x).strip_suffix("[..]")
        && src(n).starts_with('&')
    {
        // A reference to an array unsizes to a slice. The driver stays silent on `&mut x[..]` (num-bigint-dig).
        let slice_type = |t: &str| {
            target(t).is_some_and(|(r, _)| {
                let mut depth = 0i32;
                r == "str"
                    || r.starts_with('[')
                        && !r.bytes().any(|b| {
                            depth += i32::from(b == b'[') - i32::from(b == b']');
                            b == b';' && depth == 1
                        })
            })
        };
        match ty(item, v) {
            Some(t) if slice_type(t) && !src(n).starts_with("&mut") => out
                .add(
                    "clippy::redundant_slicing",
                    "redundant slicing of the whole range",
                    n.range(),
                )
                .replace(MACHINE, v.to_owned()),
            Some(t) if t.starts_with("Vec<") => out
                .add(
                    "clippy::deref_by_slicing",
                    "slicing when dereferencing would work",
                    n.range(),
                )
                .replace(MACHINE, format!("&*{v}")),
            _ => {}
        }
    } else if x.kind() == N::Aggregate
        && src(n).starts_with("&[")
        && let Some(bytes) = x
            .child_nodes()
            .map(|b| src(b).strip_prefix("b'")?.strip_suffix('\''))
            .collect::<Option<String>>()
        && !bytes.is_empty()
        && !bytes.contains(['"', '\\'])
    {
        out.add(
            "clippy::byte_char_slices",
            "can be more succinctly written as a byte str",
            n.range(),
        )
        .replace(MACHINE, format!("b\"{bytes}\""));
    }
}

fn comparison(item: Node<'_>, n: Node<'_>, out: &mut Output) {
    if let Some((a, b)) = op(n, "*")
        && let Some(v) = method(a, "len")
        && let Some(t) = src(b)
            .strip_prefix("std::mem::size_of::<")
            .and_then(|s| s.strip_suffix(">()"))
        && ty(item, src(v)) == Some(format!("&[{t}]").as_str())
    {
        out.add(
            "clippy::manual_slice_size_calculation",
            "manual slice size calculation",
            n.range(),
        )
        .replace(MACHINE, format!("std::mem::size_of_val({})", src(v)));
    }
    if let Some((a, b)) = op(n, "==") {
        if src(b) == "std::ptr::null()" {
            out.add(
                "clippy::cmp_null",
                "comparing with null is better expressed by the `.is_null()` method",
                n.range(),
            )
            .replace(MACHINE, format!("{}.is_null()", src(a)));
        }
        if let (Some((v, l)), Some((w, r))) = (op(a, "as"), op(b, "as"))
            && src(l) == "usize"
            && src(r) == "usize"
            && [v, w]
                .iter()
                .all(|p| ty(item, src(*p)).is_some_and(|t| t.starts_with('*')))
        {
            out.add(
                "clippy::ptr_eq",
                "use `std::ptr::eq` when comparing raw pointers",
                n.range(),
            )
            .replace(MACHINE, format!("std::ptr::eq({}, {})", src(v), src(w)));
        }
    }
}

fn postfix(root: Node<'_>, item: Node<'_>, n: Node<'_>, out: &mut Output) {
    if let Some(v) = method(n, "deref")
        && ty(item, src(v)).is_some_and(|t| t.starts_with("&Box<"))
    {
        out.add(
            "clippy::explicit_deref_methods",
            "explicit `deref` method call",
            n.range(),
        )
        .replace(MACHINE, format!("&**{}", src(v)));
    }
    let (Some(v), Some(i)) = (first(n), arg(n)) else { return };
    if src(n).ends_with(']') {
        if v.kind() == N::Aggregate {
            if integer(i).is_some_and(|k| k >= v.child_nodes().count() as u64) {
                out.add("clippy::out_of_bounds_indexing", "index is out of bounds", n.range());
            }
        } else if ty(item, src(v)) == Some("&str") {
            out.add(
                "clippy::string_slice",
                "indexing into a string may panic if the index is within a UTF-8 character",
                n.range(),
            );
        } else if src(i) != ".." {
            if i.kind() == N::Range {
                out.add("clippy::indexing_slicing", "slicing may panic", n.range());
            } else {
                out.add("clippy::indexing_slicing", "indexing may panic", n.range());
            }
        }
    } else if i.kind() == N::Prefix
        && let Some(p) = arg(i)
        && let Some(f) = items(root).find(|f| name(*f) == Some(src(v)))
        && let Some(t) = params(f).next().and_then(|a| child(a, N::Type)).map(src)
        && target(t).is_some_and(|(_, mutable)| !mutable)
        && src(i).starts_with("&mut ")
    {
        out.add(
            "clippy::unnecessary_mut_passed",
            format!("the function `{}` doesn't need a mutable reference", src(v)),
            i.range(),
        )
        .edit(i.range().start + 1..p.range().start, MACHINE, "");
    }
}
