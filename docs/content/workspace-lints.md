# Write and evaluate a workspace lint

A workspace rule reads the original Rust syntax. The caller supplies captured rule bytes, effective lint levels, and a parsed source revision.
The evaluator returns findings in byte order. Rules that match the same range sort by qualified name.

## Write the rule

1. Give the rule a name in the `workspace::` namespace.
2. Select a direct, parenthesized Rust attribute by its simple name.
3. Add `including(cfg_attr)` after the name to check conditional attributes too.
4. Add `without(reason)` to match only attributes without a top-level string assignment to `reason`.
5. Write the finding message after `=>`. Supply a positive and a negative source example.

```text
v1 workspace::handwritten_allow attribute allow including(cfg_attr) => Use an expectation for a scoped exception.
v1 workspace::expect_reason attribute expect including(cfg_attr) without(reason) => Give the expectation a reason.
```

Each nonblank UTF-8 line holds one definition. Spaces and tabs separate words. The reader accepts LF and CRLF.
A name starts with a lowercase ASCII letter. The remaining characters can also include digits and underscores.
A message contains printable text. The reader rejects a lone carriage return, including at the end of the file.
The reader rejects duplicate identities across all supplied files.

The `attribute` pattern reads inner and outer attributes before expansion. It matches a bare attribute path, including its raw identifier spelling.
The `attribute` pattern skips comments, string contents and macro inputs. Each option can occur once, in the order above.
A reason can use an ordinary or raw Rust string literal. Nested groups and comments cannot supply the assignment.
A rule that requests a resolved symbol or type gets a definition error at that input.

With `#[allow(dead_code)]` at byte zero on a function, the first rule reports `0..19`.
With `// #[allow(dead_code)]` above the same function, it reports nothing.
With `#[expect(dead_code, reason = "Private fixture.")]`, the second rule reports nothing.

## Match macros, methods, calls and paths

A rule can also select a use of a name in the written source.
Write the input `macro`, `method`, `call` or `path` after the rule name, then its name or path.
Use these patterns for source checks similar to `disallowed-macros`, `disallowed-methods` and `disallowed-types`. They need no build.

```text
v1 workspace::no_dbg macro dbg => Remove the debug macro before you commit.
v1 workspace::no_unwrap method unwrap => Handle the error, or use expect with a reason.
v1 workspace::no_exit call process::exit => Return an error from main.
v1 workspace::no_std_mutex path std::sync::Mutex => Use parking_lot::Mutex.
```

- `macro` selects a macro invocation in an item, a statement, an expression, a type or a pattern. The finding covers the path and the `!`.
- `method` selects a method call such as `x.unwrap()`. The finding covers the method name.
- `call` selects a call through a path such as `std::process::exit(1)`. The finding covers the path.
- `path` selects a written path in a type, an expression, a pattern, a macro call or a `use` tree. The finding covers the path.
  In a `use` group, the finding covers the leaf, such as `Mutex` in `use std::sync::{Arc, Mutex};`.

A macro, method or call matches when the written path ends with its segments. Generic arguments do not count, so `Vec::new` matches `Vec::<u8>::new()`.
A `path` also matches when its segments end a head of the written path, so `std::sync::Mutex` matches `std::sync::Mutex::new(0)`.
A `path` reports a written path once for each rule.
A segment is an ASCII identifier. A method takes one segment. These inputs take no options.
The check reads the source before expansion. A macro, call or path follows the `use` items of its module in the same file.
So `call std::process::exit` matches `exit(1)` after `use std::process::exit`, and `process::exit(1)` after `use std::process`.
A rename, `self` in a group and `use super::*` in an inline module count.
A `use` in a function body, a glob other than `use super::*`, and the imports of another file are not followed. Such a path stays as written.
A shorter path, such as `call exit`, matches each call of a function named `exit`.
A parameter or local variable named `exit` hides the import in its scope.
If a nested function tries to capture that variable, Rust reports E0434. The call still does not match the import.
A block import, function, constructor, constant or static named `exit` hides the imported value throughout the block.
These calls still match `call exit`. They do not match `call std::process::exit`.

