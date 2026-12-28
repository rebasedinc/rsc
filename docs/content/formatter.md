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

For `sr fmt`, check the [settings](rsc-fmt/settings.md) and the [differences from rustfmt](rsc-fmt/differences.md) before you switch a project.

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
- A place can depend on code outside the selection, such as the column of a comment behind a statement. Then a later format of the file changes the row again: 12 of 136,332 selections in published files.

## Settings

`Options::new` selects the defaults of rustfmt. `Settings` reads the keys of a `rustfmt.toml` file in any order.
[Settings of rsc-fmt](rsc-fmt/settings.md) says what each option does.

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

`Settings::new` takes the channel of the project's toolchain. A refused key changes nothing.
`Refusal::is_warning` marks the [refused keys](rsc-fmt/settings.md#refused-keys) that a project can keep. Give a warning for them and use the other keys.

## Tree comparison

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
| Commas | Optional trailing commas. The comma of a one-element tuple stays, but the pattern `(..,)` equals `(..)`. |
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
| `rustfmt edits` | Rustfmt changes the native output. This is a defect, unless a [known difference](rsc-fmt/differences.md) explains it. |
| `declined`, `unstable`, `structure` | The formatter has no layout for the file or an item, changed its output again, or gave the reason `Changed`. |

A [check of 1,000 published crates](../../CONTRIBUTING.md#check-of-each-push) runs for each change of the formatter. It fails for a file without a safe layout, for a new difference from rustfmt, and for a slower formatter.
