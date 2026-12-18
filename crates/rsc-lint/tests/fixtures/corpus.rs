//! Pinned driver output for direct source. Each span uses original file bytes.
//! Preserve driver proposals separately when a change fails validation or needs more evidence.

use super::{
    batches::{MACHINE, PLACEHOLDERS, REVIEW, UNSPECIFIED},
    spelling::Finding,
};
use std::ops::Range;

pub(super) fn warning(
    rule: &'static str,
    range: Range<usize>,
    message: &str,
    edits: &[(Range<usize>, &'static str, &str)],
) -> Finding {
    Finding {
        rule,
        range,
        message: message.to_owned(),
        advice: None,
        related: None,
        edits: edits.iter().map(|(r, k, s)| (r.clone(), *k, (*s).to_owned())).collect(),
    }
}

pub(super) fn signatures(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::duplicate_underscore_argument",
            232..233,
            "`a` already exists, having another argument having almost the same name makes code comprehension and documentation more difficult",
            &[],
        ),
        warning(
            "clippy::double_must_use",
            30..64,
            "this function has a `#[must_use]` attribute with no message, but returns a type already considered as `#[must_use]`",
            &[(18..30, MACHINE, "")],
        ),
        warning(
            "clippy::must_use_unit",
            87..102,
            "this unit-returning function has a `#[must_use]` attribute",
            &[(75..87, MACHINE, "")],
        ),
        warning(
            "clippy::must_use_candidate",
            172..177,
            "this function could have a `#[must_use]` attribute",
            if native {
                &[]
            } else {
                &[(165..165, PLACEHOLDERS, "#[must_use = \"<REASON>\"]\n")]
            },
        ),
        warning(
            "clippy::impl_trait_in_params",
            299..321,
            "`impl Trait` used as a function parameter",
            if native {
                &[]
            } else {
                &[(293..293, PLACEHOLDERS, "<{ /* Generic name */ }: std::fmt::Display>")]
            },
        ),
        warning(
            "clippy::result_large_err",
            430..450,
            "the `Err`-variant returned from this function is very large",
            &[],
        ),
        warning(
            "clippy::must_use_candidate",
            517..524,
            "this function could have a `#[must_use]` attribute",
            if native {
                &[]
            } else {
                &[(510..510, PLACEHOLDERS, "#[must_use = \"<REASON>\"]\n")]
            },
        ),
        warning(
            "clippy::not_unsafe_ptr_arg_deref",
            557..558,
            "this public function might dereference a raw pointer but is not marked `unsafe`",
            &[],
        ),
        warning(
            "clippy::must_use_candidate",
            570..574,
            "this function could have a `#[must_use]` attribute",
            if native {
                &[]
            } else {
                &[(563..563, PLACEHOLDERS, "#[must_use = \"<REASON>\"]\n")]
            },
        ),
        warning(
            "clippy::misnamed_getters",
            669..704,
            "getter function appears to return the wrong field",
            &[(692..702, REVIEW, "self.left")],
        ),
        warning(
            "clippy::renamed_function_params",
            834..839,
            "renamed function parameter of trait impl",
            &[(834..839, UNSPECIFIED, "message")],
        ),
        warning(
            "clippy::too_many_arguments",
            850..898,
            "this function has too many arguments (8/7)",
            &[],
        ),
        warning(
            "clippy::too_many_lines",
            950..981,
            "this function has too many lines (102/100)",
            &[],
        ),
        warning(
            "clippy::must_use_without_reason",
            2706..2717,
            "`#[must_use]` attribute without a reason",
            if native {
                &[]
            } else {
                &[(2706..2717, PLACEHOLDERS, "#[must_use = \"<REASON>\"]")]
            },
        ),
        warning(
            "clippy::must_use_without_reason",
            2793..2804,
            "`#[must_use]` attribute without a reason",
            if native {
                &[]
            } else {
                &[(2793..2804, PLACEHOLDERS, "#[must_use = \"<REASON>\"]")]
            },
        ),
    ]
}

pub(super) fn bindings(_native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::many_single_char_names",
            28..29,
            "7 bindings with single-character names in scope",
            &[],
        ),
        warning(
            "clippy::similar_names",
            147..157,
            "binding's name is too similar to existing binding",
            &[],
        ),
    ]
}

