//! Literal expectations for the pinned method checks. Each line selects one occurrence of a repeated expression.

use super::spelling::Finding;
use std::ops::Range;

pub(super) const SOURCE: &str = include_str!("stock/methods.rs");

pub(super) fn span(line: usize, text: &str) -> Range<usize> {
    let mut lines = SOURCE.split_inclusive('\n');
    let base: usize = lines.by_ref().take(line - 1).map(str::len).sum();
    let start = base + lines.next().expect("fixture line").find(text).expect("fixture text");
    start..start + text.len()
}

const MACHINE: &str = "MachineApplicable";
const MAYBE: &str = "MaybeIncorrect";
const UNSPECIFIED: &str = "Unspecified";

type Rule = (&'static str, &'static str);

const FIRST: Rule = ("clippy::get_first", "accessing first element with `s.get(0)`");
const LAST: Rule = (
    "clippy::get_last_with_len",
    "accessing last element with `s.get(s.len() - 1)`",
);
const SKIP: Rule = ("clippy::iter_skip_next", "called `skip(..).next()` on an iterator");
const ZERO: Rule = ("clippy::iter_skip_zero", "usage of `.skip(0)`");
const STEP: Rule = (
    "clippy::iterator_step_by_zero",
    "`Iterator::step_by(0)` will panic at runtime",
);
const FILTER: Rule = ("clippy::filter_next", "called `filter(..).next()` on an `Iterator`");

