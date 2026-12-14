//! Compares the native formatter with the pinned rustfmt on a manifest of source files.

#[path = "../../../fuzz/format_tree.rs"]
mod format_tree;
#[path = "../../../fuzz/macro_tokens.rs"]
mod macro_tokens;

#[path = "../tests/support/comparison.rs"]
mod comparison;
#[path = "../tests/support/pinned.rs"]
mod pinned;
#[path = "compare/snapshot.rs"]
mod snapshot;

use rsc_fmt::{Options, StyleEdition};
use rsc_syntax::{Edition, SyntaxTree, parse};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default, Debug)]
struct Counts {
    files: usize,
    matches: usize,
    different: usize,
    declined: usize,
    unstable: usize,
    structure: usize,
    oracle_conflicts: usize,
    exceptions: usize,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (manifest, options) = args.split_first().ok_or("expected a manifest path")?;
    match options {
        [flag] if flag == "--replay" => return snapshot::replay(Path::new(manifest)),
        [flag, destination] if flag == "--capture" => {
            return snapshot::capture(Path::new(manifest), Path::new(destination));
        }
        [] => {}
        _ => return Err("expected --capture DIRECTORY or --replay".into()),
    }
    let rows = fs::read_to_string(manifest)?;
    let inputs = projects(&rows)?;
    with_workspace(|work| compare(work, &inputs))?.report()
}

struct Project<'a> {
    year: &'a str,
    edition: Edition,
    path: &'a Path,
}

fn projects(rows: &str) -> Result<Vec<Project<'_>>> {
    let mut inputs = Vec::new();
    for line in rows.lines() {
        let (year, path) = line.split_once('\t').ok_or("expected an edition, tab, and path")?;
        let edition = comparison::edition(year).ok_or_else(|| format!("unknown Rust edition {year}"))?;
        inputs.push(Project {
            year,
            edition,
            path: Path::new(path),
        });
    }
    if inputs.is_empty() {
        return Err("the formatting manifest is empty".into());
    }
    inputs.sort_by_key(|p| p.year);
    Ok(inputs)
}

fn with_workspace<T>(compare: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let work = env::temp_dir().join(format!("rsc-format-{}-{stamp}", std::process::id()));
    fs::create_dir(&work)?;
    let result = compare(&work);
    fs::remove_dir_all(&work)?;
    result
}

fn compare(work: &Path, inputs: &[Project<'_>]) -> Result<Counts> {
    fs::write(work.join("rustfmt.toml"), [])?;
    let mut counts = Counts::default();
    let limit = Instant::now();
    for language in inputs.chunk_by(|a, b| a.year == b.year) {
        let Project { year, edition, .. } = language[0];
        for batch in language.chunks(32) {
            let mut names = Vec::new();
            let mut sources = Vec::new();
            for project in batch {
                names.push(work.join(format!("case{}.rs", names.len())));
                sources.push(fs::read(project.path)?);
            }
            let trees: Vec<_> = sources.iter().map(|s| parse(s, edition)).collect();
            for (style, style_edition) in [("2021", StyleEdition::E2021), ("2024", StyleEdition::E2024)] {
                if limit.elapsed() > Duration::from_secs(570) {
                    return Err("the corpus comparison exceeded 570 seconds".into());
                }
                for (name, source) in names.iter().zip(&sources) {
                    fs::write(name, source)?;
                }
                reference(work, year, style, &names)?;
                let first: Vec<_> = names.iter().map(fs::read).collect::<io::Result<_>>()?;
                reference(work, year, style, &names)?;
                for ((((name, tree), project), once), source) in
                    names.iter().zip(&trees).zip(batch).zip(&first).zip(&sources)
                {
                    let twice = fs::read(name)?;
                    counts.files += 1;
                    let expected = if once == &twice {
                        once
                    } else if project.approved(style, source, once, &twice) {
                        reference(work, year, style, std::slice::from_ref(name))?;
                        if fs::read(name)? != twice {
                            return Err("the approved layout changed on its third reference pass".into());
                        }
                        counts.exceptions += 1;
                        &twice
                    } else {
                        counts.oracle_conflicts += 1;
                        eprintln!(
                            "new rustfmt second-pass difference: {} ({year}, {style})",
                            project.path.display()
                        );
                        continue;
                    };
                    let failure = counts.check(tree, Options { style_edition }, expected);
                    if let Some(reason) = failure
                        && counts.files - counts.matches <= 10
                    {
                        eprintln!(
                            "{reason}: {} ({year}, {style}, {} source bytes)",
                            project.path.display(),
                            source.len()
                        );
                    }
                }
            }
        }
    }
    Ok(counts)
}

impl Project<'_> {
    fn approved(&self, style: &str, source: &[u8], once: &[u8], twice: &[u8]) -> bool {
        let year = self.year;
        (year == "2021"
            && style == "2024"
            && self.path.ends_with("src/codecs/pnm/decoder.rs")
            && known_decoder_change(once, twice))
            || (matches!(year, "2021" | "2024")
                && (known_receiver_change(source, once, twice) || known_callback_change(source, once, twice)))
    }
}

