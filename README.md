# rsc

rsc is the Rust frontend for Subrosa. It parses Rust 2015, 2018, 2021 and 2024.
Formatting and structural linting share one syntax tree and run offline without builds or procedural macros.
Stock rustc and Clippy decide project checks.

| Crate | Guide |
| --- | --- |
| `rsc-syntax` | [Read tokens](docs/content/lexer.md), [inspect a tree](docs/content/parser.md) or [map ranges between revisions](docs/content/parser.md#map-a-place-between-revisions) |
| `rsc-fmt` | [Format a file](docs/content/formatter.md), [format a selection](docs/content/formatter.md#format-a-selection), [choose settings](docs/content/formatter.md#settings) or [compare with rustfmt](docs/content/formatter.md#differences-from-rustfmt) |
| `rsc-resolve` | [Resolve names and trace macro expansions](docs/content/parser.md#resolve-names-and-trace-macro-expansions) |
| `rsc-analysis` | [Check local bindings and expression types](docs/content/clippy.md#semantic-inputs) |
| `rsc-lint` | [Check native rules](docs/content/linter.md), [write workspace lints](docs/content/workspace-lints.md) or [compare with Clippy](docs/content/clippy.md) |

[Build and check rsc](CONTRIBUTING.md) · [Apache-2.0](LICENSE) · Third-party files keep their original licenses.