fn finding(line: usize, text: &str, (rule, message): Rule, edit: Option<(&str, &'static str, &str)>) -> Finding {
    Finding {
        range: span(line, text),
        rule,
        message: message.to_owned(),
        advice: None,
        related: None,
        edits: edit
            .into_iter()
            .map(|(part, mode, value)| (span(line, part), mode, value.to_owned()))
            .collect(),
    }
}

fn replace(line: usize, text: &str, rule: Rule, value: &str) -> Finding {
    finding(line, text, rule, Some((text, MACHINE, value)))
}

// The driver points to the binding when the replacement needs mutable access to the iterator.
fn mutable(mut hit: Finding, line: usize, message: &'static str) -> Finding {
    let start = span(line, "s: impl").start;
    hit.related = Some((start..start + 1, message.to_owned()));
    hit
}

pub(super) fn expected(native: bool) -> Vec<Finding> {
    // The negative controls must exercise the exact same calls on Local.
    let lines: Vec<_> = SOURCE.lines().collect();
    assert!(lines[1..5].iter().chain(&lines[8..18]).eq(&lines[61..75]));
    let bytes = (
        "clippy::bytes_count_to_len",
        "using long and hard to read `.bytes().count()`",
    );
    let nth_byte = ("clippy::bytes_nth", "called `.bytes().nth()` on a `str`");
    let needless = ("clippy::needless_as_bytes", "needless call to `as_bytes`");
    let sliced = (
        "clippy::sliced_string_as_bytes",
        "calling `as_bytes` after slicing a string",
    );
    let count = ("clippy::iter_count", "called `.iter().count()` on a `slice`");
    let count_mut = ("clippy::iter_count", "called `.iter_mut().count()` on a `slice`");
    let nth = ("clippy::iter_nth", "called `.iter().nth()` on a slice");
    let nth_mut = ("clippy::iter_nth", "called `.iter_mut().nth()` on a `Vec`");
    let nth_zero = (
        "clippy::iter_nth_zero",
        "called `.nth(0)` on a `std::iter::Iterator`, when `.next()` is equivalent",
    );
    let next = (
        "clippy::iter_next_slice",
        "using `.iter.next()` on a Slice without end index",
    );
    let zero = |line| finding(line, "0", ZERO, Some(("0", MAYBE, "1")));
    let slice = "s[..i].as_bytes()";
    let filter = "s.filter(|&n| n != 0).next()";
    let skip = ".skip(i).next()";
    let mut findings = vec![
        replace(2, "s.bytes().count()", bytes, "s.len()"),
        replace(3, "s.bytes().nth(i)", nth_byte, "s.as_bytes().get(i).copied()"),
        replace(4, "s.as_bytes().len()", needless, "s.len()"),
        finding(5, slice, sliced, Some((slice, MAYBE, "&s.as_bytes()[..i]"))),
        replace(9, "s.get(0)", FIRST, "s.first()"),
        replace(10, "s.get(s.len() - 1)", LAST, "s.last()"),
        replace(11, "s.iter().count()", count, "s.len()"),
        finding(13, "s.iter().nth(i)", nth, Some(("iter().nth", MACHINE, "get"))),
        finding(14, "s.iter().nth(0)", nth, Some(("iter().nth", MACHINE, "get"))),
        replace(15, skip, SKIP, ".nth(i)"),
        zero(16),
        finding(17, "s.iter().step_by(0)", STEP, None),
        replace(
            18,
            "s.iter().filter(|&&n| n != 0).next()",
            FILTER,
            "s.iter().find(|&&n| n != 0)",
        ),
        replace(22, "s.clone().nth(0)", nth_zero, "s.clone().next()"),
        replace(23, skip, SKIP, ".nth(i)"),
        replace(24, ".skip(0).next()", SKIP, ".nth(0)"),
        zero(24),
        finding(25, "s.clone().step_by(0)", STEP, None),
        mutable(
            finding(26, filter, FILTER, Some((filter, UNSPECIFIED, "s.find(|&n| n != 0)"))),
            21,
            "you will also need to make `s` mutable, because `find` takes `&mut self`",
        ),
        finding(
            30,
            "s.iter_mut().nth(i)",
            nth_mut,
            Some(("iter_mut().nth", MACHINE, "get_mut")),
        ),
        replace(32, "s.iter_mut().count()", count_mut, "s.len()"),
        replace(33, ".skip(0).next()", SKIP, ".nth(0)"),
        zero(33),
        replace(82, "s[1..].iter().next()", next, "s.get(1)"),
        mutable(
            finding(86, skip, SKIP, Some((skip, UNSPECIFIED, ".nth(i)"))),
            85,
            "for this change `s` has to be mutable",
        ),
        finding(91, "s.iter().step_by(ZERO)", STEP, None),
        replace(97, "s.get(s.len() - 1)", LAST, "s.last()"),
        replace(103, "s.get(0x0_usize)", FIRST, "s.first()"),
        replace(107, "s.get(0)", FIRST, "s.front()"),
        replace(111, "s.get(/* retain */ 0)", FIRST, "s.first()"),
        replace(126, "s.get(0)", FIRST, "s.first()"),
        replace(142, "s.get(0)", FIRST, "s.first()"),
        replace(155, "s.get(0)", FIRST, "s.front()"),
        replace(156, "s.get(0)", FIRST, "s.first()"),
        replace(157, "s.get(0)", FIRST, "s.first()"),
        replace(158, "s.get(0)", FIRST, "s.front()"),
        replace(159, "s.get(0)", FIRST, "s.first()"),
        replace(160, "s.get(/* keep */ 0)", FIRST, "s.first()"),
        replace(164, "s.get(0)", FIRST, "s.first()"),
        replace(173, "s.get(0)", FIRST, "s.front()"),
        replace(181, "s.get(0)", FIRST, "s.first()"),
        replace(183, "s.get(0)", FIRST, "s.first()"),
        replace(187, "items.nth(0)", nth_zero, "items.next()"),
        replace(188, ".skip(0).next()", SKIP, ".nth(0)"),
        zero(188),
        replace(192, "s.bytes().nth(0)", nth_byte, "s.as_bytes().get(0).copied()"),
        finding(197, "s.iter().nth(0)", nth, Some(("iter().nth", MACHINE, "get"))),
        replace(198, "s.iter().count()", count, "s.len()"),
        replace(201, "s.chars().nth(0)", nth_zero, "s.chars().next()"),
        replace(205, filter, FILTER, "s.find(|&n| n != 0)"),
        replace(209, ".skip(t.bytes().count()).next()", SKIP, ".nth(t.bytes().count())"),
        replace(209, "t.bytes().count()", bytes, "t.len()"),
        replace(214, "s.get(0)", FIRST, "s.front()"),
        replace(215, "s.get(0)", FIRST, "s.first()"),
        finding(
            216,
            "s.iter_mut().nth(i)",
            nth_mut,
            Some(("iter_mut().nth", MACHINE, "get_mut")),
        ),
    ];
    if native {
        for hit in &mut findings {
            if hit.rule == LAST.0
                || hit.rule == next.0
                || hit.range == span(111, "s.get(/* retain */ 0)")
                || hit.range == span(126, "s.get(0)")
                || hit.range == span(160, "s.get(/* keep */ 0)")
                || hit.range == span(164, "s.get(0)")
            {
                hit.edits.clear();
            }
        }
    }
    findings.extend(operands(native));
    findings
}

// The predicates return an operand, a comparison operator or a pointer constructor. They cannot authorize an edit.
// The pin changes the outcome for NaN and the address for a pointer below the target alignment.
fn operands(native: bool) -> Vec<Finding> {
    let identity = ("clippy::identity_op", "this operation has no effect");
    let compare = ("clippy::double_comparisons", "this binary expression can be simplified");
    let pointer = ("clippy::manual_dangling_ptr", "manual creation of a dangling pointer");
    let mut divide = finding(230, "0 / x", ("clippy::integer_division", "integer division"), None);
    if !native {
        divide.advice = Some((
            "help",
            "division of integers may cause loss of precision. consider using floats".into(),
        ));
    }
    let mut rows = vec![
        finding(
            223,
            "configuration_probe",
            (
                "clippy::disallowed_names",
                "use of a disallowed/placeholder name `configuration_probe`",
            ),
            None,
        ),
        finding(
            225,
            "x == x",
            ("clippy::eq_op", "equal expressions as operands to `==`"),
            None,
        ),
        finding(227, "x + 0", identity, (!native).then_some(("x + 0", MACHINE, "x"))),
        finding(228, "0 + y", identity, (!native).then_some(("0 + y", MACHINE, "y"))),
        finding(
            230,
            "0 / x",
            (
                "clippy::erasing_op",
                "this operation will always return zero. This is likely not the intended outcome",
            ),
            None,
        ),
        divide,
        finding(
            231,
            "x % 1",
            ("clippy::modulo_one", "any number modulo 1 will be 0"),
            None,
        ),
    ];
    if native {
        rows.push(finding(234, "x < y || x > y", (compare.0, "!="), None));
        rows.push(finding(238, "4 as *mut u32", (pointer.0, "dangling_mut"), None));
    } else {
        rows.extend([
            replace(234, "x < y || x > y", compare, "x != y"),
            replace(235, "a < b || a > b", compare, "a != b"),
            replace(237, "1 as *const u32", pointer, "std::ptr::dangling::<u32>()"),
            replace(238, "4 as *mut u32", pointer, "std::ptr::dangling_mut::<u32>()"),
        ]);
    }
    rows
}
