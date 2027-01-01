# Native Clippy rules

`rsc-lint` ports Clippy rules to the syntax tree and to the facts of `rsc-resolve` and `rsc-analysis`. It starts no process.
Until the [release condition](#release-condition) holds, Clippy decides each project result. A native finding cannot fail a project check, claim an expectation or authorize an edit.

[Crate check](#check-a-crate) · [Rule catalog](#discover-rules) · [Policy](#inputs-and-scope) · [Examples](#comparison-cases) · [Proved edits](#proved-edits) · [Types](#semantic-inputs) · [Differences](#differences-from-clippy)

## Compatibility rule

Match Clippy where its result is correct and gives the best form of the Rust code.
Differ only where the native result is correct and the Clippy result is not, or where the native result is provably better.
Each [difference](#differences-from-clippy) names the pinned driver result, a counterexample and a control.
A missing required fact leaves the comparison incomplete. Count these cases separately from differences.

## Check a crate

[`verified::check_crate`](../../crates/rsc-lint/src/clippy/verified/package.rs) checks one crate as the
driver does in one build. A host calls it once for each build of a crate. No other call runs a rule on source code.

1. Add the records of the other crates to `Store::standard()`.
2. Read the crate with [`rsc_resolve::expand::Expanded::read`](parser.md#resolve-names-and-trace-macro-expansions). Supply the edition, the external crates and the host `cfg`. `Store::macro_at` gives the macros of the other crates.
   `facts()` gives the crate after the expansion of its macros. `written(&facts)` gives the files as the source writes them.
3. Make an `rsc_analysis::Source` from `facts()`. The [types](#types-of-the-crate) come from it and from the store.
4. Supply a `Package` with the minimum Rust minor and patch versions, `clippy.toml` settings, external crates and format macros.
5. Set `Package::library` to `Some(name)` for a linkable library and `None` for an executable. Only a library supplies a dependency record.
6. Set `Package::harness` to `true` if the compiler invocation uses `--test` and to `false` otherwise.
   The harness replaces the entry point. A binary with only `--cfg test` keeps its own `main` and the `main_recursion` check.
7. Supply the level of each rule before source attributes. Read it from the Cargo `[lints]` table and the command line.

One walk of each module file calls each rule that can be on. It also gives the rustc lint [`unreachable_pub`](#unreachable-public-items).
Each `Finding` has the rule, the primary range, the message and the edits of the driver. `note` holds the reason that `clippy.toml` gives.
The attributes of the crate root, of each `mod` item above a file and of the file then decide each level.
An attribute names a Clippy rule, a rustc lint, or a group of either, such as `clippy::style`, `unused` or `warnings`.
After expansion, the check skips inactive code. A `#[test]` function is active when the host `cfg` sets `test`.
Rules that run before expansion, such as `non_minimal_cfg`, can report removed code.
For these rules, each loaded file uses its own attributes and the attributes on its `mod` declaration.
Attributes on the enclosing module apply to inline code.
A rule that depends on another rule, such as `question_mark` on `question_mark_used`, reads its level at the finding.
`#[clippy::msrv]` sets the minimum version for its item. A rule stays silent where that version lacks its proposal.
An `allow-*-in-tests` setting applies below `#[cfg(test)]`.
A file with a syntax error gives its error and no finding. Syntax that only needs a nightly feature is no error.
The `unreachable_pub` check counts a `pub` item of a binary as exported.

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

`check_crate` reads the level of each finding with these steps. A host reads the level of a [feature name](#feature-names) with them.

1. Use `SourcePolicy::read` on a file without a syntax error. Supply the host's activation decision for each conditional payload.
2. Supply the selected driver's qualified rule and group names. Include the aliases of that driver.
3. Use `crate_level` for a package check. Use `at` for a place in the file.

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

## Proved edits

The driver marks a proposal as machine applicable even where it changes the behavior. `Finding::proved` is true only where the new code keeps it.
A proved edit calls only methods of the library, or it deletes an import. It removes no panic and no comment, and it does not move a destructor.
Before a host writes a proposal of the driver, compare its rule, ranges and text with a proved finding on the same revision. Review each other proposal.

| Rule under `clippy::` | Proved edit | Case for a review |
| --- | --- | --- |
| `get_first` | `s.get(0)` gives `s.first()`. | A trait of the crate gives `first` to `&&[T]`, and `s` has this type. |
| `get_last_with_len` | `s.get(s.len() - 1)` gives `s.last()`. | `s` can be empty. The subtraction can then panic. |
| `iter_next_slice` | `s[1..].iter().next()` gives `s.get(1)`. | `s` can be empty. The range then panics. |
| `iter_count`, `bytes_count_to_len`, `needless_as_bytes` | `s.bytes().count()` gives `s.len()`. | An own `Deref` can give another value at each call. |
| `iter_nth`, `bytes_nth` | `s.iter().nth(i)` gives `s.get(i)`. | `s.bytes().nth(i).unwrap()` gives `s.as_bytes()[i]`, which has another panic message. |
| `iter_nth_zero`, `iter_skip_next` | `s.iter().skip(i).next()` gives `s.iter().nth(i)`. | The iterator is a binding. It can have an own `nth`, and its destructor then runs later. |
| `filter_next` | `s.iter().filter(f).next()` gives `s.iter().find(f)`. | `f` is no closure in the call, or it moves its captures. They can then live longer. |
| `single_component_path_imports` | `use core;` is deleted. | The crate has more files, or a macro or a condition can add a path to the import. |

A trait can change the result of `len`, `iter` or `first` on an array.
For example, `a.iter().next()` can give the last element if the trait reverses the iterator.
The proof checks the methods of both expressions.
It fails after a macro without facts, an undecided condition, a missing module or an import from a crate without a record.
A call on `&[T]` or `&str` needs none of this, because the own methods of the receiver win over each trait.
The proof assumes that a derive adds impls only for its own type, and that a macro statement adds no trait to its block.

The proof takes the length from an array type or from `if s.is_empty() { return None; }` at the start of the function.
The second form proves one element of a binding that no later code can change. A call to `returning()` gives no such proof.
The pattern `mut /* input */ s` still permits reassignment. After `s = &[]`, the old length check cannot rule out a panic.
For `s[1..].iter_mut().next()`, the driver proposes `s.get(1)`, which does not compile. `Finding::correction` holds the proved text `s.get_mut(1)`.
If the edit would remove a comment, the finding keeps neither proposal.
Both `iter_skip_next` and `iter_skip_zero` report `skip(0).next()`. Their edits overlap, so apply one of them.

The proof for an import needs a crate of one file whose text shows each path.
A macro, a condition, a module file or a path such as `crate::core`, `super::core` or `name::*` gives none.
Only an import that fills a line also removes its LF or CRLF.
The [controls](../../crates/rsc-lint/tests/clippy.rs) are `proved_edits`, `unread_parts_prove_no_edit` and `checked_import_deletions`.

## Unreachable public items

`check_crate` gives the rustc lint `unreachable_pub` with its level. It reads the module facts of `rsc-resolve`.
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

The rules that depend on exports read the same facts.
A rule for an exported item reports only when the source proves the export. A rule for a private item reports only when no macro output can export the item.
A method of a type that an unexpanded macro defines, such as a `bitflags!` type, gives no report. Its levels need the expansion.

## Disallowed items

The `disallowed_*` rules find each use of an item that a `disallowed-*` list of `clippy.toml` names.
Clippy compares the definitions of the compiler. The native rules compare the full path of each use.
A use gives a finding only when the source proves its path.

1. The matcher of the [workspace rules](workspace-lints.md#match-macros-methods-calls-and-paths) finds each macro and method.
   Each other written path and each field access is a use too.
2. The imports and exports of the crate give the path of a macro, a function or a type. They follow a rename, a re-export and a glob import.
3. The type of the receiver gives the path of a method or a field.
4. A path of `core` or `alloc` counts as the path of `std`.

The message names the path of the list. A `reason` becomes a note. A `replacement` becomes an edit.
An entry that names no item gives no finding. Clippy also warns about that entry in `clippy.toml`.
Clippy reports these uses, and the native rules do not:

- an item of the crate itself
- an item of a dependency through another path than the path of the list
- a method or a field of a value whose type the source does not give, such as a value from a dependency
- a type of a dependency before the name of a function or a constant, such as `Date` in `Date::new()`
- a method that the analysis cannot give to one trait
- a name from a glob import in a function body, from the glob import of a dependency, or below a glob re-export
- a macro whose name the crate also gives to a macro of its own, and a standard macro in a crate with a `#[macro_use]` dependency
- a use in the body of a `macro_rules!` macro, in a derive or in an attribute

## Feature names

[`workspace_features`](../../crates/rsc-lint/src/clippy/cargo.rs) compares the two Clippy rules on the names of Cargo features. Both default to allow.
Clippy still decides them. The host supplies resolved Cargo metadata with the implicit features.

1. Supply the feature keys of each member in Cargo order, and sort the keys of one member. Equal keys of two members give one finding.
2. Supply the levels at the root of the crate that Clippy checks.
   Without a compiler, give `CratePolicy::read` a callback that returns `None`.
   The check can ignore a conditional attribute when every payload selects only `no_std`, a language feature or documentation.
   An unknown payload, a conditional lint level, a crate condition or a forbidden override stops the comparison.
   Keep the source selector range in `CrateLevel` separate from the diagnostic location and the manifest link.
3. Use `FeatureName::help` for manual advice. A rename can break a dependent package.

A prefix check precedes a suffix check. A key can trigger both checks.
The negative prefixes are `no-`, `no_`, `not-` and `not_`. The redundant prefixes use `use` or `with` and the same separators.
The redundant suffixes are `-support` and `_support`.

## Configuration file

Teams keep their `clippy.toml`. The native rules read it with the keys, defaults and diagnostics of the pinned driver.
The host reads the file. No rule reads a file.

1. Call [`config::locate`](../../crates/rsc-lint/src/clippy/config.rs) with `CLIPPY_CONF_DIR`, else the package directory.
   It searches that directory and each parent. `.clippy.toml` comes before `clippy.toml` in one directory.
   Warn about `Located::ignored`, as the driver does.
2. Supply the bytes of the file to `ClippyConfig::read`. It checks the 98 keys and the 3 deprecated names of the pinned driver.
   Show each `ConfigProblem` at its byte range. An `Error` fails the check, as in the driver. A `Warning` does not.
3. Pass the `ClippyConfig` in the `Package`. A rule reads its setting there, or the pinned default.
   The `msrv` of the file wins over `rust-version` of the package.

The reader follows TOML 1.0 without dates and times. It has no third-party dependency, and it accepts at most 1 MiB.
An unknown key is an error with the nearest key name, also in a table of a list. A deprecated key is a warning, and its value applies under the current name.
A value of the wrong type is an error, and the key keeps its default. A list keeps its valid elements.
In a list with a default, such as `doc-valid-idents`, a `".."` element adds the defaults. Other lists keep `".."` as a value.
The five ordering keys of `arbitrary_source_item_ordering` pass without a check. An integer above `i64::MAX` is an error.
The driver writes `expected an array of length `{N}`` for a pair of the wrong length. The native message names the length 2.
The [configuration controls](../../crates/rsc-lint/tests/clippy/config.rs) and the `lint_config` fuzz target check the reader.

## Compare the fixtures

The [source groups](../../crates/rsc-lint/tests/fixtures/stock) hold direct forms of the rules with their controls.
The [configured groups](../../crates/rsc-lint/tests/fixtures/stock/groups) add a `clippy.toml` or more files.
The native test selects the rules from both sets of expected findings. This includes rules that only the driver reported.
In the modules group, the driver also reads the directory tree and included files. The native test receives the root source and configuration.
The report identifies differences for module paths, definitions in module roots and the size of included files.
These comparisons cannot decide a project result or authorize an edit.

1. Add the form and a near miss to the group of the rule. Write the expected finding by hand in the [source cases](../../crates/rsc-lint/tests/fixtures/corpus.rs) or the [configured cases](../../crates/rsc-lint/tests/fixtures/cases.rs).
2. Run the [source tests](../../crates/rsc-lint/tests/clippy/verified.rs) and the [configured tests](../../crates/rsc-lint/tests/clippy/remaining.rs). Each group runs with all its rules, with each rule alone and with no rule.
3. Run `cargo xtask compare-lint clippy::RULE`. It compares the messages, the [locations](../../xtask/src/compare/configured.rs) and the ordered proposals with the driver.
4. Check each proposed edit separately. Withhold alternatives, placeholders and changes that need more evidence.

A rule that is on can change the finding of another rule.
`manual_unwrap_or_default` takes the zero fallback from `manual_unwrap_or`.
`string_add_assign` takes the assignment from `string_add`.
`must_use_without_reason` changes the attribute that `must_use_candidate` proposes.
`question_mark_used` suppresses one `question_mark` suggestion. A local allowance restores that suggestion.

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

The driver compiles metadata only. It uses installed compiler libraries for dependency cases.
The gate checks supported driver inputs and reports unavailable targets. Explicit selections require the complete requested input.
The [driver records](../../xtask/src/compare/configured.rs) preserve expansion chains, file identities and span roles.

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

### Types of the crate

[`rsc_analysis::Typed`](../../crates/rsc-analysis/src/typed.rs) gives the type that rustc gives an expression, or none.
It infers types and selects traits as the compiler does, on the crate after the expansion of its macros.
Each answer belongs to a place that a file of the crate writes.
A rule asks for a type, the method that a call selects, the traits of a type or the adjustments of a value.
An unknown part of a type stays unknown, and a rule that needs that part stays silent.
Code below an attribute macro, such as `#[tokio::main]`, has the types that it has as written. `#[async_trait]` and `#[async_recursion]` box the future of each `async` function.

| Code without a type | Reason |
| --- | --- |
| A use of another crate | The store holds no record of that crate. |
| A name of the prelude, such as `Vec`, below a glob import of such a crate | The import can hide the name. |
| A name of an item whose `cfg` the host cannot decide | The name can also come from the prelude or from another crate. |
| The output of a procedural macro, or of a macro of a crate without a record | The expansion does not have its rules. |
| An array whose length only the compiler computes, such as `size_of` of a struct | The analysis evaluates numbers, and it knows the size of a primitive type only. |

[`Store::standard()`](../../crates/rsc-analysis/src/standard.rs) holds the definitions of the standard library for `x86_64-unknown-linux-gnu`. Each host gives the same findings.
[`cargo xtask std-types`](../../xtask/src/compare.rs) writes this record from the pinned compiler. `typed::record` makes the record of another crate from its source.
A host that links another compiler, 1.100 or later, writes the record of that toolchain with the text in [`WRITER`](../../crates/rsc-analysis/src/standard.rs).
`cargo xtask compare-types DIRECTORY...` compares each answer with the pinned compiler. An answer is the type of an expression or a name, the method of a call, or the signature of a public item. One wrong answer fails the command.

A constant expression has the value that the pinned `ConstEvalCtxt` gives it.
A message prints a type as the driver does: each type by its name and each lifetime as `'_`.

`result_large_err` compares a lower bound of the size of the error type with `large-error-threshold`. The bound holds on each target.
It counts each known part, the padding and the tag of an enum whose parts have no niche. An unknown part, such as a generic parameter, counts as empty.
A dependency record keeps the packing limit of each struct and the field restrictions that can let an enum omit its tag.
The active build conditions select the packing limit.

`large_enum_variant` needs the sizes of all active variants. A field of unknown size can hide a tie.
For an enum without `Copy` in a crate that uses `std`, the rule can suggest boxing large fields. Review the allocation cost before applying it.

For `&*x`, `borrow_deref_ref` can suggest `x`. When the referent implements `Deref`, the rule also offers `&**x`.
These are separate choices. The second can change the type.

The optional pointer rules check casts, raw borrows and target alignment.
`cast_ptr_alignment` needs a known alignment for both types. It excludes the pointer argument of an unaligned load or store.
`cast_slice_different_sizes` compares the element sizes at the ends of a cast chain.
A slice pointer keeps its element count when the element size changes. Check the new count before using the pointer.
Review each pointer edit. None qualifies for automatic application.

`incompatible_msrv` reads the `#[stable]` version of each path, type and inherent method of `std`, `core` and `alloc`. A call in a constant context reads `#[rustc_const_stable]`.
It gives no finding for a trait method, a type in a bound, the trait of an `impl` or the type in `LazyLock::new`. A name whose definitions have different versions gives none either.
[`cargo xtask std-stability`](../../xtask/src/stability.rs) reads the versions from the `rust-src` of the pinned toolchain into [`stability.tsv`](../../crates/rsc-analysis/src/stability.tsv).
A re-export keeps the version of its definition, so a definition below the module of the path wins over one elsewhere.

### Active code

[`rsc_resolve::Crate::active`](../../crates/rsc-resolve/src/lib.rs) tells whether a node is active in the host
configuration. It reads the `cfg` and `cfg_attr` attributes of each node of a file, also of a statement or an
expression, with the `cfg` options of the host. A rule skips code that the configuration removes or cannot decide,
because the driver checks only active code. A name in a function means a declaration of that configuration.
Undecided code has no types.

### Format macros

The pinned driver treats a call of a macro that `#[clippy::format_args]` marks as a call of `format_args!`.
`log` 0.4.21 and later and `anyhow` mark their macros. An earlier `log` marks none, and the driver gives no finding.
[`verified::format_macros`](../../crates/rsc-lint/src/clippy/verified.rs) reads the marked `#[macro_export]`
macros of one source file of a dependency. It parses only a file that names the attribute, so a host can cache the
result for each package version. The host passes the macros of the resolved dependencies as `log::info` in
`Package::macros`. A local marked macro needs no input. A call resolves through its path, a `use` item of its
file (also renamed or by a glob) or a `#[macro_use] extern crate` of the crate root.
The driver finds the format string in the expansion. The native rules take the one string literal whose arguments
match its placeholders, and stay silent when no literal or more than one literal fits.
`useless_borrows_in_formatting` and `uninlined_format_args` read marked macros.

## Differences from Clippy

The native result differs from the pinned driver in the cases below. Each other difference is a defect or an [open form](#open-forms).
A row that names no control has it in the [probe crates](../../crates/rsc-lint/tests/fixtures/probes) or in a [test](../../crates/rsc-lint/tests/clippy/remaining.rs) whose name starts with `boolean_`.

| Rule and input | Pinned driver | Native result | Reason |
| --- | --- | --- | --- |
| `needless_bool`, `bool_to_int_with_if` and `if_then_some_else_none` before Rust 2024, with a condition such as `*n.borrow()` on a local `n` | Proposes the condition as the tail expression. | Keeps the warning. Withholds the edit. | The tail temporary outlives `n`. Rust reports E0597. A local with a destructor can change its drop order. |
| `needless_bool` for `if a { return true; } false` in a block that is not the tail of the body, such as `!{ .. }` | Proposes `a`. | No finding. | The value then stays inside the block. `!{ a }` gives the opposite result. |
| `ifs_as_logical_ops` for `!if a { b } else { false }` | Proposes `!a && b`. | Proposes `!(a && b)`. | With `a` and `b` false, the original gives true. The driver's edit gives false. |
| `collapsible_else_if` for `else { if c { 2 } else { 3 }; }` | Proposes `else if c { 2 } else { 3 }`. | No finding. | The semicolon discards the value. The edit changes the type of the branch. Rust reports E0308. |
| `if_then_some_else_none` for `if x.valid() { Some(x) } else { None }` | Proposes `x.valid().then(\|\| x)`. | Proposes `x.valid().then_some(x)`. | The value has no call or operator. `unnecessary_lazy_evaluations` rejects the driver's closure and proposes the native form. |
| `ref_binding_to_reference` for `&ref x: &&str` with `println!("{x}")` | Replaces the capture with `{&x}`. | Keeps the warning. Withholds the edit. | A format string cannot capture an expression. See [the binding test](../../crates/rsc-lint/tests/clippy/verified.rs) named `ref_binding`. |
| `ref_binding_to_reference` for `fn escaped<'a>(&ref x: &'a &'a u8) -> &'a &'a u8 { x }` | Returns `&x` after removing `ref`. | Keeps the warning. Withholds the edit. | Rust rejects the borrow of the local with E0515. See `escaped` in `ref_binding`. |
| `ref_binding_to_reference` for a shorthand field in `Label { x }` | Proposes `Label { &x }`. | Keeps the warning. Withholds the edit. | A shorthand field requires a name. See `field` in `ref_binding`. |
| A condition on several lines in `needless_bool` and the other condition edits | Joins the operands of the last operator on one line. | Keeps the source text of the condition. | The formatter owns line breaks. The edit changes only the reported construct. |
| An edit whose range holds a comment, for example of `collapsible_if`, `let_and_return` or `manual_map` | Proposes an edit that removes the comment. | Keeps the warning. Withholds the edit. | An edit must not remove a comment. A `// SAFETY:` comment gives the reason for an `unsafe` block. The [control](../../crates/rsc-lint/tests/clippy/verified.rs) is `manual_maps_in_if_let`. |
| `single_match` with three identical `// bla` comments | Replaces the match with an `if let` that keeps one comment. | Keeps the warning and withholds the edit. | Each comment can explain a different branch. The [control](../../crates/rsc-lint/tests/clippy.rs) in `proved_edits` keeps a comment inside an array. |
| `question_mark` for a match on `&mut x` or `&x` with an `Option` payload | Proposes `&mut x?` or `&x?`. | Proposes `x.as_mut()?` or `x.as_ref()?` for a place. | The driver borrows a temporary. A write can change a copy. A move can invalidate another use of `x`. See [`borrowed_match_keeps_the_place`](../../crates/rsc-lint/tests/clippy.rs). |
| `unnecessary_cast` on `1.5_f32 as f32`, `7e-3f64 as f64` or `0xff_u8 as u8` | Proposes `1_f32`, `7_f64` or `ff_u8`. | Keeps the fraction, exponent and radix in `1.5_f32`, `7e-3_f64` and `0xff_u8`. | The first two proposals change the number. The third names an identifier. Both sides suggest `-5_f32` for `-5 as f32`. See [`cast_values`](../../crates/rsc-lint/tests/clippy/verified.rs). |
| `cast_slice_from_raw_parts` with `p.add(1)` inside an `unsafe` block | Moves the argument outside the block. | Keeps the warning and withholds the edit. | Rust reports E0133 on the pointer operation. See [`slice_parts`](../../crates/rsc-lint/tests/clippy/verified.rs). |
| `cast_slice_different_sizes` with a statement before a cast | Replaces the block and removes the statement. | Reports the size change and keeps the block. | A statement can have side effects. See [`slice_chain`](../../crates/rsc-lint/tests/clippy/verified.rs). |
| `fn_to_numeric_cast_any` on `one as u64` where `one` takes an argument | Proposes `one() as u64`. | Keeps the warning and withholds the edit. | Rust reports E0061 for the missing argument. See [`function_calls_in_casts`](../../crates/rsc-lint/tests/clippy/verified.rs). |
| `fn_to_numeric_cast_any` on a callback field or a dereferenced pointer | Proposes `h.run()` or `*p()`. | Uses `(h.run)()` or `(*p)()`. | The first form can call a method. The second can dereference the result. See `pointer_calls_in_casts`. |
| `fn_to_numeric_cast_any` on a function that returns `*const [u8]` | Casts the result to an integer. | Keeps the warning and withholds the edit. | A slice pointer carries a length. Rust reports E0606. |
| `fn_to_numeric_cast_with_truncation` on an address used as `u8` | Changes the type to `usize`. | Keeps the warning and withholds the edit. | A later use or another array element can require `u8`. See `numeric_cast_uses`. |
| `large_enum_variant` with a local `Box` or no prelude | Proposes `Box<[u32; 51]>`. | Keeps the warning and withholds the edit. | A local type can keep the array inline. Rust reports E0107 for a type without parameters and E0425 without a binding. |
| `unused_async_trait_impl` in Rust 2021 without a `Future` import | Proposes `impl Future<Output = u32>`. | Uses `impl std::future::Future<Output = u32>` with the standard library in scope. | Rust reports E0405. The 2024 prelude includes the trait. See [the scope checks](../../crates/rsc-lint/tests/clippy/remaining.rs). |
| `missing_transmute_annotations` with an imported type named `u8` | Uses `[u8; 16]` for the primitive array. | Checks the exports of wildcard imports before proposing the edit. | A type from another crate can hide the primitive. Rust reports E0308. See [the import checks](../../crates/rsc-lint/tests/clippy/verified.rs). |
| `transmute_ptr_to_ref`, `transmute_ptr_to_ptr` and `useless_transmute` with an imported type | Uses the module path in the cast, even for a machine-applicable edit. | Checks the path and reuses an explicit pointee type. | An import of `Word` does not import `types`. Rust reports E0433. See [the pointer checks](../../crates/rsc-lint/tests/clippy/verified.rs). |
| `transmute_ptr_to_ref` with a type declared in a function | Can put the function name in a machine-applicable cast. | Includes the function name in the message. Uses the local name in an edit only after resolving it. | A function cannot serve as a module in a type path. See `local_pointee`. |
| `missing_transmute_annotations` with a local `u128` | Uses the name `u128` for the primitive. | Keeps the warning and withholds the edit. | The argument has type `core::primitive::u128`. Rust reports E0308. |
| `missing_transmute_annotations` inside `mod nested` with a local type `Bar` | Proposes `t::<u128, nested::Bar>`. | Uses `t::<u128, Bar>` after checking the name. | Rust reports E0433 for the module path unless the module imports its own name. |
| `missing_transmute_annotations` for a type that a macro defines | Prints the module path from the crate root. | Keeps the warning if the type has no written declaration. Withholds the unverified edit. | Importing a type does not import its module. Rust reports E0433. See [`transmute_module_scope`](../../crates/rsc-lint/tests/clippy/verified.rs). |
| `transmute_ptr_to_ref` from `*const u8` to `&mut u8` | Proposes `&mut *p`. | Keeps the warning and withholds the edit. | Rust rejects a mutable borrow through a const pointer with E0596. See [`transmute_edits`](../../crates/rsc-lint/tests/clippy/verified.rs). |
| `transmute_int_to_non_zero` with only `NonZeroU8` in scope | Proposes `NonZero::new_unchecked(x)`. | Keeps the warning and withholds the edit. | The alias does not bring `NonZero` into scope. Rust reports E0433. See [`transmute_edits`](../../crates/rsc-lint/tests/clippy/verified.rs). |
| `precedence` for `a - b /* keep */ \| c` | Proposes `(a - b) \| c`. | Proposes `(a - b) /* keep */ \| c`. | The comment can explain the mask. |
| `octal_escapes` for `b"\01"` | Proposes `b"\x0001"` for a null byte before a digit. | Proposes `b"\x001"`. | The driver's edit adds a digit. |
| `int_plus_one` for `low + 1 <= high` | Proposes `low < high`. | Keeps the warning. Withholds the edit. | With overflow checks, `low + 1` can panic. |
| `suspicious_operation_groupings` for `a.x == b.x && a.y == b.x` | Marks `a.y == b.y` as machine applicable. | Asks for a review of that text. | The edit changes the value. |
| `redundant_at_rest_pattern` for `let [all @ ..] = values;` | Proposes `all`. | Keeps the warning. Withholds the edit. | The pattern can borrow a `&mut [i32]` again. The edit moves it, and Rust reports E0382 at a later use. |
| `redundant_pattern` in a parameter, such as `mut p @ _: &mut i32` | Proposes `mut p`. | Keeps the warning. Withholds the edit. | The edit can change the lifetime of a borrow. Rust then reports E0597. |
| `single_component_path_imports` for `#[cfg(unix)] use libc;` | Removes `use libc;`. | Removes the item with its attributes. | The attribute would then belong to the next item. |
| `arbitrary_source_item_ordering` for an item or a member with its own `#[allow(..)]` | Reports it. The level at the module or the item that holds the list decides. | No finding. | The attribute states the decision of the author. |
| `cfg_not_test` for `#[cfg(any(test, not(test)))]` | Reports the attribute. | No finding. | The predicate holds in a test build. |
| `doc_markdown` for a word in a table at the end of the documentation | No finding. It reports the word when a paragraph follows the table. | Reports the word in both cases. | The later paragraph does not change the word. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `documentation_words`. |
| `doc_lazy_continuation` for a lazy line whose range the driver cannot map to the source | No finding. | Reports the line with its edit. | rustdoc renders the line inside the list item or quote. The driver maps each range with `source_span_for_markdown_range`, which gives no span in three forms: an empty range in docs that mix `///` with a `doc` attribute, docs in two files (`///` on `mod m;` and `//!` in `m.rs`), and a range whose text occurs twice on a doc line that an attribute macro writes again. The [control](../../crates/rsc-lint/tests/clippy/verified.rs) is `unmapped_lazy_lines`. |
| `needless_lifetimes` edit when the parameter before the elidable lifetime has a bound, as in `impl<'a, 'b: 'a, 'c>` | Removes `: 'a, 'c`. | Removes `, 'c`. | The driver measures the previous parameter without its bound, so its edit also removes the bound `'b: 'a`. The [control](../../crates/rsc-lint/tests/clippy/verified.rs) is `bounded_parameter_edit`. |
| `cast_possible_truncation` for `small!(x)` when the macro casts `$e as u8` | Suggests `u8::try_from(x)` in the macro definition. | Reports the cast without an edit. | The definition cannot name the caller's local variable. Rust reports E0425. The [control](../../crates/rsc-lint/tests/fixtures/probes/casts.rs) is `g01`. |
| `must_use_unit` and `double_must_use` | Removes `#[must_use]` and keeps the space after it. Gives no edit beside another attribute. | Removes the attribute with the space or line break after it. | The other attributes and the documentation stay. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `function_attributes`. |
| `shadow_unrelated` for `for x in x` | Reports `shadow_unrelated`: `x` shadows a previous, unrelated binding. | Reports `shadow_reuse`: `x` is shadowed. | The loop binds an item of the earlier `x`. Clippy documents `shadow_unrelated` for a binding that does not use the original value. It reports `shadow_reuse` for `let x = x.into_iter().next();`. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `shadowed_bindings`. |
| `option_if_let_else` for `match self.m.get(&k) { None => 0, Some(r) => self.put(*r) }` in a method with `&mut self` | Proposes `self.m.get(&k).map_or(0, \|r\| self.put(*r))`. | No finding. | The closure needs unique access to `*self` while the result of `get` borrows it. Rust reports E0500. The pinned source names this check as open work. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `option_branches`. |
| `unnecessary_wraps` edit for `Option<Vec<u8>>`, and for `Option<F>` below `use super::m1::F` | Proposes the types `std::vec::Vec<u8>` and `m1::F`. | Proposes `Vec<u8>` and `F`, as the source writes them. | The driver prints the path of the definition. `m1::F` does not resolve in the module of the function, so that edit does not compile. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) is `wrapped_results`. |
| `bool_comparison` for `(a \|\| b) == true && c`, `ifs_as_logical_ops` for `(if a { b } else { false }) == c`, `deref_addrof` for `*&(a + b) * c`, and `match_single_binding` for `match n { _ => a + b } * c` | Proposes `a \|\| b`, `a && b` and `a + b`. | Proposes `(a \|\| b)`, `(a && b)` and `(a + b)`. | The next operator binds more tightly. The driver's edit changes the value. |
| `bool_comparison`, `needless_bool` and `manual_assert` for `a < b` on floats or on an unknown type | Proposes `a >= b` for the negation. | Proposes `!(a < b)`. | With NaN, both orderings are false. |
| `comparison_to_empty` for `s >= ""` and `s < ""` | Proposes `!s.is_empty()` and `s.is_empty()`. | Keeps the warning. Withholds the edit. | The first comparison is always true. The second is always false. |
| `match_like_matches_macro`, `implicit_saturating_sub`, `manual_unwrap_or` and `manual_unwrap_or_default` for an `else if` | Proposes text without braces after `else`. | Proposes the text in braces. | `else` needs a block. The driver's edit does not parse. |
| `manual_strip` with an index in the body | Names the new value `<stripped>`. | Names it `stripped` where that name is free. | The driver's text does not compile. |
| `manual_strip` for `#[allow(unused)] let n = &s[2..];` | Removes the declaration and leaves its attribute behind. | Keeps the declaration and its attribute. Uses a fresh binding for the slice. | Moving `n` outside the attribute can fail under `deny(unused_variables)`. |
| `manual_strip` for `let n = rest.len(); let rest = &s[2..];` in the body | Binds `rest` before both statements. | Binds `stripped`. | `rest.len()` must read the earlier `rest`. |
| `only_used_in_recursion` | Renames the parameter only. | Renames each use too. Withholds the edit when the new name is in use. | The driver's edit does not compile. |
| `manual_is_finite` for `x != f32::INFINITY && x != f32::NEG_INFINITY` | Proposes `!x.is_infinite()`, `x.is_finite() \|\| x.is_nan()` and `x.is_finite()`. | Proposes `!x.is_infinite()`. | The last text of the driver gives another value for NaN. |
| `manual_filter` for `Some(x) => if even(x) { Some(x) } else { None }` | Proposes `a.filter(e&ven)`. | Proposes `a.filter(\|&x\| even(x))`. | The driver's edit does not parse. |
| `needless_nonzero_get` for `(n.get()).leading_zeros()` | Removes `.get())`. | Removes `.get()`. | The driver's edit does not parse. |
| `useless_borrows_in_formatting` for `&format!("a")`, and `unnecessary_lazy_evaluations` for `x.unwrap_or_else(\|\| matches!(b, 1))` | Proposes the text of the macro definition. | Proposes `format!("a")` and `unwrap_or(matches!(b, 1))`. | The driver's edit does not compile. |
| `useless_borrows_in_formatting` for `println!("{0} {0:p}", &a)` | Reports the borrow. | No finding. | `{:p}` prints the reference. |
| `uninlined_format_args` for `{0 }` | Proposes `{a}`. | Proposes `{a }`. | The edit changes only the name. |
| `single_range_in_vec_init` for `[0..200]` | Proposes `collect::<std::vec::Vec<i32>>()`. | Proposes `collect::<std::vec::Vec<_>>()`. | The range gives the type of the items. |
| `unnecessary_unwrap` for `if o.is_none() { 0 } else { o.unwrap() }` | Suggests `if let Some(<item>) = o`. | Keeps the warning. Withholds the edit. | The suggestion swaps the branches. |
| `let_unit_value` for `let a = unit(); let f = \|\| a;` | Removes `let a = `. | Keeps the warning. Withholds the edit. | The closure still reads `a`. The driver's edit does not compile. |
| `iter_kv_map` for `m.into_iter().map(\|(k, _)\| k)` with `m: &HashMap<u8, u8>` | Proposes `m.into_keys()`. | Proposes `m.keys()`, and `m.values_mut()` for the values of a `&mut` map. | `into_keys` takes the map by value. Rust reports E0507. |
| `iter_kv_map` for `m.iter().map(move \|(_, v)\| v + n)` | Proposes the closure without `move`. | Keeps `move`. | The iterator can leave the function that owns `n`. Rust then reports E0373. |
| `unnecessary_fold` for `fold(false, \|a, &x\| a \|\| x > 1)` | Proposes `any(\|x\| x > 1)`. | Proposes `any(\|&x\| x > 1)`. | The items are references. Rust reports E0308. |
| `unnecessary_fold` for `fold(false, \|a, x\| a \|\| a && *x > 1)` | Proposes `any(\|x\| a && *x > 1)`. | Keeps the warning. Withholds the edit. | The edit removes the parameter `a`. Rust reports E0425. |
| `unnecessary_to_owned` for `for x in s.to_owned() { text(&x); }` with `s: Vec<String>` | Proposes `for x in s { text(x); }`. | Proposes `for x in &s { text(x); }`. | The driver's edit passes a `String` for a `&str`. Rust reports E0308. |
| `unnecessary_lazy_evaluations` for `x.unwrap_or_else(\|\| (a + 1) / 2)` with `a: i8` | Proposes `unwrap_or((a + 1) / 2)`. | No finding. | `a + 1` can panic where the closure does not run. The driver keeps the closure `\|\| a + 1`. |
| `unnecessary_literal_unwrap` for `unsafe { let y = x + 1; Some(y).unwrap_unchecked() }` | Removes `unsafe { let y = x + 1; ` and the call. | Removes only the call. | The driver's edit deletes a statement. Rust reports E0425. |
| `needless_late_init` for an `if` at the end of a block, as in `let a; let x = D(5); if c { a = D(1); } else { a = D(3); }` | Moves `let a` below `x`. | No finding. | `D` has a destructor. The edit reverses the order of the two drops. |
| `from_str_radix_10` for `i64::from_str_radix(&format!("{s}1"), 10)`, and `iter_on_single_items` for `Some(vec![1]).iter_mut()` | Proposes the text of the macro definition. | Proposes `format!("{s}1").parse::<i64>()` and `std::iter::once(&mut vec![1])`. | The driver's edit does not compile. |
| `single_char_add_str` for `t.push_str(concat!("a"))` | Proposes `t.push('oncat!(\"a\"')`. | No finding. | The driver's edit does not parse. |
| `redundant_pattern_matching` for `match o { Some(_) if test => false, _ => true }` | Proposes `o.is_none()`. | No finding. | The edit loses the guard. |
| `match_single_binding` for `[match f() { x => x + 1 }]`, a `static` and `let y = match f() { _ => 1 };` | Proposes statements without a block. | Proposes a block. | The driver's edit does not parse, or gives `y` the value of `f()`. |
| `match_single_binding` for `let y: u16 = match f() { x => x.into() };` and for a `let` with `else` | Removes the type and the `else`. | Keeps the type. Withholds the edit for `else`. | The type can select the conversion. A refutable pattern needs the `else`. |
| `infallible_destructuring_match` for `let x = match t { T(i, ..) => i };` | Proposes `let T(x) = t;`. | Proposes `let T(x, ..) = t;`. | Rust reports E0023. |
| `redundant_guards` for `S { a: y } if y == 1`, `x if x.starts_with(&[1, 2,])` and `&x if matches!(x, 1 \| 2)` | Proposes `S { a: y: 1 }`, `[1, 2,, ..]` and `&1 \| 2`. | Proposes `S { a: 1 }`, `[1, 2, ..]` and `&(1 \| 2)`. | The first two do not parse. The last one gives the alternatives two types. |
| `redundant_guards` for `x if x == Cow::Borrowed("a")`, for a type that implements `PartialEq` itself, and for `x @ 1..=9 if x == 1` | Proposes the value as the pattern. | No finding. | A pattern compares the structure and not with `==`. The edit also loses the pattern after `@`. |
| `redundant_guards` for `E::A(x) if matches!(x, 1..=3 if x > 1)` and `Cow::Owned(x) if x == "a"` | Proposes `E::A(1..=3) if x > 1` and `Cow::Owned("a")`. | No finding. | The first edit loses the name `x`. The second one matches a `String` with a `&str`. |
| `manual_unwrap_or` for `match o { Some(x @ 2..) => x, _ => 1 }` | Proposes `o.unwrap_or(1)`. | No finding. | `Some(0)` gives 1. The driver's edit gives 0. |
| `manual_ok_err` for `match r { Ok(x) => Some(x), Err(_) => None }` before another use of `r: Result<u8, String>` | Proposes `r.ok()`. | Keeps the warning. Withholds the edit. | The call moves `r`. Rust reports E0382. |
| `match_str_case_mismatch` for `r#"A"C"#` | Proposes `"a"c"`. | Keeps the warning. Withholds the edit. | The driver's edit does not parse. |
| `wildcard_enum_match_arm` for `match e { y if test => 1, E::A => 2, _ => 3 }` | Proposes `y @ E::B` for the `_`. | Proposes `E::B`. | Another arm binds `y`. |
| `bad_bit_mask` for `x & 1 > 1`, `x \| 5 > 3` and a signed `x & 0 > -1` | Says "always true", "always false" and "always false". | Says the opposite. | `x & 1` is at most 1, `x \| 5` is at least 5 and `x & 0` is 0. The [control](../../crates/rsc-lint/tests/clippy/remaining.rs) of this and the next three rows is `operator_differences`. |
| `invalid_upcast_comparisons` for `x as u32 > 300` with `x: i8`, and `(x as i8) < 0` with `x: u32` | Says "always false". | No finding. | `-1_i8 as u32` is 4294967295. `200_u32 as i8` is -56. |
| `modulo_one` for `n % ONE` and `n % (2 - 1)` with a signed `n` | No finding. | Reports the remainder. | The divisor is 1. |
| `double_comparisons` for `a < b \|\| a > b` on floats | Proposes `a != b`. | No finding. | With NaN, both orderings are false and `a != b` is true. |

### Open forms

`check_crate` does not run each rule of the catalog yet, and some rules find only a part of their forms.
A `clippy.toml` setting that no rule reads yet, such as `doc-valid-idents`, keeps its pinned default.
A line with `-` in a [probe record](../../crates/rsc-lint/tests/fixtures/probes) shows such a form, unless a row above explains it.
The check also stays silent or withholds the edit where it needs one of these facts:

- a [type](#types-of-the-crate) of another crate, when the store holds no record of it
- the output of a procedural macro, or an item in the arguments of a macro
- the file of an `include!`, or the document that a `doc` attribute includes
- the value of a constant that only the compiler computes, or the `cfg` of a type of another crate

## Release condition

A comparison on extracted inputs cannot establish complete project equivalence.
Compare each rule on the corpus and top 1,000 crates under the same configuration, levels and suppressions.
Apply the [compatibility rule](#compatibility-rule). Document each difference with a pinned driver result, a counterexample and a control.
All other findings must agree.
A semantic rule also needs qualified analysis. The host must report each owned finding once.
The [literal tests](../../crates/rsc-lint/tests/clippy.rs) and `cargo xtask compare-lint` protect the controls during development.
