//! Compare configured targets, module paths and nested expansion records on the pinned compiler.
use super::{compare_findings, spelling::Finding};
use std::{ops::Range, path::PathBuf};

// An automatic host check only invokes drivers for installed targets.
// An explicit selection, including --pinned, always requires every requested driver result.
pub(super) fn available(name: &str) -> Result<bool, String> {
    if name == "standard" && !cfg!(unix) {
        eprintln!("standard: no driver comparison on this host. The permissions case requires Unix.");
        return Ok(false);
    }
    if name != "platform" || libraries()?.try_exists().map_err(|e| e.to_string())? {
        return Ok(true);
    }
    eprintln!("platform: no driver comparison on this host. The assembly case requires {TARGET}.");
    Ok(false)
}
const TARGET: &str = "--target=x86_64-unknown-linux-gnu";

// Locate the library directory of the x86 Linux target. It exists only for an installed target.
fn libraries() -> Result<PathBuf, String> {
    let mut query = crate::command("rustc")?
        .args(["--print=target-libdir", TARGET])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let pipe = query.stdout.take().ok_or("missing target query output")?;
    let (status, path) = super::capture("locate the x86 Linux libraries", &mut query, pipe, 8192)?;
    if !status.success() || path.trim().is_empty() {
        return Err(format!("target query failed ({status})"));
    }
    Ok(path.trim().into())
}

// Name the `libc` of std. On an x86 Linux host, `rustc-dev` installs a second one, and rustc selects neither (E0464).
fn libc() -> Result<PathBuf, String> {
    let root = libraries()?;
    let manifest = root.join("../../manifest-rust-std-x86_64-unknown-linux-gnu");
    let files = std::fs::read_to_string(&manifest).map_err(|e| format!("reading {}: {e}", manifest.display()))?;
    let file = files
        .lines()
        .filter_map(|line| line.rsplit_once('/'))
        .map(|(_, file)| file)
        .find(|file| file.starts_with("liblibc-") && file.ends_with(".rmeta"));
    Ok(root.join(file.ok_or("std for x86 Linux lacks libc")?))
}

pub(super) fn compare(channel: &str, name: &str, expected: &[Finding]) -> Result<(), String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/rsc-lint/tests/fixtures/stock/groups")
        .join(name);
    let mut driver = crate::catalog::driver(channel);
    let edition = if matches!(name, "branches" | "async") {
        "2021"
    } else {
        "2024"
    };
    let kind = if name == "flow" { "bin" } else { "lib" };
    driver
        .current_dir(&root)
        .env("CLIPPY_CONF_DIR", &root)
        .args([format!("--edition={edition}"), format!("--crate-type={kind}")])
        .args(["--crate-name=case_group", "-Aclippy::all"]);
    match name {
        "platform" => {
            driver.arg(TARGET).arg(format!("--extern=libc={}", libc()?.display()));
        }
        "modules" => {
            driver.arg("--test");
        }
        _ => {}
    }
    compare_findings(&format!("{channel} {name}"), driver, "lib.rs", expected, matches)
}

