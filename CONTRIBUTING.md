# Contributing

Use `cargo xtask` from the checkout. The Rust channel comes from `rust-toolchain.toml`.
On the development Mac, `~/machine` owns tool installation.

## Local checks

1. Run `cargo xtask fix` to format the sources and apply Clippy fixes.
2. Run `cargo xtask test -p rsc-syntax` for the conformance examples, macro test, and fuzz corpus replay.
3. Run `cargo xtask gate` once when the change is complete.

The gate checks formatting, Clippy, tests, documentation, and the locked workspace dependencies.
It also compares the committed inputs and all Unicode scalar values with the pinned compiler.
Use `cargo xtask gate --check` for a read-only check of the source.
Each Cargo step has a ten-minute deadline.

The gate requires the pinned `rustc-dev` component, cargo-deny 0.22.3, and a cached RustSec advisory database.
The Mac runs the local gate. CI runs Linux x86_64, Linux AArch64, and Windows x86_64 MSVC after push.
The [CI workflow](.github/workflows/ci.yml) installs the required components on each runner.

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

The command installs nothing. The fixture uses edition 2021, which all four compilers support.

## Check the Clippy catalog

1. Run `cargo xtask lint-catalog` to compare the catalog with `clippy-driver -W help` at the repository pin.
2. After an approved pin change, run `cargo xtask lint-catalog --write`. Review the generated diff in `crates/rsc-lint/src/catalog/pinned.rs`.
3. Check renamed and removed rules, aliases, options and examples against upstream sources. The help tables omit that history.
4. Check the provider for each changed rule. The gate rejects a stale catalog.

## Fuzz targets

1. Select `lexer`, `parser`, `reparse`, `lint_rules`, `lint_catalog`, or `lint` for TARGET.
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
