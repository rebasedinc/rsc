# Format a shared Rust syntax tree

The experimental `rsc-fmt` crate formats a tree from `rsc-syntax`. TC1.4 remains open.
The caller supplies the source language edition when it parses the file.
The caller selects the style edition and the other [settings](#settings) separately.

1. Parse the complete source file with `rsc_syntax::parse`.
2. Call `rsc_fmt::format` with the borrowed tree and the `Options`.
3. Retain the original file if the formatter returns an error.

```rust
use rsc_fmt::{Options, StyleEdition, format};
use rsc_syntax::{Edition, parse};

let tree = parse(b"fn answer()->i32{42}", Edition::E2021);
let options = Options::new(StyleEdition::E2024);
let bytes = format(&tree, options).expect("supported layout");
assert_eq!(&*bytes, b"fn answer() -> i32 {\n    42\n}\n");
```

An unchanged result borrows the source bytes. The first four syntax frames use stack storage.
Stack storage also holds eight nested bodies and two entries each for control headers, binary operations and continuation lines.
It holds two enclosing statements and eight comma positions across open lists.
When an inner list closes, the outer list keeps its comma positions.
Each stack allocates a separate buffer only when the input exceeds its capacity.
The formatter uses the source storage while the emitted bytes match. Import sorting and list wrapping can require temporary storage.
An import path stores up to two segments directly. Only longer paths need a segment buffer.
A path ends in a binding or a group. The formatter attaches comments before it sorts each group.
Import groups reuse one sorting buffer per file. Lists that wrap after an edit share one other buffer.
The renderer reuses the first argument measurement when the list and the renderer inspect the same chain.
The formatter preserves a Rust script's frontmatter and formats the Rust code after the closing fence.
`FormatError::Syntax` carries the first rejecting diagnostic and its original byte range.
`FormatError::Unqualified` identifies a layout that still needs implementation. Either error discards the whole candidate.

`#[rustfmt::skip]` protects the item, statement, or field that carries it. The formatter reads the directive from its parsed attribute path.
It treats the word `skip` in a documentation comment as text.
`#[rustfmt::skip::macros(html)]` preserves the input to `html!` inside the annotated item.
`#[rustfmt::skip::attributes(flags)]` protects `#[flags(...)]` even when the directive follows it.
Both directives apply to nested items. A sibling outside the scope uses its own formatting rules.
An inner directive such as `#![rustfmt::skip::macros(html)]` applies throughout its enclosing scope.

The formatter spaces attribute paths and literal values. Nested metadata lists can break across lines.
An attribute can observe the commas of a function call. The formatter can retain those commas and still wrap [independent assertions](../../crates/rsc-fmt/tests/fixtures/chain-width/assertion-rows-2021.rs).
It checks the tokens of each changed argument before it restores the surrounding item.
A [callback inside an assertion](../../crates/rsc-fmt/tests/fixtures/chain-width/assertion-links-2021.rs) keeps its own continuation indentation.
Custom attribute arguments keep their punctuation, including a trailing comma. [Attribute examples](../../crates/rsc-fmt/tests/fixtures/attribute-layout)

Long types can break inside their argument lists. A method chain can break before a method or inside its final call.
A separate comment before a field or method uses the indentation of that link. [Chain comments](../../crates/rsc-fmt/tests/fixtures/chain-width/comments-default.rs)
An [attribute above a receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/attributed-chain-default.rs) has its own line. It uses none of the chain width.
A [chain in a record](../../crates/rsc-fmt/tests/fixtures/chain-width/record-chain-default.rs) starts at the indentation of the field value.
A call measures all [conditional arguments](../../crates/rsc-fmt/tests/fixtures/chain-width/conditional-arguments-default.rs) before it splits a branch.
A preceding block must fit beside the other arguments. A final block can put its body on a new line.
A [method](../../crates/rsc-fmt/tests/fixtures/chain-width/path-arguments-default.rs) can break inside a type before the formatter joins its type arguments.
A [function path](../../crates/rsc-fmt/tests/fixtures/chain-width/generic-calls-default.rs) can break after `::<`. A receiver must still fit the call and its try operators.
A [nested call](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-call-head-default.rs) can use more than 60 columns when the whole argument fits on one line.
If the arguments wrap, the [borrow and the function path](../../crates/rsc-fmt/tests/fixtures/chain-width/borrowed-call-head-default.rs) share 60 columns with the [opening parenthesis](../../crates/rsc-fmt/tests/fixtures/chain-width/method-call-limit-default.rs).
After a type argument splits, a [nested call](../../crates/rsc-fmt/tests/fixtures/chain-width/split-path-calls-default.rs) still reserves room for its caller's closing parenthesis.
An [empty call](../../crates/rsc-fmt/tests/fixtures/chain-width/split-empty-call-default.rs) needs room for both parentheses.
A [nested method](../../crates/rsc-fmt/tests/fixtures/chain-width/terminal-chains-default.rs) can start on the next line when its own chain must split.
A [callback](../../crates/rsc-fmt/tests/fixtures/chain-width/wrapped-closures-default.rs) reserves space for each surrounding delimiter.
A [nested callback](../../crates/rsc-fmt/tests/fixtures/chain-width/inner-method-line-default.rs) uses the indentation of the method that calls it.
The formatter accounts for [optional braces](../../crates/rsc-fmt/tests/fixtures/chain-width/conditional-body-2024.rs) before it chooses where to break the chain.
An [awaited call](../../crates/rsc-fmt/tests/fixtures/chain-width/awaited-subject-default.rs) can keep its arguments together when `.await` moves to the next line.
A [binding](../../crates/rsc-fmt/tests/fixtures/chain-width/assignment-links-default.rs) can move if the final method then needs a block that saves two or more breaks.
The first line reserves space for the [semicolon](../../crates/rsc-fmt/tests/fixtures/chain-width/receiver-margin-default.rs).
The [try operator](../../crates/rsc-fmt/tests/fixtures/chain-width/callback-try-default.rs) can move a method below its receiver.
A [macro inside a closure](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-callback-default.rs) counts only the closing delimiters inside the block.
For a multiline [record](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-record-call-default.rs) or [async block](../../crates/rsc-fmt/tests/fixtures/chain-width/method-block-default.rs), only the opening must fit beside the binding.
A [nested iterator](../../crates/rsc-fmt/tests/fixtures/chain-width/iterator-calls-default.rs) can move with its closure.
Each enclosing call reserves its own closing parenthesis.
A [borrowed array](../../crates/rsc-fmt/tests/fixtures/chain-width/array-calls-default.rs) inherits the remaining width of the enclosing argument.
A field value can start on its own line when the first name of a chain cannot fit beside the field name.
The same rule applies to the opening of a [nested record](../../crates/rsc-fmt/tests/fixtures/chain-width/record-head-default.rs).
A [callback list](../../crates/rsc-fmt/tests/fixtures/chain-width/callback-pairs-default.rs) counts the full width of each earlier callback.
An array type in a qualified path reserves space for the semicolon and its following space.
A [callback or index receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/guard-list-default.rs) can move with its arguments.
A [list of conditional compilation predicates](../../crates/rsc-fmt/tests/fixtures/chain-width/cfg-lists-default.rs) can use 70 columns inside the parentheses.
A single predicate can use the rest of the line.

A [record in a constructor](../../crates/rsc-fmt/tests/fixtures/chain-width/constructor-lists-default.rs) shares the space of the outer argument.
A record that starts a method chain can also put its fields on separate lines.

A [method with an async argument](../../crates/rsc-fmt/tests/fixtures/chain-width/async-receivers-default.rs) measures the first line of the block.
A [method on that block](../../crates/rsc-fmt/tests/fixtures/chain-width/block-methods-default.rs) can also move to its own line.
The outer argument comma does not take space from the last call inside the block.

A [multiline right operand](../../crates/rsc-fmt/tests/fixtures/chain-width/boolean-operands-default.rs) can move its operator to a new line.
Negation keeps the width limit of the call or chain that follows it.
An [else-if condition](../../crates/rsc-fmt/tests/fixtures/chain-width/comparison-ends-default.rs) uses the indentation of the branch to place its opening brace.

A [fallible method](../../crates/rsc-fmt/tests/fixtures/chain-width/fallible-methods-default.rs) can take a call that contains a macro.
The formatter checks each opening parenthesis with the closing punctuation and the final `?`.
A long first method can force the chain to split before the last method.

A [nested method](../../crates/rsc-fmt/tests/fixtures/chain-width/outer-methods-default.rs) can move below its receiver.
When the call still needs separate arguments, its opening parenthesis can stay with the outer method.
The chain counts both method names if they share that line.

A [final callback](../../crates/rsc-fmt/tests/fixtures/chain-width/final-predicates-default.rs) counts a negated condition before it drops its braces.
A [record with three fields](../../crates/rsc-fmt/tests/fixtures/chain-width/chained-records-default.rs) can use five lines when it breaks.
Moving the binding can keep a small record on one line.
A [range](../../crates/rsc-fmt/tests/fixtures/chain-width/field-ranges-default.rs) can break before its operator.
Its first call can reach column 100 when the semicolon moves with the second call.
A multiline first call uses its starting column and its last line to measure the remaining space.
The second call reserves the argument comma of a vertical list.
The formatter measures a [joined emoji](../../crates/rsc-fmt/tests/fixtures/chain-width/display-columns-default.rs) as one symbol with two display columns.
Each row of an [array](../../crates/rsc-fmt/tests/fixtures/chain-width/array-display-columns-default.rs) or [`vec!`](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-cells-default.rs) counts one column per Braille character and two per ideograph.
The emoji ranges use the single characters and components in Unicode 15.1. See the [Unicode license](../../unicode/LICENSE.txt).
The reference checks the byte count before the last two operands of a series of alternatives.
A short first operand can share a row with the next one.

A [string with several lines](../../crates/rsc-fmt/tests/fixtures/chain-width/continued-rows.rs) keeps its internal whitespace.
Style 2024 lets a quoted string exceed the margin when every newline has a continuation.
A method on that string must still fit the available columns.
A [cast](../../crates/rsc-fmt/tests/fixtures/chain-width/cast-methods-default.rs) can move its type below a call.
Only the first line of the operand counts against the width of the enclosing argument list.
A method with an [array argument](../../crates/rsc-fmt/tests/fixtures/chain-width/array-terminators-default.rs) counts the closing delimiters, try operators and semicolon.
A [nested method](../../crates/rsc-fmt/tests/fixtures/chain-width/closing-calls-default.rs) reserves the closing delimiters of the enclosing calls.
If the method cannot fit on a separate line, the caller can keep its receiver beside the opening parenthesis.
A break before an array can move a long method argument below its receiver.
Inside a block, an [inner closure](../../crates/rsc-fmt/tests/fixtures/chain-width/closure-signatures-default.rs) aligns its parameters independently of the enclosing call.
An outer call can break before its nested arguments. An index stays with its receiver when the next method wraps. [Nested calls](../../crates/rsc-fmt/tests/fixtures/nested-layout) · [Indexed receivers](../../crates/rsc-fmt/tests/fixtures/chain-receivers)
A [macro operand](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-operands-default.rs) reserves space for each following `?`.
A long list of alternatives can break before a separate `|`. A bar in a literal stays in the literal.
A short receiver can keep a field and a method together below an assignment.
An [indexed field](../../crates/rsc-fmt/tests/fixtures/chain-width/bound-receivers-default.rs) can stay with its index when earlier fields need separate lines.
A [method before an index](../../crates/rsc-fmt/tests/fixtures/chain-width/wrapped-receiver-default.rs) also counts toward the width of the receiver.
A [callback inside a list](../../crates/rsc-fmt/tests/fixtures/chain-width/middle-callback-default.rs) can force separate argument lines even when another argument follows it.
A short [range start](../../crates/rsc-fmt/tests/fixtures/chain-width/chain-ranges-default.rs) can keep `..` beside it when the end of the range spans several lines.
The formatter counts the [callback header](../../crates/rsc-fmt/tests/fixtures/chain-width/receiver-ties-2024.rs) before it moves the chain.
A [method break](../../crates/rsc-fmt/tests/fixtures/chain-width/record-limit-default.rs) can leave the receiver beside the binding and give a record more room.
A [split path](../../crates/rsc-fmt/tests/fixtures/chain-width/path-call-default.rs) still counts the original call column.
A [wide tuple](../../crates/rsc-fmt/tests/fixtures/chain-width/method-types-default.rs) can split before the last type argument.
Nested calls reserve the closing parentheses that share their line. An argument on its own line reserves space for its comma.
An [empty argument](../../crates/rsc-fmt/tests/fixtures/chain-width/unit-results-default.rs) still needs both delimiters in the last callback.
A [parenthesized receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/receiver-rows-default.rs) can end on a separate line before the next method.
A parenthesized argument can overflow its call only after a callee of fewer than four characters, as rustfmt allows.
Otherwise it gets its own row when it passes 60 columns or the row. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/call-width-2021.rs)
The formatter counts arguments through the opening brace of a [final block](../../crates/rsc-fmt/tests/fixtures/chain-width/chained-blocks-default.rs) against the 60-column chain limit.
A [nested callback](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-callbacks-default.rs) can move its body below the header.
A [short method](../../crates/rsc-fmt/tests/fixtures/chain-width/borrowed-method-default.rs) can keep its receiver when its arguments need separate lines.
Before `.await`, the formatter reserves space for the [statement terminator](../../crates/rsc-fmt/tests/fixtures/chain-width/await-margin-default.rs).
If the method name leaves no room for the opening parenthesis, the formatter [splits the empty call](../../crates/rsc-fmt/tests/fixtures/chain-width/await-limit-default.rs). Rustfmt returns that statement unchanged.
Short array and tuple elements can share a line up to a trailing comment. Each row reserves a column for a comma.
A constant or static item reserves space for the equals sign when it fits the type beside the name.
An array type can break after its semicolon. [Declaration examples](../../crates/rsc-fmt/tests/fixtures/chain-width/declarations-default.rs)
The final call argument can own a comment on the next line. Its comma goes before a trailing line comment.
[Call examples](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-5042)
The formatter measures adjacent trailing comments once per group. A blank line starts a new group. [Field and argument comments](../../crates/rsc-fmt/tests/fixtures/chain-width/field-comments-default.rs)
Match arms include the pattern, guard and arrow in the width before a comment.
The formatter counts display columns for supported Unicode characters when it aligns comments.
When a trailing comment exceeds 100 columns, the next short comment can align with it.
[Long field comments](../../crates/rsc-fmt/tests/fixtures/chain-width/field-budget-default.rs)
An item with an attribute row, or the last row of a multiline item, keeps one space before its comment and ends the group.
[Comment groups](../../crates/rsc-fmt/tests/fixtures/statement-layout/comment-groups-default.rs)
The formatter keeps the original [let binding](../../crates/rsc-fmt/tests/fixtures/chain-width/let-contract.rs) when a comment touches the assignment operator.
A comment beside a binary operator preserves the operands that share that operator.
A [comment after `=`](../../crates/rsc-fmt/tests/fixtures/chain-width/operator-comments-default.rs) can move a constant, static or conditional initializer to the next line.
Style 2021 aligns a continued comment with the first trailing comment after a statement, also in a match arm block. Style 2024 uses the block indentation.
The same rule applies after a method or an associated item in a trait or implementation.
A separate comment keeps the block indentation. [Style 2021](../../crates/rsc-fmt/tests/fixtures/statement-layout/associated-comments-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/statement-layout/associated-comments-2024.rs)
A comment between a closing brace and `else` gets its own rows at the indentation of the brace. [Style 2021](../../crates/rsc-fmt/tests/fixtures/statement-layout/else-comments-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/statement-layout/else-comments-2024.rs)
After an import, style 2021 aligns only the line comments that follow a trailing line comment. They end the import group, so the imports keep their order.
A trailing block comment starts the next comment at the block indentation in both styles. [Style 2021](../../crates/rsc-fmt/tests/fixtures/statement-layout/import-comments-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/statement-layout/import-comments-2024.rs)
[Style 2021](../../crates/rsc-fmt/tests/fixtures/attribute-layout/comments-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/attribute-layout/comments-2024.rs)
Between attributes, rustfmt counts the bytes of the whole line comment group and one space against a limit of 100.
Both styles use the block indentation for the next comment line.
After the last field or statement attribute, the first line must fit beside the attribute with room for the final punctuation.
A binding needs no space for its semicolon here. A macro statement follows the item rule.
Only style 2021 aligns the continued comment with the first comment after the last item attribute.
[Style 2021](../../crates/rsc-fmt/tests/fixtures/attribute-layout/comment-width-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/attribute-layout/comment-width-2024.rs)
The tests cover one-element tuples, borrowed arguments, and closures under both default styles. [Type examples](../../crates/rsc-fmt/tests/fixtures/type-width) · [Method examples](../../crates/rsc-fmt/tests/fixtures/closure-chains)

