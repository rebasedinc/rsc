//! Pinned expectations from the six stock inputs. Each range uses original file bytes.
//! Keep driver edits here even when the native comparison lacks proof for a proposal.

use super::{
    batches::{MACHINE, PLACEHOLDERS, REVIEW, UNSPECIFIED, warning},
    spelling::Finding,
};
use std::ops::Range;

pub(super) const VARIANTS: &str = include_str!("stock/variants.rs");

pub(super) fn variants(native: bool) -> Vec<Finding> {
    let hit = |line, text, rule, message, edits: &[(Range<usize>, &'static str, &str)]| {
        warning(VARIANTS, line, text, rule, message, edits)
    };
    vec![
        hit(
            7,
            "a.and_then(|x| Some(x + 1))",
            "clippy::bind_instead_of_map",
            "using `Option.and_then(|x| Some(y))`, which is more succinctly expressed as `map(|x| y)`",
            &[(12..39, MACHINE, "a.map(|x| x + 1)")],
        ),
        hit(
            9,
            "map(|x| x.checked_add(1)).flatten()",
            "clippy::map_flatten",
            "called `map(..).flatten()` on `Option`",
            &[(14..49, MACHINE, "and_then(|x| x.checked_add(1))")],
        ),
        hit(
            10,
            "a.map(|x| x + 1).unwrap_or(3)",
            "clippy::map_unwrap_or",
            "called `map(<f>).unwrap_or(<a>)` on an `Option` value",
            &[
                (14..17, MACHINE, "map_or"),
                (28..41, MACHINE, ""),
                (18..18, MACHINE, "3, "),
            ],
        ),
        hit(
            11,
            "a.map(|x| x > 1).unwrap_or(false)",
            "clippy::map_unwrap_or",
            "called `map(<f>).unwrap_or(false)` on an `Option` value",
            &[(14..17, MACHINE, "is_some_and"), (28..45, MACHINE, "")],
        ),
        hit(
            12,
            "a.map_or(false, |x| x > 1)",
            "clippy::unnecessary_map_or",
            "this `map_or` can be simplified",
            &[(14..20, MACHINE, "is_some_and"), (21..28, MACHINE, "")],
        ),
        hit(
            14,
            "a.map_or(Err(\"bad\"), |x| Ok(x))",
            "clippy::manual_ok_or",
            "this pattern reimplements `Option::ok_or`",
            &[(12..43, MACHINE, "a.ok_or(\"bad\")")],
        ),
        hit(
            16,
            "a.and_then(|x| b.map(|y| (x, y)))",
            "clippy::manual_option_zip",
            "manual implementation of `Option::zip`",
            &[(12..45, MACHINE, "a.zip(b)")],
        ),
        hit(
            18,
            "a.zip(None::<u8>)",
            "clippy::option_zip_none",
            "calling `.zip()` on an `Option` where one side is `None` always returns `None`",
            if native {
                &[]
            } else {
                &[(14..29, REVIEW, "map(|n| (n, None::<u8>))")]
            },
        ),
        hit(
            19,
            "a.map_or_else(load, |x| x)",
            "clippy::unnecessary_option_map_or_else",
            "unused \"map closure\" when calling `Option::map_or_else` value",
            &[(14..38, MACHINE, "unwrap_or_else(load)")],
        ),
        hit(
            20,
            "r.map_or_else(|_| load(), |x| x)",
            "clippy::unnecessary_result_map_or_else",
            "unused \"map closure\" when calling `Result::map_or_else` value",
            &[(14..44, MACHINE, "unwrap_or_else(|_| load())")],
        ),
        hit(
            21,
            "|_|",
            "clippy::map_err_ignore",
            "`map_err(|_|...` wildcard pattern discards the original error",
            &[],
        ),
        hit(
            23,
            "unwrap_or(load())",
            "clippy::or_fun_call",
            "function call inside of `unwrap_or`",
            &[(14..31, PLACEHOLDERS, "unwrap_or_else(load)")],
        ),
        hit(
            24,
            "a.unwrap_or_else(|| 7)",
            "clippy::unnecessary_lazy_evaluations",
            "unnecessary closure used to substitute value for `Option::None`",
            &[(14..34, MACHINE, "unwrap_or(7)")],
        ),
        hit(
            26,
            "unwrap_or(String::new())",
            "clippy::unwrap_or_default",
            "use of `unwrap_or` to construct default value",
            &[(14..38, MACHINE, "unwrap_or_default()")],
        ),
        hit(
            27,
            "expect(&format!(\"missing {flag}\"))",
            "clippy::expect_fun_call",
            "function call inside of `expect`",
            &[(14..48, MACHINE, "unwrap_or_else(|| panic!(\"missing {flag}\"))")],
        ),
        hit(
            29,
            "Some(5u32).unwrap()",
            "clippy::unnecessary_literal_unwrap",
            "used `unwrap()` on `Some` value",
            &[(12..17, MACHINE, ""), (21..31, MACHINE, "")],
        ),
        hit(
            32,
            "flag.then_some(1).unwrap_or(2)",
            "clippy::obfuscated_if_else",
            "this method chain can be written more clearly with `if .. else ..`",
            &[(12..42, MACHINE, "if flag { 1 } else { 2 }")],
        ),
        hit(
            33,
            "text.as_deref()",
            "clippy::needless_option_as_deref",
            "derefed type is same as origin",
            &[(12..27, MACHINE, "text")],
        ),
        hit(
            35,
            "a.clone().take()",
            "clippy::needless_option_take",
            "called `Option::take()` on a temporary value",
            &[(21..28, MACHINE, "")],
        ),
        hit(
            39,
            "map",
            "clippy::manual_inspect",
            "using `map` over `inspect`",
            &[
                (19..19, MACHINE, "&"),
                (14..17, MACHINE, "inspect"),
                (32..34, MACHINE, ""),
            ],
        ),
        hit(
            47,
            "a.and_then(|_| b)",
            "clippy::unnecessary_lazy_evaluations",
            "unnecessary closure used to substitute value for `Option::None`",
            &[(6..21, MACHINE, "and(b)")],
        ),
        hit(
            50,
            "Some(9).filter(|_| flag)",
            "clippy::some_filter",
            "use of `Some(x).filter(|_| predicate)`",
            &[(12..36, REVIEW, "flag.then_some(9)")],
        ),
        hit(
            52,
            "a.map(|x| x > 7) == Some(true)",
            "clippy::manual_is_variant_and",
            "called `.map() == Some()`",
            &[(12..42, MACHINE, "a.is_some_and(|x| x > 7)")],
        ),
        hit(
            53,
            "map(|x| x > 7).unwrap_or_default()",
            "clippy::manual_is_variant_and",
            "called `map(<f>).unwrap_or_default()` on an `Option` value",
            &[(14..48, MACHINE, "is_some_and(|x| x > 7)")],
        ),
        hit(
            56,
            "a.and_then(|x| x.checked_add(2))",
            "clippy::return_and_then",
            "use the `?` operator instead of an `and_then` call",
            &[(4..36, MACHINE, "let x = a?;\n    x.checked_add(2)")],
        ),
        hit(
            59,
            "s.as_ref().map(std::ops::Deref::deref)",
            "clippy::option_as_ref_deref",
            "called `.as_ref().map(std::ops::Deref::deref)` on an `Option` value",
            &[(12..50, MACHINE, "s.as_deref()")],
        ),
    ]
}

pub(super) const ADAPTERS: &str = include_str!("stock/adapters.rs");

pub(super) fn adapters(native: bool) -> Vec<Finding> {
    let hit = |line, text, rule, message, edits: &[(Range<usize>, &'static str, &str)]| {
        warning(ADAPTERS, line, text, rule, message, edits)
    };
    vec![
        hit(
            5,
            "it.by_ref().peekable().peek()",
            "clippy::by_ref_peekable_peek",
            concat!(
                "calling `.by_ref().peekable().peek()` will advance the underlying iterator ",
                "and consume its first output",
            ),
            &[(14..41, REVIEW, ".next().as_ref()")],
        ),
        hit(
            7,
            "into_iter",
            "clippy::into_iter_on_ref",
            "this `.into_iter()` call is equivalent to `.iter()` and will not consume the `slice`",
            &[(14..23, MACHINE, "iter")],
        ),
        hit(
            9,
            "cloned",
            "clippy::cloned_instead_of_copied",
            "used `cloned` where `copied` could be used instead",
            &[(21..27, MACHINE, "copied")],
        ),
        hit(
            11,
            "words.iter().cloned().count()",
            "clippy::redundant_iter_cloned",
            "unneeded cloning of iterator items",
            &[(24..41, MACHINE, ".count()")],
        ),
        hit(
            12,
            "words.iter().cloned().take(2)",
            "clippy::iter_overeager_cloned",
            "unnecessarily eager cloning of iterator items",
            &[(24..41, MACHINE, ".take(2).cloned()")],
        ),
        hit(
            14,
            "filter_map(|x| (*x != 0).then(|| x + 1))",
            "clippy::filter_map_bool_then",
            "usage of `bool::then` in `filter_map`",
            &[(21..61, MACHINE, "filter(|&x| (*x != 0)).map(|x| x + 1)")],
        ),
        hit(
            15,
            "flat_map",
            "clippy::flat_map_option",
            "used `flat_map` where `filter_map` could be used instead",
            &[(21..29, MACHINE, "filter_map")],
        ),
        hit(
            17,
            "filter_map(|x| Some(x + 1))",
            "clippy::unnecessary_filter_map",
            "this `.filter_map(..)` can be written more simply using `.map(..)`",
            &[],
        ),
        hit(
            18,
            "find_map(|x| Some(x + 1))",
            "clippy::unnecessary_find_map",
            "this `.find_map(..)` can be written more simply using `.map(..).next()`",
            &[],
        ),
        Finding {
            related: Some((935..938, "call `fold` instead".to_owned())),
            advice: Some(("help", "... and use the `write!` macro here".to_owned())),
            ..hit(
                21,
                "a.iter().map(|x| format!(\"{x}\")).collect::<String>()",
                "clippy::format_collect",
                "use of `format!` to build up a string from an iterator",
                &[],
            )
        },
        hit(
            22,
            "a.iter().map(|x| x + 1).count()",
            "clippy::suspicious_map",
            "this call to `map()` won't have an effect on the call to `count()`",
            &[],
        ),
        hit(
            23,
            "collect::<Vec<_>>().len()",
            "clippy::needless_collect",
            "avoid using `collect()` when not needed",
            &[(36..61, MACHINE, "count()")],
        ),
        hit(
            24,
            "map(|x| *x > 0).all(|x| x)",
            "clippy::map_all_any_identity",
            "usage of `.map(...).all(identity)`",
            &[(21..47, MACHINE, "all(|x| *x > 0)")],
        ),
        hit(
            26,
            "fold(0, |sum, x| sum + x)",
            "clippy::unnecessary_fold",
            "this `.fold` can be written more succinctly using another method",
            &[(21..46, MACHINE, "sum::<u32>()")],
        ),
        hit(
            27,
            "fold(Some(0u32), |sum, x| sum?.checked_add(*x))",
            "clippy::manual_try_fold",
            "usage of `Iterator::fold` on a type that implements `Try`",
            if native {
                &[(21..68, REVIEW, "try_fold(0u32, |sum, x| sum.checked_add(*x))")]
            } else {
                &[(21..68, PLACEHOLDERS, "try_fold(0u32, |sum, x| ...)")]
            },
        ),
        hit(
            29,
            "a.iter().map(|_| Ok::<(), u8>(())).collect::<Result<(), _>>()",
            "clippy::map_collect_result_unit",
            "`.map().collect()` can be replaced with `.try_for_each()`",
            &[(12..73, MACHINE, "a.iter().try_for_each(|_| Ok::<(), u8>(()))")],
        ),
        hit(
            31,
            "m.iter().map(|(_, v)| v)",
            "clippy::iter_kv_map",
            "iterating on a map's values",
            &[(12..36, MACHINE, "m.values()")],
        ),
        hit(
            35,
            "(0..n).map(|_| 1)",
            "clippy::map_with_unused_argument_over_ranges",
            "map of a closure that does not depend on its parameter over a range",
            &[(12..22, REVIEW, "std::iter::repeat_n"), (23..28, REVIEW, "1, n")],
        ),
        hit(
            37,
            "std::iter::repeat(4).take(n)",
            "clippy::manual_repeat_n",
            "this `repeat().take()` can be written more concisely",
            &[(12..40, MACHINE, "std::iter::repeat_n(4, n)")],
        ),
        hit(
            38,
            "std::iter::repeat(\"ab\").take(n).collect::<String>()",
            "clippy::manual_str_repeat",
            "manual implementation of `str::repeat` using iterators",
            &[(12..63, MACHINE, "\"ab\".repeat(n)")],
        ),
        hit(
            38,
            "std::iter::repeat(\"ab\").take(n)",
            "clippy::manual_repeat_n",
            "this `repeat().take()` can be written more concisely",
            &[(12..43, MACHINE, "std::iter::repeat_n(\"ab\", n)")],
        ),
        hit(
            39,
            "[7u8].into_iter()",
            "clippy::iter_on_single_items",
            "`into_iter` call on a collection with only one item",
            &[(12..29, REVIEW, "std::iter::once(7u8)")],
        ),
        hit(
            41,
            "[].into_iter()",
            "clippy::iter_on_empty_collections",
            "`into_iter` call on an empty collection",
            &[(25..39, REVIEW, "std::iter::empty()")],
        ),
        hit(
            44,
            "bytes.iter().filter(|x| **x == 65).count()",
            "clippy::naive_bytecount",
            "you appear to be counting bytes the naive way",
            if native {
                &[]
            } else {
                &[(12..54, REVIEW, "bytecount::count(bytes, 65)")]
            },
        ),
        hit(
            46,
            "inspect(|x| see(*x)).for_each(|_| ())",
            "clippy::inspect_for_each",
            "called `inspect(..).for_each(..)` on an `Iterator`",
            &[],
        ),
        hit(
            49,
            "filter(|x| x.is_some()).map(|x| x.unwrap())",
            "clippy::option_filter_map",
            "`filter` for `Some` followed by `unwrap`",
            &[(32..75, MACHINE, "flatten()")],
        ),
        hit(
            50,
            "filter(|x| x.is_ok()).map(|x| x.unwrap())",
            "clippy::result_filter_map",
            "`filter` for `Ok` followed by `unwrap`",
            &[(32..73, MACHINE, "flatten()")],
        ),
        hit(
            53,
            "find(|x| x.is_some()).map(|x| x.unwrap())",
            "clippy::manual_find_map",
            "`find(..).map(..)` can be simplified as `find_map(..)`",
            &[(21..62, MACHINE, "find_map(|x| *x)")],
        ),
        hit(
            54,
            "filter(|x| x.is_some()).map(|x| x.unwrap())",
            "clippy::option_filter_map",
            "`filter` for `Some` followed by `unwrap`",
            &[(21..64, MACHINE, "flatten()")],
        ),
        hit(
            58,
            "[1, 2, 3].iter().skip(4)",
            "clippy::iter_out_of_bounds",
            "this `.skip()` call skips more items than the iterator will produce",
            &[],
        ),
        hit(
            60,
            "a.iter().zip(0..a.len())",
            "clippy::range_zip_with_len",
            "using `.zip()` with a range and `.len()`",
            &[(12..36, REVIEW, "a.iter().enumerate()")],
        ),
        Finding {
            related: Some((
                2759..2770,
                concat!(
                    "the suggestion might change the behavior of the program when merging `filter` and `map`, ",
                    "because this expression potentially contains side effects and will only execute once",
                )
                .to_owned(),
            )),
            ..hit(
                61,
                "filter(|n| convert(*n).is_some()).map(|x| convert(x).unwrap())",
                "clippy::manual_filter_map",
                "`filter(..).map(..)` can be simplified as `filter_map(..)`",
                if native {
                    &[]
                } else {
                    &[(19..81, REVIEW, "filter_map(|x| convert(x))")]
                },
            )
        },
    ]
}

pub(super) const CONTAINERS: &str = include_str!("stock/containers.rs");

pub(super) fn containers(native: bool) -> Vec<Finding> {
    let hit = |line, text, rule, message, edits: &[(Range<usize>, &'static str, &str)]| {
        warning(CONTAINERS, line, text, rule, message, edits)
    };
    vec![
        Finding {
            advice: Some(("help", "consider using `as_chunks::<4>()` instead".to_owned())),
            ..hit(
                4,
                "chunks_exact(4)",
                "clippy::chunks_exact_to_as_chunks",
                "using `chunks_exact` with a constant chunk size",
                &[],
            )
        },
        hit(
            6,
            "drain(..)",
            "clippy::iter_with_drain",
            "`drain(..)` used on a `Vec`",
            if native {
                &[]
            } else {
                &[(14..23, REVIEW, "into_iter()")]
            },
        ),
        hit(
            8,
            "a.truncate(0)",
            "clippy::manual_clear",
            "truncating to zero length",
            &[(6..17, MACHINE, "clear()")],
        ),
        hit(
            10,
            "a.resize(0, 1)",
            "clippy::vec_resize_to_zero",
            "emptying a vector with `resize`",
            &[(6..18, REVIEW, "clear()")],
        ),
        hit(
            12,
            "a.drain(..).collect::<Vec<_>>()",
            "clippy::drain_collect",
            "draining all elements of a collection into a new collection of the same type",
            &[(12..43, MACHINE, "std::mem::take(&mut a)")],
        ),
        hit(
            12,
            "drain(..)",
            "clippy::iter_with_drain",
            "`drain(..)` used on a `Vec`",
            if native {
                &[]
            } else {
                &[(14..23, REVIEW, "into_iter()")]
            },
        ),
        hit(
            13,
            "drain(..)",
            "clippy::iter_with_drain",
            "`drain(..)` used on a `Vec`",
            if native {
                &[]
            } else {
                &[(14..23, REVIEW, "into_iter()")]
            },
        ),
        hit(
            14,
            "a.extend(b.drain(..))",
            "clippy::extend_with_drain",
            "use of `extend` instead of `append` for moving the full contents of a second `Vec`",
            &[(4..25, MACHINE, "a.append(&mut b)")],
        ),
        hit(
            14,
            "drain(..)",
            "clippy::iter_with_drain",
            "`drain(..)` used on a `Vec`",
            if native {
                &[]
            } else {
                &[(15..24, REVIEW, "into_iter()")]
            },
        ),
        hit(
            16,
            "slice.get(i).unwrap()",
            "clippy::get_unwrap",
            "called `.get().unwrap()` on a slice",
            &[(12..33, MACHINE, "&slice[i]")],
        ),
        hit(
            18,
            "slice.first().is_some()",
            "clippy::unnecessary_first_then_check",
            "unnecessary use of `first().is_some()` to check if slice is not empty",
            &[(12..35, MACHINE, "!slice.is_empty()")],
        ),
        hit(
            22,
            "a.sort()",
            "clippy::stable_sort_primitive",
            "used `sort` on primitive type `u32`",
            &[(4..12, MACHINE, "a.sort_unstable()")],
        ),
        hit(
            24,
            "a.sort_by(|x, y| x.cmp(y))",
            "clippy::unnecessary_sort_by",
            "consider using `sort`",
            &[(6..30, MACHINE, "sort()")],
        ),
        hit(
            26,
            "[1, 2].is_empty()",
            "clippy::const_is_empty",
            "this expression always evaluates to false",
            &[],
        ),
        hit(
            28,
            ".as_slice()",
            "clippy::unnecessary_as_slice",
            "this `as_slice` is unnecessary because the following method (`len`) can be called on `Vec` directly",
            &[(13..24, MACHINE, "")],
        ),
        hit(
            29,
            ".as_slice()",
            "clippy::unnecessary_as_slice",
            "this `as_slice` is unnecessary because the following method (`iter`) can be called on `Vec` directly",
            &[(13..24, MACHINE, "")],
        ),
        hit(
            33,
            "drain(..)",
            "clippy::clear_with_drain",
            "`drain` used to clear a `Vec`",
            &[(6..15, MACHINE, "clear()")],
        ),
        hit(
            35,
            "get(&2).is_some()",
            "clippy::unnecessary_get_then_check",
            "unnecessary use of `get(&2).is_some()`",
            &[(16..33, REVIEW, "contains_key(&2)")],
        ),
    ]
}

pub(super) const TEXTUAL: &str = include_str!("stock/textual.rs");

pub(super) fn textual(native: bool) -> Vec<Finding> {
    let hit = |line, text, rule, message, edits: &[(Range<usize>, &'static str, &str)]| {
        warning(TEXTUAL, line, text, rule, message, edits)
    };
    vec![
        hit(
            4,
            "s.ends_with(\".rs\")",
            "clippy::case_sensitive_file_extension_comparisons",
            "case-sensitive file extension comparison",
            &[(
                12..30,
                REVIEW,
                "std::path::Path::new(s)\n        .extension()\n        .is_some_and(|ext| ext.eq_ignore_ascii_case(\"rs\"))",
            )],
        ),
        hit(
            6,
            "replace('a', \"_\").replace('b', \"_\")",
            "clippy::collapsible_str_replace",
            "used consecutive `str::replace` call",
            &[(14..49, MACHINE, "replace(['a', 'b'], \"_\")")],
        ),
        hit(
            10,
            "CStr::from_bytes_with_nul(b\"hello\\0\").unwrap()",
            "clippy::manual_c_str_literals",
            "calling `CStr::new` with a byte string literal",
            &[(12..58, MACHINE, "c\"hello\"")],
        ),
        hit(
            12,
            "s.chars().all(|x| x.is_ascii())",
            "clippy::needless_character_iteration",
            "checking if a string is ascii using iterators",
            &[(12..43, MACHINE, "s.is_ascii()")],
        ),
        hit(
            14,
            "s.splitn(2, ',').nth(1)",
            "clippy::manual_split_once",
            "manual implementation of `split_once`",
            &[(12..35, MACHINE, "s.split_once(',').map(|x| x.1)")],
        ),
        hit(
            15,
            "s.splitn(3, ',')",
            "clippy::needless_splitn",
            "unnecessary use of `splitn`",
            &[(12..28, MACHINE, "s.split(',')")],
        ),
        hit(
            16,
            "s.splitn(1, ',')",
            "clippy::suspicious_splitn",
            "`splitn` called with `1` split",
            &[],
        ),
        hit(
            18,
            "as_str().as_bytes",
            "clippy::redundant_as_str",
            "this `as_str` is redundant and can be removed as the method immediately following exists on `String` too",
            &[(18..35, MACHINE, "as_bytes")],
        ),
        hit(
            22,
            "\"abcd\".chars().any(|x| x == c)",
            "clippy::string_lit_chars_any",
            "usage of `.chars().any(...)` to check if a char matches any from a string literal",
            &[(12..42, MACHINE, "matches!(c, 'a' | 'b' | 'c' | 'd')")],
        ),
        hit(
            29,
            "std::str::from_utf8(&s.as_bytes()[1..4])",
            "clippy::string_from_utf8_as_bytes",
            "calling a slice of `as_bytes()` with `from_utf8` should be not necessary",
            if native {
                &[]
            } else {
                &[(12..52, REVIEW, "Some(&s[1..4])")]
            },
        ),
        hit(
            30,
            "&s.to_owned()",
            "clippy::unnecessary_to_owned",
            "unnecessary use of `to_owned`",
            &[(11..24, MACHINE, "s")],
        ),
        hit(
            35,
            "rr.to_string()",
            "clippy::inefficient_to_string",
            "calling `to_string` on `&&str`",
            &[(12..26, MACHINE, "(*rr).to_string()")],
        ),
    ]
}

pub(super) const RESOURCES: &str = include_str!("stock/resources.rs");

pub(super) fn resources(native: bool) -> Vec<Finding> {
    let hit = |line, text, rule, message, edits: &[(Range<usize>, &'static str, &str)]| {
        warning(RESOURCES, line, text, rule, message, edits)
    };
    vec![
        hit(
            8,
            "io::Error::new(io::ErrorKind::Other, \"bad\")",
            "clippy::io_other_error",
            "this can be `std::io::Error::other(_)`",
            &[(23..26, MACHINE, "other"), (27..49, MACHINE, "")],
        ),
        hit(
            10,
            "Ipv4Addr::new(127, 0, 0, 1)",
            "clippy::ip_constant",
            "hand-coded well-known IP address",
            &[(22..39, MACHINE, "LOCALHOST")],
        ),
        hit(
            12,
            "\"/tmp\"",
            "clippy::join_absolute_paths",
            "argument to `Path::join` starts with a path separator",
            if native {
                &[]
            } else {
                &[
                    (22..28, UNSPECIFIED, "\"tmp\""),
                    (12..29, UNSPECIFIED, "PathBuf::from(\"/tmp\")"),
                ]
            },
        ),
        hit(
            14,
            "\"/tmp\"",
            "clippy::path_buf_push_overwrite",
            "calling `push` with '/' or '\\' (file system root) will overwrite the previous path definition",
            &[(11..17, REVIEW, "\"tmp\"")],
        ),
        hit(
            16,
            "base.ends_with(\".md\")",
            "clippy::path_ends_with_ext",
            "this looks like a failed attempt at checking for the file extension",
            &[(12..33, REVIEW, "base.extension().is_some_and(|ext| ext == \"md\")")],
        ),
        hit(
            18,
            "\"-n hello\"",
            "clippy::suspicious_command_arg_space",
            "single argument that looks like it should be multiple arguments",
            &[(33..36, REVIEW, "args"), (37..47, REVIEW, "[\"-n\", \"hello\"]")],
        ),
        hit(
            20,
            "create(true)",
            "clippy::suspicious_open_options",
            "file opened with `create`, but `truncate` behavior not defined",
            &[(55..55, REVIEW, ".truncate(true)")],
        ),
        hit(
            22,
            "OpenOptions::new().read(true).truncate(true).open(base)",
            "clippy::nonsensical_open_options",
            "file opened with `truncate` and `read`",
            &[],
        ),
        hit(
            25,
            "f.seek(SeekFrom::Current(0))",
            "clippy::seek_from_current",
            "using `SeekFrom::Current` to start from current position",
            &[(4..32, MACHINE, "f.stream_position()")],
        ),
        hit(
            29,
            "f.read_to_end(&mut buffer)",
            "clippy::verbose_file_reads",
            "use of `File::read_to_end`",
            &[],
        ),
        hit(
            30,
            "f.bytes()",
            "clippy::unbuffered_bytes",
            "calling .bytes() is very inefficient when data is not in memory",
            &[],
        ),
        Finding {
            related: Some((
                1211..1225,
                concat!(
                    "this expression returning a `std::io::Lines` may produce an infinite number of `Err` ",
                    "in case of a read error",
                )
                .to_owned(),
            )),
            ..hit(
                31,
                "filter_map(Result::ok)",
                "clippy::lines_filter_map_ok",
                "`filter_map()` will run forever if the iterator repeatedly produces an `Err`",
                &[(27..49, REVIEW, "map_while(Result::ok)")],
            )
        },
        Finding {
            related: Some((
                1333..1365,
                concat!(
                    "call to `.read_line()` here, which leaves a trailing newline character in the buffer, ",
                    "which in turn will cause the checking to always fail",
                )
                .to_owned(),
            )),
            ..hit(
                37,
                "parse()",
                "clippy::read_line_without_trim",
                "calling `.parse()` on a string without trimming the trailing newline character",
                &[(7..11, MACHINE, "line.trim_end()")],
            )
        },
        hit(
            45,
            "seek(SeekFrom::Start(0))",
            "clippy::seek_to_start_instead_of_rewind",
            "used `seek` to go to the start of the stream",
            &[(6..30, MACHINE, "rewind()")],
        ),
    ]
}

pub(super) const VALUES: &str = include_str!("stock/values.rs");

pub(super) fn values(native: bool) -> Vec<Finding> {
    let hit = |line, text, rule, message, edits: &[(Range<usize>, &'static str, &str)]| {
        warning(VALUES, line, text, rule, message, edits)
    };
    vec![
        hit(
            12,
            "n.clone()",
            "clippy::clone_on_copy",
            "using `clone` on type `u32` which implements the `Copy` trait",
            &[(12..21, MACHINE, "n")],
        ),
        hit(
            14,
            "r.clone()",
            "clippy::clone_on_ref_ptr",
            "using `.clone()` on a ref-counted pointer",
            &[(12..21, UNSPECIFIED, "std::rc::Rc::<u8>::clone(&r)")],
        ),
        hit(
            16,
            "a.to_vec()",
            "clippy::implicit_clone",
            "implicitly cloning a `Vec` by calling `to_vec` on its dereferenced type",
            &[(12..22, MACHINE, "a.clone()")],
        ),
        hit(
            18,
            "cow.to_owned()",
            "clippy::suspicious_to_owned",
            "this `to_owned` call clones the `Cow<'_, str>` itself and does not cause its contents to become owned",
            if native {
                &[]
            } else {
                &[(16..24, REVIEW, "into_owned"), (16..24, REVIEW, "clone")]
            },
        ),
        hit(
            20,
            "w.clone().wake()",
            "clippy::waker_clone_wake",
            "cloning a `Waker` only to wake it",
            &[(4..20, MACHINE, "w.wake_by_ref()")],
        ),
        hit(
            24,
            "n.checked_add(1).unwrap_or(u32::MAX)",
            "clippy::manual_saturating_arithmetic",
            "manual saturating arithmetic",
            &[(12..48, MACHINE, "n.saturating_add(1)")],
        ),
        hit(
            26,
            "n.min(u32::MAX)",
            "clippy::unnecessary_min_or_max",
            "`n` is never greater than `u32::MAX` and has therefore no effect",
            &[(12..27, MACHINE, "n")],
        ),
        hit(
            28,
            "try_into().unwrap()",
            "clippy::unnecessary_fallible_conversions",
            "use of a fallible conversion when an infallible one could be used",
            &[(19..27, MACHINE, "into"), (29..38, MACHINE, "")],
        ),
        hit(
            30,
            "s.as_ref()",
            "clippy::useless_asref",
            "this call to `as_ref` does nothing",
            &[(18..28, MACHINE, "s")],
        ),
        hit(
            33,
            "std::str::from_utf8(b\"ok\").unwrap_unchecked()",
            "clippy::unnecessary_unwrap_unchecked",
            "usage of `unwrap_unchecked` when an `_unchecked` variant of the function exists",
            if native {
                &[]
            } else {
                &[(31..40, REVIEW, "from_utf8_unchecked"), (47..66, REVIEW, "")]
            },
        ),
        hit(
            34,
            "std::str::from_utf8(data).unwrap_unchecked()",
            "clippy::unnecessary_unwrap_unchecked",
            "usage of `unwrap_unchecked` when an `_unchecked` variant of the function exists",
            if native {
                &[]
            } else {
                &[(31..40, REVIEW, "from_utf8_unchecked"), (46..65, REVIEW, "")]
            },
        ),
        hit(
            37,
            "p.offset(2)",
            "clippy::ptr_offset_by_literal",
            "use of `offset` with a literal",
            &[(23..29, MACHINE, "add"), (30..31, MACHINE, "2")],
        ),
        hit(
            38,
            "p.offset(n as isize)",
            "clippy::ptr_offset_with_cast",
            "use of `offset` with a `usize` cast to an `isize`",
            &[(23..29, MACHINE, "add"), (31..40, MACHINE, "")],
        ),
        hit(
            40,
            "q.add(n)",
            "clippy::zst_offset",
            "offset calculation on zero-sized value",
            &[],
        ),
        hit(
            41,
            "value.type_id()",
            "clippy::type_id_on_box",
            "calling `.type_id()` on `Box<dyn Any>`",
            &[(12..17, REVIEW, "(*value)")],
        ),
        hit(
            43,
            "().hash(h)",
            "clippy::unit_hash",
            "this call to `hash` on the unit type will do nothing",
            &[(4..14, REVIEW, "0_u8.hash(h)")],
        ),
        hit(
            45,
            "MaybeUninit::<u32>::uninit().assume_init()",
            "clippy::uninit_assumed_init",
            "this call for this type may be undefined behavior",
            &[],
        ),
        Finding {
            range: 1686..1690,
            ..hit(
                49,
                "lock",
                "clippy::mut_mutex_lock",
                "calling `&mut Mutex::lock` unnecessarily locks an exclusive (mutable) reference",
                &[(18..22, REVIEW, "get_mut")],
            )
        },
        hit(
            50,
            "rw.write()",
            "clippy::readonly_write_lock",
            "this write lock is used only for reading",
            &[(16..26, REVIEW, "rw.read()")],
        ),
        hit(
            55,
            "pub fn new() -> u32 { 0 }",
            "clippy::new_ret_no_self",
            "methods called `new` usually return `Self`",
            &[],
        ),
        hit(
            58,
            "pub fn next(&mut self) -> Option<u32> { None }",
            "clippy::should_implement_trait",
            "method `next` can be confused for the standard trait method `std::iter::Iterator::next`",
            &[],
        ),
        Finding {
            related: Some((2043..2044, "this expression returns a temporary value".to_owned())),
            ..hit(
                61,
                "std::mem::swap(&mut v, &mut 0)",
                "clippy::swap_with_temporary",
                "swapping with a temporary value is inefficient",
                &[(4..34, MACHINE, "v = 0")],
            )
        },
        hit(
            64,
            "unsafe { NonZeroU32::new_unchecked(3) }",
            "clippy::useless_nonzero_new_unchecked",
            "`NonZeroU32::new()` and `Option::unwrap()` can be safely used in a `const` context",
            &[(26..65, MACHINE, "NonZeroU32::new(3).unwrap()")],
        ),
        hit(
            70,
            "self",
            "clippy::wrong_self_convention",
            "methods called `from_*` usually take no `self`",
            &[],
        ),
    ]
}
