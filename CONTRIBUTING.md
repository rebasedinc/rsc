# Contributing

Use `cargo xtask` from the checkout. The Rust channel comes from `rust-toolchain.toml`.
On the development Mac, `~/machine` owns tool installation.

## Local checks

1. Run `cargo xtask fix` to format the sources and apply Clippy fixes.
   For a focused change, use `cargo xtask fix -p rsc-lint -p xtask`.
   Use only `-p NAME` or `--package NAME` pairs to limit both tools. Other options retain workspace formatting.
2. Run `cargo xtask test -p rsc-syntax` for the conformance examples, macro test, and fuzz corpus replay.
3. Run `cargo xtask gate` once when the change is complete.

The gate checks formatting, Clippy, tests and documentation.
It checks advisories, licenses, bans and sources for the [workspace](deny.toml), [lexer oracle](tools/lexer-oracle/deny.toml) and [fuzz targets](fuzz/deny.toml).
It fetches locked fuzz dependencies before the offline checks.
It also compares the committed inputs and all Unicode scalar values with the pinned compiler.
Use `cargo xtask gate --check` for a read-only check of the source.
Each Cargo step has a ten-minute deadline.

The gate requires the pinned `rustc-dev` component, cargo-deny 0.22.3, and a cached RustSec advisory database.
The Mac runs the local gate. CI runs Linux x86_64, Linux AArch64, and Windows x86_64 MSVC after push.
The [CI workflow](.github/workflows/ci.yml) installs the required components on each runner.
Before setup, CI rejects tracked agent instructions, private design and task files, qualification records and `justfile`.

## Compiler comparison

1. Prepare directories of Rust files at the revisions listed for qualification.
2. Run `cargo xtask compare DIRECTORY...` on those directories. An explicit file argument accepts any filename.
3. Reduce each difference to a source example. Record the consumer and the expected behavior before changing the comparison.

The tool reads source bytes. It compares all four editions and prints the first difference in each failing file and edition.
It returns failure for an empty corpus or any disagreement. The [lexer guide](docs/content/lexer.md) describes source ranges and edition behavior.

Compare crate-root parsing with `cargo xtask compare-parse EDITION DIRECTORY`.
To select an edition per file, pass `--manifest FILE` after `compare-parse`. Each UTF-8 line contains an edition, a tab, and a path.
The comparator verifies source coverage, acceptance, and the first error range. An acceptance difference fails the command.
The local gate compares the committed parser seeds in all four editions.

## Native lint expectations

The gate checks both native namespaces under `-Dwarnings` with the pinned compiler and Clippy.
A control also checks that the native marker preserves Clippy findings and the fixture's `clippy.toml` policy.

1. Use the installed 1.78.0, stable, `nightly-2026-04-01`, and pinned toolchains with their matching Clippy components.
2. Run `cargo xtask compare-lint` to check all four pairs. A missing compiler or driver fails the command.

The command installs nothing. All four compilers support the edition 2021 marker fixture.
The pinned driver checks [six Cargo rules](crates/rsc-lint/tests/fixtures/packages.rs) in one offline project.
The project uses two local versions of one package and a local patch. It needs no registry cache.
The [native tests](crates/rsc-lint/tests/clippy/cargo.rs) check the same eleven findings and each rule in isolation.
Keep the ranges of both manifest labels separate from the primary key and the suggested value.

The pinned driver checks [17 attribute rules](crates/rsc-lint/tests/fixtures/stock/attributes.rs) in one test compilation.
The [expected results](crates/rsc-lint/tests/fixtures/attributes.rs) include related spans, labels and placeholders.
Keep the warning when a conditional attribute rewrite would delete a comment. Check the neighboring automatic edit separately.

