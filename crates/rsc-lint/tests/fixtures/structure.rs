//! The driver and the source pass use the same inputs. Only two comment deletions differ.

use super::spelling::{Finding, SOURCE};

pub(super) fn expected(native: bool) -> Vec<Finding> {
    let mut findings = Vec::new();
    let mut check = |context: &str, text: &str, rule, message: &str, help: Option<&str>, edit: Option<(&str, &str)>| {
        let start = SOURCE.find(context).expect("case") + context.find(text).expect("primary range");
        let edits = edit
            .into_iter()
            .map(|(part, replacement)| {
                let pos = start + text.find(part).expect("replacement range");
                (pos..pos + part.len(), "MachineApplicable", replacement.to_owned())
            })
            .collect();
        let advice = match rule {
            "clippy::possible_missing_else"
            | "clippy::suspicious_else_formatting"
            | "clippy::suspicious_assignment_formatting"
            | "clippy::suspicious_unary_op_formatting"
            | "clippy::possible_missing_comma" => Some(super::spelling::layout_advice(text, "if b")),
            _ => help
                .or_else(|| {
                    edit.map(|_| match rule {
                        "clippy::pub_with_shorthand" => "add it",
                        "clippy::pub_without_shorthand" | "clippy::needless_pub_self" => "remove it",
                        "clippy::double_parens" => "remove them",
                        "clippy::needless_else" => "you can remove it",
                        _ => {
                            assert_eq!(rule, "clippy::let_with_type_underscore");
                            "remove the explicit type `_` declaration"
                        }
                    })
                })
                .map(|s| ("help", s.to_owned())),
        };
        findings.push(Finding {
            rule,
            message: message.to_owned(),
            range: start..start + text.len(),
            advice,
            related: None,
            edits,
        });
    };
    let module = SOURCE
        .split_once("\n\npub fn expressions")
        .expect("module")
        .0
        .split_once('\n')
        .expect("attribute")
        .1;
    check(
        module,
        module,
        "clippy::inline_modules",
        "inline module found",
        Some(concat!(
            "move the contents of the module to `crates/rsc-lint/tests/fixtures/stock/items.rs` or ",
            "`crates/rsc-lint/tests/fixtures/stock/items/mod.rs`, and replace this with `pub mod items;`"
        )),
        None,
    );
    let export = "pub use std::fmt::{Debug, Display};";
    check(
        export,
        export,
        "clippy::pub_use",
        "using `pub use`",
        Some("move the exported item to a public module instead"),
        None,
    );
    let short = "clippy::pub_with_shorthand";
    let add = "usage of `pub` without `in`";
    let redundant = "clippy::needless_pub_self";
    for (context, vis, rule, message, replacement) in [
        ("pub(crate) use", "pub(crate)", short, add, "pub(in crate)"),
        (
            "pub(self) fn visible",
            "pub(self)",
            redundant,
            "unnecessary `pub(self)`",
            "",
        ),
        ("pub(self) fn visible", "pub(self)", short, add, "pub(in self)"),
        (
            "pub(in self) fn verbose",
            "pub(in self)",
            redundant,
            "unnecessary `pub(in self)`",
            "",
        ),
        (
            "pub(in self) fn verbose",
            "pub(in self)",
            "clippy::pub_without_shorthand",
            "usage of `pub` with `in`",
            "pub(self)",
        ),
    ] {
        check(context, vis, rule, message, None, Some((vis, replacement)));
    }
    let mixed = "clippy::partial_pub_fields";
    let fields = "mixed usage of pub and non-pub fields";
    check(
        "pub(super) key",
        "pub(super)",
        mixed,
        fields,
        Some("consider using public field here"),
        None,
    );
    check(
        "pub(super) key",
        "pub(super)",
        "clippy::field_scoped_visibility_modifiers",
        "scoped visibility modifier on a field",
        Some("consider making the field private and adding a scoped visibility method for it"),
        None,
    );
    check(
        "pub u16",
        "pub",
        mixed,
        fields,
        Some("consider using private field here"),
        None,
    );
    check(
        "pub(super) fn free",
        "pub(super)",
        short,
        add,
        None,
        Some(("pub(super)", "pub(in super)")),
    );
    for name in ["'v", "'x"] {
        check(
            name,
            name,
            "clippy::single_char_lifetime_names",
            "single-character lifetime names are likely uninformative",
            Some("use a more informative name"),
            None,
        );
    }
    check(
        " if b { n = 6; }",
        " ",
        "clippy::possible_missing_else",
        "this looks like an `else if` but the `else` is missing",
        None,
        None,
    );
    let placeholder = "clippy::let_with_type_underscore";
    let hint = "variable declared with type underscore";
    let first = "let mut n: _ = p;";
    check(first, first, placeholder, hint, None, Some((": _", "")));
    for assignment in ["u = n = 1", "v = (n = 2)", "v = u = n = 4", "u = n = 4"] {
        check(
            assignment,
            assignment,
            "clippy::multi_assignments",
            "assignments don't nest intuitively",
            None,
            None,
        );
    }
    check(
        " =-p",
        " =-",
        "clippy::suspicious_assignment_formatting",
        "this looks like you are trying to use `.. -= ..`, but you really are doing `.. = (- ..)`",
        None,
        None,
    );
    check(
        " +- ",
        " +- ",
        "clippy::suspicious_unary_op_formatting",
        "by not having a space between `+` and `-` it looks like `+-` is a single operator",
        None,
        None,
    );
    let last = "if n == 10 { n = 9; }";
    check(
        last,
        last,
        "clippy::else_if_without_else",
        "`if` expression with an `else if`, but without a final `else`",
        Some("add an `else` block here"),
        None,
    );
    let gap = " else\n    ";
    check(
        gap,
        gap,
        "clippy::suspicious_else_formatting",
        "this is an `else if` but the formatting might hide it",
        None,
        None,
    );
    check(
        "else { }",
        "else { }",
        "clippy::needless_else",
        "this `else` branch is empty",
        None,
        Some(("else { }", "")),
    );
    check(
        "\n        -q,",
        "",
        "clippy::possible_missing_comma",
        "possibly missing a comma here",
        None,
        None,
    );
    for (paren, kept) in [("((p, q))", "(p, q)"), ("(p + q)", "p + q"), ("(/* retain */ q)", "q")] {
        check(
            paren,
            paren,
            "clippy::double_parens",
            "unnecessary parentheses",
            None,
            (!native || !paren.contains("/*")).then_some((paren, kept)),
        );
    }
    let note = "let note: /* keep */ _ = p;";
    check(
        note,
        note,
        placeholder,
        hint,
        None,
        (!native).then_some((": /* keep */ _", "")),
    );
    findings
}

// The caller's item comes first in the expansion, even though the definition precedes it in the file.
pub(super) fn expanded() -> Vec<Finding> {
    let span = |s: &str| {
        let start = SOURCE.find(s).expect("macro fixture");
        start..start + s.len()
    };
    let colon = span(": _ = core::hint").start;
    let mut hits = vec![Finding {
        range: span("let result: _ = core::hint::black_box((x + y));"),
        rule: "clippy::let_with_type_underscore",
        message: "variable declared with type underscore".into(),
        advice: Some(("help", "remove the explicit type `_` declaration".into())),
        related: None,
        edits: vec![(colon..colon + 3, "MachineApplicable", String::new())],
    }];
    for (text, replacement, mode) in [
        ("(x + y)", "x + y", "MachineApplicable"),
        ("(q - p)", "q - p", "MaybeIncorrect"),
    ] {
        hits.push(Finding {
            range: span(text),
            rule: "clippy::double_parens",
            message: "unnecessary parentheses".into(),
            advice: Some(("help", "remove them".into())),
            related: None,
            edits: vec![(span(text), mode, replacement.into())],
        });
    }
    hits
}
