//! Check the same source, target and second pass in both formatter comparisons.

use rsc_fmt::{FormatError, Layout, Options};
use rsc_syntax::{Edition, SyntaxTree, parse};
use std::borrow::Cow;

pub(crate) fn edition(year: &str) -> Option<Edition> {
    match year {
        "2015" => Some(Edition::E2015),
        "2018" => Some(Edition::E2018),
        "2021" => Some(Edition::E2021),
        "2024" => Some(Edition::E2024),
        _ => None,
    }
}

#[derive(Debug)]
pub(crate) struct Check {
    pub(crate) difference: Option<usize>,
    pub(crate) stable: bool,
}

/// The layout of a file in which no item keeps its source. Only a defect of the formatter keeps one.
pub(crate) fn format<'a>(tree: &'a SyntaxTree<'_>, options: Options) -> Result<Cow<'a, [u8]>, FormatError<'a>> {
    let Layout { text, kept } = rsc_fmt::format(tree, options)?;
    kept.into_iter().next().map_or(Ok(text), Err)
}

pub(crate) fn check<'a>(tree: &'a SyntaxTree<'_>, options: Options, expected: &[u8]) -> Result<Check, FormatError<'a>> {
    Ok(judge(tree, options, &format(tree, options)?, expected))
}

/// Judge an output of the formatter. A caller that needs the bytes formats the tree itself.
pub(crate) fn judge(tree: &SyntaxTree<'_>, options: Options, output: &[u8], expected: &[u8]) -> Check {
    let candidate = parse(output, tree.edition());
    Check {
        difference: difference(output, expected),
        stable: matches!(format(&candidate, options), Ok(second) if second == output),
    }
}

/// Return the first changed byte, including the end of a shorter file.
pub(crate) fn difference(actual: &[u8], expected: &[u8]) -> Option<usize> {
    (actual != expected).then(|| actual.iter().zip(expected).take_while(|(a, b)| a == b).count())
}
