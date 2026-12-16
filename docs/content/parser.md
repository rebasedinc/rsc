# Inspect a Rust syntax tree

Call `rsc_syntax::parse` with source bytes and the edition of the file. The tree borrows the bytes.
Use a condition, operator, or literal view to find its original spelling and byte range.
Pass the same tree to each reader of a file revision. Keep its source buffer alive while a reader uses the tree.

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
The parser reads one expression and reports trailing tokens. The file root keeps the original offsets.
Use the caller's grammar to choose the entry point. A syntax error in an item file must stay an error.

To visit direct children, call `children()`. Each child is a node or a token with its original byte range.
Use `child_nodes()` when you need only the direct grammatical children. Each step skips intervening tokens and the previous child's subtree.
`descendants()` walks nodes in source order. Use `descendants_pruned()` to skip a node kind and its entire subtree.
Macro delimiters contain token trees, so an operator inside a macro argument retains its original tokens.

Call `SyntaxNode::parse_expression` on a macro token tree to check one group, including its delimiters.
The parser uses the original tokens and language edition. It returns `None` if the group has a diagnostic or contains no complete expression.
Offsets in the new tree start at the opening delimiter. The file tree stays unchanged.

## Work with incomplete input

Read `tree.diagnostics()` before applying an edit. Each diagnostic has a typed reason and a physical byte range.
A call to `parse` always parses the complete buffer. Use `ParseRevision` or `OwnedRevision` for repeated edits.
The tree retains comments, whitespace, invalid UTF-8, and the rest of an unfinished file.

Use the diagnostic range to highlight the defect. Use the token range to recover the full spelling.
For example, in `m!("a\q");` the invalid escape points to `q` at `6..7`. The string token still covers `3..8`.
A diagnostic can also cover several tokens, such as a complete `try!(value)` call in Rust 2021.
The diagnostic list stays in source order. `ParseDiagnostic::is_deferred()` identifies a diagnostic that Rust holds until after immediate errors.
Repeated copies of an unknown character share a diagnostic. The tree still keeps a token for each character.
An invalid binary digit points to that digit. A nondecimal float highlights the numeric part before its suffix.
An empty character points between its quotes. An unfinished raw string points to the start of the literal.
An indented opening fence includes the leading spaces. Its token still starts at the first dash.

A malformed comparison such as `a < b <= c` points to the first comparison operator.
In `a==>b`, the missing operand keeps its own error. A malformed operand cannot establish a chained comparison.
A generic argument such as `1 + 2` needs braces. Its error stops before the closing angle.
A negative const argument such as `Vec<-1>` keeps the minus sign. In `f::<<<<Ty<u8>>()`, the error covers the three surplus opening angles.
Parentheses after a cast to a generic type start a call. The error covers the cast before the call.
An inherent implementation can name a bare trait object. A trait implementation needs a single path before `for`.

In `Struct S {}`, the error covers the keyword at `0..6`. A macro such as `Struct!()` can use that name.
In `trait T { x: Vec<(A, B)>, fn f(); }`, the misplaced field occupies `10..25`. The method stays separate.
At the start of a declaration, statement, field, parameter or import, a merge marker in column one covers all its opening angle brackets.
In `fn f<T> /* gap */ -> T {}`, the missing parameter list belongs at `7..7`. A malformed generic list retains its own error.
A function pointer cannot declare generic parameters after `fn`. In `type F = fn<'a>(&'a T);`, the error covers `11..15`.

In `fn f(){ F(x: 1); }`, the diagnostic covers the complete call at `8..15`.
The arguments form a field list that needs braces. In `F(x:)`, the missing value leaves the error on the colon.
For a closure argument with several statements and no braces, the range identifies the closing pipe.
A semicolon after a closure in a `let` statement can end the statement.

In `fn f(){ i++; }`, the invalid operator covers both plus signs at `9..11`.
In `i--x`, the first minus means subtraction and the second means negation.
For a mismatched delimiter, use the diagnostic range to find the unmatched opener.
An unfinished group at the end of a file can produce an empty range.
A delimiter error can follow an earlier expression error in the same file.

An attribute without an item can point to the attribute itself. For example, `mod m { #[a] }` reports `8..12`.
In `pub foo() {}`, the missing keyword gives the range `0..7`. A closing brace stays with its enclosing block.
A missing brace can make later declarations appear inside a trait or implementation.
The parser waits for the closing brace before it reports those declarations as unsupported members.

An empty diagnostic range can identify an insertion point before a trailing comment.
For example, in `const X /* note */ = 1;`, the missing type annotation belongs at `7..7`.
For a missing statement semicolon before a new line, the range can point just after the last token of the statement.
A missing token can produce an empty error node. A depth limit produces `ParseError::DepthLimit` and retains the remaining bytes.

`ParseError::RequiresFeature(name)` identifies syntax that requires a nightly feature.
Use `ParseDiagnostic::rejects_parse()` when comparing crate-root syntax acceptance with the pinned compiler.
A complete Rust build also checks feature permissions, macro expansion, names, and types.

## Update a parsed file

1. Call `ParseRevision::new` for items or `ParseRevision::expression` for an included expression.
   Pass the original source bytes and edition.
2. Keep that revision with its source. Pass `revision.tree()` to readers, including the lint evaluator.
3. Call `revision.update` with the complete new buffer. Start a new revision if the edition or grammar changes.
4. Use the returned revision for the next edit. Earlier readers can keep their own revision.
5. Read `reparsed()` for the selected node and its byte range in the new source.

```rust
use rsc_syntax::{Edition, NodeKind, ParseRevision, parse};

let before = ParseRevision::new(b"fn a() { let x = 1; } fn b() {}", Edition::E2024);
let bytes = b"fn a() { let x = 200; } fn b() {}";
let after = before.update(bytes);
assert_eq!(after.reparsed(), Some((NodeKind::Literal, 17..20)));
assert_eq!(after.tree(), &parse(bytes, Edition::E2024));
```

The parser locates the changed bytes from the equal prefix and suffix. Equal buffers require no parse and give `None`.
The parser tries the innermost safe literal, token tree, statement, block or item.
It checks the surrounding token boundaries and restores the original grammar context and depth.
A local replacement must consume the whole region and produce the same outer node kind.
An unsafe boundary can require a larger region. An opening `/*` at byte zero requires a complete parse.

Recovery before the edit or a diagnostic inside the replacement can require a complete parse.
Later diagnostics move with their tokens. Compare edits against a fresh parse to check every token, node and diagnostic.
A caller can inspect `reparsed()` on a complete parse too. It reports `NodeKind::File` and the whole byte range.

## Keep an open file for several readers

Use `OwnedRevision` when a reader can outlive the caller's buffer.
The revision takes the source allocation. Each clone keeps that revision alive without copying the source or the tree.

1. Use `OwnedRevision::new` for items or `OwnedRevision::expression` for an included expression.
2. Clone it for readers that can retain this source.
3. Bind a tree view for each file. Use that view for all method lookups on that file.
4. Update the revision with the complete new buffer. Start a new revision for a different edition or grammar.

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