pub(super) fn operators(native: bool) -> Vec<Finding> {
    let mut rows = vec![
        warning(
            "clippy::assign_op_pattern",
            173..182,
            "manual implementation of an assign operation",
            &[(173..182, MACHINE, "n += 2")],
        ),
        warning(
            "clippy::arithmetic_side_effects",
            177..182,
            "arithmetic operation that can potentially result in unexpected side-effects",
            &[],
        ),
        warning(
            "clippy::arithmetic_side_effects",
            188..194,
            "arithmetic operation that can potentially result in unexpected side-effects",
            &[],
        ),
        warning(
            "clippy::self_assignment",
            200..205,
            "self-assignment of `n` to `n`",
            &[],
        ),
        warning(
            "clippy::arithmetic_side_effects",
            211..221,
            "arithmetic operation that can potentially result in unexpected side-effects",
            &[],
        ),
        warning(
            "clippy::misrefactored_assign_op",
            211..221,
            "variable appears on both sides of an assignment operation",
            if native {
                &[]
            } else {
                &[(211..221, REVIEW, "n -= 1"), (211..221, REVIEW, "n = n - (n - 1)")]
            },
        ),
        warning(
            "clippy::absurd_extreme_comparisons",
            235..250,
            "this comparison involving the minimum or maximum element for this type contains a case that is always true or always false",
            &[],
        ),
        warning(
            "clippy::absurd_extreme_comparisons",
            264..278,
            "this comparison involving the minimum or maximum element for this type contains a case that is always true or always false",
            &[],
        ),
        warning("clippy::bad_bit_mask", 292..304, "this comparison is always false", &[]),
        warning("clippy::bad_bit_mask", 344..355, "this comparison is always true", &[]),
        warning("clippy::bad_bit_mask", 369..380, "this comparison is always false", &[]),
        warning(
            "clippy::decimal_bitwise_operands",
            398..401,
            "using decimal literal for bitwise operation",
            &[],
        ),
        warning(
            "clippy::verbose_bit_mask",
            437..452,
            "bit mask could be simplified with a call to `trailing_zeros`",
            &[(437..452, REVIEW, "n.trailing_zeros() >= 16")],
        ),
        warning(
            "clippy::cmp_owned",
            466..478,
            "this creates an owned instance just for comparison",
            &[(466..478, MACHINE, "s")],
        ),
        warning(
            "clippy::op_ref",
            517..525,
            "needlessly taken reference of both operands",
            &[(517..519, MACHINE, "n"), (523..525, MACHINE, "m")],
        ),
        warning(
            "clippy::impossible_comparisons",
            559..573,
            "boolean expression will never evaluate to 'true'",
            &[],
        ),
        warning(
            "clippy::redundant_comparisons",
            587..601,
            "right-hand side of `&&` operator has no effect",
            &[],
        ),
        warning(
            "clippy::invalid_upcast_comparisons",
            643..662,
            "because of the numeric bounds on `byte` prior to casting, this expression is always false",
            &[],
        ),
        warning(
            "clippy::float_arithmetic",
            707..712,
            "floating-point arithmetic detected",
            &[],
        ),
        warning(
            "clippy::float_cmp",
            726..732,
            "strict comparison of `f32` or `f64`",
            if native {
                &[]
            } else {
                &[(726..732, PLACEHOLDERS, "(a - b).abs() < error_margin")]
            },
        ),
        warning(
            "clippy::float_cmp_const",
            746..756,
            "strict comparison of `f32` or `f64` constant",
            if native {
                &[]
            } else {
                &[(746..756, PLACEHOLDERS, "(a - LIMIT).abs() < error_margin")]
            },
        ),
        warning(
            "clippy::float_equality_without_abs",
            770..790,
            "float equality check without `.abs()`",
            &[(770..775, REVIEW, "(a - b).abs()")],
        ),
        warning(
            "clippy::float_arithmetic",
            770..775,
            "floating-point arithmetic detected",
            &[],
        ),
        warning(
            "clippy::float_arithmetic",
            804..809,
            "floating-point arithmetic detected",
            &[],
        ),
        warning(
            "clippy::integer_division_remainder_used",
            844..855,
            "use of `/` has been disallowed in this context",
            &[],
        ),
        warning(
            "clippy::manual_div_ceil",
            844..855,
            "manually reimplementing `div_ceil`",
            &[(844..855, MACHINE, "n.div_ceil(4)")],
        ),
        warning(
            "clippy::arithmetic_side_effects",
            844..851,
            "arithmetic operation that can potentially result in unexpected side-effects",
            &[],
        ),
        warning(
            "clippy::integer_division_remainder_used",
            869..874,
            "use of `%` has been disallowed in this context",
            &[],
        ),
        warning(
            "clippy::integer_division_remainder_used",
            893..898,
            "use of `%` has been disallowed in this context",
            &[],
        ),
        warning(
            "clippy::manual_isolate_lowest_one",
            912..932,
            "manual implementation of `isolate_lowest_one`",
            &[(912..932, MACHINE, "n.isolate_lowest_one()")],
        ),
        warning(
            "clippy::manual_midpoint",
            946..957,
            "manual implementation of `midpoint` which can overflow",
            &[(946..957, MACHINE, "u32::midpoint(n, m)")],
        ),
        warning(
            "clippy::integer_division_remainder_used",
            946..957,
            "use of `/` has been disallowed in this context",
            &[],
        ),
        warning(
            "clippy::arithmetic_side_effects",
            946..953,
            "arithmetic operation that can potentially result in unexpected side-effects",
            &[],
        ),
        warning(
            "clippy::duration_subsec",
            1059..1087,
            "calling `subsec_millis()` is more concise than this calculation",
            &[(1059..1087, MACHINE, "d.subsec_millis()")],
        ),
        warning(
            "clippy::integer_division_remainder_used",
            1059..1087,
            "use of `/` has been disallowed in this context",
            &[],
        ),
        warning(
            "clippy::arithmetic_side_effects",
            1132..1137,
            "arithmetic operation that can potentially result in unexpected side-effects",
            &[],
        ),
        warning(
            "clippy::integer_division_remainder_used",
            1132..1137,
            "use of `/` has been disallowed in this context",
            &[],
        ),
        warning(
            "clippy::arithmetic_side_effects",
            1138..1143,
            "arithmetic operation that can potentially result in unexpected side-effects",
            &[],
        ),
        warning(
            "clippy::integer_division_remainder_used",
            1138..1143,
            "use of `%` has been disallowed in this context",
            &[],
        ),
        warning(
            "clippy::modulo_arithmetic",
            1138..1143,
            "you are using modulo operator on types that might have different signs",
            &[],
        ),
        warning(
            "clippy::manual_is_multiple_of",
            1181..1191,
            "manual implementation of `.is_multiple_of()`",
            &[(1181..1191, MACHINE, "n.is_multiple_of(d)")],
        ),
        warning(
            "clippy::arithmetic_side_effects",
            1181..1186,
            "arithmetic operation that can potentially result in unexpected side-effects",
            &[],
        ),
        warning(
            "clippy::integer_division_remainder_used",
            1181..1186,
            "use of `%` has been disallowed in this context",
            &[],
        ),
        warning(
            "clippy::arithmetic_side_effects",
            1194..1199,
            "arithmetic operation that can potentially result in unexpected side-effects",
            &[],
        ),
        warning(
            "clippy::integer_division_remainder_used",
            1194..1199,
            "use of `/` has been disallowed in this context",
            &[],
        ),
        warning(
            "clippy::new_instead_of_clear",
            1249..1269,
            "assigning a new empty collection",
            &[(1249..1269, REVIEW, "values.clear()")],
        ),
        warning(
            "clippy::ineffective_bit_mask",
            1371..1385,
            "this comparison's result is unaffected by the bitwise operation",
            &[],
        ),
        warning(
            "clippy::needless_bitwise_bool",
            1394..1400,
            "use of bitwise operator instead of lazy operator between booleans",
            &[(1394..1400, MACHINE, "a && !b")],
        ),
    ];
    // The native rule needs two integer operands. The file does not show that `subsec_nanos` returns `u32`.
    if native {
        rows.retain(|f| !(f.rule == "clippy::integer_division_remainder_used" && f.range == (1059..1087)));
    }
    rows
}

