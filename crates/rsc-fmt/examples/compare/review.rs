//! Compare installed releases offline. Only the workspace pin can qualify native output.

use super::{
    Result,
    pinned::{identical, read},
    projects, references, run_tool,
    snapshot::{self, PROJECTS, Run, SUMS, digest},
};
use std::{collections::BTreeMap, fs, io::Write, path::Path};

/// A path can occur several times in a project manifest. Pair occurrences in manifest order.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    language: String,
    style: &'static str,
    path: String,
}

struct Case {
    row: usize,
    source: String,
    first: String,
    second: String,
}

#[derive(Default)]
struct Review {
    settings: BTreeMap<String, String>,
    cases: BTreeMap<Key, Vec<Case>>,
}

fn check_channel(channel: &str) -> Result<()> {
    if !channel.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        || !channel
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err("expected an installed rustup channel name".into());
    }
    Ok(())
}

pub(super) fn capture(path: &Path, channel: &str, destination: &Path) -> Result<()> {
    check_channel(channel)?;
    let rows = snapshot::manifest(path)?;
    let name = if rows.lines().next().is_some_and(|row| row.split('\t').count() == 4) {
        let suite = super::pinned::Suite::load(path)?;
        identical("cases.tsv", rows.as_bytes(), &suite.files["cases.tsv"])?;
        "cases.tsv"
    } else {
        PROJECTS
    };
    snapshot::capture_into(destination, Some(channel), "", |work| {
        snapshot::save_manifest(destination, name, &rows)?;
        let mut run = Run::Capture {
            work,
            root: destination,
            sums: String::new(),
        };
        collect(&mut run, destination, name, &rows, Some(channel))?;
        Ok(())
    })
}

fn load(path: &Path) -> Result<Review> {
    let Some(name @ (PROJECTS | "cases.tsv")) = path.file_name().and_then(|name| name.to_str()) else {
        return Err("expected projects.tsv or cases.tsv from a version review".into());
    };
    let root = path.parent().ok_or("missing review directory")?;
    let sums = String::from_utf8(super::pinned::read_limited(&root.join(SUMS), 32768)?)?;
    collect(
        &mut Run::Replay { root, sums: &sums },
        root,
        name,
        &snapshot::manifest(path)?,
        None,
    )
}

fn collect(run: &mut Run<'_>, root: &Path, name: &str, rows: &str, channel: Option<&str>) -> Result<Review> {
    let inputs = projects(rows, name == "cases.tsv")?;
    let header = run.header(root, name, rows)?;
    let mut review = Review::default();
    let recorded = header
        .selection
        .strip_prefix("[toolchain]\nchannel = \"")
        .and_then(|s| s.strip_suffix("\"\n"))
        .ok_or("invalid review channel")?;
    check_channel(recorded)?;
    if channel.is_some_and(|c| c != recorded) {
        return Err("the selected channel changed during capture".into());
    }
    review.settings.insert("channel".into(), recorded.into());
    for (name, version) in header.tools {
        let title = version
            .lines()
            .next()
            .filter(|line| line.starts_with(&format!("{name} ")))
            .ok_or_else(|| format!("missing {name} identity"))?;
        review.settings.insert(name.into(), title.into());
        if name != "rustfmt" {
            let (machine, revision) = snapshot::revision(&version)?;
            if review
                .settings
                .insert("host".into(), machine.into())
                .is_some_and(|host| host != machine)
            {
                return Err("compiler and Cargo hosts disagree".into());
            }
            review.settings.insert(format!("{name} revision"), revision.into());
        }
    }
    for lang in ["2021", "2024"] {
        for style in ["2021", "2024"] {
            defaults(run, root, channel, lang, style, &mut review.settings)?;
        }
    }
    references(run, &inputs, channel, |_, case, _| {
        let key = Key {
            language: case.project.year.into(),
            style: case.style,
            path: case.project.path.display().to_string(),
        };
        review.cases.entry(key).or_default().push(Case {
            row: case.project.row,
            source: digest(case.source),
            first: digest(case.once),
            second: digest(case.twice),
        });
        Ok(())
    })?;
    run.finish(root)?;
    Ok(review)
}

