//! Review these names against Rust's src/tools/clippy/clippy_lints/src/deprecated_lints.rs.
//! The driver omits them from help. Check each mapping before generating project selectors.
//! Source: rust-lang/rust 61893d563 (Rust Project Developers, MIT OR Apache-2.0).

use std::collections::{BTreeMap, BTreeSet};
use std::process::Stdio;

use super::help::Lint;
use crate::{compare, pinned_channel};

// Driver help cannot reveal a new alias. Require a source review on every pin change.
const REVIEWED_CHANNEL: &str = "nightly-2026-12-05";

pub(super) const RENAMED: &[(&str, &str)] = &[
    ("clippy::almost_complete_letter_range", "clippy::almost_complete_range"),
    ("clippy::blacklisted_name", "clippy::disallowed_names"),
    ("clippy::block_in_if_condition_expr", "clippy::blocks_in_conditions"),
    ("clippy::block_in_if_condition_stmt", "clippy::blocks_in_conditions"),
    ("clippy::blocks_in_if_conditions", "clippy::blocks_in_conditions"),
    ("clippy::box_vec", "clippy::box_collection"),
    ("clippy::cast_ref_to_mut", "invalid_reference_casting"),
    ("clippy::clone_double_ref", "suspicious_double_ref_op"),
    ("clippy::cmp_nan", "invalid_nan_comparisons"),
    ("clippy::const_static_lifetime", "clippy::redundant_static_lifetimes"),
    ("clippy::cyclomatic_complexity", "clippy::cognitive_complexity"),
    ("clippy::derive_hash_xor_eq", "clippy::derived_hash_with_manual_eq"),
    ("clippy::disallowed_method", "clippy::disallowed_methods"),
    ("clippy::disallowed_type", "clippy::disallowed_types"),
    ("clippy::double_neg", "double_negations"),
    ("clippy::drop_bounds", "drop_bounds"),
    ("clippy::drop_copy", "dropping_copy_types"),
    ("clippy::drop_ref", "dropping_references"),
    ("clippy::empty_enum", "clippy::empty_enums"),
    (
        "clippy::eval_order_dependence",
        "clippy::mixed_read_write_in_expression",
    ),
    ("clippy::filter_map", "clippy::manual_filter_map"),
    ("clippy::find_map", "clippy::manual_find_map"),
    (
        "clippy::fn_address_comparisons",
        "unpredictable_function_pointer_comparisons",
    ),
    ("clippy::fn_null_check", "useless_ptr_null_checks"),
    ("clippy::for_loop_over_option", "for_loops_over_fallibles"),
    ("clippy::for_loop_over_result", "for_loops_over_fallibles"),
    ("clippy::for_loops_over_fallibles", "for_loops_over_fallibles"),
    ("clippy::forget_copy", "forgetting_copy_types"),
    ("clippy::forget_ref", "forgetting_references"),
    ("clippy::identity_conversion", "clippy::useless_conversion"),
    (
        "clippy::if_let_redundant_pattern_matching",
        "clippy::redundant_pattern_matching",
    ),
    ("clippy::if_let_some_result", "clippy::match_result_ok"),
    (
        "clippy::incorrect_clone_impl_on_copy_type",
        "clippy::non_canonical_clone_impl",
    ),
    (
        "clippy::incorrect_partial_ord_impl_on_ord_type",
        "clippy::non_canonical_partial_ord_impl",
    ),
    ("clippy::integer_arithmetic", "clippy::arithmetic_side_effects"),
    ("clippy::into_iter_on_array", "array_into_iter"),
    ("clippy::invalid_atomic_ordering", "invalid_atomic_ordering"),
    ("clippy::invalid_null_ptr_usage", "invalid_null_arguments"),
    ("clippy::invalid_ref", "invalid_value"),
    ("clippy::invalid_utf8_in_unchecked", "invalid_from_utf8_unchecked"),
    ("clippy::large_stack_frames", "clippy::large_unopt_stack_frames"),
    ("clippy::let_underscore_drop", "let_underscore_drop"),
    ("clippy::logic_bug", "clippy::overly_complex_bool_expr"),
    ("clippy::maybe_misused_cfg", "unexpected_cfgs"),
    ("clippy::mem_discriminant_non_enum", "enum_intrinsics_non_enums"),
    ("clippy::mismatched_target_os", "unexpected_cfgs"),
    ("clippy::needless_if", "clippy::needless_ifs"),
    ("clippy::new_without_default_derive", "clippy::new_without_default"),
    ("clippy::option_and_then_some", "clippy::bind_instead_of_map"),
    ("clippy::option_expect_used", "clippy::expect_used"),
    ("clippy::option_map_unwrap_or", "clippy::map_unwrap_or"),
    ("clippy::option_map_unwrap_or_else", "clippy::map_unwrap_or"),
    ("clippy::option_unwrap_used", "clippy::unwrap_used"),
    (
        "clippy::overflow_check_conditional",
        "clippy::panicking_overflow_checks",
    ),
    ("clippy::panic_params", "non_fmt_panics"),
    (
        "clippy::positional_named_format_parameters",
        "named_arguments_used_positionally",
    ),
    ("clippy::ref_in_deref", "clippy::needless_borrow"),
    ("clippy::result_expect_used", "clippy::expect_used"),
    ("clippy::result_map_unwrap_or_else", "clippy::map_unwrap_or"),
    ("clippy::result_unwrap_used", "clippy::unwrap_used"),
    ("clippy::reverse_range_loop", "clippy::reversed_empty_ranges"),
    ("clippy::single_char_push_str", "clippy::single_char_add_str"),
    ("clippy::stutter", "clippy::module_name_repetitions"),
    ("clippy::temporary_cstring_as_ptr", "dangling_pointers_from_temporaries"),
    (
        "clippy::thread_local_initializer_can_be_made_const",
        "clippy::missing_const_for_thread_local",
    ),
    ("clippy::to_string_in_display", "clippy::recursive_format_impl"),
    ("clippy::transmute_float_to_int", "unnecessary_transmutes"),
    ("clippy::transmute_int_to_char", "unnecessary_transmutes"),
    ("clippy::transmute_int_to_float", "unnecessary_transmutes"),
    ("clippy::transmute_num_to_bytes", "unnecessary_transmutes"),
    (
        "clippy::unchecked_duration_subtraction",
        "clippy::unchecked_time_subtraction",
    ),
    ("clippy::undropped_manually_drops", "undropped_manually_drops"),
    ("clippy::unknown_clippy_lints", "unknown_lints"),
    ("clippy::unused_label", "unused_labels"),
    ("clippy::unwrap_or_else_default", "clippy::unwrap_or_default"),
    (
        "clippy::vtable_address_comparisons",
        "ambiguous_wide_pointer_comparisons",
    ),
    ("clippy::zero_width_space", "clippy::invisible_characters"),
];