pub(super) fn patterns(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::manual_map",
            214..256,
            "manual implementation of `Option::map`",
            &[(214..256, MACHINE, "v.map(|t| t + 1)")],
        ),
        warning(
            "clippy::needless_match",
            328..368,
            "this match expression is unnecessary",
            &[(328..368, MACHINE, "v")],
        ),
        warning(
            "clippy::manual_map",
            328..368,
            "manual implementation of `Option::map`",
            &[(328..368, MACHINE, "v.map(|t| t)")],
        ),
        warning(
            "clippy::manual_unwrap_or",
            382..413,
            "this pattern reimplements `Option::unwrap_or`",
            &[(382..413, MACHINE, "v.unwrap_or(7)")],
        ),
        warning(
            "clippy::manual_unwrap_or_default",
            427..458,
            "match can be simplified with `.unwrap_or_default()`",
            &[(427..458, MACHINE, "v.unwrap_or_default()")],
        ),
        warning(
            "clippy::manual_ok_err",
            524..564,
            "manual implementation of `ok`",
            &[(524..564, MACHINE, "r.ok()")],
        ),
        warning(
            "clippy::match_wild_err_arm",
            598..604,
            "`Err(_)` matches all errors",
            &[],
        ),
        warning(
            "clippy::match_ref_pats",
            630..666,
            "you don't need to add `&` to both the expression and the patterns",
            &[
                (636..638, MACHINE, "v"),
                (641..649, MACHINE, "Some(t)"),
                (656..661, MACHINE, "None"),
            ],
        ),
        warning(
            "clippy::match_bool",
            680..712,
            "`match` on a boolean expression",
            &[(680..712, MACHINE, "if flag { 1 } else { 2 }")],
        ),
        warning("clippy::match_overlapping_arm", 736..741, "some ranges overlap", &[]),
        warning(
            "clippy::match_same_arms",
            786..790,
            "these match arms have identical bodies",
            &[(786..792, REVIEW, ""), (792..793, REVIEW, "1 | 2")],
        ),
        warning(
            "clippy::wildcard_in_or_patterns",
            828..831,
            "wildcard pattern covers any other pattern as it will match anyway",
            &[],
        ),
        warning(
            "clippy::match_like_matches_macro",
            850..879,
            "match expression looks like `matches!` macro",
            &[(850..879, REVIEW, "matches!(x, 1)")],
        ),
        warning(
            "clippy::match_single_binding",
            893..910,
            "this match could be replaced by its body itself",
            &[(893..910, MACHINE, "99")],
        ),
        warning(
            "clippy::match_wildcard_for_single_variants",
            958..959,
            "wildcard matches only a single variant and will also match any future added variants",
            &[(958..959, REVIEW, "Item::C")],
        ),
        warning(
            "clippy::wildcard_enum_match_arm",
            1000..1001,
            "wildcard match will also match any future added variants",
            &[(1000..1001, REVIEW, "Item::B | Item::C")],
        ),
        warning(
            "clippy::match_str_case_mismatch",
            1054..1059,
            "this `match` arm has a differing case than its expression",
            &[(1054..1059, MACHINE, "\"yes\"")],
        ),
        warning(
            "clippy::redundant_guards",
            1105..1111,
            "redundant guard",
            &[(1099..1100, REVIEW, "3"), (1101..1111, REVIEW, "")],
        ),
        warning(
            "clippy::single_match",
            1128..1174,
            "you seem to be trying to use `match` for destructuring a single pattern. Consider using `if let`",
            &[(1128..1174, MACHINE, "if let Some(t) = v { println!(\"{t}\") }")],
        ),
        warning(
            "clippy::single_match_else",
            1179..1265,
            "you seem to be trying to use `match` for destructuring a single pattern. Consider using `if let`",
            &[(
                1179..1265,
                MACHINE,
                "if let Some(t) = v { println!(\"{t}\") } else { println!(\"none\"); println!(\"missing\"); }",
            )],
        ),
        warning(
            "clippy::redundant_pattern_matching",
            1277..1284,
            "redundant pattern matching",
            &[(1270..1288, MACHINE, "if v.is_some()")],
        ),
        warning(
            "clippy::rest_pat_in_fully_bound_structs",
            1322..1339,
            "unnecessary use of `..` pattern in struct binding. All fields were already bound",
            &[(1335..1337, MACHINE, "")],
        ),
        warning(
            "clippy::infallible_destructuring_match",
            1349..1390,
            "you seem to be trying to use `match` to destructure a single infallible pattern",
            &[(1349..1390, MACHINE, "let Wrap(num) = w;")],
        ),
        warning(
            "clippy::match_as_ref",
            1445..1490,
            "manual implementation of `Option::as_ref`",
            &[(1445..1490, MACHINE, "(*v).as_ref()")],
        ),
        warning(
            "clippy::collapsible_match",
            1553..1592,
            "this `if let` can be collapsed into the outer `if let`",
            &[],
        ),
        warning(
            "clippy::try_err",
            1627..1634,
            "returning an `Err(_)` with the `?` operator",
            &[(1627..1634, MACHINE, "return Err(4)")],
        ),
        warning(
            "clippy::significant_drop_in_scrutinee",
            1696..1719,
            "temporary with significant `Drop` in `match` scrutinee will live until the end of the `match` expression",
            if native {
                &[]
            } else {
                &[
                    (1690..1690, REVIEW, "let value = m.lock().unwrap().len();\n    "),
                    (1696..1719, REVIEW, "value"),
                ]
            },
        ),
        warning(
            "clippy::single_match",
            1690..1749,
            "you seem to be trying to use `match` for an equality check. Consider using `if`",
            &[(
                1690..1749,
                MACHINE,
                "if m.lock().unwrap().len() == 1 { println!(\"one\") }",
            )],
        ),
        warning(
            "clippy::manual_filter",
            1798..1863,
            "manual implementation of `Option::filter`",
            &[(1798..1863, MACHINE, "a.filter(|&v| v > 3)")],
        ),
    ]
}

pub(super) fn loops(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::explicit_counter_loop",
            252..262,
            "the variable `index` is used as a loop counter",
            &[(252..262, REVIEW, "for (index, x) in a.iter().enumerate()")],
        ),
        warning(
            "clippy::explicit_iter_loop",
            301..309,
            "it is more concise to loop over references to containers instead of using explicit iteration methods",
            &[(301..309, MACHINE, "&v")],
        ),
        warning(
            "clippy::for_kv_map",
            370..371,
            "you seem to want to iterate on a map's keys",
            &[(360..366, MACHINE, "k"), (370..371, MACHINE, "m.keys()")],
        ),
        warning(
            "clippy::char_indices_as_byte_indices",
            437..438,
            "indexing into a string with a character position where a byte index is expected",
            &[(404..423, REVIEW, "char_indices()")],
        ),
        warning(
            "clippy::needless_range_loop",
            513..523,
            "the loop variable `i` is only used to index `a`",
            if native {
                &[
                    (508..509, REVIEW, "&i"),
                    (513..523, REVIEW, "a"),
                    (530..534, REVIEW, "i"),
                ]
            } else {
                &[(508..509, PLACEHOLDERS, "<item>"), (513..523, PLACEHOLDERS, "&a")]
            },
        ),
        warning(
            "clippy::manual_memcpy",
            543..573,
            "it looks like you're manually copying between slices",
            &[(543..573, UNSPECIFIED, "b[..n].copy_from_slice(&a[..n]);")],
        ),
        warning(
            "clippy::mut_range_bound",
            627..628,
            "attempt to mutate range bound within loop",
            &[],
        ),
        warning(
            "clippy::same_item_push",
            670..671,
            "it looks like the same item is being pushed into this `Vec`",
            &[],
        ),
        warning(
            "clippy::single_element_loop",
            687..711,
            "for loop over a single element",
            &[(687..711, MACHINE, "{\n    let x = 3; see(x); }")],
        ),
        warning(
            "clippy::iter_next_loop",
            725..734,
            "you are iterating over `Iterator::next()` which is an Option; this will compile but is probably not what you want",
            &[],
        ),
        warning(
            "clippy::unused_enumerate_index",
            772..784,
            "you seem to use `.enumerate()` and immediately discard the index",
            &[
                (772..784, MACHINE, ""),
                (755..758, MACHINE, ""),
                (759..760, MACHINE, ""),
            ],
        ),
        warning(
            "clippy::explicit_into_iter_loop",
            811..824,
            "it is more concise to loop over containers instead of using explicit iteration methods",
            &[(811..824, MACHINE, "v")],
        ),
        warning(
            "clippy::while_let_on_iterator",
            841..868,
            "this loop could be written as a `for` loop",
            &[(841..868, MACHINE, "for x in it")],
        ),
        warning(
            "clippy::while_immutable_condition",
            891..895,
            "variables in the condition are not mutated in the loop body",
            &[],
        ),
        warning(
            "clippy::never_loop",
            929..959,
            "this loop never actually loops",
            &[
                (929..939, UNSPECIFIED, "if let Some(x) = a.iter().next()"),
                (951..957, UNSPECIFIED, ""),
            ],
        ),
        warning(
            "clippy::empty_loop",
            1026..1033,
            "empty `loop {}` wastes CPU cycles",
            &[],
        ),
        warning(
            "clippy::infinite_loop",
            1051..1067,
            "infinite loop detected",
            &[(1048..1048, REVIEW, " -> !")],
        ),
        warning(
            "clippy::manual_find",
            1216..1268,
            "manual implementation of `Iterator::find`",
            &[(1216..1268, MACHINE, "a.iter().find(|&x| *x==8).map(|v| v as _)")],
        ),
        warning(
            "clippy::manual_flatten",
            1303..1346,
            "unnecessary `if let` since only the `Some` variant of the iterator element is used",
            &[
                (1312..1313, MACHINE, "a.into_iter().flatten()"),
                (1307..1308, MACHINE, "v"),
                (1314..1346, MACHINE, "{ see(v); }"),
            ],
        ),
        warning(
            "clippy::manual_while_let_some",
            1395..1418,
            "you seem to be trying to pop elements from a `Vec` in a loop",
            &[
                (1373..1392, MACHINE, "while let Some(x) = a.pop()"),
                (1395..1418, MACHINE, ""),
            ],
        ),
        warning(
            "clippy::while_let_loop",
            1463..1518,
            "this loop could be written as a `while let` loop",
            if native {
                &[(1463..1518, REVIEW, "while let Some(x) = a.pop() { see(x); }")]
            } else {
                &[(1463..1518, PLACEHOLDERS, "while let Some(x) = a.pop() { .. }")]
            },
        ),
        warning(
            "clippy::while_float",
            1547..1555,
            "while condition comparing floats",
            &[],
        ),
        warning(
            "clippy::for_unbounded_range",
            1582..1612,
            "for loop on unbounded range",
            // The start `0` has the type that inference gives it. The native check withholds the edit without it.
            if native {
                &[]
            } else {
                &[(1594..1594, REVIEW, "=i32::MAX")]
            },
        ),
        warning(
            "clippy::manual_slice_fill",
            1643..1676,
            "manually filling a slice",
            &[(1643..1676, MACHINE, "xs.fill(3);")],
        ),
        warning(
            "clippy::needless_range_loop",
            1652..1663,
            "the loop variable `i` is only used to index `xs`",
            if native {
                &[]
            } else {
                &[
                    (1647..1648, PLACEHOLDERS, "<item>"),
                    (1652..1663, PLACEHOLDERS, "&mut xs"),
                ]
            },
        ),
        warning(
            "clippy::missing_spin_loop",
            1818..1820,
            "busy-waiting loop should at least have a spin loop hint",
            &[(1818..1820, MACHINE, "{ std::hint::spin_loop() }")],
        ),
    ]
}