impl Counts {
    fn check(&mut self, tree: &SyntaxTree<'_>, options: Options, expected: &[u8]) -> Option<&'static str> {
        match comparison::check(tree, options, expected) {
            Err(_) => {
                self.declined += 1;
                Some("declined")
            }
            Ok(check) => {
                if !check.stable {
                    self.unstable += 1;
                    Some("unstable")
                } else if !check.tree || !check.macros {
                    self.structure += 1;
                    Some("structure")
                } else if !check.bytes {
                    self.different += 1;
                    Some("different")
                } else {
                    self.matches += 1;
                    None
                }
            }
        }
    }

    fn report(self) -> Result<()> {
        println!("{self:?}");
        if self.files != self.matches {
            return Err("formatter qualification failed".into());
        }
        Ok(())
    }
}

/// A different source or output must still report a new reference conflict.
fn known_callback_change(source: &[u8], first: &[u8], second: &[u8]) -> bool {
    source == include_bytes!("../tests/fixtures/callback-width/source.rs")
        && first == include_bytes!("../tests/fixtures/callback-width/first.rs")
        && second == include_bytes!("../tests/fixtures/callback-width/stable.rs")
}

/// Check the recorded receiver example in both styles.
fn known_receiver_change(source: &[u8], first: &[u8], second: &[u8]) -> bool {
    source == include_bytes!("../tests/fixtures/return-receiver/source.rs")
        && first == include_bytes!("../tests/fixtures/return-receiver/first.rs")
        && second == include_bytes!("../tests/fixtures/return-receiver/stable.rs")
}

/// The approved reference difference changes one return in the PNM decoder.
fn known_decoder_change(first: &[u8], second: &[u8]) -> bool {
    let old =
        b"                            return Err(DecoderError::InvalidDigit(ErrorDataSource::Preamble).into());\n";
    let new = b"                            return Err(\n                                DecoderError::InvalidDigit(ErrorDataSource::Preamble).into()\n                            );\n";
    let mut positions = first.windows(old.len()).enumerate().filter(|(_, w)| *w == old);
    let Some((i, _)) = positions.next() else { return false };
    positions.next().is_none()
        && second.get(..i) == Some(&first[..i])
        && second.get(i..i + new.len()) == Some(new)
        && second.get(i + new.len()..) == Some(&first[i + old.len()..])
}

fn reference(work: &Path, year: &str, style: &str, names: &[PathBuf]) -> Result<()> {
    let mut command = Command::new("rustfmt");
    command
        .current_dir(work)
        .args([
            "--config-path",
            "rustfmt.toml",
            "--edition",
            year,
            "--style-edition",
            style,
            "--config",
            "skip_children=true",
        ])
        .args(names);
    let status = run_tool(&mut command)?;
    if !status.success() {
        return Err(format!("rustfmt rejected a reference batch ({year}, {style}, {status})").into());
    }
    Ok(())
}

fn run_tool(command: &mut Command) -> Result<ExitStatus> {
    let mut child = command.stdin(Stdio::null()).spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if start.elapsed() >= Duration::from_secs(30) {
            child.kill()?;
            child.wait()?;
            return Err(format!("{:?} exceeded its 30-second budget", command.get_program()).into());
        }
        thread::sleep(Duration::from_millis(5));
    }
}
