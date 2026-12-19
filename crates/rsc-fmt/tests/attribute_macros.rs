//! Compile formatted items with a procedural macro that inspects punctuation recursively.

use std::{
    env,
    ffi::OsString,
    fs, io,
    path::Path,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use rsc_fmt::{Options, StyleEdition, format};
use rsc_syntax::{Edition, parse};

#[path = "../../rsc-syntax/tests/support/rustc.rs"]
mod support;

/// A macro can read punctuation spacing and the exact string from a documentation comment on its input.
#[test]
fn compiler_observes_attribute_input() -> Result<(), Box<dyn std::error::Error>> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = env::temp_dir().join(format!("rsc-fmt-attributes-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir)?;
    let result = compile_witness(&dir);
    fs::remove_dir_all(&dir)?;
    Ok(result?)
}

fn compile_witness(dir: &Path) -> io::Result<()> {
    let library = dir.join(format!("{}observe{}", env::consts::DLL_PREFIX, env::consts::DLL_SUFFIX));
    let compiler = |command: &mut Command| -> io::Result<()> {
        let (status, diagnostic) = support::run(command, &dir.join("stderr"))?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other(diagnostic))
        }
    };
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/attribute-input");
    compiler(
        Command::new("rustc")
            .args([
                "--crate-type=proc-macro",
                "--edition=2021",
                "--crate-name",
                "observe",
                "-o",
            ])
            .arg(&library)
            .arg(fixture.join("observe.rs")),
    )?;
    let mut external = OsString::from("observe=");
    external.push(library);
    let file = dir.join("candidate.rs");
    let source = include_bytes!("fixtures/attribute-input/source.rs");
    for (edition, year) in [(Edition::E2021, "2021"), (Edition::E2024, "2024")] {
        let tree = parse(source, edition);
        for style_edition in [StyleEdition::E2021, StyleEdition::E2024] {
            let bytes = format(&tree, Options::new(style_edition)).map_err(|e| io::Error::other(format!("{e:?}")))?;
            fs::write(&file, &bytes)?;
            compiler(
                Command::new("rustc")
                    .args(["--crate-type=lib", "--emit=metadata", "--edition", year, "--extern"])
                    .arg(&external)
                    .arg("--out-dir")
                    .arg(dir)
                    .arg(&file),
            )?;
        }
    }
    Ok(())
}

/// An expansion can fulfill a caller's lint expectation. Removing its empty statement breaks the build in issue 5730.
#[test]
fn empty_statement_fulfills_the_callers_expectation() -> Result<(), Box<dyn std::error::Error>> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = env::temp_dir().join(format!("rsc-fmt-statement-{}-{stamp}", std::process::id()));
    fs::create_dir(&dir)?;
    let result = check_statement(&dir);
    fs::remove_dir_all(&dir)?;
    Ok(result?)
}

fn check_statement(dir: &Path) -> io::Result<()> {
    let definition = include_str!("fixtures/rustfmt/source/issue_5730.rs");
    let reference = include_str!("fixtures/rustfmt/expected/issue_5730.rs");
    let expectation = "#[expect(redundant_semicolons, reason = \"the rule emits an empty statement\")]\n";
    let caller = "fn main() {\n    statement!();\n}\n";
    let source = [definition, expectation, caller].concat();
    let file = dir.join("statement.rs");
    for (edition, year) in [(Edition::E2021, "2021"), (Edition::E2024, "2024")] {
        let tree = parse(source.as_bytes(), edition);
        for style_edition in [StyleEdition::E2021, StyleEdition::E2024] {
            let output = format(&tree, Options::new(style_edition)).map_err(|e| io::Error::other(format!("{e:?}")))?;
            assert_eq!(output.as_ref(), source.as_bytes());
        }
        // The native bytes equal the source. Compile that input once and isolate the effect of the expectation.
        for (item, attribute, accepted) in [
            (definition, expectation, true),
            (reference, expectation, false),
            (reference, "", true),
        ] {
            fs::write(&file, [item, attribute, caller].concat())?;
            let (status, diagnostic) = support::run(
                Command::new("rustc").current_dir(dir).args([
                    "--emit=metadata",
                    "--edition",
                    year,
                    "-Dunfulfilled_lint_expectations",
                    "--error-format=short",
                    "statement.rs",
                ]),
                &dir.join("stderr"),
            )?;
            assert_eq!(status.code(), Some(i32::from(!accepted)), "{diagnostic}");
            if !accepted {
                assert!(
                    diagnostic.contains("error: this lint expectation is unfulfilled"),
                    "{diagnostic}"
                );
            }
        }
    }
    Ok(())
}
