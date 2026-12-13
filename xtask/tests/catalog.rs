//! The catalog must reconcile both tables before writing any rule.

#[path = "../src/catalog/help.rs"]
mod help;

const HELP: &str = include_str!("../../fuzz/corpus/lint_catalog/groups");

/// An overlapping group must keep both memberships and the full meaning of a hyphenated name.
#[test]
fn overlapping_groups() -> Result<(), String> {
    let rows = help::read(HELP)?;
    let rule = &rows["clippy::one_rule"];
    assert_eq!((rule.level, rule.description), ("Warn", "a rule with spaces"));
    assert_eq!(
        rule.groups.iter().map(String::as_str).collect::<Vec<_>>(),
        ["clippy::default", "clippy::two_members"]
    );
    assert_eq!(rows["clippy::two"].level, "Allow");
    Ok(())
}

/// A stale driver group or a duplicated name must stop regeneration before it loses a rule.
#[test]
fn inconsistent_tables() {
    for (text, error) in [
        (
            HELP.replace(", clippy::two", ", clippy::lost"),
            "unknown clippy::two_members member clippy::lost",
        ),
        (
            HELP.replace(", clippy::two", ", clippy::one-rule"),
            "duplicate clippy::two_members member clippy::one_rule",
        ),
        (
            HELP.replace("clippy::two  allow", "clippy::one-rule  allow"),
            "duplicate Clippy rule clippy::one-rule",
        ),
        (HELP.replace("  warn  ", "  other  "), "unknown Clippy level \"other\""),
    ] {
        assert_eq!(help::read(&text).err().as_deref(), Some(error));
    }
}
