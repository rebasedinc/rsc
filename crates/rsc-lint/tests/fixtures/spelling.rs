//! Hand-derived diagnostics for one source. Both the candidate and the pinned driver must meet them.

use std::{ops::Range, path::PathBuf};

pub(super) const SOURCE: &str = include_str!("stock/spelling.rs");

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Finding {
    pub range: Range<usize>,
    pub rule: &'static str,
    pub message: String,
    pub advice: Option<(&'static str, String)>,
    pub related: Option<(Range<usize>, String)>,
    pub edits: Vec<(Range<usize>, &'static str, String)>,
}

pub(super) fn expected(native: bool) -> Vec<Finding> {
    let mut findings = super::structure::expected(native);
    findings.extend(numbers());
    findings.push(raw("r##\"hash fallback\"##", HASHES, &[1..3, 18..20]));
    let scopes = "pub mod scopes";
    let start = anchor(scopes);
    let end = anchor("\n}\n\npub fn operators") + 2;
    findings.push(module(start..end, scopes, &["scopes"]));
    let short = ("clippy::pub_with_shorthand", "usage of `pub` without `in`");
    let long = ("clippy::pub_without_shorthand", "usage of `pub` with `in`");
    let needless = "clippy::needless_pub_self";
    let commented = if native { None } else { Some("pub(super)") };
    type Warning = ((&'static str, &'static str), Option<&'static str>);
    let cases: &[(&str, &str, &[Warning])] = &[
        (
            "pub(self)",
            "first",
            &[
                ((needless, "unnecessary `pub(self)`"), Some("")),
                (short, Some("pub(in self)")),
            ],
        ),
        (
            "pub(in self)",
            "second",
            &[
                ((needless, "unnecessary `pub(in self)`"), Some("")),
                (long, Some("pub(self)")),
            ],
        ),
        ("pub(super)", "third", &[(short, Some("pub(in super)"))]),
        ("pub(in super)", "fourth", &[(long, Some("pub(super)"))]),
        ("pub(crate)", "fifth", &[(short, Some("pub(in crate)"))]),
        ("pub(in crate)", "sixth", &[(long, Some("pub(crate)"))]),
        ("pub(in crate::scopes)", "nested", &[]),
        ("pub ( /* reason */ in super )", "spaced", &[(long, commented)]),
    ];
    for &(text, name, warnings) in cases {
        let declaration = format!("{text} mod {name}");
        let line = format!("{declaration} {{}}");
        let start = anchor(&line);
        findings.push(module(start..start + line.len(), &declaration, &["scopes", name]));
        for &((rule, message), edit) in warnings {
            let range = start..start + text.len();
            findings.push(Finding {
                advice: edit.map(|_| ("help", if rule == short.0 { "add it" } else { "remove it" }.to_owned())),
                related: None,
                rule,
                message: message.to_owned(),
                edits: edit
                    .into_iter()
                    .map(|e| (range.clone(), "MachineApplicable", e.to_owned()))
                    .collect(),
                range,
            });
        }
    }
    layout(&mut findings);
    strings(&mut findings, native);
    operators(&mut findings, native);
    patterns(&mut findings, native);
    imports(&mut findings, native);
    if !native {
        // Only the compiler expands the macro during a file walk. The item tests supply its two origins separately.
        findings.extend(super::structure::expanded());
    }
    findings
}

pub(super) const IMPORT_NOTE: &str =
    "this will slightly change semantics; any non-module items at the same path will also be imported";

fn imports(out: &mut Vec<Finding>, native: bool) {
    let locate = |context: &str, text: &str| {
        let start = anchor(context) + context.find(text).expect("import range");
        start..start + text.len()
    };
    let redundant = |context: &str, text: &str, delete: bool| {
        let range = locate(context, text);
        let (advice, edits) = if delete {
            (
                Some(("help", "remove it entirely".into())),
                vec![(range.clone(), "MachineApplicable", String::new())],
            )
        } else if text == "std" {
            (Some(("help", "remove this import".into())), Vec::new())
        } else {
            (None, Vec::new())
        };
        Finding {
            rule: "clippy::single_component_path_imports",
            range,
            advice,
            edits,
            related: None,
            message: "this import is redundant".into(),
        }
    };
    out.push(redundant("pub(crate) use core;", "pub(crate) use core;", true));
    let alias = "use std::cell::UnsafeCell as Cell;";
    out.push(Finding {
        rule: "clippy::unsafe_removed_from_name",
        range: locate(alias, alias),
        message: "removed `unsafe` from the name of `UnsafeCell` in use as `Cell`".into(),
        advice: None,
        related: None,
        edits: Vec::new(),
    });
    for (item, part, replacement) in [
        ("use std::fmt::{self};", "::{self}", ""),
        ("use std::io::{self as pipes};", "io::{self as pipes}", "io as pipes"),
        ("use std::mem::{/* retain */ self};", "::{/* retain */ self}", ""),
    ] {
        let suggest = !native || !part.contains("/*");
        out.push(Finding {
            rule: "clippy::unnecessary_self_imports",
            range: locate(item, item),
            message: "import ending with `::{self}`".into(),
            advice: suggest.then(|| ("help", "consider omitting `::{self}`".into())),
            related: None,
            edits: if suggest {
                vec![(locate(item, part), "MaybeIncorrect", replacement.into())]
            } else {
                Vec::new()
            },
        });
    }
    out.push(redundant("use {core, std};", "std", false));
    out.push(redundant("mod exported { use core;", "use core;", !native));
    out.push(redundant(
        "use /* keep this */ std;",
        "use /* keep this */ std;",
        !native,
    ));
}

// Clippy retains the input directory spelling and joins each new component on the host.
pub(super) fn module(range: Range<usize>, declaration: &str, components: &[&str]) -> Finding {
    let mut path = PathBuf::from("crates/rsc-lint/tests/fixtures/stock");
    path.extend(components);
    let text = format!(
        "move the contents of the module to `{}` or `{}`, and replace this with `{declaration};`",
        path.with_extension("rs").display(),
        path.join("mod.rs").display(),
    );
    Finding {
        rule: "clippy::inline_modules",
        range,
        message: "inline module found".into(),
        advice: Some(("help", text)),
        related: None,
        edits: Vec::new(),
    }
}

fn numbers() -> Vec<Finding> {
    let zero = ("clippy::zero_prefixed_literal", "this is a decimal constant");
    let uneven = (
        "clippy::inconsistent_digit_grouping",
        "digits grouped inconsistently by underscores",
    );
    let large = ("clippy::large_digit_groups", "digit groups should be smaller");
    let mistyped = ("clippy::mistyped_literal_suffixes", "mistyped literal suffix");
    let joined = (
        "clippy::unseparated_literal_suffix",
        "integer type suffix should be separated by an underscore",
    );
    let split = (
        "clippy::separated_literal_suffix",
        "float type suffix should not be separated by an underscore",
    );
    let mixed = (
        "clippy::mixed_case_hex_literals",
        "inconsistent casing in hexadecimal literal",
    );
    let bytes = (
        "clippy::unusual_byte_groupings",
        "digits of hex, binary or octal literal not in groups of equal size",
    );
    let long = ("clippy::unreadable_literal", "long literal lacking separators");
    let hex = (
        "clippy::decimal_literal_representation",
        "integer literal has a better hexadecimal representation",
    );
    [
        ("01", zero, &["1", "0o1"][..]),
        ("01u8", joined, &["01_u8"]),
        ("01u8", zero, &["1u8"]),
        ("0xAb_cd_1", mixed, &[]),
        ("0xAb_cd_1", bytes, &["0x000A_bcd1"]),
        ("255_8", mistyped, &["255_u8"]),
        ("256_8", uneven, &["2_568"]),
        ("1.0e0_32", mistyped, &["1.0e0_f32"]),
        ("1.123456e-3_f64", split, &["1.123456e-3f64"]),
        ("1.123456e-3_f64", long, &["1.123_456e-3_f64"]),
        ("65535", hex, &["0xFFFF"]),
        ("1_23456", large, &["123_456"]),
        ("1.12345_6", large, &["1.123_456"]),
        ("1_234.12345_6", large, &["1_234.123_456"]),
        ("1_23456.12345_6", large, &["123_456.123_456"]),
        ("1_2345_67", uneven, &["1_234_567"]),
        ("1_000_", uneven, &["1_000"]),
        ("1_000__", uneven, &["1_000"]),
        ("1_8", mistyped, &["1_i8"]),
        ("1_16", mistyped, &["1_i16"]),
        ("1_32", mistyped, &["1_i32"]),
        ("1_64", mistyped, &["1_i64"]),
        ("0x0000_8", mistyped, &["0x0000_i8"]),
        ("0x0000_16", mistyped, &["0x0000_i16"]),
        ("0x0000_32", mistyped, &["0x0000_i32"]),
        ("0x0000_64", mistyped, &["0x0000_i64"]),
        ("0xFFFF_FFFE_7072_6F63u64", joined, &["0xFFFF_FFFE_7072_6F63_u64"]),
        ("9_87654u32", joined, &["9_87654_u32"]),
        ("2_34567u32", large, &["234_567_u32"]),
    ]
    .into_iter()
    .map(|(literal, (rule, message), replacements)| {
        let needle = format!("{literal},");
        let mut matches = SOURCE
            .match_indices(&needle)
            .filter(|&(i, _)| SOURCE.get(..i).is_some_and(|s| s.ends_with([' ', '('])));
        let start = matches.next().expect("fixture contains the exact literal").0;
        assert!(matches.next().is_none(), "ambiguous literal {literal}");
        let applicability = if rule == joined.0 || rule == split.0 {
            "MachineApplicable"
        } else {
            "MaybeIncorrect"
        };
        let range = start..start + literal.len();
        Finding {
            advice: None,
            related: None,
            rule,
            message: message.to_owned(),
            edits: replacements
                .iter()
                .map(|&s| (range.clone(), applicability, s.to_owned()))
                .collect(),
            range,
        }
    })
    .collect()
}

fn anchor(context: &str) -> usize {
    let mut sites = SOURCE.match_indices(context);
    let start = sites.next().expect("fixture contains this expression").0;
    assert!(sites.next().is_none(), "ambiguous source anchor {context}");
    start
}

// Keep the driver's wording literal. The source pass constructs advice from the actual operators.
pub(super) fn layout_advice(text: &str, after: &str) -> (&'static str, String) {
    let (level, advice) = match text {
        " =-" => ("note", "to remove this lint, use either `-=` or `= -`"),
        " =*" => ("note", "to remove this lint, use either `*=` or `= *`"),
        " =!" => ("note", "to remove this lint, use either `!=` or `= !`"),
        " +- " => ("help", "put a space between `+` and `-` and remove the space after `-`"),
        " -- " => ("help", "put a space between `-` and `-` and remove the space after `-`"),
        " " if after.starts_with("if") => (
            "note",
            "to remove this lint, add the missing `else` or add a new line before the second `if`",
        ),
        " " => (
            "note",
            "to remove this lint, add the missing `else` or add a new line before the next block",
        ),
        " else\n    " if after.starts_with("if") => (
            "note",
            "to remove this lint, remove the `else` or remove the new line between `else` and `if`",
        ),
        " else\n    " => (
            "note",
            "to remove this lint, remove the `else` or remove the new line between `else` and `{..}`",
        ),
        _ => {
            assert!(text.is_empty());
            (
                "note",
                "to remove this lint, add a comma or write the expr in a single line",
            )
        }
    };
    (level, advice.to_owned())
}

fn layout(findings: &mut Vec<Finding>) {
    let assign = "clippy::suspicious_assignment_formatting";
    let unary = "clippy::suspicious_unary_op_formatting";
    let missing = "clippy::possible_missing_else";
    let branch = "clippy::suspicious_else_formatting";
    let comma = "clippy::possible_missing_comma";
    let gap = "possibly missing a comma here";
    for (before, text, after, rule, message) in [
        (
            "x",
            " =-",
            "x",
            assign,
            "this looks like you are trying to use `.. -= ..`, but you really are doing `.. = (- ..)`",
        ),
        (
            "x",
            " =*",
            "p",
            assign,
            "this looks like you are trying to use `.. *= ..`, but you really are doing `.. = (* ..)`",
        ),
        (
            "x",
            " =!",
            "x",
            assign,
            "this looks like you are trying to use `.. != ..`, but you really are doing `.. = (! ..)`",
        ),
        (
            "a",
            " +- ",
            "b",
            unary,
            "by not having a space between `+` and `-` it looks like `+-` is a single operator",
        ),
        (
            "a",
            " -- ",
            "b",
            unary,
            "by not having a space between `-` and `-` it looks like `--` is a single operator",
        ),
        (
            "visit(1) }",
            " ",
            "if b",
            missing,
            "this looks like an `else if` but the `else` is missing",
        ),
        (
            "visit(3) }",
            " ",
            "{ visit",
            missing,
            "this looks like an `else {..}` but the `else` is missing",
        ),
        (
            "visit(5) }",
            " else\n    ",
            "if b",
            branch,
            "this is an `else if` but the formatting might hide it",
        ),
        (
            "visit(7) }",
            " else\n    ",
            "{ visit",
            branch,
            "this is an `else {..}` but the formatting might hide it",
        ),
        ("x", "", "\n        -y,", comma, gap),
        ("y", "", "\n        *x,", comma, gap),
        ("x > y", "", "\n          &&", comma, gap),
        ("x.is_positive()", "", "\n        &&", comma, gap),
    ] {
        let start = anchor(&format!("{before}{text}{after}")) + before.len();
        if before == "visit(5) }" {
            let branch = "if b { visit(6) }";
            let at = anchor(branch);
            findings.push(Finding {
                rule: "clippy::else_if_without_else",
                range: at..at + branch.len(),
                message: "`if` expression with an `else if`, but without a final `else`".into(),
                advice: Some(("help", "add an `else` block here".into())),
                related: None,
                edits: Vec::new(),
            });
        }
        findings.push(Finding {
            advice: Some(layout_advice(text, after)),
            related: None,
            range: start..start + text.len(),
            rule,
            message: message.to_owned(),
            edits: vec![],
        });
    }
}

const HASHES: (&str, &str) = (
    "clippy::needless_raw_string_hashes",
    "unnecessary hashes around raw string literal",
);

fn raw(text: &str, (rule, message): (&'static str, &str), parts: &[Range<usize>]) -> Finding {
    let start = anchor(text);
    Finding {
        advice: None,
        related: None,
        range: start..start + text.len(),
        rule,
        message: message.to_owned(),
        edits: parts
            .iter()
            .map(|p| (start + p.start..start + p.end, "MachineApplicable", String::new()))
            .collect(),
    }
}

fn strings(findings: &mut Vec<Finding>, native: bool) {
    let plain = ("clippy::needless_raw_strings", "unnecessary raw string literal");
    let mut add = |text, rule, parts: &[Range<usize>]| findings.push(raw(text, rule, parts));
    add("r\"plain\"", plain, std::slice::from_ref(&(0..1)));
    add("br#\"bytes\"#", plain, &[1..3, 10..11]);
    add("cr##\"hé\"##", plain, &[1..4, 9..11]);
    add("r#\"\\d+\"#", HASHES, &[1..2, 7..8]);
    add("br###\"a\"b\"###", HASHES, &[3..5, 10..12]);
    // The pin closes these strings at an inner quote. See rust-clippy issues 11737 and 17914.
    if !native {
        add("r##\"r#\"\"#\"##", HASHES, &[2..3, 10..11]);
        add("r###\"r##\"ok\"#\"##\"###", HASHES, &[3..4, 17..18]);
    }
    let edits = if native { [4..5, 18..19] } else { [3..5, 18..20] };
    add("r####\"r##\"ok\"#\"##\"####", HASHES, &edits);
}

fn operators(findings: &mut Vec<Finding>, native: bool) {
    let general = "clippy::precedence";
    let bits = "clippy::precedence_bits";
    let comment = if native {
        "(a - b) /* keep */ | c"
    } else {
        "(a - b) | c"
    };
    for (expr, rule, edit) in [
        ("a+b << c", general, "(a+b) << c"),
        ("a | b >> c", bits, "a | (b >> c)"),
        ("a << b ^ c >> d", bits, "(a << b) ^ (c >> d)"),
        ("a + b & c << d", general, "(a + b) & (c << d)"),
        ("a >> b % c", general, "a >> (b % c)"),
        ("a * b << c / d", general, "(a * b) << (c / d)"),
        ("a - b /* keep */ | c", general, comment),
    ] {
        let start = anchor(expr);
        let range = start..start + expr.len();
        findings.push(Finding {
            advice: None,
            related: None,
            rule,
            message: "operator precedence might not be obvious".into(),
            edits: vec![(range.clone(), "MachineApplicable", edit.to_owned())],
            range,
        });
    }
    let receiver = "move |s: &str| -> String { tail.clone() + s }";
    let start = anchor(receiver);
    let end = start + receiver.len();
    findings.push(Finding {
        advice: None,
        related: None,
        rule: general,
        range: start..end + ".clone()".len(),
        message: "precedence might not be obvious".into(),
        edits: vec![
            (start..start, "MachineApplicable", "(".into()),
            (end..end, "MachineApplicable", ")".into()),
        ],
    });
}

fn patterns(findings: &mut Vec<Finding>, native: bool) {
    let shadow = "clippy::builtin_type_shadow";
    let field = "clippy::unneeded_field_pattern";
    let all = (
        field,
        "all the struct fields are matched to a wildcard pattern, consider using `..`",
    );
    let one = (
        field,
        "you matched a field with a wildcard pattern, consider using `..` instead",
    );
    let keep_x = Some("try with `Record { x, .. }`");
    let keep_z = Some("try with `Record { z, .. }`");
    let rest = (
        "clippy::redundant_at_rest_pattern",
        "using a rest pattern to bind an entire slice to a local",
    );
    let caution = native.then_some("a direct binding can move a mutable reference");
    let wild = "clippy::unneeded_wildcard_pattern";
    let single = (
        wild,
        "this pattern is unneeded as the `..` pattern can match that element",
    );
    let several = (
        wild,
        "these patterns are unneeded as the `..` pattern can match those elements",
    );
    let binding = "clippy::redundant_pattern";
    let parameter = (binding, "removing `@ _` from a parameter requires a borrow check");
    let p = (binding, "the `p @ _` pattern can be written as just `p`");
    let v = (binding, "the `v @ _` pattern can be written as just `v`");
    let raw = if native { "r#type" } else { "type" };
    let keyword = format!("the `{raw} @ _` pattern can be written as just `{raw}`");
    let mut report =
        |context: &str, text: &str, (rule, message): (&'static str, &str), edit: Option<&str>, help: Option<&str>| {
            let start = anchor(context) + context.find(text).expect("fixture anchor contains the pattern");
            let range = start..start + text.len();
            findings.push(Finding {
                rule,
                message: message.to_owned(),
                advice: help.map(|s| ("help", s.to_owned())),
                related: None,
                edits: edit
                    .into_iter()
                    .map(|s| (range.clone(), "MachineApplicable", s.to_owned()))
                    .collect(),
                range,
            });
        };
    for (context, text, name) in [
        ("shadow<u32>", "u32", "u32"),
        ("r#bool", "r#bool", "bool"),
        ("f16, f128", "f16", "f16"),
        ("f16, f128", "f128", "f128"),
    ] {
        let message = format!("this generic shadows the built-in type `{name}`");
        report(context, text, (shadow, &message), None, None);
    }
    report(
        "declarations<'a",
        "'a",
        (
            "clippy::single_char_lifetime_names",
            "single-character lifetime names are likely uninformative",
        ),
        None,
        Some("use a more informative name"),
    );
    report("r#type @ _", "r#type @ _", (binding, &keyword), Some(raw), None);
    report(
        "ref value @ _",
        "ref value @ _",
        (binding, "the `value @ _` pattern can be written as just `value`"),
        Some("ref value"),
        None,
    );
    report(
        "[r#match @ ..]",
        "[r#match @ ..]",
        rest,
        (!native).then_some("r#match"),
        caution,
    );
    report("[all @ ..]", "[all @ ..]", rest, (!native).then_some("all"), caution);
    report(
        "a /* explanation */ @ _",
        "a /* explanation */ @ _",
        (binding, "the `a @ _` pattern can be written as just `a`"),
        (!native).then_some("a"),
        None,
    );
    let record = "Record { x: _, y: _, z: _ }";
    report(record, record, all, None, Some("try with `Record { .. }` instead"));
    let part = "Record { x, y: _, .. }";
    report(part, "y: _", one, None, keep_x);
    report(part, "y: _, ", single, Some(""), None);
    report("Record { y: _, z: _, x }", "y: _", one, None, None);
    report("Record { y: _, z: _, x }", "z: _", one, None, keep_x);
    report("Row(_, _, .., _, _)", "_, _, ", several, Some(""), None);
    report("Row(_, _, .., _, _)", ", _, _", several, Some(""), None);
    report("(a, _, .., _, b)", "_, ", single, Some(""), None);
    report(".., _, b)", ", _", single, Some(""), None);
    for function in ["replace(mut p @ _", "keep(mut p @ _"] {
        report(
            function,
            "mut p @ _",
            if native { parameter } else { p },
            (!native).then_some("mut p"),
            None,
        );
    }
    report(
        "_, /* saved */ ",
        "_, /* saved */ ",
        single,
        (!native).then_some(""),
        None,
    );
    report(".., _, x)", ", _", single, Some(""), None);
    report(
        "mut left @ _",
        "mut left @ _",
        (binding, "the `left @ _` pattern can be written as just `left`"),
        Some("mut left"),
        None,
    );
    let commented = "[all_days /* reason */ @ ..]";
    report(commented, commented, rest, (!native).then_some("all_days"), caution);
    report("Record { y: _, z, .. }", "y: _", one, None, keep_z);
    report(
        "|v @ _: i32|",
        "v @ _",
        if native { parameter } else { v },
        (!native).then_some("v"),
        None,
    );
    report("Record { z, x: _, .. }", "x: _", one, None, keep_z);
    report("let (_, ..) = pair", "_, ", single, Some(""), None);
    report("v @ 0 | v @ _", "v @ _", v, Some("v"), None);
    report(
        "[borrowed @ ..]",
        "[borrowed @ ..]",
        rest,
        (!native).then_some("borrowed"),
        caution,
    );
}
