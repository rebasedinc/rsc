//! Other source locations and changes under an isolated policy.
use super::Finding;
use std::ops::Range;
pub(super) fn context(hit: &Finding) -> (bool, Vec<Range<usize>>) {
    match (hit.rule, hit.range.start) {
        ("clippy::definition_in_module_root", 0) => (true, vec![]),
        ("clippy::needless_lifetimes", 30) => (false, vec![41..43, 51..53]),
        ("clippy::needless_lifetimes", 78) => (false, std::iter::once(89..91).collect()),
        ("clippy::needless_maybe_sized", 280) => (false, std::iter::once(273..277).collect()),
        ("clippy::elidable_lifetime_names", 601) => (false, vec![604..606, 619..621, 630..632]),
        ("clippy::derive_ord_xor_partial_ord", 100) => (false, std::iter::once(70..80).collect()),
        ("clippy::derived_hash_with_manual_eq", 242) => (false, std::iter::once(264..285).collect()),
        ("clippy::derive_ord_xor_partial_ord", 497) => (false, std::iter::once(520..544).collect()),
        ("clippy::missing_trait_methods", 685) => (false, std::iter::once(643..662).collect()),
        ("clippy::error_impl_error", 746) => (false, std::iter::once(946..980).collect()),
        ("clippy::fallible_impl_from", 981) => (false, std::iter::once(1033..1057).collect()),
        ("clippy::infallible_try_from", 1113) => (false, std::iter::once(1152..1176).collect()),
        ("clippy::missing_fields_in_debug", 219) => (false, std::iter::once(90..99).collect()),
        ("clippy::manual_non_exhaustive", 381) => (false, std::iter::once(415..425).collect()),
        ("clippy::field_reassign_with_default", 566) => (false, std::iter::once(528..561).collect()),
        ("clippy::used_underscore_items", 696) => (false, std::iter::once(491..508).collect()),
        ("clippy::same_name_method", 186) => (false, std::iter::once(837..856).collect()),
        ("clippy::same_functions_in_if_condition", 542) => (false, std::iter::once(566..572).collect()),
        ("clippy::panicking_unwrap", 376) => (false, std::iter::once(359..370).collect()),
        ("clippy::panic_in_result_fn", 678) => (false, std::iter::once(731..748).collect()),
        ("clippy::unwrap_in_result", 1022) => (false, std::iter::once(1001..1014).collect()),
        ("clippy::inverted_saturating_sub", 203) => (false, std::iter::once(206..209).collect()),
        ("clippy::manual_checked_ops", 301) => (false, std::iter::once(313..316).collect()),
        ("clippy::set_contains_or_insert", 193) => (false, std::iter::once(210..221).collect()),
        ("clippy::manual_pop_if", 776) => (false, std::iter::once(813..832).collect()),
        ("clippy::mod_module_files", 0) => (true, vec![]),
        ("clippy::self_named_module_files", 0) => (true, vec![]),
        ("clippy::duplicate_mod", 18) => (false, std::iter::once(49..77).collect()),
        ("clippy::items_after_test_module", 339) => (false, std::iter::once(370..380).collect()),
        ("clippy::arbitrary_source_item_ordering", 267) => (false, std::iter::once(262..266).collect()),
        ("clippy::non_send_fields_in_send_ty", 163) => (false, std::iter::once(154..160).collect()),
        ("clippy::future_not_send", 254) => (false, std::iter::once(239..240).collect()),
        ("clippy::await_holding_lock", 264) => (false, std::iter::once(353..358).collect()),
        ("clippy::await_holding_refcell_ref", 296) => (false, std::iter::once(353..358).collect()),
        ("clippy::future_not_send", 552) => (false, vec![631..636, 605..610]),
        ("clippy::significant_drop_tightening", 1264) => (false, std::iter::once(1259..1325).collect()),
        ("clippy::async_yields_async", 1423) => (false, std::iter::once(1422..1433).collect()),
        ("clippy::if_let_mutex", 1468) => (false, vec![1486..1491, 1528..1533]),
        ("clippy::large_enum_variant", 146) => (false, vec![168..183, 158..167]),
        ("clippy::large_unopt_stack_frames", 416) => (false, std::iter::once(476..480).collect()),
        ("clippy::only_used_in_recursion", 78) => (false, std::iter::once(121..126).collect()),
        ("clippy::only_used_in_recursion", 140) => (false, std::iter::once(159..160).collect()),
        ("clippy::unit_return_expecting_ord", 462) => (false, std::iter::once(4531..4532).collect()),
        ("clippy::diverging_sub_expression", 2260) => (true, vec![]),
        ("clippy::self_only_used_in_recursion", 626) => (false, std::iter::once(644..648).collect()),
        ("clippy::recursive_format_impl", 21923) => (true, vec![]),
        ("clippy::mixed_read_write_in_expression", 999) => (false, std::iter::once(1002..1006).collect()),
        ("clippy::unconditional_recursion", 1055) => (false, std::iter::once(1086..1097).collect()),
        ("clippy::single_call_fn", 42) => (false, std::iter::once(52..56).collect()),
        ("clippy::single_call_fn", 61) => (false, std::iter::once(109..116).collect()),
        ("clippy::single_call_fn", 130) => (false, std::iter::once(152..158).collect()),
        ("clippy::single_call_fn", 189) => (false, std::iter::once(377..381).collect()),
        ("clippy::single_call_fn", 227) => (false, std::iter::once(490..496).collect()),
        ("clippy::redundant_clone", 291) => (false, std::iter::once(287..291).collect()),
        ("clippy::missing_asserts_for_indexing", 637) => (false, vec![643..648, 649..654, 655..660]),
        ("clippy::multiple_unsafe_ops_per_block", 345) => (false, vec![354..362, 365..373]),
        ("clippy::unnecessary_safety_comment", 563) => (false, std::iter::once(518..558).collect()),
        ("clippy::from_raw_with_void_ptr", 785) => (false, std::iter::once(799..825).collect()),
        ("clippy::uninit_vec", 1036) => (false, std::iter::once(1084..1101).collect()),
        ("clippy::mut_from_ref", 1130) => (false, std::iter::once(1124..1127).collect()),
        ("clippy::regex_creation_in_loops", 257) => (false, std::iter::once(235..248).collect()),
        ("clippy::manual_strip", 354) => (false, std::iter::once(324..347).collect()),
        _ => (false, vec![]),
    }
}
pub(super) fn isolated(rule: &str, rows: &mut Vec<Finding>) {
    use super::super::batches::MACHINE;
    use super::super::corpus::warning;
    match rule {
        "clippy::question_mark" => {
            *rows = vec![
                warning(
                    "clippy::question_mark",
                    489..517,
                    "this block may be rewritten with the `?` operator",
                    &[(489..517, MACHINE, "v?;")],
                ),
                warning(
                    "clippy::question_mark",
                    1153..1181,
                    "this block may be rewritten with the `?` operator",
                    &[(1153..1181, MACHINE, "n?;")],
                ),
            ]
        }
        "clippy::unicode_not_nfc" => {
            *rows = vec![
                warning(
                    "clippy::unicode_not_nfc",
                    129..134,
                    "non-NFC Unicode sequence detected",
                    &[],
                ),
                warning(
                    "clippy::unicode_not_nfc",
                    356..361,
                    "non-NFC Unicode sequence detected",
                    &[],
                ),
            ]
        }
        _ => {}
    }
}
