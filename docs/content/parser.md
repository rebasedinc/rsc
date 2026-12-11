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

To visit direct children, call `children()`. Each child is a node or a token with its original byte range.
Use `child_nodes()` when you need only the direct grammatical children. Each step skips intervening tokens and the previous child's subtree.
`descendants()` walks nodes in source order. Use `descendants_pruned()` to skip a node kind and its entire subtree.
Macro delimiters contain token trees, so an operator inside a macro argument retains its original tokens.

## Work with incomplete input

Read `tree.diagnostics()` before applying an edit. Each diagnostic has a typed reason and a physical byte range.
After an edit, call `parse` with the updated source. Each call parses the complete buffer.
The tree retains comments, whitespace, invalid UTF-8, and the rest of an unfinished file.
A missing token can produce an empty error node. A depth limit produces `ParseError::DepthLimit` and retains the remaining bytes.

`ParseError::RequiresFeature(name)` identifies syntax that requires a nightly feature.
Use `ParseDiagnostic::rejects_parse()` when comparing crate-root syntax acceptance with the pinned compiler.
A complete Rust build also checks feature permissions, macro expansion, names, and types.

## Tree storage

The tree borrows one source buffer. It stores token starts and grammatical nodes in two flat arrays.
A token record occupies six bytes. A node record occupies 13 bytes on the supported 64-bit targets.
A token ends where the next token starts. Each node records its token range and the end of its subtree.
A formatter can skip a complete subtree or read its original bytes without copying them.

Source and node indices use 32 bits. An input that exceeds the index space returns a tree with a `SizeLimit` diagnostic.
The parser bounds native recursion. Deep groups use an explicit stack. You can traverse and drop the tree without recursive calls.
