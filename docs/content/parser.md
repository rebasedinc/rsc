# Inspect a Rust syntax tree

Call `rsc_syntax::parse` with the source bytes and crate edition. The tree borrows those bytes.
Share it across readers of the same revision. Each node retains its original spelling and byte range.

```rust
use rsc_syntax::{Edition, parse};

let source = b"fn f() { if a + 2 == b {} }";
let tree = parse(source, Edition::E2024);
assert!(tree.diagnostics().is_empty());
let condition = tree.root().conditions().next().unwrap();
assert_eq!(condition.text(), b"a + 2 == b");
assert_eq!(&source[condition.range()], b"a + 2 == b");
```

For `include!` in a constant initializer, pass the included bytes to `rsc_syntax::parse_expression`.
It reads one expression and reports trailing tokens. Choose the grammar from the call site before parsing.

Use `children()` for direct nodes and tokens or `child_nodes()` for direct nodes alone.
`descendants()` walks nodes in source order. Use `descendants_pruned()` to skip a node kind and its subtree.
An argument, a field value and a `match` arm have no node of their own. Use `list_member` to get the range of one.

Call `SyntaxNode::item_file` to copy a top-level item into a file that starts at byte zero.
The copy borrows the item bytes and uses the same edition. The original tree keeps its file offsets.
The method returns `None` for nested items, other grammar entries, opened trees and trees with diagnostics.

## Inspect a macro argument

Call `SyntaxNode::parse_expression` on a macro token tree to check one group, including its delimiters.
The parser uses the original tokens and language edition. It returns `None` if the group has a diagnostic or contains no complete expression.
The new tree keeps the offsets of the file. The file tree stays unchanged.

`SyntaxTree::open` adds the arguments of each standard macro, such as `println!`, `assert!`, `vec!` and `matches!`, to the file tree.
Its callback denies the name of a macro that the crate defines itself. A format string and the name of a named argument stay tokens.
In the group of each other call, a range that you supply becomes an `Argument` node when it is one expression.
`rsc_resolve` opens each tree, so an analysis reads the code in these macros as other code.

`SyntaxNode::parse_fragments` parses a group without its delimiters. Your callback selects each fragment or token through `Fragments`, as a macro matcher does.
A fragment with an error leaves the cursor in front of it, so the callback can select another. The result is `None` if the callback stops or leaves a token.
Offsets start behind the opening delimiter.

## Parse macro tokens

Use `rsc_syntax::stream::TokenBuffer` for classified tokens. Rendering and lexing the expansion again can lose grouping and hygiene.

1. Give `TokenBuffer::new` the edition and one `InputToken` per leaf, including both delimiters.
   Keep the spacing, invisible group origin and source span. Each span carries the unit, file, range, edition and syntax context.
2. Use `items()` for a module or `expression()` for one expression.
   Use `fragment_at` for a macro capture. It returns the number of consumed tokens or a diagnostic.
   Use `fragment_with_features` when you know which features the invoking crate enables.
3. Use `indices` and `origin` to map token starts to source spans. Buffer offsets can include invisible delimiters and separators.

For example, `$e:expr` captures `1 + 1` as one operand. In `$e * 2` the result is four.

## Read a format string

Call `Literal::placeholders` on the text of a string token. It returns the placeholders in order, with byte ranges in that token.
Each `Argument` selects the next argument, an index or a name. `width$`, `.precision$` and `.*` select arguments too.

```rust
use rsc_syntax::{Literal, format::Position};

let text = r#""{name:>width$} {}""#;
let read: Result<Vec<_>, _> = Literal::Str.placeholders(text).unwrap().collect();
let [first, second] = read.unwrap().try_into().unwrap();
assert_eq!(first.value.position, Position::Name("name".into()));
assert_eq!(&text[first.width.unwrap().range], "width");
assert_eq!(second.value.position, Position::Next(0));
```

The compiler rejects a string that gives an error. The reader continues after the error, so an editor can keep the other names.
Use `TokenBuffer::format_args` to check a complete call. It finds the names that the string takes from its scope.

