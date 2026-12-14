//! Compare the Cargo checks through their shared entry point.

use super::{Allow, Deny, Warn, packages};
use rsc_lint::clippy::cargo::{
    CargoChecks, CargoMatch, CargoPolicy, Dependency, InputError, Inputs, LintSetting, Manifest, Package,
    PackageMetadata, Resolution,
};
use std::{collections::BTreeSet, fmt};

/// A final command-line allow cannot silence source warnings or forced warnings.
/// A cap must lower a denial without losing either affix or changing the other rule.
#[test]
fn feature_driver_policy() {
    use rsc_lint::{
        Level::Forbid,
        clippy::{
            Decision, NEGATIVE_FEATURE_NAMES as N, REDUNDANT_FEATURE_NAMES as R, RulePolicy, SourcePolicy,
            workspace_features,
        },
    };
    use rsc_syntax::{Edition::E2021, parse};

    let check = |text: &str, initial, cap, forced, active| {
        let tree = parse(text.as_bytes(), E2021);
        let source = SourcePolicy::read(&tree, 1024, |_| active).unwrap();
        let rules = [N, R].map(|name| {
            RulePolicy::new(name, &["clippy::cargo"], initial, Warn).with_limits(cap, forced == Some(name))
        });
        let [negative, redundant] = rules.each_ref().map(|rule| {
            let Decision::Level(level) = rule.crate_level(&source, 0).1 else {
                panic!("{text}")
            };
            level
        });
        let keys = ["_support", "no-", "no_é-support", "with-x-support", "without-std"];
        let hits = workspace_features(keys.into_iter(), negative, redundant)
            .map(|hit| (hit.rule, hit.level, hit.suggested))
            .collect::<Vec<_>>();
        (hits, rules.map(|rule| rule.blocks_suppression(&source)))
    };
    let warnings = vec![
        (N, Warn, "é-support"),
        (R, Warn, "no_é"),
        (R, Warn, "x-support"),
        (R, Warn, "with-x"),
    ];
    let deny = "#![deny(clippy::negative_feature_names)]";
    let group = "#![allow(clippy::cargo)]";
    let restore = "#![warn(clippy::negative_feature_names, clippy::redundant_feature_names)]";
    assert_eq!(check("", Warn, Forbid, None, false).0, warnings);
    assert_eq!(check(deny, Warn, Forbid, None, false).0[0], (N, Deny, "é-support"));
    assert_eq!(check(deny, Warn, Warn, None, false).0, warnings);
    assert_eq!(check(group, Warn, Forbid, None, false), (vec![], [false; 2]));
    assert_eq!(
        check(group, Warn, Forbid, Some(N), false),
        (vec![(N, Warn, "é-support")], [true, false])
    );
    assert_eq!(
        check(
            "#![cfg_attr(any(), allow(clippy::redundant_feature_names))]",
            Warn,
            Forbid,
            None,
            false
        )
        .0,
        warnings
    );
    assert_eq!(
        check(
            "#![cfg_attr(all(), allow(clippy::redundant_feature_names))]",
            Warn,
            Forbid,
            None,
            true
        )
        .0,
        warnings[..1]
    );
    assert_eq!(check("", Allow, Forbid, None, false), (vec![], [false; 2]));
    assert_eq!(check(restore, Allow, Forbid, None, false), (warnings, [true; 2]));
}

const OFF: CargoChecks = CargoChecks {
    packages: CargoPolicy {
        metadata: Allow,
        negative: Allow,
        redundant: Allow,
        ignore_publish: false,
    },
    priority: Allow,
    wildcard: Allow,
    versions: Allow,
};
const EMPTY: Inputs<'_, u8> = Inputs {
    manifest: None,
    members: None,
    dependencies: None,
    resolution: None,
};

fn member(name: &str, publish: bool) -> PackageMetadata<'_> {
    PackageMetadata {
        name,
        publish,
        description: "",
        license: "",
        license_file: "",
        repository: "",
        keywords: &[],
        categories: &[],
    }
}

