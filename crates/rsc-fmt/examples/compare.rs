//! Compares the native formatter with the pinned rustfmt on a manifest of source files.

#[path = "../tests/support/comparison.rs"]
mod comparison;
#[path = "../tests/support/pinned.rs"]
mod pinned;
#[path = "compare/review.rs"]
mod review;
#[path = "compare/snapshot.rs"]
mod snapshot;

use rsc_fmt::{FormatError, Options, StyleEdition};
use rsc_syntax::{Edition, SyntaxTree, parse};
use snapshot::Run;
use std::{
    env, fs,
    path::Path,
    process::{Command, ExitCode, ExitStatus, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Default, Debug)]
struct Counts {
    files: usize,
    exact: usize,
    accepted: usize,
    edited: usize,
    declined: usize,
    unstable: usize,
    structure: usize,
    oracle_conflicts: usize,
    corrections: usize,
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
        [flag, channel, destination] if flag == "--review" => {
            return review::capture(
                Path::new(manifest),
                channel.to_str().ok_or("invalid channel")?,
                Path::new(destination),
            );
        }
        [flag, candidate] if flag == "--against" => {
            return review::changes(Path::new(manifest), Path::new(candidate), &mut std::io::stdout().lock());
        }
        [] => {}
        _ => return Err("expected --capture DIRECTORY, --replay, --review CHANNEL DIRECTORY or --against FILE".into()),
    }
    let rows = snapshot::manifest(Path::new(manifest))?;
    let inputs = projects(&rows, false)?;
    with_workspace(|work| {
        fs::write(work.join("rustfmt.toml"), [])?;
        compare(&mut Run::Live(work), work, &inputs)
    })?
    .report()
}

struct Project<'a> {
    row: usize,
    year: &'a str,
    edition: Edition,
    path: &'a Path,
    style: Option<&'a str>,
}

fn projects(rows: &str, fixtures: bool) -> Result<Vec<Project<'_>>> {
    let mut inputs = Vec::new();
    for (i, line) in rows.lines().enumerate() {
        if i >= 32_768 {
            return Err("the project manifest exceeds 32768 rows".into());
        }
        let (year, rest) = line.split_once('\t').ok_or("expected an edition, tab, and path")?;
        let (style, path) = if fixtures {
            let mut fields = rest.split('\t');
            match (fields.next(), fields.next(), fields.next(), fields.next()) {
                (Some(style @ ("2021" | "2024")), Some(input), Some(target), None) if !target.is_empty() => {
                    (Some(style), input)
                }
                _ => return Err(format!("invalid fixture on line {}", i + 1).into()),
            }
        } else {
            (None, rest)
        };
        if path.is_empty() || path.contains(['\t', '\r', '\0']) {
            return Err(format!("invalid project path on line {}", i + 1).into());
        }
        let edition = comparison::edition(year).ok_or_else(|| format!("unknown Rust edition {year}"))?;
        inputs.push(Project {
            row: i + 1,
            year,
            edition,
            path: Path::new(path),
            style,
        });
    }
    if inputs.is_empty() {
        return Err("the formatting manifest is empty".into());
    }
    inputs.sort_by_key(|p| (p.year, p.style));
    Ok(inputs)
}

fn with_workspace<T>(compare: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    // Parallel comparisons and nested captures can read the same timestamp.
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let work = env::temp_dir().join(format!("rsc-format-{}-{stamp}-{id}", std::process::id()));
    fs::create_dir(&work)?;
    let result = compare(&work);
    fs::remove_dir_all(&work)?;
    result
}

/// Run the two reference passes on each batch before selecting a native target.
struct Reference<'a> {
    project: &'a Project<'a>,
    style: &'static str,
    style_edition: StyleEdition,
    name: &'a Path,
    source: &'a [u8],
    once: &'a [u8],
    twice: &'a [u8],
}

