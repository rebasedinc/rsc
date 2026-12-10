# rsc

rsc provides Rust syntax for Subrosa’s formatter, linter, and editor. The lexer accepts Rust 2015, 2018, 2021, and 2024.

Call `rsc_syntax::lex(source_bytes, edition)` to iterate over the original byte ranges. Each token gives its kind and an optional lexical error.
The iterator borrows its input and allocates no token buffer.

- [Use the lossless lexer](docs/content/lexer.md)
- [Build and check rsc](CONTRIBUTING.md)