pub(super) fn format(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::format_in_format_args",
            73..107,
            "`format!` in `format!` args",
            &[],
        ),
        warning(
            "clippy::to_string_in_format_args",
            139..151,
            "`to_string` applied to a type that implements `Display` in `format!` args",
            &[(139..151, MACHINE, "")],
        ),
        warning("clippy::pointer_format", 213..217, "pointer formatting detected", &[]),
        warning(
            "clippy::unnecessary_trailing_comma",
            289..290,
            "unnecessary trailing comma",
            &[(289..290, MACHINE, "")],
        ),
        warning(
            "clippy::unused_format_specs",
            318..323,
            "format specifiers have no effect on `format_args!()`",
            if native {
                &[]
            } else {
                &[(325..336, REVIEW, "format"), (319..322, REVIEW, "")]
            },
        ),
        warning(
            "clippy::useless_borrows_in_formatting",
            378..380,
            "redundant reference in `format!` argument",
            &[(378..380, MACHINE, "n")],
        ),
        warning(
            "clippy::unnecessary_debug_formatting",
            470..471,
            "unnecessary `Debug` formatting in `println!` args",
            &[],
        ),
    ]
}

pub(super) fn docs(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::doc_include_without_cfg",
            1186..1222,
            "included a file in documentation unconditionally",
            &[(
                1186..1222,
                MACHINE,
                "#[cfg_attr(doc, doc = include_str!(\"bindings.rs\"))]",
            )],
        ),
        warning(
            "clippy::doc_link_with_quotes",
            29..36,
            "possible intra-doc link using quotes instead of backticks",
            &[],
        ),
        warning(
            "clippy::doc_markdown",
            142..161,
            "you should put bare URLs between `<`/`>` or make a proper Markdown link",
            &[(142..161, MACHINE, "<https://example.com>")],
        ),
        warning(
            "clippy::doc_markdown",
            188..194,
            "item in documentation is missing backticks",
            &[(188..194, MACHINE, "`FooBar`")],
        ),
        warning(
            "clippy::doc_markdown",
            208..219,
            "item in documentation is missing backticks",
            &[(208..219, MACHINE, "`check_input`")],
        ),
        warning(
            "clippy::doc_comment_double_space_linebreaks",
            248..250,
            "doc comment uses two spaces for a hard line break",
            &[(248..250, MACHINE, "\\")],
        ),
        warning(
            "clippy::doc_suspicious_footnotes",
            339..343,
            "looks like a footnote ref, but has no matching footnote",
            if native {
                &[]
            } else {
                &[(344..344, PLACEHOLDERS, "\n///\n/// [^1]: <!-- description -->")]
            },
        ),
        warning(
            "clippy::doc_lazy_continuation",
            383..383,
            "doc list item without indentation",
            &[(383..383, REVIEW, "  ")],
        ),
        warning(
            "clippy::doc_overindented_list_items",
            417..423,
            "doc list item overindented",
            &[(417..423, REVIEW, "  ")],
        ),
        warning(
            "clippy::doc_paragraphs_missing_punctuation",
            489..489,
            "doc paragraphs should end with a terminal punctuation mark",
            &[(489..489, REVIEW, ".")],
        ),
        warning(
            "clippy::doc_nested_refdefs",
            590..596,
            "link reference defined in list item",
            &[(596..596, REVIEW, "[]")],
        ),
        warning("clippy::empty_docs", 636..639, "empty doc comment", &[]),
        warning(
            "clippy::suspicious_doc_comments",
            657..683,
            "this is an outer doc comment and does not apply to the parent module or crate",
            if native {
                &[]
            } else {
                &[(657..683, REVIEW, "//! Module documentation.")]
            },
        ),
        warning(
            "clippy::missing_errors_doc",
            729..764,
            "docs for function returning `Result` missing `# Errors` section",
            &[],
        ),
        warning(
            "clippy::missing_panics_doc",
            802..822,
            "docs for function which may panic missing `# Panics` section",
            &[],
        ),
        warning(
            "clippy::missing_safety_doc",
            859..884,
            "unsafe function's docs are missing a `# Safety` section",
            &[],
        ),
        warning(
            "clippy::unnecessary_safety_doc",
            930..946,
            "safe function's docs have unnecessary `# Safety` section",
            &[],
        ),
        warning(
            "clippy::needless_doctest_main",
            991..998,
            "needless `fn main` in doctest",
            &[],
        ),
        warning(
            "clippy::test_attr_in_doctest",
            1114..1121,
            "unit tests in doctest are not executed",
            &[],
        ),
        warning(
            "clippy::doc_paragraphs_missing_punctuation",
            360..360,
            "doc paragraphs should end with a terminal punctuation mark",
            if native { &[] } else { &[(360..360, REVIEW, ".")] },
        ),
        warning(
            "clippy::doc_markdown",
            116..131,
            "item in documentation is missing backticks",
            if native {
                &[]
            } else {
                &[(116..131, MACHINE, "`pair(input_size`")]
            },
        ),
        warning(
            "clippy::doc_markdown",
            147..157,
            "item in documentation is missing backticks",
            if native {
                &[]
            } else {
                &[(147..157, MACHINE, "`input_side`")]
            },
        ),
        warning(
            "clippy::doc_markdown",
            171..183,
            "item in documentation is missing backticks",
            if native {
                &[]
            } else {
                &[(171..183, MACHINE, "`output_count`")]
            },
        ),
        warning(
            "clippy::too_long_first_doc_paragraph",
            1243..1481,
            "first doc comment paragraph is too long",
            &[(1364..1365, MACHINE, "\n///\n")],
        ),
        warning(
            "clippy::doc_broken_link",
            1642..1678,
            "possible broken doc link: broken across multiple lines",
            &[],
        ),
        warning(
            "clippy::doc_markdown",
            1655..1678,
            "you should put bare URLs between `<`/`>` or make a proper Markdown link",
            &[(1655..1678, MACHINE, "<https://example.com/one>")],
        ),
        warning(
            "clippy::doc_link_code",
            1716..1736,
            "code link adjacent to code text",
            &[(1716..1736, REVIEW, "<code>[other](other)()</code>")],
        ),
    ]
}

