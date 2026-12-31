# Differences from rustfmt

`sr fmt` and the library `rsc-fmt` write the layout of rustfmt 1.12.0, except in the cases of this page.

The examples use rustfmt from the [pinned toolchain](../../../rust-toolchain.toml) with default settings.
[Settings of rsc-fmt](settings.md) has the differences of single options, such as `imports_granularity`.
The [comparison](../formatter.md#qualification) separates a layout that rustfmt accepts from a layout that it edits.

## When rustfmt leaves a statement unformatted

Rustfmt keeps the source of a statement, item or header that cannot fit the line limit ([issue 3863](https://github.com/rust-lang/rustfmt/issues/3863)).
The formatter gives it the layout of the same statement with a shorter string or name. So the length of one string moves no other row.
Neat code that fits stays when a row of its layout does not fit. In neat code, each row starts at a multiple of `tab_spaces`.
Inside a chain, a macro call or a value behind `=`, each statement that fits stays then.

- A [method with a long literal](../../../crates/rsc-fmt/tests/fixtures/method-literal/2024.rs) occupies 234 columns in rustfmt. The formatter splits it, and only the 113-column string exceeds the limit.
- A [raw string argument](../../../crates/rsc-fmt/tests/fixtures/macro-wrap/raw-retained-default.rs) gets its own row of 121 columns instead of a row of 138.
- Rustfmt does not count some columns, such as a comma that a macro keeps or the `)` behind an argument, and then keeps the statement. The formatter counts them.
- The types of a method, such as `parse::<A, B>()`, get a row each when they do not fit on one row. Rustfmt has no such layout.
- A long row inside a string does not decide the layout around the string, because no layout can change that row. `write_str(&formatdoc! {r#"` stays on one row, as rustfmt writes it when each row of the string is short.
- A [block receiver](../../../crates/rsc-fmt/tests/fixtures/chain-width/wide-block-receiver-default.rs) such as `async { .. }.fuse()` is formatted even when one long line inside it stops rustfmt.
- A comment [between two parts](#a-comment-between-two-parts-of-the-code) of a statement does not stop its layout.
- No row ends with a space. Rustfmt leaves one between `pub(in crate::m)` and a type that moves to the next row, and reports `left behind trailing whitespace`.
- One space follows the visibility of a tuple field behind an [attribute](../../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/struct_field_doc_comment.rs). Rustfmt writes `pub  u64`.
- The `{` of a function stays at its indent. Rustfmt writes it at column 0 behind a where clause with a long row, and moves an empty `where` from its own row to column 0.

Rows that keep their source move as one block with their first row and lose the spaces at their ends.
Rustfmt moves only the first row.

An attribute with an expression in its arguments, such as `#[arg(default_value_t = port())]`, keeps its row breaks in both tools.
Rustfmt also keeps the spaces in front of its rows. The formatter gives each row the indentation of its open brackets.

When such an attribute is one row past the limit, each argument of a list that does not fit starts a row ([issue 3781](https://github.com/rust-lang/rustfmt/issues/3781)).
The row stays when it has a `<` or a `|`, because its commas can belong to a type or to a closure.

## When rustfmt measures a row from the wrong column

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

Rustfmt edits the row of the formatter in each case, so the [comparison](../formatter.md#qualification) reports `rustfmt edits` for such a file. [Contract tests](../../../crates/rsc-fmt/tests/contracts.rs)

## Stable output when the reference changes twice

One call returns the layout that rustfmt writes on its second pass. `compare-fmt` uses that pass as its target.
Examples are the `image` 0.25.10 [PNM decoder](../../../crates/rsc-fmt/tests/fixtures/return-width), a [nested `return Err(..)`](../../../crates/rsc-fmt/tests/fixtures/return-receiver) and a [nested callback](../../../crates/rsc-fmt/tests/fixtures/callback-width/stable.rs).

After the last match arm, rustfmt removes the comma of `0 => {},` in one pass and moves a separate comment onto that arm in the next. The formatter removes the comma and keeps the comment on its own row, because such a comment often holds a disabled arm.

## Macro input

A macro can read each token of its input. The formatter gives a macro call rustfmt's layout but keeps its tokens, their order and their joint punctuation.
Rustfmt changes `p!(((x)))` to `p!((x))`. A gap that only `stringify!` shows counts as layout, so `p!(1,-2)` becomes `p!(1, -2)`.

- The input of a standard macro such as `assert!`, `format!`, or `matches!` is ordinary Rust, unless the file binds the name. A direct `stringify!` keeps its source.
- A parent module can define `vec!`. For a bare call, the formatter keeps the delimiters and any trailing comma. It never adds one.
- A list that wraps gets no new comma. Rustfmt adds one inside a block or `vec!`, which another macro can reject.
- `1 . 0` becomes `1 .0`. Rustfmt writes the literal `1.0`, which can select another arm.
- A group that holds no expression keeps its source, as in `arg!(-c --config <FILE> "...")` or a `quote!` interpolation. A tracing argument such as `?kind` permits the layout. `%kind` and `?self.kind` keep the source, as in rustfmt.
- A multiline string keeps its indentation. In [issue 2973](../../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2973.rs), `stringify!` returns 30 bytes before rustfmt and 37 after.
- A `macro_rules!` body is ordinary Rust, except inside a call of another macro. `{ $name }` keeps its braces unless the matcher declares `$name` as an expression, literal, name, path or block.
- Code in a branch of the standard `cfg_select!` is ordinary Rust. The braces and commas of the branches stay.
- An attribute in front of the block of such a branch has its own row, as in a `match`. Rustfmt writes `_ => {#[a]`.
- `lazy_static!(..);` keeps its parentheses. Rustfmt writes braces, and the compiler rejects the semicolon behind them.

An item with an attribute macro or a derive gets the layout of rustfmt. Such a macro receives the tokens of the item.
It can therefore see each change in the [tree comparison](../formatter.md#tree-comparison), such as a new last comma. Rustfmt makes the same changes.
`#[rustfmt::skip]` keeps the tokens of an item.

## When rustfmt changes program behavior

The [pinned examples](../../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#compiler-evidence-for-preserved-targets) name the observable difference of each correction.

### A comma selects a different macro arm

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

The macro returns `1` for the tuple in [fixture 1468](../../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-1468.rs).
Rustfmt wraps the tuple and adds a comma, selecting the arm that returns `2`.

### An import changes which function runs

Removing `::self` from `use parser::token::self;` also imports the function `parser::token`.
It takes precedence over a glob import and changes the result from `1` to `2` ([rustfmt #7138](https://github.com/rust-lang/rustfmt/issues/7138)).

### Formatting must preserve visibility and invalid imports

Rustfmt deletes the `pub` of an [associated type](../../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_5027.rs) and of a [constant block](../../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/const-block-items.rs). An attribute macro can read the word.
Deleting an [invalid import](../../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_6558.rs) can hide a build error. The formatter keeps all three.

### Other compiler examples

| Input | Rustfmt changes | The formatter keeps |
| --- | --- | --- |
| An item followed by another macro token ([#4375](https://github.com/rust-lang/rustfmt/issues/4375), [#6496](https://github.com/rust-lang/rustfmt/issues/6496)) | adds a comma at the boundary | the boundary |
| A comma between comments in a macro ([#6797](https://github.com/rust-lang/rustfmt/issues/6797)) | the comma count | one comma |
| `for<> T` in a macro ([#5316](https://github.com/rust-lang/rustfmt/issues/5316)) | removes `for<>` | `for<>` |
| A raw string with a backslash before a newline ([#7302](https://github.com/rust-lang/rustfmt/issues/7302)) | its spaces | its spaces |
| A `cfg_select!` that the file defines | the strings its branches produce | the source |
| Branch braces inside `cfg_select!` ([edge cases](../../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/style-2024/cfg_select/cfg_select_edge_cases.rs)) | `_ => { x }` to `_ => x,` | the braces and commas |
| `where` without predicates ([style 2024](../../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/where-clause/empty-where-ret-ty-style-edition-2024.rs)) | removes the keyword | the keyword |
| `Foo< >` in a macro ([7136](../../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_7136.rs)) | joins the two marks | the gap |

### Removing an empty statement can break a build

Rustfmt removes the semicolon that a macro expands to ([issue 5730](../../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_5730.rs)). A caller with `#[expect(redundant_semicolons)]` under `#![deny(unfulfilled_lint_expectations)]` then fails to compile. The formatter keeps the statement.

### Empty imports can fulfill a lint expectation

Rustfmt removes `use std::{};` ([issue 2256](../../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2256.rs)). Under `#![expect(unused_imports)]` and `#![deny(unfulfilled_lint_expectations)]` the crate then fails. The formatter keeps the empty imports.

### A child module can export a macro to later siblings

Rustfmt sorts [module declarations](../../../crates/rsc-fmt/tests/fixtures/rustfmt/source/configs/reorder_modules/true.rs). With `#![macro_use]` children that define the same macro, the constants change from `[1, 2]` to `[2, 1]`. The formatter keeps the order.

### Joining an `else if` can break a Clippy expectation

Both tools join `} else\n    if b {`. Under `#[expect(clippy::suspicious_else_formatting)]` and `#![deny(unfulfilled_lint_expectations)]` the joined file fails. Shared edits with the linter must account for the expectation first. The formatter follows the parsed operation in `x =- y` (`x = -y`).

## A comment between two parts of the code

Rustfmt keeps the source of a complete statement, expression or `match` when it has no place for one comment inside.
The formatter keeps the comment at its part and lays out the code around it ([examples](../../../crates/rsc-fmt/tests/fixtures/issues.toml)).

| Comment | Place |
| --- | --- |
| Between `pub` and an item keyword, or between a keyword and its name | Between the same two words. A line comment starts the next word on a new row. |
| Between trait bounds or behind the last parameter of a closure | With the bound or parameter. The closing `\|` of a closure starts a row after a line comment. |
| Between two operands or two alternatives of a pattern, or behind the `..` of a pattern | On the row of its part, or on its own row in front of the next part |
| Beside the `:` of a parameter, a field, a constant or a static | There. The type behind a line comment starts a row one level deeper. A line comment in front of the `:` goes behind it, or above the parameter. |
| In front of a value or of the body of a closure | In front of it. Behind a line comment, a value starts its own row, and a body gets braces. |
| [In front of the semicolon](../../../crates/rsc-fmt/tests/fixtures/statement-layout/semicolon-comments-default.rs) of a statement or a constant | There. A line comment on the row of the value goes behind the semicolon. |
| In front of the semicolon of an alias or an associated type | There. A line comment goes in front of the type. |
| In front of the last `?` of a chain | Above the call |
| Alone between two parentheses, brackets or braces | There. `chain_width` does not apply to a chain with such a call, because rustfmt keeps its rows. |
| At another place, such as `<A as /* c */ B>::d` | In front of the expression, the type or the pattern that holds both parts |

The later rows of a block comment behind code start in the column of its first row. Between two operands, such a comment has its own row.

Rustfmt deletes a comment in front of the type of a field, an alias or a return value, and in front of the semicolon of an alias, a module or a tuple struct.
The formatter keeps it.

The source stays around a comment inside the header of an item or in the name of a macro call. It also stays around a line comment behind the last parameter of a closure.
A statement with a comment of the last row in the table keeps its source when the layout has a longer row.

## Comment preservation

- A comment on its own row after the last match arm stays there ([issues 3532 and 4037](../../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#comment-preservation)). A comment between `macro_rules` and `!` stays (issue 6985).
- A `//~^` marker stays on its own row because it refers to the previous line ([Bevy derive tests](https://github.com/bevyengine/bevy/tree/b56fc29d3016e641754765244b5ba3f9cc504671/crates/bevy_derive/compile_fail/tests)).
- A comment between a module name and its brace, inside an import name, alone in the braces of an import, or after a final import stays. Rustfmt deletes it.
- A comment behind an import moves with it. Rustfmt leaves the comment of the last import, so another import gets it.
- The semicolon in `// one\n; // two` stays. Rustfmt removes it and joins both comments on one row.
- Two trailing spaces in a `///` comment can mark a Markdown line break. The formatter keeps them.
- A block documentation comment moves with its item. It keeps its rows when rustdoc would show another text, such as a paragraph instead of an example. Rustfmt moves the rows in each case.
- A row of script frontmatter keeps the spaces at its end, because a TOML string can hold them. Rustfmt removes them.
- `unsafe // before\n{ /* after */ \n}` keeps both comments, and the first one goes above the block. Pinned rustfmt fails with `left behind trailing whitespace`.
- Style 2024 keeps multiline strings in blocks of commented-out code ([examples](../../../crates/rsc-fmt/tests/fixtures/block-indentation)).

## When rustfmt produces invalid Rust

### Empty type arguments before a comparison or shift

The formatter keeps `<>` before `<` and `<<`. Without it, the compiler rejects `x as i32 < 0` ([rustfmt #4621](https://github.com/rust-lang/rustfmt/issues/4621)).

### Comments before punctuation

- Rustfmt can write a second comma after a match arm comment, as in `0 => x,\n/* default */,` ([#6373](https://github.com/rust-lang/rustfmt/issues/6373), [#6759](https://github.com/rust-lang/rustfmt/issues/6759), [#5784](https://github.com/rust-lang/rustfmt/issues/5784), [#7133](https://github.com/rust-lang/rustfmt/issues/7133)). The formatter keeps one comma, and a comment on its own row goes behind it ([examples](../../../crates/rsc-fmt/tests/fixtures/arm-comment-comma/default.rs)).
- Rustfmt writes the comma twice in `A => b, /* c */ _ => d` when both arms share a row. The formatter keeps one comma, and `/* c */` starts the next row.
- Rustfmt puts `};` after a line comment in `use library::{a /*a*/, // note\n};`. The formatter puts the brace on its own row.
- Rustfmt writes a second semicolon in `use a::b // one\n; // two` in front of another import. It deletes the first comment of the last import. The formatter puts both comments behind the semicolon, each on its own row.
- Rustfmt puts the semicolon of `struct A // one\n;` into the comment. The formatter keeps the source.
- Rustfmt moves `use d;` into the line comment of `#[a] /* b */ // c\nuse d;`. The formatter keeps two rows.
- Rustfmt writes a second colon in `const N /* a */: u8 = 1;`. The formatter keeps one colon.
- Rustfmt adds a comma inside the last comment of `impl<A> B for C<A> where A: B // a\n// b\n{}`, one more in each run. The formatter puts one comma behind the bound.

### A pattern with a leading bar

Rustfmt reads `matches!(x, | A | B)` as a closure. When the row is too long, it puts braces around `B`. The formatter keeps the pattern.

### Tokens that rustfmt deletes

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

### A new block that splits an expression

Rustfmt puts a closure body or an arm on its own rows between new braces, also `{}().next(f)` and `a! {} || b`.
In a block, `{}` ends a statement, so the rest becomes another expression. The formatter adds no braces around such a body.
A body that is too long for one row takes several rows behind the bars of the closure.

### The value of a loop statement

Rustfmt removes the semicolon of `loop { break 5 };` in the middle of a block, so the value no longer matches the type `()`. The formatter keeps it.

## Line ends

With `newline_style = "Auto"`, the default, the first line end between two tokens sets the style. A file without a line end gets `\n`.
Line ends inside strings and comments keep their bytes.

| Source | Formatter | Rustfmt |
| --- | --- | --- |
| Formatted, each line end `\r\n` | Unchanged | Unchanged |
| Needs an edit, first line end `\r\n` | `\r\n` between tokens | `\n` everywhere |
| Formatted, mixed line ends between tokens | The first style | Unchanged |

Rustfmt accepts each result of the formatter.