fn package<'a, V>(name: &'a str, version: V, normal: &'a [usize]) -> Package<'a, V> {
    Package { name, version, normal }
}

fn settings() -> [LintSetting<'static>; 2] {
    [
        LintSetting {
            name: "all",
            group: true,
            level: Warn,
            priority: None,
            key: 130..133,
            value: 136..142,
        },
        LintSetting {
            name: "needless_return",
            group: false,
            level: Allow,
            priority: None,
            key: 143..158,
            value: 161..168,
        },
    ]
}

/// Compare each selector alone and together. A lost feature suffix or a mislabeled key changes the driver output.
#[test]
fn six_selectors() {
    let member = member("tc2-attrs-next", true);
    let packages = [
        package(member.name, "0.1.0", &[1, 2, 3]),
        package("tc2-widgets", "1.0.0", &[]),
        package("tc2-widgets", "2.0.0", &[]),
        package("tc2-local-widget", "1.0.0", &[]),
    ];
    let inputs = Inputs {
        manifest: Some(Manifest {
            source: packages::MANIFEST,
            rust: &[],
            clippy: &settings(),
        }),
        members: Some(&[(member, &["no-std", "use-serde-support"])]),
        dependencies: Some(&[
            Dependency {
                name: "tc2-widgets",
                requirement: "*",
                source: None,
            },
            Dependency {
                name: "tc2-widgets",
                requirement: "*",
                source: None,
            },
            Dependency {
                name: "tc2-local-widget",
                requirement: "*",
                source: Some("registry+crates-io"),
            },
        ]),
        resolution: Some(Resolution {
            root: 0,
            packages: &packages,
            allowed: &BTreeSet::new(),
        }),
    };
    let mut expected = Vec::new();
    for hit in packages::expected() {
        let conflict = hit.rule == "clippy::lint_groups_priority";
        expected.push(CargoMatch {
            rule: hit.rule,
            level: Warn,
            range: hit.range,
            message: hit.message,
            related: if conflict { packages::LABELS.to_vec() } else { vec![] },
            note: conflict.then_some(packages::NOTE),
            help: hit.advice.map(|(_, s)| s),
            suggestion: hit.edits.into_iter().next(),
        });
    }
    let all = CargoChecks {
        packages: CargoPolicy {
            metadata: Warn,
            negative: Warn,
            redundant: Warn,
            ignore_publish: false,
        },
        priority: Warn,
        wildcard: Warn,
        versions: Warn,
    };
    assert_eq!(all.check(&inputs).unwrap(), expected);
    for level in [Warn, Deny] {
        for hit in &mut expected {
            hit.level = level;
        }
        for subset in expected.chunk_by(|a, b| a.rule == b.rule) {
            let mut one = OFF;
            match subset[0].rule {
                "clippy::lint_groups_priority" => one.priority = level,
                "clippy::cargo_common_metadata" => one.packages.metadata = level,
                "clippy::negative_feature_names" => one.packages.negative = level,
                "clippy::redundant_feature_names" => one.packages.redundant = level,
                "clippy::wildcard_dependencies" => one.wildcard = level,
                "clippy::multiple_crate_versions" => one.versions = level,
                name => panic!("unexpected rule {name}"),
            }
            assert_eq!(one.check(&inputs).unwrap(), subset);
        }
    }
}

