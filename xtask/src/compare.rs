//! Check lexical and parser decisions with the pinned compiler and native markers with stock drivers.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, Read},
    path::Path,
    process::Stdio,
};

use crate::{command, step, wait};

#[path = "../../crates/rsc-lint/tests/fixtures/attributes.rs"]
mod attributes;
#[path = "../../crates/rsc-lint/tests/fixtures/batches.rs"]
mod batches;
#[path = "../../crates/rsc-lint/tests/fixtures/cases.rs"]
mod cases;
#[path = "../../crates/rsc-lint/tests/fixtures/chains.rs"]
mod chains;
mod configured;
#[path = "../../crates/rsc-lint/tests/fixtures/corpus.rs"]
mod corpus;
#[path = "../../crates/rsc-lint/tests/fixtures/methods.rs"]
mod methods;
#[path = "../../crates/rsc-lint/tests/fixtures/packages.rs"]
mod packages;
#[path = "../../crates/rsc-lint/tests/fixtures/spelling.rs"]
mod spelling;
#[path = "../../crates/rsc-lint/tests/fixtures/structure.rs"]
mod structure;

pub(super) fn run(paths: &[OsString]) -> Result<(), String> {
    let mut query = command("rustc")?
        .args(["--print", "sysroot", "--print", "host-tuple"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    wait("locate the pinned compiler", &mut query)?;
    let mut location = String::new();
    query
        .stdout
        .take()
        .ok_or("missing compiler output")?
        .take(8192)
        .read_to_string(&mut location)
        .map_err(|e| e.to_string())?;
    let mut lines = location.lines();
    let root = Path::new(lines.next().ok_or("missing compiler installation path")?);
    let host = lines.next().ok_or("missing compiler host")?;
    let manifest = root.join("lib/rustlib").join(format!("manifest-rustc-dev-{host}"));
    let files = fs::read_to_string(manifest).map_err(|e| format!("reading the pinned rustc-dev manifest: {e}"))?;
    let mut candidates = files
        .lines()
        .filter_map(|line| line.strip_prefix("file:"))
        .filter(|name| name.contains("/librustc_literal_escaper-") && name.ends_with(".rmeta"));
    let library = candidates.next().ok_or("rustc-dev lacks the literal validator")?;
    if candidates.next().is_some() {
        return Err("rustc-dev lists multiple literal validators".into());
    }
    let mut flags = OsString::from("--extern=rustc_literal_escaper=");
    flags.push(root.join(library));
    flags.push("\x1f-Lnative=");
    flags.push(root.join("lib"));
    let mut cargo = command("cargo")?;
    cargo
        .env("CARGO_ENCODED_RUSTFLAGS", flags)
        .args([
            "run",
            "--release",
            "--locked",
            "--manifest-path",
            "tools/lexer-oracle/Cargo.toml",
            "--",
        ])
        .args(paths);
    step("compare with the pinned compiler", &mut cargo)
}

/// Check both native namespaces. A driver that skips Clippy would also accept the control case.
pub(super) fn lint(channel: &str) -> Result<(), String> {
    let compiler = |tool| {
        let mut command = crate::command_on(channel, tool);
        // Rust 1.78 predates stable --check-cfg.
        if channel != "1.78.0" {
            command.arg("--check-cfg=cfg(clippy_control)");
        }
        command
            .env_remove("CLIPPY_ARGS")
            .env("CLIPPY_CONF_DIR", "crates/rsc-lint/tests/fixtures/stock")
            .env_remove("CARGO_PRIMARY_PACKAGE")
            .args([
                "--edition=2021",
                "--crate-type=lib",
                "--emit=metadata=-",
                "-Dwarnings",
                "crates/rsc-lint/tests/fixtures/stock/suppressions.rs",
            ])
            .stdout(Stdio::null());
        command
    };
    step(&format!("{channel} rustc native expectations"), &mut compiler("rustc"))?;
    let mut clippy = compiler("clippy-driver");
    step(&format!("{channel} Clippy native expectations"), &mut clippy)?;

    let label = format!("{channel} Clippy control");
    let mut child = clippy
        .args([
            "--cfg",
            "clippy_control",
            "-Dclippy::eq_op",
            "-Dclippy::identity_op",
            "-Dclippy::disallowed_names",
            "--error-format=json",
        ])
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{label}: {e}"))?;
    let stderr = child.stderr.take().ok_or("missing Clippy diagnostics")?;
    let (status, diagnostics) = capture(&label, &mut child, stderr, 16_384)?;
    // Each expected expression occurs once. The first occurrence of the configured name is its binding.
    let source = include_str!("../../crates/rsc-lint/tests/fixtures/stock/suppressions.rs");
    let controls = [
        ("clippy::disallowed_names", "configuration_probe"),
        ("clippy::eq_op", "configuration_probe == configuration_probe"),
        ("clippy::identity_op", "configuration_probe + 0"),
    ];
    // rustc emits one JSON object per diagnostic. Inspect the primary span before source text and suggestions.
    if status.code() != Some(1) || diagnostics.matches(r#""code":""#).count() != controls.len() {
        return Err(format!(
            "{label}: expected three Clippy errors, received {status}\n{diagnostics}"
        ));
    }
    for (rule, text) in controls {
        let start = source
            .find(text)
            .ok_or_else(|| format!("{label}: missing control {text}"))?;
        let code = format!(r#""code":"{rule}""#);
        let range = format!(r#""byte_start":{start},"byte_end":{},"#, start + text.len());
        if !diagnostics.lines().any(|line| {
            line.contains(&code)
                && line
                    .split_once(r#""spans":["#)
                    .and_then(|(_, spans)| spans.split_once(r#""text":["#))
                    .is_some_and(|(span, _)| span.contains(&range) && span.contains(r#""is_primary":true"#))
        }) {
            return Err(format!("{label}: expected {rule} at {text}\n{diagnostics}"));
        }
    }
    eprintln!("{label} matched all three primary ranges");
    if channel == crate::pinned_channel()? {
        for fixture in fixtures() {
            if matches!(fixture.input, Input::Configured) && !configured::available(fixture.name)? {
                continue;
            }
            fixture.compare(channel, &(fixture.expected)(false))?;
        }
    }
    Ok(())
}

// Keep each independent expectation with the driver input and settings that produce it.
struct Fixture {
    name: &'static str,
    tests: &'static [&'static str],
    expected: fn(bool) -> Vec<spelling::Finding>,
    input: Input,
}

enum Input {
    Cargo,
    Configured,
    Resolved(&'static str),
    Source {
        path: &'static str,
        source: &'static str,
        flags: &'static [&'static str],
    },
}

fn fixtures() -> [Fixture; 50] {
    [
        Fixture {
            name: "Cargo",
            tests: &[
                "cargo::six_selectors",
                "cargo::feature_driver_policy",
                "cargo::priorities",
                "cargo::priority_proposals",
                "cargo::registry_requirements",
                "cargo::reachable_versions",
                "cargo::required_inputs",
                "cargo::workspace_roots",
                "feature_affixes",
                "feature_policy",
                "crate_policy",
                "member_policy",
                "publication_policy",
                "package_directives_without_build",
                "package_directives_before_crate_cfg",
                "package_directives_per_target",
            ],
            expected: |_| packages::expected(),
            input: Input::Cargo,
        },
        Fixture {
            name: "attributes",
            tests: &[
                "attribute_suite",
                "attribute_arguments",
                "attribute_ranges",
                "attribute_versions",
                "inherited_attribute_levels",
            ],
            expected: attributes::expected,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/attributes.rs",
                source: attributes::SOURCE,
                flags: &["-Aclippy::all", "--test"],
            },
        },
        Fixture {
            name: "source spellings",
            tests: &[
                "source_spellings",
                "raw_string_preferences",
                "numeric_arguments",
                "numeric_options",
                "expansion::nested_forwarding",
                "expansion::forwarded_comment",
                "expansion::unit_order",
                "expansion::literal_origins",
                "expansion::signature_origins",
                "expansion::environment_identity",
                "expansion::repeated_input",
                "expansion::incomplete_facts",
                "expansion::generated_imports",
                "expansion::checked_import_deletions",
            ],
            expected: spelling::expected,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/spelling.rs",
                source: spelling::SOURCE,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "methods and operands",
            tests: &[
                "method_calls_match_driver",
                "binding_names",
                "stock_controls",
                "integer_operations",
                "arithmetic_forms",
                "expanded_operators",
                "assertion_constants",
                "unordered_comparisons",
                "pointer_address",
                "first_replacement",
                "checked_element_changes",
                "checked_iterator_changes",
                "iterator_edits_and_policy",
            ],
            expected: methods::expected,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/methods.rs",
                source: methods::SOURCE,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "numeric and pointer casts",
            tests: &["resolved::casts", "resolved::comments"],
            expected: batches::casts,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/casts.rs",
                source: batches::CASTS,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "transmutes",
            tests: &["resolved::conversions", "resolved::layouts"],
            expected: batches::conversions,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/conversions.rs",
                source: batches::CONVERSIONS,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "container types",
            tests: &["resolved::types", "resolved::limits"],
            expected: batches::types,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/types.rs",
                source: batches::TYPES,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "standard calls",
            tests: &["resolved::calls", "resolved::comments"],
            expected: batches::calls,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/calls.rs",
                source: batches::CALLS,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "standard macros",
            tests: &["resolved::macros", "resolved::comments"],
            expected: batches::macros,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/macros.rs",
                source: batches::MACROS,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "options and results",
            tests: &["method_groups::variants", "method_groups::edits"],
            expected: chains::variants,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/variants.rs",
                source: chains::VARIANTS,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "iterator adapters",
            tests: &["method_groups::adapters", "method_groups::edits"],
            expected: chains::adapters,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/adapters.rs",
                source: chains::ADAPTERS,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "collection methods",
            tests: &["method_groups::containers"],
            expected: chains::containers,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/containers.rs",
                source: chains::CONTAINERS,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "text operations",
            tests: &[
                "method_groups::textual",
                "method_groups::edits",
                "method_groups::specialization",
            ],
            expected: chains::textual,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/textual.rs",
                source: chains::TEXTUAL,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "paths and I/O",
            tests: &["method_groups::resources", "method_groups::read_origin"],
            expected: chains::resources,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/resources.rs",
                source: chains::RESOURCES,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "value operations",
            tests: &["method_groups::values"],
            expected: chains::values,
            input: Input::Source {
                path: "crates/rsc-lint/tests/fixtures/stock/values.rs",
                source: chains::VALUES,
                flags: &["-Aclippy::all"],
            },
        },
        Fixture {
            name: "signatures",
            tests: &["verified::signatures"],
            expected: corpus::signatures,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/signatures.rs"),
        },
        Fixture {
            name: "bindings",
            tests: &["verified::bindings", "verified::binding_thresholds"],
            expected: corpus::bindings,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/bindings.rs"),
        },
        Fixture {
            name: "operators",
            tests: &["verified::operators"],
            expected: corpus::operators,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/operators.rs"),
        },
        Fixture {
            name: "patterns",
            tests: &["verified::patterns"],
            expected: corpus::patterns,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/patterns.rs"),
        },
        Fixture {
            name: "loops",
            tests: &["verified::loops", "remaining::evaluation_order"],
            expected: corpus::loops,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/loops.rs"),
        },
        Fixture {
            name: "format",
            tests: &["verified::format"],
            expected: corpus::format,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/format.rs"),
        },
        Fixture {
            name: "docs",
            tests: &["verified::docs", "verified::included_paragraphs"],
            expected: corpus::docs,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/docs.rs"),
        },
        Fixture {
            name: "numbers",
            tests: &["verified::numbers"],
            expected: corpus::numbers,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/numbers.rs"),
        },
        Fixture {
            name: "booleans",
            tests: &[
                "verified::booleans",
                "verified::resolution_and_comments",
                "remaining::comparison_and_format_inputs",
            ],
            expected: corpus::booleans,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/booleans.rs"),
        },
        Fixture {
            name: "spans",
            tests: &["verified::spans"],
            expected: corpus::spans,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/spans.rs"),
        },
        Fixture {
            name: "statements",
            tests: &["verified::statements"],
            expected: corpus::statements,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/statements.rs"),
        },
        Fixture {
            name: "storage",
            tests: &["verified::storage", "remaining::vector_initializers"],
            expected: corpus::storage,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/storage.rs"),
        },
        Fixture {
            name: "definitions",
            tests: &["verified::definitions"],
            expected: corpus::definitions,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/definitions.rs"),
        },
        Fixture {
            name: "strings",
            tests: &["verified::strings", "remaining::comparison_and_format_inputs"],
            expected: corpus::strings,
            input: Input::Resolved("crates/rsc-lint/tests/fixtures/stock/strings.rs"),
        },
        Fixture {
            name: "imports",
            tests: &["remaining::imports", "remaining::import_alias"],
            expected: cases::imports,
            input: Input::Configured,
        },
        Fixture {
            name: "spelling",
            tests: &[
                "remaining::spelling",
                "remaining::literal_edits",
                "remaining::short_names",
            ],
            expected: cases::spelling,
            input: Input::Configured,
        },
        Fixture {
            name: "lifetimes",
            tests: &["remaining::lifetimes", "remaining::short_names"],
            expected: cases::lifetimes,
            input: Input::Configured,
        },
        Fixture {
            name: "traits",
            tests: &["remaining::traits"],
            expected: cases::traits,
            input: Input::Configured,
        },
        Fixture {
            name: "members",
            tests: &["remaining::members"],
            expected: cases::members,
            input: Input::Configured,
        },
        Fixture {
            name: "branches",
            tests: &[
                "remaining::branches",
                "remaining::control_flow_edits",
                "remaining::evaluation_order",
            ],
            expected: cases::branches,
            input: Input::Configured,
        },
        Fixture {
            name: "options",
            tests: &[
                "remaining::options",
                "remaining::option_captures",
                "remaining::evaluation_order",
            ],
            expected: cases::options,
            input: Input::Configured,
        },
        Fixture {
            name: "arithmetic",
            tests: &[
                "remaining::arithmetic",
                "remaining::rounded_float",
                "remaining::nonzero_divisors",
            ],
            expected: cases::arithmetic,
            input: Input::Configured,
        },
        Fixture {
            name: "expressions",
            tests: &["remaining::expressions"],
            expected: cases::expressions,
            input: Input::Configured,
        },
        Fixture {
            name: "collections",
            tests: &["remaining::collections"],
            expected: cases::collections,
            input: Input::Configured,
        },
        Fixture {
            name: "modules",
            tests: &["remaining::modules"],
            expected: cases::modules,
            input: Input::Configured,
        },
        Fixture {
            name: "settings",
            tests: &["remaining::settings"],
            expected: cases::settings,
            input: Input::Configured,
        },
        Fixture {
            name: "async",
            tests: &["remaining::futures", "remaining::size_limits"],
            expected: cases::futures,
            input: Input::Configured,
        },
        Fixture {
            name: "iterators",
            tests: &["remaining::iterators", "remaining::control_flow_edits"],
            expected: cases::iterators,
            input: Input::Configured,
        },
        Fixture {
            name: "layout",
            tests: &["remaining::layout", "remaining::size_limits"],
            expected: cases::layout,
            input: Input::Configured,
        },
        Fixture {
            name: "flow",
            tests: &[
                "remaining::flow",
                "remaining::recursive_parameter_uses",
                "remaining::single_use_order",
            ],
            expected: cases::flow,
            input: Input::Configured,
        },
        Fixture {
            name: "borrows",
            tests: &["remaining::borrows", "remaining::observed_storage"],
            expected: cases::borrows,
            input: Input::Configured,
        },
        Fixture {
            name: "platform",
            tests: &["remaining::platform", "remaining::length_blocks"],
            expected: cases::platform,
            input: Input::Configured,
        },
        Fixture {
            name: "external",
            tests: &["remaining::external"],
            expected: cases::external,
            input: Input::Configured,
        },
        Fixture {
            name: "standard",
            tests: &[
                "remaining::standard",
                "remaining::observed_storage",
                "remaining::prefix_edits",
            ],
            expected: cases::standard,
            input: Input::Configured,
        },
        Fixture {
            name: "macros",
            tests: &["remaining::macros"],
            expected: cases::macros,
            input: Input::Configured,
        },
    ]
}

/// Count each selector once. A control can appear in several fixtures.
pub(super) fn selectors() -> BTreeSet<&'static str> {
    fixtures()
        .into_iter()
        .flat_map(|fixture| (fixture.expected)(false))
        .map(|hit| hit.rule)
        .collect()
}

// The replay recipe and the saved diagnostics belong to the same pinned toolchain.
pub(super) fn feature_corpus(directories: &[OsString]) -> Result<(), String> {
    if crate::pinned_channel()? != "nightly-2026-12-05" {
        return Err("review the TC2 feature capture for the new compiler pin".to_owned());
    }
    let names = [
        "clippy::negative_feature_names".into(),
        "clippy::redundant_feature_names".into(),
    ];
    selected(&names, Some(directories))
}

fn replay(directories: &[OsString]) -> Result<String, String> {
    let mut child = command("cargo")?
        .args([
            "run",
            "--locked",
            "--offline",
            "-p",
            "rsc-lint",
            "--example",
            "feature_corpus",
            "--",
        ])
        .args(directories)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let pipe = child.stdout.take().ok_or("missing corpus output")?;
    let (status, output) = capture("feature replay", &mut child, pipe, 16_384)?;
    if !status.success() {
        return Err(format!("feature replay failed ({status})"));
    }
    Ok(output)
}

// Select a whole fixture for each affected rule. Filtering diagnostics instead would miss changes to
// competing rules. Resolve the entire request before running a compiler or publishing any successes.
pub(super) fn selected(options: &[OsString], corpus: Option<&[OsString]>) -> Result<(), String> {
    let requested = options
        .iter()
        .map(|arg| arg.to_str().ok_or("expected a UTF-8 lint selector"))
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut missing = requested.clone();
    let mut plan = Vec::new();
    for fixture in fixtures() {
        let driver = (fixture.expected)(false);
        let native = (fixture.expected)(true);
        let mut affected = requested.is_empty();
        for hit in driver.iter().chain(&native) {
            if requested.contains(hit.rule) {
                missing.remove(hit.rule);
                affected = true;
            }
        }
        if affected {
            plan.push((fixture, driver, native));
        }
    }
    if !missing.is_empty() {
        return Err(format!("no comparison fixture for {missing:?}"));
    }
    let channel = crate::pinned_channel()?;
    let tests = plan
        .iter()
        .flat_map(|(f, _, _)| f.tests.iter().copied())
        .collect::<BTreeSet<_>>();
    let replay = corpus.map(replay).transpose()?;
    native_tests(&tests)?;
    for (fixture, driver, _) in &plan {
        fixture.compare(channel, driver)?;
    }
    println!("# Lint comparisons on {channel}\n");
    println!(
        "{} native checks passed. Each fixture used one driver invocation. Clippy retains the decisions.\n",
        tests.len()
    );
    println!("Each check must meet its own expectations. Differences include changes to advice and edits.\n");
    println!("| Fixture | Rule | Driver | Native | Comparison |");
    println!("| --- | --- | ---: | ---: | --- |");
    let mut compared = BTreeMap::new();
    let mut differences = Vec::new();
    let mut order = Vec::new();
    for (fixture, driver, native) in plan {
        if let Some((a, b)) = first_reversal(&driver, &native) {
            order.push(format!(
                "- {} · Clippy reports `{}` at `{:?}` before `{}` at `{:?}`. The native check reverses them.",
                fixture.name, a.rule, a.range, b.rule, b.range
            ));
        }
        let mut rows = BTreeMap::<_, [Vec<_>; 2]>::new();
        for (index, hits) in [driver, native].into_iter().enumerate() {
            for hit in hits {
                rows.entry(hit.rule).or_default()[index].push(hit);
            }
        }
        for (name, [reference, candidate]) in rows {
            let start = differences.len();
            compare_rule(&reference, &candidate, |detail| {
                differences.push(format!("- {} · `{name}` · {detail}", fixture.name));
            });
            let same = start == differences.len();
            *compared.entry(name).or_insert(true) &= same;
            let result = if same { "match" } else { "expected difference" };
            println!(
                "| {} | {name} | {} | {} | {result} |",
                fixture.name,
                reference.len(),
                candidate.len()
            );
        }
    }
    let matching = compared.values().filter(|&&same| same).count();
    let different = compared.len() - matching;
    println!(
        "\n{} distinct rules. {matching} matched. {different} had expected differences.",
        compared.len()
    );
    if !differences.is_empty() {
        println!("\n## Differences by occurrence in fixture byte ranges\n");
        for detail in differences {
            println!("{detail}");
        }
    }
    if !order.is_empty() {
        println!("\n## First order change between rules\n\n{}", order.join("\n"));
    }
    if let Some(report) = replay {
        println!("\n{report}");
    }
    Ok(())
}

// Pair repeated locations in occurrence order. An extra or missing finding alone cannot reverse two others.
fn first_reversal<'a>(
    driver: &'a [spelling::Finding],
    native: &[spelling::Finding],
) -> Option<(&'a spelling::Finding, &'a spelling::Finding)> {
    let key = |hit: &spelling::Finding| (hit.rule, hit.range.start, hit.range.end);
    let mut positions = driver
        .iter()
        .enumerate()
        .map(|(i, hit)| (key(hit), i))
        .collect::<BTreeSet<_>>();
    let mut shared = native.iter().filter_map(|hit| {
        let id = key(hit);
        let first = *positions.range((id, 0)..=(id, usize::MAX)).next()?;
        positions.take(&first).map(|(_, i)| i)
    });
    // Within one rule the table already reports changes. Compare each run to the latest position of the previous run.
    let mut latest = shared.next()?;
    let mut previous = None;
    for next in shared {
        if driver[next].rule != driver[latest].rule {
            previous = Some(latest);
            latest = next;
        }
        if let Some(earlier) = previous
            && next < earlier
        {
            return Some((&driver[next], &driver[earlier]));
        }
        latest = latest.max(next);
    }
    None
}

// A missing occurrence must not shift the comparison of later messages, advice and edits.
// Pair equal ranges in occurrence order. A range change leaves an unmatched occurrence on each side.
fn compare_rule(driver: &[spelling::Finding], native: &[spelling::Finding], mut report: impl FnMut(String)) {
    if driver == native {
        return;
    }
    let mut positions = BTreeMap::<_, Vec<_>>::new();
    for (i, hit) in native.iter().enumerate().rev() {
        positions.entry((hit.range.start, hit.range.end)).or_default().push(i);
    }
    let mut previous = None;
    for a in driver {
        let r = &a.range;
        let Some(i) = positions.get_mut(&(r.start, r.end)).and_then(Vec::pop) else {
            report(format!("driver only at `{r:?}`"));
            continue;
        };
        if let Some(j) = previous
            && i < j
        {
            report(format!("native reports `{r:?}` before `{:?}`", native[j].range));
        }
        previous = Some(i);
        let b = &native[i];
        for (changed, field) in [
            (a.message != b.message, "message"),
            (a.advice != b.advice, "advice"),
            (a.related != b.related, "related location or label"),
            (a.edits != b.edits, "edits"),
        ] {
            if changed {
                report(format!("{field} at `{r:?}`"));
            }
        }
    }
    for i in positions.into_values().flatten() {
        report(format!("native only at `{:?}`", native[i].range));
    }
}

// A test filter can silently match nothing after a rename. Require each named native check to run.
fn native_tests(tests: &BTreeSet<&str>) -> Result<(), String> {
    let mut child = command("cargo")?
        .args([
            "test", "--locked", "-p", "rsc-lint", "--test", "clippy", "--", "--exact", "--color", "never", "--format",
            "pretty",
        ])
        .args(tests)
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let pipe = child.stdout.take().ok_or("missing native comparison output")?;
    let (status, output) = capture("native comparisons", &mut child, pipe, 256 * 1024)?;
    if !status.success() {
        return Err(format!("native comparisons failed ({status})\n{output}"));
    }
    for name in tests {
        let success = format!("test {name} ... ok");
        if !output.lines().any(|line| line == success) {
            return Err(format!("missing native result for {name}\n{output}"));
        }
    }
    Ok(())
}

fn library(channel: &str) -> std::process::Command {
    let mut driver = crate::catalog::driver(channel);
    driver.args(["--edition=2024", "--crate-type=lib"]);
    driver
}

impl Fixture {
    fn compare(&self, channel: &str, expected: &[spelling::Finding]) -> Result<(), String> {
        match self.input {
            Input::Configured => configured::compare(channel, self.name, expected),
            Input::Cargo => cargo_findings(channel, expected),
            Input::Resolved(path) => {
                let label = format!("{channel} {}", self.name);
                let mut driver = library(channel);
                driver.arg("-Aclippy::all");
                compare_findings(&label, driver, path, expected, |line, hit| resolved(line, path, hit))
            }
            Input::Source { path, source, flags } => {
                let label = format!("{channel} {}", self.name);
                let mut driver = library(channel);
                driver.args(flags);
                compare_findings(&label, driver, path, expected, |line, hit| {
                    matches_finding(line, source, hit)
                })
            }
        }
    }
}

// Cargo metadata must work without a registry cache or access to the network.
fn cargo_findings(channel: &str, expected: &[spelling::Finding]) -> Result<(), String> {
    let scratch = std::env::temp_dir().join(format!("rsc-cargo-{}", std::process::id()));
    fs::create_dir(&scratch).map_err(|e| format!("create {}: {e}", scratch.display()))?;
    let result = compare_packages(channel, &scratch, expected);
    fs::remove_dir_all(&scratch).map_err(|e| format!("remove {}: {e}", scratch.display()))?;
    result
}

fn compare_packages(channel: &str, scratch: &Path, expected: &[spelling::Finding]) -> Result<(), String> {
    let package = |dir: &str, manifest: &str| {
        let path = scratch.join(dir);
        fs::create_dir_all(path.join("src"))
            .and_then(|()| fs::write(path.join("Cargo.toml"), manifest))
            .and_then(|()| fs::write(path.join("src/lib.rs"), "pub fn value() -> usize { 1 }\n"))
            .map_err(|e| format!("write {}: {e}", path.display()))
    };
    for (dir, name, version) in [
        ("one", "tc2-widgets", 1),
        ("two", "tc2-widgets", 2),
        ("patch", "tc2-local-widget", 1),
    ] {
        package(
            dir,
            &format!("[package]\nname = \"{name}\"\nversion = \"{version}.0.0\"\nedition = \"2024\"\n"),
        )?;
    }
    package("sample", packages::MANIFEST)?;
    let root = scratch.join("sample");
    let mut driver = library(channel);
    driver
        .current_dir(&root)
        .env("CARGO_HOME", scratch.join("cargo"))
        .env("CARGO_NET_OFFLINE", "true")
        .env("CLIPPY_CONF_DIR", &root)
        .env("CARGO_MANIFEST_DIR", &root)
        .env("CARGO_PKG_NAME", "tc2-attrs-next")
        .env("CARGO_PKG_VERSION", "0.1.0")
        .args(["--crate-name", "tc2_attrs_next", "-Aclippy::all"]);
    compare_findings(
        &format!("{channel} Cargo"),
        driver,
        "src/lib.rs",
        expected,
        |line, hit| {
            let (path, count) = if hit.rule == "clippy::lint_groups_priority" {
                ("Cargo.toml", 4)
            } else {
                ("src/lib.rs", 1)
            };
            line.matches(&format!(r#""file_name":"{path}""#)).count() == count
                && matches_finding(line, packages::MANIFEST, hit)
        },
    )
}

fn compare_findings(
    label: &str,
    mut driver: std::process::Command,
    path: &str,
    expected: &[spelling::Finding],
    matches: impl Fn(&str, &spelling::Finding) -> bool + Send,
) -> Result<(), String> {
    let rules: BTreeSet<_> = expected.iter().map(|hit| hit.rule).collect();
    let mut child = driver
        .args([
            "--emit=metadata=-",
            "--error-format=json",
            "--json=diagnostic-short",
            "--cap-lints=warn",
        ])
        .args(rules.iter().map(|name| format!("-W{name}")))
        .arg(path)
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| format!("{label}: {e}"))?;
    let stderr = child.stderr.take().ok_or("missing source diagnostics")?;
    // Bound each record independently. Large fixtures still need only one compiler and one line of storage.
    let (status, ()) = drain(label, &mut child, move || {
        let mut input = BufReader::new(stderr);
        let mut line = String::new();
        let mut first_exclusion = true;
        let plural = if expected.len() == 1 { "" } else { "s" };
        let summary = format!(r#""message":"{} warning{plural} emitted","code":null"#, expected.len());
        for hit in expected.iter().map(Some).chain([None]) {
            line.clear();
            input
                .by_ref()
                .take(256 * 1024)
                .read_line(&mut line)
                .map_err(|e| format!("{label}: {e}"))?;
            if !line.ends_with('\n') {
                return Err(format!(
                    "{label}: missing, truncated or oversized diagnostic for {hit:?}"
                ));
            }
            if let Some(hit) = hit
                && let Some(note) = spelling::note(hit.rule)
            {
                // Clippy prints the coverage note only on the first visible exclusion in a compilation.
                let required = hit.rule != "clippy::cfg_not_test" || std::mem::take(&mut first_exclusion);
                if line.contains(&format!(r#""message":"{note}","code":null,"level":"note""#)) != required {
                    return Err(format!("{label}: unexpected note for {hit:?}\nreceived {line}"));
                }
            }
            match hit {
                Some(hit) if !matches(line.trim_end(), hit) => {
                    return Err(format!("{label}: expected {hit:?}\nreceived {line}"));
                }
                None if !line.contains(&summary) => {
                    return Err(format!("{label}: expected {summary}\nreceived {line}"));
                }
                _ => {}
            }
        }
        if !input.fill_buf().map_err(|e| format!("{label}: {e}"))?.is_empty() {
            return Err(format!("{label}: unexpected output after the summary"));
        }
        Ok(())
    })?;
    if !status.success() {
        return Err(format!("{label}: {status}"));
    }
    eprintln!(
        "{label}: {} rules, {} driver findings, one driver invocation",
        rules.len(),
        expected.len()
    );
    Ok(())
}

// Match the pinned driver's compact output for controlled ASCII fixtures. Reject a changed shape.
// Check the primary and every suggested replacement at their own source coordinates.
fn matches_finding(line: &str, source: &str, hit: &spelling::Finding) -> bool {
    let header = format!(
        r#""message":{:?},"code":{{"code":"{}","explanation":null}},"level":"warning","spans":["#,
        hit.message, hit.rule
    );
    if let Some((level, text)) = &hit.advice
        && !line.contains(&format!(r#""message":{text:?},"code":null,"level":"{level}""#))
    {
        return false;
    }
    if hit.rule == "clippy::unneeded_field_pattern" {
        let advice = line
            .split(r#""message":""#)
            .filter(|part| part.starts_with("try with "))
            .filter_map(|part| part.split_once('"').map(|(text, _)| text));
        if !advice.eq(hit.advice.as_ref().map(|(_, text)| text.as_str())) {
            return false;
        }
    }
    let mut spans = line.split(r#""byte_start":"#);
    if !spans.next().is_some_and(|head| head.contains(&header)) {
        return false;
    }
    let exact_span = |span: &str, range: &std::ops::Range<usize>| {
        span.starts_with(&format!(r#"{},"byte_end":{},"#, range.start, range.end))
            && span.contains(r#""is_primary":true"#)
    };
    let no_edit = r#""suggested_replacement":null,"suggestion_applicability":null"#;
    let labeled = matches!(
        hit.rule,
        "clippy::repr_packed_without_abi"
            | "clippy::empty_line_after_doc_comments"
            | "clippy::empty_line_after_outer_attr"
    );
    let labels: &[(std::ops::Range<usize>, &str)] = if hit.rule == "clippy::lint_groups_priority" {
        if !line.contains(&format!(r#""message":"{}","code":null,"level":"note""#, packages::NOTE)) {
            return false;
        }
        packages::LABELS.as_slice()
    } else if labeled {
        let Some((range, text)) = &hit.related else {
            return false;
        };
        &[(range.clone(), text.as_str())]
    } else {
        &[]
    };
    for (range, text) in labels {
        let Some(label) = spans.next() else { return false };
        if !label.starts_with(&format!(r#"{},"byte_end":{},"#, range.start, range.end))
            || !label.contains(r#""is_primary":false"#)
            || !label.contains(&format!(r#""label":{text:?}"#))
            || !label.contains(no_edit)
        {
            return false;
        }
    }
    // The generated warning and its edit each carry a call span and a definition span.
    let expansion = |spans: &mut std::str::Split<'_, &str>| {
        if hit.rule != "clippy::double_parens" || source.get(hit.range.clone()) != Some("(q - p)") {
            return true;
        }
        let definition = "macro_rules! emit_items";
        let (Some(start), Some(call)) = (source.find(definition), source.find("emit_items! {")) else {
            return false;
        };
        let matches = |span: &str, a: usize, b: usize| {
            span.starts_with(&format!(r#"{a},"byte_end":{b},"#))
                && span.contains(r#""is_primary":false"#)
                && span.contains(no_edit)
                && span.contains(r#""expansion":null"#)
        };
        spans.next().is_some_and(|s| {
            matches(s, call, source.trim_end().len()) && s.contains(r#""macro_decl_name":"emit_items!""#)
        }) && spans
            .next()
            .is_some_and(|s| matches(s, start, start + definition.len()))
    };
    let Some(primary) = spans.next() else { return false };
    if !exact_span(primary, &hit.range) || !primary.contains(no_edit) || !expansion(&mut spans) {
        return false;
    }
    // A source denial can add a note before the suggestions. It must select this rule.
    if primary.contains(r#""message":"the lint level is defined here""#) {
        let Some(start) = source.find(hit.rule) else {
            return false;
        };
        let Some(note) = spans.next() else { return false };
        if !exact_span(note, &(start..start + hit.rule.len())) || !note.contains(no_edit) {
            return false;
        }
    }
    if !labeled && let Some((range, message)) = &hit.related {
        let Some(other) = spans.next() else { return false };
        if !exact_span(other, range) || !other.contains(no_edit) {
            return false;
        }
        if message.is_empty() {
            // Both occurrences of a split bound belong to the primary diagnostic.
            if primary.contains(r#""children":"#) || !other.contains(r#""label":null"#) {
                return false;
            }
        } else if !primary.contains(&format!(r#""message":"{message}""#)) {
            return false;
        }
    }
    // The driver anchors the two pieces of format_collect advice to different expressions.
    if hit.rule == "clippy::format_collect" {
        let Some(chain) = source.get(hit.range.clone()) else {
            return false;
        };
        let (Some(start), Some(end)) = (chain.find("format!("), chain.rfind(").collect")) else {
            return false;
        };
        let Some(help) = spans.next() else { return false };
        if !exact_span(help, &(hit.range.start + start..hit.range.start + end)) || !help.contains(no_edit) {
            return false;
        }
    }
    if matches!(
        hit.rule,
        "clippy::duplicated_attributes" | "clippy::chunks_exact_to_as_chunks"
    ) {
        let Some(help) = spans.next() else { return false };
        if !exact_span(help, &hit.range) || !help.contains(no_edit) {
            return false;
        }
    }
    for (range, mode, text) in &hit.edits {
        let Some(span) = spans.next() else { return false };
        let edit = format!(r#""suggested_replacement":{text:?},"suggestion_applicability":"{mode}""#);
        if !exact_span(span, range) || !span.contains(&edit) || !expansion(&mut spans) {
            return false;
        }
    }
    spans.next().is_none()
}

// Drain the pipe while the child deadline runs. Drop the pipe on the first error.
fn drain<T: Send>(
    label: &str,
    child: &mut std::process::Child,
    read: impl FnOnce() -> Result<T, String> + Send,
) -> Result<(std::process::ExitStatus, T), String> {
    std::thread::scope(|scope| {
        let reader = scope.spawn(read);
        let status = crate::exit_status(label, child)?;
        Ok((status, reader.join().map_err(|_| "Clippy diagnostic reader failed")??))
    })
}

pub(super) fn capture(
    label: &str,
    child: &mut std::process::Child,
    pipe: impl Read + Send,
    limit: u64,
) -> Result<(std::process::ExitStatus, String), String> {
    drain(label, child, move || {
        let mut output = String::new();
        pipe.take(limit)
            .read_to_string(&mut output)
            .map_err(|e| format!("{label}: {e}"))?;
        if output.len() as u64 == limit {
            return Err(format!("{label}: output reached the {limit} byte limit"));
        }
        Ok(output)
    })
}

// Match the controlled ASCII sources in driver order. A child note can precede a multipart replacement.
// A desugared loop also reports the original call and the compiler's empty definition site.
fn resolved(line: &str, path: &str, hit: &spelling::Finding) -> bool {
    let header = format!(
        r#""message":{:?},"code":{{"code":"{}","explanation":null}},"level":"warning","spans":["#,
        hit.message, hit.rule
    );
    let (included, locations) = corpus::context(hit);
    let source = if included {
        "crates/rsc-lint/tests/fixtures/stock/bindings.rs"
    } else {
        path
    };
    let mut spans = line.split(r#""file_name":""#);
    if !spans.next().is_some_and(|h| h.contains(&header)) {
        return false;
    }
    let mut check = |r: &std::ops::Range<usize>, primary: bool, edit: Option<(&str, &str)>| {
        let Some(span) = spans.next() else { return false };
        let Some((file, fields)) = span.split_once(r#"","byte_start":"#) else {
            return false;
        };
        // The driver joins an included file to its directory with the separator of the host.
        if r != &(0..0) && file.replace(r"\\", "/") != source {
            return false;
        }
        if !fields.starts_with(&format!(r#"{},"byte_end":{},"#, r.start, r.end))
            || !fields.contains(&format!(r#""is_primary":{primary},"#))
        {
            return false;
        }
        if let Some((mode, text)) = edit {
            fields.contains(&format!(
                r#""suggested_replacement":{text:?},"suggestion_applicability":"{mode}""#
            ))
        } else {
            fields.contains(r#""suggested_replacement":null,"suggestion_applicability":null"#)
        }
    };
    let secondary_first = matches!(
        hit.rule,
        "clippy::significant_drop_in_scrutinee" | "clippy::let_and_return"
    );
    if secondary_first && !locations.iter().all(|r| check(r, false, None)) {
        return false;
    }
    if !check(&hit.range, true, None) {
        return false;
    }
    let origin = match hit.rule {
        "clippy::explicit_counter_loop" => Some(252..287),
        "clippy::manual_memcpy" | "clippy::manual_slice_fill" | "clippy::single_element_loop" => {
            Some(hit.range.clone())
        }
        _ => None,
    };
    if let Some(r) = &origin
        && !(check(r, false, None) && check(&(0..0), false, None))
    {
        return false;
    }
    if !secondary_first && !locations.iter().all(|r| check(r, true, None)) {
        return false;
    }
    for (idx, (r, mode, text)) in hit.edits.iter().enumerate() {
        if !check(r, true, Some((mode, text))) {
            return false;
        }
        let expansion = match (hit.rule, idx) {
            ("clippy::manual_while_let_some", 0) => Some(1373..1428),
            ("clippy::for_unbounded_range", 0) => Some(1591..1594),
            _ => origin.clone(),
        };
        if let Some(range) = expansion
            && !(check(&range, false, None) && check(&(0..0), false, None))
        {
            return false;
        }
    }
    spans.next().is_none()
}
