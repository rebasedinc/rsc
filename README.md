# rsc

rsc is the Rust frontend for Subrosa. It parses Rust 2015, 2018, 2021 and 2024.
Formatting and structural linting run offline without compilation or procedural macro execution.
Stock rustc and Clippy decide project checks.

| Crate | Guide |
| --- | --- |
| `rsc-syntax` | [Read tokens](docs/content/lexer.md), [inspect a syntax tree](docs/content/parser.md) and [map places between revisions](docs/content/parser.md#map-a-place-between-revisions) |
| `rsc-resolve` | [Resolve names and trace macro expansions](docs/content/parser.md#resolve-names-and-trace-macro-expansions) |
| `rsc-analysis` | [Check local bindings and expression types](docs/content/clippy.md#semantic-inputs) |
| `rsc-fmt` | [Format Rust code](docs/content/formatter.md) |
| `rsc-lint` | [Check native rules](docs/content/linter.md) and [write workspace lints](docs/content/workspace-lints.md) |

[Build and check rsc](CONTRIBUTING.md) · [Apache-2.0](LICENSE)

Third-party files keep their original licenses.
