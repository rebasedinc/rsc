# Native lint rules

`rsc-lint` checks Rust source without a compiler process. It holds three kinds of rules.

| Kind | Entry point | Reference |
| --- | --- | --- |
| Workspace rules that a team writes as data | `Rules::compile` and `Rules::check` | [Workspace lints](workspace-lints.md) |
| Built-in `sr::` lints | `Rules::check` | The table below |
| Native Clippy rules | `verified::check_crate` | [Native Clippy rules](clippy.md) |

A host such as Subrosa owns the project: its files, `cfg`, levels, reuse and writes. `rsc-lint` reads only the inputs that the host supplies.
A finding has a rule name, a level, a byte range in the original file and an optional edit. The host applies an edit only after it checks the source revision.

## Workspace rules

A workspace rule is a versioned structural pattern. It runs as data, so it cannot read files or start a process.
A rule has a stable name, a message and examples with exact findings. A maintainer or an agent can try a rule on one file and then use the same definition in CI.

```text
v1 workspace::handwritten_allow attribute allow including(cfg_attr) => Use an expectation for a scoped exception.
v1 workspace::expect_reason attribute expect including(cfg_attr) without(reason) => Give the expectation a reason.
```

A rule that needs a fact the syntax does not give, such as the resolved callee of a call, gets a definition error.

## Built-in lints

| Lint | When it reports |
| --- | --- |
| [`sr::misplaced_expectation`](misplaced-expectation.md) | An `expect` attribute names a native rule outside the supported directive. |
| [`sr::unfulfilled_expectation`](unfulfilled-expectation.md) | A valid native directive has no matching finding in its scope. |

Both default to `Warn` and need manual review.

## Source suppressions

A native expectation uses an inert attribute. Rust attaches it to the item and skips the payload. `rsc-lint` reads the original syntax.

```rust
#[cfg_attr(any(), expect(sr::empty_else, reason = "Keep both branches visible."))]
pub fn built_in() {}

#[cfg_attr(any(), expect(workspace::handwritten_allow, reason = "Exercise the old policy."))]
pub fn workspace() {}
```

Stock rustc from 1.78.0 and each matching Clippy driver accept this form under `-Dwarnings`.
A registered tool name such as `#[allow(sr::empty_else)]` fails with `E0710`, and `cfg_attr(sr, ...)` gives `unexpected_cfgs`.
`cargo xtask compare-lint` checks the form on four compiler and Clippy pairs.

## Owners

| Input or result | Owner |
| --- | --- |
| Syntax tree and byte ranges | `rsc-syntax`, shared with the formatter and the editor |
| Module tree, names and visibility | `rsc-resolve` |
| Types of expressions and local names | `rsc-analysis`, on the names of `rsc-resolve` |
| Rule evaluation, catalog and suppressions | `rsc-lint` |
| Project scope, levels, reuse, display and `sr fix` | The host |