## Resolve names and trace macro expansions

Keep the source and configuration fixed for one request. Choose the reader by the facts you need.

| Reader in `rsc_resolve` | Input and result |
| --- | --- |
| `Crate::read` | Supply the root, edition, external names, configuration and file loader. Read modules, imports and visibility. |
| `expand::Expanded::read` | Add a unit key, the macros of other crates and a cancellation check. Expand declarative macros. Read the resulting crate with `facts()` and the crate as the source writes it with `written(&facts)`. |
| `expand::Project::read` | Supply configured units, dependency aliases, a host and a cancellation check. Use `view` to select a unit. |
| `written` | Supply the root node of one file and a byte. Read the names that its items and imports bind there, as written. |

Give host and target builds distinct unit keys. Supply the matching library sources as units.
Link them as `std`, `core` and `alloc`. The reader then adds the prelude of the edition, as the compiler does.
User code needs that prelude for `vec!`, `format!` and `println!`. After `no_std` it is the prelude of `core`.
The `rust-src` component holds each crate that `std` links. The packages from crates.io are in `library/vendor`.
Without a library source, `gaps()` names the missing file.
For file and environment reads, `Ok(None)` means absent. Report a denied, unsupported or failed read separately.
Cancellation or a request limit discards the view.

Check `gaps()` before relying on a result. `Gap::name` records the path as called, including any alias.
`Error::Unresolved` means the reader could not bind that path.
`Error::Unsupported` can occur even when `Project::resolve` finds the declaration.
For example, the library declares `asm!`, but the compiler supplies its operation.

An attribute macro or a derive outside the standard derives can replace or add items. The reader omits that item and reports the attribute name.
A compiler attribute adds no item. The reader accepts the attribute registry of the pin and each name that starts with `rustc`.
It also accepts the predefined tools and each tool that the crate root registers with `register_tool` or `register_attribute_tool`.

The reader expands `assert!` to the compiler's `if !condition { panic }` form. `$crate` in the panic path names the declaring crate.
The condition and the message stay captures named `cond` and `arg`. The condition appears once, before the panic branch.
A message goes to `panic_2021!` or, before Rust 2021, to the `panic!` in scope at the call.
The first enclosing macro without `allow_internal_unstable(edition_panic)` selects that edition.
Without a message, the panic string contains the condition in the compiler's spelling. It has `Contribution::Message`.
That text names the condition for a person. It follows each edit of the condition and blocks none.
The reader spells one line of at most 78 bytes. `Error::Unsupported("assert")` remains for a longer condition.
It also remains for a closure, a block, a struct literal, a nested macro call and `$crate` from another crate.

The reader expands `panic!` and `unreachable!` to `$crate::panic::NAME!(..)` in the declaring crate, as the compiler does.
The same edition rule selects `panic_2021` or `panic_2015`, and `unreachable_2021` or `unreachable_2015`.
The arguments stay captures named `arg`. A compiler macro declared without that attribute gives its own edition to a `panic!` that it writes.

A brace call in a block is a statement call. Its output replaces the call and the attributes before it.
If another statement follows, the reader ends the last expression with a `;` that has `Contribution::Boundary`.

The reader expands `format_args!` and `const_format_args!` to `k#format_args(..)`. The compiler reserves `k#` for its internal syntax.
Each argument stays an expression, so nested macro calls expand and names bind. A named argument is one `Field` node.
A name that the format string takes from its scope becomes a last named argument, such as `x = x` for `"{x}"`.
Its value has the hygiene of the string and the range of the name inside it.
`format_args_nl!` gives `k#format_args_nl(..)`. The compiler adds a line break to that string.

A macro call in the first argument expands before the format call. Its result can take no name from the scope, as in the compiler.
`Error::Syntax` names the part that a rejected call needs, such as `format argument` or `use of each argument`.

1. Give `Project::resolve` the unit key, file index, item start, expanded path and namespace.
2. Read `Binding::range` in the expanded file. Use `Binding::source` for the source span of the declaration.
3. Use `Expanded::origin` at a generated byte. Follow the expansion steps to its inputs.
4. Use `uses` for a local input or `uses_in` to specify its unit. Check each occurrence separately.

