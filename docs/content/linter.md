# Native lint rules

Use `rsc-lint` to check a parsed file offline. Structural checks need no build or procedural macro execution.

| Kind | Entry point | Reference |
| --- | --- | --- |
| `workspace::` rules | `Rules::compile` and `Rules::check` | [Write a rule](workspace-lints.md#write-the-rule) |
| Built-in `sr::` lints | `Rules::check` | [Review expectations](#built-in-lints) |
| Native Clippy comparisons | `verified::check_crate` | [Check a crate](clippy.md#check-a-crate) |

The host supplies files, `cfg` and lint levels. Each finding gives the rule, level, original byte range and an optional edit.
The host controls reuse and checks the revision before a write.
Clippy decides project checks. Native Clippy comparisons authorize no writes.

## Workspace rules

Workspace rules are versioned patterns. They cannot read files or start processes.
`Rules::compile` rejects requests for semantic facts such as the resolved callee.
Check [positive and negative examples](workspace-lints.md#verify-a-rules-examples) before you enable a rule.

## Built-in lints

| Lint | When it reports |
| --- | --- |
| [`sr::misplaced_expectation`](misplaced-expectation.md) | An `expect` attribute names a native rule outside the supported directive. |
| [`sr::unfulfilled_expectation`](unfulfilled-expectation.md) | A valid native directive has no matching finding in its scope. |

Both default to `Warn` and need manual review.

## Source suppressions

Enable the [`workspace::handwritten_allow` rule](workspace-lints.md#write-the-rule).
This expectation suppresses its finding on `#[allow(dead_code)]`. Rust skips the payload because `any()` is false.

```rust
#[cfg_attr(any(), expect(workspace::handwritten_allow, reason = "Keep this migration fixture."))]
#[allow(dead_code)]
fn example() {}
```

Removing `#[allow(dead_code)]` leaves an unfulfilled expectation. Removing the rule definition gives a policy error.
[`cargo xtask compare-lint`](../../CONTRIBUTING.md#native-lint-expectations) checks the wrapper under `-Dwarnings` on four rustc and Clippy pairs, starting with Rust 1.78.0.
