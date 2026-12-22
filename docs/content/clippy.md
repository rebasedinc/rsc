# Native Clippy rules

`rsc-lint` ports Clippy rules to the syntax tree and to the facts of `rsc-resolve` and `rsc-analysis`. It starts no process.
Until the [release condition](#release-condition) holds, Clippy decides each project result. A native finding cannot fail a project check, claim an expectation or authorize an edit.

[Crate check](#check-a-crate) · [Rule catalog](#discover-rules) · [Policy](#inputs-and-scope) · [Examples](#comparison-cases) · [Macro arguments](#check-a-macro-argument) · [Types](#semantic-inputs) · [Differences](#differences-from-clippy)

## Compatibility rule

Match Clippy where its result is correct and gives the best form of the Rust code.
Differ only where the native result is correct and the Clippy result is not, or where the native result is provably better.
Each [difference](#differences-from-clippy) names the pinned driver result, a counterexample and a control.
A missing required fact leaves the comparison incomplete. Count these cases separately from differences.

## Check a crate

[`verified::check_crate`](../../crates/rsc-lint/src/clippy/source/verified/package.rs) checks one crate as the
driver does in one build without tests. A host calls it once for each crate.

1. Read the module facts with `rsc_resolve::Crate::read`. Supply the edition, the external crates and the host `cfg`.
2. Supply a `Package` with the minimum Rust minor version, `clippy.toml` settings, external crates and format macros.
3. Supply the level of each rule before source attributes. Read it from the Cargo `[lints]` table and the command line.

The check runs each group, `SourceChecks`, `AttributeChecks` and `types::Limits` on each module file.
The attributes of the crate root, of each `mod` item above a file and of the file then decide each level.
After expansion, the check skips inactive code and `#[test]` functions.
Rules that run before expansion, such as `non_minimal_cfg`, can report removed code.
A rule that reads the level of another rule, such as `question_mark` with `question_mark_used`, reads the file level.
A file with a syntax error gives its error and no finding.

## Discover rules

`Rules::catalog` lists the built-ins, project definitions and pinned Clippy rules. It includes rules with level `allow`.
`catalog::CHANNEL` identifies the driver. Each row names its provider, default, description and groups.
`Entry::selectors` includes the rule, its groups, the `clippy::all` group alias where applicable and verified historical names.
For example, `clippy::large_stack_frames` selects `clippy::large_unopt_stack_frames` on the pin.
The effective policy retains the setting that won. The old spelling creates no second rule.
A renamed selector can still cause the compiler to report `renamed_and_removed_lints`.
Removed rules and rules that moved to rustc supply no Clippy selector.

Use the [catalog procedure](../../CONTRIBUTING.md#check-the-clippy-catalog) to compare installed drivers and review an upgrade.
Normal requests use the checked-in data. Driver help alone cannot establish equivalent behavior.

### A changed rule under the same name

On Rust 1.100.1, `clippy::extend_with_drain` checks vectors. The pinned driver also checks `VecDeque` and `BinaryHeap`.
Check the resolved types and arguments. A partial range and a different destination type must stay silent.

The pinned driver can suggest `destination.append(&mut source)` for `destination.extend(source.drain())`.
For a binary heap, the [pinned implementation](https://github.com/rust-lang/rust/blob/61893d563/library/alloc/src/collections/binary_heap/mod.rs#L999) swaps the heaps when the destination has fewer elements.
An empty destination can take the source's reserved capacity. A later `source.capacity()` can observe that change.
Compare an empty destination with a larger one. Successful compilation alone cannot authorize the edit.

## Inputs and scope

`check_crate` applies these steps. A host that compares one rule alone applies them itself.

1. Select the same package, source revision, edition, Clippy configuration and levels for both checks.
2. Use `SourcePolicy::read` on the compiler-validated file. Supply the host's activation decision for each conditional payload.
3. Supply the selected driver's qualified rule and group names. Include the aliases of that driver.
4. Use `crate_level` for a package check. Use `at` for an authored binding, operator or literal.
5. Compare the ordered names, levels, messages, original primary ranges and applicable suggestions. Count duplicate reports.

An outer attribute on the first item does not control Cargo warnings at byte zero.
For a binary operation, query the operator. The left operand can have a different level.
A match arm can end without a comma. Its suppression ends before the next arm.
The last applicable rule or group wins. The `warnings` group acts on a warning.
A matching expectation returns its marker range. Clippy checks fulfillment and reports stale expectations.

For external modules, keep the rule level and the `warnings` level separate until the final site.
A child can change either setting. A parent expectation still belongs to its original file.

1. Start `RulePolicy::new` with the project rule level and the separate `warnings` level. The latter defaults to `Warn`.
2. Call `RulePolicy::at` on each module declaration. Reuse the result for the sites in that child.
3. Call `at` at the candidate, then `decision`. For a package check, call `RulePolicy::crate_level` on the root instead.
4. Read the expectation range in the returned module. Project settings have no module.

For a driver with command-line limits, call `with_limits` after `new`. Supply the original levels before the cap.
Apply `--cap-lints` after source directives. A cap of `warn` lowers even a source denial.
The driver disables ordinary warning output for `-A warnings`, including warnings from a capped denial.
A matching `--force-warn` on the rule or its group takes precedence over the cap and source directives.
A command-line limit that changes the decision has no source module.

Before comparing a disabled rule, call `RulePolicy::blocks_suppression` on each file with the original project settings.
A project prohibition, a forced warning, or a source override can leave a report after `-A`.
Keep the entire driver result on any conflict, including an expectation for the rule, a group or `warnings`.
A source `deny(warnings)` or `forbid(warnings)` can give the first warning the location of the directive.
Removing that warning can move the location to a different rule. Keep the driver result in this case.
Keep it when expansion or source coverage is incomplete. A clear result applies only to the indexed directives.

The host must resolve active code, module identities, initial levels, version support and configuration.
Clippy still validates forbidden overrides, aliases, macros and command-line exceptions.
A work limit, syntax error or unsupported directive scope makes the comparison incomplete.
The index borrows names from one tree. Rebuild it when the source or activation decisions change.

## Comparison cases

Each row uses the `clippy::` namespace. Enable the rule at warning level for the positive and negative cases.

| Rule | Positive case | Negative case |
| --- | --- | --- |
| `negative_feature_names` | `no-std` gives `std`. | `nostd` and `no-` have no replacement. |
| `redundant_feature_names` | `with-x-support` gives `x-support` and `with-x`. | `support-x` keeps its name. |
| `cargo_common_metadata` | An empty description gives one description warning. | A license file satisfies the license requirement. |
| `allow_attributes` | `#[allow(dead_code)]` selects `allow` at `2..7`. | `#![allow(dead_code)]` is an inner attribute. |
| `allow_attributes_without_reason` | `#[expect(dead_code)]` selects the entire attribute. | `#[allow(dead_code, reason="fixture")]` supplies a reason. |
| `needless_pub_self` | `pub(self) mod m {}` needs no visibility. | A field has a different scope. |
| `pub_with_shorthand` | `pub(crate)` gives `pub(in crate)`. | `pub` has no restriction. |
| `pub_without_shorthand` | `pub(in super)` gives `pub(super)`. | `pub(in crate::parent)` has no shorthand. |
| `pub_use` | `pub use std::fmt;` exports the module. | `pub(crate) use std::fmt;` restricts access. |
| `single_component_path_imports` | `use core;` can be redundant from Rust 2018. | A later `use self::core::fmt;` uses the binding. |
| `unnecessary_self_imports` | `use std::fmt::{self};` imports only the module. | `use std::fmt::{self, Debug};` also imports a trait. |
| `unsafe_removed_from_name` | `use std::cell::UnsafeCell as Cell;` removes the warning in the name. | The alias `OtherUnsafeCell` retains it. |
| `inline_modules` | `mod detail {}` defines an inline module. | `mod detail;` names an external module. |
| `partial_pub_fields` | `struct S(u8, pub u16);` mixes two field policies. | Two private fields agree. |
| `field_scoped_visibility_modifiers` | `pub(super)` on a struct field restricts access. | `pub(self)` keeps the field private. |
| `single_char_lifetime_names` | `fn f<'x>() {}` declares a short lifetime name. | A reference to `'x` declares no lifetime. |
| `disallowed_names` | The local binding in `let foo = 1;` uses a default name. | `let r#foo = 1;` preserves its raw spelling. |
| `identity_op` | `u8_value & 255` keeps every bit. | `u16_value & 255` removes the high byte. |
| `double_comparisons` | For integers, `a < b \|\| a > b` gives `a != b`. | A NaN makes both comparisons false and the replacement true. |
| `manual_dangling_ptr` | `4 as *const u32` matches a target alignment of four. | `1 as *const u32` has a different address on that target. |
| `eq_op` | `x == x` reads the same binding twice. | Two calls to `next()` can give different values. |
| `erasing_op` | `0 / x` always gives zero when it succeeds. | `x / 0` cannot give zero. |
| `integer_division` | Two primitive integers in `x / y` trigger the rule. | A reference in `x / &y` excludes the operation. |
| `modulo_one` | `x % 1` gives zero. | `x % (2 - 1)` has no literal divisor. |
| `zero_prefixed_literal` | `01` gives `1` and `0o1`. | `00` contains no nonzero digit. |
| `mixed_case_hex_literals` | `0xAb` mixes cases. | `0xAB` uses one case. |
| `unreadable_literal` | `123456` gives `123_456`. | `12345` needs no separator. |
| `inconsistent_digit_grouping` | `123_45` gives `12_345`. | `1_234` has a short leading group. |
| `large_digit_groups` | `1.12345_6` gives `1.123_456`. | `1_2345` uses four digits per full group. |
| `unusual_byte_groupings` | `0xABC_D` gives `0xABCD`. | `0b1101_1` can describe bit fields. |
| `mistyped_literal_suffixes` | `255_8` gives `255_u8`. | `256_8` exceeds the range of an eight-bit integer. |
| `separated_literal_suffix` | `1_u8` gives `1u8`. | `1u8` has no separator. |
| `unseparated_literal_suffix` | `1u8` gives `1_u8`. | `1_u8` has a separator. |
| `decimal_literal_representation` | `65535` gives `0xFFFF`. | `255` falls below the default threshold. |
| `builtin_type_shadow` | `fn f<u32>()` shadows a primitive. | `Vec<u32>` uses a type argument. |
| `redundant_pattern` | `r#type @ _` keeps `r#type`. | `name @ 1` also tests a value. |
| `redundant_at_rest_pattern` | `[items @ ..]` binds the entire slice. | `[_, tail @ ..]` omits one element. |
| `unneeded_field_pattern` | `Record { x, y: _, .. }` ignores `y`. | `Record { x, .. }` has no explicit wildcard. |
| `unneeded_wildcard_pattern` | `(_, .., _)` has a wildcard on each side of the rest. | `(a, .., b)` binds both ends. |
| `precedence` | `a + b << c` gives `(a + b) << c`. | `(a + b) << c` already specifies the grouping. |
| `precedence_bits` | `a << b ^ c >> d` gives `(a << b) ^ (c >> d)`. | `a << b >> c` chains two shifts. |
| `suspicious_assignment_formatting` | `x =-y` puts the minus next to the assignment. | `x = -y` separates the operators. |
| `suspicious_unary_op_formatting` | `x +- y` puts the space after the minus. | `x + -y` attaches the minus to its operand. |
| `possible_missing_else` | `if a {} if b {}` leaves a gap on one line. | A line break separates the statements. |
| `suspicious_else_formatting` | A line break between `else` and `if` can hide the branch. | A comment between branches excludes the gap. |
| `possible_missing_comma` | An array element continues with `-` at the same column on the next line. | A deeper indentation indicates a continuation. |
| `multi_assignments` | `u = n = 1` assigns twice. | `u = n += 1` uses a compound operation. |
| `else_if_without_else` | The last `else if` has no final alternative. | A final `else {}` supplies that alternative. |
| `needless_else` | The branch `else { }` is empty. | A comment can explain the empty branch. |
| `let_with_type_underscore` | `let x: _ = 1;` specifies an inferred type. | `let x: i32 = 1;` specifies the type. |
| `double_parens` | `f((x))` encloses one argument twice. | `f((x,))` passes a tuple. |
| `needless_raw_strings` | `br#"bytes"#` gives `b"bytes"`. | `r"\n"` needs the backslash. |
| `needless_raw_string_hashes` | `r#"\d+"#` gives `r"\d+"` under the default setting. | `r#"a"b"#` needs its hashes. |
| `octal_escapes` | `b"\01"` contains a null byte and one digit. | `b"\\01"` starts with a literal backslash. |
| `tabs_in_doc_comments` | Two adjacent tabs in a doc comment give one warning. | An ordinary comment has no documentation effect. |
| `empty_line_after_doc_comments` | A blank line separates `/// Text` from its function. | A paragraph inside a block comment stays intact. |
| `empty_line_after_outer_attr` | A blank line separates `#[inline]` from its function. | A line break alone keeps the attribute attached. |
| `cfg_not_test` | `#[cfg(not(test))]` excludes an item from tests. | `#[cfg(any(test, not(test)))]` includes both modes. |
| `almost_complete_range` | `'a'..'z'` excludes `'z'`. | `'a'..='z'` includes both bounds. |
| `int_plus_one` | `low + 1 <= high` uses a one-unit offset. | `low + 2 <= high` has a different boundary. |
| `inline_trait_bounds` | `fn f<T: Copy>()` declares a bound on the parameter. | `fn f<T>() where T: Copy` uses a separate clause. |
| `multiple_bound_locations` | `fn f<T: Copy>() where T: Send` splits the bounds on `T`. | A predicate on `T::Item` constrains the associated type. |
| `needless_arbitrary_self_type` | `self: &'ctx mut Self` can use `&'ctx mut self`. | `self: Box<Self>` needs the explicit type. |
| `just_underscores_and_digits` | `let _123 = 1;` names a local. | `_name2` includes letters. |
| `option_env_unwrap` | `option_env!("KEY").unwrap()` can panic when the variable is absent. | `unwrap_or("default")` supplies a value. |
| `redundant_field_names` | `Data { value: value }` repeats the name. | `Data { value: other.value }` reads a field. |
| `redundant_static_lifetimes` | `const TEXT: &'static str = "t";` repeats the default. | A function parameter can require `'static`. |
| `suspicious_operation_groupings` | `a.x == b.x && a.y == b.x` repeats `b.x`. | `a.x == b.x && a.y == b.y` compares both coordinates. |
| `unnested_or_patterns` | `Some(1) \| Some(2)` can share the constructor. | `Some(1) \| None` has two constructors. |
| `unused_rounding` | `1.0_f32.round()` keeps the value. | `2.5_f64.ceil()` changes it. |
| `unused_unit` | A function can omit `-> ()` and a final `()`. | `((),)` is a tuple. |

## Compare a group of source rules

1. Parse each validated file once. Index its source directives with `SourcePolicy`.
2. Start one `SourceChecks` per file. Supply its numeric options, raw string preference and directory for child modules.
   Use the driver's path spelling. For `src/util.rs` and `src/util/mod.rs`, the directory is `src/util`.
3. Call `minimum` with the package's minimum Rust version. Call `select` with the rules that can contribute.
   Include local overrides of a package setting. Enable `option_env_unwrap` only at verified calls to the built-in macro.
4. Visit active authored nodes in preorder. Exclude expansions and unresolved conditions.
   The caller must verify the entire item, including its fields. A single active item can contain inactive children.
5. Resolve each selected match at `site`. A field can have a zero-width range and use the enclosing struct's policy.
   Shared predicates can return other rules. The raw string and rest pattern checks also need the competing policy.
6. Keep `late` findings in visit order. Report them after all early findings, including those from verified macro occurrences.
   For `unused_unit`, the tail expression precedes explicit returns and return types. An inline trait bound can contain a unit return type.
7. Request `edits` only for a retained match. Keep overlapping alternatives separate.
   Retain comments and any newline that ends a line comment. Keep the warning if the edit would lose either.

Add a positive case and a near miss to the shared [fixture](../../crates/rsc-lint/tests/fixtures/stock/spelling.rs).
Write the expected results independently for [spelling](../../crates/rsc-lint/tests/fixtures/spelling.rs) or [structure](../../crates/rsc-lint/tests/fixtures/structure.rs).
Run `cargo xtask compare-lint clippy::unused_unit` for this fixture or `cargo xtask compare-lint --pinned` for all fixtures.
The native test compares each selected rule separately with its findings in the group. Both runs use the same source policy.

An octal warning has two alternatives. The second keeps the original bytes. For `b"\01"`, use `b"\x001"`.
The pinned driver suggests `b"\x0001"`. That adds a digit after the null byte.
Require review for both alternatives and for a suspected coordinate error. A coordinate change can reverse a comparison.
Keep pattern alternatives in order. An edit that combines two independent differences can accept new values.

The [range check](../../crates/rsc-lint/src/clippy/source/expressions.rs) recognizes ASCII letters and digits in character and byte ranges.
Review the endpoint before you change `..` to `..=`. Only the operator changes. All comments stay in place.
For an integer offset, review overflow and overloaded operators. With overflow checks, `low + 1` can panic when `low` equals `u8::MAX`.
The strict comparison `low < high` omits the addition. The check keeps the warning and withholds the replacement.

The [blank line checks](../../crates/rsc-lint/src/clippy/source/items/spacing.rs) label the declaration that owns the attribute.
Review all gaps in that warning together. The proposed edits remove only whitespace. They preserve comments and the final line ending.
A forwarded doc comment becomes an outer attribute. Exclude generated items and attributes that lose their original range.
The check recognizes an inactive `cfg_attr(any(), ...)`. Other conditional attributes need verified ranges.

## Check imports

The [import checks](../../crates/rsc-lint/src/clippy/source/items/imports.rs) share the item walk.
The single-component rule first indexes the complete file for later references. Start at the file node.
Supply all active siblings and paths. Exclude incomplete modules and unresolved conditions.
The single-component rule skips public modules and their children. A restricted visibility such as `pub(crate)` keeps the check active.
A module file below a `pub` module of another file needs the module facts. Pass them with `SourceChecks::exports`.
The other two rules can check an individual import. Resolve each name in a group separately.

Keep the note about the possible change in meaning when removing `::{self}`.
A deletion can break a public reexport, remove a comment or leave an attribute on the next item.
Compare the warning even when the edit needs review.

1. Use `import_deletions` only for a complete, validated crate in one file.
2. Match the rule, action, file digest and primary range against the compiler proposal.
3. Require one empty replacement at the verified start and edit end. Verify each required compilation before a write.
   Only an import that fills a line also removes its LF or CRLF. The warning ends at the semicolon.

The check withholds permission for expansions, external modules, unresolved attributes and ambiguous paths.
Other valid deletions in those files can also require review.

## Compare verified item occurrences

The [item comparison](../../crates/rsc-lint/src/clippy/source/expansion.rs) reuses the source checks with verified compiler origins.
Single-component imports still need the complete file. A forwarded doc comment has already become a doc attribute.

1. Verify the file revision and one complete free item, including its attributes.
   Require active syntax and one syntax context throughout the item. Exclude external, procedural and mixed expansions.
2. Call `SourceItem::parse` once with the file identity and original byte range. Read local policy from `tree()`.
   Use `with_literals` for the package's numeric settings and raw string preference.
3. Supply all occurrences in compiler order to `check`. Use `Caller` for forwarded input and `LocalExpansion` for generated syntax.
   Supply the child directory for each caller. An empty list requires proof that the compiler discarded the input.
4. Resolve policy separately for each occurrence. Local sites start at the item. Results use original file positions.
   Resolve competing policies even for one selected rule. Verify the macro identity at each `option_env!` call.
   Keep expectation decisions with the host. Discard the comparison if any required fact is missing.
5. Keep differing module paths and the first copy of each identical warning. Review generated parentheses suggestions.
   A comparison authorizes no edit.

## Check a macro argument

[`expanded_identity`](../../crates/rsc-lint/src/clippy/source/expressions.rs) checks an integer local plus zero in a compiler-validated view.
One argument such as `i + 0` can produce several expressions. Each can bind a different `i`.

1. Supply [expanded crate facts](parser.md#resolve-names-and-trace-macro-expansions), the path, current source bytes and the original argument range.
2. Supply the effective Clippy level at each expanded operation and a cancellation check.
3. Check the result before using the finding. Stale input, missing evidence or conflicting levels stop the comparison.
   An allowed rule gives `Ok(None)`. A verified finding can still lack a safe edit.

For example, `($e, stringify!($e))` observes the spelling. Deleting `+ 0` changes the string, so `Refusal::Spelling` blocks the edit.
The same refusal protects an argument that also contributes to a generated identifier.
The default message of `assert!` names its condition. `assert!((n + 0) as u64 == 7)` fails with `assertion failed: (n + 0) as u64 == 7`.
That text follows each edit of the condition, so it blocks no edit. The check offers `n` there, as pinned Clippy does.
An explicit message, as in `assert!((n + 0) as u64 == 7, "sum")`, has the same edit.
An operand of a format call has it too, as in `format_args!("{}", (n + 0) as u64)`. The format string observes no operand.
Before proposing an edit, the check expands the revised input and compares the uses, bindings and types again.
The comparison writes nothing and leaves the project verdict with Clippy.

## First element access

Compare `clippy::get_first` on active, authored method calls. The [fixture](../../crates/rsc-lint/tests/fixtures/stock/methods.rs) includes identical calls to different methods.
The comparison uses the method that Rust selects after it adjusts the receiver. The written receiver type alone cannot identify that method.
For example, an in-scope trait on `&&[i32]` can take precedence over a slice method.

Subrosa selects the project unit, compiler context and source revision. The [shared analysis](../../crates/rsc-analysis/src/lib.rs) selects Rust methods.
The private comparison accepts a compiler-validated Rust 2021 or 2024 crate with the standard prelude.
The host must verify these conditions before comparison. A successful parse alone cannot establish them.

For a single file, use this procedure.

1. Pass the exact unit identity, compiler context identity and tree to `Analysis::new`.
2. Call `Analysis::methods` with the current inputs. Reuse the analysis across changes to reporting levels.
3. Pass each syntax node and the resulting `Methods` to `element_access`. An error identifies a call that needs more analysis.
4. Apply source policy at the start of the call. Keep the full call as the primary range.
5. Compare `ElementAccess::suggestion` with the complete driver proposal. Subrosa decides whether to write it.

For external modules or a known compiler configuration, use `Analysis::linked` instead of steps 1 and 2.

1. Select each file from the same project revision. Reject missing, repeated and ambiguous sources.
2. Give each `Module` its parent file index, declaration offset and complete tree. Put parents first. The root index is zero.
3. Supply a stable answer for each `cfg` attribute on an import. Return `None` for an unknown condition.
4. Use the file callback for steps 3 to 5. Match the file index before you compare byte ranges.
5. Check all source digests against the compiler action before a write. Include files that supply only imports.

The analysis follows shared reference parameters, simple type aliases, local structures and concrete implementations in the current module.
It covers slices, arrays, standard vectors and standard deques with primitive elements.
It accepts the prelude `Vec`, the paths `std::vec::Vec` and `std::collections::VecDeque`, and direct imports of these types.
A group can contain these same paths and rename each type. An inline or external module can reexport them with `pub use` or `pub(crate) use`.
For example, `use crate::api::{left::Item as Vec, right::Item as Buffer};` can select a deque and a vector respectively.
Use paths from `crate` with up to 32 components, including the root and the imported name.
The import can precede the declaration of `api`. Each path can follow up to 31 reexports before the standard collection.
An import can rename a deque to `Vec`. The module binding takes precedence over the prelude.
An inherent method wins at the same receiver type. A trait on a closer receiver can win first.
An inactive import binds no name. An active import binds all names in its group.
An unknown condition on a direct collection import leaves that name and its reexports unresolved. Independent receivers can still qualify.
`Analysis::new` treats all import conditions as unknown.
A glob, an unknown group member, a cycle, a macro or another conditional declaration can leave the check incomplete.

A literal zero includes `0x0_usize`. A named constant with value zero stays silent.
For a slice or vector, compare `s.get(0)` with `s.first()`. For a standard deque, compare it with `s.front()`.
The rule checks the new name independently. Both vector calls must use the standard vector's `Deref` and select slice methods.
A local trait can supply `first` on the vector before the call reaches the slice.
Keep the warning when a comment, local `Deref`, missing selection or different method owner or adjustment prevents an edit.

## Last element and slice iterator access

`clippy::get_last_with_len` reports `s.get(s.len() - 1)`. A different binding in `len()` stays silent.
On empty input, subtraction can panic before the call. A custom `Deref` can return different results for the two reads.
Require a nonempty sequence, equivalent receiver evaluations and the standard `last` or `back` method.

`clippy::iter_next_slice` reports `s[n..].iter().next()` for a literal start and no upper bound.
An index equal to the length produces an empty iterator. A larger index panics before iteration.
Require a lower bound of at least `n` before replacing the call with `s.get(n)`.
For a zero start, use `first`. A mutable iterator needs `get_mut` or `first_mut`.
A return on the empty path proves one element for a fixed slice binding, including an exclusive reference with a lifetime.
It cannot prove two elements. An in-scope trait prevents this proof for an exclusive reference.

The [controls](../../crates/rsc-lint/tests/clippy.rs) use literal array lengths and a return on the empty path.
Literal lengths fit a 16-bit `usize`. Longer lengths require target facts.
A different guard, a shadowed parameter or an unsupported scope supplies no proof.
Preserve every comment. A warning can survive without a replacement.

For a proved nonzero mutable access, `rejected_shared_borrow` identifies the exact incorrect `get` proposal.
Subrosa can substitute the verified `get_mut` edit only for this proposal on the same call.
A matching `get_mut` from a future driver needs no correction. Keep other differences for review.

## String and iterator calls

1. Pass each authored call to `iterator_call` in preorder on the same revision as `element_access`.
2. Apply policy to each primary range. Visit inner calls even after a match or a suppression.
3. Compare the message, binding note, replacement range, text and applicability separately.
4. Call `method_edit` for a source check. Match its selector, primary range, edit range and text independently.
5. Require the host to confirm the complete group on the same source in every required context.

The [method suite](../../crates/rsc-lint/tests/fixtures/stock/methods.rs) includes the same calls on local methods.
The [shared analysis](../../crates/rsc-analysis/src/sequence.rs) checks direct parameters in a scope without competing traits.
It recognizes `&str`, slice and array references, standard vectors and `impl Iterator<Item = T>` with an optional `Clone` bound.
The element type must be a supported primitive. A shadowed binding, unsupported bound or unsupported chain can need additional analysis.

| Rule under `clippy::` | Positive case | Control or limit |
| --- | --- | --- |
| `bytes_count_to_len` | `s.bytes().count()` gives `s.len()`. | A local `bytes` method stays silent. |
| `bytes_nth` | `s.bytes().nth(i)` gives `s.as_bytes().get(i).copied()`. | Index zero keeps the byte rule. |
| `needless_as_bytes` | `s.as_bytes().len()` gives `s.len()`. | A byte slice alone stays silent. |
| `sliced_string_as_bytes` | `s[..i].as_bytes()` suggests `&s.as_bytes()[..i]` for review. | Byte indexing can remove a UTF-8 boundary check. A full range stays silent. |
| `iter_count` | `s.iter_mut().count()` gives `s.len()`. | An intervening `map` can have effects. |
| `iter_nth` | Replace only `iter().nth` or `iter_mut().nth` with `get` or `get_mut`. | Preserve the original index and its comments. |
| `iter_nth_zero` | `items.nth(0)` gives `items.next()`. | The collection and byte rules take precedence. |
| `iter_skip_next` | Replace `.skip(i).next()` with `.nth(i)`. | An immutable parameter needs a binding change. |
| `iter_skip_zero` | Report the zero in `.skip(0)`. | A named zero stays silent. The proposal to skip one element needs review. |
| `iterator_step_by_zero` | Report `step_by(0)` and a direct local `const N: usize = 0;` used as the step. | A positive step stays silent. No fix applies. |
| `filter_next` | `items.filter(p).next()` gives `items.find(p)`. | Show the immutable binding when `find` needs a mutable borrow. |

An opaque iterator can override `nth`, even after `clone`. A call to `next` can bypass the override.
Both `skip` and `filter` take ownership. Calling `nth` or `find` on the original binding can postpone its destructor.
Keep these proposals for review. The same applies to a named or moving predicate without capture lifetime facts.
A direct standard slice, byte or character iterator owns no value with a destructor.
Check the iterator origin before offering a change. For example, `s.chars().nth(0)` on `&str` can use `s.chars().next()`.

Both skip rules report on `skip(0).next()`. Their replacements overlap. Never apply them together.
A comment inside a replacement withholds that proposal. An independent warning keeps its own level and range.

## Function signatures

The [signature checks](../../crates/rsc-lint/src/clippy/source/items/signatures.rs) compare functions and methods in the shared item walk.
Each split bound has two primary ranges. The first identifies the declaration. The second identifies the subject in the `where` clause.
Keep each predicate even when several refer to one declaration.

Move all inline bounds together. Append them before the final comma of an existing clause.
Withhold the move if it can remove a comment, leave a trailing `+` or refer to a conditional parameter.
An edit to a nested return type can overlap the move. Check the combination before a write.

An explicit receiver can keep its lifetime and mutability. A mutable binding such as `mut self: &Self` differs from a mutable borrow.
Keep the warning without an edit if the receiver type contains a comment.
Exclude receivers from generated code. A forwarded receiver retains its original source range.

## Generic parameters and patterns

1. Start a fresh `PatternChecks` for each file revision.
2. Call `visit` in preorder on every active authored node, including parameters. Exclude external expansions.
3. Resolve `REST_PATTERN_ACCESSIBLE_FIELD` at the requested byte. Return true only for `allow`.
4. Apply the effective policy to each finding. Check the help and any replacement separately.

The syntax tree separates declared type names, struct fields and alternatives. A const parameter or lifetime cannot shadow a primitive type here.
The current comparison uses the 20 primitive names of the pin. Keep the original byte range of a raw identifier.

Report all fields together when every field has a wildcard. Otherwise report each wildcard and give advice on the last one.
An active `rest_pattern_accessible_field` suppresses the conflicting struct deletion. Tuple deletions remain independent.

A direct binding keeps `ref`, `mut` and `r#`. Withhold the edit if it would remove a comment.
Changing `mut p @ _` to `mut p` on a function parameter can change a lifetime requirement.
A local borrow can then fail with `E0597`. Compare the parameter finding without proposing the change.

For `values: &mut [i32]`, the pattern in `let [all @ ..] = values;` can borrow the slice again.
The replacement `let all = values;` moves the reference. A later use of `values` can fail with `E0382`.
Keep the diagnostic and withhold the replacement until the host can prove equivalent binding types, moves and borrows.

## Operator precedence

Call `precedence` on active authored expressions. Compare the complete expression and apply all parts of a suggestion together.
Only direct operands count. A shift competes with arithmetic. A bitwise operator also competes with shifts.
Use `precedence_bits` only when all competing operands are shifts. Otherwise use `precedence`.

The pinned driver suggests `(a - b) | c` for `a - b /* keep */ | c`.
The candidate keeps the comment and both gaps. A comment can explain why a mask applies after subtraction.

For `|x: W| -> _ { x }.clone()`, the method receives the closure. Insert parentheses around the closure.
Without the return type, the method receives the block value. Leave that call alone.

## Formatting and raw strings

1. Call `formatting` on each active authored node during the shared syntax walk.
   Compare the original gaps. An insertion point for a comma has zero width.
   Columns count source characters. A byte range still refers to the original file.
2. Resolve `needless_raw_strings` at each raw literal. Pass its selection and `allow-one-hash-in-raw-strings` to `raw_string`.
   The option defaults to false. An active plain string preference takes precedence when the contents need no escaping.
   A project can allow raw strings and still reject extra hashes. Resolve the reported rule separately.
3. Treat `RawStringMatch::removals` as one edit. Each range uses the original source coordinates.
   Keep the byte or C string prefix and every content byte. Apply the checked edit from the last range to the first.

A quote followed by two hashes in the body requires at least three outer hashes.
Each quote can start a terminator, even after another quote or its hashes.
The [nested string](https://github.com/rust-lang/rust-clippy/issues/17914) and [empty string](https://github.com/rust-lang/rust-clippy/issues/11737) cases require this distinction.
The candidate checks literal expressions. Macro arguments still require the expansion and source identity.

## Item visibility

Pass each active free item to `item_visibility`. Exclude associated items, foreign items and external expansions.
A free item belongs to a module or block. Check the direct visibility once. Nested items have their own visibility.
Resolve the policy for each match. `pub(self)` can trigger both a removal and a spelling preference.
Never combine overlapping edits. The comparison gives no edit when the visibility includes a comment.
For example, replacing `pub(/* reason */ in super)` with `pub(super)` would delete the reason.

## Unreachable public items

`verified::unreachable_pub` compares the rustc lint `unreachable_pub` on one crate. It reads the module facts of `rsc-resolve`.
The host supplies the crate root, a file loader, the edition, the external crate names and a decision for each `cfg` option.
Each report has the message, the definition range and the edit of rustc. The edit replaces `pub` with `pub(crate)`.
The edit is `pub(super)` when the reachable scope is the parent of the module of the item, and that parent is not the crate root.

The facts follow the two passes of rustc. The first pass follows modules and import chains. The second pass follows the types of reachable interfaces.
A type alias in an interface expands to its target. Partial facts give no report.
The facts select the active branch of `cfg_if!` and `cfg_select!` with the `cfg` decisions of the host. The items and module files of that branch belong to its module.
Another unexpanded macro can add items, imports and implementations. Each name in its tokens can be reachable, so such a name gives no report.
Two items of one name in one namespace and one scope exist only when a macro rewrites one of them, such as `#[wasm_bindgen]`. The item without the binding counts as macro output.
The check gives an edit only when the macros cannot change the reachable scope.

On the crates.io corpus, each package with complete facts gives the findings, ranges and edits of rustc, and no other finding.
A glob path in macro tokens, an item-level `include!` or a module file that a macro declares makes the facts partial.
A name in the tokens of an unexpanded macro, such as a method that `options!` defines, gives no report. The expansion of local `macro_rules!` macros would supply these findings.

The rules that depend on exports read the same facts. `check_crate` supplies them. With `verified::check_with`, supply `Exports::new` for each file of the crate.
These rules are `redundant_pub_crate`, `missing_docs_in_private_items`, `missing_inline_in_public_items`, `must_use_candidate`, `return_self_not_must_use`, `unnecessary_wraps`, `exhaustive_enums`, `exhaustive_structs`, `missing_errors_doc`, `missing_panics_doc` and `too_long_first_doc_paragraph`.
A rule for an exported item reports only when the source proves the export. A rule for a private item reports only when no macro output can export the item.
`verified::check` reads the file alone as the root of a crate. Each module file that it declares then counts as empty.
A method of a type that an unexpanded macro defines, such as a `bitflags!` type, gives no report. Its levels need the expansion.

## Numeric literals

1. Pass each eligible `LiteralExpr` to `numeric_literal` once. Exclude inactive sources and generated tokens.
2. Pass both package settings in `NumericOptions`. Use the same settings for `numeric_token`.
3. Apply `SourcePolicy::at` to each candidate at the start of the literal. One literal can trigger several rules.
4. Compare the entire original range, including the suffix. Call `suggestions()` only when the comparison needs the alternatives.

The inclusive `literal-representation-threshold` defaults to 16,384. The setting `unreadable-literal-lint-fractions` defaults to true.
Setting it to false silences the length warning for `1.123456`. The mixed spelling `1_234.123456` still has inconsistent groups.

Check decimal groups on both sides of the decimal point. A full group wider than four digits can trigger `large_digit_groups`.
Unequal full groups within one part take precedence over their width. A suspected type suffix takes precedence over both.
For example, `1_8` has value 18. The suggestion `1_i8` has value 1. Keep it manual.

Select literal expressions in expanded syntax before the compiler lowers them.
For example, lowering can remove the literal from `format!("{}", 123456u32)`.
For an initializer from `include!`, use `rsc_syntax::parse_expression` on the included bytes.
Keep the token ranges in the included file. Inherit policy from the include call before applying local directives.

An authored argument such as `0u8` in `vec![0u8; n]` can survive expansion as an expression.
The parser preserves the argument in a token tree. The host must verify the expression and its original range.
Use `numeric_token` for that range and for a number in a match pattern.
Pass the token's expansion context. Clippy skips the four digit grouping checks in local expansions.
The other six checks can still report a literal at its expansion site.
Exclude the unary minus. Keep the suffix. A partial token makes the comparison incomplete.
A macro such as `stringify!` can accept identical text without producing a numeric expression.

The two suffix rules express opposite preferences. An underscore before an exponent differs from a suffix separator.
A mixed-case hexadecimal literal has no suggested replacement. A leading zero can produce both decimal and octal alternatives.
Preserve the applicability of each suggestion. Only the host can submit an edit to `sr fix`.

## Cargo inputs

Use [`CargoChecks::check`](../../crates/rsc-lint/src/clippy/cargo.rs) for the six Cargo comparisons.
The host supplies the selected inputs for one invoking package. A missing required input stops the comparison.
An empty slice means that the host verified an empty list. A disabled rule needs no input.

1. Supply the original manifest and the validated Rust and Clippy settings in declaration order.
   Identify groups with the compiler registry for each table. Keep key and value ranges in bytes.
2. Supply the workspace members in Cargo order for the metadata and feature checks.
3. Supply the invoking package's direct dependencies in Cargo order for `wildcard_dependencies`.
   Use the original package name, normalized requirement and source. Include build, development and optional declarations.
4. Supply the resolved graph only for `multiple_crate_versions`. Select the root by package identity.
   Pass normal edges and versions in a type with semantic version ordering. Keep the resolver's target selection.

The priority check reports a group and the last individual setting at the same priority with a different level.
It compares the Rust and Clippy tables separately. The special `warnings` setting does not participate.
The suggestion needs review. The check withholds it at priority `-128` and for headers, reasons and comments.
Each warning remains active in the comparison.

The wildcard check ignores paths and Git sources. The pinned driver can select a sibling's dependencies when workspace order changes.
The version check visits each reachable package once. An allowed duplicate can still lead to a different duplicate.
The pinned driver can miss normal versions when a development dependency adds another version.
The [independent cases](../../crates/rsc-lint/tests/clippy/cargo.rs) retain the invoking package and its reachable normal versions.
Clippy still decides every Cargo rule.

Use resolved Cargo metadata, including inherited fields and implicit features. The two feature rules and the metadata rule default to allow.
Call `CargoPolicy::check` once per driver invocation with every member from `cargo metadata --no-deps`, in Cargo order.
Use the invoking crate's effective levels. The metadata findings precede the feature findings.
Pass each member's feature keys in sorted order. Identical keys across members share one set of findings in that invocation.
For a feature comparison, pass the same sequence to `workspace_features`. Use `FeatureName::help` for manual advice.
Use `RulePolicy::unconditional_crate_level` without a compiler.
The check can ignore a conditional attribute when every payload selects only `no_std`, a language feature or documentation.
An unknown payload, a conditional lint level, a crate condition or a forbidden override stops the comparison.
Keep the source selector range in `CrateLevel` separate from the diagnostic location and the manifest link.
A prefix check precedes a suffix check. A key can trigger both checks.
The negative prefixes are `no-`, `no_`, `not-` and `not_`. The redundant prefixes use `use` or `with` and the same separators.
The redundant suffixes are `-support` and `_support`.
Clippy anchors the package reports at byte zero of the configuration file or crate root in the comparison fixtures.

The metadata rule checks the description, license or license file, repository, keywords and categories.
Each list requires a nonempty entry. Set `cargo-ignore-publish = true` to include private packages in that check.

## Configuration file

Teams keep their `clippy.toml`. The native rules read it with the keys, defaults and diagnostics of the pinned driver.
The host reads the file. No rule reads a file.

1. Call [`config::locate`](../../crates/rsc-lint/src/clippy/config.rs) with `CLIPPY_CONF_DIR`, else the package directory.
   It searches that directory and each parent. `.clippy.toml` comes before `clippy.toml` in one directory.
   Warn about `Located::ignored`, as the driver does.
2. Supply the bytes of the file to `ClippyConfig::read`. It checks the 97 keys and the 3 deprecated names of the pinned driver.
   Show each `ConfigProblem` at its byte range. An `Error` fails the check, as in the driver. A `Warning` does not.
3. Pass the `ClippyConfig` to `verified::check_configured`. A group reads its threshold with the pinned default.
   A threshold that the file sets replaces the value of the group, such as `cognitive-complexity-threshold`,
   `array-size-threshold` or `absolute-paths-max-segments`. The `msrv` of the file wins over `rust-version` of the package.
   The list settings of the groups, such as `allowed-idents-below-min-chars`, still come from the host.

The reader follows TOML 1.0 without dates and times. It has no third-party dependency, and it accepts at most 1 MiB.
An unknown key is an error with the nearest key name. A deprecated key is a warning, and its value applies under the current name.
A value of the wrong type is an error, and the key keeps its default. A list keeps its valid elements.
In a list with a default, such as `doc-valid-idents`, a `".."` element adds the defaults. Other lists keep `".."` as a value.
The five ordering keys of `arbitrary_source_item_ordering` pass without a check. An integer above `i64::MAX` is an error.
The driver writes `expected an array of length `{N}`` for a pair of the wrong length. The native message names the length 2.
The [configuration controls](../../crates/rsc-lint/tests/clippy/config.rs) and the `lint_config` fuzz target check the reader.

## Attribute inputs

Use `AttributeChecks::new` for the [17 test harness comparisons](../../crates/rsc-lint/tests/fixtures/stock/attributes.rs) and the [library comparison](../../crates/rsc-lint/tests/fixtures/stock/spelling.rs).
Include each rule that a local directive can enable. Reuse the selection for files with the same policy.
Call `check` once per file. Supply a uniform minimum Rust version and the compiler's decision for each attribute and conditional payload.
The four configuration checks see predicates before the compiler removes inactive items.
The remaining checks use active attributes. Resolve each finding at `site` against the returned source policy.
Keep related ranges, labels and correction applicability separate. A placeholder needs user input.
The comparison withholds an automatic rewrite if it could remove a comment outside the retained payload.
The comparison excludes generated owners, unknown activation and local changes to the minimum version.
Several highlighted selectors in a mixed conditional directive still need independent ranges.

The library comparison checks `cfg_not_test` on active `cfg` attributes and active payloads of `cfg_attr`.
The predicate must become false when `test` holds. Keep other flags unknown. A negated branch alone cannot prove exclusion.
The pinned driver also warns on `any(test, not(test))`. The native check omits this warning.
Keep the coverage note with each candidate. Show it once per compilation after applying policy.

The two checks on `allow` default to allow. Select active sites that support expectations and reasons, starting at Rust 1.81.
Use `attribute_matches` for authored attributes. Check the expanded owner when selecting eligible sites.
A procedural macro can preserve an authored attribute on a generated function, method or test.
Keep that occurrence and apply any levels that the macro adds to the owner.
For example, a generated `#[allow(clippy::restriction)]` can silence both checks. A generated owner alone does not silence them.
A derive can also copy an enum attribute onto several generated items.
Keep the original occurrence on the enum. Its copies can share its range and syntax context.
Resolve the level at the candidate start with the inherited `RulePolicy`.
Only a direct or conditional outer `allow` can suggest `expect`. The edit covers the five bytes of the name.
Whitespace after `#[` preserves both checks. A comment before the name hides both checks. The attribute still sets lint levels.
Use `AttributeMatch::expanded` for each local expansion. Supply the original tree and the compiler's attribute name, range and reason flag.
Exclude an interpolated name from another context, such as the caller's `allow` in `#[$meta]`.
An expanded attribute can lack a reason. It gives no replacement.
An authored attribute inside `cfg_select!` can keep its source context. The parser keeps that argument in a token tree.
For that site, call `attribute_argument` with both compiler-selected ranges and the reason flag.
An active `#[allow(dead_code)]` argument yields the name and the full attribute. A string with that spelling gives neither.
Distinguish occurrences by compiler syntax context within one invocation. A syntax context identifies the expansion that produced the source.
Repeated visits to one occurrence count once. Distinct contexts can have identical source and call ranges.
A conditional attribute can report the payload alone. An inert native expectation never changes Clippy policy.

## Compare resolved expressions and types

These [five private comparisons](../../crates/rsc-lint/tests/clippy/batches.rs) accept facts for active, authored syntax.
Each [fixture](../../crates/rsc-lint/tests/fixtures/batches.rs) keeps literal warnings and ordered proposals for one group.
The fixture supplies the facts. Project use still needs verified compiler inputs.

1. Select a rule with `cargo xtask compare-lint clippy::ref_as_ptr` or another canonical name.
2. Resolve names, types, target layout and enabled rules for the same source revision.
3. Check the entire group in both editions. Keep the results in driver order, including overlapping findings.
4. Check each change separately. Keep all proposals private.

| Owner | Inputs | Boundary |
| --- | --- | --- |
| [Casts](../../crates/rsc-lint/src/clippy/source/casts.rs) | Resolved operand, target, pointer width, constant facts and all uses of a binding | A second target or an uncast use prevents changing the binding. |
| [Transmutes](../../crates/rsc-lint/src/clippy/source/conversions.rs) | Standard function identity, parent, types, element layouts and validity ranges | An annotated binding can constrain the result. A lazy closure changes evaluation. |
| [Types](../../crates/rsc-lint/src/clippy/source/types.rs) | Standard definitions, export policy, element sizes, complexity limit and parameter uses | A boxed element at the size limit stays boxed. |
| [Calls](../../crates/rsc-lint/src/clippy/source/calls.rs) | Verified standard selections, argument types, adjustments and closure bindings | A same-named local method must stay silent. |
| [Macros](../../crates/rsc-lint/src/clippy/source/macros.rs) | Resolved standard macros, parsed arguments and original byte offsets | A local macro can shadow a standard name. |

The cast warning for a borrow takes precedence over `ref_as_ptr`. Disabling `borrow_as_ptr` can restore that warning.
Each byte order check suggests only alternatives that the effective policy permits. Each proposed order is a separate choice.
An edit can cover less than its warning. For example, `map_or_identity` retains the receiver.

The native comparison withholds a function call in place of an address and a mutable borrow of a shared slice.
It also withholds an unknown slice count, an unchecked nonzero constructor, a pointer dereference and a change to lazy evaluation.
For example, replacing a transmute of `std::ptr::null()` with a dereference can lose type inference.
Compilation alone cannot establish the validity of a reference or the effects of a new closure.

## Compare resolved method chains

The [six method groups](../../crates/rsc-lint/tests/clippy/method_groups.rs) cover 116 rules on controlled inputs.
The [native entry point](../../crates/rsc-lint/src/clippy/source/calls/chains.rs) accepts facts for one expression or method definition.
Clippy still decides project results. A matching warning gives no permission to write a change.

1. Run `cargo xtask compare-lint clippy::iter_with_drain` to check the collection group.
2. Supply the verified receiver, selections, closure bindings and expression position for each node.
3. Use `Input::Unknown` for an unresolved selection or a local implementation.
4. Visit outer calls first. Check nested calls independently, even when the outer warning is disabled.
5. Compare each warning and its ordered edits with the [pinned expectations](../../crates/rsc-lint/tests/fixtures/chains.rs).

| Group | Required facts | Example |
| --- | --- | --- |
| [Options and results](../../crates/rsc-lint/tests/fixtures/stock/variants.rs) | Payload type, captures, adjustments and return position | A change to `?` needs a compatible function return type. |
| [Iterator adapters](../../crates/rsc-lint/tests/fixtures/stock/adapters.rs) | Item type, closure result, effects and collection target | Combining `filter` and `map` can change the number of calls. |
| [Collections](../../crates/rsc-lint/tests/fixtures/stock/containers.rs) | Element type, index, borrow and result use | `v.drain(..);` discards the iterator. A wildcard binding uses a different check. |
| [Text](../../crates/rsc-lint/tests/fixtures/stock/textual.rs) | Reference depth, minimum Rust version and character boundaries | Rust 1.82 changed the specialization of `to_string` for references. |
| [Paths and I/O](../../crates/rsc-lint/tests/fixtures/stock/resources.rs) | Target path syntax, builder flags and last buffer mutation | `truncate(false)` supplies an explicit choice. |
| [Values and signatures](../../crates/rsc-lint/tests/fixtures/stock/values.rs) | Conversion target, layout, guard uses, constant context and export policy | A shared use of a write guard cannot prove that all uses are shared. |

The comparison keeps warnings when a proposed edit could move a borrowed value, drop a comment or change evaluation.
A missing dependency, a placeholder or an unverified conversion also blocks a proposal.
The caller must check every suggestion against the original source revision and all affected uses.


## Compare resolved source groups

The first fourteen [source groups](../../crates/rsc-lint/src/clippy/source/verified.rs) compare 240 selectors in two batches.
Use only the pinned driver, active authored syntax and one effective policy per input.
The [tests](../../crates/rsc-lint/tests/clippy/verified.rs) use the declarations in each source to establish the required facts.
These comparisons cannot decide a project result or authorize an edit.

1. Select the group that has all its inputs. Use `Group::Unknown` if resolution fails.
2. Verify the standard items, local names, types, adjustments and effects. Exclude expansions and incomplete input.
3. Pass the complete parsed source and effective levels to `verified::check`.
4. Check the primary range, additional locations, file identity and ordered proposals against the [reference cases](../../crates/rsc-lint/tests/fixtures/corpus.rs).
5. Run `cargo xtask compare-lint clippy::manual_unwrap_or clippy::string_add` to check both groups and their controls.

| Group | Required facts and limits |
| --- | --- |
| [Signatures](../../crates/rsc-lint/tests/fixtures/stock/signatures.rs) | Resolve exports, trait declarations, return types, pointer uses and the default size and count limits. |
| [Bindings](../../crates/rsc-lint/tests/fixtures/stock/bindings.rs) | Supply `single-char-binding-names-threshold`. Count visible parameters and direct bindings once. Restore the names on block exit. |
| [Operators](../../crates/rsc-lint/tests/fixtures/stock/operators.rs) | Verify built-in operations, signs, scalar bounds, constants, operand effects and the use of the result. |
| [Patterns](../../crates/rsc-lint/tests/fixtures/stock/patterns.rs) | Supply the minimum Rust minor version. Check variant coverage, binding modes, guards and destructor order. |
| [Loops](../../crates/rsc-lint/tests/fixtures/stock/loops.rs) | Resolve iterator methods, element types, index uses, mutation and all exits. |
| [Formatting](../../crates/rsc-lint/tests/fixtures/stock/format.rs) | Resolve the outer and nested macros and the formatting traits. Translate group offsets to file bytes. |
| [Documentation](../../crates/rsc-lint/tests/fixtures/stock/docs.rs) | Supply the resolved include path and contents. Check Markdown links, code blocks and the public signature. |
| [Numbers](../../crates/rsc-lint/tests/fixtures/stock/numbers.rs) | Verify integer widths, shift counts, signed remainders and floating constants. |
| [Booleans](../../crates/rsc-lint/tests/fixtures/stock/booleans.rs) | Verify pure conditions, eager values and default integer types. |
| [Ranges and references](../../crates/rsc-lint/tests/fixtures/stock/spans.rs) | Verify the use of each range, slice element type, pointer target and borrow adjustment. |
| [Statements](../../crates/rsc-lint/tests/fixtures/stock/statements.rs) | Resolve flat local scopes, uses, call results, return positions and effects. |
| [Storage](../../crates/rsc-lint/tests/fixtures/stock/storage.rs) | Verify allocation methods, capacity, destructors, later uses and the required result type. |
| [Definitions](../../crates/rsc-lint/tests/fixtures/stock/definitions.rs) | Supply the minimum Rust minor version. Resolve module ownership, effective visibility, field order, defaults and local implementations. |
| [Strings](../../crates/rsc-lint/tests/fixtures/stock/strings.rs) | Verify operands, conversions, coercions and formatting contexts. |

The group can change the warning or the proposal.
`manual_unwrap_or_default` takes the zero fallback from `manual_unwrap_or`.
`string_add_assign` takes the assignment from `string_add`.
`must_use_without_reason` changes the attribute that `must_use_candidate` proposes.

A `Report` with `included` set uses offsets in the included file.
The [documentation case](../../crates/rsc-lint/tests/fixtures/stock/docs.rs) includes a Rust source file.
Four proposals compile as documentation and fail when Rust compiles that file directly.
Keep the warnings and withhold the edits. The host must check all uses of each source revision.


## Compare configured source groups

The [configured cases](../../crates/rsc-lint/tests/fixtures/cases.rs) add two batches of 129 selectors.
They complete the private comparison list for all 842 pinned rules. Clippy still decides every project result.
Each group covers direct forms with verified facts. Use `Group::Unknown` when the facts are incomplete.

1. Compile the entire group under the active package settings. Keep the original source bytes.
2. Supply the inputs below to `verified::check`. Use only the resolved operations and forms in the linked source.
3. Run the [native checks](../../crates/rsc-lint/tests/clippy/remaining.rs) together, separately and with all selectors disabled.
4. Compare the [locations](../../crates/rsc-lint/tests/fixtures/locations.rs), messages and ordered proposals with the [driver](../../xtask/src/compare/configured.rs).
5. Check each proposed edit separately. Withhold alternatives, placeholders and changes that need more evidence.

| Group | Required facts and limits |
| --- | --- |
| [Imports](../../crates/rsc-lint/tests/fixtures/stock/groups/imports/lib.rs) | Verify crate origins, visible exports, alias requirements and the maximum path length. |
| [Spelling](../../crates/rsc-lint/tests/fixtures/stock/groups/spelling/lib.rs) | Use the Latin script policy, direct text and the supplied identifier and nesting limits. Resolve the child module separately. |
| [Lifetimes](../../crates/rsc-lint/tests/fixtures/stock/groups/lifetimes/lib.rs) | Verify input and output ties, generic uses, supertraits, parameter order and lifetime capture. |
| [Traits](../../crates/rsc-lint/tests/fixtures/stock/groups/traits/lib.rs) | Identify local derives, trait defaults, implementations and conversion results. Verify type eligibility for each derive. |
| [Members](../../crates/rsc-lint/tests/fixtures/stock/groups/members/lib.rs) | Resolve the public API, member declarations, receiver uses, documentation and local initialization order. |
| [Branches](../../crates/rsc-lint/tests/fixtures/stock/groups/branches/lib.rs) | Check pattern coverage, binding modes, primitive comparisons, effects, repeated calls and exits. |
| [Options](../../crates/rsc-lint/tests/fixtures/stock/groups/options/lib.rs) | Resolve the standard variants and methods. Verify return types, panic paths, closures and the effective question mark policy. |
| [Arithmetic](../../crates/rsc-lint/tests/fixtures/stock/groups/arithmetic/lib.rs) | Establish widths, inferred scalar types, precision, overflow rules, relative order and repeated evaluation. |
| [Expressions](../../crates/rsc-lint/tests/fixtures/stock/groups/expressions/lib.rs) | Verify assignment order, closure captures, unit returns, autoderef and statement boundaries. |
| [Collections](../../crates/rsc-lint/tests/fixtures/stock/groups/collections/lib.rs) | Resolve standard collection types, key identity, iterator order, later reads and repeated effects. |
| [Modules](../../crates/rsc-lint/tests/fixtures/stock/groups/modules/lib.rs) | Use test mode. Supply active module files, directory ownership, include contents, byte limit, ordering and brace settings. |
| [Macros](../../crates/rsc-lint/tests/fixtures/stock/groups/macros/lib.rs) | Supply the external macros in resolution order, including implicit references. Unrelated expansions can suppress this check. |
| [Settings](../../crates/rsc-lint/tests/fixtures/stock/groups/settings/lib.rs) | Supply canonical disallowed paths, the minimum Rust minor version and the complexity limit. |
| [Futures](../../crates/rsc-lint/tests/fixtures/stock/groups/async/lib.rs) | Verify guard lifetimes, live captures, drop order, auto traits and future sizes. The size limit includes equality. |
| [Iterators](../../crates/rsc-lint/tests/fixtures/stock/groups/iterators/lib.rs) | Supply the minimum Rust minor version. Check iterator trait selection, termination, hasher identity, receiver types and later iterator uses. |
| [Layout](../../crates/rsc-lint/tests/fixtures/stock/groups/layout/lib.rs) | Use compiler frame sizes from this revision. Verify byte array sizes, variant layout, representation and argument limits. |
| [Control flow](../../crates/rsc-lint/tests/fixtures/stock/groups/flow/lib.rs) | Resolve calls, constant expressions, mutation and panic paths. Supply macro definition ranges. Count direct function values in first-use order. Exclude exports and test functions. |
| [Borrows](../../crates/rsc-lint/tests/fixtures/stock/groups/borrows/lib.rs) | Verify last uses, adjustment and binding modes, aliasing, mutability and capture. |
| [Platform](../../crates/rsc-lint/tests/fixtures/stock/groups/platform/lib.rs) | Use x86 Linux. Verify operand types, pointer provenance, ABI, expansion, unsafe operations and safety documentation. |
| [Dependencies](../../crates/rsc-lint/tests/fixtures/stock/groups/external/lib.rs) | Use the selected regex and Serde definitions. Resolve derive origins, literal contents and the active methods. |
| [Standard library](../../crates/rsc-lint/tests/fixtures/stock/groups/standard/lib.rs) | Verify Unix permissions, method resolution, duration units, process ownership, receiver adjustments and I/O effects. |

The driver uses Rust 2021 for branches and futures. It uses Rust 2024 for the other groups.
The native tests run both editions. Rust 2024 removes `block_scrutinee` and `if_let_mutex` on these inputs.
The literal rules compete over normalization. Escape the original characters in ordinary strings and character literals.
Keep raw strings unchanged. A Unicode escape inside a raw string would change its value.
For `"e\u{301}"` written with a literal combining accent, the pin can suggest `"\u{e9}"`. That changes the bytes.
The candidate preserves both characters. Do not combine overlapping proposals for `non_ascii_literal` and `invisible_characters`.

An `Option::map_or` comparison needs a literal default and a closure without captures.
Check the integer payload and the operator before replacing the conditional. A fallback call can introduce a new effect.
For `strlen_on_c_strings`, verify `libc::strlen`, the direct `CStr` receiver and the availability of `count_bytes`.
Remove an unsafe block only when it contains just the length expression. Keep safety comments and statements that discard the result.

`question_mark_used` suppresses one `question_mark` suggestion. A local allowance restores that suggestion.

The driver compiles metadata only. It uses installed compiler libraries for dependency cases.
The gate checks supported driver inputs and reports unavailable targets. Explicit selections require the complete requested input.
The [driver records](../../xtask/src/compare/configured.rs) preserve expansion chains, file identities and span roles.
The native result keeps the primary and related locations. The caller must retain each source identity, including external definition sites.
These comparisons cannot authorize a project edit.

### Check a proposed replacement

A matching warning does not establish a safe edit. Retain the driver's proposal in the reference even when the native check withholds it.
Use the original selector and check every caller. Compare Rust 2021 and Rust 2024 separately.
The [edit controls](../../crates/rsc-lint/tests/clippy/remaining.rs) also check renamed inputs, comments and uncommon spellings.

| Verified input | Proposal boundary |
| --- | --- |
| `manual_try_fold` | Stop at overflow only for a direct integer slice and checked addition. An iterator adapter can have effects after overflow. |
| `needless_range_loop` and `unnecessary_unwrap` | Bind the integer value and update its single use in the call. Keep the original code if another statement can change the value. |
| `comparison_chain` and `branches_sharing_code` | Retain all three integer outcomes. Move a common call only across a pure comparison. Remove both original calls. |
| `block_scrutinee` | Check the edition. Remove the block only for a direct call without argument temporaries. |
| `vec_init_then_push` and `reserve_after_initialization` | Keep each literal and the element type. Withhold both changes when a later use can observe the capacity. |
| `format_push_string` | Write a separate integer argument directly into a `String`. The replacement must work without an import. |
| `non_zero_suggestions` | Use `std::num::NonZeroU64` for a divisor. A standalone conversion must keep its integer type. |
| `manual_let_else` and `while_let_loop` | Require two unguarded `Option` arms and a direct exit. Keep the original action after `Vec::pop`. A binding cannot discard a conversion. |
| `useless_let_if_seq` | Require a Boolean parameter and two integer values. Check that the function returns the binding without another assignment. |
| `needless_for_each` | Check the iterator, captures and expanded control flow. A return from a closure must not become a return from the function. |
| `only_used_in_recursion` | Rename both the declaration and the recursive use. Withhold the proposal if the new name exists or a macro can hide a use. |
| `manual_strip` and `pathbuf_init_then_push` | Check the byte length of a direct prefix and use a fresh binding. Retain the qualified `PathBuf` path. |
| `manual_is_finite` | Both inequalities hold for NaN. Use `!x.is_infinite()` for the verified primitive value. |
| `lossy_float_literal` | For a rounded integer written with `.0`, show the exact stored `f32` value. Keep decimal grouping. |
| `assigning_clones` | Check all uses of the destination string. A caller can observe a change to its capacity or address. |
| `non_std_lazy_statics` | Verify the minimum version and initializer. Change the type and constructor together only for a private static with no other use. |
| `nonnull_unchecked_on_box_ptr` and `swap_ptr_to_ref` | Verify the library functions, ownership, pointer types and validity. A swap needs two disjoint operands of the same type. |

Count a raw use such as `r#name.capacity()` against the binding `name`. Keep the authored identifier in retained expressions.
Recheck each proposal after the previous change. A stale range can select a different expression.
The [reference cases](../../crates/rsc-lint/tests/fixtures/cases.rs) keep the competing edits and their original applicability.

## Semantic inputs

### Stated types

[`rsc_analysis::Declared`](../../crates/rsc-analysis/src/declared.rs) gives the type that the syntax of one function states.
It reads the type of a parameter or a `let`, the value of a `let`, the bounds of a `for` range, a literal suffix and a cast.
It also reads the type of a constant, a static, a field of a local struct and the result of a local function.
It infers nothing. An expression whose type the syntax does not state has none, and a rule that needs that type stays silent.
The `Numbers` group reads it for `identity_op` and for `unnecessary_cast` to the same type, as in `n as u64` with `n: u64`.
A mask of all ones, such as `x & 0xffff_ffff` with `x: u32`, needs the stated width. `usize` and `isize` give no mask.
`unnecessary_map_or` reports `map_or(false, f)` from Rust 1.70. Its edit names `is_some_and` or `is_ok_and`, so it
needs the variant: the stated type of a local, a field or a function of the file, or a standard method such as `ok`,
`get` or `find`, also through `as_ref`. A receiver of another stated type has its own `map_or` and gives no finding.
`map_or(true, f)` needs an `Option`. A closure `|x| x == y` with the bare parameter on one side gets no edit, because
the driver proposes `== Some(y)` when the types allow it. `question_mark` gives `x.as_ref()?;` for `if x.is_none() { return None; }`
when the stated `Option` holds a type that is not `Copy`.
`missing_transmute_annotations` reports the call without the suggested `transmute::<A, B>`. That edit needs the
source and destination types, which the syntax does not state. The finding is the same as the driver's.
`redundant_closure` needs the adjustment of each argument, the late-bound lifetimes of the closure input and the
generic arguments of the callee. The syntax states none of them. So the rule reports `|| vec![]`, and a closure that
passes its parameters to `Some`, `Ok`, `Err` or a local tuple constructor in an argument of a standard adapter such
as `map`, outside an item with a type parameter. A function callee, a reference field and a type alias stay silent.

### Types of the crate

[`rsc_analysis::Typed`](../../crates/rsc-analysis/src/infer.rs) gives the type of an expression from what the crate states.
It reads the types of parameters, locals, fields, constants and function results in each file of the crate.
[`rsc_resolve::Crate::named`](../../crates/rsc-resolve/src/lib.rs) names each path through the imports of its module.
So `String` is the standard type only where no item and no import binds that name.
The types follow a `let` to its value, a pattern to the value that it takes, and a `for` loop to the items of a standard iterator.
A closure parameter takes its type from the method of `Iterator`, `Option` or `Result` that calls the closure.
They know the inherent methods of the types of the crate and a table of standard methods.
A C type alias of `std::os::raw`, `std::ffi` or `core::ffi` is its primitive type where the type does not depend on the target, such as `c_uint` for `u32`. `c_int` and `c_uint` need a target with 32-bit or 64-bit pointers, and `c_char` and `c_long` stay unknown.
The value of the last expression of an `unsafe` block or a bare block goes where the value of the block goes.

An unknown part of a type stays unknown, and a rule that needs that part stays silent.
A function with an item in its body has no types. A call of a function of another crate has no result type.

| Rule | Finding | No finding |
| --- | --- | --- |
| `needless_borrow` | `f(&x)` where `x` is a reference and the parameter is a reference to a stated type. The same holds for a field value, a typed `let` and a result. | A generic parameter of the callee, `impl Trait` and `dyn Trait`. `&String` for `&str`, which needs its one dereference. |
| `needless_borrow` | `(&x).f()` where `f` is an inherent method with `&self` or `&mut self`. | A trait method, because an implementation for `&T` can win. |
| `explicit_auto_deref` | `*x`, `&*x` and `&**x` where the stated type lets the compiler dereference. | `&*x` on a reference, which is a reborrow. A type that needs inference. |
| `len_zero` | `x.len()` compared with zero or one in each order, where the type of `x` has `is_empty(self)`. | A type without that method, and the body of an `is_empty` method. |
| `get_first` | `x.get(0)` where `x` is a slice, an array, a `Vec` or a `VecDeque`, also behind `Deref`. | A map, and a type of the crate with a `get` of its own. |
| `chunks_exact_to_as_chunks` | `chunks_exact` and `chunks_exact_mut` on a slice with a literal or a constant of the crate, from Rust 1.88. | A size from a variable, and the value of a branch. |
| `clone_on_copy` | `x.clone()` that selects `Clone::clone` and gives a `Copy` value. The edit dereferences a borrowed receiver. | A receiver behind two references, an inherent `clone`, a borrow of the result and a method that borrows the result. |
| `needless_range_loop` | `for i in a..b` whose body indexes one sequence with `i` alone, also in a macro group that parses as an expression. | A second sequence, an index with arithmetic, another use of the sequence, and a sequence declared in the loop. |
| `assign_op_pattern` | `a = a op b`, and `a = b op a` for a commutative operator, where the operands are primitive numbers. | A second use of `a`, a constant context, and the method of the assign operator itself. |
| `unwrap_or_default` | `unwrap_or(F())` and `unwrap_or_else(F)` on an `Option` or a `Result`, where `F` is `T::default` or a `new` whose type implements `Default`. | A `new` of a type without `Default`, an inherent `default`, and a receiver type with an unknown part. |
| `useless_transmute` | A transmute from a type to the same type: the type of the argument and the type that the place states, such as the result of the function through an `unsafe` block or a typed `let`, or two equal written type arguments. | A type that holds a reference or a lifetime, and a place without a stated type. |
| `result_large_err` | A function result `Result<T, E>` where a lower bound of the size of `E` reaches `large-error-threshold`. For an enum of the crate, the bound is the size of its largest variant. | A trait impl, a generic error, a type of another crate, and a closure. |
| `incompatible_msrv` | A path, a type or an inherent method of `std`, `core` or `alloc` whose `#[stable]` version is newer than the minimum Rust version. A call in a constant context reads `#[rustc_const_stable]`. | A type in a bound or in the trait of an `impl`, a trait method, a file under a `clippy::msrv` attribute of another version, and a name with two definitions of different versions. The type in a path to an associated function, such as `LazyLock` in `LazyLock::new`, is a miss: the table holds no item kind. |

`len_zero` accepts a slice, an array, `str`, a standard collection, a `Box`, `Rc` or `Arc` of one, and a type of the crate with an inherent `is_empty`.
The value of the last expression of a block, of a branch of `if` and of an arm of `match` goes where the value of that expression goes.
The stated type of an argument lets the compiler dereference only where the function writes it without a generic parameter.
A type is `Copy` when it is a primitive type other than `str`, a shared reference, or a tuple, an array or an `Option` of such types.
A type of the crate is `Copy` when it derives `Copy`, or when its one implementation of `Copy` bounds its parameters by `Copy` only.
A generic parameter is `Copy` when the function or its implementation bounds it by `Copy`, and `Self` when a supertrait is `Copy`.
A message prints a type as the driver does: each type by its name and each lifetime as `'_`.
`needless_range_loop` reads each macro group that parses as an expression, as the driver reads the expansion.
A use of the loop variable or of the sequence in another macro group leaves the loop unchecked.
The edit needs the length of an array for a literal end, and the mutability of each place that a method takes.
The size of a type is a lower bound that holds on each target: the size and the alignment of each known part, the padding up to that alignment, and the tag of an enum or an `Option` whose parts have no niche.
An unknown part, such as a generic parameter or a type of another crate, counts as empty. `packed` removes the padding, and a pointer to a slice or `str` holds its length.
[`cargo xtask std-stability`](../../xtask/src/stability.rs) reads the stability attributes from the `rust-src` of the pinned toolchain into [`stability.tsv`](../../crates/rsc-analysis/src/stability.tsv).
A re-export keeps the version of its definition, so a definition below the module of the path wins over one elsewhere.
The probes `refs121` to `refs130`, `chunks124`, `first127`, `copy132`, `ranges134`, `assign136`, `defaults138`, `large141`, `msrv141` and `transmute149` hold the driver result of each form.

### Active code

[`rsc_resolve::Crate::active`](../../crates/rsc-resolve/src/lib.rs) tells whether a node is active in the host
configuration. It reads the `cfg` and `cfg_attr` attributes of each node of a file, also of a statement or an
expression, with the `cfg` options of the host. A rule skips code that the configuration removes or cannot decide,
because the driver checks only active code. `missing_transmute_annotations` reads it.

### Format macros

The pinned driver treats a call of a macro that `#[clippy::format_args]` marks as a call of `format_args!`.
`log` 0.4.21 and later and `anyhow` mark their macros. An earlier `log` marks none, and the driver gives no finding.
[`verified::format_macros`](../../crates/rsc-lint/src/clippy/source/verified.rs) reads the marked `#[macro_export]`
macros of one source file of a dependency. It parses only a file that names the attribute, so a host can cache the
result for each package version. The host passes the macros of the resolved dependencies as `log::info` in
`Group::Format { macros }`. A local marked macro needs no input. A call resolves through its path, a `use` item of its
file (also renamed or by a glob) or a `#[macro_use] extern crate` of the crate root.
The driver finds the format string in the expansion. The native rules take the one string literal whose arguments
match its placeholders, and stay silent when no literal or more than one literal fits.
`useless_borrows_in_formatting` and `uninlined_format_args` read marked macros.

### Host facts

The semantic comparisons require independent binding, type and constant facts.
The [operand fixture](../../crates/rsc-lint/tests/fixtures/stock/methods.rs) supplies these facts for one function in both editions.
Use [`expressions::integer` and `expressions::comparisons`](../../crates/rsc-lint/src/clippy/source/expressions.rs) on direct, independently typed primitive parameters.
Supply the actual operands and binding identities. Exclude adjustments, overloads, expansions and bindings that depend on inference.
Preserve raw identifiers. A comment inside the expression blocks a replacement.
For [`casts::dangling`](../../crates/rsc-lint/src/clippy/source/casts.rs), verify the literal value, alignment, standard library path and constructor availability.
The report compares each message, advice, related location and edit independently. A predicate alone cannot authorize a replacement.

Supply an eligible local binding outside test contexts. The defaults are `foo`, `baz` and `quux`.
Use the identifier's expansion context for `disallowed_name`. Clippy skips an identifier that a macro creates.
A caller can supply the same identifier as a macro argument. Clippy checks that authored spelling.
The `disallowed-names` setting replaces the defaults. An entry of `".."` keeps them.
Use `BinaryOperator` with the original operator bytes and the expression's expansion context.
An authored expression in a macro argument can retain its original context.
Both local and dependency macros can trigger `integer_division` and `modulo_one`.
Keep the original operator location and the expansion chain. Resolve the level at the call site.
Visit nested constant expressions at their use. An array length can precede a loop in the same expansion.
Exclude expanded operations from `identity_op`, `eq_op` and `erasing_op`.
For `identity_op`, supply the simple constant value inside a borrow such as `&0` in `x + &0`.
Keep the reference for `integer_checks`. For example, `x * &0` gives no `erasing_op` finding.
Compare the surviving operand with its original grouping. For `&x + 0`, Clippy suggests `x`.
For `n + 0` with `n: &i32`, Clippy suggests `*n`. The host must check precedence before it uses a suggestion.
Use the actual primitive integer width and signedness. Exclude overloaded operators and unresolved facts.
A known nonconstant operand differs from missing analysis. A shift such as `1 << 0` can express a bit mask.
An identity operation can determine the inferred type. Keeping the operand can change its type and value.
For example, `a[0] + 0u8` constrains `let a = [128];` to bytes. Removing the addition changes the bitwise complement from 127 to −129.
A retained operand identifies a comparison candidate only.

For `double_comparisons`, supply two pairs of stable keys in operand order. Both comparisons must use the same primitive domain.
Exclude effects, overloaded operators and expansions. For floating point, include unordered comparisons even when the example inputs are finite.
For `manual_dangling_ptr`, check API availability and literal eligibility first. Supply the alignment of the target type on the compilation target.
The proposed function must produce the exact address of the original pointer.

For `eq_op`, use stable identities for resolved bindings or typed constants. Skip test functions and expansion sites.
Use `eq_assertion` for direct standard `assert_eq!`, `assert_ne!` and their debug variants outside test functions.
Resolve the macro identity before the comparison. The range covers both arguments, including their separator.
For example, `assert_eq!(f64::RADIX, 2, "radix")` selects `f64::RADIX, 2`.
For floating literals, compare the bit patterns after rounding to the resolved type.
For example, `1.0 / 1.000000001` has equal operands at `f32` precision. They differ at `f64` precision.
Keep positive and negative zero distinct. Do not infer a type from spelling alone.
Use the definition identity for a named user constant. With `const CAP: usize = 8;`, `assert_eq!(CAP, 8)` gives no finding.
Two uses of `CAP` have the same identity.
For `integer_checks`, keep literal, negation, reference and other constant forms separate.
For example, `0 / x` can trigger both `erasing_op` and `integer_division`. Apply their levels independently.
Clippy supplies the final diagnostics, suggestions and edits.

## Differences from Clippy

The native result differs from the pinned driver in the cases below. The [Boolean controls](../../crates/rsc-lint/tests/clippy/remaining.rs) have names that start with `boolean_`.

| Rule and input | Pinned driver | Native result | Reason |
| --- | --- | --- | --- |
| `needless_bool`, `bool_to_int_with_if` and `if_then_some_else_none` before Rust 2024, with a condition such as `*n.borrow()` on a local `n` | Proposes the condition as the tail expression. | Keeps the warning. Withholds the edit. | The tail temporary outlives `n`. Rust reports E0597. A local with a destructor can change its drop order. |
| `needless_bool` for `if a { return true; } false` in a block that is not the tail of the body, such as `!{ .. }` | Proposes `a`. | No finding. | The value then stays inside the block. `!{ a }` gives the opposite result. |
| `ifs_as_logical_ops` for `!if a { b } else { false }` | Proposes `!a && b`. | Proposes `!(a && b)`. | With `a` and `b` false, the original gives true. The driver's edit gives false. |
| `collapsible_else_if` for `else { if c { 2 } else { 3 }; }` | Proposes `else if c { 2 } else { 3 }`. | No finding. | The semicolon discards the value. The edit changes the type of the branch. Rust reports E0308. |
| `if_then_some_else_none` for `if x.valid() { Some(x) } else { None }` | Proposes `x.valid().then(\|\| x)`. | Proposes `x.valid().then_some(x)`. | The value has no call or operator. `unnecessary_lazy_evaluations` rejects the driver's closure and proposes the native form. |
| A condition on several lines in `needless_bool` and the other condition edits | Joins the operands of the last operator on one line. | Keeps the source text of the condition. | The formatter owns line breaks. The edit changes only the reported construct. |
| `collapsible_if` with a comment after the inner `if` or before the outer block | Proposes an edit that removes the comment. | Keeps the warning. Withholds the edit. | An edit must not remove a comment. |
| `manual_map` for `if let Some(g) = x { // SAFETY: .. \n Some(unsafe { f(g) }) } else { None }` | Proposes `x.map(\|g\| unsafe { f(g) })`, which removes the comment. | Keeps the warning. Withholds the edit. | An edit must not remove a comment, and a fix that removes a `// SAFETY:` comment hides the reason for the `unsafe` block. The [control](../../crates/rsc-lint/tests/clippy/verified.rs) is `manual_maps_in_if_let`. |
| `doc_markdown` for a word in a table at the end of the documentation | No finding. It reports the word when a paragraph follows the table. | Reports the word in both cases. | The later paragraph does not change the word. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `documentation_words`. |
| `doc_lazy_continuation` for a lazy line whose range the driver cannot map to the source | No finding. | Reports the line with its edit. | rustdoc renders the line inside the list item or quote. The driver maps each range with `source_span_for_markdown_range`, which gives no span in three forms: an empty range in docs that mix `///` with a `doc` attribute, docs in two files (`///` on `mod m;` and `//!` in `m.rs`), and a range whose text occurs twice on a doc line that an attribute macro writes again. The [control](../../crates/rsc-lint/tests/clippy/verified.rs) is `unmapped_lazy_lines`. |
| `needless_lifetimes` edit when the parameter before the elidable lifetime has a bound, as in `impl<'a, 'b: 'a, 'c>` | Removes `: 'a, 'c`. | Removes `, 'c`. | The driver measures the previous parameter without its bound, so its edit also removes the bound `'b: 'a`. The [control](../../crates/rsc-lint/tests/clippy/verified.rs) is `bounded_parameter_edit`. |
| `must_use_unit` when another attribute follows `#[must_use]` | Gives help without an edit. | Removes `#[must_use]` and its line break. | The other attributes stay. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `function_attributes`. |
| `shadow_unrelated` for `for x in x` | Reports `shadow_unrelated`: `x` shadows a previous, unrelated binding. | Reports `shadow_reuse`: `x` is shadowed. | The loop binds an item of the earlier `x`. Clippy documents `shadow_unrelated` for a binding that does not use the original value. It reports `shadow_reuse` for `let x = x.into_iter().next();`. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `shadowed_bindings`. |
| `option_if_let_else` for `match self.m.get(&k) { None => 0, Some(r) => self.put(*r) }` in a method with `&mut self` | Proposes `self.m.get(&k).map_or(0, \|r\| self.put(*r))`. | No finding. | The closure needs unique access to `*self` while the result of `get` borrows it. Rust reports E0500. The pinned source names this check as open work. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `option_branches`. |
| `unnecessary_wraps` edit for `Option<Vec<u8>>`, and for `Option<F>` below `use super::m1::F` | Proposes the types `std::vec::Vec<u8>` and `m1::F`. | Proposes `Vec<u8>` and `F`, as the source writes them. | The driver prints the path of the definition. `m1::F` does not resolve in the module of the function, so that edit does not compile. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `wrapped_results`. |

The native check follows the driver in four cases and reports none of them.
They are a sequence of return guards, a comment inside a return guard, an `else if` branch for `if_then_some_else_none`, and an inner `if let` before Rust 2024.
A value with a call, an index or an operator on a value gets `then(|| value)`. The call must run only when the condition holds.

`doc_markdown` and `doc_paragraphs_missing_punctuation` follow the pinned driver on each documented item, field and file.
They use its default `doc-valid-idents` list. An item under an inactive `cfg` needs the activation decision of the host.

`undocumented_unsafe_blocks` follows the pinned driver. A safety comment counts above the block, above its statement or at its start.
The rule groups for statements, operators, options, branches, collections, expressions, arithmetic and platform checks visit methods as well as free functions.

`missing_docs_in_private_items` reports each item, field and variant that the crate does not export, also in an inline module.
A module declaration such as `mod name;` needs the file of the module, because that file can hold the documentation.
`too_many_lines` counts each line of a body with code outside a comment, as the pinned driver does.

Six rules that are on by default follow the pinned driver more closely.
`inherent_to_string` needs `self` as the only parameter. `needless_question_mark` reads the value of `return` and the last value of a body.
`while_let_on_iterator` omits a loop whose body uses the iterator. Its edit adds `by_ref` when the function uses the iterator after the loop.
`crate_in_macro_def` reads each exported macro.
`nonstandard_macro_braces` uses the default delimiters of Clippy, and the package setting is an input.
`let_and_return` before Rust 2024 needs the signature of each call in the value, so the check reports a value without a call only.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `default_rule_forms`.

The loop rules and the storage rules visit methods and the functions of inline modules as well as free functions.
`explicit_iter_loop` and `explicit_into_iter_loop` need the type of the receiver. The check reads the type of a parameter.
`explicit_iter_loop` reports a vector or an array, and a shared reference to a vector, an array or a slice.
The edit borrows an owned receiver and keeps a shared reference as it is. A `&mut` receiver gets no finding, as in the pinned driver.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `loop_receivers`.

Four loop rules that are on by default read the exits of the loop body, as the pinned driver does.
`never_loop` gives no finding when a `continue` starts the next pass. A `continue` in an inner loop or a closure does not count.
`for_unbounded_range` gives no finding when a pass can leave the loop by `break`, `return`, `?`, a labeled `continue` or a call that never returns.
A macro other than a print or a format can hold such an exit, so the check takes it as an exit too.
The edit names the type of the start: a suffix, a character or a parameter. An unsuffixed literal needs the inferred type, so the check withholds that edit.
`explicit_counter_loop` needs the `let` of the counter in the block of the loop, no `continue` in the body and no use of the counter after the loop.
`for_kv_map` needs a shared or unique reference to a `HashMap` or a `BTreeMap`. The pattern `(_, v)` gives `values` or `values_mut`.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `loop_exits`.

Four more loop rules follow the conditions of the pinned driver. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `loop_conditions`.
`while_let_loop` needs two arms without a guard. The `break` arm must match each other value: `_`, a binding, `None` or `Poll::Pending`.
`single_element_loop` needs Rust 2021 for a bare array, a body that is not empty and no `break` or `continue`.
`manual_flatten` needs an inner pattern that matches each value and no use of the element in the body.
`needless_range_loop` gives no finding when the body also uses the container without the index.

`drop_non_drop` and `forget_non_drop` need a struct of the file that is not `Copy` and has no destructor and no field with one.
The check accepts a field of a primitive type or a reference. Each other field type needs the type facts of the host.
`drop_non_drop` also needs a struct without `#[must_use]` and a call that is not the body of a match arm.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `drop_types`.

`cognitive_complexity` follows the score of the pinned rule. Each `if`, `while`, `for`, `?` and `.await` adds one, and so does each `match` with two or more arms and each guard.
Each `return` and each `?` lowers the score: by one in a function that returns a `Result`, else by one half.
A closure and an inner item keep their own score. A macro adds what its expansion holds, so the check knows the standard macros only.
A function with another macro needs its expansion, and an `async` function needs the score of its body. The check stays silent for both.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `complexity_scores`.
`needless_for_each` reads a receiver that is a name, an array or a call by path, as the pinned driver does.

`arbitrary_source_item_ordering` follows the pinned rule. The package setting `source-item-ordering` selects the kinds of items. Clippy checks all five by default.
The other settings keep the defaults of Clippy: the seven module groupings without an order inside a grouping, `const`, `type` and `fn` for associated items, and the alphabetical order in each implementation.
A setting other than the default needs an input of the group. An item with `#[repr]` keeps the order of its fields.
A test item, a `use` list, a `use` with `*` and a name that starts with `_` do not count, as in the pinned driver.
A macro call can make items. The check leaves out a list of members that holds one.
The build can leave out an item under `cfg`. The check compares neither that item nor the next one. The activation decision of the host can close that gap.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `item_order`.

`absolute_paths` counts the segments of each path through the root of a crate, as the pinned driver does. The variant of an enum and the item of a trait add no segment.
Before an associated function or constant, Clippy reports the path of the type, because rustc resolves that path. The check tells a trait from a type by the traits of the standard library and of the file.
A path through another crate needs the names of the external crates of the package. The group takes them as an input. A local module and an import with the name of a crate keep their paths.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `absolute_path_forms`.

`use_self` reads an implementation without generics for a struct, an enum or a union of the file. It reports each type and each path that names that type, as the pinned driver does.
The name in a generic argument counts too. An inner item and a macro keep the name. In an implementation of a trait of the file that names the type in a signature, the check leaves that signature alone.
A generic implementation needs the type facts of the host. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `use_self_paths`.

Nine more rules that are on by default follow the conditions of the pinned driver. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `default_rule_conditions`.
`toplevel_ref_arg` writes `let x = &mut v;` for `let ref mut x = v;`, keeps a declared type and puts an operation in parentheses after `&`.
It also reports a `ref` parameter, and it leaves each pattern to `ref_patterns` when that rule is on.
`unused_io_amount` needs a call with a buffer, so the guard of an `RwLock` gives no finding. `zombie_processes` reports a child that the statement drops at once, and its edit adds `.wait()`.
A bound child needs the uses of the binding, so the check stays silent for it.
`let_underscore_lock` reports a lock of `parking_lot` only. rustc reports the lock of `std` with its own lint, and `File::lock` is no guard.
`await_holding_refcell_ref` needs a `RefCell` receiver. `await_holding_invalid_type` reads the package setting `await-holding-invalid-types`, which is empty by default.
`manual_pattern_char_comparison` needs the parameter of the closure as the compared value.
`suspicious_arithmetic_impl` and `suspicious_op_assign_impl` read each operator trait. They report the one binary operator of a method when it belongs to another trait.

The standard, borrow, iterator, future and settings groups apply their body rules to methods and to the functions of inline modules.
Their rules for parameters and signatures read top-level functions only. Clippy skips a method of a trait implementation for several of them.

`manual_is_multiple_of`, `manual_div_ceil`, `manual_midpoint` and `manual_isolate_lowest_one` propose a method of the standard library.
The method needs Rust 1.87, 1.73, 1.85 and 1.97. `i32::midpoint` and the other signed forms need Rust 1.87.
The operator group takes the minimum Rust version of the package as an input. Below that version the check gives no finding.
The check reads the type of each operand from a parameter or from a parenthesized operation on one. `is_multiple_of` and `div_ceil` need unsigned operands, as in the pinned driver.
A reference divisor needs a dereference in the edit. A divisor that is a local, a constant or a call needs its type, so the check withholds that edit.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `operator_versions`.

`must_use_candidate` omits a function with a parameter that the function can change, as the pinned driver does.
The file shows a type parameter, `impl Trait`, a trait object and a function pointer, and `self` of a struct with a field of a type parameter.
A struct with a cell in a field needs the type facts of the host. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `changing_parameters`.

`min_ident_chars` checks the name of each item, field, variant and binding, as the pinned driver does.
The package list of permitted short names is an input. Clippy has a default list.
A trait fixes the names in its implementation. A parameter there needs the parameter names of the trait.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `short_item_names`.

`shadow_same`, `shadow_reuse` and `shadow_unrelated` follow the pinned driver in each scope of a body. The table gives the one difference.
The check compares a binding with the nearest earlier binding of its name in a block, a branch, an arm, a loop or a closure.
A binding of a completed block or of another branch is no earlier binding. A name in a macro argument counts as a use.
A pattern in a macro argument needs the expansion of the host. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `shadowed_bindings`.

`option_if_let_else` follows the pinned driver for `if let` and for `match`, and for `Some` and for `Ok`.
It reports no `else if` branch, no value of the unit type and no `const fn`.
It reports no branch that leaves with `return`, `?`, `break`, `continue` or `.await`.
The message names `map_or_else` when the default value has a call, an index, a macro or a statement.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `option_branches`. The check stays silent where a comparison needs one of these types:

- **Capture.** The driver omits a local that both branches use unless each use is a shared borrow. The check knows a parameter with a shared reference type or a primitive type.
- **Field.** The driver omits a field access on a local whose type can lose one field by a move. The check knows a shared reference.
- **Default value.** The driver names `map_or_else` for a constructed value with a destructor. `len`, `is_empty`, `as_ref` and each operator need the operand types.
- **Receiver.** The tested value is a method result, and a branch changes or moves the receiver. The signature of the method tells whether the result borrows the receiver.

A macro in a branch needs its expansion. The check assumes that it holds no `return`.

The edit is `v.map_or(default, |x| body)`, as the driver writes it. A default with a call gives `map_or_else`. A function without arguments goes by its name.
A reference adds `as_ref` or `as_mut`, so the edit needs the type of the tested value.
The file shows that type for `&v`, for `&mut v`, and for a parameter or a field with an option, a result or a reference type.
The field must belong to a struct of the file. The check withholds the edit for a local, a call result and a field of another file. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `option_edits`.

A restricted item such as `pub(crate)` is not exported. The checks for exported items report only plain `pub`.
An item of an inline module without `pub` is not exported, unless a `pub use` of the file names that module.
A `pub` item in a private module of another file needs the module facts of the host. So does a re-export from another file.

`missing_inline_in_public_items` also reports a method with a body in an exported trait.
It reports a method of a trait implementation when the file shows that the crate exports the trait and the type.
rustc reads only the outer name of that type. A generic argument does not count.
A reference, a slice, an array, a tuple, a pointer and a type parameter have no name, so the trait alone decides.

A name from `std`, from another crate or from the prelude is exported. A path through `crate`, `self` or `super` needs the module facts of the host.
A type alias needs its target. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `exported_trait_methods`.

`unnecessary_wraps` omits an exported function and a method that a trait declares, as the pinned driver does.
It reports `Option` with `Some` and `Result` with `Ok`. It reads the last value of the body, of each branch and of each arm, and the value of each `return`.
The edit removes the wrapper from the result type and from each returned value.

The check stays silent when the body holds a `?` or a macro that the standard library does not define. The expansion of such a macro can hold a `return`, as `bail!` does.
An alias other than `io::Result` does not show the order of its type arguments, so the check withholds the edit. An alias without type arguments needs its definition.
The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `wrapped_results`.

Three comparisons stay incomplete until the host supplies a fact.
`a != b` inside a closure needs the operand types. The check proposes `!(a != b)` without them.
A method call or a dereference in the value of `if_then_some_else_none` needs the receiver type. The check proposes the closure without it.
With Rust 2024 and Rust 1.88 or later, `collapsible_if` joins an outer or inner `if let` with `&&` and gives the edit.

The third is `implicit_return` in a closure. It needs the type of the value. The check reports a closure when the syntax shows that type.
The forms are a declared result type, a literal, a comparison, a reference, a cast, a tuple, an array, a struct value, `Some`, `Ok`, `Err`, `None` and a closure.
A name, a field, a call and an arithmetic operator need the type facts of the host. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `closure_returns`.

## Release condition

A comparison on extracted inputs cannot establish complete project equivalence.
Compare each rule on the corpus and top 1,000 crates under the same configuration, levels and suppressions.
Apply the [compatibility rule](#compatibility-rule). Document each difference with a pinned driver result, a counterexample and a control.
All other findings must agree.
A semantic rule also needs qualified analysis. The host must report each owned finding once.
The [literal tests](../../crates/rsc-lint/tests/clippy.rs) and `cargo xtask compare-lint` protect the controls during development.
