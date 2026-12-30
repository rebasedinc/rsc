//! The recorded probe crates through `check_crate`.

use std::{fs, path::Path};

use rsc_analysis::{Source, store::Store};
use rsc_lint::{
    Level,
    clippy::{
        config::ClippyConfig,
        verified::{Package, check_crate},
    },
};
use rsc_resolve::{Input, expand::Expanded};
use rsc_syntax::Edition;

use crate::probes::{Findings, Probe, Side, read};

fn findings(probe: &Probe) -> Result<Findings, String> {
    let edition = match &*probe.edition {
        "2018" => Edition::E2018,
        "2021" => Edition::E2021,
        "2024" => Edition::E2024,
        other => return Err(format!("unknown edition {other}")),
    };
    let input = Input {
        edition,
        crates: &[],
        cfg: &|key: &str, value: Option<&str>| Some(key == "target_pointer_width" && value == Some("64")),
    };
    let load = |path: &str| (path == "lib.rs").then_some(probe.source.as_bytes());
    let expanded = Expanded::read("probe", "lib.rs", input, &(), load, || false).map_err(|e| format!("{e:?}"))?;
    let code = expanded.facts();
    let facts = expanded.written(&code);
    let settings = probe.path.with_file_name("clippy.toml");
    let (config, problems) = ClippyConfig::read(&fs::read(&settings).map_err(|e| e.to_string())?);
    if !problems.is_empty() {
        return Err(format!("{}: {problems:?}", settings.display()));
    }
    let package = Package {
        minor: u32::MAX,
        patch: 0,
        config: &config,
        crates: &[],
        macros: &[],
        // The record comes before the rules, and it changes no finding.
        library: Some("probe"),
        harness: false,
    };
    let mut found = Findings::new();
    let code = Source::new(&code);
    let (hits, _) = check_crate(&facts, &code, Store::standard(), &package, |_| true, |_| Level::Allow);
    for (_, hit) in hits {
        let (_, hit) = hit.map_err(|e| format!("{e:?}"))?;
        let key = probe.finding(hit.range.clone(), hit.rule, &format!("{:?}", hit.message.to_string()));
        let mut edits: Vec<_> = hit
            .edits
            .into_iter()
            .map(|(range, mode, text)| probe.edit(range, mode, &format!("{text:?}")))
            .collect();
        edits.sort();
        if found.insert(key.clone(), edits).is_some() {
            return Err(format!("the same finding twice: {key:?}"));
        }
    }
    Ok(found)
}

/// Contract: on each probe crate the native rules give the answers that its record holds, and the driver gives each
/// native finding too. `cargo xtask compare-lint` checks the driver side of the same records. Each row of a probe is a
/// form that a rule reported wrongly or missed on Clippy's own tests or on the 854 crates of the corpus. A defect in a
/// rule changes a line of a record. `RSC_RECORD=1` writes the native side.
#[test]
fn recorded_probes() {
    let write = std::env::var_os("RSC_RECORD").is_some();
    let probes = read(Path::new("tests/fixtures/probes")).expect("readable records");
    let check = |probe: &Probe| {
        let found = findings(probe)?;
        let driver = probe.saved(Side::Driver)?;
        let extra: Vec<_> = found.keys().filter(|key| !driver.contains_key(*key)).collect();
        if !extra.is_empty() {
            return Err(format!("the driver does not give {extra:#?}"));
        }
        probe.check(Side::Native, &found, write)
    };
    let failures: Vec<_> = probes
        .iter()
        .filter_map(|probe| {
            let failure = check(probe).err()?;
            Some(format!("{} {}: {failure}", probe.path.display(), probe.edition))
        })
        .collect();
    assert!(!probes.is_empty() && failures.is_empty(), "{}", failures.join("\n"));
}
