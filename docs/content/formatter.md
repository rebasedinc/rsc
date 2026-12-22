# Format Rust code with rsc-fmt

`rsc-fmt` returns formatted bytes for one Rust file. The caller controls all writes.
Parse the file with its crate edition. Choose style 2021 or 2024 independently.

```rust
use rsc_fmt::{Options, StyleEdition, format};
use rsc_syntax::{Edition, parse};

let tree = parse(b"fn answer()->i32{42}", Edition::E2021);
let options = Options::new(StyleEdition::E2024);
let bytes = format(&tree, options).expect("supported layout");
assert_eq!(bytes.as_ref(), b"fn answer() -> i32 {\n    42\n}\n");
```

For `sr fmt`, check the [supported settings](#settings) and [differences from rustfmt](#differences-from-rustfmt) before switching a project.
Some layouts still differ from rustfmt by defect.

## Guarantees

| Result | Action |
| --- | --- |
| `Ok(Cow::Borrowed(_))` | Skip the write. The file already has the requested layout. |
| `Ok(Cow::Owned(bytes))` | Use the complete replacement. Formatting it again gives the same bytes. |
| `Err(FormatError::Syntax(error))` | Keep the file. Report the first diagnostic that rejects the parse. |
| `Err(FormatError::Unqualified(range))` | Keep the file. Report the original byte range without a qualified layout. |

The formatter preserves [syntax](#tree-comparison), comments, macro tokens and script frontmatter.
An item or statement without a layout keeps its source. Other items can still change.

`#[rustfmt::skip]` protects the item, statement or field that carries it. `#[rustfmt::skip::macros(html)]` keeps the input to `html!`, and `#[rustfmt::skip::attributes(flags)]` keeps `#[flags(..)]`.
Both scoped directives apply to nested items. `skip::macros` also protects a call inside another macro. An inner directive such as `#![rustfmt::skip::macros(html)]` applies to its whole scope.

## Settings

`Options::new` selects 100 columns, default width heuristics and automatic line ends.
`Width::new` returns `None` outside the supported range.

| rustfmt setting | `Options` field | Values |
| --- | --- | --- |
| `style_edition` | `style_edition` | `2021`, `2024` |
| `max_width` | `width` | 10 through 250 |
| `use_small_heuristics` | `width` | `"Default"`, `"Max"`, `"Off"` |
| `newline_style` | `newline_style` | `"Auto"`, `"Unix"`, `"Windows"`. The caller resolves `"Native"`. |

```rust
use rsc_fmt::{Heuristics, Options, StyleEdition, Width};

let width = Width::new(120, Heuristics::Default).expect("supported width");
let options = Options { width, ..Options::new(StyleEdition::E2024) };
```

Default widths are 60 columns for calls, arrays and chains, 70 for attributes, 18 for records and 35 for variants.
A one-line `if` or `let`-`else` gets 50 columns. Above 100 columns, [rustfmt's scaling rule](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/config/options.rs#L329) increases these widths.
`"Max"` gives each row the full line. `"Off"` disables the width heuristics. Indentation is four spaces.

In Subrosa, `engine = "native"` under `[format]` in the root `subrosa.toml` selects this formatter.
Without that key, Subrosa runs rustfmt, which reads each setting. Keep rustfmt for a project that needs an unsupported setting such as `fn_call_width`.

## Line ends

With `"Auto"`, the first line end sets the style between tokens. A file without a line end gets `\n`.
Line ends inside strings and comments keep their bytes.

| Source | Native | Pinned rustfmt |
| --- | --- | --- |
| Formatted, each line end `\r\n` | Unchanged | Unchanged |
| Needs an edit, first line end `\r\n` | `\r\n` between tokens | `\n` everywhere |
| Formatted, mixed line ends between tokens | The first style | Unchanged |

Pinned rustfmt accepts each native result.

## Differences from rustfmt

The examples use rustfmt from the [pinned toolchain](../../rust-toolchain.toml) with default settings.
The [comparison](#qualification) distinguishes approved corrections from differences that still need review.

### When rustfmt leaves a statement unformatted

Rustfmt can leave an overlong statement unchanged ([issue 3863](https://github.com/rust-lang/rustfmt/issues/3863)).
The formatter prefers the layout with fewer columns past the limit. A tie usually keeps the source.
Two cases permit a tie. A [comment precedes a match arrow](../../crates/rsc-fmt/tests/fixtures/control-layout/commented-arrows-default.rs), or a [method follows a macro](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-receiver-ties-default.rs) whose literal reaches the limit.

- A [method with a long literal](../../crates/rsc-fmt/tests/fixtures/method-literal/2024.rs) occupies 234 columns in rustfmt. Only the 113-column string exceeds the native limit.
- A [raw string argument](../../crates/rsc-fmt/tests/fixtures/macro-wrap/raw-retained-default.rs) gets its own row of 121 columns instead of a row of 138.
- A [block receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/wide-block-receiver-default.rs) such as `async { .. }.fuse()` is formatted even when one long line inside it stops rustfmt.
- A [comment before the semicolon](../../crates/rsc-fmt/tests/fixtures/statement-layout/semicolon-comments-default.rs) gets the same count. Rustfmt deletes that comment from a type alias, a module declaration and a tuple struct. The formatter keeps it.
- An item or implementation whose type cannot fit keeps its source, as in rustfmt.
- Both tools can give a `const` block argument 101 columns. Rustfmt omits `const ` from its measurement and leaves a 114-column call. The formatter moves the argument below the method.

### When rustfmt measures a row from the wrong column

`connection.select(..)?()` calls the function that a method returns. Its method can move below the receiver.
Rustfmt then adds the column of the receiver to the method row. It writes `?(` and `)?;` on two rows, although `()?;` fits.
It also moves arguments that fit, such as `(a, b)`, to a row of their own without a final comma.
The formatter keeps `()` and such arguments on the method row up to the width limit. Past the limit, it splits them as rustfmt does.
Rustfmt edits the native row, so the [comparison](#qualification) reports `rustfmt edits` for such a file. [Contract test](../../crates/rsc-fmt/tests/contracts.rs)

### Stable output when the reference changes twice

One call returns the stable layout. The approved second-pass targets cover the `image` 0.25.10 [PNM decoder](../../crates/rsc-fmt/tests/fixtures/return-width), a [nested `return Err(..)`](../../crates/rsc-fmt/tests/fixtures/return-receiver), a [nested callback](../../crates/rsc-fmt/tests/fixtures/callback-width/stable.rs) and three [async calls](../../crates/rsc-fmt/tests/fixtures/async-assignment).
`compare-fmt` checks the source and both reference outputs. The third reference pass must match the second.

After the last match arm, rustfmt removes the comma of `0 => {},` in one pass and moves a separate comment onto that arm in the next. The formatter removes the comma and keeps the comment on its own row, because such a comment often holds a disabled arm.

### Macro input

Macro calls keep their tokens and joint punctuation, as in `p!(((x)))` and `vec![1,-2]`.
A gap that only `stringify!` shows counts as layout.

- A macro group whose elements parse as expressions gets the layout of a call, or of an array for brackets, at the column of the macro. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expression-groups.rs)
- A group keeps its source rows when rustfmt can have written them, or when it holds a comment. When a sole argument that holds expressions moves to a new row, its rows move with it.
- Other rows get the layout of a call. Examples are two-space indentation, a broken list that fits on one row and an operator at the end of a row.
- Numeric tokens such as `1 . 0` stay separate. The literal `1.0` can select another arm.
- A group that holds no expression keeps its source, as in `arg!(-c --config <FILE> "...")` or a `quote!` interpolation.
- A tracing argument such as `?kind` is formatted as a borrow of the same width. `%kind` and `?self.kind` keep their source, as in rustfmt.
- A chain in a macro starts no row inside a joint `?.`. Pinned rustfmt splits it, which changes what `stringify!` returns ([compiler test](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs)).
- A local `vec!` can reject the comma that rustfmt adds when a tuple or an argument list wraps ([compiler test](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs)).
- A multiline string keeps its indentation. In [issue 2973](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2973.rs), `stringify!` returns 30 bytes before rustfmt and 37 after.
- In `macro_rules!`, the formatter wraps calls and lays out a one-row expansion block. It replaces each `$name` with an identifier of the same width and restores it. A definition keeps its source when a rewritten expansion row would pass the limit.

An attribute macro can inspect its whole item. A derive can inspect its fields.
The formatter checks changed items against their original tokens without resolving macro names.

- Punctuation spacing returns to the source. A statement whose rewrite changes a token or a delimiter keeps its spelling.
- The rest of the item keeps the layout only if the item then has fewer columns past the limit. Formatted code therefore keeps such an item.
- Built-in attributes such as `inline` or `track_caller` read nothing. The standard `#[test]` and `#[bench]` read only the signature, unless a `use` or a `macro_rules!` in the file binds the name. `#[tokio::test]` and `#[test(flavor)]` are protected.
- A long `derive` gets rustfmt's vertical layout and final comma only when no other macro can read its list. `#[error("missing",)]` keeps its comma, which rustfmt removes.
- A block documentation comment keeps its text, because a derive receives it as a string.

[Attribute compiler examples](../../crates/rsc-fmt/tests/fixtures/attribute-input) · [Attribute contract tests](../../crates/rsc-fmt/tests/contracts.rs)

### When rustfmt changes program behavior

The [compiler examples](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#compiler-evidence-for-preserved-targets) show why each correction matters.
Run them with `cargo xtask test -p rsc-fmt --test attribute_macros`.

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

An attribute can read the `pub` that rustfmt removes from an [associated type](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_5027.rs).
Deleting an [invalid import](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_6558.rs) can hide a build error. The formatter keeps both.

#### Other compiler examples

| Input | Rustfmt changes | The formatter keeps |
| --- | --- | --- |
| An item followed by another macro token ([#4375](https://github.com/rust-lang/rustfmt/issues/4375), [#6496](https://github.com/rust-lang/rustfmt/issues/6496)) | adds a comma at the boundary | the boundary |
| A comma between comments in a macro ([#6797](https://github.com/rust-lang/rustfmt/issues/6797)) | the comma count | one comma |
| `for<> T` in a macro ([#5316](https://github.com/rust-lang/rustfmt/issues/5316)) | removes `for<>` | `for<>` |
| A raw string with a backslash before a newline ([#7302](https://github.com/rust-lang/rustfmt/issues/7302)) | its spaces | its spaces |
| A local `cfg_select!` ([issue 7088](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/cfg_select/issue_7088_unstable.rs)) | the strings its branches produce | the branch tokens |
| Branch braces and import order inside `cfg_select!` | `_ => { x }` to `_ => x,`, sorted names | the source tokens |
| `where` without predicates ([style 2024](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/where-clause/empty-where-ret-ty-style-edition-2024.rs)) | removes the keyword | the keyword |
| Rule separators and field commas in `macro_rules!` ([3987](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-3987/format_macro_bodies_true.rs), [7056](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-7056.rs), [7136](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_7136.rs)) | adds or removes them | the source tokens |

#### An imported derive can have a familiar name

A crate can import its own `Eq` or `Debug`. Rustfmt merges [adjacent derive attributes](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/configs/merge_derives/true.rs) and adds a comma after an enum body ([issue 2479](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2479.rs)). A custom derive can observe both. The formatter keeps them.

#### Removing an empty statement can break a build

Rustfmt removes the semicolon that a macro expands to ([issue 5730](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_5730.rs)). A caller with `#[expect(redundant_semicolons)]` under `#![deny(unfulfilled_lint_expectations)]` then fails to compile. The formatter keeps the statement.

#### Empty imports can fulfill a lint expectation

Rustfmt removes `use std::{};` ([issue 2256](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2256.rs)). Under `#![expect(unused_imports)]` and `#![deny(unfulfilled_lint_expectations)]` the crate then fails. The formatter keeps the empty imports.

#### An attribute can read the visibility of a constant block

Rustfmt rebuilds the last [constant block](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/const-block-items.rs) without its `pub`. A procedural attribute observes the change. The formatter restores `pub `.

#### A child module can export a macro to later siblings

Rustfmt sorts [module declarations](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/configs/reorder_modules/true.rs). With `#![macro_use]` children that define the same macro, the constants change from `[1, 2]` to `[2, 1]`. The formatter keeps the order.

#### A derive can read the commas in a function pointer type

Rustfmt adds 35 commas to the 79 of the [binding in issue 2164](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2164.rs) when it wraps type arguments. A local derive that counts them sees the change. The formatter keeps the commas.

#### A method attribute can observe the delimiter of a macro call

Rustfmt replaces the braces of `vec! { .. }` with brackets in [issue 5735](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_5735.rs). A procedural attribute on the method reads the delimiter. The formatter keeps the braces.

#### A macro attribute can observe a new rule separator

Rustfmt adds a semicolon after the last arm of [this definition](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/macro_not_expr.rs). An attribute on the definition reads the final token. The formatter keeps the source.

#### Joining an `else if` can break a Clippy expectation

Both tools join `} else\n    if b {`. Under `#[expect(clippy::suspicious_else_formatting)]` and `#![deny(unfulfilled_lint_expectations)]` the joined file fails. Shared edits with the linter must account for the expectation first. The formatter follows the parsed operation in `x =- y` (`x = -y`).

### Comment preservation

- A comment after the last match arm stays on its own row ([issues 3532 and 4037](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#comment-preservation)). A comment between `macro_rules` and `!` stays (issue 6985).
- A `//~^` marker stays on its own row because it refers to the previous line ([Bevy derive tests](../../crates/rsc-fmt/tests/fixtures/bevy-derive/README.md)).
- A comment between a module name and its brace, inside an import name, or after a final import stays. Rustfmt deletes it.
- Two trailing spaces in a `///` comment can mark a Markdown line break. The formatter keeps them.
- After an item with an attribute row, a trailing comment group starts again ([example](../../crates/rsc-fmt/tests/fixtures/statement-layout/comment-groups-default.rs)).
- A comment in a sorted import group reaches its stable position in one pass. Rustfmt needs two.
- `unsafe // before\n{ /* after */ \n}` keeps both comments. Pinned rustfmt fails with `left behind trailing whitespace`.
- Style 2024 keeps multiline strings in blocks of commented-out code ([examples](../../crates/rsc-fmt/tests/fixtures/block-indentation)).

### When rustfmt produces invalid Rust

#### Empty type arguments before a comparison or shift

The formatter keeps `<>` before `<` and `<<`. Without it, the compiler rejects `x as i32 < 0` ([rustfmt #4621](https://github.com/rust-lang/rustfmt/issues/4621)).

#### Comments before punctuation

- Rustfmt can write a second comma after a match arm comment, as in `0 => x,\n/* default */,` ([#6373](https://github.com/rust-lang/rustfmt/issues/6373), [#6759](https://github.com/rust-lang/rustfmt/issues/6759), [#5784](https://github.com/rust-lang/rustfmt/issues/5784), [#7133](https://github.com/rust-lang/rustfmt/issues/7133)). The formatter keeps one comma ([examples](../../crates/rsc-fmt/tests/fixtures/arm-comment-comma/default.rs)).
- Rustfmt puts `};` after a line comment in `use library::{a /*a*/, // note\n};`. The formatter puts the brace on its own row.

### Tree comparison

The comparison checks grammatical roles, token spellings and documentation comments.
It ignores ordinary trivia and checks macro delimiters, spacing and literals separately.
The following rules apply outside macros.

| Change | Rule |
| --- | --- |
| Imports | Expand grouped imports. Compare each binding with its attributes, visibility, path and alias. [Pinned](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/imports.rs#L554) |
| External crates | Compare adjacent plain `extern crate` items as a group. An attribute ends the group. |
| Rust 2015 paths | A named import or restricted visibility can omit the initial `::`. |
| Parentheses | Grouping around a single expression with the same structure. |
| Arm patterns | The optional first pipe. |
| Match arms | A single tail expression with or without its block and arm comma. |
| Commas | Optional trailing commas. The comma of a one-element tuple stays. |
| Closures | The optional comma before the closing pipe. Braces around one tail expression of an untyped closure. |
| Tuple fields | Style 2021 separates adjacent numeric fields with a space. Style 2024 joins them. |
| Empty generics, binders and `where` | Empty parameter lists, `for<>` before a trait path in a `where` clause, a `where` without predicates. |
| Empty statements | A lone semicolon or a final semicolon after a jump. |
| ABI | An implicit C ABI and explicit `extern "C"` compare equal. |
| Shebang | Ignore trailing spaces. |

## Qualification

The [project comparison](../../CONTRIBUTING.md#formatter-comparison) checks each file in both styles. Only `exact` and `correction` pass.

| Outcome | Meaning |
| --- | --- |
| `exact` | The native output equals the reference. |
| `correction` | The native output equals an approved target. |
| `rustfmt accepts` | Rustfmt leaves a different layout unchanged. Review and explain the difference. |
| `rustfmt edits` | Rustfmt changes the native output. This is a defect, unless a [correct width](#when-rustfmt-measures-a-row-from-the-wrong-column) causes it. |
| `reference conflict` | Rustfmt changes its own output without an approved target. |
| `declined`, `unstable`, `structure` | The formatter refused the file, changed its output again or changed syntax or macro tokens. |

The [crates.io report](../../.github/workflows/formatter.yml) lists layout differences separately. A safety failure or a missing crate result fails the report.