/// An invalid manifest or a missing graph must never yield a partial success. Disabled rules need no facts.
#[test]
fn required_inputs() {
    assert_eq!(OFF.check(&EMPTY), Ok(vec![]));
    let mut policy = CargoChecks {
        priority: Warn,
        wildcard: Warn,
        versions: Warn,
        ..OFF
    };
    policy.packages.negative = Deny;
    let mut inputs = EMPTY;
    assert_eq!(policy.check(&inputs), Err(InputError::Manifest));
    let mut clippy = settings();
    clippy[0].key = 0..3;
    clippy[0].value = 4..5;
    inputs.manifest = Some(Manifest {
        source: "all=é",
        rust: &[],
        clippy: &clippy[..1],
    });
    assert_eq!(policy.check(&inputs), Err(InputError::Range(4..5)));
    let clean = settings();
    inputs.manifest = Some(Manifest {
        source: packages::MANIFEST,
        rust: &[],
        clippy: &clean,
    });
    assert_eq!(policy.check(&inputs), Err(InputError::Members));
    inputs.members = Some(&[]);
    assert_eq!(policy.check(&inputs), Err(InputError::Dependencies));
    inputs.dependencies = Some(&[]);
    assert_eq!(policy.check(&inputs), Err(InputError::Resolution));
    let allowed = BTreeSet::new();
    let packages = [package("root", 1, &[1])];
    inputs.resolution = Some(Resolution {
        root: 0,
        packages: &packages,
        allowed: &allowed,
    });
    assert_eq!(policy.check(&inputs), Err(InputError::Package(1)));
}

/// Keep the last conflicting individual in its own table. A same-level entry cannot hide the conflict.
#[test]
fn priorities() {
    let source = "all='warn'\na='allow'\nb='deny'\nc='warn'\nwarnings='deny'\n";
    let lint = |name, group, level, key, value| LintSetting {
        name,
        group,
        level,
        priority: None,
        key,
        value,
    };
    let mut table = [
        lint("all", true, Warn, 0..3, 4..10),
        lint("a", false, Allow, 11..12, 13..20),
        lint("b", false, Deny, 21..22, 23..29),
        lint("c", false, Warn, 30..31, 32..38),
        lint("warnings", false, Deny, 39..47, 48..54),
    ];
    let check = |rust: &[LintSetting<'_>], clippy: &[LintSetting<'_>]| {
        CargoChecks { priority: Deny, ..OFF }
            .check(&Inputs {
                manifest: Some(Manifest { source, rust, clippy }),
                ..EMPTY
            })
            .unwrap()
    };
    let hits = check(&[], &table);
    let [hit] = hits.as_slice() else { panic!("{hits:?}") };
    assert_eq!(
        hit.related,
        [
            (4..10, "has an implicit priority of 0"),
            (21..22, "has the same priority as this lint")
        ]
    );
    assert_eq!(check(&table[1..], &table[..1]), []);
    table[0].priority = Some(1);
    assert_eq!(check(&[], &table), []);
}

/// A replacement must preserve the user's reason and the TOML structure. Cargo rejects priorities below -128.
#[test]
fn priority_proposals() {
    for (source, value, priority) in [
        (
            "all={level='warn',priority=-128}\nx={level='allow',priority=-128}",
            4..32,
            Some(i8::MIN),
        ),
        ("all={level='warn',reason='keep this'}\nx='allow'", 4..37, None),
        (
            "[lints.clippy.all]\nlevel='warn'\n[lints.clippy.x]\nlevel='allow'",
            0..18,
            None,
        ),
    ] {
        let start = source.find('x').unwrap();
        let key = source.find("all").unwrap();
        let mut clippy = settings();
        clippy[0].key = key..key + 3;
        clippy[0].value = value;
        clippy[0].priority = priority;
        clippy[1].name = "x";
        clippy[1].key = start..start + 1;
        clippy[1].value = if key == 0 {
            start + 2..source.len()
        } else {
            start - 14..start + 2
        };
        clippy[1].priority = priority;
        let inputs = Inputs {
            manifest: Some(Manifest {
                source,
                rust: &[],
                clippy: &clippy,
            }),
            ..EMPTY
        };
        let hits = CargoChecks { priority: Warn, ..OFF }.check(&inputs).unwrap();
        let [hit] = hits.as_slice() else { panic!("{hits:?}") };
        assert_eq!(hit.range, key..key + 3);
        assert_eq!(hit.note, Some(packages::NOTE));
        assert_eq!(hit.help, None);
        assert_eq!(hit.suggestion, None);
    }
}

