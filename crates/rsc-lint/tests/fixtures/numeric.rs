//! Literal cases for the numeric spelling comparisons.

pub(super) const EXPECTED: [(&str, &str, &str); 11] = [
    ("01", "clippy::zero_prefixed_literal", "1,0o1"),
    ("01u8", "clippy::unseparated_literal_suffix", "01_u8"),
    ("01u8", "clippy::zero_prefixed_literal", "1u8"),
    ("0xAb_cd_1", "clippy::mixed_case_hex_literals", ""),
    ("0xAb_cd_1", "clippy::unusual_byte_groupings", "0x000A_bcd1"),
    ("255_8", "clippy::mistyped_literal_suffixes", "255_u8"),
    ("256_8", "clippy::inconsistent_digit_grouping", "2_568"),
    ("1.0e0_32", "clippy::mistyped_literal_suffixes", "1.0e0_f32"),
    ("1.123456e-3_f64", "clippy::separated_literal_suffix", "1.123456e-3f64"),
    ("1.123456e-3_f64", "clippy::unreadable_literal", "1.123_456e-3_f64"),
    ("65535", "clippy::decimal_literal_representation", "0xFFFF"),
];