A multiline tuple type can split its enclosing field list. A multiline field attribute ends before the field type.
A function pointer measures its inputs and return type together.
Style 2021 uses one more indentation level for a wrapped `impl` parameter list than style 2024. [Signature examples](../../crates/rsc-fmt/tests/fixtures/signatures)
A type list follows the indentation of its `impl` header or `where` bound.
A trait can keep its name beside the colon when its arguments need separate lines.
When several bounds share a type, the first bound can wrap inside the return type of a callable trait.
The first `+` can follow its closing angle bracket. Later bounds use the continuation indentation.
See the [two callable results](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/issue-4689/two.rs).
The formatter measures a wrapped trait from its continuation indentation. A type alias can therefore exceed 100 columns on the first line.

For a single predicate on an empty `impl`, the header measurement excludes the block indentation and the braces.
It counts the spelling that the formatter emits. Counting a removed `for<>` changed the second pass.
[Pinned header rule](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/items.rs#L941-L955)
A function with no parameters can keep `()` together when its return type must break inside its type arguments.
When a plain [return path](../../crates/rsc-fmt/tests/fixtures/value-layout/long-result-path-default.rs) exceeds a full line, the formatter keeps the source signature and formats the body.
Each nested type argument in a [return type](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-result-path-default.rs) or [`impl` header](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-impl-path-default.rs) needs four more columns of indentation and room for a comma.
The formatter keeps an [enum declaration](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/crash-on-enum-generics/issue_6137.rs) unchanged if the default type cannot start beside its bounds.
An empty trait implementation can place a single `where` predicate on its header line. [Where clauses](../../crates/rsc-fmt/tests/fixtures/where-layout)
A split [tuple result](../../crates/rsc-fmt/tests/fixtures/chain-width/return-where-default.rs) puts `where` on the next row.
A parameter list can keep `where` beside its closing parenthesis.
A const parameter includes its default expression when the formatter measures the list. [Const defaults](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-4816/lib.rs)

Boolean expressions and let chains can break at their operators. A long assignment value can move to the next line. [Binding examples](../../crates/rsc-fmt/tests/fixtures/value-layout)
A callback can split its parameters after the first one. The formatter includes the borrow and closing punctuation in the available width.
[Callback arguments](../../crates/rsc-fmt/tests/fixtures/chain-width/callback-width-default.rs) · [Parameter alignment](../../crates/rsc-fmt/tests/fixtures/chain-width/callback-parameters-default.rs)
A constructor can keep a record pattern on its first line and put the fields below it. [Nested patterns](../../crates/rsc-fmt/tests/fixtures/chain-width/binding-patterns-default.rs)
[Style 2021](../../crates/rsc-fmt/tests/fixtures/chain-width/slice-groups-2021.rs) joins slice pattern elements even when the result exceeds the line width.
[Style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/slice-groups-2024.rs) uses the array width and puts a multiline record on a separate line.
When a constructor splits, its [pattern alternatives](../../crates/rsc-fmt/tests/fixtures/chain-width/field-patterns-default.rs) need space for the comma. The arrow goes on the closing line.
A tuple pattern with several elements splits when one element contains a multiline record.
A tuple pattern and its initializer use separate line widths. A multiline pattern puts its `else` on a new line. [Assignment and call examples](../../crates/rsc-fmt/tests/fixtures/assignment-calls)
A long `if` or `match` header can move below a binding. The formatter also checks whether the body needs another line. [Binding examples](../../crates/rsc-fmt/tests/fixtures/control-layout/binding-default.rs)
The formatter measures a long name with its borrow operators and grouping parentheses.
A nested list reserves space for the enclosing delimiters. A one-element tuple also needs its comma.
A control keyword stays with its first name. When the name cannot fit on either line, the formatter still breaks the header if that leaves fewer columns past the limit.
The next statement still uses the selected style. [Long names](../../crates/rsc-fmt/tests/fixtures/control-layout/long-names-default.rs)
An [arm block](../../crates/rsc-fmt/tests/fixtures/chain-width/panic-calls-default.rs) can keep a macro with one name or literal on a single line.
The call remains the value of the arm. The formatter keeps its parentheses and adds no semicolon.
A guard that ends with a block keeps the arm arrow beside its closing brace.
A multiline record pattern can end with the same token. Its arm body can still start beside the arrow.
A match guard can move below its pattern. A `for` loop can move its iterator below `in` when the method chain fits there. [Control flow examples](../../crates/rsc-fmt/tests/fixtures/control-layout)
A record field can break after its colon. Both styles keep raw strings beside the field name.
Style 2024 also keeps ordinary string literals there.
When a method call cannot fit a literal, the formatter retains the enclosing statement unless its layout has fewer columns past the limit. [Examples for both styles](../../crates/rsc-fmt/tests/fixtures/method-literal)
A grouped condition counts its closing parentheses even inside a [callback](../../crates/rsc-fmt/tests/fixtures/chain-width/guard-rows-default.rs).
A [guard](../../crates/rsc-fmt/tests/fixtures/chain-width/guards-default.rs) can move below split alternatives or a pattern followed by a let chain.
A [match subject](../../crates/rsc-fmt/tests/fixtures/chain-width/match-bindings-default.rs) can fit below a binding even when the brace needs another line.

A [callback block](../../crates/rsc-fmt/tests/fixtures/chain-width/callback-fields-default.rs) lets a record field split its method chain.
The last callback can move [record fields](../../crates/rsc-fmt/tests/fixtures/chain-width/callback-rows-default.rs) to separate lines before the whole argument list moves.
Only the first row of a [multiline vector](../../crates/rsc-fmt/tests/fixtures/chain-width/vector-head-default.rs) shares the binding.

An assertion can move a [method and its arguments](../../crates/rsc-fmt/tests/fixtures/chain-width/linked-assert-2021.rs) together.
A [guarded pattern](../../crates/rsc-fmt/tests/fixtures/chain-width/assertion-tails-2021.rs) can keep its argument rows inside a callback.
In [style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/assertion-tails-2024.rs), moving the receiver down can also split the final method call.
An [overlong literal](../../crates/rsc-fmt/tests/fixtures/chain-width/long-assert-default.rs) inside that method can prevent a break.
The formatter keeps each [macro comma](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-comma-default.rs).
When an array occupies a separate comparison row, [style 2021](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-lists-2021.rs) can use the remaining line width.
[Style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-lists-2024.rs) also applies the argument limit.

A [short method](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-receiver-default.rs) can share its line with a constructor.
The formatter measures the receiver at the call site and again below the binding.
The [inner method](../../crates/rsc-fmt/tests/fixtures/chain-width/binary-method-default.rs) counts the punctuation that must stay on that line.
A [callback](../../crates/rsc-fmt/tests/fixtures/chain-width/callback-opening-default.rs) needs room for its opening brace even when its body needs several lines.
Comments inside a [match arm](../../crates/rsc-fmt/tests/fixtures/chain-width/match-arm-note-default.rs) leave the width of the match header unchanged.

A [nested pattern](../../crates/rsc-fmt/tests/fixtures/chain-width/pattern-binding-default.rs) reserves its closing parentheses and the binding operator.
If the [fields and rest](../../crates/rsc-fmt/tests/fixtures/chain-width/pattern-rest-default.rs) fit together, they can share the line below the opening brace.
A [multiline tuple result](../../crates/rsc-fmt/tests/fixtures/chain-width/tuple-result-default.rs) puts each function parameter on a separate line.

A [multiline array](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-list-width-default.rs) can start beside the match arrow.
A [field before a method](../../crates/rsc-fmt/tests/fixtures/chain-width/receiver-field-width-default.rs) lets the chain split before the callback needs a block.
A [borrowed call](../../crates/rsc-fmt/tests/fixtures/chain-width/wrapped-method-try-default.rs) reserves its try operator inside the outer argument list.
A [closure](../../crates/rsc-fmt/tests/fixtures/chain-width/closure-initializer-default.rs) can stay beside the equals sign when a nested call must split.

A [block result](../../crates/rsc-fmt/tests/fixtures/chain-width/block-first-operand-default.rs) can start a comparison inside a closure.
Extra braces around the closure body can turn the block into a statement and leave the operator without its first operand.
The formatter moves the closure to its own argument line when it fits there.
If the comparison still cannot fit, the formatter keeps the [original binding](../../crates/rsc-fmt/tests/fixtures/chain-width/block-first-binding-default.rs).

A [conditional callee](../../crates/rsc-fmt/tests/fixtures/chain-width/conditional-callee-default.rs) keeps the opening parenthesis of its call beside the closing brace.
A [loop](../../crates/rsc-fmt/tests/fixtures/chain-width/iterator-callback-default.rs) can keep the iterator beside `in` and put its method on a new line.
A [nested call](../../crates/rsc-fmt/tests/fixtures/chain-width/iterator-argument-default.rs) can move the iterator below `in` when its opening parenthesis needs more room.

## Extend a layout rule

1. Reduce the failing file to the smallest example that still gives different bytes.
2. Record both passes of pinned rustfmt for each style. Ask the owner to resolve any new disagreement.
3. Add the example to a [contract test](../../crates/rsc-fmt/tests/contracts.rs) through `rsc_fmt::format`.
4. Change the function that makes the decision. Check both sides of the width limit.
5. Run the contract tests. Check the fixture and project comparisons for lost matches.

| Decision | Function |
| --- | --- |
| Measure a receiver, its methods and the final argument | [`chains::Shape::measure`](../../crates/rsc-fmt/src/chains.rs) |
| Measure the final method on its own line | [`chains::LastMethod::measure`](../../crates/rsc-fmt/src/chains.rs) |
| Choose between moving a single argument and breaking before its method | [`chains::PlainMethod::placement`](../../crates/rsc-fmt/src/chains.rs) |
| Check a nested method at the caller's indentation | [`chains::LastMethod::fits_argument`](../../crates/rsc-fmt/src/chains.rs) |
| Check the first row of a method argument | [`chains::wide_argument_head`](../../crates/rsc-fmt/src/chains.rs) |
| Fit method names before a long list of short arguments | [`chains::MethodHeaders`](../../crates/rsc-fmt/src/chains.rs) |
| Decide whether a method break saves a line | [`chains::Shape::split_at`](../../crates/rsc-fmt/src/chains.rs) |
| Decide whether to move the entire argument or break an inner call | [`chains::move_argument`](../../crates/rsc-fmt/src/chains.rs) |
| Find the first line of a nested record argument | [`chains::record_header`](../../crates/rsc-fmt/src/chains.rs) |
| Measure the arguments before a final closure and the closure header | [`chains::closure_arguments`](../../crates/rsc-fmt/src/chains.rs) |
| Align the next method after a grouped receiver breaks | [`chains::Shape::block_root`](../../crates/rsc-fmt/src/chains.rs) |
| Compare the initializer beside the binding and below it | [`chains::move_value`](../../crates/rsc-fmt/src/chains.rs) |
| Count later breaks in each position for a nested list | [`chains::Shape::move_packed`](../../crates/rsc-fmt/src/chains.rs) |
| Check whether the receiver fits below a binding or loop pattern | [`chains::Shape::move_after_assignment`](../../crates/rsc-fmt/src/chains.rs) |
| Fit a method and its try operators with or without match arm braces | [`chains::arm_tail_width`](../../crates/rsc-fmt/src/chains.rs) |
| Identify lists that already require separate lines | [`layout::list_open`](../../crates/rsc-fmt/src/layout.rs) |
| Fit an argument at the actual column with closing punctuation | [`ListStart::fit_call`](../../crates/rsc-fmt/src/layout.rs) |
| Wrap a list after its final width becomes known | [`List::close`](../../crates/rsc-fmt/src/layout.rs) |
| Distinguish a macro's indentation from whitespace in a literal | [`macro_args::rows`](../../crates/rsc-fmt/src/macro_args.rs) |
| Compare absolute and relative imports under each style | [`imports::Path::order`](../../crates/rsc-fmt/src/imports.rs) |
| Measure a predicate and group its trailing lifetime bounds | [`type_width::where_bounds`](../../crates/rsc-fmt/src/type_width.rs) |

For example, the [nested method test](../../crates/rsc-fmt/tests/fixtures/chain-width/overload.rs) checks nested calls to `with_overload` at different indentation levels.
A method can fit on a separate line near the left margin. Deeper in the block, its argument needs another line either way.
The [expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/overload-default.rs) keeps the method beside its receiver in that case.

The [multiple argument test](../../crates/rsc-fmt/tests/fixtures/chain-width/arguments.rs) checks three final calls.
The formatter measures the chain through the opening parenthesis. It also measures the method on a separate line.
Each measurement includes the closing punctuation. A trailing comma moves with the argument.
The [expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/arguments-default.rs) shows when a break before the method saves space.

A [nested call](../../crates/rsc-fmt/tests/fixtures/chain-width/method-first-row-default.rs) can keep two function names beside the method.
The formatter checks the opening parentheses against the 60-column argument limit and the 100-column line limit.
It counts a [cast](../../crates/rsc-fmt/tests/fixtures/chain-width/tuple-cast-default.rs) with its target type.
As the only element in an array or tuple, a [cast](../../crates/rsc-fmt/tests/fixtures/chain-width/cast-elements-default.rs) can use the full line before its operand splits.
A [tuple](../../crates/rsc-fmt/tests/fixtures/chain-width/tuple-room-default.rs) also needs space for the closing parenthesis of its caller.

A [conditional](../../crates/rsc-fmt/tests/fixtures/chain-width/conditional-closers-default.rs) can end its row with a comma when the enclosing call spans several lines.
The formatter counts only the punctuation on that row.
A [trailing block comment](../../crates/rsc-fmt/tests/fixtures/chain-width/packed-note-default.rs) can move the short arguments to a separate row.
The [macro example](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-opening-default.rs) shows how a binding makes room for the first row of a record.
The formatter keeps the macro tokens intact.

The [nested calls](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-methods.rs) test the same method at two indentation levels.
`list_open` records the widths in `CallFit`. Only `ListStart::fit_call` knows the column where the argument starts.
An initializer can move below its binding if the extra indentation changes where the method breaks.
The [expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-methods-default.rs) also shows how a second `?` can change the break.

The [match arms](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-calls.rs) put the same call after two patterns.
A break inside the argument list leaves the callee on the first line.
If that line is too long, the [outer call](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-calls-default.rs) moves its argument below the opening parenthesis.
A generic path can break inside its type arguments first.
A [trailing try](../../crates/rsc-fmt/tests/fixtures/chain-width/path-tries-default.rs) can leave the inner call with no space for arguments on that line.

The formatter counts the comma after a [bare jump or calculation](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-operands-default.rs).
A return with a multiline operand needs a block. [Style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-return-2024.rs) adds a semicolon inside that block.
Moving a [match below its binding](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-indent-default.rs) adds four columns to each arm.
The formatter keeps the subject beside the binding if that move would split a flat arm.

A [negated chain](../../crates/rsc-fmt/tests/fixtures/chain-width/boolean-receiver-default.rs) can move below the binding and keep its links together.
Each [index](../../crates/rsc-fmt/tests/fixtures/chain-width/indexed-binding-default.rs) uses its own argument width.
The formatter checks the [index inside a call](../../crates/rsc-fmt/tests/fixtures/chain-width/index-argument-default.rs) again after the argument moves.
If the index still needs several lines, the [inner method](../../crates/rsc-fmt/tests/fixtures/chain-width/index-alignment-default.rs) can start a new line.
An [indexed assignment](../../crates/rsc-fmt/tests/fixtures/chain-width/index-assignment-default.rs) also reserves the equals sign and both spaces.

A [string before a method](../../crates/rsc-fmt/tests/fixtures/chain-width/literal-field-default.rs) can move below the field name to leave room for the comma.
A [cast](../../crates/rsc-fmt/tests/fixtures/chain-width/cast-columns-default.rs) measures the last line of a split operand against the space at its starting column.
A [trailing comma](../../crates/rsc-fmt/tests/fixtures/chain-width/function-cast-comma-default.rs) still lets the formatter move the cast type below its operand.
A [callback inside a cast](../../crates/rsc-fmt/tests/fixtures/chain-width/cast-callback-default.rs) can keep its header together when the type moves below the call.

An attribute before `let` leaves a short condition intact.
[Style 2021](../../crates/rsc-fmt/tests/fixtures/chain-width/binding-attribute-2021.rs) counts the attribute lines when it places `else`.
[Style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/binding-attribute-2024.rs) measures from `let`.

The [method examples](../../crates/rsc-fmt/tests/fixtures/chain-width/method-tries-default.rs) keep `?` with the method or `.await` when the argument moves.
A [short receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/error-context-default.rs) can move with its method if the closing punctuation fits.
A [tuple pattern in a closure](../../crates/rsc-fmt/tests/fixtures/chain-width/closure-pattern-list-default.rs) uses the space on its own line.
If that [single parameter](../../crates/rsc-fmt/tests/fixtures/chain-width/tuple-parameter-default.rs) spans several lines, the return arrow starts a new line.
Before moving a [typed closure](../../crates/rsc-fmt/tests/fixtures/chain-width/signature-indent-default.rs), the formatter checks whether its extra indentation would split a method call.
[Style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/loop-argument-2024.rs) can keep an empty loop beside the return type when the callback starts on its own line.

A [try operator after a callback](../../crates/rsc-fmt/tests/fixtures/chain-width/callback-tries-default.rs) stays with the method.
When another method starts a new line, the formatter counts the try operator once.

An [awaited call](../../crates/rsc-fmt/tests/fixtures/chain-width/awaited-receiver-default.rs) can move below its caller and still need a break before `.await` or between arguments.
In `finish`, one extra column makes the inner call split its arguments even beside `Ok(`.
The formatter can then keep both function names together. A field access follows the same rule.

The [packed lists](../../crates/rsc-fmt/tests/fixtures/chain-width/packed-lists.rs) end with short arguments that share a line.
Each preceding method contributes its name, receiver and opening parenthesis to the first line.
The 100-column limit also reserves a closing parenthesis for each enclosing call.
`MethodHeaders` records when the first line of the outer argument or its child exceeds 60 columns.
The [expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/packed-lists-default.rs) shows how a break inside the child can keep the outer argument beside its caller.

The [binding examples](../../crates/rsc-fmt/tests/fixtures/chain-width/assigned-lists.rs) compare the space beside a binding with the space one level below it.
In `publish`, the nested method headers use exactly 60 columns.
The [expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/assigned-lists-default.rs) moves the call below the binding to make room for the closing parentheses.
In `frames`, both positions require breaks inside the call. `MethodPosition` counts the breaks at each nested method.
Moving the initializer saves a line with `renderer`. One more column in `renderers` removes that saving.

A [short receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/receiver-positions-default.rs) can keep its first method at the start of a line.
After `return` or a match arrow, a break before the method can keep its argument on one line.
An [inline arm](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-margin-default.rs) needs space for its comma. A block gives that space to the call.
The [comment examples](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-comments-default.rs) show when a comma stays with a comment after the block.

A [leading comment](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-leading-default.rs) comes after the arm arrow and before the block.
The formatter can enclose a single nested `match` or `if` in that block. The tree comparison still checks each branch and its value.
When the comment contains another `=>`, [style 2021](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-arrow-2021.rs) keeps the original `match` text.
[Style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-arrow-2024.rs) formats the arm and leaves the comment on its own line.

An [arm with a single jump](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-jumps.rs) can lose its braces when the jump fits on one line.
A leading comment keeps the block. [Style 2021](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-jumps-2021.rs) keeps the lone jump without a terminator.
[Style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/arm-jumps-2024.rs) adds a semicolon inside that block.
Both styles keep explicit semicolons and other statements. The tree comparison checks the jump keyword, label and operand.

A [generic method](../../crates/rsc-fmt/tests/fixtures/chain-width/generic-assignment-default.rs) can fit below a binding even when its type arguments make the whole call wider than 60 columns.
The formatter counts the method arguments separately. A binding before `else` needs the same space as a binding with a semicolon.
The [block examples](../../crates/rsc-fmt/tests/fixtures/chain-width/block-arguments-default.rs) show where braces, `?` and the final semicolon change a break.
A [braced macro](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-statement-default.rs) can end a statement inside a method argument without a semicolon.

The [receiver examples](../../crates/rsc-fmt/tests/fixtures/chain-width/receiver-calls.rs) compare two calls that differ by two columns.
The final method can move below the receiver when the complete argument needs more space than its continuation line.
The [expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/receiver-calls-default.rs) also covers a macro inside the receiver.

The [short method examples](../../crates/rsc-fmt/tests/fixtures/chain-width/short-methods-default.rs) compare `.or` and `.and`.
The short name `.or` can stay beside the constructor when its arguments need separate lines.
Moving the call below `=` can keep the constructor on one line.

A binding inside a callback uses the column after its own equals sign.
The [closure examples](../../crates/rsc-fmt/tests/fixtures/chain-width/assigned-closures-default.rs) show how two trailing `?` operators can move a method below the binding.
If the opening parenthesis cannot fit beside the receiver, the method can move to its own line.
In the [fold examples](../../crates/rsc-fmt/tests/fixtures/chain-width/fold-match-default.rs), the earlier arguments and closure parameters leave too little room for `match`.
Both forms of the `merge` closure put each argument on its own line.
The `needs_block` and `borrowed` examples keep braces when only the function name or receiver fits.
The [Rust 2024 let chain](../../crates/rsc-fmt/tests/fixtures/chain-width/let-chain-closure-default.rs) counts the closure body without optional braces on both passes.

The [final callback](../../crates/rsc-fmt/tests/fixtures/chain-width/match-columns-default.rs) uses the column after the earlier arguments and closure parameters.
If the name after `match` fits without the opening brace, the arguments can move to separate lines.
If the name itself exceeds column 100, the closure can open a block and put `match` on the next line.
With [two callbacks](../../crates/rsc-fmt/tests/fixtures/chain-width/two-callbacks-default.rs), both bodies must fit in full.
An empty `match` can share a line with the first callback. A `match` with arms needs separate lines.

The [binding examples](../../crates/rsc-fmt/tests/fixtures/chain-width/assigned-callbacks-default.rs) show how one more letter in a name can move a call below `=`.
Measure the complete callback without optional braces first.
If only the header fits, leave room for the closing parenthesis, each `?` and the semicolon.
The [conditional examples](../../crates/rsc-fmt/tests/fixtures/chain-width/conditional-callbacks-default.rs) compare the lines a break saves in the condition with the lines it adds to a nested callback.

A function inside the final method can put its arguments on separate lines.
The chain must fit through the function's opening parenthesis.
The [nested function test](../../crates/rsc-fmt/tests/contracts.rs) shows the change between 100 and 101 columns.
At 100 columns the outer list splits because the chain exceeds 60 columns.
At 101 columns the inner list splits. This lets the chain stay beside the caller.

A [nested method](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-method-default.rs) can keep a closure on one line after a break before the dot.
The formatter compares the printed call beside the binding and below it. It also checks the argument on its own line.
A vertical argument reserves its comma. A horizontal argument shares its line with the closing parentheses.
When the closure needs braces, the formatter fits its parameters and opening brace at each position.
If the closure moves below the method name, the outer call counts only the text through the opening parenthesis.

The [callback examples](../../crates/rsc-fmt/tests/fixtures/chain-width/callback-positions-default.rs) use the same iterator with three enclosing functions.
The first break moves from `from_fn` to `chain` and then to `normalize_package_requirements` as the function name gets longer.
Each opening parenthesis uses the space that remains after the previous call.

The [nested match examples](../../crates/rsc-fmt/tests/fixtures/closure-chains/nested-match.rs) show how a closure affects the call around it.
In `collect`, the first chain uses 60 columns through the opening brace of the match.
The second needs 61 columns. The formatter moves the argument below `extend` and checks the chain again at its new indentation.
In `render`, the call inside the match can split its arguments.
The [expected output](../../crates/rsc-fmt/tests/fixtures/closure-chains/nested-match-default.rs) also shows when the closure keeps its braces.

The [argument examples](../../crates/rsc-fmt/tests/fixtures/chain-width/argument-headers.rs) put another method around a closure or function.
In `collect` and `layers`, one extra column takes the first argument line from 60 to 61 columns.
The [result](../../crates/rsc-fmt/tests/fixtures/chain-width/argument-headers-default.rs) shows where the outer call breaks.
In `decode`, the inner function name and its opening parenthesis share space with `&` or `&mut `.

For a [slice with two bounds](../../crates/rsc-fmt/tests/fixtures/chain-width/argument-indices.rs), the formatter checks whether the method and slice fit below the receiver.
If the slice needs its own line, the formatter reserves the comma before it decides where to break the index.
The [packet examples](../../crates/rsc-fmt/tests/fixtures/chain-width/argument-indices-default.rs) show the 100-column boundary.
When the final name cannot fit even after a break at the range operator, the formatter still breaks there, because that layout has fewer columns past the limit.

The [range examples](../../crates/rsc-fmt/tests/fixtures/chain-width/range-arguments.rs) pass a range directly to a call.
The formatter checks whether the range fits below the method before it splits the bounds.
A short function can keep the first bound on its line.
The [result](../../crates/rsc-fmt/tests/fixtures/chain-width/range-arguments-default.rs) shows how the closing parenthesis and semicolon affect that choice.

In the [record examples](../../crates/rsc-fmt/tests/fixtures/chain-width/record-calls.rs), a field value can move below its name.
The function path and opening parenthesis must fit together. The arguments use the indentation of the call.
In `convert`, the first record header occupies 60 columns. The second occupies 61.
The [result](../../crates/rsc-fmt/tests/fixtures/chain-width/record-calls-default.rs) shows when the record moves below `Ok`.

The [borrowed condition](../../crates/rsc-fmt/tests/fixtures/chain-width/borrowed-condition-default.rs) fits below the binding.
The formatter counts the borrow when it measures the header. It checks the field separately for line breaks.

The [conditional examples](../../crates/rsc-fmt/tests/fixtures/chain-width/conditional-methods.rs) place an `if` expression after the closure parameters.
In `normalize`, [style 2021](../../crates/rsc-fmt/tests/fixtures/chain-width/conditional-methods-2021.rs) keeps the parameters beside the receiver and expands the condition inside braces.
[Style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/conditional-methods-2024.rs) splits the chain and keeps the condition on the method line.
In `letters`, moving the caller before its dot can keep the whole argument on one line.

The caller counts each `?` after a nested method when it fits the closure header.
A field name or borrow before a receiver does not remove the final comma from the line budget.
A closure that returns a path can stay on the method line when the receiver moves.
Check [both styles](../../crates/rsc-fmt/tests/contracts.rs) with a second pass to catch extra braces.

A method after `(!call(...))` aligns with the receiver when the call spans several lines.
A borrow keeps its own indentation. A repeated `&&` or `||` can save two breaks when the receiver moves below `=`.

In a list with other arguments, a call around a multiline block needs its own line.
A final `async` block can start beside the preceding argument.
Style 2024 can keep a short final `if` expression on one line with the block braces.

A block receiver includes the space before its closing brace.
Both launch styles measure a `const` block before adding the prefix.
When the prefix alone makes the receiver too wide, the formatter keeps the original chain statement.

A binding pattern needs room for the equals sign. A match arm also needs room for the arrow and opening brace.
The formatter keeps a match when a comment separates pattern alternatives.
A long `return` can move into an arm block. The 2024 style adds a semicolon and counts it before splitting the call.

The [conditions](../../crates/rsc-fmt/tests/fixtures/chain-width/conditions.rs) include an awaited call and a name that cannot fit after a keyword.
The formatter measures the last condition line before moving the opening brace.
An empty block needs room for both braces and any semicolon.
The [expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/conditions-default.rs) shows where a loop moves its condition and an `if` statement keeps its original text.

An [argument attribute](../../crates/rsc-fmt/tests/fixtures/chain-width/argument-layout-default.rs) starts a separate line, even when it belongs to the receiver of a method call.
An [inner call](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-arguments-default.rs) can force the outer argument list onto separate lines through a `?` operator.
A [short prefix](../../crates/rsc-fmt/tests/fixtures/chain-width/product-default.rs) can share a line with the first operand of a long product.

The [macro examples](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-arguments.rs) include a repeated array element, a pattern and an interpolation.
When the formatter copies a macro group, the chain and the list both count its original spelling.
A [macro receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-receiver-rows.rs) with readable arguments has one layout for each spelling of its source.
A line break inside its parentheses does not keep the receiver beside the caller. [Expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-receiver-rows-default.rs)
A [chain after `-`, `!` or `*`](../../crates/rsc-fmt/tests/fixtures/chain-width/prefixed-arguments-default.rs) moves below its caller as a borrowed chain does.
The [expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-arguments-default.rs) keeps the macro tokens intact.

The [record examples](../../crates/rsc-fmt/tests/fixtures/chain-width/record-arguments.rs) show where to stop measuring a multiline argument.
The opening brace ends the first line. Each enclosing call still needs its closing parenthesis.
The [expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/record-arguments-default.rs) shows when to move the initializer, the method or the argument.

A long assignment can move below `=` when the path and its opening delimiter cannot fit.
The [assignment examples](../../crates/rsc-fmt/tests/fixtures/assignment-calls/heads-default.rs) cover calls, records and arrays with one record.
A binding can break after `mut` or `ref`. An indivisible name can exceed the line limit.
The formatter preserves a [typed declaration](../../crates/rsc-fmt/tests/fixtures/assignment-calls/bindings-default.rs) when its annotation cannot fit.

For a [final block](../../crates/rsc-fmt/tests/fixtures/chain-width/final-blocks-default.rs), count the earlier arguments, separators and text through the opening brace.
The first `schedule` call uses exactly 60 columns for this part. One more column moves both arguments to separate lines.
For a [block inside nested calls](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-block-limit-default.rs), each inner closing parenthesis counts toward the outer argument width.
The outer closing parenthesis and semicolon count only toward the line limit.
A [wrapped closure](../../crates/rsc-fmt/tests/fixtures/chain-width/nested-callbacks-default.rs) can force the enclosing list to split.
Follow each borrow, cast and try operator to the call. Stop at a sibling argument.
A long method chain inside the callback can force a block, even when the input omits the braces.
The enclosing list then puts each argument on its own line. A direct closure can share the line with earlier arguments.
A comment inside its only expression keeps the braces. An empty closure can stay on one line.

For a final closure, `ClosureList::first` gives the printed width through the opening brace when the block must stay.
`ClosureList::required` includes the space that the parameter list needs during layout.
The enclosing chain uses the printed width. The argument list checks the required width at its opening column.
A [closure with a single tail](../../crates/rsc-fmt/tests/fixtures/typed-closure/tails.rs) can lose its braces around a tuple, comparison or match.
A match shares only its header with the parameter list. A comment in the match can keep the enclosing block.
The [match examples](../../crates/rsc-fmt/tests/fixtures/closure-chains/subjects-default.rs) show how the binding and the call limit the space for that header.
The [closure examples](../../crates/rsc-fmt/tests/fixtures/closure-chains/tails-default.rs) cover ranges, nested blocks and comparisons that fit below a binding.
An explicit return type or a statement semicolon keeps the braces.
Rustfmt keeps one extra semicolon after a local item, except after a `use` declaration.
The [statement examples](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/statements.rs) include comments between the item and the semicolon.
A multiline `while` or `for` body gets a closure block in both styles.
Style 2024 also wraps a multiline `loop` when the final callback shares the call line.
The [pinned closure rules](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/closures.rs#L455) distinguish these cases.
A comparison can fit beside the final method after the chain splits.
A [match guard](../../crates/rsc-fmt/tests/fixtures/closure-chains/last-default.rs) also needs room for the arm arrow and the opening brace.
Both source forms must give the same output.
Test a closure with a single call in both forms. Both `|x| f(x)` and `|x| { f(x) }` must reach the same result in one pass.

## Qualification

The pinned rustfmt executable supplies reference output. The formatter uses the shared rsc tree and performs no file I/O.
The upstream examples and licenses reside under the formatter's tests. [Fixture provenance](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md)

1. Run `cargo xtask test -p rsc-fmt --test contracts` to check the macro regressions and replay the fuzz corpus.
2. Run `cargo xtask test -p rsc-fmt --test conformance` to compare the two default styles with all pinned fixture profiles.
3. Build the fuzz target with `cargo xtask fuzz formatter --build`.

The conformance test reports refusals, byte differences, second-pass changes, tree differences and changes to macro input.
Each unexplained difference keeps the task open.

### Capture and replay the pinned suite

The comparison uses the [same manifest](../../crates/rsc-fmt/tests/fixtures/rustfmt/cases.tsv) as the conformance test.
Each row specifies a language edition, a style edition, a source and an approved target.
The original reference comes from `style-2021` or `style-2024` when that style has a separate file.
Otherwise, it comes from `expected`. Keep the original even when the approved target differs.

1. Start in the rsc root with a clean fixture directory and the pinned toolchain.
2. Select a new directory under `~/.local/state/subrosa/qualification/`. Keep the previous capture.
3. Capture the suite and record the Git object IDs of the inputs.

```sh
suite=crates/rsc-fmt/tests/fixtures/rustfmt
run="$HOME/.local/state/subrosa/qualification/fmt-$(git rev-parse --short HEAD)"
mkdir "$run" &&
    git diff --quiet HEAD -- "$suite" &&
    git ls-tree -r "HEAD:$suite" > "$run/objects.txt" &&
    cargo xtask compare-fmt --manifest "$suite/cases.tsv" --capture "$run/saved"
```

Capture runs rustfmt twice on isolated copies. It uses an empty configuration and `skip_children=true`.
Both passes must match the original reference. The command saves the toolchain, host, tool versions, configuration, licenses and fixture files.
An existing destination stops capture. Use the [project procedure](#capture-and-replay-project-files) for a two-column manifest.

4. From a fresh checkout of the same revision, set `run` to the directory from step 3.
5. Replay the capture offline. Compare a correction with its original reference.

```sh
CARGO_NET_OFFLINE=true cargo xtask compare-fmt --manifest "$run/saved/cases.tsv" --replay
diff -u "$run/saved/expected/issue_5730.rs" "$run/saved/source/issue_5730.rs"
```

Replay starts no rustfmt process. It checks the recorded revisions and compares each input with the checkout before formatting.
Expect 792 exact matches, 61 corrections with compiler evidence and six comment corrections.
The example diff shows the empty statement that [fulfills a lint expectation](#removing-an-empty-statement-can-break-a-build).
A changed file reports its first different byte. A missing file or changed manifest fails the comparison.

6. Review every difference before you accept a new pin. Only the owner changes the pin.
7. Keep the earlier capture and its revision for rollback. Replay it with the corresponding checkout.

### Capture and replay project files

The project comparison checks each source in both default styles. Each manifest row keeps its language edition and path.
The comparison uses an empty configuration and `skip_children=true`. It does not discover project settings.

1. Write a UTF-8 manifest. Separate the language edition and path with one tab. Use one row per input.
2. Start in the rsc root. Use a new capture directory. Record the rsc revision next to the capture.

```sh
run="$HOME/.local/state/subrosa/qualification/projects-$(git rev-parse --short HEAD)"
mkdir "$run" &&
    git rev-parse HEAD > "$run/revision.txt" &&
    printf '2021\t%s\n2024\t%s\n' crates/rsc-fmt/tests/fixtures/{callback-width,return-receiver}/source.rs > "$run/input.tsv" &&
    cargo xtask compare-fmt --manifest "$run/input.tsv" --capture "$run/saved" > "$run/capture.log"
```

3. Check the result. Each output row gives the original row number, language, style, outcome and path.
4. Replay the saved comparison from a clean checkout at the recorded revision with the pinned tools and cached dependencies.

```sh
CARGO_NET_OFFLINE=true cargo xtask compare-fmt --manifest "$run/saved/projects.tsv" --replay > "$run/replay.log"
diff -u "$run/capture.log" "$run/replay.log"
```

Expect four corrections in this example. Each correction uses the stable second pass and requires an identical third pass.
The saved files keep the original source and each reference pass separately.
For example, compare `1-2024-first.rs` with `1-2024-second.rs` for the first row in style 2024.
Replay uses the saved paths as labels. It reads only the numbered copies for source and reference bytes.
The `SHA256SUMS` file covers those copies, the manifest, configuration, toolchain and tool identities.
Keep this file with the capture. These checks detect changed bytes. They do not authenticate the author.

A difference reports the first differing byte, starting at zero. A difference fails qualification and leaves the complete capture available for review.
The comparison gives each differing native output to the pinned rustfmt, with the same language edition, style and empty configuration.
A capture also keeps that native output, for example `1-2024-native.rs`. No checksum covers it, because a replay formats the source again.

| Outcome | Meaning |
| --- | --- |
| `exact` | The native output equals the reference. |
| `correction` | The native output equals the approved target of a [recorded reference defect](#stable-output-when-the-reference-changes-twice). |
| `rustfmt accepts` | Rustfmt returns the native output unchanged. Rustfmt has no layout of its own for that code. |
| `rustfmt edits to the reference` | Rustfmt changes the native output back to the reference. |
| `rustfmt edits to a third layout` | Rustfmt changes the native output to other bytes. |

The last line counts `accepted` and `edited` profiles. Only an edited profile shows a layout that the two tools write differently.
A capture and a replay classify each difference in the same way. A replay starts rustfmt only for a difference.
It first requires that `rustfmt --version` equals the version in the capture.
A failed reference command or an incomplete write stops capture. A new run requires a new directory.
Each input file, reference file and manifest can contain up to 8 MiB. A manifest can contain up to 32,768 rows.
The checksum list has a 32 MiB limit. Capture and replay use the same 570-second comparison budget.

### Compare with rustfmt on crates.io packages

The **Formatter comparison** workflow (`.github/workflows/formatter.yml`) runs the project comparison on published packages.
Start it from the Actions tab. Give `all`, `top:N`, or a comma list of `NAME` or `NAME@VERSION`.

1. The plan job freezes each crate at its newest stable version that is not yanked. `all` reads the crates.io index.
2. Each compare job downloads its crates, checks each archive against its index checksum and selects the files that `cargo fmt` formats.
   It reads the targets from `cargo metadata --no-deps` and the module files from `rustfmt --check -v`, with default settings.
3. The report job accounts for each planned crate. It writes `summary.md`, `crates.tsv`, `rows.tsv` and the captures of rows that are not exact.

A declined, unstable or `structure` row fails the report. A `structure` row changes the syntax tree or a macro token.
Rows that rustfmt edits are layout defects. Rows that rustfmt accepts need a documented reason in this guide.
A crate that `cargo metadata` cannot read, or a file that rustfmt cannot format, counts as unavailable with its error.

Run the same comparison on this computer. The report goes to `target/formatter/`.

```sh
python3 -B .github/formatter.py local semver,itoa
```

### Compare two installed rustfmt versions

Use `--review` to save the behavior of an installed toolchain. Only the owner can change the workspace pin.
Use `--capture` and `--replay` for native qualification with the pin.

1. Choose two installed channels. Keep the last complete review and its revision.
2. Capture the same inputs in two new directories. This example keeps each pinned case in its specified style.

```sh
run="$HOME/.local/state/subrosa/qualification/review-$(git rev-parse --short HEAD)"
suite=crates/rsc-fmt/tests/fixtures/rustfmt/cases.tsv
old="$run/previous"
new="$run/candidate"
mkdir "$run" &&
    git rev-parse HEAD > "$run/revision.txt" &&
    cargo xtask compare-fmt --manifest "$suite" --review nightly-2026-11-25 "$old" &&
    cargo xtask compare-fmt --manifest "$suite" --review nightly-2026-12-05 "$new"
```

Each review saves the host, tool identities and printed defaults for all four language and style pairs across 2021 and 2024.
The two formatting passes use an empty configuration and `skip_children=true`.
For [project files](#capture-and-replay-project-files), supply a two-column manifest. Each source then gets both styles.

3. Compare the saved files offline. For projects, use `projects.tsv` in both paths.

```sh
CARGO_NET_OFFLINE=true cargo xtask compare-fmt --manifest "$old/cases.tsv" --against "$new/cases.tsv"
```

The command verifies both checksum lists before it reports changes. It needs neither original project paths nor the two rustfmt installations.
It pairs repeated paths in manifest order within each language and style.
It reports a rename only when one unmatched source on each side has the same digest and editions.
The report includes changes to identities, printed defaults, cases, sources and each pass.

4. Use the printed `diff` commands with `old` and `new` from step 2. Review each change before updating expectations.
5. If a capture or comparison fails, keep the last complete review. Retry the failed capture in a new directory.

A successful comparison can contain differences. It does not establish grammar coverage, accepted option values, interactions or diagnostics.

### Offline Subrosa checks

Subrosa v0.1.0 can run the formatter contracts in this Cargo checkout. Use the installed workspace toolchain for an offline run.

```sh
pinned_sysroot=$(rustc +nightly-2026-12-05 --print sysroot)
sr --offline -j 1 --set "toolchains.nightly-2026-12-05=$pinned_sysroot" --set dist= \
    test --locked -p rsc-fmt 'crate:contracts'
```

Use `crate:attribute_macros` to run the procedural macro compiler test.

### Block arguments at the line limit

Both launch styles can print more than 100 columns for a block argument.
Pinned rustfmt measures a `const` block without the six columns of `const `.
One fallback for `async move` counts `async ` and omits the five columns of `move `.
A vertical argument ends with its comma. The closing parenthesis and any following `?` use the next line.

For example, use a 76-letter identifier in place of `name` in `run(1, const { read(name) });` inside a function.
The argument occupies 101 columns with indentation and its comma.
For a method call with the same argument, rustfmt returns the statement unchanged at 114 columns.
The native formatter moves the argument below the method, which leaves one column past the limit.
Both outputs remain stable. The formatter follows the pinned output for the function call.
The [contract tests](../../crates/rsc-fmt/tests/contracts.rs) cover both layouts.

### Comments on tuple fields

A line comment on a tuple field requires a vertical list.
A single field attribute and a short block comment can share the type's line.
Both supported styles preserve two spaces after the visibility when a comment separates an attribute from a public tuple field.
The [upstream example](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/struct_field_doc_comment.rs) shows this spacing after `pub` and `pub(crate)`.
This rule does not apply to a named field or a public tuple field without a comment.

## Tree comparison

The comparison retains grammatical roles, token spellings, and documentation comments. It ignores ordinary trivia.
It checks a macro's delimiters, punctuation spacing, and literal spellings separately.

| Spelling change outside macros | Qualification rule |
| --- | --- |
| Imports | Expand grouped imports. Compare each binding with its attributes, visibility, absolute path, and alias. Keep empty groups visible. [Pinned import normalization](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/imports.rs#L554) |
| External crates | Compare adjacent plain `extern crate` declarations as a group. Keep every alias and duplicate. An attribute ends the group. [Pinned crate ordering](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/reorder.rs#L39) |
| Rust 2015 paths | A named import or restricted visibility can omit the initial `::`. Keep expression paths and later editions distinct. [Pinned imports](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/imports.rs#L445) · [Visibility](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/utils.rs#L54) |
| Parentheses | Ignore grouping around a single expression when its grammatical structure agrees. [Pinned parentheses layout](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/expr.rs#L1687) |
| Arm patterns | Omit the optional first pipe. Keep each alternative and guard. [Pinned pipe setting](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/matches.rs#L273) |
| Match arms | Compare each arm in order. Compare a single tail expression with or without the enclosing block and arm comma. [Pinned match arm layout](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/matches.rs#L342) |
| Commas | Compare list elements across optional trailing commas. Keep the comma that makes a one-element tuple. [Pinned list implementation](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/lists.rs) |
| Closure parameters | Permit the optional comma after the last parameter before the closing pipe. Preserve tuple arity inside each parameter. [Pinned closure layout](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/closures.rs#L319) |
| Closure bodies | An untyped closure can omit braces around one tail expression. Keep a statement semicolon and any required return-type braces. [Pinned closure logic](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/closures.rs#L60) |
| Tuple fields | Compare each numeric field in order. Style 2021 separates adjacent fields with a space. Style 2024 joins them. [Pinned field layout](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/chains.rs#L319) |
| Empty generic lists | Ignore empty item parameters and empty path arguments with their optional `::`. Keep precise captures. The next rule covers binders. [Item parameters](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/items.rs#L3026) · [Path arguments](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/types.rs#L551) |
| Empty trait binders | Inside a `where` clause, omit `for<>` directly before a trait path. Keep named parameters, predicate binders and comments. [Pinned trait formatter](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/types.rs#L753-L768) |
| Empty `where` clauses | Ignore the keyword only when the clause contains no predicate. [Declarations](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/items.rs#L3400) · [Functions](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/items.rs#L2783) |
| Empty statements | Ignore a statement that consists solely of a semicolon. Permit a final semicolon on a return, break, or continue statement. [Pinned statement visitor](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/visitor.rs#L190) · [Jump terminators](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/utils.rs#L341) |
| External ABI | Compare an implicit C ABI with an explicit `extern "C"`. [Pinned ABI option](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/Configurations.md#force_explicit_abi) |

## Macro compatibility

Removing parentheses from `p!(((x)))` can select a different `macro_rules!` arm.
Changing `a+-b` to `a + -b` can change the punctuation spacing visible to a procedural macro.
The native formatter preserves both token sequences while formatting the caller.
For supported comma-separated macro arguments, the formatter can break the line inside the macro call.
It keeps the original delimiters, literal spellings, and trailing comma. [Nested macro examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap)
A supported argument can hold a comparison, a shift, a cast, a `?`, a `&mut` borrow or a path type in a turbofish. [Examples](../../crates/rsc-fmt/tests/contracts.rs)
Rust rejects a second comparison without parentheses. A call such as `arg!(-c --config <FILE> "...")` therefore holds no expression, and the formatter keeps it as rustfmt does.
A `quote!` interpolation such as `#name` also keeps the call.

A long macro group on one row can hold a struct literal, a closure, an `if` or a method chain.
When each element is an expression and not each element is simple, rustfmt formats the group as the arguments of a function call, or as an array for brackets.
The formatter does the same with a layout of the parsed group at the column of the macro. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expression-groups.rs)
It keeps each token, the joint spacing of punctuation and the comma before each closing delimiter, as rustfmt does inside a macro.
The rule applies at the column of the macro. It includes [conditions, match arms and borrowed arguments](../../crates/rsc-fmt/tests/fixtures/macro-wrap/conditions-default.rs).
An `if` condition with a [rest pattern](../../crates/rsc-fmt/tests/fixtures/macro-wrap/rest-pattern-default.rs) can fit on one row below the binding.
A constructor call counts the rest once in its argument.
A closure in a macro keeps its braces when the chain splits. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/pattern-arguments-default.rs)
A [wide record after a binary operator](../../crates/rsc-fmt/tests/fixtures/macro-wrap/record-alternatives-default.rs) splits a list of several arguments. This includes pattern alternatives in a macro.
When a method follows a multiline record, [style 2021](../../crates/rsc-fmt/tests/fixtures/macro-wrap/record-receiver-2021.rs) can keep the record name beside the macro name.
[Style 2024](../../crates/rsc-fmt/tests/fixtures/macro-wrap/record-receiver-2024.rs) uses the same rule as a function call.
Rustfmt can move a value that fits on the next row. A chain that breaks on either row keeps the indentation of the binding.
It also applies to the sole argument of a call and to the value of a vertical field. Rustfmt lets that macro overflow, as in `fold(vec![`. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/in-place-groups.rs)
A group that fits its row gets the same layout when its arguments pass the call width of 60 columns, as in `assert!(matches!(`.
The formatter counts display columns when it knows the width of each character. The Japanese long vowel mark `ー` takes [two columns](../../crates/rsc-fmt/tests/fixtures/macro-wrap/display-limit-default.rs).
If the width is unknown and the bytes fit, the argument reader keeps its measure.
Style 2021 can keep a [parenthesized argument](../../crates/rsc-fmt/tests/fixtures/macro-wrap/call-width.rs) or a [packed array](../../crates/rsc-fmt/tests/fixtures/macro-wrap/value-width-2021.rs) on that row.
When the macro is the sole argument of another call, the outer call also limits the argument width.
The call width applies on the opening line. A [statement in a closure body](../../crates/rsc-fmt/tests/fixtures/macro-wrap/closure-body-default.rs) gets the full width of its new line.
Even a short group can split at the 18-column field limit of a [record](../../crates/rsc-fmt/tests/fixtures/macro-wrap/value-width-2024.rs).
This includes a record inside a [nested macro](../../crates/rsc-fmt/tests/fixtures/macro-wrap/nested-pattern-default.rs).
If the nested macro contains a guard or `=>`, its caller can move the entire argument to a separate row.
If a method can rejoin its receiver, a bracketed macro argument uses the final column of the call.
In a call with several arguments, an [array with element attributes](../../crates/rsc-fmt/tests/fixtures/macro-wrap/array-attributes-default.rs) puts each argument on its own row.
A [multiline macro argument](../../crates/rsc-fmt/tests/fixtures/macro-wrap/multiline-caller-default.rs) also splits that list before the formatter decides whether to keep its last comma.
An attribute can read this comma.
A [line comment in a macro argument](../../crates/rsc-fmt/tests/fixtures/macro-wrap/commented-argument-default.rs) forces a break even when the formatter cannot measure the full list.
A sole array macro argument with a line comment stays beside its caller.
In `vec![value; count]`, a [multiline count](../../crates/rsc-fmt/tests/fixtures/macro-wrap/repeated-count-default.rs) can start below the semicolon. The count never takes a trailing comma.
Rustfmt reads a tracing argument such as `?kind` as a type, and formats the call. The formatter parses that argument as a borrow of the same width and gives back the `?`.
A call with `%kind` or `?self.kind` keeps its source, as in rustfmt. [Examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/tracing-arguments.rs)
A line comment inside the group keeps its line end. Any other line end in the source keeps the source of the group.
The formatter keeps each token and each pair of joint punctuation. A macro matcher or `Punct::spacing` can read them.
A gap after other punctuation can change, as in rustfmt. Rust documents the spacing that `stringify!` and `TokenStream::to_string` print as unstable.
For example, `assert_eq!(a,"b")` becomes `assert_eq!(a, "b")`, and a long `vec![(a, b, c);n]` puts `n` on its own row.
`vec![1,-2]` keeps `,-`, because a procedural macro reads that comma as joint. [Example](../../crates/rsc-fmt/tests/contracts.rs)
A method chain in a macro argument starts no row inside `?.`, because that try is joint. Pinned rustfmt splits it.
A spaced `? .` can start a row there, as in rustfmt, but never becomes `?.`. [Example](../../crates/rsc-fmt/tests/contracts.rs)
A [trailing line comment](../../crates/rsc-fmt/tests/fixtures/macro-wrap/comment-margin-default.rs) can extend past the margin when the code before it fits.
Style 2021 reserves a column for the comma after the last argument, also when the macro has no comma there.
Both styles let a raw string argument exceed the margin. Byte strings and C strings must fit.
Style 2024 also permits an ordinary string that uses a backslash before each internal line end.
[Style 2021](../../crates/rsc-fmt/tests/fixtures/macro-wrap/literal-width-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/macro-wrap/literal-width-2024.rs)
A method on a macro with an overlong string can make rustfmt return the statement unchanged.
The formatter then keeps the source, unless its layout has fewer columns past the limit. [Example](../../crates/rsc-fmt/tests/fixtures/macro-wrap/continued-receiver.rs)
For a multiline closure argument, the formatter can wrap a condition at the indentation of the caller.
It keeps each token and joint pair, as in other macro arguments.
[Closure example](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/issue-3234.rs)
The formatter can put each `const`, `static` or `type` declaration on its own line. It keeps the spacing within each item.
In a `macro_rules!` definition, the formatter can wrap calls and sequences of calls joined by `&&` or `||`.
A short expression inside two pairs of braces can share the matcher line in [style 2024](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expansion-blocks-2024.rs).
[Style 2021](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expansion-blocks-2021.rs) puts the expression on a separate line.
For a [one-row definition](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expansion-statements.rs), the formatter can lay out a block of statements or items.
It replaces each `$name` in the expansion with a temporary identifier of the same width. It restores the original spelling after layout.
The [result](../../crates/rsc-fmt/tests/fixtures/macro-wrap/expansion-statements-default.rs) keeps each matcher, token and gap between tokens. Only the whitespace inside a gap can change.
Repetitions and name collisions keep their original form. The block layout also needs each row to fit.
For a nested macro with parentheses, the block reader must recognize the arguments as expressions. Inputs such as `bindgen!(in $path)` keep their source.

Both default rustfmt styles change `#[error("missing",)]` to `#[error("missing")]`.
A derive macro can inspect the comma. The native formatter keeps it.
The comparison still counts this change as a byte difference.

For a single multiline method chain in a macro call, style 2021 can keep the receiver beside the opening parenthesis.
Style 2024 gives the chain its own line when the macro name with `!` has at least four characters. [Style 2021](../../crates/rsc-fmt/tests/fixtures/macro-wrap/assertions-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/macro-wrap/assertions-2024.rs)
The same rule applies to [brackets](../../crates/rsc-fmt/tests/fixtures/macro-wrap/bracket-chains-2024.rs). A plain array keeps the receiver beside the opening bracket.
A short chain can use one line. After a multiline receiver, a method aligns with the receiver's closing parenthesis.
[Chain examples](../../crates/rsc-fmt/tests/fixtures/macro-wrap/links.rs)

Pinned rustfmt can split `?.` in a long assertion. A macro named `assert` can forward that input to `stringify!`.
For example, the compiler returns `receiver.next()?.is_complete` before that split and `receiver.next()? .is_complete` after it.
The native formatter keeps the question mark and dot together when the source joins them.
The [compiler test](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs) checks the string length after formatting.

The formatter keeps the spelling inside `stringify!`. Any macro can forward its input there, including one imported as `vec!`.
Both pinned styles can add a trailing comma inside `vec!` when a long argument wraps inside a tuple.
The [compiler example](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs) defines a local `vec!` that requires another literal after every comma.
The compiler rejects both rustfmt outputs with `unexpected end of macro invocation`.
The native formatter keeps the tuple comma and leaves the macro input unchanged.

A comma before an operator such as `-` or `&` stays joint. Any other comma gets the space or line break of a call. [Compiler examples](../../crates/rsc-fmt/tests/fixtures/attribute-input)
The [built-in attributes](../../crates/rsc-fmt/tests/fixtures/attribute-layout/builtin-attributes-default.rs) `track_caller`, `windows_subsystem` and `macro_export` do not read the item as a procedural macro.
A qualified attribute with the same final name can do so. The formatter still protects the input of a macro definition.
An attribute macro can inspect its entire item. A derive macro can inspect all fields of its input type.
For a changed item with a possible procedural macro, the formatter checks the candidate against the tree's original tokens.
It restores observable punctuation spacing. When a rewrite changes a token or delimiter, the statement that holds it keeps its original spelling.
The rest of the item keeps its layout only if the item then has fewer columns past the line limit than its source. Otherwise the item keeps its source.
Formatted code therefore keeps such an item. Code without line breaks gets the layout, and only the changed statement stays on one row. [Example](../../crates/rsc-fmt/tests/contracts.rs)
The formatter works from syntax alone. It cannot resolve an attribute name to a particular macro.
For example, it protects a function marked `#[test]` when formatting a long call would add a comma.
This can leave a difference from rustfmt even when the project uses the built-in test attribute.
An inner attribute on a function can read its signature. An attribute on a statement or expression can read its operands.
The compiler tests cover these locations, conditional attributes, and derives. [Compiler examples](../../crates/rsc-fmt/tests/fixtures/attribute-input)
Rust passes a block documentation comment to a derive as a string. Changing the indentation before `*/` can change that string.
The formatter keeps the documentation text. Ordinary block comments use the selected style's indentation.
A long `derive` list with a final comma can share one indented line or use one line per name.
The formatter counts the full path when it fits a name beside a comment. [Derive examples](../../crates/rsc-fmt/tests/fixtures/attribute-layout/comments.rs)

Style 2024 preserves multiline strings in standalone blocks of commented-out code. [Block comment examples](../../crates/rsc-fmt/tests/fixtures/block-indentation)
The pinned compiler verifies these examples. A related upstream issue covers trailing commas in macro calls. [Related rustfmt issue](https://github.com/rust-lang/rustfmt/issues/1419)

In upstream issue 2973, pinned rustfmt changes the indentation inside a multiline string literal in a macro argument.
Under both styles, `stringify!` returns 30 bytes for the source and 37 bytes for the pinned output.
Both styles use the target that preserves the original literal. Every other output byte matches the pinned fixture. [Upstream fixture](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-2973.rs) · [Accepted target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2973.rs)

## When rustfmt changes program behavior

Correctness takes precedence when the same compiler gives different results after formatting.
Require a reproducer, the pinned reference bytes and an independent expected output for each correction.
A difference in line breaks alone still fails the comparison.
The [fixture record](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#compiler-evidence-for-preserved-targets) identifies each corrected target.
The examples below use `nightly-2026-12-05` with the default 2021 and 2024 styles.

### Formatting must preserve visibility and invalid imports

[Issue 5027](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_5027.rs) contains invalid items.
The pinned compiler rejects the original and both formatted files. The pinned formatter removes `pub` from the associated type in `impl Bar`.
The [native target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_5027.rs) restores just that keyword and the following space.

The [compiler example](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs) puts an attribute on that implementation.
The attribute reads the visibility and consumes the item before type checking.
Both rustfmt styles give the attribute a private type. Both native styles preserve the public type.
This example tests a valid macro input. It makes no claim that the original file builds.

[Issue 6558](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_6558.rs) has three imports that the compiler rejects.
Both pinned styles [delete the first import](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/issue_6558.rs).
The compiler then reports two errors. With `use self;` as the only item, the deletion turns a failed build into a successful one.
The native formatter keeps all three imports. An explicitly named import such as `use self as this;` still compiles.

### A caller can inspect a macro argument before expansion

The formatter cannot infer a macro's definition from its name. A caller can forward the arguments to `stringify!`.
The [compiler test](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs) checks the resulting strings and matches branch tokens directly.

| Input | Original and native | Pinned rustfmt |
| --- | --- | --- |
| [Conditional branch](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/cfg_select/control_brace_style_always_same_line.rs) | `_ => { x }` | `_ => x,` |
| [Import inside a branch](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/cfg_select/issue_7045.rs) | `IntoRawFd, FromRawFd` | `FromRawFd, IntoRawFd` |

A gap that only `stringify!` shows is layout, as in `T :: VALUE`, `(* s).a` or `Test{`. A macro argument gets the spacing of a call.
This also applies across source rows, in a type and in a horizontal list. A line end and the spaces that align a comment stay layout.
The formatter keeps the source of a group with a joint pair that the call spacing would split.

An attribute can also read a definition before expansion.
In [issue 3987](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-3987/format_macro_bodies_true.rs), rustfmt removes the second record's field comma.
In [issue 7056](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-7056.rs), it adds a rule separator.
The [attribute](../../crates/rsc-fmt/tests/fixtures/attribute-input/observe.rs) checks both punctuation marks in one definition.
In [issue 7136](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_7136.rs), seven definitions gain a separator.
An attribute on a caller also reads `Spacing::Joint` for `<` in `Foo<>` where `Foo< >` gave `Spacing::Alone`.

### A comma selects a different macro arm

```rust
macro_rules! select {
    ({ return ($a:expr, $b:expr, $c:expr); }) => { 1 };
    ({ return ($a:expr, $b:expr, $c:expr,); }) => { 2 };
}
pub fn branch() -> u8 {
    select!({
        return (DecoderResult::Malformed(1, 0), unread_handle_trail.unread(), handle.written());
    })
}
```

The local macro matches the tuple from [fixture 1468](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-1468.rs).
It discards the expressions, so the example needs no decoder library.
The source returns `1`. Rustfmt wraps the tuple and adds a comma after `handle.written()`.
The compiler then selects the second arm and returns `2`. A second pass leaves that change in place.
The native formatter preserves `1`. The original decoder can use a different matcher.

### An import changes which function runs

```rust
mod parser {
    pub mod token {}
    pub fn token() -> u8 { 2 }
}
mod fallback {
    pub fn token() -> u8 { 1 }
}
use parser::token::self;
use fallback::*;
pub fn result() -> u8 { token() }
```

The `::self` import brings the module into scope. The function comes from `fallback::*`.
Removing `::self` also imports the function from `parser`. That explicit import takes precedence over the glob import.
The source and native output return `1`. The rustfmt output returns `2`.
A local function with the same name can also cause a duplicate definition error. [rustfmt #7138](https://github.com/rust-lang/rustfmt/issues/7138)

### Other compiler examples

The compiler test checks the selected arm, the imported function and the byte length of a raw string.
Run `cargo xtask test -p rsc-fmt --test attribute_macros`.
The examples cover these specific inputs. Each issue can contain other cases.

| Input | What the native formatter preserves | Report |
| --- | --- | --- |
| An item followed by another macro token | The boundary after the item has no extra comma. | [#4375](https://github.com/rust-lang/rustfmt/issues/4375), [#6496](https://github.com/rust-lang/rustfmt/issues/6496) |
| A comma between comments in a macro | The macro receives exactly one comma. | [#6797](https://github.com/rust-lang/rustfmt/issues/6797) |
| `for<> T` in a macro | The matcher still sees `for<>`. | [#5316](https://github.com/rust-lang/rustfmt/issues/5316) |
| A raw string with a backslash before a newline | The string retains its spaces. | [#7302](https://github.com/rust-lang/rustfmt/issues/7302) |

The tokens `1 . 0` can also select a different macro arm from the literal `1.0`.
The formatter closes gaps around named field and method dots. It keeps numeric tokens separate and preserves literal text.

A project can define its own `cfg_select!`. The [compiler example](../../crates/rsc-fmt/tests/fixtures/attribute-input/source.rs) forwards each branch to `stringify!`.
One rule reads the tokens after `fn`. Another reads the whole block.
In [issue 7088](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/cfg_select/issue_7088_unstable.rs), both pinned styles change the strings that this macro returns.

| Macro input | Original and native | Pinned rustfmt |
| --- | --- | --- |
| Tokens after `fn` | `"foo(){} {}"` | `"foo() {} {}"` |
| Whole block | `"{{} {}}"` | `"{ {} {} }"` |

The [native result](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/cfg_select/issue_7088_unstable.rs) puts separate statements on separate lines at existing spaces.
The invocation's outer braces enclose the input. The branch braces form part of it.
The example shows what the local macro reads. The built-in macro rejects these calls in item position.

A macro can match the `where` keyword even when the clause has no predicates.
In the [style 2024 example](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/where-clause/empty-where-ret-ty-style-edition-2024.rs), rustfmt removes the keyword from the first `i1!` call.
The call can then select a different macro arm.
Rustfmt also removes the keyword from a declaration inside `macro_rules! m1`.
An attribute that inspects the definition counts seven `where` keywords instead of eight.
The [corrected target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/where-clause/empty-where-ret-ty-style-edition-2024.rs) restores only those two keywords.

### An imported derive can have a familiar name

A crate can import its own `Eq` and `Debug` derives.
In the [adjacent derives example](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/configs/merge_derives/true.rs), a custom `Eq` records whether a later derive attribute names `Debug`.
It sees `Debug` on all six enums.
Both rustfmt styles merge adjacent attributes. The derive then sees `Debug` on only two enums.
The [native output](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/configs/merge_derives/true.rs) keeps the attributes separate.

In [issue 2479](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-2479.rs), a custom `Debug` records the enum body as text.
Both rustfmt styles add a comma after `TOGGLE`.
The [native output](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2479.rs) keeps the original ending.
These observations depend on the imported derives.

### Assignment spacing and lint policy

The formatter follows the parsed operation. Both styles format `x =- y` as `x = -y` and keep `x -= y` unchanged.
The [assignment test](../../crates/rsc-fmt/tests/contracts.rs) checks both language editions and both styles.
The linter can report `clippy::suspicious_assignment_formatting`. The warning cannot determine which operation the author intended.
Lint levels control diagnostics. Formatting options control layout. A caller must not infer a compound assignment from spacing.

### Joining an `else if` can break a Clippy expectation

This case blocks shared edits. Both the native formatter and pinned rustfmt join the two keywords in both styles.
Clippy accepts the original file under Rust 2021 and 2024.

```rust
#![deny(unfulfilled_lint_expectations)]
#[expect(clippy::suspicious_else_formatting, reason = "check existing layout")]
pub fn choose(a: bool, b: bool, left: fn(), right: fn()) {
    if a {
        left();
    } else
    if b {
        right();
    }
}
```

1. Run the pinned Clippy driver on the example as a library.
2. Replace the newline and indentation between `else` and `if` with one space. Run the driver again.
3. Restore the original example. Add `#[rustfmt::skip]` above the function. Format the file and repeat the check.

Step 2 removes the finding that fulfilled the expectation. Clippy reports `unfulfilled_lint_expectations` at bytes 49 through 82.
The skipped function retains its bytes and fulfills the expectation.
The shared policy must account for the expectation before offering the edit. A warning alone cannot authorize it.
The example also fails with `#[expect(clippy::suspicious)]` or `#[expect(clippy::all)]` in place of the direct expectation.
Check the rule's groups and aliases when identifying the expectation. An expectation for `unused_variables` can still hold after this edit.

### Removing an empty statement can break a build

The [original macro](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_5730.rs) expands to one empty statement.
Both rustfmt styles [remove the semicolon](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/issue_5730.rs).
The caller below expects the compiler to detect that statement.
The source and the native output compile. Rust rejects the rustfmt output because the lint expectation no longer holds.
The [compiler test](../../crates/rsc-fmt/tests/attribute_macros.rs) also verifies that the rustfmt output compiles without the expectation.

```rust
#![deny(unfulfilled_lint_expectations)]
macro_rules! statement {
    () => {;};
}

#[expect(redundant_semicolons, reason = "the rule emits an empty statement")]
fn main() {
    statement!();
}
```

### Empty imports can fulfill a lint expectation

The [source for issue 2256](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-2256.rs) imports `Cow` and includes four empty imports.
Both styles of `nightly-2026-12-05` remove the empty imports. A crate that uses `Cow` can then fail to compile.
The [native target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2256.rs) restores those four lines.
One empty import suffices to show the failure.

```rust
#![deny(unfulfilled_lint_expectations)]
#![expect(unused_imports)]
use std::{};

fn main() {}
```

The compiler accepts the source. After rustfmt removes the import, the compiler reports an unfulfilled lint expectation.

### An attribute can read the visibility of a constant block

The last [constant block](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/const-block-items.rs) starts with `pub`.
The [pinned visitor](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/visitor.rs#L546) rebuilds the item from `const` and its body.
Both styles of `nightly-2026-12-05` omit the visibility. The unmodified example still compiles.

The compiler example adds a procedural attribute before `#[expect(unused)]` on the last block.
It reports whether the input contains the identifier `pub` outside any group.
The original and both native styles give `true`. Both rustfmt styles give `false`.
The [native target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/const-block-items.rs) restores only `pub ` before the last `const`.

### A child module can export a macro to later siblings

The [four declarations](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/configs/reorder_modules/true.rs) have no outer attributes.
The files for `lorem` and `dolor` start with `#![macro_use]`.
Each defines `macro_rules! picked`. The first definition expands `picked!()` to `1`. The second expands it to `2`.
The files for `ipsum` and `sit` each declare `pub const VALUE: i32 = picked!();`.

In source order, the two constants have values `[1, 2]`.
Both default styles of `nightly-2026-12-05` [sort the declarations](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/configs/reorder_modules/true.rs).
The result is `[2, 1]` even when rustfmt reads all four child files.
The native formatter keeps the declaration order.

The [44 declarations](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/reorder_modules/enabled_style_edition_2024.rs) reproduce the change in style 2024.
Use `x86` and `u8` for the definitions. Read the constants in `v0s` and `x86_128`.
The source declares `ZY_XW` twice. Its file starts with `#![cfg(target_arch = "wasm32")]`, so both declarations are inactive on the test host.
All other child files are empty. The [sorted parent](../../crates/rsc-fmt/tests/fixtures/rustfmt/expected/reorder_modules/enabled_style_edition_2024.rs) reverses both values with identical child files.

### A derive can read the commas in a function pointer type

The [binding in issue 2164](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue-2164.rs) derives `Debug`, `Copy` and `Clone`.
The compiler example supplies a local `Debug` derive. It counts commas in the input, including those inside groups.
The original has 79 commas. Both default styles of `nightly-2026-12-05` add 35 commas when they wrap type arguments.
This example depends on the local derive. It makes no claim about the standard `Debug` derive.

The [native target](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue-2164.rs) keeps all 79 commas.
The derive also records identifiers, literals, group delimiters and punctuation spacing.
Both styles preserve that sequence. A space between `>` and `,` takes one column, so three types need another line.

### A method attribute can observe the delimiter of a macro call

The [method in issue 5735](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/issue_5735.rs) calls `vec!` with braces.
Both default styles of `nightly-2026-12-05` replace them with brackets.
The compiler example supplies a local `vec!` that accepts the declaration inside the call.
A procedural attribute on the method reads the delimiter of the group after `vec!`.
The attribute generates a Boolean constant that records whether the group uses braces.

The constant is `true` for the original and both native styles. Both rustfmt styles produce `false`.
The [expected method](../../crates/rsc-fmt/tests/fixtures/rustfmt/preserved/issue_5735.rs) keeps the braces and the space before the opening brace.
It follows the reference elsewhere, including the removal of the empty arguments in `Vec<>`.
When the method has the attribute, the formatter also keeps `<>` because the attribute can read those tokens.

### A macro attribute can observe a new rule separator

Both styles add a semicolon after the last arm in [this definition](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/macro_not_expr.rs).
An attribute on the definition can read the final token inside the braces.
Our compiler example generates a Boolean constant that records whether the last token is a semicolon.
It reports `false` for the source and the native output. It reports `true` for both rustfmt outputs.
The difference requires an observer such as this attribute. The macro invocation alone produces the same expansion.

## Comment preservation

The formatter keeps comments and the code they describe together.
A comment after the last match arm can contain another arm that the author disabled.
It stays on its own line. A comment already beside that arm stays beside it.
A separate group of comments keeps one blank line before it.

The [three source files](../../crates/rsc-fmt/tests/fixtures/rustfmt/README.md#comment-preservation) cover both launch styles.
In issues 3532 and 4037, the pinned formatter moves standalone comments onto the last match arm.
In issue 6985 it removes comments between `macro_rules` and `!`.
The native formatter keeps the line comment and the block comment between those tokens.

The comparison reports these six profiles separately from exact matches and compiler corrections.
Each target fixes only the documented change. Recheck the original reference at each Rust update.
Keep the regression when the reference agrees with the native result.

### A diagnostic marker refers to the previous line

The [Bevy derive tests](../../crates/rsc-fmt/tests/fixtures/bevy-derive/README.md) use `//~^` to check the preceding line.
Both styles move the marker onto the field. The harness then expects the error one line too early.
The original files pass the diagnostic checks. An inline `//~` marker still belongs on the field.
The comparison checks the complete Rust 2024 input and both reference passes before accepting the original as the exact target.

## Other differences in comment handling

Both default styles of `nightly-2026-12-05` can discard a comment between a module name and its opening brace.
For example, pinned rustfmt removes `/* before */` from `mod child /* before */ { fn item() {} }`.
It also removes a line comment in the same position. The native formatter preserves the comment.
The comparison counts these cases as byte differences.

Both styles can also remove two spaces at the end of a `///` line above a skipped method.
Those spaces belong to the documentation token. They can mark a Markdown line break.
The native formatter aligns the comment and preserves its text. This difference still counts against byte equality.
The [regression test](../../crates/rsc-fmt/tests/contracts.rs) uses `/// First  \n` followed by `/// Second` and `#[rustfmt::skip]`.

After an item with an attribute row, rustfmt keeps the column of the earlier comment group.
In the [comment groups](../../crates/rsc-fmt/tests/fixtures/statement-layout/comment-groups-default.rs), it aligns `D` with `Aaaaaaaa` and leaves `Ccccccccccccccc` between them unaligned.
The native formatter starts a new group after the attribute row, so `D` aligns with its neighbor.

Both styles can change a comment twice when they sort a group of imports.

```rust
use source::{C,B,A, // after
// test
};
```

The first pass aligns `// test` with `// after` at seven spaces. The second pass moves it to four spaces.
The third pass keeps that indentation. The native formatter keeps the first comment with `A` and aligns the standalone comment with the names.
This gives the second output in one pass. The first-pass comparison still counts a difference.

The same pin reports `left behind trailing whitespace` for the following input under both styles.
The space after the block comment matters. The command makes that space explicit.

```sh
printf 'fn f(){unsafe // before\n{ /* after */ \n}\n}\n' |
    rustfmt +nightly-2026-12-05 --edition 2021 --style-edition 2024 --emit stdout
```

Change the style edition to `2021` to reproduce the other failure.
Both commands exit with status 1. Removing that space or the first comment lets rustfmt finish.
The native formatter keeps both comments and removes the trailing space.
Pinned rustfmt accepts those bytes without further changes. This example has no effect on the pinned pass count.

## When rustfmt produces invalid Rust

The launch styles use the pinned rustfmt bytes when the output is valid, preserves meaning and stays stable.
The exceptions below apply to specific failures. A different line break in valid, stable Rust still counts as a defect.

### Empty type arguments before a comparison or shift

In [rustfmt #4621](https://github.com/rust-lang/rustfmt/issues/4621), the comparison follows a cast.
Both default styles turn `x as i32<> < 0` into `x as i32 < 0`.
The compiler reads `<` as the start of type arguments and rejects the result.
The same problem affects `<<`.
The native formatter keeps the empty arguments before these two operators.
It can remove them before `<=` or inside a parenthesized cast.

### Extra comma after a match arm comment

With `nightly-2026-12-05`, both default styles can insert an extra comma between a match arm and its comment.
For example, the input and the native output contain `0 => x /* default */,`.
Pinned rustfmt writes the following two lines.

```text
0 => x,
/* default */,
```

The compiler expects the next pattern after the first comma. It rejects the second comma.
Rustfmt also rejects its own output on the next pass. The native formatter keeps the comment and one comma.

| Comment position | Native result | Upstream report |
| --- | --- | --- |
| One or two block comments beside the expression | Keep the comma after the comments. | [rustfmt #6373](https://github.com/rust-lang/rustfmt/issues/6373) |
| A separate block comment with the comma beside it or below it | Keep the comment and comma on separate lines. | [rustfmt #6759](https://github.com/rust-lang/rustfmt/issues/6759) |
| A separate line comment before the comma | Keep the comma below the comment. | [rustfmt #5784](https://github.com/rust-lang/rustfmt/issues/5784) |
| A trailing line comment on the last arm | Move the comma before the comment. | [Related last-arm failure #7133](https://github.com/rust-lang/rustfmt/issues/7133) |

The [six examples](../../crates/rsc-fmt/tests/fixtures/arm-comment-comma/source.rs) and the [accepted output](../../crates/rsc-fmt/tests/fixtures/arm-comment-comma/default.rs) compile.
The test checks the exact bytes in both styles and verifies that a second pass changes nothing.

1. Run `cargo xtask test -p rsc-fmt --test contracts match_arm_comment_keeps_one_separator`.
2. Recheck both rustfmt passes when the toolchain pin changes. Keep each exception only while its failure remains.

### Closing brace inside an import comment

Both styles of `nightly-2026-12-05` produce invalid Rust for this import.

```rust
use library::{a /*a*/, // note
};
```

Rustfmt puts `};` after `// note`. The next pass reports an unclosed delimiter.
The [native test](../../crates/rsc-fmt/tests/contracts.rs) keeps both comments and puts the closing brace on its own line.
The comparison records the byte difference. This case has no exception.

Both styles also drop the comment from `use library::item /* inline */;` at the end of a file.
The native formatter keeps the comment after the semicolon.

## Settings

`Options` holds the rustfmt settings that the formatter supports. `Options::new` gives the rustfmt defaults for one style edition.

| rustfmt setting | `Options` field | Values |
| --- | --- | --- |
| `style_edition` | `style_edition` | `2021` and `2024` |
| `max_width` | `width` | 10 through 250 columns. The default is 100. |
| `use_small_heuristics` | `width` | `"Default"`, `"Max"` and `"Off"` |
| `newline_style` | `newline_style` | `"Auto"`, `"Unix"` and `"Windows"`. The caller resolves `"Native"` for its platform. |

```rust
use rsc_fmt::{Heuristics, Options, StyleEdition, Width};

let width = Width::new(120, Heuristics::Default).expect("supported width");
let options = Options { width, ..Options::new(StyleEdition::E2024) };
```

`Width::new` returns `None` outside 10 through 250 columns. The layout stores a measured width in one byte. The limit keeps each sum of a width and its punctuation inside that byte.

The layout derives each row width from `Width` once per file, as rustfmt does in [`WidthHeuristics`](https://github.com/rust-lang/rust/blob/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt/src/config/options.rs#L329).
`"Default"` gives a call, an array and a chain 60 columns, an attribute 70, a record 18, a variant 35 and a one-line `if` or `let`-`else` 50.
Above 100 columns, each width grows with `max_width / 100`, rounded to a tenth. At 120 columns a call gets 72 columns.
`"Max"` gives each row the whole line. `"Off"` keeps only the line limit.

Rustfmt can also set one row width alone, such as `fn_call_width`. Its heuristics always give a call, an array and a chain one value, so the formatter keeps one value for the three.
A project that sets one row width alone needs the reference formatter. The formatter keeps `tab_spaces = 4` and spaces for indentation.

## Line ends

The first line end of a file selects the style of the file. Each line end between two tokens of the result has that style.
This is the behavior that rustfmt documents for its default `newline_style = "Auto"`: it detects the style for each file and converts mixed line ends to the first style that it finds.
A line end inside a string or a comment keeps its bytes, as each token does. The formatter never changes the spelling of a token.
For example, the tests of `indoc` 2.0.8 hold strings with `\r\n` in files with `\n` line ends. Those strings stay as they are.
A file without a line end gets `\n`.
`NewlineStyle::Unix` and `NewlineStyle::Windows` select `\n` or `\r\n` between tokens instead. A token still keeps its bytes.

Pinned rustfmt does not follow its documentation. It reads the style from text in which the compiler already replaced each `\r\n`, so it never finds the `\r\n` style.
It writes `\n` at each line end of a file that it edits, also inside a string. It leaves a formatted file with `\r\n` line ends unchanged, because it compares its result with the source after the same replacement.
It also leaves a formatted file with mixed line ends unchanged.

| Source | Native formatter | Pinned rustfmt |
| --- | --- | --- |
| Formatted, each line end `\r\n` | Unchanged | Unchanged |
| Needs an edit, first line end `\r\n` | `\r\n` between tokens | `\n` at each line end |
| Needs an edit, first line end `\n`, later `\r\n` | `\n` between tokens | `\n` at each line end |
| Formatted, mixed line ends between tokens | The first style between tokens | Unchanged |
| Formatted, another style only inside a token | Unchanged | Unchanged |

A project with `\r\n` files therefore keeps its line ends when the native formatter edits a file. Pinned rustfmt accepts each native result without an edit.
The package comparison found the formatted case in 136 files of seven packages, such as `crossterm` 0.29.0.

## Unformatted input

Most project files are already formatted. An editor or an agent can also send code without line breaks.
The comparison mode `flat` measures such input. It joins the lines between the tokens of each project reference, and a line comment keeps its line end.
Pinned rustfmt formats the joined file twice. Its second result is the target.

The formatter does not decline a file because of one item. A statement or an item without a layout keeps its source, and the other code gets its layout.
The formatter returns an error only for a syntax error, for a range outside each item, or after eight such items.
For example, a one-row `macro_rules!` definition with a comment after it keeps its row. Rustfmt formats the rules of that definition.
A brace macro call and an item with `#[rustfmt::skip]` keep a row past the line limit, as rustfmt does. [Example](../../crates/rsc-fmt/tests/contracts.rs)

Some layout rules read the line breaks and spaces of their input. One pass on joined code can then write a layout that a second pass changes.
`rsc_fmt::format` therefore formats a changed output again, up to three more times, until it stops changing. One request gives a stable result.
An unchanged file needs no extra pass, because its result borrows the source. A changed file needs at least one extra pass.
Before this rule, a second pass changed 732 of 18,534 joined project profiles. After it, a second pass changes none.

Style 2021 aligns the rows of a trailing comment group at the column of the first comment. The formatter counts that column in display cells, as rustfmt does.
A wide character such as `日` takes two cells. Before this rule, a character of more than one byte made the formatter decline the file.

## When rustfmt leaves a statement unformatted

Rustfmt returns a whole statement unchanged when it finds no layout inside the line limit. [Rustfmt issue 3863](https://github.com/rust-lang/rustfmt/issues/3863) is open.
The statement can then hold unformatted text of any width. The native formatter detects these statements.
It writes its own layout when that layout has fewer columns past the line limit than the source has. Otherwise it keeps the source, as rustfmt does.
The count for the source starts at the indentation that the formatter gives the statement.
An equal count keeps the source. A preference alone does not change the launch style.
This includes a method with a multiline macro in an argument. The method cannot shorten a line inside the macro.
If that line exceeds the limit, the rule applies to the whole statement, including other calls in the closure.
[Style 2021](../../crates/rsc-fmt/tests/fixtures/macro-wrap/retained-caller-2021.rs) · [Style 2024](../../crates/rsc-fmt/tests/fixtures/macro-wrap/retained-caller-2024.rs)

Two kinds of statement have one more rule. When the layout and the source both stay inside the line limit, the layout replaces the source.
The first kind is a match with a comment between a pattern or a guard and the arrow. Rustfmt returns the whole match unchanged, also when each arm is unformatted.
The native layout keeps the comment before the arrow and formats each arm. [Generated arms](../../crates/rsc-fmt/tests/fixtures/control-layout/commented-arrows.rs) · [Expected output](../../crates/rsc-fmt/tests/fixtures/control-layout/commented-arrows-default.rs)
The second kind is a method after a macro whose literal reaches the line limit. The method takes its own line, as pinned rustfmt writes it. [Expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/macro-receiver-ties-default.rs)
Pinned rustfmt accepts each of these layouts without an edit.
The rule does not apply to the other statements. Rustfmt accepts every layout of a statement that it returns unchanged, also a layout with a misplaced row.
Its acceptance is therefore no proof, and each kind needs a review of its layouts before it gets the rule.

In the [method examples](../../crates/rsc-fmt/tests/fixtures/method-literal/source.rs), rustfmt keeps one line of 234 columns in both styles.
The [native result](../../crates/rsc-fmt/tests/fixtures/method-literal/2024.rs) breaks the record and the callback in both styles. In that statement only a string of 113 columns stays past the limit.

Both styles of rustfmt keep the [138-column row](../../crates/rsc-fmt/tests/fixtures/macro-wrap/raw-retained.rs) of a raw string in a method argument.
The [native layout](../../crates/rsc-fmt/tests/fixtures/macro-wrap/raw-retained-default.rs) gives the string its own row of 121 columns. The short call stays on one row.
The pinned compiler produces the same output from both files in Rust 2021 and Rust 2024.
A [name that cannot fit](../../crates/rsc-fmt/tests/fixtures/chain-width/await-limit-default.rs) falls from 110 columns to 102.
A [jump with a macro receiver](../../crates/rsc-fmt/tests/fixtures/chain-width/retained-macro-receiver.rs) falls from 143 columns to 110 in [style 2021](../../crates/rsc-fmt/tests/fixtures/chain-width/retained-macro-receiver-2021.rs) and to 105 in [style 2024](../../crates/rsc-fmt/tests/fixtures/chain-width/retained-macro-receiver-2024.rs).
A second pass returns the same bytes.

A comment before the semicolon also makes rustfmt return a binding, an expression statement or a constant with a value unchanged, at any width.
The native formatter keeps such a statement inside the line limit. Past the limit it applies the same count. [Examples](../../crates/rsc-fmt/tests/fixtures/statement-layout/semicolon-comments.rs) · [Expected output](../../crates/rsc-fmt/tests/fixtures/statement-layout/semicolon-comments-default.rs)
Rustfmt formats a macro statement and the other items with such a comment. It deletes the comment of a type alias, a module declaration and a tuple struct.
The native formatter formats these too and keeps each comment.

A block can start a method chain, as in `async { ... }.fuse()`. One long line inside that block makes rustfmt return the statement unchanged.
With `nightly-2026-12-05`, both default styles keep a line of 123 columns in the first statement of the [example](../../crates/rsc-fmt/tests/fixtures/chain-width/wide-block-receiver.rs).
The cause is a string of 129 columns in another statement of the same block.
The second statement is the control. It has no method after the block, and rustfmt wraps the same line.
The native formatter formats both statements in the same way. Only the string stays past the limit. [Expected output](../../crates/rsc-fmt/tests/fixtures/chain-width/wide-block-receiver-default.rs)

These results differ from the pinned rustfmt bytes on purpose. Pinned rustfmt accepts each result without an edit, so a project can run both tools during a migration.
A project that changes from rustfmt sees a diff in such a statement once.
The [project comparison](#capture-and-replay-project-files) reports such a profile as `rustfmt accepts`. It is not a native defect.

One rule always keeps the source. It covers an item or an implementation whose type cannot fit.
The pinned rustfmt suite has such an item in `crash-on-enum-generics/issue_6571.rs`. Its target is the unchanged source.
When no layout fits, the formatter does not yet search for the layout with the fewest columns past the limit.
For example, `let value = (NAME);` stays on one line at 109 columns. A break after `=` needs 101 columns.

## Stable output when the reference changes twice

A format request must preserve Rust meaning and reach its final layout in one pass.
The request itself formats a changed output again until it stops changing. See [unformatted input](#unformatted-input).
Use the reference bytes when they satisfy both conditions. Record each verified exception at the reference pin.

Rustfmt changes one return expression twice in the PNM decoder in `image` 0.25.10 under style 2024.
Its first pass adds a semicolon. Its second pass wraps the call. Its third pass keeps the same bytes.
The stable second output is the approved target. The native layout includes the terminating punctuation when it measures the call.
The compiler accepts the reduced source and both reference outputs. [Reduced regression](../../crates/rsc-fmt/tests/fixtures/return-width) · [Original decoder](https://github.com/image-rs/image/blob/76e57184f22772dad1138e96954e57945406b15e/src/codecs/pnm/decoder.rs)

Both styles also change a nested `return Err(String::from(...).into())` twice.
The first pass inserts the semicolon. Its width moves the break inside `String::from` on the second pass.
The third pass keeps that layout. The native formatter reserves the semicolon before it measures the receiver.
The source and both reference outputs produce the same error string. [Receiver example](../../crates/rsc-fmt/tests/fixtures/return-receiver)

Both styles also change a callback inside 13 nested `if` blocks twice.
On the first pass, rustfmt splits the receiver before `.icon_size` and `.on_click`.
On the second pass, it joins those methods and moves `cx.listener(` to the next line.
The third pass keeps that layout. The approved output aligns the inner method chain with its receiver to stay within 100 columns.
[Source](../../crates/rsc-fmt/tests/fixtures/callback-width/source.rs) · [First pass](../../crates/rsc-fmt/tests/fixtures/callback-width/first.rs) · [Stable output](../../crates/rsc-fmt/tests/fixtures/callback-width/stable.rs)

Both styles move three [async calls](../../crates/rsc-fmt/tests/fixtures/async-assignment) below the equals sign on pass two.
Their method names have 55, 56 and 57 characters.
The [first pass](../../crates/rsc-fmt/tests/fixtures/async-assignment/55-first.rs) splits the arguments of `map`.
The [stable layout](../../crates/rsc-fmt/tests/fixtures/async-assignment/55-stable.rs) keeps the callback header beside `map`.
Passes three and four keep that layout.
The formatter reaches it in one pass from the source or either reference layout.

The comparison checks the exact source and both reference outputs for each approved input.
A change to the source alone cancels the approval.
For example, an extra blank line can produce the same two reference outputs.
The comparison still reports a new reference conflict.

Both styles can change a comment after the final match arm twice.
For example, format this input with the default settings.

```rust
fn f() {
    match a {
        1 => {}
        0 => {},
        // note
    }
}
```

The first pass removes the comma after `0 => {}`. The comment stays on a separate line.
The second pass writes `0 => {} // note`. The third pass keeps that layout.
The native formatter removes the optional comma in one pass and keeps the comment on its own line.
A separate comment can contain a disabled arm. Moving the comment can make it appear to describe the preceding arm.
The formatter keeps a blank line before a separate comment. It also keeps a trailing comment beside the brace.
The [comment placement test](../../crates/rsc-fmt/tests/contracts.rs) checks both forms. These cases remain separate from exact rustfmt matches.

A caller can define `vec!` with separate rules for lists with and without a trailing comma.
Rustfmt adds a comma to the upstream array example. This selects a different rule.
The native formatter keeps the list on one line when it fits and a line break would change observable spacing. [Array example](../../crates/rsc-fmt/tests/fixtures/rustfmt/source/configs/indent_style/block_array.rs)

Run `cargo xtask compare-fmt --manifest FILE` to compare project files under both styles.
Each manifest line contains the Rust language edition, a tab, and a file path.
The command runs the pinned rustfmt on isolated file copies.
It checks the approved decoder change and the exact receiver, callback and async examples.
Each approved result must stay stable on the third reference pass.
Any other second-pass difference fails qualification.
