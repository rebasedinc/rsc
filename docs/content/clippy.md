# Compare native rules with Clippy

Clippy still supplies every Clippy diagnostic. The [comparison API](../../crates/rsc-lint/src/clippy.rs) has no entry in the active registry.
A comparison starts no process. It cannot fail a project check, claim an expectation or authorize an edit.

## Inputs and scope

1. Select the same package, source revision, edition, Clippy configuration and levels for both checks.
2. Use `SourcePolicy::read` on the compiler-validated file. Supply the host's activation decision for each conditional payload.
3. Supply the selected driver's qualified rule and group names. Include the aliases of that driver.
4. Use `crate_level` for a package check. Use `at` for an authored binding or operator.
5. Compare the ordered names, levels, messages, original primary ranges and applicable suggestions. Count duplicate reports.

An outer attribute on the first item does not control Cargo warnings at byte zero.
For a binary operation, query the operator. The left operand can have a different level.
A match arm can end without a comma. Its suppression ends before the next arm.
The last applicable rule or group wins. The `warnings` group acts on a warning.
A matching expectation returns its marker range. Clippy checks fulfillment and reports stale expectations.

The host must resolve active code, inherited levels, external module policy, version support and configuration.
Clippy still validates forbidden overrides, aliases, macros and command-line exceptions.
A work limit, syntax error or unsupported directive scope makes the comparison incomplete.
The index borrows names from one tree. Rebuild it when the source or activation decisions change.

## Literal checks

Each row uses the `clippy::` namespace. Enable the rule at warning level for the positive and negative cases.

| Rule | Positive case | Negative case |
| --- | --- | --- |
| `negative_feature_names` | `no-std` gives `std`. | `nostd` and `no-` have no replacement. |
| `redundant_feature_names` | `with-x-support` gives `x-support` and `with-x`. | `support-x` keeps its name. |
| `cargo_common_metadata` | An empty description gives one description warning. | A license file satisfies the license requirement. |
| `allow_attributes` | `#[allow(dead_code)]` selects `allow` at `2..7`. | `#![allow(dead_code)]` is an inner attribute. |
| `allow_attributes_without_reason` | `#[expect(dead_code)]` selects the entire attribute. | `#[allow(dead_code, reason="fixture")]` supplies a reason. |
| `disallowed_names` | The local binding in `let foo = 1;` uses a default name. | `let r#foo = 1;` preserves its raw spelling. |
| `identity_op` | `u8_value & 255` keeps every bit. | `u16_value & 255` removes the high byte. |

Use resolved Cargo metadata, including inherited fields and implicit features. The two feature rules and the metadata rule default to allow.
Check each package once per selected configuration. A prefix check precedes a suffix check.
The negative prefixes are `no-`, `no_`, `not-` and `not_`. The redundant prefixes use `use` or `with` and the same separators.
The redundant suffixes are `-support` and `_support`.
Clippy anchors the package reports at byte zero of the configuration file or crate root in the comparison fixtures.

The metadata rule checks the description, license or license file, repository, keywords and categories.
Each list requires a nonempty entry. Set `cargo-ignore-publish = true` to include private packages in that check.
Both attribute rules default to allow. Select active sites that support expectations and reasons, starting at Rust 1.81.
A conditional attribute can report the payload alone. An inert native expectation never changes Clippy policy.

The two semantic comparisons require independent binding, type and constant facts.
Supply an eligible local binding outside test and external macro contexts. The defaults are `foo`, `baz` and `quux`.
The `disallowed-names` setting replaces the defaults. An entry of `".."` keeps them.
Use the actual primitive integer width and signedness. Exclude overloaded operators and unresolved facts.
A known nonconstant operand differs from missing analysis. A shift such as `1 << 0` can express a bit mask.
The driver still supplies diagnostic suggestions and edits.

## Release condition

A comparison on extracted inputs cannot establish complete project equivalence.
Each rule needs equal findings on the corpus and top 1,000 crates under the same configuration, levels and suppressions.
A semantic rule also needs qualified analysis. The host must report each owned finding once.
The [literal tests](../../crates/rsc-lint/tests/clippy.rs) and `cargo xtask compare-lint` protect the controls during development.