fn references(
    run: &mut Run<'_>,
    inputs: &[Project<'_>],
    channel: Option<&str>,
    mut visit: impl FnMut(&mut Run<'_>, Reference<'_>, &SyntaxTree<'_>) -> Result<()>,
) -> Result<()> {
    let limit = Instant::now();
    for language in inputs.chunk_by(|a, b| a.year == b.year && a.style == b.style) {
        let Project { year, edition, .. } = language[0];
        for batch in language.chunks(32) {
            let mut names = Vec::new();
            let mut sources = Vec::new();
            for project in batch {
                names.push(run.directory().join(format!("case{}.rs", names.len())));
                let fixture = project.style.map(|_| Path::new(pinned::ROOT).join(project.path));
                sources.push(run.file(project, "source", fixture.as_deref().unwrap_or(project.path))?);
            }
            let trees: Vec<_> = sources.iter().map(|s| parse(s, edition)).collect();
            for (style, style_edition) in [("2021", StyleEdition::E2021), ("2024", StyleEdition::E2024)] {
                if language[0].style.is_some_and(|only| only != style) {
                    continue;
                }
                if limit.elapsed() > Duration::from_secs(570) {
                    return Err("the corpus comparison exceeded 570 seconds".into());
                }
                if let Some(work) = run.work() {
                    for (name, source) in names.iter().zip(&sources) {
                        fs::write(name, source)?;
                    }
                    reference(work, channel, year, style, &names)?;
                }
                let first = batch
                    .iter()
                    .zip(&names)
                    .map(|(project, name)| run.file(project, &format!("{style}-first"), name))
                    .collect::<Result<Vec<_>>>()?;
                if let Some(work) = run.work() {
                    reference(work, channel, year, style, &names)?;
                }
                for ((((name, tree), project), once), source) in
                    names.iter().zip(&trees).zip(batch).zip(&first).zip(&sources)
                {
                    let twice = run.file(project, &format!("{style}-second"), name)?;
                    visit(
                        run,
                        Reference {
                            project,
                            style,
                            style_edition,
                            name,
                            source,
                            once,
                            twice: &twice,
                        },
                        tree,
                    )?;
                }
            }
        }
    }
    Ok(())
}

/// The scratch directory holds an empty rustfmt configuration. Rustfmt formats each differing native output there.
fn compare(run: &mut Run<'_>, scratch: &Path, inputs: &[Project<'_>]) -> Result<Counts> {
    let mut counts = Counts::default();
    // A capture already recorded its tools. A replay checks the installed rustfmt before the first use.
    let mut verified = run.work().is_some();
    references(run, inputs, None, |run, case, tree| {
        let Reference {
            project,
            style,
            style_edition,
            name,
            source,
            once,
            twice,
        } = case;
        let year = project.year;
        counts.files += 1;
        let expected = if once == twice {
            if year == "2024" && BEVY_DIAGNOSTICS.contains(&(source, once)) {
                source
            } else {
                once
            }
        } else if project.approved(style, source, once, twice) {
            if let Some(work) = run.work() {
                reference(work, None, year, style, &[name])?;
            }
            if run.file(project, &format!("{style}-third"), name)? != twice {
                return Err("the approved layout changed on its third reference pass".into());
            }
            twice
        } else {
            counts.oracle_conflicts += 1;
            run.outcome(project, style, "reference conflict");
            eprintln!(
                "new rustfmt second-pass difference: {} ({year}, {style})",
                project.path.display()
            );
            return Ok(());
        };
        let correction = once != expected;
        let failure = counts
            .check(tree, Options::new(style_edition), expected, |native| {
                if !std::mem::replace(&mut verified, true) {
                    snapshot::installed(scratch, run.directory())?;
                }
                let name = scratch.join("native.rs");
                fs::write(&name, native)?;
                reference(scratch, None, year, style, &[&name])?;
                Ok(pinned::read_limited(&name, 8192)?)
            })
            .map_err(|e| format!("{} ({year}, {style}): {e}", project.path.display()))?;
        if let Some(reason) = failure {
            run.outcome(project, style, &reason);
            if let Ok(native) = rsc_fmt::format(tree, Options::new(style_edition)) {
                run.keep(project, &format!("{style}-native"), &native)?;
            }
            if counts.files - counts.exact - counts.corrections <= 10 {
                eprintln!(
                    "{reason}: {} ({year}, {style}, {} source bytes)",
                    project.path.display(),
                    source.len()
                );
            }
        } else if correction {
            counts.corrections += 1;
            run.outcome(project, style, "correction");
        } else {
            counts.exact += 1;
            run.outcome(project, style, "exact");
        }

        Ok(())
    })?;
    Ok(counts)
}

impl Project<'_> {
    fn approved(&self, style: &str, source: &[u8], once: &[u8], twice: &[u8]) -> bool {
        let year = self.year;
        (year == "2021"
            && style == "2024"
            && self.path.ends_with("src/codecs/pnm/decoder.rs")
            && known_decoder_change(source, once, twice))
            || (matches!(year, "2021" | "2024")
                && (known_receiver_change(source, once, twice)
                    || known_callback_change(source, once, twice)
                    || known_async_change(source, once, twice)))
    }
}

