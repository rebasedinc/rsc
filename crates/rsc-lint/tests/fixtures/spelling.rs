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
