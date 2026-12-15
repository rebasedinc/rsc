//! Replay the two feature-name rules on the saved TC2 package metadata and projected source policy.
//! Only the trusted local qualification capture supplies source paths. Never build or execute a package.

use rsc_lint::{
    Level::{self, Allow, Deny, Forbid, Warn},
    Limits,
    clippy::{
        CratePolicy, Decision, FeatureName, NEGATIVE_FEATURE_NAMES as NEGATIVE, REDUNDANT_FEATURE_NAMES as REDUNDANT,
        RulePolicy, SourcePolicy, workspace_features,
    },
};
use rsc_syntax::{Edition, parse};
use std::{collections::BTreeSet, env, fs::File, io::Read, path::Path};

#[path = "feature_corpus/targets.rs"]
mod targets;

const PACKAGES: usize = 1_000;
const LIMIT: usize = 1 << 20;

// The qualification tables use UTF-8 with tab-separated fields. Bound both the tables and each root.
fn read(path: &Path) -> Result<String, String> {
    let mut text = String::new();
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err(format!("expected a file at {}", path.display()));
    }
    file.take(LIMIT as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if text.len() > LIMIT {
        return Err(format!("{} exceeds one MiB", path.display()));
    }
    Ok(text)
}

fn fields<const N: usize>(line: &str) -> Result<[&str; N], String> {
    let mut parts = line.split('\t');
    let fields = std::array::from_fn(|_| parts.next());
    if parts.next().is_some() || fields.contains(&None) {
        return Err(format!("expected {N} fields in the qualification table"));
    }
    Ok(fields.map(|s| s.expect("checked field count")))
}

fn edition(text: &str) -> Result<Edition, String> {
    match text {
        "2015" => Ok(Edition::E2015),
        "2018" => Ok(Edition::E2018),
        "2021" => Ok(Edition::E2021),
        "2024" => Ok(Edition::E2024),
        other => Err(format!("unsupported edition {other}")),
    }
}

fn features(text: &str) -> Result<Vec<&str>, String> {
    let names: Vec<_> = text.split_terminator(',').collect();
    if names.contains(&"") || text.ends_with(',') || !names.windows(2).all(|w| w[0] < w[1]) {
        return Err("invalid or unordered feature keys".into());
    }
    Ok(names)
}

fn compare<'a>(
    tag: &str,
    names: &[&'a str],
    negative: Level,
    redundant: Level,
) -> Result<Vec<FeatureName<'a>>, String> {
    let check = |a, b| workspace_features(names.iter().copied(), a, b);
    let grouped: Vec<_> = check(negative, redundant).collect();
    for (rule, a, b) in [(NEGATIVE, negative, Allow), (REDUNDANT, Allow, redundant)] {
        if !grouped.iter().copied().filter(|m| m.rule == rule).eq(check(a, b)) {
            return Err(format!("{tag}: isolated {rule} disagrees with its group"));
        }
    }
    Ok(grouped)
}

fn severity(level: Level) -> Result<&'static str, String> {
    match level {
        Deny | Forbid => Ok("error"),
        Warn => Ok("warning"),
        Allow => Err("disabled rule emitted a finding".into()),
    }
}

// The host cannot silently assume the same inactive conditions as the projected driver input.
fn level(
    input: &str,
    name: &str,
    policy: &SourcePolicy<'_>,
    directives: Option<&CratePolicy<'_>>,
) -> Result<(Level, bool), String> {
    let value = match input {
        "allow" => Allow,
        "warn" => Warn,
        "deny" => Deny,
        "forbid" => Forbid,
        _ => return Err(format!("invalid project level for {name}")),
    };
    let rule = RulePolicy::new(name, &["clippy::cargo"], value, Warn);
    let projected = rule.crate_level(policy, 0).1;
    let available = directives.and_then(|d| d.level(&rule));
    if let Some(actual) = &available
        && actual.decision != projected
    {
        return Err(format!(
            "{name}: host decision {actual:?} differs from projected {projected:?}"
        ));
    }
    match projected {
        Decision::Level(l) => Ok((l, available.is_some())),
        Decision::Expect(_) => Err(format!("{name} needs expectation fulfillment evidence")),
    }
}

