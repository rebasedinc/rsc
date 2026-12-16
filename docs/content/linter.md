# Native lint rules for TC2

Workspace rules use versioned structural patterns (owner, 2026-12-11).
A maintainer or an agent should be able to try a rule on one file and promote the same definition to CI.
The first private milestone runs rules offline in a checkout with a type error. One `sr` executable supplies the analysis.

## Authoring and adoption

A rule has a stable name, a reason, its required inputs, and examples with exact findings.
A temporary rule belongs to the request that selects it. A permanent rule belongs in version control with its examples and policy.
Two worktrees can use different revisions of the same rule. Each gets the findings for its revision.
Reviewers can see the rule and its examples in one change. The evaluator exposes bounded operations on the declared inputs.
Workspace rules run as data. Only the host owns file and network access.

A person should see the matching code, the policy reason, and a proposed edit in the editor.
An agent should get the same rule identity, byte range, source revision, and effective policy in structured output.
A clean result names the checked scope. A stale edit requires a new proposal.

Rust's compiler performance survey identifies the wait after a small edit as the most frequent complaint in its open responses.
The annual survey also identifies storage use. Measure an edit beside an active editor and ordinary warm builds. [Compiler survey](https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results/) · [Annual survey](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results/)

Cargo documents contention between an editor check and a terminal build. It also describes the storage cost of keeping every intermediate result.
Subrosa should give equal requests one execution claim. Keep an editor's unsaved bytes private and release superseded results when their last reader finishes. [Cargo development report](https://blog.rust-lang.org/inside-rust/2026/01/07/this-development-cycle-in-cargo-1.93/)

| Authoring form | Author work | Work in a fresh checkout |
| --- | --- | --- |
| Structural pattern | Write the pattern and run its examples. | The evaluator validates the definition and dispatches it on matching syntax. |
| Rust that produces rule data | Write Rust, run an explicit preparation program, and commit its output. | The same evaluator validates and runs that output. The two forms express the same predicates. |
| Dylint library | Write Rust against compiler APIs and build a library for the matching toolchain. | Dylint loads the library in its driver. The rule can use compiler callbacks. |

