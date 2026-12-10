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

/// An attribute and a derive read the whole item. Formatting must preserve both joint and separate punctuation.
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
            let bytes = format(&tree, Options { style_edition }).map_err(|e| io::Error::other(format!("{e:?}")))?;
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
