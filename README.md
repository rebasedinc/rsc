# rsc

rsc is the Rust toolchain core of Subrosa. It reads, formats and checks Rust source of editions 2015, 2018, 2021 and 2024 without a compiler process.

| Crate | Purpose |
| --- | --- |
| `rsc-syntax` | Lossless lexer and parser |
| `rsc-fmt` | Formatter with the rustfmt layout |
| `rsc-lint` | Native Clippy rules and workspace lints |
| `rsc-resolve`, `rsc-analysis` | Module, import, visibility, type and method facts for the lints |

- [Read Rust source without losing bytes](docs/content/lexer.md)
- [Inspect a Rust syntax tree](docs/content/parser.md)
- [Format Rust code](docs/content/formatter.md)
- [Native lint rules](docs/content/linter.md)
- [Write and evaluate a workspace lint](docs/content/workspace-lints.md)
- [Build and check rsc](CONTRIBUTING.md)

## License

We license rsc under [Apache-2.0](LICENSE). Third-party files keep their original licenses.