pub(super) fn numbers(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::approx_constant",
            95..105,
            "approximate value of `f64::consts::PI` found",
            &[],
        ),
        warning(
            "clippy::approx_constant",
            119..127,
            "approximate value of `f64::consts::PI` found",
            &[],
        ),
        warning(
            "clippy::excessive_precision",
            141..155,
            "float has excessive precision",
            &[(141..155, MACHINE, "1.123_456_8_f32")],
        ),
        warning(
            "clippy::manual_abs_diff",
            390..423,
            "manual absolute difference pattern without using `abs_diff`",
            &[(390..423, MACHINE, "n.abs_diff(m)")],
        ),
        warning(
            "clippy::implicit_saturating_sub",
            437..466,
            "manual arithmetic check found",
            &[(437..466, MACHINE, "n.saturating_sub(m)")],
        ),
        warning(
            "clippy::manual_is_power_of_two",
            480..499,
            "manually reimplementing `is_power_of_two`",
            &[(480..499, MACHINE, "n.is_power_of_two()")],
        ),
        warning(
            "clippy::manual_rotate",
            546..566,
            "there is no need to manually implement bit rotation",
            &[(546..566, MACHINE, "n.rotate_left(8)")],
        ),
        warning(
            "clippy::manual_clamp",
            614..629,
            "clamp-like pattern without using clamp function",
            &[(614..629, REVIEW, "n.clamp(2, 9)")],
        ),
        warning(
            "clippy::min_max",
            643..658,
            "this `min`/`max` combination leads to constant result",
            &[],
        ),
        warning(
            "clippy::manual_is_finite",
            672..716,
            "manually checking if a float is finite",
            if native {
                &[(672..716, REVIEW, "!a.is_infinite()")]
            } else {
                &[
                    (672..716, REVIEW, "a.is_finite()"),
                    (672..716, REVIEW, "a.is_finite() || a.is_nan()"),
                    (672..716, REVIEW, "!a.is_infinite()"),
                ]
            },
        ),
        warning(
            "clippy::manual_is_infinite",
            745..789,
            "manually checking if a float is infinite",
            &[(745..789, MACHINE, "a.is_infinite()")],
        ),
        warning(
            "clippy::manual_rem_euclid",
            835..852,
            "manual `rem_euclid` implementation",
            &[(835..852, MACHINE, "s.rem_euclid(5)")],
        ),
        warning(
            "clippy::manual_range_contains",
            885..900,
            "manual `Range::contains` implementation",
            &[(885..900, MACHINE, "(3..9).contains(&n)")],
        ),
        warning(
            "clippy::zero_divided_by_zero",
            943..955,
            "constant division of `0.0` with `0.0` will always result in NaN",
            &[],
        ),
        warning(
            "clippy::neg_multiply",
            995..1001,
            "this multiplication by -1 can be written more succinctly",
            &[(995..1001, MACHINE, "-s")],
        ),
        warning(
            "clippy::suspicious_xor_used_as_pow",
            1035..1040,
            "`^` is not the exponentiation operator",
            if native {
                &[]
            } else {
                &[(1035..1040, REVIEW, "2.pow(8)")]
            },
        ),
        warning(
            "clippy::suspicious_xor_used_as_pow",
            1054..1059,
            "`^` is not the exponentiation operator",
            if native {
                &[]
            } else {
                &[(1054..1059, REVIEW, "5.pow(8)")]
            },
        ),
        warning(
            "clippy::implicit_saturating_add",
            1065..1092,
            "manual saturating add detected",
            &[(1065..1092, MACHINE, "n = n.saturating_add(1);")],
        ),
        warning(
            "clippy::implicit_saturating_sub",
            1097..1117,
            "implicitly performing saturating subtraction",
            &[(1097..1117, MACHINE, "n = n.saturating_sub(1);")],
        ),
        warning(
            "clippy::manual_bit_width",
            1167..1196,
            "manual implementation of `bit_width`",
            &[(1167..1196, MACHINE, "n.bit_width()")],
        ),
        warning(
            "clippy::manual_bits",
            1347..1367,
            "usage of `size_of::<T>()` to obtain the size of `T` in bits",
            &[(1347..1367, MACHINE, "u32::BITS as usize")],
        ),
    ]
}

pub(super) fn booleans(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::overly_complex_bool_expr",
            843..856,
            "this boolean expression contains a logic bug",
            &[(843..856, UNSPECIFIED, "a")],
        ),
        warning(
            "clippy::bool_comparison",
            123..132,
            "equality checks against true are unnecessary",
            &[(123..132, MACHINE, "a")],
        ),
        warning(
            "clippy::bool_to_int_with_if",
            166..187,
            "boolean to int conversion using if",
            &[(166..187, MACHINE, "i32::from(a)")],
        ),
        warning(
            "clippy::comparison_to_empty",
            236..243,
            "comparison to empty slice",
            &[(236..243, MACHINE, "s.is_empty()")],
        ),
        warning(
            "clippy::len_zero",
            279..291,
            "length comparison to zero",
            &[(279..291, MACHINE, "s.is_empty()")],
        ),
        warning(
            "clippy::if_not_else",
            331..353,
            "unnecessary boolean `not` operation",
            &[(331..353, MACHINE, "if a { 3 } else { 2 }")],
        ),
        warning(
            "clippy::if_same_then_else",
            372..377,
            "this `if` has identical blocks",
            &[],
        ),
        warning(
            "clippy::ifs_same_cond",
            405..406,
            "these `if` branches have the same condition",
            &[],
        ),
        warning(
            "clippy::if_then_some_else_none",
            453..483,
            "this could be simplified with `bool::then_some`",
            &[(453..483, MACHINE, "a.then_some(2)")],
        ),
        warning(
            "clippy::needless_bool",
            497..525,
            "this if-then-else expression returns a bool literal",
            &[(497..525, MACHINE, "a")],
        ),
        warning(
            "clippy::ifs_as_logical_ops",
            539..564,
            "`if` expression that could be written as a logical && expression",
            &[(539..564, MACHINE, "a && b")],
        ),
        warning(
            "clippy::needless_bool_assign",
            570..604,
            "this if-then-else expression assigns a bool literal",
            &[(570..604, MACHINE, "x = a;")],
        ),
        warning(
            "clippy::needless_ifs",
            641..648,
            "this `if` branch is empty",
            &[(641..648, MACHINE, "")],
        ),
        warning(
            "clippy::collapsible_if",
            653..680,
            "this `if` statement can be collapsed",
            &[
                (657..659, MACHINE, ""),
                (678..680, MACHINE, ""),
                (660..662, MACHINE, "&&"),
            ],
        ),
        warning(
            "clippy::collapsible_else_if",
            709..731,
            "this `else { if .. }` block can be collapsed",
            &[(709..731, MACHINE, "if b { other(b); }")],
        ),
        warning(
            "clippy::comparison_chain",
            736..805,
            "`if` chain can be rewritten with `match`",
            if native {
                &[(
                    736..805,
                    REVIEW,
                    "match n.cmp(&5) { std::cmp::Ordering::Less => { other(a); }, std::cmp::Ordering::Greater => { other(b); }, std::cmp::Ordering::Equal => { other(x); } }",
                )]
            } else {
                &[(736..805, PLACEHOLDERS, "match n.cmp(&5) {...}")]
            },
        ),
        warning(
            "clippy::manual_assert",
            882..905,
            "only a `panic!` in `if`-then statement",
            &[(882..905, MACHINE, "assert!(!a, \"bad\");")],
        ),
        warning(
            "clippy::partialeq_to_none",
            941..950,
            "binary comparison to literal `Option::None`",
            &[(941..950, MACHINE, "v.is_none()")],
        ),
        warning(
            "clippy::nonminimal_bool",
            1007..1010,
            "this boolean expression can be simplified",
            &[(1007..1010, UNSPECIFIED, "a")],
        ),
        warning(
            "clippy::nonminimal_bool",
            1045..1057,
            "this boolean expression can be simplified",
            &[(1045..1057, MACHINE, "v.is_none()")],
        ),
    ]
}

