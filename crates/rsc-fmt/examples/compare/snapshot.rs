//! Capture the pinned suite or project files. Replay reads the saved files without starting rustfmt.

use super::{Counts, Project, Result, compare, pinned, projects, reference, run_tool, with_workspace};
use pinned::{Suite, Totals, identical, read, read_limited};
use std::{
    fs,
    io::Write,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

const TOOLCHAIN: &[u8] = include_bytes!("../../../../rust-toolchain.toml");

pub(super) const PROJECTS: &str = "projects.tsv";
pub(super) const SUMS: &str = "SHA256SUMS";

pub(super) fn manifest(path: &Path) -> Result<String> {
    Ok(String::from_utf8(read_limited(path, 8192)?)?)
}

pub(super) fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in rscrypto::Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
    }
    hex
}

pub(super) struct Header {
    pub selection: String,
    pub config: String,
    pub tools: [(&'static str, String); 3],
}

pub(super) fn revision(info: &str) -> Result<(&str, &str)> {
    let field = |prefix| info.lines().find_map(|line| line.strip_prefix(prefix));
    let host = field("host: ").filter(|s| !s.is_empty()).ok_or("missing tool host")?;
    let hash = field("commit-hash: ")
        .filter(|v| v.len() == 40 && v.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or("invalid tool revision")?;
    Ok((host, hash))
}

/// Use the manifest row for storage. Original paths serve only as labels during replay.
pub(super) enum Run<'a> {
    Live(&'a Path),
    Capture {
        work: &'a Path,
        root: &'a Path,
        sums: String,
    },
    Replay {
        root: &'a Path,
        sums: &'a str,
    },
}

impl Run<'_> {
    pub(super) fn work(&self) -> Option<&Path> {
        match self {
            Self::Live(work) | Self::Capture { work, .. } => Some(work),
            Self::Replay { .. } => None,
        }
    }

    pub(super) fn directory(&self) -> &Path {
        match self {
            Self::Live(work) | Self::Capture { work, .. } => work,
            Self::Replay { root, .. } => root,
        }
    }

    pub(super) fn checksum(&mut self, name: &str, bytes: &[u8]) -> Result<()> {
        let line = format!("{}  {name}\n", digest(bytes));
        match self {
            Self::Live(_) => {}
            Self::Capture { sums, .. } => {
                sums.push_str(&line);
            }
            Self::Replay { sums, .. } => {
                *sums = sums
                    .strip_prefix(&line)
                    .ok_or_else(|| format!("{SUMS} mismatch for {name}"))?;
            }
        }
        Ok(())
    }

    /// A capture keeps the native output of a row that is not exact, for review. No checksum covers it, because a
    /// replay formats the source again.
    pub(super) fn keep(&self, project: &Project<'_>, part: &str, bytes: &[u8]) -> Result<()> {
        if let Self::Capture { root, .. } = self {
            fs::File::create_new(root.join(format!("{}-{part}.rs", project.row)))?.write_all(bytes)?;
        }
        Ok(())
    }

    fn compare_projects(&mut self, root: &Path, rows: &str, scratch: &Path) -> Result<Counts> {
        let config = self.header(root, PROJECTS, rows)?.config;
        let counts = compare(self, scratch, &config, &projects(rows, false)?)?;
        self.finish(root)?;
        Ok(counts)
    }

    pub(super) fn header(&mut self, root: &Path, name: &str, rows: &str) -> Result<Header> {
        self.checksum(name, rows.as_bytes())?;
        let mut file = |name: &str| -> Result<String> {
            let bytes = read(&root.join(name))?;
            self.checksum(name, &bytes)?;
            Ok(String::from_utf8(bytes)?)
        };
        Ok(Header {
            selection: file("rust-toolchain.toml")?,
            config: file("rustfmt.toml")?,
            tools: [
                ("rustc", file("rustc.txt")?),
                ("cargo", file("cargo.txt")?),
                ("rustfmt", file("rustfmt.txt")?),
            ],
        })
    }

    pub(super) fn finish(&mut self, root: &Path) -> Result<()> {
        match self {
            Self::Capture { sums, .. } => {
                fs::File::create_new(root.join(SUMS))?.write_all(sums.as_bytes())?;
                identical(SUMS, &read_limited(&root.join(SUMS), 32768)?, sums.as_bytes())?;
            }
            Self::Replay { sums, .. } if !sums.is_empty() => return Err(format!("extra entry in {SUMS}").into()),
            _ => {}
        }
        Ok(())
    }

    pub(super) fn file(&mut self, project: &Project<'_>, part: &str, original: &Path) -> Result<Vec<u8>> {
        let name = format!("{}-{part}.rs", project.row);
        let bytes = match self {
            Self::Live(_) => return Ok(read_limited(original, 8192)?),
            Self::Capture { root, .. } => {
                let bytes = read_limited(original, 8192)?;
                let path = root.join(&name);
                fs::File::create_new(&path)?.write_all(&bytes)?;
                identical(&name, &read_limited(&path, 8192)?, &bytes)?;
                bytes
            }
            Self::Replay { root, .. } => read_limited(&root.join(&name), 8192)
                .map_err(|e| format!("{} ({}): {e}", project.path.display(), project.year))?,
        };
        self.checksum(&name, &bytes)
            .map_err(|e| format!("{} ({}): {e}", project.path.display(), project.year))?;
        Ok(bytes)
    }

    pub(super) fn outcome(&self, project: &Project<'_>, style: &str, kept: usize, outcome: &str) {
        if !matches!(self, Self::Live(_)) {
            println!(
                "{}\t{}\t{style}\t{kept}\t{outcome}\t{}",
                project.row,
                project.year,
                project.path.display()
            );
        }
    }
}

/// `config` is the text of the `rustfmt.toml` that both formatters read.
pub(super) fn capture(path: &Path, destination: &Path, config: &str) -> Result<()> {
    let rows = manifest(path)?;
    if rows.lines().next().is_some_and(|line| line.split('\t').count() == 2) {
        // A complete capture remains useful when a native result differs.
        return capture_projects(destination, &rows, config)?.report();
    }
    if !config.is_empty() {
        return Err("the pinned suite has no settings".into());
    }
    let mut suite = Suite::load(path)?;
    capture_into(destination, None, "", |work| {
        verify_reference(work, &mut suite)?;
        suite.save(destination)?;
        replay(&destination.join("cases.tsv"))
    })
}

fn capture_projects(destination: &Path, rows: &str, config: &str) -> Result<Counts> {
    capture_into(destination, None, config, |work| {
        save_manifest(destination, PROJECTS, rows)?;
        Run::Capture {
            work,
            root: destination,
            sums: String::new(),
        }
        .compare_projects(destination, rows, work)
    })
}

fn replay_projects(root: &Path, rows: &str) -> Result<Counts> {
    let sums = String::from_utf8(read_limited(&root.join(SUMS), 32768)?)?;
    with_workspace(|work| {
        fs::copy(root.join("rustfmt.toml"), work.join("rustfmt.toml"))?;
        Run::Replay { root, sums: &sums }.compare_projects(root, rows, work)
    })
}

/// A replay classifies a difference with the installed rustfmt. Require the version that wrote the capture.
pub(super) fn installed(scratch: &Path, root: &Path) -> Result<()> {
    let version = scratch.join("rustfmt.txt");
    let status = run_tool(
        tool("rustfmt", None)
            .arg("--version")
            .stdout(fs::File::create(&version)?),
    )?;
    if !status.success() {
        return Err(format!("rustfmt --version failed ({status})").into());
    }
    identical(
        "the installed rustfmt",
        &read(&version)?,
        &read(&root.join("rustfmt.txt"))?,
    )?;
    Ok(())
}

pub(super) fn save_manifest(root: &Path, name: &str, rows: &str) -> Result<()> {
    let file = root.join(name);
    fs::File::create_new(&file)?.write_all(rows.as_bytes())?;
    identical(name, manifest(&file)?.as_bytes(), rows.as_bytes())?;
    Ok(())
}

/// Run only an installed toolchain. Keep the selected workspace channel for qualification.
pub(super) fn tool(name: &str, channel: Option<&str>) -> Command {
    if let Some(channel) = channel {
        let mut cmd = Command::new("rustup");
        cmd.env("RUSTUP_AUTO_INSTALL", "0").args(["run", channel, name]);
        cmd
    } else {
        Command::new(name)
    }
}

pub(super) fn capture_into<T>(
    destination: &Path,
    channel: Option<&str>,
    config: &str,
    save: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    fs::create_dir(destination).map_err(|e| format!("cannot create {}: {e}", destination.display()))?;
    let result = with_workspace(|work| {
        fs::write(work.join("rustfmt.toml"), config)?;
        let selection = channel.map(|c| format!("[toolchain]\nchannel = \"{c}\"\n"));
        fs::write(
            destination.join("rust-toolchain.toml"),
            selection.as_deref().map_or(TOOLCHAIN, str::as_bytes),
        )?;
        fs::write(destination.join("rustfmt.toml"), config)?;
        for (name, flag) in [("rustc", "-Vv"), ("cargo", "-Vv"), ("rustfmt", "--version")] {
            let output = fs::File::create(destination.join(format!("{name}.txt")))?;
            let status = run_tool(tool(name, channel).arg(flag).stdout(output))?;
            if !status.success() {
                return Err(format!("{name} {flag} failed ({status})").into());
            }
        }
        if channel.is_none() {
            identity(destination)?;
        }
        save(work)
    });
    if result.is_err() {
        fs::remove_dir_all(destination)?;
    }
    result
}

fn identity(root: &Path) -> Result<()> {
    identical(
        "rust-toolchain.toml",
        &read(&root.join("rust-toolchain.toml"))?,
        TOOLCHAIN,
    )?;
    let mut host = None;
    for (tool, expected) in [
        ("rustc", "61893d56367670287cae0462cb6618d050a27b2f"),
        ("cargo", "39eba940bf913a566c4763c836cbe24b9f975200"),
    ] {
        let info = String::from_utf8(read(&root.join(format!("{tool}.txt")))?)?;
        let (machine, hash) = revision(&info)?;
        if hash != expected || host.as_deref().is_some_and(|h| h != machine) {
            return Err(format!("unexpected {tool} revision or host").into());
        }
        host = Some(machine.to_owned());
    }
    let version = String::from_utf8(read(&root.join("rustfmt.txt"))?)?;
    if version.trim_end() != "rustfmt 1.12.0-nightly (61893d5636 2026-12-04)" {
        return Err("unexpected rustfmt version".into());
    }
    Ok(())
}

fn verify_reference(work: &Path, suite: &mut Suite) -> Result<()> {
    let start = Instant::now();
    suite.profiles.sort_by_key(|p| (p.year, p.style));
    for group in suite.profiles.chunk_by(|a, b| (a.year, a.style) == (b.year, b.style)) {
        for batch in group.chunks(32) {
            let mut names = Vec::new();
            for profile in batch {
                let name = work.join(format!("case{}.rs", names.len()));
                fs::write(&name, &suite.files[profile.input])?;
                names.push(name);
            }
            for pass in 1..=2 {
                if start.elapsed() > Duration::from_secs(570) {
                    return Err("the fixture comparison exceeded 570 seconds".into());
                }
                reference(work, None, batch[0].year, batch[0].style, &names)?;
                for (profile, name) in batch.iter().zip(&names) {
                    let label = format!(
                        "{} ({}, {}) rustfmt pass {pass}",
                        profile.input, profile.year, profile.style
                    );
                    identical(&label, &read(name)?, &suite.files[&profile.reference])?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn replay(path: &Path) -> Result<()> {
    let root = path.parent().ok_or("missing snapshot directory")?;
    identity(root)?;
    if path.file_name().is_some_and(|name| name == PROJECTS) {
        return replay_projects(root, &manifest(path)?)?.report();
    }
    let suite = Suite::load(path)?;
    let Totals {
        exact,
        compiler,
        comments,
    } = suite.check()?;
    println!(
        "{} profiles: {exact} exact, {compiler} compiler corrections, {comments} comment corrections",
        suite.profiles.len()
    );
    Ok(())
}

/// Replay must use the saved source and detect a changed first pass even when the target still matches.
#[test]
fn replay_protects_the_original_reference() -> Result<()> {
    with_workspace(|dir| {
        let source = dir.join("callback.rs");
        let list = dir.join("input.tsv");
        let saved = dir.join("saved");
        fs::write(&source, include_bytes!("../../tests/fixtures/callback-width/source.rs"))?;
        fs::write(&list, format!("2021\t{}\n", source.display()))?;
        capture(&list, &saved, "")?;
        fs::remove_file(&source)?;
        let manifest = saved.join(PROJECTS);
        replay(&manifest)?;

        let first = include_bytes!("../../tests/fixtures/callback-width/first.rs");
        let target = include_bytes!("../../tests/fixtures/callback-width/stable.rs");
        for style in ["2021", "2024"] {
            assert_eq!(read(&saved.join(format!("1-{style}-first.rs")))?, first);
            assert_eq!(read(&saved.join(format!("1-{style}-second.rs")))?, target);
        }
        let mut changed = *first;
        changed[0] ^= 1;
        fs::write(saved.join("1-2024-first.rs"), changed)?;
        let error = replay(&manifest).expect_err("replay accepted a changed first pass");
        assert_eq!(
            error.to_string(),
            format!("{} (2021): SHA256SUMS mismatch for 1-2024-first.rs", source.display())
        );
        Ok(())
    })
}

/// A comparison must separate a difference that rustfmt returns unchanged from a difference that rustfmt edits.
/// Rustfmt keeps a line of 123 columns in the block receiver example and accepts the native layout of that line.
/// It sorts the modules that the native output keeps in place. One count for both hid which profiles need work.
#[test]
fn rustfmt_classifies_each_difference() -> Result<()> {
    with_workspace(|dir| {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let rows = format!(
            "2021\t{}\n2021\t{}\n",
            fixtures.join("chain-width/wide-block-receiver.rs").display(),
            fixtures
                .join("rustfmt/source/configs/reorder_modules/true.rs")
                .display()
        );
        let saved = dir.join("saved");
        for counts in [capture_projects(&saved, &rows, "")?, replay_projects(&saved, &rows)?] {
            assert_eq!(
                [counts.files, counts.exact, counts.accepted, counts.edited],
                [4, 0, 2, 2]
            );
        }
        // A replay must not classify with a rustfmt version that differs from the capture.
        fs::write(saved.join("rustfmt.txt"), "rustfmt 0.0.0\n")?;
        let error = installed(dir, &saved).expect_err("accepted another rustfmt version");
        assert_eq!(error.to_string(), "the installed rustfmt differs at byte 8");
        Ok(())
    })
}

/// The check of each push compares a crate with several settings, and it counts the rows without a layout. Both
/// formatters must read the settings, and only the three rows of the skipped function keep the layout of the source.
#[test]
fn a_capture_uses_the_settings_and_counts_the_kept_rows() -> Result<()> {
    with_workspace(|dir| {
        let (source, saved) = (dir.join("source.rs"), dir.join("saved"));
        fs::write(
            &source,
            "#[rustfmt::skip]\nfn a() {\n  b( );\n}\nfn c() { call(first_argument, second_argument); }\n",
        )?;
        let rows = format!("2021\t{}\n", source.display());
        let counts = capture_projects(&saved, &rows, "max_width = 40\n")?;
        assert_eq!([counts.files, counts.exact, counts.kept], [2, 2, 6]);
        let expected = "#[rustfmt::skip]\nfn a() {\n  b( );\n}\nfn c() {\n    call(\n        first_argument,\n        \
                        second_argument,\n    );\n}\n";
        assert_eq!(String::from_utf8(read(&saved.join("1-2024-second.rs"))?)?, expected);
        Ok(())
    })
}
