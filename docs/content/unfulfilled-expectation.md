# `sr::unfulfilled_expectation`

This built-in diagnostic reports an active native expectation whose target produced no finding in its scope. Its default level is `Warn`.
The result identifies the rule that the author expected and the byte range of the entire directive.
Other valid findings in the same file remain available. A [misplaced expectation](misplaced-expectation.md) never opens a native scope.

Suppose the workspace enables a rule named `workspace::no_allow` for handwritten `allow` attributes.
This item gives one unfulfilled expectation.

```rust
#[cfg_attr(any(), expect(workspace::no_allow, reason = "Check the old exception."))]
fn example() {}
```

This item fulfills the same expectation.

```rust
#[cfg_attr(any(), expect(workspace::no_allow, reason = "Check the old exception."))]
#[allow(dead_code)]
fn example() {}
```

Remove an obsolete directive after reviewing the current policy. This diagnostic requires manual review.
Removing a rule definition leaves an unknown target. An unknown target or an invalid scope gives a policy error.
An expectation that names this diagnostic gives a policy error. A disabled target skips fulfillment checks.
