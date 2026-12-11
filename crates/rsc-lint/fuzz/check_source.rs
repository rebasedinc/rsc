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
    if let Some(split) = bytes.iter().position(|&b| b == 0) {
        let before = parse(&bytes[..split], Edition::E2024);
        let after = parse(&bytes[split + 1..], Edition::E2024);
        // The target caps source size. Compare complete answers without an artificial work or output cutoff.
        let limits = Limits {
            work: usize::MAX,
            findings: bytes.len(),
        };
        if let Ok(previous) = rules.check_file(&before, limits) {
            let revised = previous.update(&after, limits);
            let clean = rules.check(&after, limits);
            assert_eq!(revised.as_ref().map(|next| next.findings()), clean.as_deref());
            // A moved match can acquire a new enclosing expectation. Undo must restore its original scope.
            if let Ok(next) = revised {
                let restored = next.update(&before, limits).expect("previously checked source");
                assert_eq!(restored.findings(), previous.findings());
            }
        }
    }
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
