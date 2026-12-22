//! Compares the placeholders of each string token with the format string parser of the pinned compiler.

use rsc_syntax::{
    Literal,
    format::{Argument, Placeholder, Position},
};
use rustc_parse_format::{Argument as Pinned, Count, ParseMode, Parser, Piece, Position as Selection};

/// Check a complete string token. Both readers must agree on validity and on each argument.
pub(super) fn compare(form: Literal, text: &str) -> Result<(), String> {
    let Some(actual) = form.placeholders(text) else {
        return Ok(());
    };
    let hashes = text.bytes().skip(1).take_while(|&b| b == b'#').count();
    let mut value = String::new();
    let style = if form == Literal::RawStr {
        value.push_str(&text[hashes + 2..text.len() - hashes - 1]);
        Some(hashes)
    } else {
        rustc_literal_escaper::unescape_str(&text[1..text.len() - 1], |_, c| value.extend(c.ok()));
        None
    };
    let mut parser = Parser::new(&value, style, Some(text.to_owned()), false, ParseMode::Format);
    let mut expected = Vec::new();
    while let Some(piece) = parser.next()
        && parser.errors.is_empty()
    {
        if let Piece::NextArgument(argument) = piece {
            expected.push(argument);
        }
    }
    let actual: Result<Vec<_>, _> = actual.collect();
    let agree = match &actual {
        Ok(actual) => {
            parser.errors.is_empty()
                && actual.len() == expected.len()
                && actual
                    .iter()
                    .zip(&expected)
                    .all(|(a, e)| same(a, e, parser.is_source_literal))
        }
        Err(_) => !parser.errors.is_empty(),
    };
    if agree {
        return Ok(());
    }
    let error = parser.errors.first().map(|e| &e.description);
    Err(format!(
        "format string {text}: expected {expected:?} {error:?}, got {actual:?}"
    ))
}

// The compiler has no source ranges after a line continuation that skips an empty line.
fn same(actual: &Placeholder, expected: &Pinned<'_>, located: bool) -> bool {
    let value = match (&actual.value.position, &expected.position) {
        (Position::Next(a), Selection::ArgumentImplicitlyIs(e)) | (Position::Index(a), Selection::ArgumentIs(e)) => {
            a == e
        }
        (Position::Name(a), Selection::ArgumentNamed(e)) => a == e,
        _ => false,
    };
    value
        && (!located || actual.value.range.start == expected.position_span.start)
        && actual.format == expected.format.ty
        && count(actual.precision.as_ref(), &expected.format.precision, located)
        && count(actual.width.as_ref(), &expected.format.width, located)
}

fn count(actual: Option<&Argument>, expected: &Count<'_>, located: bool) -> bool {
    match (actual, expected) {
        (None, Count::CountIs(_) | Count::CountImplied) => true,
        (Some(a), Count::CountIsStar(e)) => a.position == Position::Next(*e),
        (Some(a), Count::CountIsParam(e)) => a.position == Position::Index(*e),
        (Some(a), Count::CountIsName(name, span)) => {
            matches!(&a.position, Position::Name(n) if n == name) && (!located || a.range.start == span.start)
        }
        _ => false,
    }
}
