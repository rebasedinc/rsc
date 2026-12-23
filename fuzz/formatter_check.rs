//! Checks format stability and the handling of malformed syntax for each launch style and one project setting.

use rsc_fmt::{FormatError, Heuristics, NewlineStyle, Options, StyleEdition, TabSpaces, Width, format};
use rsc_syntax::{Edition, parse};

#[path = "format_tree.rs"]
mod format_tree;
#[path = "macro_tokens.rs"]
mod macro_tokens;

pub(crate) fn input(source: &[u8]) {
    // The bytes of each input also select the other settings, as a project can.
    let mix = source
        .iter()
        .fold(0_usize, |h, &b| h.wrapping_mul(31).wrapping_add(usize::from(b)));
    let heuristics = [Heuristics::Default, Heuristics::Max, Heuristics::Off][mix % 3];
    let newline_style = [NewlineStyle::Auto, NewlineStyle::Unix, NewlineStyle::Windows][mix / 3 % 3];
    let width = Width::new(10 + mix / 9 % 241, heuristics).expect("a supported width");
    let tab_spaces = TabSpaces::new(1 + mix / 2169 % 16).expect("a supported size");
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        for style_edition in [StyleEdition::E2021, StyleEdition::E2024] {
            let setting = Options {
                width,
                newline_style,
                tab_spaces,
                use_field_init_shorthand: mix / 34704 % 2 == 0,
                ..Options::new(style_edition)
            };
            for options in [Options::new(style_edition), setting] {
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
}
