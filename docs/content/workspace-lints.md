# Write and evaluate a workspace lint

A workspace rule reads the original Rust syntax. The caller supplies captured rule bytes, effective lint levels, and a parsed source revision.
The evaluator returns findings in byte order. Rules that match the same range sort by qualified name.

## Write the rule

1. Give the rule a name in the `workspace::` namespace.
2. Select a direct, parenthesized Rust attribute by its simple name.
3. Add `without(reason)` to match only attributes without a top-level string assignment to `reason`.
4. Write the finding message after `=>`. Supply a positive and a negative source example.

```text
v1 workspace::handwritten_allow attribute allow => Use an expectation for a scoped exception.
v1 workspace::expect_reason attribute expect without(reason) => Give the expectation a reason.
```

Each nonblank UTF-8 line holds one definition. Spaces and tabs separate words. The reader accepts LF and CRLF.
A name starts with a lowercase ASCII letter. The remaining characters can also include digits and underscores.
A message contains printable text. The reader rejects duplicate identities across all supplied files.

The `attribute` pattern reads inner and outer attributes before expansion. It matches a bare attribute path, including its raw identifier spelling.
Comments, string contents, and macro token trees supply no Rust attribute nodes. The evaluator skips entire macro token trees and checks `cfg_attr` before expansion.
A reason can use an ordinary or raw Rust string literal. Nested groups and comments cannot supply the assignment.
A rule that requests a resolved symbol or type gets a definition error at that input.

With `#[allow(dead_code)]` at byte zero on a function, the first rule reports `0..19`.
With `// #[allow(dead_code)]` above the same function, it reports nothing.
With `#[expect(dead_code, reason = "Private fixture.")]`, the second rule reports nothing.

## Call the library

1. Pass the captured definitions and policy to `Rules::compile`. Each selected workspace rule defaults to `Warn`.
2. Check `needs_syntax()` before requesting source bytes or a parse.
3. Pass the existing `rsc_syntax::SyntaxTree` to `Rules::check`. Reuse the compiled registry for other files with the same policy.
4. Associate the complete answer with the exact source, edition, rules, and policy.

An invalid definition identifies the file, physical byte range, cause, and rule name when available.
A duplicate also identifies the first definition. A rejected Rust parse gives a typed syntax error.
A source with an unresolved name or type can still produce complete structural findings.
The evaluator borrows messages from the rule definitions. The caller owns source access and edits.

## Scope and resources

An outer expectation can cover an item, field, parameter, or statement. An inner expectation can cover a file, item, or block.
The nearest matching expectation receives the finding. An expectation ends at the end of its owner.
The evaluator declines a placement whose syntax cannot establish the scope. An active expectation across an external module requires that module's source.
A `Forbid` policy rejects an expectation. A disabled rule contributes no predicate evaluations or findings. [Unfulfilled expectations](unfulfilled-expectation.md)

The built-in expectation check also checks references to removed rules. It needs syntax even when the workspace selects no attribute patterns.
Disabling all rules, including this built-in, lets the caller skip the parse.

One request accepts up to 1,024 rule files and 1,024 workspace rules. The total definition size is at most 1 MiB.
The default work budget is 8,000,000 units. Node visits, attribute bytes, scope checks, syntax diagnostics, and dispatched predicates consume this budget.
The default output budget is 16,384 findings. A caller can set both budgets using `Limits`.
Exhaustion returns a typed error. For a named rule, the error includes the rule, origin, and source range.
The caller must discard an incomplete evaluation. An unchanged source tree can serve a new policy without another parse.

## Reuse findings after an edit

1. Call `Rules::check_file` with the current tree and limits. Keep the returned `CheckedFile` with that revision and policy.
2. Give readers its `findings()` slice. Concurrent readers can borrow the same storage.
3. Call `update` with the next tree. Read `work()` for item visits, workspace predicate dispatches, and reused top-level items.
4. Start a new check when the compiled policy changes.

An identical tree shares the previous findings with zero lint evaluations. Equal bytes under the same edition also allow reuse.
Across an edit, the evaluator compares top-level items at their positions from each end of the file.
An item matching either position keeps its findings at their new offsets. Other items run again.
A changed top-level module includes its nested items. A file-wide conditional attribute or an edition change selects a clean evaluation.
An incomplete update leaves the previous result available to its readers. A caller must identify the revision before delivering it.
The budget charges each compared 64 bytes, each top-level item visit, and each copied finding.

Subrosa owns project selection, the lifetime of shared results, and checked edits. Its CLI integration is private development work.