fn main() -> Result<(), String> {
    let mut args = env::args_os().skip(1);
    let root = args.next().ok_or("expected a TC2 package capture directory")?;
    let targets = match (args.next(), args.next(), args.next()) {
        (None, None, None) => None,
        (Some(flag), Some(dir), None) if flag == "--targets" => Some(dir),
        _ => return Err("expected an optional --targets DIRECTORY".into()),
    };
    let base = Path::new(&root);
    let inputs = read(&base.join("packages.tsv"))?;
    let reference = read(&base.join("want.tsv"))?;
    let mut expected = Vec::new();
    for line in reference.lines() {
        let [tag, rule, severity, message] = fields(line)?;
        match rule {
            NEGATIVE | REDUNDANT => expected.push((tag, rule, severity, message)),
            "clippy::cargo_common_metadata" => (),
            _ => return Err(format!("unexpected package rule in {tag}")),
        }
    }
    let mut expected = expected.into_iter();
    let mut records = inputs.lines();
    let mut seen = BTreeSet::new();
    let mut findings = [0usize; 2];
    let mut unavailable = Vec::new();
    let mut resolved = [0usize; 2];
    let mut blocked = [0usize; 2];
    let mut keys = 0;
    let mut bytes = 0;
    for id in 0..PACKAGES {
        let mut row = |suffix: &str| {
            let line = records.next().ok_or_else(|| format!("missing {id}-{suffix}"))?;
            let data = fields::<16>(line)?;
            if data[0] != format!("{id}-{suffix}") {
                return Err(format!("expected {id}-{suffix}, got {}", data[0]));
            }
            Ok(data)
        };
        let normal = row("normal")?;
        let warn = row("warn")?;
        if normal[1..3] != warn[1..3]
            || normal[6..] != warn[6..]
            || warn[3..5] != ["warn", "warn"]
            || !seen.insert(normal[1])
        {
            return Err(format!("unpaired or repeated package {id}"));
        }
        let edition = edition(normal[2]).map_err(|e| format!("package {id}: {e}"))?;
        let source = read(Path::new(normal[1]))?;
        bytes += source.len();
        let tree = parse(source.as_bytes(), edition);
        // The reference project contains only unconditional inner directives, with conditional selectors inactive.
        let policy = SourcePolicy::read(&tree, 4_000_000, |_| false).map_err(|e| format!("package {id}: {e:?}"))?;
        let directives =
            CratePolicy::read(&tree, Limits::default().work, |_| None).map_err(|e| format!("package {id}: {e:?}"))?;
        let names = features(normal[15]).map_err(|e| format!("package {id}: {e}"))?;
        keys += names.len();
        let mut complete = true;
        for (mode, case) in [normal, warn].into_iter().enumerate() {
            let tag = case[0];
            let resolve =
                |i: usize, name| level(case[i], name, &policy, directives.as_ref()).map_err(|e| format!("{tag}: {e}"));
            let (negative, first) = resolve(3, NEGATIVE)?;
            let (redundant, second) = resolve(4, REDUNDANT)?;
            let available = first && second;
            resolved[mode] += usize::from(available);
            complete &= available;
            for hit in compare(tag, &names, negative, redundant)? {
                let severity = severity(hit.level).map_err(|e| format!("{tag}: {e}"))?;
                let actual = (tag, hit.rule, severity, hit.to_string());
                let wanted = expected.next();
                if wanted != Some((tag, hit.rule, severity, actual.3.as_str())) {
                    return Err(format!("expected {wanted:?}, got {actual:?}"));
                }
                let index = usize::from(hit.rule == REDUNDANT);
                findings[index] += 1;
                blocked[index] += usize::from(!available);
            }
        }
        if !complete {
            unavailable.push(id);
        }
    }
    if records.next().is_some() || expected.next().is_some() || findings.contains(&0) {
        return Err("extra package, unmatched reference finding or missing positive control".into());
    }
    let report = targets
        .as_deref()
        .map(|dir| targets::replay(Path::new(dir)))
        .transpose()?;
    println!("## Saved feature comparisons\n");
    println!("{PACKAGES} root reads and parses, {bytes} source bytes and {keys} resolved feature names.");
    println!("Project and explicit warning policies matched in grouped and isolated checks.\n");
    for ((rule, count), missing) in [NEGATIVE, REDUNDANT].into_iter().zip(findings).zip(blocked) {
        println!(
            "- {rule} matched {count} ordered findings. The policy check without a build could not assess {missing}."
        );
    }
    println!(
        "\nThe policy check without a build resolved both rules under both policies on {} of {PACKAGES} roots.",
        PACKAGES - unavailable.len()
    );
    println!(
        "Project settings resolved on {} roots. Explicit warnings resolved on {} roots.",
        resolved[0], resolved[1]
    );
    if !unavailable.is_empty() {
        println!(
            "\n<details><summary>Unresolved package IDs ({})</summary>\n\n{unavailable:?}\n\n</details>",
            unavailable.len()
        );
    }
    println!(
        "\nScope covers metadata, projected policy, levels and messages. Full project qualification remains open."
    );
    if let Some(report) = report {
        println!("\n{report}");
    }
    Ok(())
}
