# Settings of rsc-fmt

`sr fmt`, `sr lsp` and the library `rsc-fmt` read `rustfmt.toml` or `.rustfmt.toml`. An option works as in rustfmt 1.12.0, unless its note on this page says otherwise.

Without such a file, the formatter has the defaults of rustfmt. The page has [each option](../../../crates/rsc-fmt/tests/fixtures/rustfmt/options.txt) of rustfmt 1.12.0, the version of the pinned toolchain.
A Rust program reads the keys with [`Settings`](../formatter.md#settings).

## Stable options

Every value of a stable option works, except `max_width` below 10, `tab_spaces` outside 1 through 16 and `style_edition = "2027"`.

| Stable option | Note |
| --- | --- |
| `style_edition` | `"2015"` and `"2018"` select style 2021, as in rustfmt. |
| `edition` | It counts only for a file without a crate, because `cargo fmt` gives rustfmt the edition of the crate. |
| `fn_call_width`, `attr_fn_like_width`, `struct_lit_width`, `struct_variant_width`, `array_width`, `chain_width`, `single_line_if_else_max_width`, `single_line_let_else_max_width` | A number above `max_width` counts as `max_width`. |
| `use_small_heuristics` | It sets [these widths](#default-widths) together. |
| `short_array_element_width_threshold` | In an array of several rows, the elements share rows only if each one has at most this width. |
| `newline_style` | With `"Auto"`, the first line end between two tokens [sets the style](differences.md#line-ends). |
| `hard_tabs` | Spaces still align a text. As in rustfmt, some limits count a tab as one column, so a row can pass `max_width`. |
| `use_field_init_shorthand`, `match_block_trailing_comma`, `match_arm_leading_pipes`, `remove_nested_parens`, `hex_literal_case` | The input of an unknown macro keeps its tokens. |
| `fn_params_layout` | It wins over its old name `fn_args_layout`. |
| `force_explicit_abi` | `extern` becomes `extern "C"`. With `false`, `extern "C"` becomes `extern`. |
| `merge_derives` | With `false`, adjacent derives stay apart, and a derive list has the layout of another attribute. |
| `reorder_imports` | With `false`, each import keeps its place and its braces. As in rustfmt, its row can pass `max_width` by a few columns. |
| `reorder_modules` | The formatter [keeps the order](differences.md#a-child-module-can-export-a-macro-to-later-siblings) with both values. |
| `use_try_shorthand` | `try!(x)` and `r#try!(x)` stay. Rustfmt writes `x?`. For a source with such calls, run rustfmt with this key one time. |
| `disable_all_formatting` | The formatter returns the source. |
| `print_misformatted_file_names` | It changes no layout. |

## Nightly options

Only nightly rustfmt reads the options in this table. The formatter reads each of their values with a stable toolchain too.

| Nightly option | Note |
| --- | --- |
| `imports_granularity`, `merge_imports`, `group_imports` | See [the imports](#join-and-group-imports). |
| `wrap_comments`, `comment_width`, `normalize_comments`, `normalize_doc_attributes`, `format_code_in_doc_comments`, `doc_comment_code_block_width`, `doc_comment_code_block_small_heuristics` | See [comments and documentation](#comments-and-documentation). |
| `format_strings` | A string that does not fit gets new rows, and a `\` joins them. The string keeps its value. Rustfmt can end a row inside an escape such as `\n`, and it can lose spaces at the end. A text with line ends keeps its rows in the input of an unknown macro, because a macro such as `indoc!` reads them. |
| `reorder_impl_items` | Types and constants stand first, sorted by name. Then come macro calls and functions in their order. A comment behind an item moves with it. Rustfmt gives it to the next item. |
| `condense_wildcard_suffixes` | `(a, _, _)` becomes `(a, ..)`. A pattern with a second `..` or a comment between the marks stays. Rustfmt writes an error or loses the comment. |
| `match_arm_blocks`, `force_multiline_blocks` | The input of a macro keeps its braces. |
| `trailing_semicolon`, `binop_separator`, `overflow_delimited_expr` | |
| `brace_style`, `control_brace_style`, `combine_control_expr`, `empty_item_single_line`, `fn_single_line`, `struct_lit_single_line`, `inline_attribute_width`, `match_arm_indent`, `spaces_around_ranges`, `type_punctuation_density`, `format_macro_bodies` | |
| `imports_layout`, `imports_indent` | Behind a `//` comment, the `}` of an import has its own row. Rustfmt writes it into the comment ([issue 6379](https://github.com/rust-lang/rustfmt/issues/6379)). |
| `where_single_line` | A predicate behind a comment has its own row. Rustfmt writes it into the comment. |
| `trailing_comma` | With `"Never"`, a `//` comment behind the last item keeps its row. Rustfmt moves it to the row of the item ([issue 6347](https://github.com/rust-lang/rustfmt/issues/6347)). The input of an unknown macro keeps its commas. |
| `float_literal_trailing_zero` | The input of an unknown macro keeps its floats. |
| `space_before_colon`, `space_after_colon` | A path such as `::a` keeps the space in front of it. Rustfmt writes `a:::b`, which is no Rust ([issue 6470](https://github.com/rust-lang/rustfmt/issues/6470)). |
| `struct_field_align_threshold`, `enum_discrim_align_threshold` | Only the columns of a name count. Rustfmt counts the bytes of a variant, and in a record expression also the attribute of a field ([issue 7203](https://github.com/rust-lang/rustfmt/issues/7203)). As in rustfmt, a record with `..` or a field without a value has no alignment. |
| `blank_lines_upper_bound`, `blank_lines_lower_bound` | A number above 255 counts as 255. The lower bound adds no row between an item and its documentation or attributes, and `unsafe { a }` stays on one row. Rustfmt adds a row in both. |
| `format_generated_files`, `generated_marker_line_search_limit` | With `false`, a source with `@generated` in one of its first rows stays. Rustfmt still formats it when an editor sends it ([issue 6620](https://github.com/rust-lang/rustfmt/issues/6620)). |
| `format_macro_matchers` | A matcher keeps its source with both values. Rustfmt can write gaps such as `=>  {` and `$a:ident:: $b:ident`. |

### Options with few values

The formatter supports only these values of the other nightly options.

| Nightly option | Supported values |
| --- | --- |
| `indent_style` | `"Block"`, the default |
| `skip_macro_invocations` | An empty list, the default. To keep the input of `html!`, write `#[rustfmt::skip::macros(html)]` in the source. |
| `skip_children` | `false`, the default |
| `emit_mode`, `make_backup` | `"Files"` and `false`, the defaults |
| `color`, `show_parse_errors`, `hide_parse_errors`, `error_on_line_overflow`, `error_on_unformatted` | The default. Another value selects a report that the formatter does not have. |
| `version` | `"One"` selects style 2021 and `"Two"` style 2024. `style_edition` wins. With a stable toolchain, both give the warning `Nightly`, because rustfmt then takes the style from the edition. |
| `required_version` | A plain version from `"1.0.0"` through `"1.12.0"` |
| `unstable_features` | Each value. It has no effect. |
| `ignore` | `sr fmt` and `sr lsp` read each list, with the patterns of a `.gitignore`. In the library, an empty list. `format` reads one text without its path, so the caller must select the files. |

## Default widths

Default widths are 60 columns for calls, arrays and chains, 70 for attributes, 18 for records and 35 for variants.
A one-line `if` or `let`-`else` gets 50 columns. Above 100 columns, [rustfmt's scaling rule](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/config/options.rs#L329) increases these widths.
With `use_small_heuristics`, `"Max"` gives each row the full line. `"Off"` disables the width heuristics.

A tab character in the source counts as one indentation.

## Short field values

With `use_field_init_shorthand`, `S { a: a }` becomes `S { a }`.
In a macro definition, `$a: $a` keeps its value when `$a` can be an integer, as with `$a:tt`. Rustfmt writes `$a`, and `S { 0 }` is no Rust.

## Join and group imports

`imports_granularity` and `group_imports` work with a stable toolchain too, although only nightly rustfmt reads them.
Without these keys, no import joins another one, and a blank row ends each group.
In the braces of one import, the second one of two equal names goes away, unless it has a comment. Rustfmt keeps both.

| Key | Values |
| --- | --- |
| `imports_granularity` | `"Preserve"`, `"Crate"`, `"Module"`, `"Item"` or `"One"` |
| `group_imports` | `"Preserve"`, `"StdExternalCrate"` or `"One"` |
| `merge_imports` | The old name of `imports_granularity`, which wins. `true` means `"Crate"`. |

As in rustfmt, no import joins when `reorder_imports` is `false` and `group_imports` is not set.
Comments can change the result of nightly rustfmt in its next runs ([issue 6195](https://github.com/rust-lang/rustfmt/issues/6195)). The formatter gives the last result in one call.

Nightly rustfmt can lose an import or a comment. The formatter keeps them:

| Source | Nightly rustfmt | Formatter |
| --- | --- | --- |
| `#[cfg(unix)] use a::b;` and `#[cfg(windows)] use a::b;` | keeps one of them with `"Item"` ([issue 6806](https://github.com/rust-lang/rustfmt/issues/6806)) | keeps both |
| `use a::b as c;` and `use a::b as d;` | can delete `d` with `"One"` ([issue 6027](https://github.com/rust-lang/rustfmt/issues/6027)) | `use a::{b as c, b as d};` |
| `use a::{b, vec, vec::Vec};` | writes `vec::{self, Vec}` with `"One"`, which does not import the macro `vec!` ([issue 6717](https://github.com/rust-lang/rustfmt/issues/6717)) | keeps `vec, vec::Vec` |
| `use a;` and `use a::b;` | `use a::{self, b};` | The same since Rust 2018, because `a` is a crate. `a` and `a::b` stay apart in Rust 2015, and when the file defines a macro `a`. |
| An import with a comment inside it or on its row | copies or deletes the comment with `"Item"` ([issue 7319](https://github.com/rust-lang/rustfmt/issues/7319)) | keeps the import apart |

A path with more than 64 names joins no other import. Nothing joins in a group with more than 4 MiB of names.

## Comments and documentation

Without these keys, a comment keeps its words and its rows.

| Key | Effect |
| --- | --- |
| `wrap_comments` | A row that ends behind `comment_width` gets new rows. The next row of its paragraph joins the last one. A `//` comment behind an item of a list keeps its row. Rustfmt makes a block comment of it. |
| `comment_width` | The last column of a comment, 80 by default. In style 2021, a comment behind the last statement of a block also gets its own row when the statement ends behind this column. |
| `normalize_comments` | `/* a */` becomes `// a` where no code follows in its row. `//a` becomes `// a`. |
| `normalize_doc_attributes` | `#[doc = " a"]` becomes `/// a`. |
| `format_code_in_doc_comments` | A Rust example in rows of documentation gets the layout of code in a function. An example with a syntax error, or with a macro input that has no layout, keeps its rows. |
| `doc_comment_code_block_width` | The `max_width` of such an example, 100 by default |
| `doc_comment_code_block_small_heuristics` | Its `use_small_heuristics`. `"Inherit"` is the default. |

With `wrap_comments`, `normalize_comments` or `format_code_in_doc_comments`, the documentation of an item loses the empty rows at its end.

The documentation shows the same text before and after. Nightly rustfmt can change it, or a comment that a tool reads:

| Source | Nightly rustfmt | Formatter |
| --- | --- | --- |
| Two spaces at the end of a row that is too long | joins the next row and loses the line break | keeps the line break |
| A list item in front of its code block | writes the code into the text of the item | keeps the code |
| Code behind four spaces | gives a long row two rows | keeps the row |
| `a + b` at the end of a row | can start a row with `+ b`, which is a list | starts the row with `a + b` |
| A text without spaces, such as `src/a/b.rs` | can end a row behind a punctuation mark | ends a row only at a space |
| A directive such as `//@ compile-flags: ..` | repeats `//@` in a second row | keeps the row |
| `//!Title` above code behind four spaces | adds a space to the title, and rustdoc then shows the code as text | keeps the rows |
| An empty `///` in front of a blank row or of `#[doc = include_str!("a.md")]` | deletes the row and joins two paragraphs | keeps the row |
| `#[doc = "/ a"]` | writes `//// a`, which is no documentation | keeps the attribute |
| An example in the documentation of an example | formats both | formats the outer one |

## Refused keys

A key without an effect gives a warning, and the formatter uses the other keys. A value without an equivalent is an error, and `sr fmt` writes no file.

| Cause | `sr fmt` | Rustfmt | `Refusal` in the library |
| --- | --- | --- | --- |
| Rustfmt has no option with this name. | warning `SR8203` | prints a warning | `Unknown` |
| The toolchain is stable. Only nightly rustfmt reads the option, and the formatter does not support the value. | warning `SR8203` | prints a warning | `Nightly` |
| The value selects a report that the formatter does not have, such as `error_on_line_overflow = true`. | warning `SR8203` | changes its messages, not the layout | `Report` |
| The option cannot have this value. | error `SR8202` | stops | `Invalid` |
| The formatter has no equivalent for this value. | error `SR8202` | uses the value | `Unsupported` |

`SR8202` names the supported values and the way out.

| Keys | Action | `Migration` in the library |
| --- | --- | --- |
| `emit_mode`, `make_backup`, `required_version` | Remove the key. It changes no layout. | `Remove` |
| Each other key, such as `indent_style` | Remove the key and accept the new layout, or keep rustfmt. | `Reformat` |

`sr fmt` runs this formatter by default, also in a Cargo project.
For a project that needs an unsupported value, `engine = "rustfmt"` under `[format]` in the root `subrosa.toml` selects rustfmt.
