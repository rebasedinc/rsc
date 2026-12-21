# Format Rust code with rsc-fmt

`rsc-fmt` formats a syntax tree in style edition 2021 or 2024. Subrosa uses it for `sr fmt`.
It writes the rustfmt layout where that layout is correct. Each deliberate difference has a section below. Some layouts still differ by defect.

1. Parse the complete file with `rsc_syntax::parse` and the edition of its crate.
2. Call `rsc_fmt::format` with the tree and the [`Options`](#settings).
3. Keep the original file if the formatter returns an error.

```rust
use rsc_fmt::{Options, StyleEdition, format};
use rsc_syntax::{Edition, parse};

let tree = parse(b"fn answer()->i32{42}", Edition::E2021);
let options = Options::new(StyleEdition::E2024);
let bytes = format(&tree, options).expect("supported layout");
assert_eq!(&*bytes, b"fn answer() -> i32 {\n    42\n}\n");
```

## Guarantees

- The result keeps the syntax tree, each comment and each macro token. The [tree comparison](#tree-comparison) gives the rules.
- A second pass returns the same bytes. A changed result is formatted again inside the request, up to three more times.
- An unchanged result borrows the source. The formatter does no file I/O and keeps the frontmatter of a Rust script.
- A statement or an item without a layout keeps its source. The formatter never declines a file for one item.
- `FormatError::Syntax` names the first rejecting diagnostic. `FormatError::Unqualified` names a range without a layout. Either error discards the result.

`#[rustfmt::skip]` protects the item, statement or field that carries it. `#[rustfmt::skip::macros(html)]` keeps the input to `html!`, and `#[rustfmt::skip::attributes(flags)]` keeps `#[flags(..)]`.
Both scoped directives apply to nested items. An inner directive such as `#![rustfmt::skip::macros(html)]` applies to its whole scope.

## Settings

`Options::new` gives the rustfmt defaults for one style edition.

| rustfmt setting | `Options` field | Values |
| --- | --- | --- |
| `style_edition` | `style_edition` | `2021`, `2024` |
| `max_width` | `width` | 10 through 250. Default 100. |
| `use_small_heuristics` | `width` | `"Default"`, `"Max"`, `"Off"` |
| `newline_style` | `newline_style` | `"Auto"`, `"Unix"`, `"Windows"`. The caller resolves `"Native"`. |

```rust
use rsc_fmt::{Heuristics, Options, StyleEdition, Width};

let width = Width::new(120, Heuristics::Default).expect("supported width");
let options = Options { width, ..Options::new(StyleEdition::E2024) };
```

`"Default"` gives a call, an array and a chain 60 columns, an attribute 70, a record 18, a variant 35 and a one-line `if` or `let`-`else` 50. Above 100 columns each width grows with `max_width / 100`, as in rustfmt's [`WidthHeuristics`](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/config/options.rs#L329).
`"Max"` gives each row the whole line. `"Off"` keeps only the line limit. Indentation is four spaces.
A project that sets one row width alone, such as `fn_call_width`, needs the reference formatter.

## Line ends

The first line end of a file selects its style, as rustfmt documents for `newline_style = "Auto"`. Each line end between tokens gets that style. A line end inside a string or comment keeps its bytes. A file without a line end gets `\n`.
Pinned rustfmt does not follow its documentation. It writes `\n` at each line end of a file that it edits, also inside strings.

| Source | Native | Pinned rustfmt |
| --- | --- | --- |
| Formatted, each line end `\r\n` | Unchanged | Unchanged |
| Needs an edit, first line end `\r\n` | `\r\n` between tokens | `\n` everywhere |
| Formatted, mixed line ends between tokens | The first style | Unchanged |

Pinned rustfmt accepts each native result. The package comparison found the formatted `\r\n` case in 136 files of seven packages.

## Differences from rustfmt

The reference is pinned rustfmt `nightly-2026-12-05` with default settings. A difference below is deliberate. The comparisons report it as `correction` or `rustfmt accepts`, never as a match.

### When rustfmt leaves a statement unformatted

Rustfmt returns a statement unchanged when it finds no layout inside the line limit ([issue 3863](https://github.com/rust-lang/rustfmt/issues/3863)). Such a statement can hold rows of any width.
The formatter writes its own layout only when it has fewer columns past the limit than the source. An equal count keeps the source.
Two reviewed kinds take the layout on a tie: a match with a comment before an arrow ([example](../../crates/rsc-fmt/tests/fixtures/control-layout/commented-arrows-default.rs)), and a method after a macro whose literal reaches the limit ([example](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-receiver-ties-default.rs)).

- A [method with a long literal](../../crates/rsc-fmt/tests/fixtures/method-literal/2024.rs): rustfmt keeps a row of 234 columns; the native layout leaves only a string of 113.
- A [raw string argument](../../crates/rsc-fmt/tests/fixtures/macro-wrap/raw-retained-default.rs) gets its own row of 121 columns instead of a row of 138.
- A [block receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/wide-block-receiver-default.rs) such as `async { .. }.fuse()` is formatted even when one long line inside it stops rustfmt.
- A [comment before the semicolon](../../crates/rsc-fmt/tests/fixtures/statement-layout/semicolon-comments-default.rs) gets the same count. Rustfmt deletes that comment from a type alias, a module declaration and a tuple struct. The formatter keeps it.
- An item or implementation whose type cannot fit keeps its source, as in rustfmt.

A `const` block argument can print 101 columns in both tools: rustfmt measures it without `const `. A method call with that argument stays at 114 columns in rustfmt. The formatter moves the argument below the method.

### Stable output when the reference changes twice

The formatter reaches the stable layout in one pass. Where rustfmt needs two passes, the second pass is the approved target:
the `image` 0.25.10 [PNM decoder return](../../crates/rsc-fmt/tests/fixtures/return-width), a [nested `return Err(..)`](../../crates/rsc-fmt/tests/fixtures/return-receiver), a [callback in 13 nested blocks](../../crates/rsc-fmt/tests/fixtures/callback-width/stable.rs) and three [async calls](../../crates/rsc-fmt/tests/fixtures/async-assignment).
`cargo xtask compare-fmt` checks the exact source and both reference outputs for each approved input. A change to the source cancels the approval.

After the last match arm, rustfmt removes the comma of `0 => {},` in one pass and moves a separate comment onto that arm in the next. The formatter removes the comma and keeps the comment on its own row, because such a comment often holds a disabled arm.

### Macro input

A macro can read its tokens before expansion, so the formatter keeps each token and each pair of joint punctuation in a macro call, as in `p!(((x)))` or `vec![1,-2]`. A gap that only `stringify!` shows is layout, as in rustfmt.

- A macro group whose elements parse as expressions gets the layout of a call, or of an array for brackets, at the column of the macro. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expression-groups.rs)
- A group whose source rows start at multiples of four columns keeps those rows. Other source rows, such as two-space indentation, get the layout of a call.
- Numeric tokens such as `1 . 0` stay separate: the literal `1.0` can select another arm.
- A group that holds no expression keeps its source, as in `arg!(-c --config <FILE> "...")` or a `quote!` interpolation.
- A tracing argument such as `?kind` is formatted as a borrow of the same width. `%kind` and `?self.kind` keep their source, as in rustfmt.
- A chain in a macro starts no row inside a joint `?.`. Pinned rustfmt splits it, which changes what `stringify!` returns ([compiler test](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs)).
- Rustfmt can add a comma inside `vec!` when a tuple wraps. The formatter keeps the input: a local `vec!` can reject that comma ([compiler test](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs)).
- A multiline string in a macro argument keeps its indentation ([issue 2973](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2973.rs)): `stringify!` returns 30 bytes before and 37 after rustfmt.
- In `macro_rules!`, the formatter wraps calls and lays out a one-row expansion block. It replaces each `$name` with an identifier of the same width and restores it. A definition keeps its source when a rewritten expansion row would pass the limit.

An attribute macro can read its whole item, and a derive can read its fields. The formatter works from syntax and cannot resolve the macro behind a name, so it checks a changed item against its original tokens:

- Punctuation spacing returns to the source. A statement whose rewrite changes a token or a delimiter keeps its spelling.
- The rest of the item keeps the layout only if the item then has fewer columns past the limit. Formatted code therefore keeps such an item.
- Built-in attributes such as `inline` or `track_caller` read nothing. The standard `#[test]` and `#[bench]` read only the signature, unless a `use` or a `macro_rules!` in the file binds the name. `#[tokio::test]` and `#[test(flavor)]` are protected.
- A long `derive` gets rustfmt's vertical layout and final comma only when no other macro can read its list. `#[error("missing",)]` keeps its comma, which rustfmt removes.
- A block documentation comment keeps its text, because a derive receives it as a string.

[Attribute compiler examples](../../crates/rsc-fmt/tests/fixtures/attribute-input) · [Attribute contract tests](../../crates/rsc-fmt/tests/contracts.rs)

### When rustfmt changes program behavior

Where the same compiler gives another result after rustfmt, the formatter keeps the meaning. Each correction has a reproducer, the pinned reference and an independent target. The [fixture record](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#compiler-evidence-for-preserved-targets) lists them. `cargo xtask test -p rsc-fmt --test attribute_macros` runs the compiler examples.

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

The source returns `1`. Rustfmt wraps the tuple and adds a comma, so the program returns `2`. The formatter keeps `1`. The macro matches the tuple of [fixture 1468](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-1468.rs).

#### An import changes which function runs

Rustfmt removes `::self` from `use parser::token::self;`. The import then also brings in the function `parser::token`, which takes precedence over a glob import: the program returns `2` instead of `1` ([rustfmt #7138](https://github.com/rust-lang/rustfmt/issues/7138)).

#### Formatting must preserve visibility and invalid imports

Rustfmt removes `pub` from an associated type in [issue 5027](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_5027.rs), which an attribute can read. It deletes the first of three invalid imports in [issue 6558](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_6558.rs), which can turn a failed build into a passing one. The formatter keeps both.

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
- A `//~^` diagnostic marker stays on its own row: it refers to the previous line ([Bevy derive tests](../../crates/rsc-fmt/tests/fixtures/bevy-derive/README.md)).
- A comment between a module name and its brace, inside an import name, or after a final import stays. Rustfmt deletes it.
- Two spaces at the end of a `///` line stay: they can mark a Markdown line break.
- After an item with an attribute row, a trailing comment group starts again ([example](../../crates/rsc-fmt/tests/fixtures/statement-layout/comment-groups-default.rs)).
- A comment in a sorted import group reaches its stable position in one pass. Rustfmt needs two.
- `unsafe // before\n{ /* after */ \n}` keeps both comments. Pinned rustfmt fails with `left behind trailing whitespace`.
- Style 2024 keeps multiline strings in blocks of commented-out code ([examples](../../crates/rsc-fmt/tests/fixtures/block-indentation)).

### When rustfmt produces invalid Rust

#### Empty type arguments before a comparison or shift

Rustfmt turns `x as i32<> < 0` into `x as i32 < 0`, which the compiler rejects ([rustfmt #4621](https://github.com/rust-lang/rustfmt/issues/4621)); the same holds for `<<`. The formatter keeps `<>` before `<` and `<<`.

- Rustfmt can write a second comma after a match arm comment, as in `0 => x,\n/* default */,` ([#6373](https://github.com/rust-lang/rustfmt/issues/6373), [#6759](https://github.com/rust-lang/rustfmt/issues/6759), [#5784](https://github.com/rust-lang/rustfmt/issues/5784), [#7133](https://github.com/rust-lang/rustfmt/issues/7133)). The formatter keeps one comma ([examples](../../crates/rsc-fmt/tests/fixtures/arm-comment-comma/default.rs)).
- Rustfmt puts `};` after a line comment in `use library::{a /*a*/, // note\n};`. The formatter puts the brace on its own row.

### Tree comparison

The qualification compares grammatical roles, token spellings and documentation comments. It ignores ordinary trivia and checks macro delimiters, spacing and literals separately. These spelling changes outside macros are equal:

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
| Tuple fields | Style 2021 separates adjacent numeric fields with a space; style 2024 joins them. |
| Empty generics, binders and `where` | Empty parameter lists, `for<>` before a trait path in a `where` clause, a `where` without predicates. |
| Empty statements | A lone semicolon; a final semicolon after a jump. |
| ABI and shebang | An implicit C ABI and explicit `extern "C"`; trailing spaces of a shebang line. |

## Fix a layout difference

1. Reduce the file to the smallest example that still differs.
2. Record both passes of pinned rustfmt in each style. A new disagreement needs the owner.
3. Add the example to a [contract test](../../crates/rsc-fmt/tests/contracts.rs). Its source must be a pinned rustfmt fixed point.
4. Change the function that decides. Check both sides of the width limit, and the one-row and wrapped spellings.
5. Run `cargo xtask test -p rsc-fmt`. Check the corpus and crates.io comparisons for lost matches.

## Qualification

1. `cargo xtask test -p rsc-fmt --test conformance` compares both default styles with every pinned fixture ([provenance](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md)).
2. `cargo xtask test -p rsc-fmt --test contracts` runs the regressions and replays the fuzz corpus. `cargo xtask fuzz formatter --build` builds the fuzz target.
3. `cargo xtask compare-fmt --manifest FILE --capture DIR` runs pinned rustfmt twice on isolated copies and saves sources, references, tool identities and checksums. A manifest row is an edition, a tab and a path. `--replay` repeats the comparison offline without rustfmt.
4. `cargo xtask compare-fmt --manifest FILE --review CHANNEL DIR` saves an installed toolchain's behavior. `--against` compares two reviews offline. Only the owner changes the pin.
5. The **Formatter comparison** workflow (`.github/workflows/formatter.yml`) runs the comparison on `all`, `top:N` or named crates.io packages. Locally: `python3 -B .github/formatter.py local semver,itoa`.

| Outcome | Meaning |
| --- | --- |
| `exact` | The native output equals the reference. |
| `correction` | The native output equals an approved target. |
| `rustfmt accepts` | Rustfmt returns the native output unchanged. It needs a reason in this guide. |
| `rustfmt edits` | Rustfmt changes the native output. This is a defect. |

A declined, unstable or `structure` row (changed tree or macro token) fails a report.
