# Read Rust source without losing bytes

Use `rsc_syntax::lex` when a tool needs Rust tokens and their original source ranges. Select the edition from the project.
The lexer accepts a borrowed byte slice, including an incomplete editor buffer. It allocates no token buffer.

```rust
use rsc_syntax::{Edition, Kind, lex};

let source = b"fn\r\n";
let mut tokens = lex(source, Edition::E2024);
let name = tokens.next().expect("the source starts with a keyword");
assert_eq!(name.kind, Kind::Keyword);
assert_eq!(name.range, 0..2);
let space = tokens.next().expect("the source ends with CRLF");
assert_eq!(&source[space.range], b"\r\n");
```

The iterator borrows the source and allocates no heap memory. Collect tokens only when you need to retain them.
Every byte belongs to one token. Slice the original input with `token.range` to recover its spelling.
Keep whitespace, comments, script lines, and the byte-order mark when an edit must preserve the source.

Read `token.error` before using a token as valid syntax. For example, an unfinished block comment retains its comment kind and gives `Error::UnterminatedComment`.
Malformed UTF-8 gives `Error::InvalidUtf8`. Subsequent tokens keep their original byte offsets.

## Edition-sensitive edits

In Rust 2021, `###` can supply three macro tokens. Rust 2024 reserves adjacent hashes. The spaced spelling `# # #` supplies three tokens in both editions.
Preserve macro punctuation and its spacing during edits. [Rust Edition Guide](https://doc.rust-lang.org/edition-guide/rust-2024/reserved-syntax.html)

The pinned compiler accepts the macro input `'🐛#` in Rust 2015 and 2018. Later editions report an unknown prefix.
rsc preserves that distinction. An emoji lifetime without the hash gives a lexical error.

Run `cargo xtask test -p rsc-syntax` to replay the source examples and fuzz inputs. [Contributor commands](../../CONTRIBUTING.md)
