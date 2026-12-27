# Format Rust code with rsc-fmt

`rsc-fmt` returns formatted bytes for one Rust file. The caller controls all writes.
Parse the file with its crate edition. Choose style 2021 or 2024 independently.

```rust
use rsc_fmt::{Options, StyleEdition, format};
use rsc_syntax::{Edition, parse};

let tree = parse(b"fn answer()->i32{42}", Edition::E2021);
let options = Options::new(StyleEdition::E2024);
let layout = format(tree, options).expect("supported layout");
assert_eq!(layout.text.as_ref(), b"fn answer() -> i32 {\n    42\n}\n");
```

For `sr fmt`, check the [supported settings](#settings) and [differences from rustfmt](#differences-from-rustfmt) before switching a project.

## Guarantees

| Result | Action |
| --- | --- |
| `layout.text` is `Cow::Borrowed(_)` | Skip the write. The file already has the requested layout. |
| `layout.text` is `Cow::Owned(bytes)` | Use the complete replacement. Formatting it again gives the same bytes. |
| `layout.kept` has a reason | Warn. The formatter has no correct layout for this source row, so the item with the row [keeps its source](#an-item-without-a-correct-layout). |
| `Err(FormatError::Syntax(error))` | Keep the file. Report the first diagnostic that rejects the parse. |
| `Err(FormatError::Unqualified(range))` | Keep the file. Report the original byte range without a qualified layout. |
| `Err(FormatError::Changed(range))` | Keep the file. The layout would change the program at this source row, and no item can keep its source instead. |

The formatter preserves [syntax](#tree-comparison), comments, macro tokens and script frontmatter.
It parses each changed layout and compares it with the source before it returns the text.
An item or statement without a layout keeps its source. Other items can still change.

### An item without a correct layout

A defect or a limit of the formatter affects one item, not the file. The function, method or other item keeps its source. The rest of the file gets its layout.
Adjacent imports keep their source together. `layout.kept` holds the reason and the source row.

| Reason | Meaning |
| --- | --- |
| `Changed(range)` | The layout would change the program. No published file of the [qualification](#qualification) has this reason. |
| `Unqualified(range)` | The layout still changes in the last of eight passes. It needs unusual settings: 8 of 476,040 files with random settings do this, each with `hard_tabs` or 8 columns per indentation. |
| `Unqualified(range)` | The item has more than 255 nested expressions or types, or it needs too many layouts. For example, 29 nested `async move` blocks do in style 2021. |

A comment between two items belongs to no item. A defect there returns `Err`, and so does a file with too many defects.

### Protect a layout

`#[rustfmt::skip]` protects the item, statement or field that carries it. `#[rustfmt::skip::macros(html)]` keeps the input to `html!`, and `#[rustfmt::skip::attributes(flags)]` keeps `#[flags(..)]`.
Both scoped directives apply to nested items. `skip::macros` also protects a call inside another macro. An inner directive such as `#![rustfmt::skip::macros(html)]` applies to its whole scope.

## Format a selection

An editor can format the code that a person selects and keep the other rows. `edits` compares a source with its layout and returns the edits for a byte range.

```rust
use rsc_fmt::{Options, StyleEdition, edits, format};
use rsc_syntax::{Edition, parse};

let tree = parse(b"fn a()  {}\nfn b()  {}\n", Edition::E2021);
let layout = format(tree.clone(), Options::new(StyleEdition::E2024)).expect("supported layout");
let cursor = 12..12; // In the second row.
assert_eq!(edits(&tree, &layout.text, cursor), [(11..22, 10..20)]);
```

Each edit holds bytes of the source, and the bytes of the layout that take their place. Apply the last edit first. The layout can also come from rustfmt.

- An edit covers complete items, statements, fields and match arms. So it can start in front of the selection and end behind it.
- Each edit keeps the program and its comments without the other edits. For example, imports that change places are one edit.
- The edits for the range of the complete source give the complete layout.
- A place can depend on code outside the selection, such as the column of a comment behind a statement. Then a later format of the file changes the row again: 28 of 134,304 selections in published files.

## Settings

`Options::new` selects the defaults of rustfmt. `Settings` reads the keys of a `rustfmt.toml` file in any order.
Its list has [each option](../../crates/rsc-fmt/tests/fixtures/rustfmt/options.txt) of rustfmt 1.12.0, the version of the pinned toolchain.

```rust
use rsc_fmt::{Settings, Value};
use rsc_syntax::Edition;

let mut settings = Settings::new(true); // The toolchain is a nightly one.
settings.set("max_width", Value::Number(120)).expect("a supported value");
let refusal = settings.set("indent_style", Value::Text("Visual")).expect_err("no native equivalent");
assert_eq!(refusal.to_string(), "must be `\"Block\"` for the native formatter");
let options = settings.options(Edition::E2024);
assert_eq!(options.width.max_width(), 120);
```

Every value of a stable option works, except `max_width` below 10, `tab_spaces` outside 1 through 16 and `style_edition = "2027"`.

| Stable option | Note |
| --- | --- |
| `style_edition` | `"2015"` and `"2018"` select style 2021, as in rustfmt. |
| `edition` | It counts only for a file without a crate, because `cargo fmt` gives rustfmt the edition of the crate. |
| `fn_call_width`, `attr_fn_like_width`, `struct_lit_width`, `struct_variant_width`, `array_width`, `chain_width`, `single_line_if_else_max_width`, `single_line_let_else_max_width` | A number above `max_width` counts as `max_width`. |
| `hard_tabs` | Spaces still align a text. As in rustfmt, some limits count a tab as one column, so a row can pass `max_width`. |
| `use_field_init_shorthand`, `match_block_trailing_comma`, `match_arm_leading_pipes`, `remove_nested_parens`, `hex_literal_case` | The input of an unknown macro keeps its tokens. |
| `fn_params_layout` | It wins over its old name `fn_args_layout`. |
| `merge_derives` | With `false`, adjacent derives stay apart, and a derive list has the layout of another attribute. |
| `reorder_imports` | With `false`, each import keeps its place and its braces. As in rustfmt, its row can pass `max_width` by a few columns. |
| `reorder_modules` | The formatter [keeps the order](#a-child-module-can-export-a-macro-to-later-siblings) with both values. |
| `use_try_shorthand` | `try!(x)` and `r#try!(x)` stay. Rustfmt writes `x?`. For a source with such calls, run rustfmt with this key one time. |
| `disable_all_formatting` | The formatter returns the source. |
| `print_misformatted_file_names` | It changes no layout. |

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

Each other option of nightly rustfmt has one supported value, its default, except in this table.

| Nightly option | Supported values |
| --- | --- |
| `version` | `"One"` selects style 2021 and `"Two"` style 2024. `style_edition` wins. With a stable toolchain, both give the warning `Nightly`, because rustfmt then takes the style from the edition. |
| `required_version` | A plain version from `"1.0.0"` through `"1.12.0"` |
| `unstable_features` | Each value. It has no effect. |
| `ignore` | An empty list. `format` reads one text without its path, so the caller must select the files, as Subrosa does. |

Default widths are 60 columns for calls, arrays and chains, 70 for attributes, 18 for records and 35 for variants.
A one-line `if` or `let`-`else` gets 50 columns. Above 100 columns, [rustfmt's scaling rule](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/config/options.rs#L329) increases these widths.
`"Max"` gives each row the full line. `"Off"` disables the width heuristics.

A tab character in the source counts as one indentation.
With `use_field_init_shorthand`, `S { a: a }` becomes `S { a }`.
In a macro definition, `$a: $a` keeps its value when `$a` can be an integer, as with `$a:tt`. Rustfmt writes `$a`, and `S { 0 }` is no Rust.

### Join and group imports

`imports_granularity` and `group_imports` work with a stable toolchain too, although only nightly rustfmt reads them.
Without these keys, no import joins another one, and a blank row ends each group.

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

### Comments and documentation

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

### Refused keys

`Settings::new` takes the channel of the project's toolchain. `Refusal::is_warning` marks the keys that a project can keep. Give a warning for them and use the other keys.

| `Refusal` | Cause | Rustfmt |
| --- | --- | --- |
| `Unknown` | Rustfmt has no option with this name. | prints a warning |
| `Nightly` | The toolchain is stable. Only nightly rustfmt reads the option, and the formatter does not support the value. | prints a warning |
| `Report` | The value selects a report that the formatter does not have: `color`, `show_parse_errors`, `hide_parse_errors`, `error_on_line_overflow`, `error_on_unformatted`. | changes its messages, not the layout |
| `Invalid` | The option cannot have this value. | stops |
| `Unsupported` | The formatter has no equivalent for this value. | uses the value |

`Unsupported` names the supported values and the way out.

| `Migration` | Keys | Action |
| --- | --- | --- |
| `Remove` | `emit_mode`, `make_backup`, `required_version` | Remove the key. It changes no layout. |
| `Reformat` | Each other key, such as `indent_style` | Remove the key and accept the new layout, or keep rustfmt. |

Subrosa runs this formatter by default, also in a Cargo project.
For a project that needs an unsupported value, `engine = "rustfmt"` under `[format]` in the root `subrosa.toml` selects rustfmt.

## Line ends

With `"Auto"`, the first line end between two tokens sets the style. A file without a line end gets `\n`.
Line ends inside strings and comments keep their bytes.

| Source | Native | Pinned rustfmt |
| --- | --- | --- |
| Formatted, each line end `\r\n` | Unchanged | Unchanged |
| Needs an edit, first line end `\r\n` | `\r\n` between tokens | `\n` everywhere |
| Formatted, mixed line ends between tokens | The first style | Unchanged |

Pinned rustfmt accepts each native result.

## Differences from rustfmt

The examples use rustfmt from the [pinned toolchain](../../rust-toolchain.toml) with default settings.
The [comparison](#qualification) separates a layout that rustfmt accepts from a layout that it edits.

### When rustfmt leaves a statement unformatted

Rustfmt keeps the source of a statement, item or header that cannot fit the line limit ([issue 3863](https://github.com/rust-lang/rustfmt/issues/3863)).
The formatter uses the layout with the fewest columns past the limit. It keeps the source only when the source has fewer.
A comma at the end of a row does not count.

- A [method with a long literal](../../crates/rsc-fmt/tests/fixtures/method-literal/2024.rs) occupies 234 columns in rustfmt. Only the 113-column string exceeds the native limit.
- A [raw string argument](../../crates/rsc-fmt/tests/fixtures/macro-wrap/raw-retained-default.rs) gets its own row of 121 columns instead of a row of 138.
- A long row inside a string does not decide the layout around the string, because no layout can change that row. `write_str(&formatdoc! {r#"` stays on one row, as rustfmt writes it when each row of the string is short.
- A [block receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/wide-block-receiver-default.rs) such as `async { .. }.fuse()` is formatted even when one long line inside it stops rustfmt.
- A comment [between two parts](#a-comment-between-two-parts-of-the-code) of a statement does not stop its layout.
- No row ends with a space. Rustfmt leaves one between `pub(in crate::m)` and a type that moves to the next row, and reports `left behind trailing whitespace`.
- One space follows the visibility of a tuple field behind an [attribute](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/struct_field_doc_comment.rs). Rustfmt writes `pub  u64`.
- The `{` of a function stays at its indent. Rustfmt writes it at column 0 behind a where clause with a long row, and moves an empty `where` from its own row to column 0.

Rows that keep their source move as one block with their first row and lose the spaces at their ends.
Rustfmt moves only the first row.
An attribute with an expression in its arguments, such as `#[arg(default_value_t = port())]`, keeps its rows in both tools.
The row with its closing delimiter stands under it.

### When rustfmt measures a row from the wrong column

`connection.select(..)?()` calls the function that a method returns. Its method can move below the receiver.
Rustfmt then adds the column of the receiver to the method row. It writes `?(` and `)?;` on two rows, although `()?;` fits.
It also moves arguments that fit, such as `(a, b)`, to a row of their own without a final comma.
The formatter keeps `()` and such arguments on the method row up to the width limit. Past the limit, it splits them as rustfmt does.

A called closure of several rows, such as `(|| { .. })()` behind a wide match pattern, has the same error.
Rustfmt writes `})(` and `),` on two rows. The formatter writes `})(),`.

Rustfmt counts the indentation twice for an index behind a chain of several rows.
It breaks `[256 * (x as usize) + y]` after `256`, although the product fits. The formatter keeps the product on one row.

In `matches!`, rustfmt reads the range of `a | b..=c // why` and the next alternative as one expression, and splits the range.
The formatter keeps the range on one row.

Behind a comment, a value starts its own row. Rustfmt can write the other rows one level too deep, as in an `if` of a `const` or a `static`, or in a `let` of a condition.
The formatter gives them the indentation of the first one.

Rustfmt moves a value with a comment between its operands or alternatives back to the row of the `=`, also past the limit.
The formatter keeps its first row inside the limit.

Rustfmt edits the native row in each case, so the [comparison](#qualification) reports `rustfmt edits` for such a file. [Contract tests](../../crates/rsc-fmt/tests/contracts.rs)

### Stable output when the reference changes twice

One call returns the layout that rustfmt writes on its second pass. `compare-fmt` uses that pass as its target.
Examples are the `image` 0.25.10 [PNM decoder](../../crates/rsc-fmt/tests/fixtures/return-width), a [nested `return Err(..)`](../../crates/rsc-fmt/tests/fixtures/return-receiver) and a [nested callback](../../crates/rsc-fmt/tests/fixtures/callback-width/stable.rs).

After the last match arm, rustfmt removes the comma of `0 => {},` in one pass and moves a separate comment onto that arm in the next. The formatter removes the comma and keeps the comment on its own row, because such a comment often holds a disabled arm.

### Macro input

A macro can read each token of its input. The formatter gives a macro call rustfmt's layout but keeps its tokens, their order and their joint punctuation.
Rustfmt changes `p!(((x)))` to `p!((x))`. A gap that only `stringify!` shows counts as layout, so `p!(1,-2)` becomes `p!(1, -2)`.

- The input of a standard macro such as `assert!`, `format!`, `matches!` or `vec!` is ordinary Rust, unless the file binds the name. A direct `stringify!` keeps its source.
- A list that wraps gets no new comma. Rustfmt adds one inside a block or `vec!`, which another macro can reject.
- `1 . 0` becomes `1 .0`. Rustfmt writes the literal `1.0`, which can select another arm.
- A group that holds no expression keeps its source, as in `arg!(-c --config <FILE> "...")` or a `quote!` interpolation. A tracing argument such as `?kind` permits the layout. `%kind` and `?self.kind` keep the source, as in rustfmt.
- A multiline string keeps its indentation. In [issue 2973](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2973.rs), `stringify!` returns 30 bytes before rustfmt and 37 after.
- A `macro_rules!` body is ordinary Rust, except inside a call of another macro. `{ $name }` keeps its braces unless the matcher declares `$name` as an expression, literal, name, path or block.
- Code in a branch of the standard `cfg_select!` is ordinary Rust. The braces and commas of the branches stay.
- An attribute in front of the block of such a branch has its own row, as in a `match`. Rustfmt writes `_ => {#[a]`.

An item with an attribute macro or a derive gets the layout of rustfmt. Such a macro receives the tokens of the item.
It can therefore see each change in the [tree comparison](#tree-comparison), such as a new last comma. Rustfmt makes the same changes.
`#[rustfmt::skip]` keeps the tokens of an item.

### When rustfmt changes program behavior

The [pinned examples](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#compiler-evidence-for-preserved-targets) name the observable difference of each correction.

#### A comma selects a different macro arm

```rust
macro_rules! select {
    ({ return ($a:expr, $b:expr, $c:expr); }) => { 1 };
    ({ return ($a:expr, $b:expr, $c:expr,); }) => { 2 };
}
pub fn branch() -> u8 {
    select!({
        return (DecoderResult::Malformed(1, 0), unread_handle_trail.unread(), handle.written());
    })
}
```

The macro returns `1` for the tuple in [fixture 1468](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-1468.rs).
Rustfmt wraps the tuple and adds a comma, selecting the arm that returns `2`.

#### An import changes which function runs

Removing `::self` from `use parser::token::self;` also imports the function `parser::token`.
It takes precedence over a glob import and changes the result from `1` to `2` ([rustfmt #7138](https://github.com/rust-lang/rustfmt/issues/7138)).

#### Formatting must preserve visibility and invalid imports

Rustfmt deletes the `pub` of an [associated type](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_5027.rs) and of a [constant block](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/const-block-items.rs). An attribute macro can read the word.
Deleting an [invalid import](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_6558.rs) can hide a build error. The formatter keeps all three.

#### Other compiler examples

| Input | Rustfmt changes | The formatter keeps |
| --- | --- | --- |
| An item followed by another macro token ([#4375](https://github.com/rust-lang/rustfmt/issues/4375), [#6496](https://github.com/rust-lang/rustfmt/issues/6496)) | adds a comma at the boundary | the boundary |
| A comma between comments in a macro ([#6797](https://github.com/rust-lang/rustfmt/issues/6797)) | the comma count | one comma |
| `for<> T` in a macro ([#5316](https://github.com/rust-lang/rustfmt/issues/5316)) | removes `for<>` | `for<>` |
| A raw string with a backslash before a newline ([#7302](https://github.com/rust-lang/rustfmt/issues/7302)) | its spaces | its spaces |
| A `cfg_select!` that the file defines | the strings its branches produce | the source |
| Branch braces inside `cfg_select!` ([edge cases](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/style-2024/cfg_select/cfg_select_edge_cases.rs)) | `_ => { x }` to `_ => x,` | the braces and commas |
| `where` without predicates ([style 2024](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/where-clause/empty-where-ret-ty-style-edition-2024.rs)) | removes the keyword | the keyword |
| `Foo< >` in a macro ([7136](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_7136.rs)) | joins the two marks | the gap |

#### Removing an empty statement can break a build

Rustfmt removes the semicolon that a macro expands to ([issue 5730](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_5730.rs)). A caller with `#[expect(redundant_semicolons)]` under `#![deny(unfulfilled_lint_expectations)]` then fails to compile. The formatter keeps the statement.

#### Empty imports can fulfill a lint expectation

Rustfmt removes `use std::{};` ([issue 2256](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2256.rs)). Under `#![expect(unused_imports)]` and `#![deny(unfulfilled_lint_expectations)]` the crate then fails. The formatter keeps the empty imports.

#### A child module can export a macro to later siblings

Rustfmt sorts [module declarations](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/configs/reorder_modules/true.rs). With `#![macro_use]` children that define the same macro, the constants change from `[1, 2]` to `[2, 1]`. The formatter keeps the order.

#### Joining an `else if` can break a Clippy expectation

Both tools join `} else\n    if b {`. Under `#[expect(clippy::suspicious_else_formatting)]` and `#![deny(unfulfilled_lint_expectations)]` the joined file fails. Shared edits with the linter must account for the expectation first. The formatter follows the parsed operation in `x =- y` (`x = -y`).

### A comment between two parts of the code

Rustfmt keeps the source of a complete statement, expression or `match` when it has no place for one comment inside.
The formatter keeps the comment at its part and lays out the code around it ([examples](../../crates/rsc-fmt/tests/fixtures/issues.toml)).

| Comment | Place |
| --- | --- |
| Between two operands or two alternatives of a pattern, or behind the `..` of a pattern | On the row of its part, or on its own row in front of the next part |
| In front of a value or of the body of a closure | In front of it. Behind a line comment, a value starts its own row, and a body gets braces. |
| [In front of the semicolon](../../crates/rsc-fmt/tests/fixtures/statement-layout/semicolon-comments-default.rs) of a statement or a constant | There. A line comment on the row of the value goes behind the semicolon. |
| In front of the semicolon of an alias or an associated type | There. A line comment goes in front of the type. |
| In front of the last `?` of a chain | Above the call |
| Alone between two parentheses, brackets or braces | There. `chain_width` does not apply to a chain with such a call, because rustfmt keeps its rows. |
| At another place, such as `<A as /* c */ B>::d` | In front of the expression, the type or the pattern that holds both parts |

Rustfmt deletes a comment in front of the type of a field, an alias or a return value, and in front of the semicolon of an alias, a module or a tuple struct.
The formatter keeps it.

The source stays around a comment inside the header of an item, in front of the `:` of a field or in the name of a macro call. It also stays around a line comment behind the last parameter of a closure.
A statement with a comment of the last row in the table keeps its source when the layout has a longer row.

### Comment preservation

- A comment on its own row after the last match arm stays there ([issues 3532 and 4037](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#comment-preservation)). A comment between `macro_rules` and `!` stays (issue 6985).
- A `//~^` marker stays on its own row because it refers to the previous line ([Bevy derive tests](https://github.com/bevyengine/bevy/tree/b56fc29d3016e641754765244b5ba3f9cc504671/crates/bevy_derive/compile_fail/tests)).
- A comment between a module name and its brace, inside an import name, or after a final import stays. Rustfmt deletes it.
- A comment behind an import moves with it. Rustfmt leaves the comment of the last import, so another import gets it.
- The semicolon in `// one\n; // two` stays. Rustfmt removes it and joins both comments on one row.
- Two trailing spaces in a `///` comment can mark a Markdown line break. The formatter keeps them.
- A block documentation comment moves with its item. It keeps its rows when rustdoc would show another text, such as a paragraph instead of an example. Rustfmt moves the rows in each case.
- A row of script frontmatter keeps the spaces at its end, because a TOML string can hold them. Rustfmt removes them.
- `unsafe // before\n{ /* after */ \n}` keeps both comments, and the first one goes above the block. Pinned rustfmt fails with `left behind trailing whitespace`.
- Style 2024 keeps multiline strings in blocks of commented-out code ([examples](../../crates/rsc-fmt/tests/fixtures/block-indentation)).

### When rustfmt produces invalid Rust

#### Empty type arguments before a comparison or shift

The formatter keeps `<>` before `<` and `<<`. Without it, the compiler rejects `x as i32 < 0` ([rustfmt #4621](https://github.com/rust-lang/rustfmt/issues/4621)).

#### Comments before punctuation

- Rustfmt can write a second comma after a match arm comment, as in `0 => x,\n/* default */,` ([#6373](https://github.com/rust-lang/rustfmt/issues/6373), [#6759](https://github.com/rust-lang/rustfmt/issues/6759), [#5784](https://github.com/rust-lang/rustfmt/issues/5784), [#7133](https://github.com/rust-lang/rustfmt/issues/7133)). The formatter keeps one comma ([examples](../../crates/rsc-fmt/tests/fixtures/arm-comment-comma/default.rs)).
- Rustfmt writes the comma twice in `A => b, /* c */ _ => d` when both arms share a row. The formatter keeps one comma, and `/* c */` starts the next row.
- Rustfmt puts `};` after a line comment in `use library::{a /*a*/, // note\n};`. The formatter puts the brace on its own row.
- Rustfmt writes a second semicolon in `use a::b // one\n; // two` in front of another import. It deletes the first comment of the last import. The formatter puts both comments behind the semicolon, each on its own row.
- Rustfmt puts the semicolon of `struct A // one\n;` into the comment. The formatter keeps the source.
- Rustfmt moves `use d;` into the line comment of `#[a] /* b */ // c\nuse d;`. The formatter keeps two rows.
- Rustfmt writes a second colon in `const N /* a */: u8 = 1;`. The formatter keeps the source.
- Rustfmt adds a comma inside the last comment of `impl<A> B for C<A> where A: B // a\n// b\n{}`, one more in each run. The formatter puts one comma behind the bound.

#### A pattern with a leading bar

Rustfmt reads `matches!(x, | A | B)` as a closure. When the row is too long, it puts braces around `B`. The formatter keeps the pattern.

#### Tokens that rustfmt deletes

The formatter keeps each token of these forms.

| Source | Rustfmt writes |
| --- | --- |
| `Vec::(u8)` | `Vec(u8)` |
| `x.m::<A, B: C>(1)` | `x.m::<A>(1)` |
| `\|\| #[allow(a)] { x }` | `\|\| x` |
| `if #[allow(a)] let b = c {}` | `if let b = c {}` |
| `async use { x }` | `async { x }` |
| `b { .. ..c }` | `b { ....c }` |
| `use um::{::a};` | `use um::::a;` |
| `impl A { #![allow(a)] }`, also a `trait` | `impl A {}` |

#### A new block that splits an expression

Rustfmt puts a closure body or an arm on its own rows between new braces, also `{}().next(f)` and `a! {} || b`.
In a block, `{}` ends a statement, so the rest becomes another expression. The formatter adds no braces around such a body.

#### The value of a loop statement

Rustfmt removes the semicolon of `loop { break 5 };` in the middle of a block, so the value no longer matches the type `()`. The formatter keeps it.

### Tree comparison

`format` compares the syntax tree of a changed layout with the tree of the source. An item with a difference keeps its source, with the reason `Changed`.
The comparison checks grammatical roles, token spellings and documentation comments.
It ignores white space and the position of a comment. Each word of a comment must stay.
The input of a standard macro and the body of a `macro_rules!` rule compare as Rust.
Other macro input must keep its tokens and joint punctuation. The following rules apply to Rust.

| Change | Rule |
| --- | --- |
| Attributes | Adjacent `derive` lists count as one list. The last comma in parentheses is optional. |
| Numbers | `0xAb` equals `0xab`. |
| Strings | Two strings with one value are equal, as a `\` can end a row at another place. A text with line ends keeps its rows in the input of an unknown macro. |
| Imports | Expand grouped imports. Compare each binding with its attributes, visibility, path and alias. An alias equal to the imported name has no effect, and neither has an equal import. Since Rust 2018, `use a;` equals `use a::{self};`. [Pinned](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/imports.rs#L554) |
| External crates | Compare adjacent `extern crate` items as a group. `#[macro_use]` ends the group. |
| Rust 2015 paths | An import or restricted visibility can omit the initial `::`. |
| Type arguments | A type can omit the `::` in front of its arguments. |
| Parentheses | Grouping around a single expression with the same structure. |
| Patterns | The optional first pipe. |
| Bounds | The optional last `+`. |
| Match arms | A single tail expression with or without its block and arm comma. |
| Commas | Optional trailing commas. The comma of a one-element tuple stays. |
| Closures | The optional comma before the closing pipe. Braces around one tail expression of an untyped closure. |
| Tuple fields | Style 2021 separates adjacent numeric fields with a space. Style 2024 joins them. |
| Record fields | `S { a: a }` and `S { a }` in an expression. |
| Empty generics, binders and `where` | Empty parameter and argument lists, `for<>` before a type or bound, a `where` without predicates. |
| Empty statements | A lone semicolon. A final semicolon after a jump or after a loop without a value. |
| Documentation | Adjacent rows are one text. A paragraph can end its rows at other words. Each blank row, list item, heading, table row, line break and row of code stays. `/** a */` equals `/// a`. |
| ABI | An implicit C ABI and explicit `extern "C"` compare equal. |
| Shebang | Ignore trailing spaces. |

## Qualification

The [project comparison](../../CONTRIBUTING.md#formatter-comparison) checks each file in both styles. `exact` and `rustfmt accepts` pass.

| Outcome | Meaning |
| --- | --- |
| `exact` | The native output equals the second pass of rustfmt. |
| `rustfmt accepts` | Rustfmt leaves a different layout unchanged. |
| `rustfmt edits` | Rustfmt changes the native output. This is a defect, unless a [difference above](#differences-from-rustfmt) explains it. |
| `declined`, `unstable`, `structure` | The formatter has no layout for the file or an item, changed its output again, or gave the reason `Changed`. |

A [check of 1,000 published crates](../../CONTRIBUTING.md#check-of-each-push) runs for each change of the formatter. It fails for a file without a safe layout, for a new difference from rustfmt, and for a slower formatter.
