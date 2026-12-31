# Contributing

Use `cargo xtask` from the checkout. The Rust channel comes from `rust-toolchain.toml`.
On the development Mac, `~/machine` owns tool installation.

## Local checks

1. Run `cargo xtask fix` to format the sources with `rsc-fmt` and apply Clippy fixes.
   For a focused change, use `cargo xtask fix -p rsc-lint -p xtask`. The options limit only Clippy.
   Use `cargo xtask fmt` to format without Clippy. Both read `rustfmt.toml`, and pinned rustfmt accepts the result.
2. Test the affected packages. Use `cargo xtask test -p rsc-syntax` for conformance and fuzz corpus replay.
   For macro expansion, run `cargo xtask test -p rsc-resolve -p rsc-lint --test expansion`.
   Use `cargo xtask test -p rsc-resolve --test project` for dependency aliases, visibility and host inputs.
3. Run `cargo xtask gate` once when the change is complete.

The gate checks formatting, Clippy, tests and documentation.
It checks advisories, licenses, bans and sources for the [workspace](deny.toml), [compiler tools](tools/deny.toml) and [fuzz targets](fuzz/deny.toml).
It fetches locked fuzz dependencies before the offline checks.
It also compares the committed inputs and all Unicode scalar values with the pinned compiler.
Use `cargo xtask gate --check` for a read-only check of the source.
Each command that the driver starts has a ten-minute deadline. This includes Git and compiler queries and the time to read their output.
The formatter rejects a Git file list of 16 MiB or more. A compiler directory query must return fewer than 8,192 bytes.
At the deadline, the driver stops the Unix process group or the Windows job. It allows five seconds to verify cleanup.
The step fails if a process remains or a reader cannot finish in time.

The gate requires the pinned `rustc-dev` component, cargo-deny 0.22.3, and a cached RustSec advisory database.
The Mac runs the local gate. CI runs Linux x86_64, Linux AArch64, and Windows x86_64 MSVC after push.
The [CI workflow](.github/workflows/ci.yml) installs the required components on each runner.
Before setup, CI rejects tracked agent instructions, private design and task files, qualification records and `justfile`.

## Compiler comparison

1. Prepare directories of Rust files at the revisions listed for qualification.
2. Run `cargo xtask compare DIRECTORY...` on those directories. An explicit file argument accepts any filename.
3. Reduce each difference to a source example. Record the consumer and the expected behavior before changing the comparison.

The tool reads source bytes. It compares all four editions and prints the first difference in each failing file and edition.
It also compares the placeholders of each string with the compiler's format string parser.
It returns failure for an empty corpus or any disagreement. The [lexer guide](docs/content/lexer.md) describes source ranges and edition behavior.

Compare crate-root parsing with `cargo xtask compare-parse EDITION DIRECTORY`.
Use `--all-editions` in place of the edition to check each input in all four editions.
Use `--manifest FILE` in place of the edition and paths to select an edition per file.
Each UTF-8 line contains an edition, a tab, and a path.

