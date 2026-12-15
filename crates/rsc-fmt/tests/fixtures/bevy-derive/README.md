# Diagnostic lines in Bevy derive tests

The [original tests](https://github.com/bevyengine/bevy/tree/b56fc29d3016e641754765244b5ba3f9cc504671/crates/bevy_derive/compile_fail/tests) come from Bevy 0.19.1. See the [MIT license](LICENSE-MIT).
Each original also supplies the independent target for Rust 2024 and both style editions.
The reference files use [rustfmt at the selected revision](https://github.com/rust-lang/rust/tree/61893d56367670287cae0462cb6618d050a27b2f/src/tools/rustfmt).
Both passes produce the same reference bytes.

| Upstream test | Source and target | Reference |
| --- | --- | --- |
| `deref_derive/invalid_attribute_fail.rs` | [Invalid attribute](deref-invalid.rs) | [Moved marker](deref-invalid-rustfmt.rs) |
| `deref_derive/multiple_attributes_fail.rs` | [Multiple attributes](deref-multiple.rs) | [Moved marker](deref-multiple-rustfmt.rs) |
| `deref_mut_derive/invalid_attribute_fail.rs` | [Invalid mutable attribute](deref-mut-invalid.rs) | [Moved marker](deref-mut-invalid-rustfmt.rs) |
| `deref_mut_derive/multiple_attributes_fail.rs` | [Multiple mutable attributes](deref-mut-multiple.rs) | [Moved marker](deref-mut-multiple-rustfmt.rs) |

The Bevy harness expects a diagnostic on the line above `//~^`.
Rustfmt adds a comma after the last tuple field and moves the marker up one line.
The compiler still reports the intended error on the attribute. The harness now expects that error on the preceding field.
Native output keeps the original declaration and standalone marker.

1. Use the Bevy revision above and the Rust pin in [rust-toolchain.toml](../../../../../rust-toolchain.toml).
2. Copy each set into its original Bevy paths.
3. In Bevy, run the following command for each set.

```sh
cargo test --locked -p bevy_derive_compile_fail --test derive -- \
  invalid_attribute_fail multiple_attributes_fail invalid_item_fail missing_attribute_fail
```

The four original tests and four controls pass. The reference fails the four affected tests.
Adding only the comma passes. Moving only the marker fails.
An [inline control](deref-invalid-trailing.rs) uses `//~` on the field. The harness accepts it.
The comparison test in [snapshot.rs](../../../examples/compare/snapshot.rs) also checks that changed source bytes invalidate the correction.
