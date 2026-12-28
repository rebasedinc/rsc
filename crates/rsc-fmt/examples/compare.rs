//! Compares the native formatter with the pinned rustfmt on a manifest of source files.

#[path = "../tests/support/comparison.rs"]
mod comparison;
#[path = "../tests/support/pinned.rs"]
mod pinned;
#[path = "compare/review.rs"]
mod review;
#[path = "compare/snapshot.rs"]
mod snapshot;

use rsc_fmt::{FormatError, Options, Settings, Value};
use rsc_syntax::{Edition, Kind, SyntaxTree, lex, parse};
use snapshot::Run;
use std::{
    collections::BTreeSet,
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
    /// The rows without a layout.
    kept: usize,
    /// The CPU time of one format of each file, and of the first pass of rustfmt, in ticks.
    native: u64,
    rustfmt: u64,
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
            return snapshot::capture(Path::new(manifest), Path::new(destination), "");
        }
        [flag, destination, config] if flag == "--capture" => {
            let config = snapshot::manifest(Path::new(config))?;
            return snapshot::capture(Path::new(manifest), Path::new(destination), &config);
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
        _ => {
            return Err(
                "expected --capture DIRECTORY [CONFIG], --replay, --review CHANNEL DIRECTORY or --against FILE".into(),
            );
        }
    }
    let rows = snapshot::manifest(Path::new(manifest))?;
    let inputs = projects(&rows, false)?;
    with_workspace(|work| {
        fs::write(work.join("rustfmt.toml"), [])?;
        compare(&mut Run::Live(work), work, "", &inputs)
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

/// The two reference passes of one file. The second pass is the target, because one native call returns a stable layout.
struct Reference<'a> {
    project: &'a Project<'a>,
    style: &'static str,
    source: &'a [u8],
    once: &'a [u8],
    twice: &'a [u8],
}

/// Gives `visit` each file in each style. Returns the CPU time of the first pass of rustfmt.
fn references(
    run: &mut Run<'_>,
    inputs: &[Project<'_>],
    channel: Option<&str>,
    mut visit: impl FnMut(&mut Run<'_>, Reference<'_>, &SyntaxTree<'_>) -> Result<()>,
) -> Result<u64> {
    let limit = Instant::now();
    let mut ticks = 0;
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
            for style in ["2021", "2024"] {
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
                    let [_, start] = cpu();
                    reference(work, channel, year, style, &names)?;
                    ticks += cpu()[1] - start;
                }
                let first = batch
                    .iter()
                    .zip(&names)
                    .map(|(project, name)| run.file(project, &format!("{style}-first"), name))
                    .collect::<Result<Vec<_>>>()?;
                // Rustfmt writes a file that it left unchanged as before.
                let changed: Vec<_> = (names.iter().zip(&first).zip(&sources))
                    .filter_map(|((name, once), source)| (once != source).then_some(name))
                    .collect();
                if let Some(work) = run.work().filter(|_| !changed.is_empty()) {
                    reference(work, channel, year, style, &changed)?;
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
    Ok(ticks)
}

/// The CPU time of this process and of its finished children, in ticks. Zero on a host without `/proc`.
fn cpu() -> [u64; 2] {
    let stat = fs::read_to_string("/proc/self/stat").unwrap_or_default();
    // The name of the program ends with the last parenthesis. The first time is the twelfth field after it.
    let fields = stat.rsplit(") ").next().unwrap_or_default();
    let mut ticks = (fields.split(' ').skip(11)).map(|field| field.parse().unwrap_or(0));
    std::array::from_fn(|_| ticks.next().unwrap_or(0) + ticks.next().unwrap_or(0))
}

/// The options of a `rustfmt.toml` with one `KEY = VALUE` on each row. Nightly rustfmt reads each key.
fn options(config: &str, edition: Edition, style: &str) -> Result<Options> {
    let mut settings = Settings::new(true);
    for row in config.lines().chain([&*format!("style_edition = \"{style}\"")]) {
        let (key, value) = row.split_once(" = ").ok_or("expected KEY = VALUE on each row")?;
        let value = match (value.parse(), value.parse()) {
            (Ok(number), _) => Value::Number(number),
            (_, Ok(flag)) => Value::Flag(flag),
            _ => Value::Text(value.trim_matches('"')),
        };
        (settings.set(key, value)).map_err(|refusal| format!("`{row}` is refused: {refusal:?}"))?;
    }
    Ok(settings.options(edition))
}

/// The rows that keep the layout of the source. Three, four or five more spaces in front of each row that starts outside
/// a comment and a string change only these rows of the result. With one number, a block that moves would not show.
fn kept(tree: &SyntaxTree<'_>, options: Options, native: &[u8]) -> usize {
    let (source, edition) = (tree.source(), tree.edition());
    let mut moved = Vec::with_capacity(2 * source.len());
    let mut turn = 0;
    for token in lex(source, edition) {
        let text = &source[token.range];
        moved.extend_from_slice(text);
        if token.kind == Kind::Whitespace && text.contains(&b'\n') {
            moved.resize(moved.len() + 3 + turn % 3, b' ');
            turn += 1;
        }
    }
    let rows: BTreeSet<_> = native.split(|&byte| byte == b'\n').collect();
    match comparison::format(&parse(&moved, edition), options) {
        Ok(layout) => (layout.split(|&byte| byte == b'\n'))
            .filter(|row| !rows.contains(row))
            .count(),
        // The other spaces take the layout from the whole file.
        Err(_) => rows.len(),
    }
}

/// The scratch directory holds `config` as its `rustfmt.toml`. Rustfmt formats each differing native output there.
fn compare(run: &mut Run<'_>, scratch: &Path, config: &str, inputs: &[Project<'_>]) -> Result<Counts> {
    let mut counts = Counts::default();
    // A capture already recorded its tools. A replay checks the installed rustfmt before the first use.
    let mut verified = run.work().is_some();
    let rustfmt = references(run, inputs, None, |run, case, tree| {
        let Reference {
            project,
            style,
            source,
            twice,
            ..
        } = case;
        let (year, options) = (project.year, options(config, project.edition, style)?);
        let [start, _] = cpu();
        drop(comparison::format(&parse(source, project.edition), options));
        counts.native += cpu()[0] - start;
        let before = counts.kept;
        let outcome = counts
            .check(tree, options, twice, |native| {
                if !std::mem::replace(&mut verified, true) {
                    snapshot::installed(scratch, run.directory())?;
                }
                let name = scratch.join("native.rs");
                fs::write(&name, native)?;
                reference(scratch, None, year, style, &[&name])?;
                Ok(pinned::read_limited(&name, 8192)?)
            })
            .map_err(|e| format!("{} ({year}, {style}): {e}", project.path.display()))?;
        run.outcome(project, style, counts.kept - before, &outcome);
        if outcome != "exact" {
            if let Ok(native) = comparison::format(tree, options) {
                run.keep(project, &format!("{style}-native"), &native)?;
            }
            if counts.files - counts.exact <= 10 {
                eprintln!(
                    "{outcome}: {} ({year}, {style}, {} source bytes)",
                    project.path.display(),
                    source.len()
                );
            }
        }
        Ok(())
    })?;
    counts.rustfmt = rustfmt;
    Ok(counts)
}

impl Counts {
    /// Classify a difference by what the pinned rustfmt writes for the native output.
    fn check(
        &mut self,
        tree: &SyntaxTree<'_>,
        options: Options,
        expected: &[u8],
        reformat: impl FnOnce(&[u8]) -> Result<Vec<u8>>,
    ) -> Result<String> {
        self.files += 1;
        let native = match comparison::format(tree, options) {
            Ok(native) => native,
            Err(FormatError::Changed(_)) => {
                self.structure += 1;
                return Ok("structure".into());
            }
            Err(_) => {
                self.declined += 1;
                return Ok("declined".into());
            }
        };
        let check = comparison::judge(tree, options, &native, expected);
        if !check.stable {
            self.unstable += 1;
            return Ok("unstable".into());
        }
        self.kept += kept(tree, options, &native);
        let Some(offset) = check.difference else {
            self.exact += 1;
            return Ok("exact".into());
        };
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
        Ok(format!("{verdict}, different at byte {offset}"))
    }

    fn report(self) -> Result<()> {
        println!("{self:?}");
        if self.files != self.exact + self.accepted {
            return Err("formatter qualification failed".into());
        }
        Ok(())
    }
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
