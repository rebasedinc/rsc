# Pinned rustfmt examples

The inputs and original targets come from rustfmt 1.12.0-nightly at Rust commit `61893d56367670287cae0462cb6618d050a27b2f`.
The `source` and `expected` directories preserve upstream bytes. [Pinned upstream suite](https://github.com/rust-lang/rust/tree/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/tests)

Each line in `cases.tsv` names the Rust language edition, style edition, source, and expected file, separated by tabs.
Each case uses the default options for its requested style edition. Cases with an explicit style run in that style.
The language edition comes from the fixture configuration. The upstream default language edition is 2015.
An indirectly tested module also supplies an independent single-file input.

The `style-2021` and `style-2024` directories contain the pinned formatter's bytes when the requested profile differs from the upstream target.
The same pinned executable checked each reference and its second pass before import.
The test loads the fixtures as data. [Apache-2.0 license](LICENSE-APACHE) · [MIT license](LICENSE-MIT)

Both profiles of issue 2973 use one target that preserves the original macro input.
The pinned formatter adds seven spaces inside one literal. Rust exposes those spaces through `stringify!`.
The target restores that literal and keeps every other reference byte. [Pinned target](expected/issue-2973.rs) · [Preserved target](preserved/issue-2973.rs)

Both profiles of the block array example use the source as the expected output.
The pinned formatter adds a trailing comma. A caller-defined `vec!` macro can select a different rule when it sees that comma. [Source](source/configs/indent_style/block_array.rs) · [Pinned target](expected/configs/indent_style/block_array.rs)
