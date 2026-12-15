//! Compare catalog selection against literal feature and source cases.

use rsc_lint::{
    Level::{Allow, Deny, Warn},
    catalog::{Provider, clippy},
    clippy::{Decision, NEGATIVE_FEATURE_NAMES, RulePolicy, SourcePolicy, feature_names},
};
use rsc_syntax::{Edition::E2024, parse};

/// A package check uses the crate level. A later rule override can cancel the group before a feature match.
#[test]
fn feature_policy() {
    let entry = clippy(NEGATIVE_FEATURE_NAMES).unwrap();
    assert_eq!((entry.provider, entry.default), (Provider::Clippy, Allow));
    let rule = RulePolicy::new(entry.name, entry.groups, entry.default, Warn);
    for (source, expected) in [
        ("#![deny(clippy::cargo)]", Deny),
        (
            "#![deny(clippy::cargo)]\n#![allow(clippy::negative_feature_names)]",
            Allow,
        ),
    ] {
        let tree = parse(source.as_bytes(), E2024);
        let policy = SourcePolicy::read(&tree, 512, |_| false).unwrap();
        let (_, Decision::Level(level)) = rule.crate_level(&policy, 0) else {
            panic!("unexpected expectation")
        };
        assert_eq!(level, expected);
        let hits = ["no-std", "std"]
            .into_iter()
            .flat_map(|name| feature_names(name, level, Allow))
            .map(|hit| (hit.rule, hit.level, hit.suggested))
            .collect::<Vec<_>>();
        let denied = [("clippy::negative_feature_names", Deny, "std")];
        assert_eq!(hits, if expected == Deny { &denied[..] } else { &[] });
    }
}

/// Preserve the pinned explanation. A removed rule, a move to rustc and a typo cannot select a Clippy rule.
#[test]
fn historical_selectors() {
    use rsc_lint::catalog::{
        Change::{Removed, Renamed},
        clippy_change,
    };
    let removed = "clippy::from_iter_instead_of_collect";
    let moved = "clippy::double_neg";
    assert_eq!(clippy_change(removed), Some(Removed("lint has proved problematic")));
    assert_eq!(clippy_change(moved), Some(Renamed("double_negations")));
    assert_eq!(
        clippy_change("clippy::blacklisted_name"),
        Some(Renamed("clippy::disallowed_names"))
    );
    for name in [
        "clippy::from_iter_instead_of_collec",
        "clippy::all",
        "clippy::negative_feature_names",
        "double_negations",
    ] {
        assert_eq!(clippy_change(name), None, "{name}");
    }
    for name in [removed, moved] {
        assert_eq!(clippy(name), None);
    }
}

/// The old name and the group alias must select the same rule without creating another catalog entry.
#[test]
fn renamed_selectors() {
    let entry = clippy("clippy::disallowed_names").unwrap();
    assert_eq!(
        entry.selectors().collect::<Vec<_>>(),
        [
            "clippy::disallowed_names",
            "clippy::default",
            "clippy::style",
            "clippy::all",
            "clippy::blacklisted_name"
        ]
    );
    assert_eq!(clippy("clippy::blacklisted_name"), None);

    // These three older policies now share one check. Dropping any name loses project settings.
    assert_eq!(
        clippy("clippy::map_unwrap_or").unwrap().aliases().collect::<Vec<_>>(),
        [
            "clippy::option_map_unwrap_or",
            "clippy::option_map_unwrap_or_else",
            "clippy::result_map_unwrap_or_else",
        ]
    );
}
