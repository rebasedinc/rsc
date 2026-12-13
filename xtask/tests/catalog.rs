//! The catalog must reconcile both tables before writing any rule.

#[path = "../src/catalog/diff.rs"]
mod diff;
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

/// A release can change a project verdict without changing the number of rules or groups.
#[test]
fn changed_policy_with_equal_counts() -> Result<(), String> {
    let candidate = HELP
        .replace("warn  a rule with spaces", "deny  new meaning")
        .replace("clippy::default  clippy::one-rule", "clippy::default  clippy::other")
        .replace("clippy::two ", "clippy::other ")
        .replace(", clippy::two\n", ", clippy::other\n");
    let mut out = Vec::new();
    let changed = diff::report(&help::read(HELP)?, &help::read(&candidate)?, &mut out).map_err(|e| e.to_string())?;
    assert!(changed);
    assert_eq!(
        String::from_utf8(out).map_err(|e| e.to_string())?,
        r#"~ clippy::one_rule
  default Warn -> Deny
  groups {"clippy::default", "clippy::two_members"} -> {"clippy::two_members"}
  description "a rule with spaces" -> "new meaning"
- clippy::two Allow {"clippy::two_members"} "disabled"
+ clippy::other Allow {"clippy::default", "clippy::two_members"} "disabled"
1 previous only, 1 candidate only, 1 changed
"#
    );
    Ok(())
}

/// A module can move without a driver change. A missing or duplicate registration must stop that comparison.
#[test]
fn moved_rule_with_identical_help() -> Result<(), String> {
    let old = include_str!("../../fuzz/corpus/lint_catalog/declarations");
    let new = old.replace("old::", "new::nested::");
    let driver = help::read(HELP)?;
    let mut output = Vec::new();
    assert!(diff::modules((&driver, old), (&driver, &new), &mut output)?);
    assert_eq!(
        output,
        b"  clippy::one_rule module old -> new::nested\n2 previous registrations, 2 candidate registrations, 1 module moves\n"
    );
    for (source, error) in [
        (
            old.replace("ONE_RULE_INFO", "LOST_INFO"),
            "candidate source lacks clippy::one_rule",
        ),
        (
            old.replace("TWO_INFO", "ONE_RULE_INFO"),
            "duplicate Clippy registration ONE_RULE",
        ),
        (old.replace("];", ""), "unterminated Clippy registration list"),
        (old.replace("TWO_INFO,", "TWO_INFO"), "invalid Clippy registration"),
    ] {
        output.clear();
        assert_eq!(
            diff::modules((&driver, old), (&driver, &source), &mut output),
            Err(error.into())
        );
        assert!(output.is_empty());
    }
    Ok(())
}