pub(super) fn spans(_native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::reversed_empty_ranges",
            243..247,
            "this range is empty so it will yield no values",
            &[(243..247, REVIEW, "(3..8).rev()")],
        ),
        warning("clippy::indexing_slicing", 279..283, "indexing may panic", &[]),
        warning("clippy::indexing_slicing", 298..305, "slicing may panic", &[]),
        warning(
            "clippy::out_of_bounds_indexing",
            319..329,
            "index is out of bounds",
            &[],
        ),
        warning(
            "clippy::string_slice",
            368..375,
            "indexing into a string may panic if the index is within a UTF-8 character",
            &[],
        ),
        warning(
            "clippy::deref_addrof",
            389..392,
            "immediately dereferencing a reference",
            &[(389..392, MACHINE, "x")],
        ),
        warning(
            "clippy::redundant_slicing",
            406..412,
            "redundant slicing of the whole range",
            &[(406..412, MACHINE, "a")],
        ),
        warning("clippy::indexing_slicing", 427..433, "slicing may panic", &[]),
        warning(
            "clippy::redundant_slicing",
            447..453,
            "redundant slicing of the whole range",
            &[(447..453, MACHINE, "s")],
        ),
        warning(
            "clippy::string_slice",
            448..453,
            "indexing into a string may panic if the index is within a UTF-8 character",
            &[],
        ),
        warning(
            "clippy::manual_slice_size_calculation",
            467..502,
            "manual slice size calculation",
            &[(467..502, MACHINE, "std::mem::size_of_val(a)")],
        ),
        warning(
            "clippy::byte_char_slices",
            516..529,
            "can be more succinctly written as a byte str",
            &[(516..529, MACHINE, "b\"ab\"")],
        ),
        warning(
            "clippy::cmp_null",
            567..588,
            "comparing with null is better expressed by the `.is_null()` method",
            &[(567..588, MACHINE, "p.is_null()")],
        ),
        warning(
            "clippy::ptr_eq",
            602..626,
            "use `std::ptr::eq` when comparing raw pointers",
            &[(602..626, MACHINE, "std::ptr::eq(p, q)")],
        ),
        warning(
            "clippy::unnecessary_mut_passed",
            660..666,
            "the function `accepts` doesn't need a mutable reference",
            &[(661..665, MACHINE, "")],
        ),
        warning(
            "clippy::needless_borrow",
            698..700,
            "this expression creates a reference which is immediately dereferenced by the compiler",
            &[(698..700, MACHINE, "r")],
        ),
        warning(
            "clippy::borrow_deref_ref",
            715..718,
            "deref on an immutable reference",
            &[(715..718, MACHINE, "r")],
        ),
        warning(
            "clippy::explicit_deref_methods",
            732..741,
            "explicit `deref` method call",
            &[(732..741, MACHINE, "&**t")],
        ),
        warning(
            "clippy::deref_by_slicing",
            787..793,
            "slicing when dereferencing would work",
            &[(787..793, MACHINE, "&*v")],
        ),
        warning(
            "clippy::range_minus_one",
            808..815,
            "an exclusive range would be more readable",
            &[(808..815, MACHINE, "0..n")],
        ),
        warning(
            "clippy::range_plus_one",
            846..852,
            "an inclusive range would be more readable",
            &[(846..852, MACHINE, "0..=n")],
        ),
    ]
}

pub(super) fn statements(_native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::implicit_return",
            55..56,
            "missing `return` statement",
            &[(55..56, MACHINE, "return 1")],
        ),
        warning(
            "clippy::implicit_return",
            106..110,
            "missing `return` statement",
            &[(106..110, MACHINE, "return true")],
        ),
        warning(
            "clippy::items_after_statements",
            527..539,
            "adding items after statements is confusing, since items exist from the start of the scope",
            &[],
        ),
        warning(
            "clippy::needless_late_init",
            148..160,
            "unneeded late initialization",
            &[
                (175..183, MACHINE, ""),
                (184..185, MACHINE, ""),
                (195..203, MACHINE, ""),
                (204..205, MACHINE, ""),
                (148..160, MACHINE, ""),
                (165..165, MACHINE, "let delayed = "),
                (207..207, MACHINE, ";"),
            ],
        ),
        warning("clippy::shadow_same", 216..217, "`a` is shadowed by itself in `a`", &[]),
        warning("clippy::shadow_reuse", 231..232, "`a` is shadowed", &[]),
        warning(
            "clippy::shadow_unrelated",
            250..251,
            "`a` shadows a previous, unrelated binding",
            &[],
        ),
        warning(
            "clippy::used_underscore_binding",
            288..293,
            "used underscore-prefixed binding",
            &[],
        ),
        warning(
            "clippy::let_underscore_must_use",
            303..317,
            "non-binding `let` on a result of a `#[must_use]` function",
            &[],
        ),
        warning(
            "clippy::let_underscore_untyped",
            303..317,
            "non-binding `let` without a type annotation",
            &[],
        ),
        warning(
            "clippy::unnecessary_operation",
            368..378,
            "unnecessary operation",
            &[(368..378, MACHINE, "3; get();")],
        ),
        warning(
            "clippy::let_unit_value",
            383..404,
            "this let-binding has unit value",
            &[(383..397, MACHINE, "")],
        ),
        warning(
            "clippy::unit_arg",
            421..433,
            "passing a unit value to a function",
            &[(421..433, MACHINE, "unit();\n    take(())")],
        ),
        warning(
            "clippy::let_underscore_untyped",
            453..478,
            "non-binding `let` without a type annotation",
            &[],
        ),
        warning(
            "clippy::unit_cmp",
            461..477,
            "==-comparison of unit values detected. This will always be true",
            &[],
        ),
        warning(
            "clippy::short_circuit_statement",
            483..498,
            "boolean short circuit operator in statement may be clearer using an explicit test",
            &[(483..498, MACHINE, "if flag { side(); }")],
        ),
        warning(
            "clippy::no_effect_underscore_binding",
            353..358,
            "binding to `_` prefixed variable with no side-effect",
            &[],
        ),
        warning(
            "clippy::needless_return",
            575..587,
            "unneeded `return` statement",
            &[(575..587, MACHINE, "a + 1"), (587..589, MACHINE, "")],
        ),
        warning(
            "clippy::implicit_return",
            613..618,
            "missing `return` statement",
            &[(613..618, MACHINE, "return a + 1")],
        ),
        warning(
            "clippy::implicit_return",
            673..678,
            "missing `return` statement",
            &[(673..678, MACHINE, "return value")],
        ),
        warning(
            "clippy::let_and_return",
            673..678,
            "returning the result of a `let` binding from a block",
            &[(650..668, MACHINE, ""), (673..678, MACHINE, "a + 2")],
        ),
        warning(
            "clippy::redundant_locals",
            698..706,
            "redundant redefinition of a binding `x`",
            &[],
        ),
        warning("clippy::shadow_same", 702..703, "`x` is shadowed by itself in `x`", &[]),
        warning("clippy::no_effect", 707..709, "statement with no effect", &[]),
    ]
}