The pinned driver checks [58 source rules](crates/rsc-lint/tests/fixtures/stock/spelling.rs) in one edition 2024 library invocation.
The attribute pass checks `cfg_not_test` and supplies the source policy for the other rules.
The native tests use Rust 2021 and 2024. They check each rule alone and in the group under the same policy.
Both implementations use independent expectations for [spelling](crates/rsc-lint/tests/fixtures/spelling.rs) and [structure](crates/rsc-lint/tests/fixtures/structure.rs).
The comparison includes each formatting note, module path and visibility alternative.
Check both primary ranges of a split bound. Verify the removal and insertion together for each signature change.
Module suggestions keep the source directory spelling and use the host separator for each new path component.
The same invocation checks a forwarded item and a generated module. Check both expansion spans on each generated suggestion.
The [item tests](crates/rsc-lint/tests/clippy/expansion.rs) also check repeated input, directive offsets and incomplete evidence.
Preserve the warning on a redundant import if deletion can break a qualified path. Check the independent deletion in the same file.
Verify [edit safety](docs/content/clippy.md#compare-a-group-of-source-rules) separately. Check each part of a replacement at its own range.
Keep the reference results until a reviewed pin change.

One [fixture](crates/rsc-lint/tests/fixtures/stock/methods.rs) combines 14 method rules and eight operand and binding rules.
The [expected results](crates/rsc-lint/tests/fixtures/methods.rs) keep both findings on each `skip(0).next()` and both iterator binding notes.
The native tests use both editions. Identical local calls must stay silent.
The [operand checks](docs/content/clippy.md#semantic-inputs) use known facts for one function. They cannot establish project coverage.
Check [iterator origins](docs/content/clippy.md#string-and-iterator-calls) before comparing the outer and inner calls.
[The shared analysis](crates/rsc-analysis/src/lib.rs) resolves the original and replacement names in the same scope.
Run `cargo xtask test -p rsc-analysis` for alias changes, reference order, shadowing and stale revisions.
Keep expected decisions independent of the resolver. Record the selected compiler definitions and adjustments before adding a comparison.

Five [fixtures](crates/rsc-lint/tests/fixtures/batches.rs) cover 125 more rules with one pinned invocation per group.
The [native tests](crates/rsc-lint/tests/clippy/batches.rs) supply verified facts for casts, transmutes, container types, calls and macros.
Check the [limits on these comparisons](docs/content/clippy.md#compare-resolved-expressions-and-types) before extending them.
Check `ref_as_ptr` without `borrow_as_ptr`. Check each byte order alone and all three together.
These selections can change the diagnostics and suggestions for the same input.

The [configured groups](docs/content/clippy.md#compare-configured-source-groups) add 258 comparisons.
The pinned compiler supplies crate metadata for these inputs. No comparison runs an example program.
The automatic host check reports unavailable targets separately. The native tests still run on each host.
The complete `--pinned` comparison requires Unix and the `x86_64-unknown-linux-gnu` standard library for assembly.
An explicit selection fails if a required driver input is missing.

### Recheck selected rules

1. Pass canonical names to `cargo xtask compare-lint`. Use `--pinned` alone to check every fixture.
2. Save standard output with the qualification evidence. Use the exit status to detect failure.
3. Compare the same project with the private Subrosa command and a separate `sr check` when host policy changes.

```sh
cargo xtask compare-lint clippy::negative_feature_names clippy::redundant_feature_names
cargo xtask compare-lint --pinned
cargo xtask compare-lint --feature-corpus "$capture"
```

Each command runs the selected native tests together. The pinned driver runs once per affected [fixture](xtask/src/compare.rs).
The first command keeps all six Cargo rules active. The second includes all competing rules across fixtures.
An unknown name or missing test fails the command. The command writes its Markdown report only after all checks pass.
The report compares each occurrence by byte range. It lists each missing finding, extra finding and change to a shared finding.
A change to advice cannot hide a change to an edit. A different range leaves one unmatched finding on each side.
It also reports the first reversed pair of shared findings from different rules.
The comparison pairs repeated findings by rule, byte range and occurrence. Missing findings cannot change the order of a pair.
Equal counts can hide a different message, label, suggestion or edit.
The summary counts each rule once. A fixture match leaves Clippy in charge.
Keep the native test names beside each fixture. Add a control when a rule shares policy or input with another rule.

The third command adds the [feature replay](crates/rsc-lint/examples/feature_corpus.rs) to the Cargo checks.
Set `capture` to the trusted TC2 project policy directory from 2026-12-12.
It must contain `packages.tsv` and `want.tsv`. The original local source paths must still exist.
The replay reads each of 1,000 roots once. It checks both rules together and separately under two policies.
It compares ordered rule names, levels and messages with the saved Clippy results.
The capture projects unconditional directives into isolated roots.
The replay also checks the original root with `RulePolicy::unconditional_crate_level`. It lists package IDs with unresolved policy.
Full builds, target conditions and host decisions need separate evidence.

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
   A new alias can escape driver help. The source review remains necessary.

## Fuzz targets

1. Select `lexer`, `parser`, `reparse`, `formatter`, `lint_rules`, `lint_config`, `lint_catalog`, or `lint` for TARGET.
2. Run `cargo xtask fuzz TARGET --build` to build the target with libFuzzer and AddressSanitizer.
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