With `decl_macro`, the defining crate can use `macro name(...) { ... }` or `macro name { ... }`.
The second form separates arms with commas. `macro_rules!` separates arms with semicolons.
An ordinary `macro` can resolve a private helper at its definition. A captured name keeps its original context.

For an exported template, both crates need the feature for each operation.

| Feature | Template syntax |
| --- | --- |
| `macro_metavar_expr` | `${count($name)}`, `${ignore($name)}`, `${index()}`, `${len()}`, `$$` |
| `macro_metavar_expr_concat` | `${concat(get_, $name)}` |

A generated identifier keeps the template context. `uses_in` traces its operands.
Treat `Contribution::Combined` as a spelling dependency when you check an edit of a macro argument.

## Work with incomplete input

Read `tree.diagnostics()` before applying an edit. Each diagnostic has a typed reason and a byte range.
The tree keeps comments, whitespace, invalid UTF-8 and unfinished input. Use token ranges to recover the original spelling.

| Input | Diagnostic range |
| --- | --- |
| `m!("a\q");` | The invalid escape points to `q` at `6..7`. The string token covers `3..8`. |
| `fn f(){ i++; }` | Both plus signs at `9..11`. In `i--x`, subtraction and negation are valid. |
| `a < b <= c` | The first comparison operator. A malformed operand cannot establish a chained comparison. |
| `const X /* note */ = 1;` | The empty range `7..7` marks the insertion point before the comment. |
| Mismatched delimiters | The unmatched opener. An unfinished group at the end of a file can give an empty range. |

Diagnostics follow source order. `ParseDiagnostic::is_deferred()` identifies errors that Rust holds until after immediate errors.
A missing token can produce an empty error node. `ParseError::DepthLimit` retains the remaining bytes.
`ParseError::RequiresFeature(name)` identifies syntax that needs a nightly feature.
Capture of a `const impl` item requires `const_trait_impl` even when the macro discards it.
`ParseDiagnostic::post_expansion_feature()` identifies gates that apply only to retained items.
For example, a macro can discard `impl !Trait for T {}` without enabling `negative_impls`.

Use `ParseDiagnostic::rejects_parse()` to check one diagnostic. Use `tree.blocking_error()` to select the error that stops a crate-root parse.
The tree checks parser limits first, then invalid UTF-8, immediate lexical errors, stray closing delimiters, unmatched openers and immediate grammar errors.
Rust delays errors for numeric lifetimes and omitted item types. The tree checks those two groups last, in that order.
Within each group, the first error in source order wins.

In `fn f(){ let x = ; m!([}`, recovery reports the missing expression at `16..17` first in source order.
The unmatched `[` at `21..22` blocks parsing. Both diagnostics keep their original ranges.
A build also checks feature permissions, expansion, names and types. See the [parser cases](../../crates/rsc-syntax/tests/parser.rs) for recovery examples.

## Update a parsed file

1. Choose `ParseRevision::new` for items or `ParseRevision::expression` for an included expression. Pass the source bytes and edition.
2. Keep the source with its revision. Share `revision.tree()` with readers.
3. Pass the complete new buffer to `revision.update`. Use the returned revision for the next edit.
4. Start a new revision if the edition or grammar changes.

```rust
use rsc_syntax::{Edition, NodeKind, ParseRevision, parse};

let before = ParseRevision::new(b"fn a() { let x = 1; } fn b() {}", Edition::E2024);
let bytes = b"fn a() { let x = 200; } fn b() {}";
let after = before.update(bytes);
assert_eq!(after.reparsed(), Some((NodeKind::Literal, 17..20)));
assert_eq!(after.tree(), &parse(bytes, Edition::E2024));
```

`reparsed()` gives the selected node kind and its byte range in the new source.
Equal buffers give `None`. A complete parse gives `NodeKind::File` and the full range.

