//! Checks format stability and the handling of malformed syntax for each launch style and one project setting.
//! The formatter compares each layout with its source. A difference is a defect of a layout rule, so it fails here.

use rsc_fmt::{FormatError, Heuristics, NewlineStyle, Options, Row, StyleEdition, TabSpaces, Width, format};
use rsc_syntax::{Edition, parse};

pub(crate) fn input(source: &[u8]) {
    // The bytes of each input also select the other settings, as a project can.
    let mix = source
        .iter()
        .fold(0_usize, |h, &b| h.wrapping_mul(31).wrapping_add(usize::from(b)));
    let heuristics = [Heuristics::Default, Heuristics::Max, Heuristics::Off][mix % 3];
    let newline_style = [NewlineStyle::Auto, NewlineStyle::Unix, NewlineStyle::Windows][mix / 3 % 3];
    let mut width = Width::new(10 + mix / 9 % 241, heuristics).expect("a supported width");
    let mut rest = mix / 138_816;
    for row in [
        Row::Call,
        Row::Attribute,
        Row::Record,
        Row::Variant,
        Row::Array,
        Row::Chain,
        Row::IfElse,
        Row::LetElse,
    ] {
        if rest % 3 == 0 {
            width = width.with_row(row, rest / 3 % 140);
        }
        rest /= 7;
    }
    let tab_spaces = TabSpaces::new(1 + mix / 2169 % 16).expect("a supported size");
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        for style_edition in [StyleEdition::E2021, StyleEdition::E2024] {
            let setting = Options {
                width,
                newline_style,
                tab_spaces,
                use_field_init_shorthand: mix / 34704 % 2 == 0,
                merge_derives: mix / 69408 % 2 == 0,
                match_block_trailing_comma: mix / 97 % 2 == 0,
                comment_width: mix / 101 % 200,
                hard_tabs: mix / 103 % 2 == 0,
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
                        assert!(matches!(format(&again, options), Ok(bytes) if bytes == output));
                    }
                    Err(FormatError::Syntax(d)) => assert_eq!(Some(d), first_error),
                    Err(error) => {
                        let within = |r: &core::ops::Range<usize>| r.start <= r.end && r.end <= source.len();
                        assert!(
                            matches!(&error, FormatError::Unqualified(range) if within(range)),
                            "{error:?}"
                        );
                    }
                }
            }
        }
    }
}