The command fails if the tree loses source coverage or the parsers disagree on acceptance.
It compares the [blocking error](docs/content/parser.md#work-with-incomplete-input) with the compiler's first error range.
Put `--check-spans` immediately after `compare-parse` to print each range difference and fail the command on a difference.
The gate runs `cargo xtask compare-parse --check-spans --all-editions fuzz/corpus/parser`.

Compare types with `cargo xtask compare-types DIRECTORY...`. Each directory holds a Cargo workspace. The gate compares this one.
The command checks each workspace in a clean build directory. You can supply two checkouts of the same package.
The table counts exact, partial, missing and wrong answers for each crate. The totals include all workspaces.
The rows cover expression types, name types, methods of calls and public items.
A wrong type or method gives a warning at its expression. One wrong answer fails the command.
Add the reduced case to the [type tests](crates/rsc-analysis/tests/inferred.rs) with the type that rustc prints.

After a change of the pin, run `cargo xtask std-types` and `cargo xtask std-stability`. They write the facts of the standard library for [`rsc-analysis`](docs/content/clippy.md#types-of-the-crate).

## Formatter comparison

1. List one file per line in `input.tsv`. Separate the Rust edition and path with a tab.
2. Run `cargo xtask compare-fmt --manifest input.tsv --capture saved`. Use a new directory name.
   Add a file with one `KEY = VALUE` on each row to compare with those settings.
3. Check the [outcomes](docs/content/formatter.md#qualification) for both styles. The command keeps a complete capture even when a layout fails.
4. Run `cargo xtask compare-fmt --manifest saved/projects.tsv --replay` after a change.

The capture includes the source, both rustfmt passes, tool versions and checksums.
Replay uses the saved references. It calls pinned rustfmt to classify a different native layout.

To review an installed toolchain, run `cargo xtask compare-fmt --manifest input.tsv --review CHANNEL DIR`.
Compare two reviews offline with `cargo xtask compare-fmt --manifest old/projects.tsv --against new/projects.tsv`. Only the owner changes the pin.

### Fix a layout difference

1. Reduce the input. Record both rustfmt passes in both styles.
2. Add a [contract test](crates/rsc-fmt/tests/contracts.rs) with an independent target. Check both sides of the width limit.
3. Fix the layout rule. Test the single-line and wrapped inputs with `cargo xtask test -p rsc-fmt`.
4. Run the [check of each push](#check-of-each-push) on the crates that show the layout, such as `python3 -B .github/formatter.py local semver,itoa`.

Use `--test conformance` for the [pinned fixtures](crates/rsc-fmt/tests/fixtures/rustfmt/README.md) or `--test contracts` for regressions and corpus replay.

### Check of each push

A push that changes the formatter or the parser compares 1,000 published crates with rustfmt ([workflow](.github/workflows/formatter.yml)).
`.github/formatter.tsv` holds the version, the settings and the accepted counts of each crate.
The check fails for a changed count, for a file without a safe layout, and above 40% of the CPU time of rustfmt.

1. Run `python3 -B .github/formatter.py local` on Linux. It writes the report to `target/formatter`.
2. Read each worse row first. It names the files. For one crate, run `python3 -B .github/formatter.py local NAME`.
3. Correct the formatter, or give the reason in the commit message.
4. Run `python3 -B .github/formatter.py accept`, and commit the table with the change. For a report from GitHub, add its directory.

## Native lint expectations

The gate checks both native namespaces under `-Dwarnings` with the pinned compiler and Clippy.
A control also checks that the native marker preserves Clippy findings and the fixture's `clippy.toml` policy.

1. Use the installed 1.78.0, stable, `nightly-2026-04-01`, and pinned toolchains with their matching Clippy components.
2. Run `cargo xtask compare-lint` to check all four pairs. A missing compiler or driver fails the command.

The command installs nothing. All four compilers accept the Rust 2021 marker fixture.
Use the [pinned fixtures](xtask/src/compare.rs) and independent expected results. Keep the reference until a reviewed pin change.

| Comparison | What to verify |
| --- | --- |
| [Cargo project](crates/rsc-lint/tests/fixtures/packages.rs) | Compare three feature findings. Check four more driver findings for metadata, lint priorities and dependencies. |
| [Probe crates](crates/rsc-lint/tests/fixtures/probes) | Check whole crates. A native finding that the driver does not give fails the test. Keep a warning when its edit would remove a comment. |

The [fixtures](docs/content/clippy.md#compare-the-fixtures) use compiler metadata. They run no example program.
The automatic check reports unavailable targets separately. Native tests still run on each host.
The full `--pinned` comparison needs Unix and the `x86_64-unknown-linux-gnu` standard library for assembly.
An explicit selection fails on missing driver inputs.

### Add a probe

A probe is a small library crate `NAME.rs`. Its record `NAME.EDITION.txt` holds the findings of the driver and of the native check.

1. Add functions to the probe of the topic. For a new probe, add `#![warn(clippy::RULE)]` and an empty record.
   Use no `cfg` that differs between hosts, such as `windows`. One record serves each host. `target_os = "none"` is false on all of them.
2. Run `cargo xtask compare-lint --record`. It writes both sides of each record.
3. Review the changed lines. A space marks a finding of both sides. `-` marks the driver only, and `+` marks a different native edit.

A probe with its own `clippy.toml` goes into a directory of its own.
`cargo xtask compare-lint clippy::RULE` checks the probes that select the rule. `--pinned` checks all of them.

### Recheck selected rules

1. Pass canonical names to `cargo xtask compare-lint`. Use `--pinned` alone to check every fixture.
2. Save standard output with the qualification evidence. Use the exit status to detect failure.
3. Compare the same project with the private Subrosa command and a separate `sr check` when host policy changes.

```sh
cargo xtask compare-lint clippy::negative_feature_names clippy::redundant_feature_names
cargo xtask compare-lint --pinned
cargo xtask compare-lint --feature-corpus "$capture"
```

Each command runs the selected native tests together. The driver checks each affected fixture once with all competing rules.
The first command keeps both feature rules active. An unknown rule or missing test fails the command.

The command writes its Markdown report after all checks pass. It pairs findings by rule, byte range and occurrence.
A changed range leaves an unmatched finding on each side. Review messages, labels, advice and edits separately.
The summary counts each rule once.
The [Cargo project](crates/rsc-lint/tests/fixtures/packages.rs) resolves two local versions of one dependency offline.
Only the driver receives the manifest and dependency graph. The native check receives feature names.
The report lists the four additional findings as expected differences.
Keep native test names with each fixture. Add a control for shared policy or input. Clippy still decides project results.

The third command adds [feature replay](crates/rsc-lint/examples/feature_corpus.rs). Set `capture` to the trusted project policy directory from 2026-12-12.
It needs `packages.tsv`, `want.tsv` and the original local sources. The replay reads 1,000 roots and checks both rules separately and together under two policies.
It compares ordered names, levels and messages. It also checks the original roots and lists packages with unresolved policy.

For [target replay](crates/rsc-lint/examples/feature_corpus/targets.rs), append `--targets DIRECTORY` to the third command.
Supply `selected.tsv`, `settings.tsv`, `expected.tsv`, `roots/` and `sites/` from the same target capture.
An incomplete capture fails. Full builds and host decisions need separate evidence.

## Check the Clippy catalog

1. Run `cargo xtask lint-catalog --compare stable nightly-2026-12-05` with two installed toolchains.
   Substitute the previous and candidate toolchains for other comparisons. The command installs nothing and changes no files in the catalog.
   It prints both driver versions, changed names, defaults, groups and descriptions.
   Equal tables return success. Differences return failure with a summary. A failed driver or invalid table stops the comparison.
2. Append both paths to `clippy_lints/src/declared_lints.rs` in driver order to check the registration modules.
   Use the sources from the exact Rust revisions. Each file must fit in one MiB and match its driver by name.
   A duplicate, missing or unknown name stops the comparison. Review each module move even when driver help stays unchanged.
   Check the options, implementations and examples even when the tables agree.
   For the pinned candidate, the command also verifies known renames and removals.
   For another candidate, inspect its history separately. Two similar descriptions cannot prove a rename.
3. On an approved pin change, review `src/tools/clippy/clippy_lints/src/deprecated_lints.rs` from the exact Rust source revision.
   Update the names, source reference and reviewed channel in [history.rs](xtask/src/catalog/history.rs).
   Keep moves to rustc separate from the aliases of active Clippy rules.
4. Run `cargo xtask lint-catalog --write` after the review. Inspect [the generated changes](crates/rsc-lint/src/catalog/pinned.rs).
5. Run `cargo xtask lint-catalog` to check the pinned catalog. The gate runs this check.
   The fixture count measures which rules you can select. Use the comparison report to check native agreement.
   A new alias can escape driver help. The source review remains necessary.

## Fuzz targets

1. Select `lexer`, `parser`, `reparse`, `formatter`, `lint_rules`, `lint_config`, `lint_catalog`, `lint`, or `record` for TARGET.
2. Run `cargo xtask fuzz TARGET --build` to build the target with libFuzzer, AddressSanitizer, debug assertions and overflow checks.
3. For an approved campaign, run `cargo xtask fuzz TARGET --runs COUNT --seed SEED` with positive integers.
4. Reproduce the failure from `fuzz/artifacts/TARGET/`. Copy the input into `fuzz/corpus/TARGET/` after the fix.

A campaign reads the committed corpus and writes discoveries to a temporary corpus.
The first limit ends the campaign. The limits are the requested execution count and eight minutes.
`fuzz/Cargo.lock` pins libfuzzer-sys 0.4.13 and its build dependencies. The production workspace has its own lockfile.

## Unicode tables

1. Put both Unicode 18.0.0 files in one directory. Keep their original filenames. [DerivedCoreProperties.txt](https://www.unicode.org/Public/18.0.0/ucd/DerivedCoreProperties.txt) and [emoji-data.txt](https://www.unicode.org/Public/18.0.0/ucd/emoji/emoji-data.txt)
2. Verify their SHA-256 digests against the table below.
3. Run `cargo xtask unicode DIRECTORY` to regenerate the table. The gate checks identifier membership and emoji recovery against the compiler.

| File | SHA-256 |
| --- | --- |
| `DerivedCoreProperties.txt` | `09c928886a178fcafd93c29e4bd59073a058e5a100b716d425cb563ab50f68c9` |
| `emoji-data.txt` | `80d00f8e616a0ef27fd6b8de3b758c06383b5d917e2977709578e68baf733bf1` |

The generated table carries the [Unicode data license](unicode/LICENSE.txt).