const REMOVED: &[&str] = &[
    "clippy::assign_ops",
    "clippy::extend_from_slice",
    "clippy::from_iter_instead_of_collect",
    "clippy::match_on_vec_items",
    "clippy::misaligned_transmute",
    "clippy::option_map_or_err_ok",
    "clippy::pub_enum_variant_names",
    "clippy::range_step_by_zero",
    "clippy::regex_macro",
    "clippy::replace_consts",
    "clippy::should_assert_eq",
    "clippy::string_to_string",
    "clippy::unsafe_vector_initialization",
    "clippy::unstable_as_mut_slice",
    "clippy::unstable_as_slice",
    "clippy::unused_collect",
    "clippy::wrong_pub_self_convention",
];

/// The pinned driver must confirm these mappings before a report or regeneration.
pub(super) fn check(rules: &BTreeMap<String, Lint<'_>>) -> Result<BTreeMap<&'static str, String>, String> {
    let channel = pinned_channel()?;
    if channel != REVIEWED_CHANNEL {
        return Err(format!(
            "Clippy history covers {REVIEWED_CHANNEL}. Review deprecated_lints.rs for {channel} before regeneration."
        ));
    }
    let mut probe = super::driver(channel);
    probe
        .args([
            "--crate-name=lint_catalog",
            "--crate-type=lib",
            "--edition=2021",
            "--emit=metadata=-",
            "--error-format=short",
            "-Dunknown-lints",
            "-Wrenamed-and-removed-lints",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut names: BTreeSet<_> = rules
        .iter()
        .flat_map(|(name, rule)| std::iter::once(name.as_str()).chain(rule.groups.iter().map(String::as_str)))
        .collect();
    for (old, new) in RENAMED
        .iter()
        .map(|&(a, b)| (a, Some(b)))
        .chain(REMOVED.iter().map(|&a| (a, None)))
    {
        if !names.insert(old) {
            return Err(format!("conflicting historical Clippy selector {old}"));
        }
        probe.arg(format!("-W{old}"));
        if let Some(name) = new
            && name.starts_with("clippy::")
            && !rules.contains_key(name)
        {
            return Err(format!("missing Clippy replacement {name} for {old}"));
        }
    }
    let mut child = probe.arg("-").spawn().map_err(|e| e.to_string())?;
    let stderr = child.stderr.take().ok_or("missing Clippy rename diagnostics")?;
    let (status, output) = compare::capture("Clippy history", &mut child, stderr, 65_536)?;
    if !status.success() {
        return Err(format!("Clippy history failed ({status})\n{output}"));
    }
    // The driver reports one change per argument in order. Reject missing and extra notices.
    let mut notices = output.lines().filter_map(|line| line.strip_prefix("warning: lint "));
    for &(old, new) in RENAMED {
        let expected = format!("`{old}` has been renamed to `{new}`");
        if notices.next() != Some(expected.as_str()) {
            return Err(format!("Clippy history differs. Expected {expected}\n{output}"));
        }
    }
    // Help omits removed names. Preserve the driver's explanation.
    let mut reasons = BTreeMap::new();
    for &name in REMOVED {
        let prefix = format!("`{name}` has been removed: ");
        let Some(reason) = notices.next().and_then(|notice| notice.strip_prefix(&prefix)) else {
            return Err(format!("expected a removal notice for {name}\n{output}"));
        };
        if reason.is_empty() {
            return Err(format!("missing removal reason for {name}"));
        }
        reasons.insert(name, reason.to_owned());
    }
    if let Some(extra) = notices.next() {
        return Err(format!("unexpected Clippy history notice: {extra}"));
    }
    Ok(reasons)
}

/// Moves to rustc cannot select a Clippy rule.
pub(super) fn aliases() -> BTreeMap<&'static str, Vec<&'static str>> {
    let mut aliases = BTreeMap::<_, Vec<_>>::new();
    for &(old, name) in RENAMED {
        if name.starts_with("clippy::") {
            aliases.entry(name).or_default().push(old);
        }
    }
    aliases
}

/// Only annotate spellings that the previous driver actually listed.
pub(super) fn explain(previous: &BTreeMap<String, Lint<'_>>) {
    for &(old, new) in RENAMED {
        if previous.contains_key(old) {
            eprintln!("Verified rename {old} -> {new}");
        }
    }
    for &old in REMOVED {
        if previous.contains_key(old) {
            eprintln!("Verified removal {old}");
        }
    }
}
