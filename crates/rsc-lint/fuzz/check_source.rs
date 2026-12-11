//! Check that every emitted finding identifies a selected rule and original source bytes.

use rsc_lint::{CheckError, Level, Limits, Origin, RuleFile, Rules};
use rsc_syntax::{Edition, parse};

pub(super) fn input(bytes: &[u8]) {
    let policy = include_bytes!("../tests/fixtures/repository.rules");
    let rules = Rules::compile(
        &[RuleFile {
            name: "policy",
            bytes: policy,
        }],
        |_, level| level,
    )
    .expect("committed rule definitions");
    let tree = parse(bytes, Edition::E2024);
    match rules.check(&tree, Limits::default()) {
        Ok(findings) => {
            assert!(findings.is_sorted_by_key(|f| (f.range.start, f.range.end, f.rule)));
            for finding in findings {
                assert!(finding.range.start < finding.range.end && finding.range.end <= bytes.len());
                assert!(rules.iter().any(|r| r.name == finding.rule && r.level != Level::Allow));
            }
        }
        Err(error) => {
            let range = match error {
                CheckError::Syntax(error) => error.range,
                CheckError::Work(range)
                | CheckError::InvalidExpectation(range)
                | CheckError::DuplicateExpectation(range)
                | CheckError::ExternalModule(range)
                | CheckError::ForbiddenExpectation(range)
                | CheckError::UnknownExpectation(range)
                | CheckError::ExpectationScope(range) => range,
                CheckError::RuleLimit {
                    rule, origin, range, ..
                } => {
                    if let Origin::Workspace { range, .. } = origin {
                        assert_eq!(policy.get(range), Some(rule.as_bytes()));
                    }
                    range
                }
            };
            assert!(range.start <= range.end && range.end <= bytes.len());
        }
    }
}