The first two forms ran in the local comparison. Dylint documents its build and loading requirements. [Dylint library requirements](https://github.com/trailofbits/dylint#library-requirements)

The comparison uses two repository policies. One reports a handwritten `#[allow(...)]`. The other requires a `reason` on `#[expect(...)]`.
The current example rules also inspect conditional attributes on every target. [Workspace rule reference](workspace-lints.md#check-conditional-attributes)

```text
v1 workspace::handwritten_allow attribute allow including(cfg_attr) => Use an expectation for a scoped exception.
v1 workspace::expect_reason attribute expect including(cfg_attr) without(reason) => Give the expectation a reason.
```

The original comparison used direct attributes on a file with an unresolved function.
Both forms and the compiled-in rules returned the same byte ranges, `0..19` and `30..50`.
A comment, string, macro body, and scoped expectation produced no extra finding. Each run parsed once, visited six items, and made three rule evaluations.

A harder migration rule would identify calls to a retired API through an import alias.
It must also accept an unrelated local binding with the same spelling. That rule needs the resolved identity of the callee.
Add qualified inputs when a real rule requires them. The TC2 evaluator reports a definition error when a rule requests unavailable type information.
The two repository policies remain workspace rules. The first two built-in lints default to `Warn` and require manual review.

| Built-in lint | When it reports |
| --- | --- |
| [`sr::misplaced_expectation`](misplaced-expectation.md) | An `expect` attribute names a native rule outside the supported directive. |
| [`sr::unfulfilled_expectation`](unfulfilled-expectation.md) | A valid native directive has no matching finding in its scope. |

Adoption should start on an existing Cargo checkout. Teams can compare findings under their current policy and move one rule at a time.
A trial should compare the selected Cargo targets, features, artifacts, and test identities. Formatting must match rustfmt bytes under the project's configuration.
A native replacement for a Clippy rule must match Clippy on the qualification corpus, including the top 1,000 crates.
It keeps the rule name, configuration, levels, and source suppressions. Clippy supplies the rules that still need its analysis. [Clippy lint passes](https://doc.rust-lang.org/stable/clippy/development/lint_passes.html)

## Native owners

| Input or result | Owner and requirement |
| --- | --- |
| Source syntax | `rsc-syntax` lends the lossless tree and original byte ranges to the formatter, editor, and lint evaluator. |
| Rule execution | The rsc lint evaluator validates the version and required inputs. It dispatches enabled rules on the syntax they inspect. |
| Source selection and reuse | Subrosa owns project scope, revisions, policy, and reusable results. A rule receives only its declared inputs. |
| Unused dependencies | Subrosa's `evidence::unused::check` combines retained facts across the package's required crates and contexts. Confirmed findings have code `SR4017`. |
| Public visibility | Subrosa's evidence rows consume `unreachable_pub` under project policy. Narrowing a reachable internal API also needs qualified references from all relevant consumers. |
| Other project checks | Subrosa owns declared cfgs, feature contexts, and private dependency coverage. Each check keeps its existing evidence and diagnostic identity. |
| Applying fixes | Subrosa checks the source and rule revision, applies a pending edit through `sr fix`, and checks the result. |

In the compiler comparison, enabling one feature made an unused dependency necessary.
Enabling a public re-export made the same `pub struct` reachable through a private module.
A package with incomplete dependency evidence stays unverified. A published API can have consumers outside the checkout.

## How to spend less work

Dispatch enabled rules together on each changed item. Compute a requested fact once and share it across interested rules.
Keep reusable ranges relative to their item. An insertion before that item moves its displayed ranges in the new revision.
Include the edition, analyzer version, rule contents, and relevant policy in reuse decisions. An enclosing suppression is an input to each affected item.

Keep open syntax trees within the editor's memory budget. Use the existing Subrosa store for results that earn their disk cost.
A disabled rule adds zero traversal or stored findings. Concurrent requests with equal inputs should share work.
Deliver results only to clients whose source and policy revisions match.
With all rules disabled, the probe validates file selection and reads zero source payload bytes.

| Qualification workload | Evidence |
| --- | --- |
| Cold checkout | Compare equal rule coverage against Clippy and Dylint. Count rule preparation separately from repeated execution. |
| Unchanged request | Require zero lint evaluations. Count process starts, CPU time, peak memory, and disk bytes read, written, and retained. |
| One source edit | Limit evaluations to affected items. Compare findings and shifted ranges with a clean run. |
| One rule edit or removal | Replace findings for that rule. Keep valid results for other rules. |
| Built-in and workspace forms | Compare identical rules on identical inputs. Use the repository's 10% timing tolerance. |

The proposed editor target is 50 ms at p95 from save to first structural finding on a 10,000-line file. The floor is 200 ms.
The proposed `sr check` overhead target is at most 2% on each corpus project. The floor is 5%.
The local rule comparison measured work counts. End-to-end latency, CPU time, peak memory, and disk use still need qualification.

## A 10× toolchain workflow

Target one tenth of the reference elapsed time and process-tree CPU for the same completed developer workflow.
Report both ratios separately. Record peak resident memory, disk traffic, and retained disk bytes in their own units.
A 10× elapsed-time gain requires removing at least 90% of the reference time on the critical path.

Subrosa already owns the project model, action graph, execution claims, store, and machine budgets.
Give each result to the existing owner that can prove when another request can use it.

| Consumers | Reuse boundary | Condition for reuse |
| --- | --- | --- |
| Format, lint, editor | Borrow one syntax tree for each source revision, edition and grammar entry. Keep formatting output and lint findings separate. | Each consumer checks its own policy and configuration. An unsaved buffer belongs to its client. |
| Build, check, agent, CI | Share eligible compiler actions through Subrosa's planner and store. One worker claims an identical action. | Match the required artifact, toolchain, target, profile, features, flags, and observed inputs. A build still needs linkable output. |
| Tests | Reuse an eligible passing case through `exec::reuse`. | Verify the test identity, executable, arguments, and observed inputs. Reexecute cases with unverified effects. |
| Docs | Reuse eligible crate pages and index fragments through `exec::doc`. | Verify the inputs and fragment inventory. A public re-export can change another crate's pages or the shared index. |
| Worktrees and CI | Share validated immutable results under the store's existing trust rules. | Verify inputs and outputs. Check the authorized producer when importing a team result. |

A change to a lint rule alone should leave builds, tests, and docs reusable when their inputs agree.
A change to a private function can affect code generation, test behavior, and rendered source pages. Follow the actual inputs.
Missing evidence requires fresh work or an explicit incomplete result. A structural finding cannot certify compilation or a passing test.

1. Give Cargo and Subrosa the same checkout, lock, target, features, profile, rule coverage, and requested outputs.
2. Compare cold runs and ordinary warm caches. Let Cargo share its target directory wherever the reference workflow permits it.
3. Replay an unchanged save, a private body edit, a public API edit, a rule edit, and a second worktree.
4. Request formatting, linting, checking, building, tests, and docs. Overlap the editor and agent on the same saved revision.
5. Verify format bytes, findings, compiler verdicts, build outputs, test identities and outcomes, and documentation against clean runs.
6. Record full workflow cost, per-operation cost, and each reason for a miss. Include preparation and validation costs.

The December 10 Subrosa release rehearsal recorded these elapsed times on an Apple M1 Pro. Each row used one pair.

| Workload | Cargo | Subrosa | Cargo / Subrosa |
| --- | ---: | ---: | ---: |
| ripgrep unchanged check | 169.4 ms | 13.6 ms | 12.49× |
| ripgrep edited check | 299.1 ms | 165.7 ms | 1.81× |
| ripgrep cold check | 5.000 s | 7.155 s | 0.70× |
| ripgrep unchanged documentation | 271.0 ms | 17.9 ms | 15.17× |

The paired Subrosa checkout holds these measurements in `benchmarks/README.md`.
They establish workflow baselines. The combined native formatter and linter still need their own equal-work comparison.
For the unchanged check, process-tree CPU fell from 150.4 to 13.4 ms. Sampled peak memory fell from 15.30 to 0.23 MiB.
Host device writes fell from 1.66 to 0.49 MiB. For the edited check, writes increased from 8.46 to 10.54 MiB.

## Performance that reaches application users

Connect a proposed performance fix to an operation that the application's users perform.
For example, a request handler can collect status codes into a temporary vector just to check for a match.
A short-circuit search can remove the temporary storage and stop at the first match.
A safe fix needs the resolved iterator operations and proof that skipping later work preserves observable behavior. A projection with side effects changes that answer.

Measure the release build before and after the change on the same representative request.
Record latency and CPU per request, allocations or peak memory, and response equality.
For a dependency removal, measure build work separately from the size and startup time of the shipped executable.
These measurements belong to the application's qualification workload. Ordinary editing should pay only for the selected analysis.

## Source suppressions

Native expectations use the inert attribute (owner, 2026-12-11). Rust attaches it to an item, and rsc sees its original syntax.
Rust skips the payload. The native evaluator must validate the rule identity, scope, and whether the expectation still matches.
The following names illustrate the two rule namespaces.

```rust
#[cfg_attr(any(), expect(sr::empty_else, reason = "Keep both branches visible."))]
pub fn built_in() {}

#[cfg_attr(any(), expect(workspace::handwritten_allow, reason = "Exercise the old policy."))]
pub fn workspace() {}
```

| Candidate | Local result under `-Dwarnings` | Cost |
| --- | --- | --- |
| `cfg_attr(any(), expect(...))` | Accepted by all four compilers and their matching Clippy drivers. | Longer spelling. Rust supplies item attachment. |
| A leading `// sr:expect(...)` comment | Accepted on the same tools. | Shorter spelling. The linter must define attachment, movement, and orphan comments. |
| `cfg_attr(sr, expect(...))` | Modern strict cfg checks reported `unexpected_cfgs`. | Each workspace would need to register the cfg. |
| `#[allow(sr::empty_else)]` | Every tested tool reported `E0710`. | Stock Rust rejects the unregistered tool. |

The matrix covered stock rustc 1.78.0, stable 1.100.1, and nightlies 2026-04-01 and 2026-12-05.
Each matching Clippy driver accepted both inert attributes. Rust 1.78 rejected an active stock `#[expect]` with `E0658`.
The [conditional attribute](https://doc.rust-lang.org/reference/conditional-compilation.html#the-cfg_attr-attribute) lets that compiler skip the payload.

Run `cargo xtask compare-lint` to check all four pairs. A missing driver fails the comparison.
The fixture supplies its own `clippy.toml`. Its control checks the primary ranges of `clippy::eq_op`, `clippy::identity_op` and the configured `clippy::disallowed_names` finding.
This checks coexistence with Clippy. The [native comparisons](clippy.md) describe each candidate and its release conditions.