fn defaults(
    run: &mut Run<'_>,
    root: &Path,
    channel: Option<&str>,
    lang: &str,
    style: &str,
    settings: &mut BTreeMap<String, String>,
) -> Result<()> {
    let name = format!("defaults-{lang}-{style}.toml");
    let path = root.join(&name);
    if let Some(work) = run.work() {
        let status = run_tool(
            snapshot::tool("rustfmt", channel)
                .current_dir(work)
                .args([
                    "--edition",
                    lang,
                    "--style-edition",
                    style,
                    "--config-path",
                    "rustfmt.toml",
                    "--print-config",
                    "current",
                    "rustfmt.toml",
                ])
                .stdout(fs::File::create_new(&path)?),
        )?;
        if !status.success() {
            return Err(format!("cannot read {name} ({status})").into());
        }
    }
    let bytes = read(&path)?;
    run.checksum(&name, &bytes)?;
    let mut options = BTreeMap::new();
    for line in std::str::from_utf8(&bytes)?.lines() {
        let (key, value) = line
            .split_once(" = ")
            .ok_or_else(|| format!("invalid default in {name}"))?;
        if key.is_empty() || value.is_empty() || options.insert(key, value).is_some() {
            return Err(format!("invalid or repeated {key} in {name}").into());
        }
    }
    for (key, want) in [("edition", lang), ("style_edition", style)] {
        if !options.get(key).is_some_and(|v| *v == format!("\"{want}\"")) {
            return Err(format!("missing or incorrect {key} in {name}").into());
        }
    }
    for (key, value) in options {
        settings.insert(format!("default {lang} {style} {key}"), value.to_owned());
    }
    Ok(())
}

/// Validate both inputs before writing any findings. A comparison never updates a baseline.
pub(super) fn changes(previous: &Path, candidate: &Path, out: &mut impl Write) -> Result<()> {
    let mut old = load(previous)?;
    let mut new = load(candidate)?;
    for (name, before) in old.settings {
        match new.settings.remove(&name) {
            Some(after) if after != before => writeln!(out, "changed {name}: {before} -> {after}")?,
            Some(_) => {}
            None => writeln!(out, "removed {name}: {before}")?,
        }
    }
    for (name, value) in new.settings {
        writeln!(out, "added {name}: {value}")?;
    }
    for (key, before) in &mut old.cases {
        if let Some(after) = new.cases.get_mut(key) {
            let pairs = before.len().min(after.len());
            for (a, b) in before.drain(..pairs).zip(after.drain(..pairs)) {
                compare_case(out, key, &a, &b)?;
            }
        }
    }
    // Infer a rename only for a unique source and edition pair on each side.
    let mut unmatched = BTreeMap::<_, (Vec<_>, Vec<_>)>::new();
    for (key, cases) in &old.cases {
        for case in cases {
            unmatched
                .entry((&key.language, key.style, &case.source))
                .or_default()
                .0
                .push((key, case));
        }
    }
    for (key, cases) in &new.cases {
        for case in cases {
            unmatched
                .entry((&key.language, key.style, &case.source))
                .or_default()
                .1
                .push((key, case));
        }
    }
    for (removed, added) in unmatched.into_values() {
        if let ([(key, case)], [(to, after)]) = (removed.as_slice(), added.as_slice()) {
            writeln!(
                out,
                "renamed {} {} {} -> {}",
                key.language, key.style, key.path, to.path
            )?;
            compare_case(out, to, case, after)?;
            continue;
        }
        for (change, cases) in [("removed", removed), ("added", added)] {
            for (key, case) in cases {
                writeln!(
                    out,
                    "{change} {} {} row {} {}",
                    key.language, key.style, case.row, key.path
                )?;
            }
        }
    }
    Ok(())
}

