//! Hand-derived diagnostics for one source. Both the candidate and the pinned driver must meet them.

use std::ops::Range;

pub(super) const SOURCE: &str = include_str!("stock/spelling.rs");

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Finding {
    pub range: Range<usize>,
    pub rule: &'static str,
    pub message: String,
    pub edits: Vec<(Range<usize>, &'static str, String)>,
}

pub(super) fn expected(native: bool) -> Vec<Finding> {
    let mut findings = numbers();
    findings.push(raw("r##\"hash fallback\"##", HASHES, &[1..3, 18..20]));
    let short = ("clippy::pub_with_shorthand", "usage of `pub` without `in`");
    let long = ("clippy::pub_without_shorthand", "usage of `pub` with `in`");
    let needless = "clippy::needless_pub_self";
    let commented = if native { None } else { Some("pub(super)") };
    for (text, (rule, message), edit) in [
        ("pub(self)", (needless, "unnecessary `pub(self)`"), Some("")),
        ("pub(self)", short, Some("pub(in self)")),
        ("pub(in self)", (needless, "unnecessary `pub(in self)`"), Some("")),
        ("pub(in self)", long, Some("pub(self)")),
        ("pub(super)", short, Some("pub(in super)")),
        ("pub(in super)", long, Some("pub(super)")),
        ("pub(crate)", short, Some("pub(in crate)")),
        ("pub(in crate)", long, Some("pub(crate)")),
        ("pub ( /* reason */ in super )", long, commented),
    ] {
        let start = SOURCE
            .find(&format!("{text} mod "))
            .expect("fixture contains the module");
        let range = start..start + text.len();
        findings.push(Finding {
            rule,
            message: message.to_owned(),
            edits: edit
                .into_iter()
                .map(|e| (range.clone(), "MachineApplicable", e.to_owned()))
                .collect(),
            range,
        });
    }
    layout(&mut findings);
    strings(&mut findings, native);
    operators(&mut findings, native);
    findings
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
        findings.push(Finding {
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
        rule: general,
        range: start..end + ".clone()".len(),
        message: "precedence might not be obvious".into(),
        edits: vec![
            (start..start, "MachineApplicable", "(".into()),
            (end..end, "MachineApplicable", ")".into()),
        ],
    });
}
