# `sr::misplaced_expectation`

This built-in lint warns when an `expect` attribute names a native rule outside the supported directive.
Its default level is `Warn`. The misplaced attribute cannot suppress a native finding.

## What the lint checks

A top-level argument must name `sr::name` or `workspace::name` with a valid [rule identifier](workspace-lints.md#write-the-rule).
The two colons must touch. The lint checks the spelling even when the project has no definition for that name.
It reports an attribute once, regardless of how many native targets it contains.

For example, this direct attribute at byte zero gives one warning at `0..40`.

```rust
#[expect(workspace::a, reason = "case")]
fn example() {}
```

Inside `cfg_attr`, the warning covers the name and arguments of the misplaced attribute.
This example gives one warning at `20..57`. The evaluator checks the written source on every host.

```rust
#[cfg_attr(windows, expect(workspace::a, reason = "case"))]
fn example() {}
```

Ordinary Rust and Clippy targets do not trigger this warning.
A string, comment, nested argument or macro input cannot supply a native target.

```rust
#[expect(dead_code, clippy::needless_return, reason = "workspace::a")]
fn example() {}
```

## Review the expectation

1. Check the rule name and the finding that the author intended to suppress.
2. Keep any Rust and Clippy targets in their original attributes.
3. Use a separate native directive only when the exception applies to the entire intended scope.
4. Check the revised source under the same policy.

For a workspace rule `workspace::a` that reports handwritten allowances, the following directive suppresses the finding.

```rust
#[cfg_attr(any(), expect(workspace::a, reason = "Preserve this migration fixture."))]
#[allow(dead_code)]
fn example() {}
```

The native evaluator validates the directive and its target. A malformed native directive or an unknown target there gives a policy error.
A valid directive with no match can give an [unfulfilled expectation](unfulfilled-expectation.md).
This lint offers no automatic edit. Moving a conditional target can change which findings the directive hides.