impl Counts {
    /// Classify a difference by what the pinned rustfmt writes for the native output.
    fn check(
        &mut self,
        tree: &SyntaxTree<'_>,
        options: Options,
        expected: &[u8],
        reformat: impl FnOnce(&[u8]) -> Result<Vec<u8>>,
    ) -> Result<Option<String>> {
        let native = match rsc_fmt::format(tree, options) {
            Ok(native) => native,
            Err(FormatError::Changed(_)) => {
                self.structure += 1;
                return Ok(Some("structure".into()));
            }
            Err(_) => {
                self.declined += 1;
                return Ok(Some("declined".into()));
            }
        };
        let check = comparison::judge(tree, options, &native, expected);
        Ok(if !check.stable {
            self.unstable += 1;
            Some("unstable".into())
        } else if let Some(offset) = check.difference {
            // Rustfmt has no layout of its own for an output that it returns unchanged.
            let edited = reformat(&native)?;
            let verdict = if edited == native {
                self.accepted += 1;
                "rustfmt accepts"
            } else {
                self.edited += 1;
                if edited == expected {
                    "rustfmt edits to the reference"
                } else {
                    "rustfmt edits to a third layout"
                }
            };
            Some(format!("{verdict}, different at byte {offset}"))
        } else {
            None
        })
    }

    fn report(self) -> Result<()> {
        println!("{self:?}");
        if self.files != self.exact + self.corrections {
            return Err("formatter qualification failed".into());
        }
        Ok(())
    }
}

/// Bevy tests expect an error on the line before each `//~^` marker.
/// Each original is the exact target. Both styles moved the marker onto the field and added a comma.
const BEVY_DIAGNOSTICS: &[(&[u8], &[u8])] = &[
    (
        include_bytes!("../tests/fixtures/bevy-derive/deref-invalid.rs"),
        include_bytes!("../tests/fixtures/bevy-derive/deref-invalid-rustfmt.rs"),
    ),
    (
        include_bytes!("../tests/fixtures/bevy-derive/deref-multiple.rs"),
        include_bytes!("../tests/fixtures/bevy-derive/deref-multiple-rustfmt.rs"),
    ),
    (
        include_bytes!("../tests/fixtures/bevy-derive/deref-mut-invalid.rs"),
        include_bytes!("../tests/fixtures/bevy-derive/deref-mut-invalid-rustfmt.rs"),
    ),
    (
        include_bytes!("../tests/fixtures/bevy-derive/deref-mut-multiple.rs"),
        include_bytes!("../tests/fixtures/bevy-derive/deref-mut-multiple-rustfmt.rs"),
    ),
];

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

/// Both styles move three async calls below the binding on pass two. Require all three byte sequences for each input.
fn known_async_change(source: &[u8], first: &[u8], second: &[u8]) -> bool {
    let cases: &[(&[u8], &[u8], &[u8])] = &[
        (
            include_bytes!("../tests/fixtures/async-assignment/55-source.rs"),
            include_bytes!("../tests/fixtures/async-assignment/55-first.rs"),
            include_bytes!("../tests/fixtures/async-assignment/55-stable.rs"),
        ),
        (
            include_bytes!("../tests/fixtures/async-assignment/56-source.rs"),
            include_bytes!("../tests/fixtures/async-assignment/56-first.rs"),
            include_bytes!("../tests/fixtures/async-assignment/56-stable.rs"),
        ),
        (
            include_bytes!("../tests/fixtures/async-assignment/57-source.rs"),
            include_bytes!("../tests/fixtures/async-assignment/57-first.rs"),
            include_bytes!("../tests/fixtures/async-assignment/57-stable.rs"),
        ),
    ];
    cases.contains(&(source, first, second))
}

/// The approved reference difference changes one return in the PNM decoder.
fn known_decoder_change(source: &[u8], first: &[u8], second: &[u8]) -> bool {
    snapshot::digest(source) == "5ed1656183662b94f06a387d9f821aea5536da6bfe9606dcabaef5a1e64a662a"
        && snapshot::digest(first) == "ab26127bc2f6c757c5e8b9f3831b96e6e3da9e273c256f782e2bd030503be323"
        && snapshot::digest(second) == "e488cc7ceb644b3907f5828ab43e81a73c3dd5ddf85e9ed03cc0cd8f934cd159"
}

fn reference(
    work: &Path,
    channel: Option<&str>,
    year: &str,
    style: &str,
    names: &[impl AsRef<std::ffi::OsStr>],
) -> Result<()> {
    let mut command = snapshot::tool("rustfmt", channel);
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