pub(super) fn storage(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::mem_replace_option_with_none",
            207..232,
            "replacing an `Option` with `None`",
            &[(207..232, MACHINE, "a.take()")],
        ),
        warning(
            "clippy::mem_replace_option_with_some",
            246..274,
            "replacing an `Option` with `Some(..)`",
            &[(246..274, MACHINE, "a.replace(v)")],
        ),
        warning(
            "clippy::mem_replace_with_default",
            288..322,
            "replacing a value of type `T` with `T::default()`",
            &[(288..322, MACHINE, "std::mem::take(&mut s)")],
        ),
        warning(
            "clippy::mem_replace_with_uninit",
            397..438,
            "replacing with `mem::uninitialized()`",
            if native {
                &[]
            } else {
                &[(397..438, MACHINE, "std::ptr::read(&mut s)")]
            },
        ),
        warning(
            "clippy::drop_non_drop",
            446..460,
            "call to `std::mem::drop` with a value that does not implement `Drop`. Dropping such a type only extends its contained lifetimes",
            &[],
        ),
        warning(
            "clippy::forget_non_drop",
            491..512,
            "call to `std::mem::forget` with a value that does not implement `Drop`. Forgetting such a type is the same as dropping it",
            &[],
        ),
        warning(
            "clippy::replace_box",
            612..627,
            "creating a new box",
            &[(612..627, MACHINE, "*x = 2")],
        ),
        warning(
            "clippy::vec_init_then_push",
            633..684,
            "calls to `push` immediately after creation",
            if native {
                &[(633..684, REVIEW, "let a = Vec::from([1, 2]);")]
            } else {
                &[(633..684, PLACEHOLDERS, "let a = vec![..];")]
            },
        ),
        warning(
            "clippy::with_capacity_zero",
            697..724,
            "calling `with_capacity(0)` is equivalent to `new()`",
            &[(708..724, MACHINE, "new()")],
        ),
        warning(
            "clippy::slow_vector_initialization",
            831..877,
            "slow zero-filling initialization",
            &[(831..877, MACHINE, "vec![0; n]")],
        ),
        warning(
            "clippy::reserve_after_initialization",
            771..816,
            "call to `reserve` immediately after creation",
            if native {
                &[(771..816, REVIEW, "let b = Vec::<u8>::with_capacity(n);")]
            } else {
                &[(771..816, PLACEHOLDERS, "let mut b=Vec::with_capacity(n);")]
            },
        ),
        warning(
            "clippy::repeat_vec_with_capacity",
            891..926,
            "repeating `Vec::with_capacity` using `vec![x; n]`, which does not retain capacity",
            &[(
                891..926,
                REVIEW,
                "(0..4).map(|_| Vec::<u8>::with_capacity(5)).collect::<Vec<_>>()",
            )],
        ),
        warning(
            "clippy::single_range_in_vec_init",
            978..988,
            "a `Vec` of `Range` that is only one element",
            &[(978..988, REVIEW, "(0..n).collect::<std::vec::Vec<usize>>()")],
        ),
        warning(
            "clippy::useless_conversion",
            1057..1069,
            "useless conversion to the same type: `u32`",
            &[(1057..1069, MACHINE, "v")],
        ),
        warning(
            "clippy::zero_repeat_side_effects",
            1101..1123,
            "expression with side effects as the initial value in a zero-sized array initializer",
            &[(
                1101..1123,
                UNSPECIFIED,
                "get();\n    let _: std::vec::Vec<u8> = vec![];",
            )],
        ),
        warning(
            "clippy::box_default",
            1232..1255,
            "`Box::new(_)` of default value",
            &[(1232..1255, MACHINE, "Box::default()")],
        ),
        warning(
            "clippy::useless_vec",
            1267..1279,
            "useless use of `vec!`",
            &[(1267..1279, MACHINE, "&[1,2,3]")],
        ),
    ]
}