/// A development-only version cannot hide a normal dependency. Repeated paths and cycles must not repeat versions.
#[test]
fn reachable_versions() {
    #[derive(Debug, Eq, PartialEq, Ord, PartialOrd)]
    struct Minor(u8);
    impl fmt::Display for Minor {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "1.{}.0", self.0)
        }
    }
    let packages = [
        package("lib", Minor(10), &[]),
        package("root", Minor(0), &[2, 3]),
        package("bridge", Minor(0), &[0, 3, 1]),
        package("lib", Minor(9), &[]),
        package("lib", Minor(11), &[]),
    ];
    let check = |allowed: &BTreeSet<&str>| {
        let inputs = Inputs {
            resolution: Some(Resolution {
                root: 1,
                packages: &packages,
                allowed,
            }),
            manifest: None,
            members: None,
            dependencies: None,
        };
        CargoChecks { versions: Warn, ..OFF }.check(&inputs).unwrap()
    };
    let hits = check(&BTreeSet::from(["bridge"]));
    let [hit] = hits.as_slice() else { panic!("{hits:?}") };
    assert_eq!(hit.message, "multiple versions for dependency `lib`: 1.9.0, 1.10.0");
    assert_eq!(check(&BTreeSet::from(["lib"])), []);
}

/// Report one wildcard per registry package. An open range, a path and a git source are distinct declarations.
#[test]
fn registry_requirements() {
    let registry = Some("registry+crates-io");
    let star = Dependency {
        name: "original",
        requirement: "*",
        source: registry,
    };
    let dependencies = [
        Dependency {
            name: "local",
            source: None,
            ..star
        },
        Dependency {
            name: "repo",
            source: Some("git+https://example.org"),
            ..star
        },
        Dependency {
            name: "range",
            requirement: ">=0",
            ..star
        },
        star,
        star,
    ];
    let hits = CargoChecks { wildcard: Warn, ..OFF }
        .check(&Inputs {
            dependencies: Some(&dependencies),
            ..EMPTY
        })
        .unwrap();
    let [hit] = hits.as_slice() else { panic!("{hits:?}") };
    assert_eq!(hit.message, "wildcard dependency for `original`");
}

/// Feature diagnostics cover the workspace. Wildcard diagnostics must follow this root, even when it comes last.
#[test]
fn workspace_roots() {
    let member = member("front", false);
    let sibling = PackageMetadata { name: "back", ..member };
    let keys = &["no-std", "no-std", "with-lib-support"][..];
    let other = &["no-std", "with-lib-support"][..];
    let policy = CargoChecks {
        packages: CargoPolicy {
            negative: Warn,
            redundant: Deny,
            ..OFF.packages
        },
        wildcard: Warn,
        ..OFF
    };
    let deps = [Dependency {
        name: "back-widget",
        requirement: "*",
        source: Some("registry+crates-io"),
    }];
    for members in [
        &[(sibling, keys)][..],
        &[(member, keys), (sibling, other)],
        &[(sibling, other), (member, keys)],
    ] {
        let inputs = Inputs {
            members: Some(members),
            dependencies: Some(&deps),
            ..EMPTY
        };
        let hits = policy.check(&inputs).unwrap();
        let messages: Vec<_> = hits.iter().map(|hit| (hit.level, hit.message.as_str())).collect();
        assert_eq!(
            messages,
            [
                (Warn, r#"the "no-" prefix in the feature name "no-std" is negative"#),
                (
                    Deny,
                    r#"the "with-" prefix in the feature name "with-lib-support" is redundant"#
                ),
                (
                    Deny,
                    r#"the "-support" suffix in the feature name "with-lib-support" is redundant"#
                ),
                (Warn, "wildcard dependency for `back-widget`"),
            ]
        );
    }
}