// The driver prints one span per file, range and role, in diagnostic order.
type Site = (Range<usize>, bool, &'static str, Option<usize>);
fn matches(line: &str, hit: &Finding) -> bool {
    let mut message = hit.message.clone();
    if hit.rule == "clippy::mod_module_files" {
        // The driver prints the path of the module file with the separator of the host.
        message = message.replace('/', std::path::MAIN_SEPARATOR_STR);
    }
    let header = format!(
        r#""message":{message:?},"code":{{"code":"{}","explanation":null}},"level":"warning","spans":["#,
        hit.rule
    );
    let mut fields = line.split(r#""file_name":""#);
    if !fields.next().is_some_and(|s| s.contains(&header)) {
        return false;
    }
    for (range, primary, source, edit) in layout(hit) {
        let Some((file, data)) = fields.next().and_then(|s| s.split_once(r#"","byte_start":"#)) else {
            return false;
        };
        let file = file.replace(r"\\", "/");
        let path = if source.is_empty() { "lib.rs" } else { source };
        if !(file == path || file.strip_suffix(path).is_some_and(|s| s.ends_with('/')))
            || !data.starts_with(&format!(r#"{},"byte_end":{},"#, range.start, range.end))
            || !data.contains(&format!(r#""is_primary":{primary},"#))
        {
            return false;
        }
        if let Some(i) = edit {
            let Some((span, mode, text)) = hit.edits.get(i) else {
                return false;
            };
            if *span != range
                || !data.contains(&format!(
                    r#""suggested_replacement":{text:?},"suggestion_applicability":"{mode}""#
                ))
            {
                return false;
            }
        } else if !data.contains(r#""suggested_replacement":null,"suggestion_applicability":null"#) {
            return false;
        }
    }
    fields.next().is_none()
}

// A span can precede the main location or follow an edit. Include expansion and definition sites.
fn layout(hit: &Finding) -> Vec<Site> {
    match (hit.rule, hit.range.start) {
        ("clippy::definition_in_module_root", 0) => vec![(0..17, true, "part/mod.rs", None)],
        ("clippy::needless_lifetimes", 30) => vec![
            (30..32, true, "", None),
            (41..43, true, "", None),
            (51..53, true, "", None),
            (29..33, true, "", Some(0)),
            (41..44, true, "", Some(1)),
            (51..54, true, "", Some(2)),
        ],
        ("clippy::needless_lifetimes", 78) => vec![
            (78..80, true, "", None),
            (89..91, true, "", None),
            (77..81, true, "", Some(0)),
            (89..92, true, "", Some(1)),
        ],
        ("clippy::needless_maybe_sized", 280) => vec![
            (280..286, true, "", None),
            (273..277, true, "", None),
            (277..286, true, "", Some(0)),
        ],
        ("clippy::elidable_lifetime_names", 601) => vec![
            (601..603, true, "", None),
            (604..606, true, "", None),
            (619..621, true, "", None),
            (630..632, true, "", None),
            (600..607, true, "", Some(0)),
            (619..621, true, "", Some(1)),
            (630..633, true, "", Some(2)),
        ],
        ("clippy::derive_ord_xor_partial_ord", 100) => vec![
            (100..189, true, "", None),
            (70..80, true, "", None),
            (70..80, false, "", None),
            (53560..53580, false, "library/core/src/cmp.rs", None),
        ],
        ("clippy::derived_hash_with_manual_eq", 242) => vec![
            (242..246, true, "", None),
            (242..246, false, "", None),
            (7892..7906, false, "library/core/src/hash/mod.rs", None),
            (264..285, true, "", None),
        ],
        ("clippy::derive_ord_xor_partial_ord", 497) => vec![
            (497..500, true, "", None),
            (497..500, false, "", None),
            (39474..39487, false, "library/core/src/cmp.rs", None),
            (520..544, true, "", None),
        ],
        ("clippy::missing_trait_methods", 685) => vec![(685..706, true, "", None), (643..662, true, "", None)],
        ("clippy::error_impl_error", 746) => vec![(746..751, true, "", None), (946..980, true, "", None)],
        ("clippy::fallible_impl_from", 981) => vec![(981..1060, true, "", None), (1033..1057, true, "", None)],
        ("clippy::infallible_try_from", 1113) => vec![(1152..1176, false, "", None), (1113..1140, true, "", None)],
        ("clippy::missing_fields_in_debug", 219) => vec![(219..380, true, "", None), (90..99, true, "", None)],
        ("clippy::manual_non_exhaustive", 381) => vec![
            (381..426, true, "", None),
            (415..425, true, "", None),
            (381..381, true, "", Some(0)),
        ],
        ("clippy::field_reassign_with_default", 566) => vec![(566..580, true, "", None), (528..561, true, "", None)],
        ("clippy::used_underscore_items", 696) => vec![(696..704, true, "", None), (491..508, true, "", None)],
        ("clippy::same_name_method", 186) => vec![(186..205, true, "", None), (837..856, true, "", None)],
        ("clippy::same_functions_in_if_condition", 542) => vec![(542..548, true, "", None), (566..572, true, "", None)],
        ("clippy::panicking_unwrap", 376) => vec![(359..370, false, "", None), (376..386, true, "", None)],
        ("clippy::panic_in_result_fn", 678) => vec![(678..766, true, "", None), (731..748, true, "", None)],
        ("clippy::unwrap_in_result", 1022) => vec![(1022..1049, true, "", None), (1001..1014, true, "", None)],
        ("clippy::inverted_saturating_sub", 203) => vec![
            (203..204, true, "", None),
            (206..209, true, "", None),
            (206..209, true, "", Some(0)),
        ],
        ("clippy::manual_checked_ops", 301) => vec![(301..305, true, "", None), (313..316, false, "", None)],
        ("clippy::set_contains_or_insert", 193) => vec![(193..207, true, "", None), (210..221, true, "", None)],
        ("clippy::manual_pop_if", 776) => vec![
            (776..812, true, "", None),
            (813..832, true, "", None),
            (776..834, true, "", Some(0)),
        ],
        ("clippy::mod_module_files", 0) => vec![(0..0, true, "tree/mod.rs", None)],
        ("clippy::self_named_module_files", 0) => vec![(0..0, true, "other.rs", None)],
        ("clippy::duplicate_mod", 18) => vec![(18..27, true, "", None), (49..77, true, "", None)],
        ("clippy::items_after_test_module", 339) => vec![
            (339..348, true, "", None),
            (370..380, true, "", None),
            (325..325, true, "", Some(0)),
            (369..382, true, "", Some(1)),
        ],
        ("clippy::arbitrary_source_item_ordering", 267) => vec![(267..272, true, "", None), (262..266, true, "", None)],
        ("clippy::non_send_fields_in_send_ty", 163) => vec![(163..192, true, "", None), (154..160, true, "", None)],
        ("clippy::future_not_send", 254) => vec![
            (254..254, true, "", None),
            (254..254, false, "", None),
            (0..0, false, "clippy.toml", None),
            (239..240, true, "", None),
            (239..240, false, "", None),
            (0..0, false, "clippy.toml", None),
        ],
        ("clippy::await_holding_lock", 264) => vec![
            (264..268, true, "", None),
            (353..358, true, "", None),
            (353..358, false, "", None),
            (0..0, false, "clippy.toml", None),
        ],
        ("clippy::await_holding_refcell_ref", 296) => vec![
            (296..300, true, "", None),
            (353..358, true, "", None),
            (353..358, false, "", None),
            (0..0, false, "clippy.toml", None),
        ],
        ("clippy::future_not_send", 552) => vec![
            (552..587, true, "", None),
            (631..636, true, "", None),
            (631..636, false, "", None),
            (0..0, false, "clippy.toml", None),
            (605..610, false, "", None),
        ],
        ("clippy::significant_drop_tightening", 1264) => vec![
            (1259..1325, false, "", None),
            (1264..1269, true, "", None),
            (1260..1288, true, "", Some(0)),
            (1289..1307, true, "", Some(1)),
        ],
        ("clippy::async_yields_async", 1423) => vec![
            (1422..1433, false, "", None),
            (1423..1432, true, "", None),
            (1423..1432, true, "", Some(0)),
        ],
        ("clippy::if_let_mutex", 1468) => vec![
            (1486..1491, false, "", None),
            (1528..1533, false, "", None),
            (1468..1542, true, "", None),
        ],
        ("clippy::impl_hash_borrow_with_str_and_bytes", 215) => vec![
            (215..219, true, "", None),
            (215..219, false, "", None),
            (7892..7906, false, "library/core/src/hash/mod.rs", None),
        ],
        ("clippy::iter_over_hash_type", 426) => vec![
            (426..439, true, "", None),
            (426..439, false, "", None),
            (0..0, false, "clippy.toml", None),
        ],
        ("clippy::large_enum_variant", 146) => vec![
            (146..184, true, "", None),
            (168..183, false, "", None),
            (158..167, false, "", None),
            (174..182, true, "", Some(0)),
        ],
        ("clippy::large_unopt_stack_frames", 416) => vec![(476..480, false, "", None), (416..421, true, "", None)],
        ("clippy::only_used_in_recursion", 78) => vec![
            (78..83, true, "", None),
            (121..126, true, "", None),
            (78..83, true, "", Some(0)),
        ],
        ("clippy::only_used_in_recursion", 140) => vec![
            (140..141, true, "", None),
            (159..160, true, "", None),
            (140..141, true, "", Some(0)),
        ],
        ("clippy::unit_return_expecting_ord", 462) => vec![
            (462..465, true, "", None),
            (4531..4532, true, "library/std/src/macros.rs", None),
            (466..481, false, "", None),
            (4369..4389, false, "library/std/src/macros.rs", None),
        ],
        ("clippy::diverging_sub_expression", 2260) => vec![
            (2260..2324, true, "library/core/src/panic.rs", None),
            (497..511, false, "", None),
            (497..511, false, "", None),
            (512..530, false, "library/std/src/macros.rs", None),
            (1833..1853, false, "library/core/src/panic.rs", None),
        ],
        ("clippy::self_only_used_in_recursion", 626) => vec![(626..630, true, "", None), (644..648, true, "", None)],
        ("clippy::recursive_format_impl", 21923) => vec![
            (21923..21969, true, "library/core/src/macros/mod.rs", None),
            (770..789, false, "", None),
            (21860..21878, false, "library/core/src/macros/mod.rs", None),
        ],
        ("clippy::mixed_read_write_in_expression", 999) => {
            vec![(999..1000, true, "", None), (1002..1006, true, "", None)]
        }
        ("clippy::unconditional_recursion", 1055) => vec![(1055..1098, true, "", None), (1086..1097, true, "", None)],
        ("clippy::single_call_fn", 42) => vec![(42..60, true, "", None), (52..56, true, "", None)],
        ("clippy::single_call_fn", 61) => vec![(61..129, true, "", None), (109..116, true, "", None)],
        ("clippy::single_call_fn", 130) => vec![(130..164, true, "", None), (152..158, true, "", None)],
        ("clippy::single_call_fn", 189) => vec![(189..205, true, "", None), (377..381, true, "", None)],
        ("clippy::single_call_fn", 227) => vec![(227..245, true, "", None), (490..496, true, "", None)],
        ("clippy::redundant_clone", 291) => vec![
            (291..299, true, "", None),
            (287..291, true, "", None),
            (291..299, true, "", Some(0)),
        ],
        ("clippy::missing_asserts_for_indexing", 637) => vec![
            (637..642, true, "", None),
            (643..648, true, "", None),
            (649..654, true, "", None),
            (655..660, true, "", None),
        ],
        ("clippy::multiple_unsafe_ops_per_block", 345) => vec![
            (345..375, true, "", None),
            (354..362, true, "", None),
            (365..373, true, "", None),
        ],
        ("clippy::unnecessary_safety_comment", 563) => vec![(563..573, true, "", None), (518..558, true, "", None)],
        ("clippy::from_raw_with_void_ptr", 785) => vec![(785..826, true, "", None), (799..825, true, "", None)],
        ("clippy::uninit_vec", 1036) => vec![(1036..1079, true, "", None), (1084..1101, true, "", None)],
        ("clippy::mut_from_ref", 1130) => vec![(1130..1137, true, "", None), (1124..1127, true, "", None)],
        ("clippy::undocumented_unsafe_blocks", 624) => vec![
            (624..637, true, "", None),
            (1381..1389, false, "", None),
            (592..609, false, "", None),
        ],
        ("clippy::regex_creation_in_loops", 257) => vec![
            (257..267, true, "", None),
            (235..248, true, "", None),
            (235..277, false, "", None),
            (0..0, false, "clippy.toml", None),
        ],
        ("clippy::unsafe_derive_deserialize", 533) => vec![
            (533..558, true, "", None),
            (533..558, false, "", None),
            (3397..3457, false, "serde_derive-1.0.228/src/lib.rs", None),
        ],
        ("clippy::manual_strip", 354) => vec![
            (354..361, true, "", None),
            (324..347, true, "", None),
            (324..347, true, "", Some(0)),
            (354..361, true, "", Some(1)),
        ],
        _ => std::iter::once((hit.range.clone(), true, "", None))
            .chain(
                hit.edits
                    .iter()
                    .enumerate()
                    .map(|(i, (r, _, _))| (r.clone(), true, "", Some(i))),
            )
            .collect(),
    }
}
