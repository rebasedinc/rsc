# Format Rust code with rsc-fmt

`rsc-fmt` formats a tree from `rsc-syntax` with the default rustfmt layout of style edition 2021 or 2024. Subrosa runs it for `sr fmt`.
It matches pinned rustfmt where rustfmt is correct. Each place where it writes another result has a section in this guide.

1. Parse the complete source file with `rsc_syntax::parse` and the edition of its crate.
2. Call `rsc_fmt::format` with the borrowed tree and the [`Options`](#settings).
3. Keep the original file if the formatter returns an error.

```rust
use rsc_fmt::{Options, StyleEdition, format};
use rsc_syntax::{Edition, parse};

let tree = parse(b"fn answer()->i32{42}", Edition::E2021);
let options = Options::new(StyleEdition::E2024);
let bytes = format(&tree, options).expect("supported layout");
assert_eq!(&*bytes, b"fn answer() -> i32 {\n    42\n}\n");
```

An unchanged result borrows the source bytes. A changed result is stable: formatting it again returns it unchanged.
The result keeps the syntax tree, each comment and each macro token. The [tree comparison](#tree-comparison) gives the rules.
`FormatError::Syntax` carries the first rejecting diagnostic and its byte range. `FormatError::Unqualified` names a range without a layout.
Either error discards the whole result. The formatter does no file I/O. It keeps the frontmatter of a Rust script.

`#[rustfmt::skip]` protects the item, statement, or field that carries it. The formatter reads the directive from its parsed attribute path.
It treats the word `skip` in a documentation comment as text.
`#[rustfmt::skip::macros(html)]` preserves the input to `html!` inside the annotated item.
`#[rustfmt::skip::attributes(flags)]` protects `#[flags(...)]` even when the directive follows it.
Both directives apply to nested items. A sibling outside the scope uses its own formatting rules.
An inner directive such as `#![rustfmt::skip::macros(html)]` applies throughout its enclosing scope.

## Settings

`Options` holds the rustfmt settings that the formatter supports. `Options::new` gives the rustfmt defaults for one style edition.

| rustfmt setting | `Options` field | Values |
| --- | --- | --- |
| `style_edition` | `style_edition` | `2021` and `2024` |
| `max_width` | `width` | 10 through 250 columns. The default is 100. |
| `use_small_heuristics` | `width` | `"Default"`, `"Max"` and `"Off"` |
| `newline_style` | `newline_style` | `"Auto"`, `"Unix"` and `"Windows"`. The caller resolves `"Native"` for its platform. |

```rust
use rsc_fmt::{Heuristics, Options, StyleEdition, Width};

let width = Width::new(120, Heuristics::Default).expect("supported width");
let options = Options { width, ..Options::new(StyleEdition::E2024) };
```

`Width::new` returns `None` outside 10 through 250 columns. The layout stores a measured width in one byte. The limit keeps each sum of a width and its punctuation inside that byte.

The layout derives each row width from `Width` once per file, as rustfmt does in [`WidthHeuristics`](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/config/options.rs#L329).
`"Default"` gives a call, an array and a chain 60 columns, an attribute 70, a record 18, a variant 35 and a one-line `if` or `let`-`else` 50.
Above 100 columns, each width grows with `max_width / 100`, rounded to a tenth. At 120 columns a call gets 72 columns.
`"Max"` gives each row the whole line. `"Off"` keeps only the line limit.

Rustfmt can also set one row width alone, such as `fn_call_width`. Its heuristics always give a call, an array and a chain one value, so the formatter keeps one value for the three.
A project that sets one row width alone needs the reference formatter. The formatter keeps `tab_spaces = 4` and spaces for indentation.

## Line ends

The first line end of a file selects the style of the file. Each line end between two tokens of the result has that style.
This is the behavior that rustfmt documents for its default `newline_style = "Auto"`: it detects the style for each file and converts mixed line ends to the first style that it finds.
A line end inside a string or a comment keeps its bytes, as each token does. The formatter never changes the spelling of a token.
For example, the tests of `indoc` 2.0.8 hold strings with `\r\n` in files with `\n` line ends. Those strings stay as they are.
A file without a line end gets `\n`.
`NewlineStyle::Unix` and `NewlineStyle::Windows` select `\n` or `\r\n` between tokens instead. A token still keeps its bytes.

Pinned rustfmt does not follow its documentation. It reads the style from text in which the compiler already replaced each `\r\n`, so it never finds the `\r\n` style.
It writes `\n` at each line end of a file that it edits, also inside a string. It leaves a formatted file with `\r\n` line ends unchanged, because it compares its result with the source after the same replacement.
It also leaves a formatted file with mixed line ends unchanged.

| Source | Native formatter | Pinned rustfmt |
| --- | --- | --- |
| Formatted, each line end `\r\n` | Unchanged | Unchanged |
| Needs an edit, first line end `\r\n` | `\r\n` between tokens | `\n` at each line end |
| Needs an edit, first line end `\n`, later `\r\n` | `\n` between tokens | `\n` at each line end |
| Formatted, mixed line ends between tokens | The first style between tokens | Unchanged |
| Formatted, another style only inside a token | Unchanged | Unchanged |

A project with `\r\n` files therefore keeps its line ends when the native formatter edits a file. Pinned rustfmt accepts each native result without an edit.
The package comparison found the formatted case in 136 files of seven packages, such as `crossterm` 0.29.0.

## Unformatted input

Most project files are already formatted. An editor or an agent can also send code without line breaks.
The comparison mode `flat` measures such input. It joins the lines between the tokens of each project reference, and a line comment keeps its line end.
Pinned rustfmt formats the joined file twice. Its second result is the target.

The formatter does not decline a file because of one item. A statement or an item without a layout keeps its source, and the other code gets its layout.
The formatter returns an error only for a syntax error, for a range outside each item, or after eight such items.
For example, a one-row `macro_rules!` definition with a comment after it keeps its row. Rustfmt formats the rules of that definition.
A brace macro call and an item with `#[rustfmt::skip]` keep a row past the line limit, as rustfmt does. [Example](../../crates/rsc-fmt/tests/contracts.rs)

Some layout rules read the line breaks and spaces of their input. One pass on joined code can then write a layout that a second pass changes.
`rsc_fmt::format` therefore formats a changed output again, up to three more times, until it stops changing. One request gives a stable result.
An unchanged file needs no extra pass, because its result borrows the source. A changed file needs at least one extra pass.
Before this rule, a second pass changed 732 of 18,534 joined project profiles. After it, a second pass changes none.

Style 2021 aligns the rows of a trailing comment group at the column of the first comment. The formatter counts that column in display cells, as rustfmt does.
A wide character such as `日` takes two cells. Before this rule, a character of more than one byte made the formatter decline the file.

## When rustfmt leaves a statement unformatted

Rustfmt returns a whole statement unchanged when it finds no layout inside the line limit. [Rustfmt issue 3863](https://github.com/rust-lang/rustfmt/issues/3863) is open.
The statement can then hold unformatted text of any width. The native formatter detects these statements.
It writes its own layout when that layout has fewer columns past the line limit than the source has. Otherwise it keeps the source, as rustfmt does.
The count for the source starts at the indentation that the formatter gives the statement.
An equal count keeps the source. A preference alone does not change the launch style.
This includes a method with a multiline macro in an argument. The method cannot shorten a line inside the macro.
If that line exceeds the limit, the rule applies to the whole statement, including other calls in the closure.
[Style 2021](../../crates/rsc-fmt/tests/fixtures/macro-wrap/retained-caller-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/macro-wrap/retained-caller-2024.rs)

Two kinds of statement have one more rule. When the layout and the source both stay inside the line limit, the layout replaces the source.
The first kind is a match with a comment between a pattern or a guard and the arrow. Rustfmt returns the whole match unchanged, also when each arm is unformatted.
The native layout keeps the comment before the arrow and formats each arm. [Generated arms](../../crates/rsc-fmt/tests/fixtures/control-layout/commented-arrows.rs) · [Expected output](../../crates/rsc-fmt/tests/fixtures/control-layout/commented-arrows-default.rs)
The second kind is a method after a macro whose literal reaches the line limit. The method takes its own line, as pinned rustfmt writes it. [Expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-receiver-ties-default.rs)
Pinned rustfmt accepts each of these layouts without an edit.
When a method name leaves no room for its opening parenthesis, the formatter [splits the empty call](../../crates/rsc-fmt/tests/fixtures/chain-width/await-limit-default.rs). Rustfmt keeps that statement unchanged.
The rule does not apply to the other statements. Rustfmt accepts every layout of a statement that it returns unchanged, also a layout with a misplaced row.
Its acceptance is therefore no proof, and each kind needs a review of its layouts before it gets the rule.

In the [method examples](../../crates/rsc-fmt/tests/fixtures/method-literal/source.rs), rustfmt keeps one line of 234 columns in both styles.
The [native result](../../crates/rsc-fmt/tests/fixtures/method-literal/2024.rs) breaks the record and the callback in both styles. In that statement only a string of 113 columns stays past the limit.

Both styles of rustfmt keep the [138-column row](../../crates/rsc-fmt/tests/fixtures/macro-wrap/raw-retained.rs) of a raw string in a method argument.
The [native layout](../../crates/rsc-fmt/tests/fixtures/macro-wrap/raw-retained-default.rs) gives the string its own row of 121 columns. The short call stays on one row.
The pinned compiler produces the same output from both files in Rust 2021 and Rust 2024.
A [name that cannot fit](../../crates/rsc-fmt/tests/fixtures/chain-width/await-limit-default.rs) falls from 110 columns to 102.
A [jump with a macro receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/retained-macro-receiver.rs) falls from 143 columns to 110 in [style 2021](../../crates/rsc-fmt/tests/fixtures/chain-width/retained-macro-receiver-2021.rs) and to 105 in [style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/retained-macro-receiver-2024.rs).
A second pass returns the same bytes.

A comment before the semicolon also makes rustfmt return a binding, an expression statement or a constant with a value unchanged, at any width.
The native formatter keeps such a statement inside the line limit. Past the limit it applies the same count. [Examples](../../crates/rsc-fmt/tests/fixtures/statement-layout/semicolon-comments.rs) · [Expected output](../../crates/rsc-fmt/tests/fixtures/statement-layout/semicolon-comments-default.rs)
Rustfmt formats a macro statement and the other items with such a comment. It deletes the comment of a type alias, a module declaration and a tuple struct.
The native formatter formats these too and keeps each comment.

A block can start a method chain, as in `async { ... }.fuse()`. One long line inside that block makes rustfmt return the statement unchanged.
With `nightly-2026-12-05`, both default styles keep a line of 123 columns in the first statement of the [example](../../crates/rsc-fmt/tests/fixtures/chain-width/wide-block-receiver.rs).
The cause is a string of 129 columns in another statement of the same block.
The second statement is the control. It has no method after the block, and rustfmt wraps the same line.
The native formatter formats both statements in the same way. Only the string stays past the limit. [Expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/wide-block-receiver-default.rs)

These results differ from the pinned rustfmt bytes on purpose. Pinned rustfmt accepts each result without an edit, so a project can run both tools during a migration.
A project that changes from rustfmt sees a diff in such a statement once.
The [project comparison](#capture-and-replay-project-files) reports such a profile as `rustfmt accepts`. It is not a native defect.

One rule always keeps the source. It covers an item or an implementation whose type cannot fit.
The pinned rustfmt suite has such an item in `crash-on-enum-generics/issue_6571.rs`. Its target is the unchanged source.
When no layout fits, the formatter does not yet search for the layout with the fewest columns past the limit.
For example, `let value = (NAME);` stays on one line at 109 columns. A break after `=` needs 101 columns.

### Block arguments at the line limit

Both launch styles can print more than 100 columns for a block argument.
Pinned rustfmt measures a `const` block without the six columns of `const `.
One fallback for `async move` counts `async ` and omits the five columns of `move `.
A vertical argument ends with its comma. The closing parenthesis and any following `?` use the next line.

For example, use a 76-letter identifier in place of `name` in `run(1, const { read(name) });` inside a function.
The argument occupies 101 columns with indentation and its comma.
For a method call with the same argument, rustfmt returns the statement unchanged at 114 columns.
The native formatter moves the argument below the method, which leaves one column past the limit.
Both outputs remain stable. The formatter follows the pinned output for the function call.
The [contract tests](../../crates/rsc-fmt/tests/contracts.rs) cover both layouts.

## Stable output when the reference changes twice

A format request must preserve Rust meaning and reach its final layout in one pass.
The request itself formats a changed output again until it stops changing. See [unformatted input](#unformatted-input).
Use the reference bytes when they satisfy both conditions. Record each verified exception at the reference pin.

Rustfmt changes one return expression twice in the PNM decoder in `image` 0.25.10 under style 2024.
Its first pass adds a semicolon. Its second pass wraps the call. Its third pass keeps the same bytes.
The stable second output is the approved target. The native layout includes the terminating punctuation when it measures the call.
The compiler accepts the reduced source and both reference outputs. [Reduced regression](../../crates/rsc-fmt/tests/fixtures/return-width) · [Original decoder](https://github.com/image-rs/image/blob/76e57184f22772dad1138e96954e57945406b15e/src/codecs/pnm/decoder.rs)

Both styles also change a nested `return Err(String::from(...).into())` twice.
The first pass inserts the semicolon. Its width moves the break inside `String::from` on the second pass.
The third pass keeps that layout. The native formatter reserves the semicolon before it measures the receiver.
The source and both reference outputs produce the same error string. [Receiver example](../../crates/rsc-fmt/tests/fixtures/return-receiver)

Both styles also change a callback inside 13 nested `if` blocks twice.
On the first pass, rustfmt splits the receiver before `.icon_size` and `.on_click`.
On the second pass, it joins those methods and moves `cx.listener(` to the next line.
The third pass keeps that layout. The approved output aligns the inner method chain with its receiver to stay within 100 columns.
[Source](../../crates/rsc-fmt/tests/fixtures/callback-width/source.rs) · [First pass](../../crates/rsc-fmt/tests/fixtures/callback-width/first.rs) · [Stable output](../../crates/rsc-fmt/tests/fixtures/callback-width/stable.rs)

Both styles move three [async calls](../../crates/rsc-fmt/tests/fixtures/async-assignment) below the equals sign on pass two.
Their method names have 55, 56 and 57 characters.
The [first pass](../../crates/rsc-fmt/tests/fixtures/async-assignment/55-first.rs) splits the arguments of `map`.
The [stable layout](../../crates/rsc-fmt/tests/fixtures/async-assignment/55-stable.rs) keeps the callback header beside `map`.
Passes three and four keep that layout.
The formatter reaches it in one pass from the source or either reference layout.

The comparison checks the exact source and both reference outputs for each approved input.
A change to the source alone cancels the approval.
For example, an extra blank line can produce the same two reference outputs.
The comparison still reports a new reference conflict.

Both styles can change a comment after the final match arm twice.
For example, format this input with the default settings.

```rust
fn f() {
    match a {
        1 => {}
        0 => {},
        // note
    }
}
```

The first pass removes the comma after `0 => {}`. The comment stays on a separate line.
The second pass writes `0 => {} // note`. The third pass keeps that layout.
The native formatter removes the optional comma in one pass and keeps the comment on its own line.
A separate comment can contain a disabled arm. Moving the comment can make it appear to describe the preceding arm.
The formatter keeps a blank line before a separate comment. It also keeps a trailing comment beside the brace.
The [comment placement test](../../crates/rsc-fmt/tests/contracts.rs) checks both forms. These cases remain separate from exact rustfmt matches.

A caller can define `vec!` with separate rules for lists with and without a trailing comma.
Rustfmt adds a comma to the upstream array example. This selects a different rule.
The native formatter keeps the list on one line when it fits and a line break would change observable spacing. [Array example](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/configs/indent_style/block_array.rs)

Run `cargo xtask compare-fmt --manifest FILE` to compare project files under both styles.
Each manifest line contains the Rust language edition, a tab, and a file path.
The command runs the pinned rustfmt on isolated file copies.
It checks the approved decoder change and the exact receiver, callback and async examples.
Each approved result must stay stable on the third reference pass.
Any other second-pass difference fails qualification.

## Tree comparison

The comparison retains grammatical roles, token spellings, and documentation comments. It ignores ordinary trivia.
It checks a macro's delimiters, punctuation spacing, and literal spellings separately.

| Spelling change outside macros | Qualification rule |
| --- | --- |
| Imports | Expand grouped imports. Compare each binding with its attributes, visibility, absolute path, and alias. Keep empty groups visible. [Pinned import normalization](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/imports.rs#L554) |
| External crates | Compare adjacent plain `extern crate` declarations as a group. Keep every alias and duplicate. An attribute ends the group. [Pinned crate ordering](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/reorder.rs#L39) |
| Rust 2015 paths | A named import or restricted visibility can omit the initial `::`. Keep expression paths and later editions distinct. [Pinned imports](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/imports.rs#L445) · [Visibility](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/utils.rs#L54) |
| Parentheses | Ignore grouping around a single expression when its grammatical structure agrees. [Pinned parentheses layout](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/expr.rs#L1687) |
| Arm patterns | Omit the optional first pipe. Keep each alternative and guard. [Pinned pipe setting](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/matches.rs#L273) |
| Match arms | Compare each arm in order. Compare a single tail expression with or without the enclosing block and arm comma. [Pinned match arm layout](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/matches.rs#L342) |
| Commas | Compare list elements across optional trailing commas. Keep the comma that makes a one-element tuple. [Pinned list implementation](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/lists.rs) |
| Closure parameters | Permit the optional comma after the last parameter before the closing pipe. Preserve tuple arity inside each parameter. [Pinned closure layout](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/closures.rs#L319) |
| Closure bodies | An untyped closure can omit braces around one tail expression. Keep a statement semicolon and any required return-type braces. [Pinned closure logic](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/closures.rs#L60) |
| Tuple fields | Compare each numeric field in order. Style 2021 separates adjacent fields with a space. Style 2024 joins them. [Pinned field layout](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/chains.rs#L319) |
| Empty generic lists | Ignore empty item parameters and empty path arguments with their optional `::`. Keep precise captures. The next rule covers binders. [Item parameters](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/items.rs#L3026) · [Path arguments](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/types.rs#L551) |
| Empty trait binders | Inside a `where` clause, omit `for<>` directly before a trait path. Keep named parameters, predicate binders and comments. [Pinned trait formatter](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/types.rs#L753-L768) |
| Empty `where` clauses | Ignore the keyword only when the clause contains no predicate. [Declarations](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/items.rs#L3400) · [Functions](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/items.rs#L2783) |
| Empty statements | Ignore a statement that consists solely of a semicolon. Permit a final semicolon on a return, break, or continue statement. [Pinned statement visitor](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/visitor.rs#L190) · [Jump terminators](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/utils.rs#L341) |
| External ABI | Compare an implicit C ABI with an explicit `extern "C"`. [Pinned ABI option](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/Configurations.md#force_explicit_abi) |
| Shebang line | Ignore trailing spaces and tabs. Rustfmt removes them. |

## Macro compatibility

Removing parentheses from `p!(((x)))` can select a different `macro_rules!` arm.
Changing `a+-b` to `a + -b` can change the punctuation spacing visible to a procedural macro.
The native formatter preserves both token sequences while formatting the caller.
For supported comma-separated macro arguments, the formatter can break the line inside the macro call.
It keeps the original delimiters, literal spellings, and trailing comma. [Nested macro examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap)
A supported argument can hold a comparison, a shift, a cast, a `?`, a `&mut` borrow or a path type in a turbofish. [Examples](../../crates/rsc-fmt/tests/contracts.rs)
Rust rejects a second comparison without parentheses. A call such as `arg!(-c --config <FILE> "...")` therefore holds no expression, and the formatter keeps it as rustfmt does.
A `quote!` interpolation such as `#name` also keeps the call.

A long macro group on one row can hold a struct literal, a closure, an `if` or a method chain.
When each element is an expression and not each element is simple, rustfmt formats the group as the arguments of a function call, or as an array for brackets.
The formatter does the same with a layout of the parsed group at the column of the macro. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expression-groups.rs)
It keeps each token, the joint spacing of punctuation and the comma before each closing delimiter, as rustfmt does inside a macro.
The rule applies at the column of the macro. It includes [conditions, match arms and borrowed arguments](../../crates/rsc-fmt/tests/fixtures/macro-wrap/conditions-default.rs).
An `if` condition with a [rest pattern](../../crates/rsc-fmt/tests/fixtures/macro-wrap/rest-pattern-default.rs) can fit on one row below the binding.
A constructor call counts the rest once in its argument.
A closure in a macro keeps its braces when the chain splits. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/pattern-arguments-default.rs)
A [wide record after a binary operator](../../crates/rsc-fmt/tests/fixtures/macro-wrap/record-alternatives-default.rs) splits a list of several arguments. This includes pattern alternatives in a macro.
When a method follows a multiline record, [style 2021](../../crates/rsc-fmt/tests/fixtures/macro-wrap/record-receiver-2021.rs) can keep the record name beside the macro name.
[Style 2024](../../crates/rsc-fmt/tests/fixtures/macro-wrap/record-receiver-2024.rs) uses the same rule as a function call.
Rustfmt can move a value that fits on the next row. A chain that breaks on either row keeps the indentation of the binding.
For a call or a method chain after `=`, the formatter renders the statement with the value beside `=` and below it.
The value moves when it takes several rows beside `=` and one row below it, as in rustfmt. A row at the limit keeps the measured position. [Example](../../crates/rsc-fmt/tests/contracts.rs)
It also applies to the sole argument of a call and to the value of a vertical field. Rustfmt lets that macro overflow, as in `fold(vec![`. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/in-place-groups.rs)
A group that fits its row gets the same layout when its arguments pass the call width of 60 columns, as in `assert!(matches!(`.
The formatter counts display columns when it knows the width of each character. The Japanese long vowel mark `ー` takes [two columns](../../crates/rsc-fmt/tests/fixtures/macro-wrap/display-limit-default.rs).
If the width is unknown and the bytes fit, the argument reader keeps its measure.
Style 2021 can keep a [parenthesized argument](../../crates/rsc-fmt/tests/fixtures/macro-wrap/call-width.rs) or a [packed array](../../crates/rsc-fmt/tests/fixtures/macro-wrap/value-width-2021.rs) on that row.
When the macro is the sole argument of another call, the outer call also limits the argument width.
The call width applies on the opening line. A [statement in a closure body](../../crates/rsc-fmt/tests/fixtures/macro-wrap/closure-body-default.rs) gets the full width of its new line.
Even a short group can split at the 18-column field limit of a [record](../../crates/rsc-fmt/tests/fixtures/macro-wrap/value-width-2024.rs).
This includes a record inside a [nested macro](../../crates/rsc-fmt/tests/fixtures/macro-wrap/nested-pattern-default.rs).
If the nested macro contains a guard or `=>`, its caller can move the entire argument to a separate row.
If a method can rejoin its receiver, a bracketed macro argument uses the final column of the call.
In a call with several arguments, an [array with element attributes](../../crates/rsc-fmt/tests/fixtures/macro-wrap/array-attributes-default.rs) puts each argument on its own row.
A [multiline macro argument](../../crates/rsc-fmt/tests/fixtures/macro-wrap/multiline-caller-default.rs) also splits that list before the formatter decides whether to keep its last comma.
An attribute can read this comma.
A [line comment in a macro argument](../../crates/rsc-fmt/tests/fixtures/macro-wrap/commented-argument-default.rs) forces a break even when the formatter cannot measure the full list.
A sole array macro argument with a line comment stays beside its caller.
In `vec![value; count]`, a [multiline count](../../crates/rsc-fmt/tests/fixtures/macro-wrap/repeated-count-default.rs) can start below the semicolon. The count never takes a trailing comma.
Rustfmt reads a tracing argument such as `?kind` as a type, and formats the call. The formatter parses that argument as a borrow of the same width and gives back the `?`.
A call with `%kind` or `?self.kind` keeps its source, as in rustfmt. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/tracing-arguments.rs)
A line comment inside the group keeps its line end. A group whose source rows start at multiples of four columns keeps those rows.
Other source rows, such as two-space indentation, get the layout of a call. Rows inside a nested brace group do not count. [Example](../../crates/rsc-fmt/tests/contracts.rs)
The formatter keeps each token and each pair of joint punctuation. A macro matcher or `Punct::spacing` can read them.
A gap after other punctuation can change, as in rustfmt. Rust documents the spacing that `stringify!` and `TokenStream::to_string` print as unstable.
For example, `assert_eq!(a,"b")` becomes `assert_eq!(a, "b")`, and a long `vec![(a, b, c);n]` puts `n` on its own row.
`vec![1,-2]` keeps `,-`, because a procedural macro reads that comma as joint. [Example](../../crates/rsc-fmt/tests/contracts.rs)
A method chain in a macro argument starts no row inside `?.`, because that try is joint. Pinned rustfmt splits it.
A spaced `? .` can start a row there, as in rustfmt, but never becomes `?.`. [Example](../../crates/rsc-fmt/tests/contracts.rs)
A [trailing line comment](../../crates/rsc-fmt/tests/fixtures/macro-wrap/comment-margin-default.rs) can extend past the margin when the code before it fits.
Style 2021 reserves a column for the comma after the last argument, also when the macro has no comma there.
Both styles let a raw string argument exceed the margin. Byte strings and C strings must fit.
Style 2024 also permits an ordinary string that uses a backslash before each internal line end.
[Style 2021](../../crates/rsc-fmt/tests/fixtures/macro-wrap/literal-width-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/macro-wrap/literal-width-2024.rs)
A method on a macro with an overlong string can make rustfmt return the statement unchanged.
The formatter then keeps the source, unless its layout has fewer columns past the limit. [Example](../../crates/rsc-fmt/tests/fixtures/macro-wrap/continued-receiver.rs)
For a multiline closure argument, the formatter can wrap a condition at the indentation of the caller.
It keeps each token and joint pair, as in other macro arguments.
[Closure example](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/issue-3234.rs)
The formatter can put each `const`, `static` or `type` declaration on its own line. It keeps the spacing within each item.
In a `macro_rules!` definition, the formatter can wrap calls and sequences of calls joined by `&&` or `||`.
A short expression inside two pairs of braces can share the matcher line in [style 2024](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expansion-blocks-2024.rs).
[Style 2021](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expansion-blocks-2021.rs) puts the expression on a separate line.
For a [one-row definition](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expansion-statements.rs), the formatter can lay out a block of statements or items.
It replaces each `$name` in the expansion with a temporary identifier of the same width. It restores the original spelling after layout.
The [result](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expansion-statements-default.rs) keeps each matcher, token and gap between tokens. Only the whitespace inside a gap can change.
Repetitions and name collisions keep their original form. The block layout also needs each row to fit.
For a nested macro with parentheses, the block reader must recognize the arguments as expressions. Inputs such as `bindgen!(in $path)` keep their source.

Both default rustfmt styles change `#[error("missing",)]` to `#[error("missing")]`.
A derive macro can inspect the comma. The native formatter keeps it.
The comparison still counts this change as a byte difference.

For a single multiline method chain in a macro call, style 2021 can keep the receiver beside the opening parenthesis.
Style 2024 gives the chain its own line when the macro name with `!` has at least four characters. [Style 2021](../../crates/rsc-fmt/tests/fixtures/macro-wrap/assertions-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/macro-wrap/assertions-2024.rs)
The same rule applies to [brackets](../../crates/rsc-fmt/tests/fixtures/macro-wrap/bracket-chains-2024.rs). A plain array keeps the receiver beside the opening bracket.
A short chain can use one line. After a multiline receiver, a method aligns with the receiver's closing parenthesis.
[Chain examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/links.rs)

Pinned rustfmt can split `?.` in a long assertion. A macro named `assert` can forward that input to `stringify!`.
For example, the compiler returns `receiver.next()?.is_complete` before that split and `receiver.next()? .is_complete` after it.
The native formatter keeps the question mark and dot together when the source joins them.
The [compiler test](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs) checks the string length after formatting.

The formatter keeps the spelling inside `stringify!`. Any macro can forward its input there, including one imported as `vec!`.
Both pinned styles can add a trailing comma inside `vec!` when a long argument wraps inside a tuple.
The [compiler example](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs) defines a local `vec!` that requires another literal after every comma.
The compiler rejects both rustfmt outputs with `unexpected end of macro invocation`.
The native formatter keeps the tuple comma and leaves the macro input unchanged.

A comma before an operator such as `-` or `&` stays joint. Any other comma gets the space or line break of a call. [Compiler examples](../../crates/rsc-fmt/tests/fixtures/attribute-input)
The [built-in attributes](../../crates/rsc-fmt/tests/fixtures/attribute-layout/builtin-attributes-default.rs) `track_caller`, `windows_subsystem` and `macro_export` do not read the item as a procedural macro.
A qualified attribute with the same final name can do so. The formatter still protects the input of a macro definition.
An attribute macro can inspect its entire item. A derive macro can inspect all fields of its input type.
For a changed item with a possible procedural macro, the formatter checks the candidate against the tree's original tokens.
It restores observable punctuation spacing. When a rewrite changes a token or delimiter, the statement that holds it keeps its original spelling.
The rest of the item keeps its layout only if the item then has fewer columns past the line limit than its source. Otherwise the item keeps its source.
Formatted code therefore keeps such an item. Code without line breaks gets the layout, and only the changed statement stays on one row. [Example](../../crates/rsc-fmt/tests/contracts.rs)
The formatter works from syntax alone. It cannot resolve an attribute name to a particular macro.
The standard `#[test]` and `#[bench]` attributes read the signature of their function and no other token. Such a function gets its full layout.
A `use` item or a `macro_rules!` definition in the file can bind `test` or `bench` to another macro. The formatter then protects the function.
It also protects a function marked `#[tokio::test]` or `#[test(flavor)]`, because a procedural macro reads that item. [Example](../../crates/rsc-fmt/tests/contracts.rs)
A glob import or a definition in another file can bind the name too. The formatter cannot see that binding, and it formats the function as rustfmt does.
An inner attribute on a function can read its signature. An attribute on a statement or expression can read its operands.
The compiler tests cover these locations, conditional attributes, and derives. [Compiler examples](../../crates/rsc-fmt/tests/fixtures/attribute-input)
Rust passes a block documentation comment to a derive as a string. Changing the indentation before `*/` can change that string.
The formatter keeps the documentation text. Ordinary block comments use the selected style's indentation.
A long `derive` list with a final comma can share one indented line or use one line per name.
The formatter counts the full path when it fits a name beside a comment. [Derive examples](../../crates/rsc-fmt/tests/fixtures/attribute-layout/comments.rs)

Style 2024 preserves multiline strings in standalone blocks of commented-out code. [Block comment examples](../../crates/rsc-fmt/tests/fixtures/block-indentation)
The pinned compiler verifies these examples. A related upstream issue covers trailing commas in macro calls. [Related rustfmt issue](https://github.com/rust-lang/rustfmt/issues/1419)

In upstream issue 2973, pinned rustfmt changes the indentation inside a multiline string literal in a macro argument.
Under both styles, `stringify!` returns 30 bytes for the source and 37 bytes for the pinned output.
Both styles use the target that preserves the original literal. Every other output byte matches the pinned fixture. [Upstream fixture](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-2973.rs) · [Accepted target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2973.rs)

## When rustfmt changes program behavior

Correctness takes precedence when the same compiler gives different results after formatting.
Require a reproducer, the pinned reference bytes and an independent expected output for each correction.
A difference in line breaks alone still fails the comparison.
The [fixture record](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#compiler-evidence-for-preserved-targets) identifies each corrected target.
The examples below use `nightly-2026-12-05` with the default 2021 and 2024 styles.

### Formatting must preserve visibility and invalid imports

[Issue 5027](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_5027.rs) contains invalid items.
The pinned compiler rejects the original and both formatted files. The pinned formatter removes `pub` from the associated type in `impl Bar`.
The [native target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_5027.rs) restores just that keyword and the following space.

The [compiler example](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs) puts an attribute on that implementation.
The attribute reads the visibility and consumes the item before type checking.
Both rustfmt styles give the attribute a private type. Both native styles preserve the public type.
This example tests a valid macro input. It makes no claim that the original file builds.

[Issue 6558](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_6558.rs) has three imports that the compiler rejects.
Both pinned styles [delete the first import](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/issue_6558.rs).
The compiler then reports two errors. With `use self;` as the only item, the deletion turns a failed build into a successful one.
The native formatter keeps all three imports. An explicitly named import such as `use self as this;` still compiles.

### A caller can inspect a macro argument before expansion

The formatter cannot infer a macro's definition from its name. A caller can forward the arguments to `stringify!`.
The [compiler test](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs) checks the resulting strings and matches branch tokens directly.

| Input | Original and native | Pinned rustfmt |
| --- | --- | --- |
| [Conditional branch](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/cfg_select/control_brace_style_always_same_line.rs) | `_ => { x }` | `_ => x,` |
| [Import inside a branch](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/cfg_select/issue_7045.rs) | `IntoRawFd, FromRawFd` | `FromRawFd, IntoRawFd` |

A gap that only `stringify!` shows is layout, as in `T :: VALUE`, `(* s).a` or `Test{`. A macro argument gets the spacing of a call.
This also applies across source rows, in a type and in a horizontal list. A line end and the spaces that align a comment stay layout.
The formatter keeps the source of a group with a joint pair that the call spacing would split.

An attribute can also read a definition before expansion.
In [issue 3987](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-3987/format_macro_bodies_true.rs), rustfmt removes the second record's field comma.
In [issue 7056](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-7056.rs), it adds a rule separator.
The [attribute](../../crates/rsc-fmt/tests/fixtures/attribute-input/observe.rs) checks both punctuation marks in one definition.
In [issue 7136](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_7136.rs), seven definitions gain a separator.
An attribute on a caller also reads `Spacing::Joint` for `<` in `Foo<>` where `Foo< >` gave `Spacing::Alone`.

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

The local macro matches the tuple from [fixture 1468](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-1468.rs).
It discards the expressions, so the example needs no decoder library.
The source returns `1`. Rustfmt wraps the tuple and adds a comma after `handle.written()`.
The compiler then selects the second arm and returns `2`. A second pass leaves that change in place.
The native formatter preserves `1`. The original decoder can use a different matcher.

### An import changes which function runs

```rust
mod parser {
    pub mod token {}
    pub fn token() -> u8 { 2 }
}
mod fallback {
    pub fn token() -> u8 { 1 }
}
use parser::token::self;
use fallback::*;
pub fn result() -> u8 { token() }
```

The `::self` import brings the module into scope. The function comes from `fallback::*`.
Removing `::self` also imports the function from `parser`. That explicit import takes precedence over the glob import.
The source and native output return `1`. The rustfmt output returns `2`.
A local function with the same name can also cause a duplicate definition error. [rustfmt #7138](https://github.com/rust-lang/rustfmt/issues/7138)

### Other compiler examples

The compiler test checks the selected arm, the imported function and the byte length of a raw string.
Run `cargo xtask test -p rsc-fmt --test attribute_macros`.
The examples cover these specific inputs. Each issue can contain other cases.

| Input | What the native formatter preserves | Report |
| --- | --- | --- |
| An item followed by another macro token | The boundary after the item has no extra comma. | [#4375](https://github.com/rust-lang/rustfmt/issues/4375), [#6496](https://github.com/rust-lang/rustfmt/issues/6496) |
| A comma between comments in a macro | The macro receives exactly one comma. | [#6797](https://github.com/rust-lang/rustfmt/issues/6797) |
| `for<> T` in a macro | The matcher still sees `for<>`. | [#5316](https://github.com/rust-lang/rustfmt/issues/5316) |
| A raw string with a backslash before a newline | The string retains its spaces. | [#7302](https://github.com/rust-lang/rustfmt/issues/7302) |

The tokens `1 . 0` can also select a different macro arm from the literal `1.0`.
The formatter closes gaps around named field and method dots. It keeps numeric tokens separate and preserves literal text.

A project can define its own `cfg_select!`. The [compiler example](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs) forwards each branch to `stringify!`.
One rule reads the tokens after `fn`. Another reads the whole block.
In [issue 7088](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/cfg_select/issue_7088_unstable.rs), both pinned styles change the strings that this macro returns.

| Macro input | Original and native | Pinned rustfmt |
| --- | --- | --- |
| Tokens after `fn` | `"foo(){} {}"` | `"foo() {} {}"` |
| Whole block | `"{{} {}}"` | `"{ {} {} }"` |

The [native result](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/cfg_select/issue_7088_unstable.rs) puts separate statements on separate lines at existing spaces.
The invocation's outer braces enclose the input. The branch braces form part of it.
The example shows what the local macro reads. The built-in macro rejects these calls in item position.

A macro can match the `where` keyword even when the clause has no predicates.
In the [style 2024 example](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/where-clause/empty-where-ret-ty-style-edition-2024.rs), rustfmt removes the keyword from the first `i1!` call.
The call can then select a different macro arm.
Rustfmt also removes the keyword from a declaration inside `macro_rules! m1`.
An attribute that inspects the definition counts seven `where` keywords instead of eight.
The [corrected target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/where-clause/empty-where-ret-ty-style-edition-2024.rs) restores only those two keywords.

### An imported derive can have a familiar name

A crate can import its own `Eq` and `Debug` derives.
In the [adjacent derives example](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/configs/merge_derives/true.rs), a custom `Eq` records whether a later derive attribute names `Debug`.
It sees `Debug` on all six enums.
Both rustfmt styles merge adjacent attributes. The derive then sees `Debug` on only two enums.
The [native output](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/configs/merge_derives/true.rs) keeps the attributes separate.

In [issue 2479](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-2479.rs), a custom `Debug` records the enum body as text.
Both rustfmt styles add a comma after `TOGGLE`.
The [native output](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2479.rs) keeps the original ending.
These observations depend on the imported derives.

A long derive takes its own rows with a final comma, as rustfmt writes it, when no macro can read its list.
That holds when its other attributes are inert and the file imports nothing named `derive`: the derives that it names receive the item without it.
An attribute macro or an earlier derive attribute can read the list. Such a derive keeps its source when its layout would add the comma.

### Assignment spacing and lint policy

The formatter follows the parsed operation. Both styles format `x =- y` as `x = -y` and keep `x -= y` unchanged.
The [assignment test](../../crates/rsc-fmt/tests/contracts.rs) checks both language editions and both styles.
The linter can report `clippy::suspicious_assignment_formatting`. The warning cannot determine which operation the author intended.
Lint levels control diagnostics. Formatting options control layout. A caller must not infer a compound assignment from spacing.

### Joining an `else if` can break a Clippy expectation

This case blocks shared edits. Both the native formatter and pinned rustfmt join the two keywords in both styles.
Clippy accepts the original file under Rust 2021 and 2024.

```rust
#![deny(unfulfilled_lint_expectations)]
#[expect(clippy::suspicious_else_formatting, reason = "check existing layout")]
pub fn choose(a: bool, b: bool, left: fn(), right: fn()) {
    if a {
        left();
    } else
    if b {
        right();
    }
}
```

1. Run the pinned Clippy driver on the example as a library.
2. Replace the newline and indentation between `else` and `if` with one space. Run the driver again.
3. Restore the original example. Add `#[rustfmt::skip]` above the function. Format the file and repeat the check.

Step 2 removes the finding that fulfilled the expectation. Clippy reports `unfulfilled_lint_expectations` at bytes 49 through 82.
The skipped function retains its bytes and fulfills the expectation.
The shared policy must account for the expectation before offering the edit. A warning alone cannot authorize it.
The example also fails with `#[expect(clippy::suspicious)]` or `#[expect(clippy::all)]` in place of the direct expectation.
Check the rule's groups and aliases when identifying the expectation. An expectation for `unused_variables` can still hold after this edit.

### Removing an empty statement can break a build

The [original macro](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_5730.rs) expands to one empty statement.
Both rustfmt styles [remove the semicolon](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/issue_5730.rs).
The caller below expects the compiler to detect that statement.
The source and the native output compile. Rust rejects the rustfmt output because the lint expectation no longer holds.
The [compiler test](../../crates/rsc-fmt/tests/attribute_macros.rs) also verifies that the rustfmt output compiles without the expectation.

```rust
#![deny(unfulfilled_lint_expectations)]
macro_rules! statement {
    () => {;};
}

#[expect(redundant_semicolons, reason = "the rule emits an empty statement")]
fn main() {
    statement!();
}
```

### Empty imports can fulfill a lint expectation

The [source for issue 2256](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-2256.rs) imports `Cow` and includes four empty imports.
Both styles of `nightly-2026-12-05` remove the empty imports. A crate that uses `Cow` can then fail to compile.
The [native target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2256.rs) restores those four lines.
One empty import suffices to show the failure.

```rust
#![deny(unfulfilled_lint_expectations)]
#![expect(unused_imports)]
use std::{};

fn main() {}
```

The compiler accepts the source. After rustfmt removes the import, the compiler reports an unfulfilled lint expectation.

### An attribute can read the visibility of a constant block

The last [constant block](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/const-block-items.rs) starts with `pub`.
The [pinned visitor](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/visitor.rs#L546) rebuilds the item from `const` and its body.
Both styles of `nightly-2026-12-05` omit the visibility. The unmodified example still compiles.

The compiler example adds a procedural attribute before `#[expect(unused)]` on the last block.
It reports whether the input contains the identifier `pub` outside any group.
The original and both native styles give `true`. Both rustfmt styles give `false`.
The [native target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/const-block-items.rs) restores only `pub ` before the last `const`.

### A child module can export a macro to later siblings

The [four declarations](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/configs/reorder_modules/true.rs) have no outer attributes.
The files for `lorem` and `dolor` start with `#![macro_use]`.
Each defines `macro_rules! picked`. The first definition expands `picked!()` to `1`. The second expands it to `2`.
The files for `ipsum` and `sit` each declare `pub const VALUE: i32 = picked!();`.

In source order, the two constants have values `[1, 2]`.
Both default styles of `nightly-2026-12-05` [sort the declarations](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/configs/reorder_modules/true.rs).
The result is `[2, 1]` even when rustfmt reads all four child files.
The native formatter keeps the declaration order.

The [44 declarations](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/reorder_modules/enabled_style_edition_2024.rs) reproduce the change in style 2024.
Use `x86` and `u8` for the definitions. Read the constants in `v0s` and `x86_128`.
The source declares `ZY_XW` twice. Its file starts with `#![cfg(target_arch = "wasm32")]`, so both declarations are inactive on the test host.
All other child files are empty. The [sorted parent](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/reorder_modules/enabled_style_edition_2024.rs) reverses both values with identical child files.

### A derive can read the commas in a function pointer type

The [binding in issue 2164](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-2164.rs) derives `Debug`, `Copy` and `Clone`.
The compiler example supplies a local `Debug` derive. It counts commas in the input, including those inside groups.
The original has 79 commas. Both default styles of `nightly-2026-12-05` add 35 commas when they wrap type arguments.
This example depends on the local derive. It makes no claim about the standard `Debug` derive.

The [native target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2164.rs) keeps all 79 commas.
The derive also records identifiers, literals, group delimiters and punctuation spacing.
Both styles preserve that sequence. A space between `>` and `,` takes one column, so three types need another line.

### A method attribute can observe the delimiter of a macro call

The [method in issue 5735](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_5735.rs) calls `vec!` with braces.
Both default styles of `nightly-2026-12-05` replace them with brackets.
The compiler example supplies a local `vec!` that accepts the declaration inside the call.
A procedural attribute on the method reads the delimiter of the group after `vec!`.
The attribute generates a Boolean constant that records whether the group uses braces.

The constant is `true` for the original and both native styles. Both rustfmt styles produce `false`.
The [expected method](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_5735.rs) keeps the braces and the space before the opening brace.
It follows the reference elsewhere, including the removal of the empty arguments in `Vec<>`.
When the method has the attribute, the formatter also keeps `<>` because the attribute can read those tokens.

### A macro attribute can observe a new rule separator

Both styles add a semicolon after the last arm in [this definition](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/macro_not_expr.rs).
An attribute on the definition can read the final token inside the braces.
Our compiler example generates a Boolean constant that records whether the last token is a semicolon.
It reports `false` for the source and the native output. It reports `true` for both rustfmt outputs.
The difference requires an observer such as this attribute. The macro invocation alone produces the same expansion.

## Comment preservation

The formatter keeps comments and the code they describe together.
A comment after the last match arm can contain another arm that the author disabled.
It stays on its own line. A comment already beside that arm stays beside it.
A separate group of comments keeps one blank line before it.

The [three source files](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#comment-preservation) cover both launch styles.
In issues 3532 and 4037, the pinned formatter moves standalone comments onto the last match arm.
In issue 6985 it removes comments between `macro_rules` and `!`.
The native formatter keeps the line comment and the block comment between those tokens.

The comparison reports these six profiles separately from exact matches and compiler corrections.
Each target fixes only the documented change. Recheck the original reference at each Rust update.
Keep the regression when the reference agrees with the native result.

### A diagnostic marker refers to the previous line

The [Bevy derive tests](../../crates/rsc-fmt/tests/fixtures/bevy-derive/README.md) use `//~^` to check the preceding line.
Both styles move the marker onto the field. The harness then expects the error one line too early.
The original files pass the diagnostic checks. An inline `//~` marker still belongs on the field.
The comparison checks the complete Rust 2024 input and both reference passes before accepting the original as the exact target.

## Other differences in comment handling

Both default styles of `nightly-2026-12-05` can discard a comment between a module name and its opening brace.
For example, pinned rustfmt removes `/* before */` from `mod child /* before */ { fn item() {} }`.
It also removes a line comment in the same position. The native formatter preserves the comment.
The comparison counts these cases as byte differences.

Both styles also delete a comment inside an import name, as in `use a::{b /* note */ as c, d};`.
The native formatter keeps such an import as written. It also keeps an import that an attribute macro can read. [Example](../../crates/rsc-fmt/tests/contracts.rs)

Both styles can also remove two spaces at the end of a `///` line above a skipped method.
Those spaces belong to the documentation token. They can mark a Markdown line break.
The native formatter aligns the comment and preserves its text. This difference still counts against byte equality.
The [regression test](../../crates/rsc-fmt/tests/contracts.rs) uses `/// First  \n` followed by `/// Second` and `#[rustfmt::skip]`.

After an item with an attribute row, rustfmt keeps the column of the earlier comment group.
In the [comment groups](../../crates/rsc-fmt/tests/fixtures/statement-layout/comment-groups-default.rs), it aligns `D` with `Aaaaaaaa` and leaves `Ccccccccccccccc` between them unaligned.
The native formatter starts a new group after the attribute row, so `D` aligns with its neighbor.

Both styles can change a comment twice when they sort a group of imports.

```rust
use source::{C,B,A, // after
// test
};
```

The first pass aligns `// test` with `// after` at seven spaces. The second pass moves it to four spaces.
The third pass keeps that indentation. The native formatter keeps the first comment with `A` and aligns the standalone comment with the names.
This gives the second output in one pass. The first-pass comparison still counts a difference.

The same pin reports `left behind trailing whitespace` for the following input under both styles.
The space after the block comment matters. The command makes that space explicit.

```sh
printf 'fn f(){unsafe // before\n{ /* after */ \n}\n}\n' |
    rustfmt +nightly-2026-12-05 --edition 2021 --style-edition 2024 --emit stdout
```

Change the style edition to `2021` to reproduce the other failure.
Both commands exit with status 1. Removing that space or the first comment lets rustfmt finish.
The native formatter keeps both comments and removes the trailing space.
Pinned rustfmt accepts those bytes without further changes. This example has no effect on the pinned pass count.

## When rustfmt produces invalid Rust

The launch styles use the pinned rustfmt bytes when the output is valid, preserves meaning and stays stable.
The exceptions below apply to specific failures. A different line break in valid, stable Rust still counts as a defect.

### Empty type arguments before a comparison or shift

In [rustfmt #4621](https://github.com/rust-lang/rustfmt/issues/4621), the comparison follows a cast.
Both default styles turn `x as i32<> < 0` into `x as i32 < 0`.
The compiler reads `<` as the start of type arguments and rejects the result.
The same problem affects `<<`.
The native formatter keeps the empty arguments before these two operators.
It can remove them before `<=` or inside a parenthesized cast.

### Extra comma after a match arm comment

With `nightly-2026-12-05`, both default styles can insert an extra comma between a match arm and its comment.
For example, the input and the native output contain `0 => x /* default */,`.
Pinned rustfmt writes the following two lines.

```text
0 => x,
/* default */,
```

The compiler expects the next pattern after the first comma. It rejects the second comma.
Rustfmt also rejects its own output on the next pass. The native formatter keeps the comment and one comma.

| Comment position | Native result | Upstream report |
| --- | --- | --- |
| One or two block comments beside the expression | Keep the comma after the comments. | [rustfmt #6373](https://github.com/rust-lang/rustfmt/issues/6373) |
| A separate block comment with the comma beside it or below it | Keep the comment and comma on separate lines. | [rustfmt #6759](https://github.com/rust-lang/rustfmt/issues/6759) |
| A separate line comment before the comma | Keep the comma below the comment. | [rustfmt #5784](https://github.com/rust-lang/rustfmt/issues/5784) |
| A trailing line comment on the last arm | Move the comma before the comment. | [Related last-arm failure #7133](https://github.com/rust-lang/rustfmt/issues/7133) |

The [six examples](../../crates/rsc-fmt/tests/fixtures/arm-comment-comma/source.rs) and the [accepted output](../../crates/rsc-fmt/tests/fixtures/arm-comment-comma/default.rs) compile.
The test checks the exact bytes in both styles and verifies that a second pass changes nothing.

1. Run `cargo xtask test -p rsc-fmt --test contracts match_arm_comment_keeps_one_separator`.
2. Recheck both rustfmt passes when the toolchain pin changes. Keep each exception only while its failure remains.

### Closing brace inside an import comment

Both styles of `nightly-2026-12-05` produce invalid Rust for this import.

```rust
use library::{a /*a*/, // note
};
```

Rustfmt puts `};` after `// note`. The next pass reports an unclosed delimiter.
The [native test](../../crates/rsc-fmt/tests/contracts.rs) keeps both comments and puts the closing brace on its own line.
The comparison records the byte difference. This case has no exception.

Both styles also drop the comment from `use library::item /* inline */;` at the end of a file.
The native formatter keeps the comment after the semicolon.

## Fix a layout difference

1. Reduce the file to the smallest example that still gives different bytes.
2. Record both passes of pinned rustfmt for each style. Ask the owner to resolve a new disagreement.
3. Add the example to a [contract test](../../crates/rsc-fmt/tests/contracts.rs) through `rsc_fmt::format`.
4. Change the function that makes the decision. Check both sides of the width limit.
5. Run the contract tests. Check the corpus and crates.io comparisons for lost matches.

## Qualification

The pinned rustfmt executable supplies reference output. The formatter uses the shared rsc tree and performs no file I/O.
The upstream examples and licenses reside under the formatter's tests. [Fixture provenance](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md)

1. Run `cargo xtask test -p rsc-fmt --test contracts` to check the macro regressions and replay the fuzz corpus.
2. Run `cargo xtask test -p rsc-fmt --test conformance` to compare the two default styles with all pinned fixture profiles.
3. Build the fuzz target with `cargo xtask fuzz formatter --build`.

The conformance test reports refusals, byte differences, second-pass changes, tree differences and changes to macro input.
Each unexplained difference keeps the task open.

### Capture and replay the pinned suite

The comparison uses the [same manifest](../../crates/rsc-fmt/tests/fixtures/rustfmt/cases.tsv) as the conformance test.
Each row specifies a language edition, a style edition, a source and an approved target.
The original reference comes from `style-2021` or `style-2024` when that style has a separate file.
Otherwise, it comes from `expected`. Keep the original even when the approved target differs.

1. Start in the rsc root with a clean fixture directory and the pinned toolchain.
2. Select a new directory under `~/.local/state/subrosa/qualification/`. Keep the previous capture.
3. Capture the suite and record the Git object IDs of the inputs.

```sh
suite=crates/rsc-fmt/tests/fixtures/rustfmt
run="$HOME/.local/state/subrosa/qualification/fmt-$(git rev-parse --short HEAD)"
mkdir "$run" &&
    git diff --quiet HEAD -- "$suite" &&
    git ls-tree -r "HEAD:$suite" > "$run/objects.txt" &&
    cargo xtask compare-fmt --manifest "$suite/cases.tsv" --capture "$run/saved"
```

Capture runs rustfmt twice on isolated copies. It uses an empty configuration and `skip_children=true`.
Both passes must match the original reference. The command saves the toolchain, host, tool versions, configuration, licenses and fixture files.
An existing destination stops capture. Use the [project procedure](#capture-and-replay-project-files) for a two-column manifest.

4. From a fresh checkout of the same revision, set `run` to the directory from step 3.
5. Replay the capture offline. Compare a correction with its original reference.

```sh
CARGO_NET_OFFLINE=true cargo xtask compare-fmt --manifest "$run/saved/cases.tsv" --replay
diff -u "$run/saved/expected/issue_5730.rs" "$run/saved/source/issue_5730.rs"
```

Replay starts no rustfmt process. It checks the recorded revisions and compares each input with the checkout before formatting.
Expect 792 exact matches, 61 corrections with compiler evidence and six comment corrections.
The example diff shows the empty statement that [fulfills a lint expectation](#removing-an-empty-statement-can-break-a-build).
A changed file reports its first different byte. A missing file or changed manifest fails the comparison.

6. Review every difference before you accept a new pin. Only the owner changes the pin.
7. Keep the earlier capture and its revision for rollback. Replay it with the corresponding checkout.

### Capture and replay project files

The project comparison checks each source in both default styles. Each manifest row keeps its language edition and path.
The comparison uses an empty configuration and `skip_children=true`. It does not discover project settings.

1. Write a UTF-8 manifest. Separate the language edition and path with one tab. Use one row per input.
2. Start in the rsc root. Use a new capture directory. Record the rsc revision next to the capture.

```sh
run="$HOME/.local/state/subrosa/qualification/projects-$(git rev-parse --short HEAD)"
mkdir "$run" &&
    git rev-parse HEAD > "$run/revision.txt" &&
    printf '2021\t%s\n2024\t%s\n' crates/rsc-fmt/tests/fixtures/{callback-width,return-receiver}/source.rs > "$run/input.tsv" &&
    cargo xtask compare-fmt --manifest "$run/input.tsv" --capture "$run/saved" > "$run/capture.log"
```

3. Check the result. Each output row gives the original row number, language, style, outcome and path.
4. Replay the saved comparison from a clean checkout at the recorded revision with the pinned tools and cached dependencies.

```sh
CARGO_NET_OFFLINE=true cargo xtask compare-fmt --manifest "$run/saved/projects.tsv" --replay > "$run/replay.log"
diff -u "$run/capture.log" "$run/replay.log"
```

Expect four corrections in this example. Each correction uses the stable second pass and requires an identical third pass.
The saved files keep the original source and each reference pass separately.
For example, compare `1-2024-first.rs` with `1-2024-second.rs` for the first row in style 2024.
Replay uses the saved paths as labels. It reads only the numbered copies for source and reference bytes.
The `SHA256SUMS` file covers those copies, the manifest, configuration, toolchain and tool identities.
Keep this file with the capture. These checks detect changed bytes. They do not authenticate the author.

A difference reports the first differing byte, starting at zero. A difference fails qualification and leaves the complete capture available for review.
The comparison gives each differing native output to the pinned rustfmt, with the same language edition, style and empty configuration.
A capture also keeps that native output, for example `1-2024-native.rs`. No checksum covers it, because a replay formats the source again.

| Outcome | Meaning |
| --- | --- |
| `exact` | The native output equals the reference. |
| `correction` | The native output equals the approved target of a [recorded reference defect](#stable-output-when-the-reference-changes-twice). |
| `rustfmt accepts` | Rustfmt returns the native output unchanged. Rustfmt has no layout of its own for that code. |
| `rustfmt edits to the reference` | Rustfmt changes the native output back to the reference. |
| `rustfmt edits to a third layout` | Rustfmt changes the native output to other bytes. |

The last line counts `accepted` and `edited` profiles. Only an edited profile shows a layout that the two tools write differently.
A capture and a replay classify each difference in the same way. A replay starts rustfmt only for a difference.
It first requires that `rustfmt --version` equals the version in the capture.
A failed reference command or an incomplete write stops capture. A new run requires a new directory.
Each input file, reference file and manifest can contain up to 8 MiB. A manifest can contain up to 32,768 rows.
The checksum list has a 32 MiB limit. Capture and replay use the same 570-second comparison budget.

### Compare with rustfmt on crates.io packages

The **Formatter comparison** workflow (`.github/workflows/formatter.yml`) runs the project comparison on published packages.
Start it from the Actions tab. Give `all`, `top:N`, or a comma list of `NAME` or `NAME@VERSION`.

1. The plan job freezes each crate at its newest stable version that is not yanked. `all` reads the crates.io index.
2. Each compare job downloads its crates, checks each archive against its index checksum and selects the files that `cargo fmt` formats.
   It reads the targets from `cargo metadata --no-deps` and the module files from `rustfmt --check -v`, with default settings.
3. The report job accounts for each planned crate. It writes `summary.md`, `crates.tsv`, `rows.tsv` and the captures of rows that are not exact.

A declined, unstable or `structure` row fails the report. A `structure` row changes the syntax tree or a macro token.
Rows that rustfmt edits are layout defects. Rows that rustfmt accepts need a documented reason in this guide.
A crate that `cargo metadata` cannot read, or a file that rustfmt cannot format, counts as unavailable with its error.

Run the same comparison on this computer. The report goes to `target/formatter/`.

```sh
python3 -B .github/formatter.py local semver,itoa
```

### Compare two installed rustfmt versions

Use `--review` to save the behavior of an installed toolchain. Only the owner can change the workspace pin.
Use `--capture` and `--replay` for native qualification with the pin.

1. Choose two installed channels. Keep the last complete review and its revision.
2. Capture the same inputs in two new directories. This example keeps each pinned case in its specified style.

```sh
run="$HOME/.local/state/subrosa/qualification/review-$(git rev-parse --short HEAD)"
suite=crates/rsc-fmt/tests/fixtures/rustfmt/cases.tsv
old="$run/previous"
new="$run/candidate"
mkdir "$run" &&
    git rev-parse HEAD > "$run/revision.txt" &&
    cargo xtask compare-fmt --manifest "$suite" --review nightly-2026-11-25 "$old" &&
    cargo xtask compare-fmt --manifest "$suite" --review nightly-2026-12-05 "$new"
```

Each review saves the host, tool identities and printed defaults for all four language and style pairs across 2021 and 2024.
The two formatting passes use an empty configuration and `skip_children=true`.
For [project files](#capture-and-replay-project-files), supply a two-column manifest. Each source then gets both styles.

3. Compare the saved files offline. For projects, use `projects.tsv` in both paths.

```sh
CARGO_NET_OFFLINE=true cargo xtask compare-fmt --manifest "$old/cases.tsv" --against "$new/cases.tsv"
```

The command verifies both checksum lists before it reports changes. It needs neither original project paths nor the two rustfmt installations.
It pairs repeated paths in manifest order within each language and style.
It reports a rename only when one unmatched source on each side has the same digest and editions.
The report includes changes to identities, printed defaults, cases, sources and each pass.

4. Use the printed `diff` commands with `old` and `new` from step 2. Review each change before updating expectations.
5. If a capture or comparison fails, keep the last complete review. Retry the failed capture in a new directory.

A successful comparison can contain differences. It does not establish grammar coverage, accepted option values, interactions or diagnostics.
