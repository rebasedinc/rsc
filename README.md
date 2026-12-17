# rsc

rsc provides Rust syntax for Subrosa’s formatter, linter, and editor. The lexer and parser accept source in Rust editions 2015, 2018, 2021, and 2024.

Call `rsc_syntax::lex(source_bytes, edition)` to iterate over the original byte ranges. Each token gives its kind and an optional lexical error.
The iterator borrows its input and allocates no token buffer.

- [Use the lossless lexer](docs/content/lexer.md)
- [Inspect a Rust syntax tree](docs/content/parser.md)
- [Write and evaluate a workspace lint](docs/content/workspace-lints.md)
- [Test the experimental formatter](docs/content/formatter.md)
- [Build and check rsc](CONTRIBUTING.md)

## License

We license rsc under [Apache-2.0](LICENSE). Third-party files keep their original licenses.
