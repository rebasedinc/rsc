//! The minimum Rust version at each place of a file, and the version that each rule needs.
//!
//! A rule proposes no item and no syntax that the minimum version does not have. Some items work in a `const` context
//! from a later version only. A call of a trait method does not work there in any stable version.

use std::collections::BTreeSet;

use super::*;

/// The minor number of the pinned toolchain. It has each item of the table.
const NEWEST: u32 = 102;
const NEVER: u32 = u32::MAX;

// A rule, the minor number of the Rust 1.x version that each of its findings needs, and the minor number that a finding in
// a `const` context needs. A need of one form of a rule stands at that form, in `Report::since`.
const NEEDS: [(&str, u32, u32); 97] = [
    ("clippy::allow_attributes", 81, 0),
    ("clippy::allow_attributes_without_reason", 81, 0),
    ("clippy::assert_is_empty", 0, NEVER),
    ("clippy::assigning_clones", 63, 0),
    ("clippy::bool_to_int_with_if", 0, NEVER),
    ("clippy::borrow_as_ptr", 51, 0),
    ("clippy::cast_abs_to_unsigned", 51, 0),
    ("clippy::cast_lossless", 0, NEVER),
    ("clippy::cast_slice_different_sizes", 42, 0),
    ("clippy::cast_slice_from_raw_parts", 42, 0),
    ("clippy::checked_conversions", 34, NEVER),
    ("clippy::chunks_exact_to_as_chunks", 88, 0),
    ("clippy::cloned_ref_to_slice_refs", 28, 63),
    ("clippy::collapsible_str_replace", 58, 0),
    ("clippy::comparison_chain", 0, NEVER),
    ("clippy::deprecated_cfg_attr", 30, 0),
    ("clippy::err_expect", 17, 0),
    ("clippy::filter_map_next", 30, 0),
    ("clippy::from_over_into", 41, 0),
    ("clippy::from_str_radix_10", 0, NEVER),
    ("clippy::if_then_some_else_none", 50, NEVER),
    ("clippy::implicit_saturating_sub", 0, 47),
    ("clippy::index_refutable_slice", 42, 0),
    ("clippy::io_other_error", 74, 0),
    ("clippy::is_digit_ascii_radix", 24, 0),
    ("clippy::iter_filter_is_ok", 29, 0),
    ("clippy::iter_filter_is_some", 29, 0),
    ("clippy::legacy_numeric_constants", 43, 0),
    ("clippy::lines_filter_map_ok", 57, 0),
    ("clippy::manual_assert_eq", 0, NEVER),
    ("clippy::manual_bit_width", 97, 0),
    ("clippy::manual_bits", 53, 0),
    ("clippy::manual_c_str_literals", 77, 0),
    ("clippy::manual_clamp", 50, NEVER),
    ("clippy::manual_dangling_ptr", 84, 0),
    ("clippy::manual_div_ceil", 73, 0),
    ("clippy::manual_filter", 0, NEVER),
    ("clippy::manual_flatten", 29, 0),
    ("clippy::manual_hash_one", 71, 0),
    ("clippy::manual_ilog2", 67, 0),
    ("clippy::manual_is_ascii_check", 24, 47),
    ("clippy::manual_is_finite", 0, 83),
    ("clippy::manual_is_infinite", 0, 83),
    ("clippy::manual_is_multiple_of", 87, 0),
    ("clippy::manual_is_power_of_two", 0, 32),
    ("clippy::manual_isolate_lowest_one", 97, 0),
    ("clippy::manual_let_else", 65, 0),
    ("clippy::manual_main_separator_str", 68, 0),
    ("clippy::manual_map", 0, NEVER),
    ("clippy::manual_non_exhaustive", 40, 0),
    ("clippy::manual_noop_waker", 85, 0),
    ("clippy::manual_ok_err", 0, NEVER),
    ("clippy::manual_option_as_slice", 75, 84),
    ("clippy::manual_option_zip", 46, 0),
    ("clippy::manual_range_contains", 35, NEVER),
    ("clippy::manual_rem_euclid", 38, 52),
    ("clippy::manual_repeat_n", 82, 0),
    ("clippy::manual_slice_fill", 50, 0),
    ("clippy::manual_slice_size_calculation", 0, 85),
    ("clippy::manual_str_repeat", 16, 0),
    ("clippy::manual_strip", 45, 0),
    ("clippy::manual_swap", 0, 85),
    ("clippy::manual_take", 40, 0),
    ("clippy::manual_try_fold", 27, 0),
    ("clippy::manual_unwrap_or", 0, NEVER),
    ("clippy::manual_unwrap_or_default", 0, NEVER),
    ("clippy::match_like_matches_macro", 42, 0),
    ("clippy::match_wild_err_arm", 0, NEVER),
    ("clippy::mem_replace_option_with_some", 31, 0),
    ("clippy::mem_replace_with_default", 40, 0),
    ("clippy::missing_const_for_fn", 46, 0),
    ("clippy::missing_const_for_thread_local", 59, 0),
    ("clippy::non_std_lazy_statics", 80, 0),
    ("clippy::nonnull_unchecked_on_box_ptr", 99, 0),
    ("clippy::option_as_ref_deref", 40, 0),
    ("clippy::option_if_let_else", 0, NEVER),
    ("clippy::ptr_as_ptr", 38, 0),
    ("clippy::ptr_cast_constness", 65, 0),
    ("clippy::ptr_offset_by_literal", 26, 0),
    ("clippy::ptr_offset_with_cast", 26, 0),
    ("clippy::question_mark", 13, NEVER),
    ("clippy::redundant_field_names", 17, 0),
    ("clippy::redundant_static_lifetimes", 17, 0),
    ("clippy::ref_as_ptr", 76, 0),
    ("clippy::repr_packed_without_abi", 74, 0),
    ("clippy::seek_from_current", 51, 0),
    ("clippy::seek_to_start_instead_of_rewind", 55, 0),
    ("clippy::string_lit_chars_any", 42, 0),
    ("clippy::to_digit_is_some", 0, 87),
    ("clippy::tuple_array_conversions", 71, 0),
    ("clippy::unchecked_time_subtraction", 34, 0),
    ("clippy::uninlined_format_args", 58, 0),
    ("clippy::unnecessary_box_pin", 68, 0),
    ("clippy::unnested_or_patterns", 53, 0),
    ("clippy::unused_trait_names", 33, 0),
    ("clippy::useless_nonzero_new_unchecked", 83, 0),
    ("clippy::zero_ptr", 0, 24),
];

