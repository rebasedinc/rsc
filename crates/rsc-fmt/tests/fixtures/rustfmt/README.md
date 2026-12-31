# Pinned rustfmt examples

The inputs and original targets come from rustfmt 1.12.0-nightly at Rust commit `61893d56367670287cae0462cb6618d050a27b2f`.
The `source` and `expected` directories preserve upstream bytes. [Pinned upstream suite](https://github.com/rust-lang/rust/tree/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/tests)

Each line in `cases.tsv` names the Rust language edition, style edition, source, and expected file, separated by tabs.
Each case uses the default options for its requested style edition. Cases with an explicit style run in that style.
The language edition comes from the fixture configuration. The upstream default language edition is 2015.
An indirectly tested module also supplies an independent single-file input.
`options.txt` is the output of `rustfmt --unstable-features --help=config`. It checks the list of settings.

The `style-2021` and `style-2024` directories contain the pinned formatter's bytes when the requested profile differs from the upstream target.
The same pinned executable checked each reference and its second pass before import.
The test loads the fixtures as data. [Apache-2.0 license](LICENSE-APACHE) · [MIT license](LICENSE-MIT)

A parent module can define `vec!` with different arms for `($x:expr)` and `($x:expr,)`.
Both styles keep the last element without a comma in `configs/indent_style/block_array`, `expr-block` and `tuple`.
Issue 5735 keeps the braces of the original call.

Both profiles of issue 2973 use one target that preserves the original macro input.
The pinned formatter adds seven spaces inside one literal. Rust exposes those spaces through `stringify!`.
The target restores that literal and keeps every other reference byte. [Pinned target](expected/issue-2973.rs) · [Preserved target](preserved/issue-2973.rs)

Both profiles of issue 5738 use a native target. The pinned formatter leaves the bound without its layout and keeps the rows of two enums.
The target gives both enums the ordinary layout. [Pinned target](expected/crash-on-enum-generics/issue_5738.rs) · [Native target](preserved/crash-on-enum-generics/issue_5738.rs)

Both profiles of issue 6137 use a native target. The pinned formatter keeps the source of an enum when a type parameter is too long for a row.
The target has the layout of an enum with a shorter parameter. [Pinned target](expected/crash-on-enum-generics/issue_6137.rs) · [Native target](preserved/crash-on-enum-generics/issue_6137.rs)

The profile of issue 7055 uses a native target. The pinned formatter does not count the word `const` in front of a block, and keeps the source of the call.
The target is its own result in the style 2027, which counts the word. [Pinned target](expected/issue_7055_style_edition_2024.rs) · [Native target](preserved/issue_7055_style_edition_2024.rs)

Both profiles of `struct_field_doc_comment` use a native target. The pinned formatter writes two spaces behind the visibility of a tuple field with an attribute.
The target writes one. [Pinned target](expected/struct_field_doc_comment.rs) · [Native target](preserved/struct_field_doc_comment.rs)

## Comment preservation

Both default styles use the following targets. Each target starts with the original reference.
The [comment contract](../../../../../docs/content/rsc-fmt/differences.md#comment-preservation) specifies the difference. Compare every other byte with the reference.
Report these twelve profiles separately from corrections with compiler evidence.

| Input | Reference behavior | Exact target |
| --- | --- | --- |
| [Issue 3532](source/issue-3532.rs) | A disabled arm moves beside the previous arm. | [Keep the disabled arm on its own line.](preserved/issue-3532.rs) |
| [Issue 3987](source/issue-3987/format_macro_bodies_true.rs) | A comment behind an operator keeps the rows of the expression. | [Write the comment behind its operand, and the operator in front of the next one.](preserved/issue-3987/format_macro_bodies_true.rs) |
| [Issue 4037](source/issue_4037.rs) | Two separate comment lines move beside the last arm. | [Keep one blank line before the group.](preserved/issue_4037.rs) |
| [Issue 4603](source/issue-4603.rs) | A comment between two operands keeps the source of four macro bodies. | [Lay out each expression.](preserved/issue-4603.rs) |
| [Issue 6985](source/issue-6985.rs) | Two macro definitions lose comments. | [Keep each comment between `macro_rules` and `!`.](preserved/issue-6985.rs) |
| [Typed `try` block](source/try_blocks_heterogeneous.rs) | A comment between `try` and `bikeshed` keeps the source of its block. | [Write the comment in front of the block.](preserved/try_blocks_heterogeneous.rs) |

## Compiler evidence for preserved targets

Compare all 859 profiles byte for byte. The original targets stay in `expected`, `style-2021` and `style-2024`.
A corrected target changes only the construct for which a compiler example demonstrates a different result.
The [list of differences](../../../../../docs/content/rsc-fmt/differences.md#when-rustfmt-changes-program-behavior) describes the reproductions.

| Input | Observable difference | Exact target |
| --- | --- | --- |
| [Issue 1468](source/issue-1468.rs) | A comma inside a tuple selects another macro arm. | [Lay out both calls. Omit the two added commas.](preserved/issue-1468.rs) |
| [Constant blocks](source/const-block-items.rs) | An attribute on the last block sees private visibility after rustfmt removes `pub`. | [Keep `pub` and match all other bytes.](preserved/const-block-items.rs) |
| [Module order](source/configs/reorder_modules/true.rs) and [numbered modules](source/reorder_modules/enabled_style_edition_2024.rs) | Sorting declarations changes which definition of a macro reaches each sibling. The compiler reports `[2, 1]` instead of `[1, 2]`. | Use each source. Only the order differs. |
| [Issue 2256](source/issue-2256.rs) | Removing four empty imports breaks a crate that expects the `unused_imports` lint. | [Restore the four imports.](preserved/issue-2256.rs) |
| [Issue 5027](source/issue_5027.rs) | An attribute on the implementation sees a private associated type after formatting. | [Restore only `pub` and the following space.](preserved/issue_5027.rs) |
| [Issue 6558](source/issue_6558.rs) | Removing `use self;` removes one compiler error. In isolation, the file then compiles. | Use the source. Only that line differs from the [reference](expected/issue_6558.rs). |
| [Conditional branches](source/cfg_select/cfg_select_edge_cases.rs) | A local macro reads different braces and commas. | Keep the braces and commas of each branch in [2021](preserved/style-2021/cfg_select/cfg_select_edge_cases.rs) and [2024](preserved/style-2024/cfg_select/cfg_select_edge_cases.rs). An attribute of an inner block has its own row. |
| [Branch braces](source/cfg_select/control_brace_style_always_same_line.rs) | A local macro reads different braces and commas, as in `_ => { x }`. | [Keep the braces and commas.](preserved/cfg_select/control_brace_style_always_same_line.rs) |
| [Issue 7045](source/cfg_select/issue_7045.rs) | A local macro reads two more commas. | [Omit the two commas behind the last branches.](preserved/cfg_select/issue_7045.rs) |
| [Issue 7136](source/issue_7136.rs) | The `<` in `Foo< >` becomes joint with `>`. | [Keep the gap.](preserved/issue_7136.rs) |
| [Empty where clauses](source/where-clause/empty-where-ret-ty-style-edition-2024.rs) | Removing `where` selects another macro arm. | [Keep `where` in the call.](preserved/where-clause/empty-where-ret-ty-style-edition-2024.rs) |
| [Duplicate imports](source/imports/imports_granularity_default-with-dups.rs) | Removing `::self` imports a function that can shadow another function. | [Keep the suffix on the second import.](preserved/imports_granularity_default-with-dups.rs) |
| [Issue 5730](source/issue_5730.rs) | Removing the empty statement breaks a caller that expects the `redundant_semicolons` lint. | Use the source. Only the semicolon inside the expansion differs. |