pub(super) fn definitions(_native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::exhaustive_structs",
            18..37,
            "exported structs should not be exhaustive",
            &[(18..18, REVIEW, "#[non_exhaustive]\n")],
        ),
        warning(
            "clippy::empty_structs_with_brackets",
            34..37,
            "found empty brackets on struct declaration",
            &[(34..37, UNSPECIFIED, ";")],
        ),
        warning("clippy::empty_enums", 38..55, "enum with no variants", &[]),
        warning(
            "clippy::exhaustive_enums",
            38..55,
            "exported enums should not be exhaustive",
            &[(38..38, REVIEW, "#[non_exhaustive]\n")],
        ),
        warning(
            "clippy::exhaustive_enums",
            56..87,
            "exported enums should not be exhaustive",
            &[(56..56, REVIEW, "#[non_exhaustive]\n")],
        ),
        warning(
            "clippy::exhaustive_enums",
            88..142,
            "exported enums should not be exhaustive",
            &[(88..88, REVIEW, "#[non_exhaustive]\n")],
        ),
        warning(
            "clippy::exhaustive_structs",
            143..242,
            "exported structs should not be exhaustive",
            &[(143..143, REVIEW, "#[non_exhaustive]\n")],
        ),
        warning(
            "clippy::struct_excessive_bools",
            143..242,
            "more than 3 bools in a struct",
            &[],
        ),
        warning(
            "clippy::exhaustive_structs",
            243..289,
            "exported structs should not be exhaustive",
            &[(243..243, REVIEW, "#[non_exhaustive]\n")],
        ),
        warning(
            "clippy::pub_underscore_fields",
            261..270,
            "field marked as public but also inferred as unused because it's prefixed with `_`",
            &[],
        ),
        warning(
            "clippy::exhaustive_structs",
            290..305,
            "exported structs should not be exhaustive",
            &[(290..290, REVIEW, "#[non_exhaustive]\n")],
        ),
        warning(
            "clippy::exhaustive_structs",
            306..321,
            "exported structs should not be exhaustive",
            &[(306..306, REVIEW, "#[non_exhaustive]\n")],
        ),
        warning(
            "clippy::inline_fn_without_body",
            339..348,
            "use of `#[inline]` on trait method `read` which has no body",
            &[(339..349, MACHINE, "")],
        ),
        warning(
            "clippy::module_inception",
            387..419,
            "module has the same name as its containing module",
            &[],
        ),
        warning(
            "clippy::exhaustive_structs",
            424..447,
            "exported structs should not be exhaustive",
            &[(424..424, REVIEW, "#[non_exhaustive]\n    ")],
        ),
        warning(
            "clippy::module_name_repetitions",
            435..446,
            "item name starts with its containing module's name",
            &[],
        ),
        warning(
            "clippy::empty_drop",
            450..494,
            "empty drop implementation",
            &[(450..495, REVIEW, "")],
        ),
        warning(
            "clippy::len_without_is_empty",
            511..535,
            "struct `Data` has a public `len` method, but no `is_empty` method",
            &[],
        ),
        warning(
            "clippy::exhaustive_structs",
            599..614,
            "exported structs should not be exhaustive",
            &[(599..599, REVIEW, "#[non_exhaustive]\n")],
        ),
        warning(
            "clippy::new_without_default",
            626..652,
            "you should consider adding a `Default` implementation for `New`",
            &[(
                654..654,
                MACHINE,
                "\n\nimpl Default for New {\n    fn default() -> Self {\n        Self::new()\n    }\n}",
            )],
        ),
        warning(
            "clippy::derivable_impls",
            686..752,
            "this `impl` can be derived",
            &[(686..753, MACHINE, ""), (655..655, MACHINE, "#[derive(Default)]\n")],
        ),
        warning(
            "clippy::exhaustive_structs",
            772..788,
            "exported structs should not be exhaustive",
            &[(772..772, REVIEW, "#[non_exhaustive]\n")],
        ),
        warning(
            "clippy::fn_params_excessive_bools",
            809..847,
            "more than 3 bools in function parameters",
            &[],
        ),
        warning(
            "clippy::default_constructed_unit_structs",
            902..917,
            "use of `default` to create a unit struct",
            &[(906..917, MACHINE, "")],
        ),
        warning(
            "clippy::init_numbered_fields",
            949..966,
            "used a field initializer for a tuple struct",
            &[(949..966, MACHINE, "Pair(1, 2)")],
        ),
        warning(
            "clippy::upper_case_acronyms",
            1174..1178,
            "name `HTTP` contains a capitalized acronym",
            &[(1174..1178, REVIEW, "Http")],
        ),
        warning(
            "clippy::enum_variant_names",
            1242..1285,
            "all variants have the same prefix: `Dark`",
            &[],
        ),
        warning(
            "clippy::inconsistent_struct_constructor",
            1373..1378,
            "struct constructor field order is inconsistent with struct definition field order",
            &[(1373..1378, MACHINE, "x,y,z")],
        ),
        warning(
            "clippy::struct_field_names",
            1427..1443,
            "field name starts with the struct's name",
            &[],
        ),
        warning(
            "clippy::struct_field_names",
            1445..1456,
            "field name starts with the struct's name",
            &[],
        ),
        warning(
            "clippy::struct_field_names",
            1458..1469,
            "field name starts with the struct's name",
            &[],
        ),
        warning(
            "clippy::struct_field_names",
            1413..1471,
            "all fields have the same prefix: `user`",
            &[],
        ),
        warning(
            "clippy::struct_field_names",
            1488..1503,
            "field name starts with the struct's name",
            &[],
        ),
        warning(
            "clippy::multiple_inherent_impl",
            544..598,
            "multiple implementations of this structure",
            &[],
        ),
        warning(
            "clippy::empty_enum_variants_with_brackets",
            75..77,
            "enum variant has empty brackets",
            &[(75..77, REVIEW, "")],
        ),
    ]
}

pub(super) fn strings(native: bool) -> Vec<Finding> {
    vec![
        warning(
            "clippy::string_add_assign",
            66..75,
            "you assigned the result of adding something to this string. Consider using `String::push_str()` instead",
            &[],
        ),
        warning(
            "clippy::string_add",
            101..114,
            "you added something to a string. Consider using `String::push_str()` instead",
            &[],
        ),
        warning(
            "clippy::manual_string_new",
            128..142,
            "empty String is being created manually",
            &[(128..142, MACHINE, "String::new()")],
        ),
        warning(
            "clippy::manual_string_new",
            156..172,
            "empty String is being created manually",
            &[(156..172, MACHINE, "String::new()")],
        ),
        warning(
            "clippy::manual_ignore_case_cmp",
            263..311,
            "manual case-insensitive ASCII comparison",
            &[(263..311, MACHINE, "x.eq_ignore_ascii_case(y)")],
        ),
        warning(
            "clippy::literal_string_with_formatting_args",
            353..356,
            "this looks like a formatting argument but it is not part of a formatting macro",
            &[],
        ),
        warning(
            "clippy::useless_concat",
            393..408,
            "unneeded use of `concat!` macro",
            &[(393..408, MACHINE, "\"only\"")],
        ),
        warning(
            "clippy::format_push_string",
            448..476,
            "`format!(..)` appended to existing `String`",
            if native {
                &[(
                    448..476,
                    REVIEW,
                    r#"std::fmt::Write::write_fmt(&mut s, format_args!("{}", n)).expect("writing an integer to a String cannot fail")"#,
                )]
            } else {
                &[(448..476, REVIEW, "let _ = write!(s, \"{}\",n)")]
            },
        ),
        warning(
            "clippy::unnecessary_owned_empty_strings",
            536..550,
            "usage of `&String::new()` for a function expecting a `&str` argument",
            &[(536..550, MACHINE, "\"\"")],
        ),
    ]
}

/// Other source locations and the origin of the diagnostic. Expansion sites belong to the driver.
pub(super) fn context(hit: &Finding) -> (bool, Vec<Range<usize>>) {
    let one = |span| (false, std::iter::once(span).collect());
    match (hit.rule, hit.range.start) {
        ("clippy::many_single_char_names", 28) => (false, vec![35..36, 42..43, 59..60, 74..75, 89..90, 104..105]),
        ("clippy::similar_names", 147) => one(121..131),
        ("clippy::redundant_comparisons", 587) => one(593..601),
        ("clippy::match_overlapping_arm", 736) => one(746..751),
        ("clippy::match_same_arms", 786) => one(792..796),
        ("clippy::collapsible_match", 1553) => (false, vec![1542..1547, 1560..1567]),
        ("clippy::significant_drop_in_scrutinee", 1696) => one(1749..1749),
        ("clippy::char_indices_as_byte_indices", 437) => (false, vec![394..395, 412..423]),
        ("clippy::needless_range_loop", 513) => one(530..534),
        ("clippy::manual_flatten", 1303) => one(1316..1344),
        ("clippy::needless_range_loop", 1652) => one(1666..1671),
        ("clippy::missing_panics_doc", 802) => one(823..833),
        ("clippy::doc_paragraphs_missing_punctuation", 360) => (true, vec![]),
        ("clippy::doc_markdown", 116) => (true, vec![]),
        ("clippy::doc_markdown", 147) => (true, vec![]),
        ("clippy::doc_markdown", 171) => (true, vec![]),
        ("clippy::overly_complex_bool_expr", 843) => one(854..855),
        ("clippy::if_same_then_else", 372) => one(383..388),
        ("clippy::ifs_same_cond", 405) => one(421..422),
        ("clippy::shadow_same", 216) => one(121..126),
        ("clippy::shadow_reuse", 231) => one(216..217),
        ("clippy::shadow_unrelated", 250) => one(231..232),
        ("clippy::used_underscore_binding", 288) => one(265..270),
        ("clippy::let_underscore_untyped", 303) => one(308..309),
        ("clippy::let_underscore_untyped", 453) => one(458..459),
        ("clippy::let_and_return", 673) => one(650..668),
        ("clippy::redundant_locals", 698) => one(689..690),
        ("clippy::shadow_same", 702) => one(689..690),
        ("clippy::drop_non_drop", 446) => one(451..459),
        ("clippy::forget_non_drop", 491) => one(503..511),
        ("clippy::multiple_inherent_impl", 544) => one(495..543),
        _ => (false, vec![]),
    }
}