// Each row names a pinned rule, in the order of the catalog. The search needs that order.
const _: () = assert!(crate::catalog::listed(&NEEDS));

/// The minor and the patch number of a minimum Rust 1.x version. The minor number is `u32::MAX` when nothing states one.
pub(super) type Version = (u32, u32);

/// The minimum version from each offset of one file, in the order of the offsets.
pub(super) struct Scopes(Vec<(usize, Version)>);

impl Scopes {
    /// Read each `clippy::msrv` attribute of a file. The version `outer` applies outside of them.
    pub(super) fn read(root: Node<'_>, outer: Version) -> Self {
        let mut marks = vec![(0, (known(outer.0), outer.1))];
        if !str::from_utf8(root.source()).is_ok_and(|s| s.contains("clippy::msrv")) {
            return Self(marks);
        }
        // Each scope around the current node: its end and the version after it.
        let mut open: Vec<(usize, Version)> = Vec::new();
        for n in root.descendants() {
            let Some(version) = stated(n) else { continue };
            let span = n.range();
            let closed = open.iter().rposition(|s| s.0 > span.start).map_or(0, |i| i + 1);
            marks.extend(open.drain(closed..).rev());
            let around = marks.last().map_or(outer, |m| m.1);
            marks.push((span.start, version));
            open.push((span.end, around));
        }
        marks.extend(open.into_iter().rev());
        Self(marks)
    }

    /// The minimum version at the offset.
    pub(super) fn at(&self, offset: usize) -> Version {
        let i = self.0.partition_point(|m| m.0 <= offset);
        self.0[..i].last().expect("the first mark is at offset 0").1
    }

    /// Each minor number of the file. The list has at most `NEWEST + 2` entries.
    pub(super) fn minors(&self) -> Vec<u32> {
        let minors: BTreeSet<_> = self.0.iter().map(|m| m.1.0).collect();
        minors.into_iter().collect()
    }
}

/// Whether the minimum version at the offset has what a finding of the rule proposes there.
pub(super) fn met(rule: &str, minor: u32, cx: &Cx<'_>, offset: usize) -> bool {
    let Ok(i) = NEEDS.binary_search_by(|n| n.0.cmp(rule)) else {
        return true;
    };
    let (_, each, constant) = NEEDS[i];
    let minor = minor.min(NEWEST);
    minor >= each && (minor >= constant || !in_constant(cx, offset))
}

// A minor number after the pinned toolchain hides nothing.
fn known(minor: u32) -> u32 {
    if minor > NEWEST { u32::MAX } else { minor }
}

// The version that an attribute of the node states. The inner attributes of a function belong to its body in the tree.
fn stated(n: Node<'_>) -> Option<Version> {
    let body = child(n, N::Block).filter(|_| function(n));
    n.child_nodes()
        .chain(body.into_iter().flat_map(|b| b.child_nodes()))
        .filter(|a| a.kind() == N::Attribute)
        .find_map(|a| {
            let text: String = src(a).split_whitespace().collect();
            let text = text.strip_prefix("#!").or_else(|| text.strip_prefix('#'))?;
            let value = text.strip_prefix("[clippy::msrv=\"1.")?.strip_suffix("\"]")?;
            let (minor, patch) = value.split_once('.').unwrap_or((value, "0"));
            Some((known(minor.parse().ok()?), patch.parse().ok()?))
        })
}

/// Whether the innermost body that holds the offset is a `const` context: the body of a `const fn`, the value of a constant
/// or a static, a `const` block or an array length. A closure and an `async` block are none.
pub(super) fn in_constant(cx: &Cx<'_>, offset: usize) -> bool {
    let step = |found, at: Node<'_>, next: Node<'_>| match at.kind() {
        N::Item if word(at, "fn") => next.kind() == N::Block && word(at, "const"),
        N::Item => word(at, "const") || word(at, "static"),
        N::Expression if closure(at) => false,
        N::Expression if word(at, "const") => true,
        N::Type | N::Aggregate if word(at, "[") && word(at, ";") => {
            found || arg(at).is_some_and(|length| length.range() == next.range())
        }
        _ => found,
    };
    let (mut found, mut at) = (false, cx.root);
    while let Some(next) = at.child_nodes().find(|c| c.range().contains(&offset)) {
        found = step(found, at, next);
        if next.kind() == N::Argument {
            // The rules of a macro can write the item around its argument.
            let around: Vec<_> = cx.krate.types.around(cx.file, &next.range()).map(|(_, n)| n).collect();
            found = around
                .windows(2)
                .rev()
                .fold(found, |found, pair| step(found, pair[1], pair[0]));
        }
        at = next;
    }
    found
}
