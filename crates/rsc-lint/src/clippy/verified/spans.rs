use super::*;
use rsc_analysis::Ty;

pub(super) const ROWS: &[Row] = &[
    Row("range_minus_one range_plus_one", Check::Node(&[Form::For], counted)),
    Row("reversed_empty_ranges", Check::Node(&[Form::Range], reversed)),
    Row(
        "deref_by_slicing redundant_slicing",
        Check::Node(&[Form::Prefix], borrow),
    ),
    Row("byte_char_slices", Check::Body(&[Form::Aggregate], bytes)),
    Row(
        "cmp_null manual_slice_size_calculation ptr_eq",
        Check::Node(&[Form::Binary], comparison),
    ),
    Row("explicit_deref_methods", Check::Node(&[Form::Method], deref)),
    Row("unnecessary_mut_passed", Check::Node(&[Form::Call], passed)),
    Row(
        "almost_complete_range",
        Check::Node(&[Form::Range, Form::Pattern], letters),
    ),
];

fn counted<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some(r) = child(n, N::Range)
        && let Some([lo, sep, end]) = binary(r)
        && let Some([hi, s, one]) = binary(end)
        && src(one) == "1"
    {
        let (a, b) = (src(lo), src(hi));
        let (rule, message, text) = match (src(sep), src(s)) {
            ("..=", "-") => (
                "clippy::range_minus_one",
                "an exclusive range would be more readable",
                format!("{a}..{b}"),
            ),
            ("..", "+") => (
                "clippy::range_plus_one",
                "an inclusive range would be more readable",
                format!("{a}..={b}"),
            ),
            _ => return,
        };
        out.add(rule, message, r.range()).replace(MACHINE, text);
    }
}

fn reversed<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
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

fn borrow<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let (Some(item), Some(x)) = (cx.top, arg(n)) else {
        return;
    };
    if let Some(v) = src(x).strip_suffix("[..]")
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
    }
}

/// An array of byte characters is the array behind a byte string.
fn bytes<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    if !src(n).starts_with('[') || word(n, ";") || matches::commented(n) {
        return;
    }
    let text = n.child_nodes().map(|b| {
        let own = src(b).strip_prefix("b'")?.strip_suffix('\'')?;
        Some(match own {
            "\"" => "\\\"",
            "\\'" => "'",
            _ => own,
        })
    });
    let Some(text) = text.collect::<Option<String>>().filter(|t| !t.is_empty()) else {
        return;
    };
    let borrow = body.around(n).next();
    let borrow = borrow.filter(|p| references::prefix(*p).is_some_and(|(sign, _)| sign == "&"));
    let whole = body.enclosed(borrow.unwrap_or(n));
    // A byte string is a reference, and so is an array where the compiler makes a slice of it.
    let slice = |ty| matches!(ty, Ty::Ref(_, of) if matches!(*of, Ty::Slice(_)));
    let Some(same) = borrow.map_or_else(|| body.typed.placed(whole).map(slice), |_| Some(true)) else {
        return;
    };
    out.add(
        "clippy::byte_char_slices",
        "can be more succinctly written as a byte str",
        whole.range(),
    )
    .replace(MACHINE, format!("{}b\"{text}\"", if same { "" } else { "*" }));
}

fn comparison<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(item) = cx.top else { return };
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

fn deref<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some(v) = method(n, "deref")
        && cx
            .top
            .and_then(|item| ty(item, src(v)))
            .is_some_and(|t| t.starts_with("&Box<"))
    {
        out.add(
            "clippy::explicit_deref_methods",
            "explicit `deref` method call",
            n.range(),
        )
        .replace(MACHINE, format!("&**{}", src(v)));
    }
}

fn passed<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let (Some(v), Some(i)) = (first(n), arg(n))
        && src(i).starts_with("&mut ")
        && let Some(p) = arg(i)
        && let Some(f) = items(cx.root).find(|f| name(*f) == Some(src(v)))
        && let Some(t) = params(f).next().and_then(|a| child(a, N::Type)).map(src)
        && target(t).is_some_and(|(_, mutable)| !mutable)
    {
        out.add(
            "clippy::unnecessary_mut_passed",
            format!("the function `{}` doesn't need a mutable reference", src(v)),
            i.range(),
        )
        .edit(i.range().start + 1..p.range().start, MACHINE, "");
    }
}

// `'a'..'z'` lacks the last letter.
fn letters<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let ends: Vec<_> = n.child_nodes().filter(|c| c.kind() != N::Operator).collect();
    let [first, last] = ends[..] else { return };
    let ends = [first, last].map(|end| matches::character(unwrapped(end)));
    let mut between = tokens(n).filter(|(_, r)| (first.range().end..last.range().start).contains(&r.start));
    let (Some((".", dots)), Some((".", _)), None) = (between.next(), between.next(), between.next()) else {
        return;
    };
    if !matches!(
        ends,
        [Some('a'), Some('z')] | [Some('A'), Some('Z')] | [Some('0'), Some('9')]
    ) {
        return;
    }
    let hit = out.add(
        "clippy::almost_complete_range",
        "almost complete ascii range",
        n.range(),
    );
    let inclusive = if cx.minor >= 26 {
        "..="
    } else if n.kind() == N::Pattern {
        "..."
    } else {
        return;
    };
    hit.edit(dots.start..dots.start + 2, REVIEW, inclusive);
}
