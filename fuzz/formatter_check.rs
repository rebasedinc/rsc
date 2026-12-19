//! Checks format stability and the handling of malformed syntax for each launch style.

use rsc_fmt::{FormatError, Options, StyleEdition, format};
use rsc_syntax::{Edition, parse};

#[path = "format_tree.rs"]
mod format_tree;
#[path = "macro_tokens.rs"]
mod macro_tokens;

pub(crate) fn input(source: &[u8]) {
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        for style_edition in [StyleEdition::E2021, StyleEdition::E2024] {
            let options = Options::new(style_edition);
            let first_error = tree.diagnostics().iter().find(|e| e.rejects_parse());
            if let Some(error) = first_error {
                assert_eq!(format(&tree, options), Err(FormatError::Syntax(error)));
                continue;
            }
            match format(&tree, options) {
                Ok(output) => {
                    let again = parse(&output, edition);
                    assert!(again.diagnostics().iter().all(|e| !e.rejects_parse()));
                    assert!(macro_tokens::preserved(&tree, &again, edition));
                    assert!(format_tree::equivalent(&tree, &again));
                    assert!(matches!(format(&again, options), Ok(bytes) if bytes == output));
                }
                Err(FormatError::Unqualified(range)) => {
                    assert!(range.start <= range.end && range.end <= source.len());
                }
                Err(FormatError::Syntax(d)) => assert_eq!(Some(d), first_error),
            }
        }
    }
}