The parser locates the changed bytes from the common prefix and suffix.
The parser tries the innermost safe literal, token tree, statement, block or item.
It checks the surrounding token boundaries and restores the original grammar context and depth.
A local replacement must consume the whole region and produce the same outer node kind.
An unsafe boundary can require a larger region. An opening `/*` at byte zero requires a complete parse.
Earlier recovery or a diagnostic inside the replacement can also require a complete parse. Later diagnostics move with their tokens.

## Keep an open file for several readers

Use `OwnedRevision` when readers need to retain the source. Each clone shares the source and tree.
Use `OwnedRevision::new` for items or `OwnedRevision::expression` for an included expression.
An update leaves each reader's earlier revision intact.

```rust
use rsc_syntax::{Edition, OwnedRevision};

let file = OwnedRevision::new(b"fn f() { 1 }".to_vec(), Edition::E2024);
let reader = file.clone();
let edited = file.update(b"fn f() { 20 }".to_vec());
let tree = reader.tree();
assert_eq!(tree.source(), b"fn f() { 1 }");
assert_eq!(edited.tree().source(), b"fn f() { 20 }");
assert_eq!(
    OwnedRevision::buffer_bytes([&file, &reader, &edited]),
    OwnedRevision::buffer_bytes([&file, &edited]),
);
```

The caller controls access, retention and eviction. Two files with the same bytes can have different imports or lint policies.
Use `SyntaxTree::same_grammar` to check the edition and grammar entry before you compare source bytes.
For example, `42` is a valid included expression. A file of Rust items rejects it.
`buffer_bytes` counts the capacity of each distinct live buffer once across the supplied revisions.
It excludes handles, vector headers, reference counts and allocator overhead.

## Map a place between revisions

Use `Alignment` to map positions between two revisions of one file.
It compares token kinds and spellings. It ignores whitespace and ordinary comments. Documentation comments count.

```rust
use rsc_syntax::{Alignment, Change, Edition, parse};

let old = parse(b"fn a() { 1 } fn b() { 2 }", Edition::E2024);
let new = parse(b"fn a() { 10 } fn b() { 2 + 3 }", Edition::E2024);
let map = Alignment::new(&old, &new, 4).unwrap();
let changes = [Change { old: 9..10, new: 9..11 }, Change { old: 23..23, new: 25..28 }];
assert_eq!(map.changes(), &changes);
assert_eq!(map.old_byte(17), Some(16));
assert_eq!(map.new_range(16..17), Some(17..18));
```

`changes()` gives each changed region in both sources. `old_byte` maps a new cursor position back to the old file.
It returns `None` if the cursor touches a changed token or no significant token.
`new_range` maps an old range within one unchanged token to the new file.

After matching the common prefix and suffix, a single insertion or deletion needs no search.
Otherwise, `Alignment::new` returns `None` if the required additions and removals exceed the token limit.
Check the draft's bindings and types separately. An unchanged token can refer to a different declaration.

## Tree storage

The tree borrows one source buffer. It stores token starts and grammatical nodes in two flat arrays.
A token record occupies six bytes. A node record occupies 13 bytes on the supported 64-bit targets.
A token ends where the next token starts. Each node records its token range and the end of its subtree.
A formatter can skip a complete subtree or read its original bytes without copying them.

Only editable revisions retain the grammar entries for later edits.
Equal bytes share all syntax tables. A borrowed update uses the new source slice. An owned update keeps the original allocation.
A local edit can reuse a table when its replacement records and all surrounding coordinates stay equal.
For example, a longer integer can move later tokens and diagnostics without changing node indices.
Comparing source buffers and rebuilding changed tables can take time proportional to the file size.

A complete reparse checks every token for errors. The parser compares each token kind and start with the previous revision.
It also compares each grammar restart point. Each table stays shared until its first difference.
The parser then copies the matching prefix and appends the new records.
It builds nodes and diagnostics in temporary storage and shares each table that matches the previous revision.

Source and node indices use 32 bits. An input that exceeds the index space returns a tree with a `SizeLimit` diagnostic.
The parser bounds native recursion. Deep groups use an explicit stack. You can traverse and drop the tree without recursive calls.
