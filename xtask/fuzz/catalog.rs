//! A driver change must never produce an incomplete group or an invalid default.
#![no_main]

#[path = "../src/catalog/help.rs"]
mod help;

libfuzzer_sys::fuzz_target!(|input: &str| {
    if input.len() <= 1_048_576
        && let Ok(rows) = help::read(input)
    {
        for (name, row) in rows {
            assert!(name.starts_with("clippy::") && !name.contains('-'));
            assert!(matches!(row.level, "Allow" | "Warn" | "Deny"));
            assert!(!row.description.is_empty() && !row.groups.is_empty());
        }
    }
});
