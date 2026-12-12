//! Check that a rule reader can locate the identity or the defect in the original definition.

use rsc_lint::{Origin, RuleFile, Rules};

pub(super) fn input(bytes: &[u8]) {
    match Rules::compile(&[RuleFile { name: "input", bytes }], |_, level| level) {
        Ok(rules) => {
            // A carriage return can only occur in a CRLF pair, including on the last line.
            for (i, &byte) in bytes.iter().enumerate() {
                if byte == b'\r' {
                    assert_eq!(bytes.get(i + 1), Some(&b'\n'));
                }
            }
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