A local module, type or type parameter named `process` hides the imported module in `process::exit`.
A trait or implementation parameter also applies inside its methods.
A function or const parameter named `process` leaves the module visible.
A record struct declares a type. A tuple struct or unit struct also declares a value constructor.
An inline module has its own imports, even inside a block. Its declarations take precedence over `use super::*`.
Within `mod left`, the rule `path left::Bag` matches `impl Bag` when the module declares `Bag`.
A generic parameter named `Bag` hides the type in that item.

A rule can inspect a [macro group](parser.md#inspect-a-macro-argument) that parses as one expression.
For example, `method unwrap` finds `x.unwrap()` in `println!("{}", x.unwrap())`.
The evaluator checks up to 32 nested calls. It skips groups such as a `macro_rules!` body that do not parse as expressions.
This check runs no macro and makes no claim about generated bindings.

To exempt a module, such as the tests, put an expectation on its declaration or at the top of its file.
The expectation covers each match in the module, also in an out-of-line module file.

```rust
#[cfg(test)]
#[cfg_attr(any(), expect(workspace::no_unwrap, reason = "A test can unwrap."))]
mod tests;
```

## Check conditional attributes

By default, `attribute expect` checks direct attributes only.
With `including(cfg_attr)`, the same rule also checks each parenthesized attribute after the condition, including those in nested `cfg_attr` lists.
The evaluator checks the written source on every host. A finding says nothing about which target or features activate the attribute.

```rust
#[cfg_attr(windows, expect(unused_variables))]
fn f() {}
```

The second example policy reports `20..44`, the bytes of `expect(unused_variables)`.
A conditional range starts at the name and ends after its own closing parenthesis.
The condition, adjacent attributes and enclosing delimiters stay outside that range.
The second rule requires a separate reason for each expectation. An unrelated argument group cannot supply one.
A native expectation controls the scope of its rule. Its `expect` payload cannot satisfy that rule.

## Call the library

1. Pass the captured definitions and policy to `Rules::compile`. Each selected workspace rule defaults to `Warn`.
2. Check `needs_syntax()` before requesting source bytes or a parse.
3. Pass the existing `rsc_syntax::SyntaxTree` to `Rules::check`. Reuse the compiled registry for other files with the same policy.
4. Associate the complete answer with the exact source, edition, rules, and policy.

An invalid definition identifies the file, physical byte range, cause, and rule name when available.
A duplicate also identifies the first definition. A control character in the message gives its exact UTF-8 byte range.
A missing message gives an empty range at the end of the line, before its line ending.

A rejected Rust parse returns one `CheckError::Syntax` with the original byte range.
The evaluator selects parser limits first, then invalid UTF-8, immediate lexical errors, stray closing delimiters, unmatched openers and immediate grammar errors.
Rust delays errors for numeric lifetimes and omitted item types. The evaluator checks those two groups last, in that order.
Within each group, the first error in source order wins.
In `const A = 0; struct S<_> {}`, the check selects `_`. The editor also keeps the missing type after `A`.
For example, in `fn f(){ let x = ; m!([}`, the check reports the unmatched `[` at `21..22`.
The [editor diagnostic list](parser.md#work-with-incomplete-input) still starts at the missing expression at `16..17`.

A source with an unresolved name or type can still produce complete structural findings.
The evaluator borrows messages from the rule definitions. The caller owns source access and edits.

## Verify a rule's examples

1. Write the expected byte ranges by hand. Use source order and exclude the end byte.
2. Compile the candidate rules with their default levels. Keep the workspace policy separate until the examples pass.
3. Call `Rules::check_file` once per example source. Keep its result for every rule that uses this example.
4. Call `verify_example` with the qualified rule name and all expected ranges. Use `&[]` for a negative example.

For this source, the first rule reports one match. The second rule finds a reason and stays silent.

```rust
#[allow(dead_code)] fn a() {}
#[expect(dead_code, reason = "Private fixture.")] fn b() {}
```

Use the completed result for both assertions.

```rust
checked.verify_example("workspace::handwritten_allow", std::slice::from_ref(&(0..19)))?;
checked.verify_example("workspace::expect_reason", &[])?;
```

An unknown or disabled rule fails even a negative example.
A mismatch identifies the rule definition, the next expected range, and the actual finding when available.
An unfulfilled expectation that names the rule also fails its example when the policy reports it.
Findings for other rules stay available. Verification reads the completed result without parsing the source or running predicates again.

## Scope and resources

An outer expectation can cover an item, field, parameter, or statement. An inner expectation can cover a file, item, or block.
The nearest matching expectation receives the finding. An expectation ends at the end of its owner.
The evaluator declines a placement whose syntax cannot establish the scope. An active expectation across an external module requires that module's source.
A `Forbid` policy rejects an expectation. A disabled rule contributes no predicate evaluations or findings. [Unfulfilled expectations](unfulfilled-expectation.md)

A native target outside the supported directive can give a [placement warning](misplaced-expectation.md). It does not suppress the target.
The evaluator checks recognized directives for references to removed rules. Either built-in can require syntax without any workspace rules.
Disabling all workspace rules and both built-ins lets the caller skip the parse.

One request accepts up to 1,024 rule files and 1,024 workspace rules. Built-ins use no workspace slots. The total definition size is at most 1 MiB.
The default work budget is 8,000,000 units. Node visits, attribute bytes, scope checks, syntax diagnostics, and dispatched predicates consume this budget.
The default output budget is 16,384 findings. A caller can set both budgets using `Limits`.
Exhaustion returns a typed error. For a named rule, the error includes the rule, origin, and source range.
The caller must discard an incomplete evaluation. An unchanged source tree can serve a new policy without another parse.

## Check expectations across module files

An expectation on `mod child;` can cover a finding in the child file. The nearest expectation for that rule owns the match.
A single-file check reports `CheckError::ExternalModule` when an active expectation needs another file.

1. Compile one registry for the selected modules. Use the same edition in each file.
2. Call `rules.prepare_module(&tree, limits.work)` for each file. Keep the result with the exact source revision and registry.
3. Assign each module instance a unique number. Two declarations can share a prepared source under different numbers.
4. Call `root.check(root_id, limits, resolve)` on the prepared root.
5. In `resolve`, use the parent number and the declaration's byte range to return the child number and prepared source.
6. Return `None` for a missing source. Discard the whole result on error.

The declaration range includes its attributes and visibility. Subrosa owns module resolution, including paths.
The evaluator visits authored declarations before expansion. It reads no files and runs no macros.
It rejects a missing child, a repeated module number, a different registry, or a different edition at the declaring file.
A successful check gives one entry per visited module. Each finding uses byte offsets in its own source.
An unfulfilled expectation points to its directive, even when the last relevant match disappeared from another file.

Preparation records each candidate attribute's name, range, placement, top-level reason and native target status once.
It keeps conditional attributes for later selections even when the initial rules check only direct attributes.
It keeps native directives, their scope boundaries, and external declarations. It borrows no source bytes after preparation.
The work budget for preparation applies to one file. The original traversal spends one unit per match, active directive, or child declaration.
The output limit applies across all modules. A declaration's attributes precede its child. The next sibling follows that child.

An active directive or match that exceeds the work budget identifies its rule and current definition.
The evaluator charges matches in definition order before it sorts the findings for display.
Work on a module link or an unmatched attribute has no responsible rule. Its error identifies the module and source range.
When every rule is off, the evaluator returns an empty root result without requesting a child.

## Update a module after a source edit

1. Call `rules.module_revision(&tree, limits.work)` for a file that you plan to edit.
2. Pass `revision.prepared()` to the linked check. Keep the revision with its tree.
3. Call `revision.update(&new_tree, limits.work)` after an edit. Use the returned revision for the changed file.
4. Check the root with the current declaration ranges and child links. Keep the prepared inputs of unchanged files.
5. Read `updated.prepared().work()` for item visits, predicate evaluations and reused subtrees.
6. Call `updated.into_prepared()` when you only need the facts. You can then release the tree.

The caller supplies both parsed trees. Each revision borrows its own tree and the original registry.
Equal bytes share recorded inputs only when both trees use the same [grammar and edition](parser.md#keep-an-open-file-for-several-readers).
The evaluator compares siblings from both ends of each changed parent. It can reuse an unchanged method inside a changed implementation.
An item without an aligned match needs a new check.

Each reused item keeps its attributes, including those outside the current selection.
The update moves the declaration ranges, directive ranges and scope boundaries with the item.
The work budget covers comparisons, one unit per copied action and one unit per 64 bytes of copied attribute names.
The next linked check applies the current enclosing expectations. A failed update leaves the previous revision available.

## Try a temporary rule across modules

1. Call `root.check_linked(root_id, limits, resolve)` for the first check. Keep the returned `CheckedModules`.
2. Give readers `checked.findings()`. They share the same report without any evaluation.
3. Compile the changed selection. Call `checked.recheck(&selection, limits)` while the source revisions and links still apply.
4. After a source edit, [update the changed module](#update-a-module-after-a-source-edit) under the original registry. Check the current links again.

A different selection uses the recorded attributes and the validated links. It needs no tree or resolver.
The evaluator checks directive targets, levels, and scopes again. A removed or forbidden target fails the request.
Each recorded directive, declaration, and candidate attribute costs one work unit. Each additional match on an attribute costs one more.
A failed request leaves the original report available. The original registry can borrow that report when the output budget permits it.
A completely disabled initial selection captured no syntax. Enabling a rule then returns `ModuleError::Unprepared` and requires preparation.

## Reuse findings after an edit

1. Call `Rules::check_file` with the current tree and limits. Keep the returned `CheckedFile` with that revision and policy.
2. Give readers its `findings()` slice. Concurrent readers can borrow the same storage.
3. Call `update` with the next tree. Read `work()` for item visits, workspace predicate dispatches, and reused item subtrees.
4. Call `new_rules.recheck(&previous, limits)` to apply another compiled policy to the same tree.

An identical tree shares the previous findings with zero lint evaluations. Equal bytes also permit reuse within one grammar and edition.
After an edit, the evaluator compares siblings at the same position from either end of each changed parent.
It reuses an item only when the original bytes match. It can reuse a method inside a changed implementation or module.
It compares the imports of the two aligned modules before it reuses their children.
If an import changes, it checks each dependent item again. An unchanged inline module without `use super::*` can keep its findings.
Each reused subtree counts once. Items that do not align can require a new check. A different grammar or edition requires a clean check.

A retained result records directives, matches, unfulfilled expectations, and external module declarations in evaluation order.
A reused match keeps its byte range relative to the item. An expectation inside that item still owns its matches.
The evaluator applies current enclosing expectations to the remaining matches. Removing a file expectation can expose a previously hidden finding.
An active expectation that reaches an external module still requires the module source.

The work budget covers visits to both trees, each 64 bytes compared, and each event replayed.
Each `CheckedFile` retains events. Each event requires a match, a scope check, or a module visit.
The evaluator applies the output limit in evaluation order before it sorts findings for display.
An incomplete update leaves the previous result available to its readers. A caller must identify the revision before delivering it.

## Change the policy on the same source

`Rules::recheck` borrows the earlier tree and the new rule definitions. The previous answer stays available to other readers.
A v1 predicate can reuse matches when its qualified name, attribute name, `including(cfg_attr)` and `without(reason)` settings agree.
The new policy supplies the message, severity, and definition location. The evaluator checks retained expectations against the new rule identities and levels.

Changing messages or severity requires no syntax walk when the same patterns remain active in the same order.
If the new selection includes syntax rules, a change of patterns or rule order requires a clean check.
For attribute rules alone, reordering or disabling rules requires no syntax walk.
A new or changed attribute predicate requires one walk of the retained tree. Only new, changed, or newly enabled predicates run.
Enabling `sr::unfulfilled_expectation` also requires a walk to recover scopes that previously produced no finding.
A policy with every rule disabled skips the source. The next active policy starts a clean check.

For example, change one rule from `attribute allow` to `attribute expect`.
The evaluator checks the new rule on each `expect` attribute. It discards the rule's previous matches on `allow` attributes.
Another rule on `expect` keeps its matches. The evaluator also knows where that rule did not match.
The work budget covers retained events and new checks, including built-ins. `work().predicates` counts only workspace predicates that ran.

Subrosa owns project selection, the lifetime of shared results, and checked edits. Its CLI integration is private development work.
