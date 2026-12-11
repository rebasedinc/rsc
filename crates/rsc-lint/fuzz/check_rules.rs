//! Check that a rule reader can locate the identity or the defect in the original definition.

use rsc_lint::{Origin, RuleFile, Rules};

pub(super) fn input(bytes: &[u8]) {
    match Rules::compile(&[RuleFile { name: "input", bytes }], |_, level| level) {
        Ok(rules) => {
            for rule in rules.iter() {
                if let Origin::Workspace { file, range } = &rule.origin {
                    assert_eq!(*file, "input");
                    assert_eq!(bytes.get(range.clone()), Some(rule.name.as_bytes()));
                }
            }
        }
        Err(error) => {
            assert_eq!(error.file, "input");
            assert!(error.range.start <= error.range.end && error.range.end <= bytes.len());
        }
    }
}
