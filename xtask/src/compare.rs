//! Check lexical and parser decisions with the pinned compiler and native markers with stock drivers.

use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fs,
    io::Read,
    path::Path,
    process::Stdio,
};

use crate::{command, step, wait};

#[path = "../../crates/rsc-lint/tests/fixtures/attributes.rs"]
mod attributes;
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
    Source {
        path: &'static str,
        source: &'static str,
        flags: &'static [&'static str],
    },
}

fn fixtures() -> [Fixture; 4] {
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
                "expansion::macro_contexts",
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
            name: "methods",
            tests: &[
                "method_calls_match_driver",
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
    ]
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
        let mut affected = false;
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
    for (fixture, driver, native) in plan {
        let mut rows = BTreeMap::<_, [Vec<_>; 2]>::new();
        for (index, hits) in [driver, native].into_iter().enumerate() {
            for hit in hits {
                rows.entry(hit.rule).or_default()[index].push(hit);
            }
        }
        for (name, [reference, candidate]) in rows {
            let result = if reference == candidate {
                "match"
            } else {
                "expected difference"
            };
            println!(
                "| {} | {name} | {} | {} | {result} |",
                fixture.name,
                reference.len(),
                candidate.len()
            );
        }
    }
    if let Some(report) = replay {
        println!("\n{report}");
    }
    Ok(())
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

impl Fixture {
    fn compare(&self, channel: &str, expected: &[spelling::Finding]) -> Result<(), String> {
        match self.input {
            Input::Cargo => cargo_findings(channel, expected),
            Input::Source { path, source, flags } => {
                let label = format!("{channel} {}", self.name);
                let mut driver = crate::catalog::driver(channel);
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
    let mut driver = crate::catalog::driver(channel);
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
    matches: impl Fn(&str, &spelling::Finding) -> bool,
) -> Result<(), String> {
    let rules: BTreeSet<_> = expected.iter().map(|hit| hit.rule).collect();
    let mut child = driver
        .args([
            "--edition=2024",
            "--crate-type=lib",
            "--emit=metadata=-",
            "--error-format=json",
            "--cap-lints=warn",
        ])
        .args(rules.iter().map(|name| format!("-W{name}")))
        .arg(path)
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| format!("{label}: {e}"))?;
    let stderr = child.stderr.take().ok_or("missing source diagnostics")?;
    let (status, diagnostics) = capture(label, &mut child, stderr, 256 * 1024)?;
    if !status.success() {
        return Err(format!("{label}: {status}\n{diagnostics}"));
    }
    let mut lines = diagnostics.lines();
    for hit in expected {
        let line = lines.next().ok_or_else(|| format!("{label}: missing {hit:?}"))?;
        if !matches(line, hit) {
            return Err(format!("{label}: expected {hit:?}\nreceived {line}"));
        }
    }
    let summary = format!(r#""message":"{} warnings emitted","code":null"#, expected.len());
    if !lines.next().is_some_and(|line| line.contains(&summary)) || lines.next().is_some() {
        return Err(format!("{label}: unexpected diagnostic or summary\n{diagnostics}"));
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
    if hit.rule == "clippy::unnecessary_self_imports"
        && !line.contains(&format!(
            r#""message":"{}","code":null,"level":"note""#,
            spelling::IMPORT_NOTE
        ))
    {
        return false;
    }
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
    let packed = hit.rule == "clippy::repr_packed_without_abi";
    let labels: &[(std::ops::Range<usize>, &str)] = if hit.rule == "clippy::lint_groups_priority" {
        if !line.contains(&format!(r#""message":"{}","code":null,"level":"note""#, packages::NOTE)) {
            return false;
        }
        packages::LABELS.as_slice()
    } else if packed {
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
    if !packed && let Some((range, message)) = &hit.related {
        let Some(note) = spans.next() else { return false };
        if !primary.contains(&format!(r#""message":"{message}""#))
            || !exact_span(note, range)
            || !note.contains(no_edit)
        {
            return false;
        }
    }
    if hit.rule == "clippy::duplicated_attributes" {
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

/// Drain the pipe while the existing child deadline runs. Closing a full pipe bounds excess output.
pub(super) fn capture(
    label: &str,
    child: &mut std::process::Child,
    pipe: impl Read + Send,
    limit: u64,
) -> Result<(std::process::ExitStatus, String), String> {
    let mut output = String::new();
    let status = std::thread::scope(|scope| {
        let reader = scope.spawn(|| pipe.take(limit).read_to_string(&mut output));
        let status = crate::exit_status(label, child)?;
        reader
            .join()
            .map_err(|_| "Clippy diagnostic reader failed")?
            .map_err(|e| e.to_string())?;
        Ok::<_, String>(status)
    })?;
    if output.len() as u64 == limit {
        return Err(format!("{label}: output reached the {limit} byte limit"));
    }
    Ok((status, output))
}