fn compare_case(out: &mut impl Write, key: &Key, a: &Case, b: &Case) -> Result<()> {
    let style = key.style;
    for (part, left, right) in [
        ("source", &a.source, &b.source),
        ("first", &a.first, &b.first),
        ("second", &a.second, &b.second),
    ] {
        if left != right {
            let suffix = if part == "source" {
                part.to_owned()
            } else {
                format!("{style}-{part}")
            };
            writeln!(out, "changed {part} {} {style} {}", key.language, key.path)?;
            writeln!(
                out,
                "diff -u \"$old/{}-{suffix}.rs\" \"$new/{}-{suffix}.rs\"",
                a.row, b.row
            )?;
        }
    }
    Ok(())
}

/// Equal case counts can hide a rename and a replacement. Equal versions can hide a changed default or first pass.
#[test]
fn review_detects_changes_without_mutating_the_baseline() -> Result<()> {
    super::with_workspace(|dir| {
        let old = dir.join("old");
        let new = dir.join("new");
        let a = dir.join("a.rs");
        let b = dir.join("b.rs");
        let c = dir.join("c.rs");
        let d = dir.join("d.rs");
        let list = dir.join(PROJECTS);
        fs::write(&a, b"fn one() {}\n")?;
        fs::write(&b, b"fn two() {}\n")?;
        let channel = std::env::var("RUSTUP_TOOLCHAIN")?;
        fs::write(&list, format!("2021\t{}\n2024\t{}\n", a.display(), b.display()))?;
        capture(&list, &channel, &old)?;
        fs::rename(&a, &c)?;
        fs::remove_file(&b)?;
        fs::write(&d, b"fn three() {}\n")?;
        fs::write(&list, format!("2024\t{}\n2021\t{}\n", d.display(), c.display()))?;
        capture(&list, &channel, &new)?;
        fs::remove_file(&c)?;
        fs::remove_file(&d)?;

        let original = fs::read_to_string(old.join(SUMS))?;
        let mut sums = fs::read_to_string(new.join(SUMS))?;
        let mut output = Vec::new();
        let defaults = "defaults-2024-2021.toml";
        let config = fs::read_to_string(new.join(defaults))?.replace("max_width = 100\n", "max_width = 99\n");
        for (name, text) in [(defaults, config.as_str()), ("2-2024-first.rs", "fn one() { }\n")] {
            let file = new.join(name);
            let before = fs::read(&file)?;
            fs::write(file, text)?;
            sums = sums.replace(
                &format!("{}  {name}\n", digest(&before)),
                &format!("{}  {name}\n", digest(text.as_bytes())),
            );
        }
        let before = old.join(PROJECTS);
        let after = new.join(PROJECTS);
        let error = changes(&before, &after, &mut output).expect_err("changed bytes require a new capture");
        assert_eq!(error.to_string(), "SHA256SUMS mismatch for defaults-2024-2021.toml");
        assert!(output.is_empty());
        fs::write(new.join(SUMS), sums)?;
        changes(&before, &after, &mut output)?;
        let mut lines = std::str::from_utf8(&output)?.lines().collect::<Vec<_>>();
        lines.sort_unstable();
        assert_eq!(
            lines,
            [
                format!("added 2024 2021 row 1 {}", d.display()),
                format!("added 2024 2024 row 1 {}", d.display()),
                "changed default 2024 2021 max_width: 100 -> 99".into(),
                format!("changed first 2021 2024 {}", c.display()),
                "diff -u \"$old/1-2024-first.rs\" \"$new/2-2024-first.rs\"".into(),
                format!("removed 2024 2021 row 2 {}", b.display()),
                format!("removed 2024 2024 row 2 {}", b.display()),
                format!("renamed 2021 2021 {} -> {}", a.display(), c.display()),
                format!("renamed 2021 2024 {} -> {}", a.display(), c.display()),
            ]
        );
        assert_eq!(fs::read_to_string(old.join(SUMS))?, original);
        Ok(())
    })
}
