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

Both profiles of the block array example use a native target. It splits the array as the pinned formatter does.
The pinned formatter also adds a trailing comma. A caller-defined `vec!` macro can select a different rule when it sees that comma. [Source](source/configs/indent_style/block_array.rs) · [Pinned target](expected/configs/indent_style/block_array.rs) · [Native target](preserved/configs/indent_style/block_array.rs)

## Comment preservation

Both default styles use the following targets. Each target starts with the original reference.
The [comment contract](../../../../../docs/content/formatter.md#comment-preservation) specifies the difference. Compare every other byte with the reference.
Report these six profiles separately from corrections with compiler evidence.

| Input | Reference behavior | Exact target |
| --- | --- | --- |
| [Issue 3532](source/issue-3532.rs) | A disabled arm moves beside the previous arm. | [Keep the disabled arm on its own line.](preserved/issue-3532.rs) |
| [Issue 4037](source/issue_4037.rs) | Two separate comment lines move beside the last arm. | [Keep one blank line before the group.](preserved/issue_4037.rs) |
| [Issue 6985](source/issue-6985.rs) | Two macro definitions lose comments. | [Keep each comment between `macro_rules` and `!`.](preserved/issue-6985.rs) |

## Compiler evidence for preserved targets

Compare all 859 profiles byte for byte. The original targets stay in `expected`, `style-2021` and `style-2024`.
A corrected target changes only the construct for which a compiler example demonstrates a different result.
The [compiler test](../../attribute_macros.rs) formats [these inputs](../attribute-input/source.rs) in both styles.
The [formatter guide](../../../../../docs/content/formatter.md#when-rustfmt-changes-program-behavior) describes the reproductions.

| Input | Observable difference | Exact target |
| --- | --- | --- |
| [Issue 1468](source/issue-1468.rs) | A comma inside a tuple selects another macro arm. | [Indent the opaque invocation one level inside its function. Keep the relative positions of its rows.](preserved/issue-1468.rs) |
| [Constant blocks](source/const-block-items.rs) | An attribute on the last block sees private visibility after rustfmt removes `pub`. | [Keep `pub` and match all other bytes.](preserved/const-block-items.rs) |
| [Module order](source/configs/reorder_modules/true.rs) and [numbered modules](source/reorder_modules/enabled_style_edition_2024.rs) | Sorting declarations changes which definition of a macro reaches each sibling. The compiler reports `[2, 1]` instead of `[1, 2]`. | Use each source. Only the order differs. |
| [Issue 2164](source/issue-2164.rs) | A local `Debug` derive counts 114 commas instead of 79 in the binding. | [Keep the original commas and punctuation spacing in the wrapped types.](preserved/issue-2164.rs) |
| [Issue 2256](source/issue-2256.rs) | Removing four empty imports breaks a crate that expects the `unused_imports` lint. | [Restore the four imports and keep the reference comments.](preserved/issue-2256.rs) |
| [Issue 5027](source/issue_5027.rs) | An attribute on the implementation sees a private associated type after formatting. | [Restore only `pub` and the following space.](preserved/issue_5027.rs) |
| [Issue 6558](source/issue_6558.rs) | Removing `use self;` removes one compiler error. In isolation, the file then compiles. | Use the source. Only that line differs from the [reference](expected/issue_6558.rs). |
| [Conditional branches](source/cfg_select/cfg_select_edge_cases.rs) | A local macro reads different braces, commas and gaps in 20 calls per style. | Keep each branch input in [2021](preserved/style-2021/cfg_select/cfg_select_edge_cases.rs) and [2024](preserved/style-2024/cfg_select/cfg_select_edge_cases.rs). |
| [Branch braces](source/cfg_select/control_brace_style_always_same_line.rs) | Formatting changes the string for five calls, including `_ => { x }`. | [Keep the braces, commas and visible gaps.](preserved/cfg_select/control_brace_style_always_same_line.rs) |
| [Issue 7045](source/cfg_select/issue_7045.rs) | The macro sees a new import order, different gaps and extra commas. | [Keep both platform branches in source order.](preserved/cfg_select/issue_7045.rs) |
| [Block expression](source/expr-block.rs) | A local `vec!` receives one more comma. | [Omit only the added comma.](preserved/expr-block.rs) |
| [Tuple](source/tuple.rs) | The last argument inside `vec!` gains a comma. | Keep the original separators in [2021](preserved/style-2021/tuple.rs) and [2024](preserved/style-2024/tuple.rs). |
| [Issue 3987](source/issue-3987/format_macro_bodies_true.rs) | An attribute counts zero field commas in the second definition. | [Restore the field comma.](preserved/issue-3987/format_macro_bodies_true.rs) |
| [Issue 7056](source/issue-7056.rs) | An attribute sees a new separator in `old_macro`. | [Omit only that separator.](preserved/issue-7056.rs) |
| [Issue 7136](source/issue_7136.rs) | Seven rules gain a separator. The `<` in `Foo< >` becomes joint with `>`. | [Keep the seven endings and the gap.](preserved/issue_7136.rs) |
| [Generic constant](source/gca.rs) | A caller-defined macro measures 13 bytes in each path instead of 15. | [Keep one space on each side of both path separators.](preserved/gca.rs) |
| [Field projection](source/raw_handle.rs) | A caller-defined macro reads `"(*s).a"` instead of `"(* s).a"`. | [Keep the gap after the star.](preserved/raw_handle.rs) |
| [Issue 7088](source/cfg_select/issue_7088_unstable.rs) | A local `cfg_select!` forwards its input to `stringify!`. Three new spaces change two strings. | [Keep the three pairs of tokens adjacent.](preserved/cfg_select/issue_7088_unstable.rs) |
| [Issue 2445](source/issue-2445.rs) | A macro forwards a record to `stringify!`. A space before `{` changes the returned string. | [Keep the adjacent brace in `Test{`. Format all field comments.](preserved/issue-2445.rs) |
| [Issue 2479](source/issue-2479.rs) | A custom `Debug` derive records the spelling of the last variant. | [Keep `TOGGLE` without a trailing comma.](preserved/issue-2479.rs) |
| [Adjacent derives](source/configs/merge_derives/true.rs) | A custom `Eq` derive loses the later `Debug` attribute on four enums. | [Keep the separate derives on each enum.](preserved/configs/merge_derives/true.rs) |
| [Empty where clauses](source/where-clause/empty-where-ret-ty-style-edition-2024.rs) | Removing `where` selects another macro arm. An attribute also sees one fewer keyword in the macro definition. | [Keep both keywords in the macro tokens.](preserved/where-clause/empty-where-ret-ty-style-edition-2024.rs) |
| [Duplicate imports](source/imports/imports_granularity_default-with-dups.rs) | Removing `::self` imports a function that can shadow another function. | [Keep the suffix on the second import.](preserved/imports_granularity_default-with-dups.rs) |
| [Issue 5270](source/issue-5270/merge_derives_true.rs) | A custom derive can inspect a later `#[derive(Clone)]`. Merging them hides that attribute. | Use the source. Only the two merges differ. |
| [Issue 5730](source/issue_5730.rs) | Removing the empty statement breaks a caller that expects the `redundant_semicolons` lint. | Use the source. Only the semicolon inside the expansion differs. |
| [Issue 5735](source/issue_5735.rs) | A method attribute sees brackets instead of braces around the input to `vec!`. | [Keep the braces and use the normal space before a braced invocation.](preserved/issue_5735.rs) |
| [Macro rule separator](source/macro_not_expr.rs) | An attribute on the definition reports a new semicolon after the last arm. | Use the source. Only that semicolon differs. |
| [Block documentation](source/6639-non-idempotent-block-doc-comments) | A macro receives the spaces before `*/` as part of the documentation string. | Use the source for `inner-block-doc-comment`, `naive-outer-block-comment`, `outer-block-doc-comment` and `rustc-sample-2`. |
| [Markdown](source/markdown-comment.rs) | Trimming a single space changes the text of two documentation attributes. | [Trim ordinary comments only.](preserved/markdown-comment.rs) |
