//! Compare two layouts of one value by their printed rows, as rustfmt compares two rewrites.

use rsc_syntax::{Edition, Kind};

use crate::chains::row_width;

pub(super) fn first(rows: &[u8]) -> &[u8] {
    rows.split(|&b| b == b'\n').next().unwrap_or_default()
}

/// The second row without its indentation.
pub(super) fn second(rows: &[u8]) -> Option<&[u8]> {
    rows.split(|&b| b == b'\n').nth(1).map(<[u8]>::trim_ascii)
}

/// Whether the first row leaves room for the terminator, for the delimiter that closes each enclosing list and for a
/// closure header (`one_line_shape`, `rewrite_closure_fn_decl`).
pub(super) fn first_fits(lim: crate::Limits, column: usize, rows: &[u8], edition: Edition) -> bool {
    let row = first(rows);
    let mut open = 0usize;
    for token in rsc_syntax::lex(row, edition) {
        open = match token.kind {
            Kind::Punct(b'(' | b'[' | b'{') => open + 1,
            Kind::Punct(b')' | b']' | b'}') => open.saturating_sub(1),
            _ => open,
        };
    }
    // The delimiter at the end of the row closes on another row.
    let open = open.saturating_sub(usize::from(opens(row)));
    let header = row.strip_suffix(b"| {").map_or(0, |head| {
        let start = head.iter().rposition(|&b| b == b'|').map_or(0, |at| at + 1);
        match &head[start..] {
            b"" => 2,
            parameters => usize::from(parameters.contains(&b',')),
        }
    });
    column + row_width(row) + open + header < lim.max
}

/// Whether the row ends in an opening delimiter.
pub(super) fn opens(row: &[u8]) -> bool {
    matches!(row.last(), Some(b'(' | b'[' | b'{'))
}

/// Whether rustfmt breaks this vertical chain inside its last call instead (`format_last_child`). The chain then takes
/// one row up to the opening parenthesis, and only the arguments have rows of their own.
pub(super) fn breaks_last_call(lim: crate::Limits, column: usize, rows: &[u8]) -> bool {
    let indent = |row: &[u8]| row.len() - row.trim_ascii_start().len();
    let mut split = rows.split(|&b| b == b'\n').peekable();
    let mut link = split.next().unwrap_or_default();
    let Some(depth) = split
        .peek()
        .filter(|row| row.trim_ascii_start().starts_with(b"."))
        .map(|row| indent(row))
    else {
        return false;
    };
    let (mut before, mut links, mut length) = (0, 0, 1);
    for row in split {
        let text = row.trim_ascii_start();
        if indent(row) == depth && text.starts_with(b".") {
            // Only the last link can take several rows.
            if length > 1 {
                return false;
            }
            before += row_width(link);
            (link, length) = (text, 0);
            links += 1;
        }
        length += 1;
    }
    let Some(open) = link.iter().position(|&b| b == b'(') else {
        return false;
    };
    let room = lim.max.saturating_sub(column + 1);
    let budget = if links == 1 { room } else { room.min(lim.call) };
    // A closure of three rows loses its block in the broken call. Next to another argument it then saves no row.
    let sole = [&b"|"[..], b"move |", b"async "]
        .iter()
        .any(|start| link[open + 1..].starts_with(start));
    if length < 3 || length == 3 && !sole || before + open >= budget {
        return false;
    }
    let past = |width: usize| (before + width + 1).saturating_sub(room);
    let missing = past(row_width(link));
    // A closure around one expression gets a block before its call breaks. The call breaks when the header misses the
    // row, or when only the brace and the closing punctuation of a match miss it.
    let header = link.iter().rposition(|&b| b == b'|').map_or(0, |at| at + 1);
    missing != 0
        && match link[header..].strip_suffix(b" {") {
            Some(body) if header != 0 && !body.is_empty() => {
                body.starts_with(b" match ") && missing <= 4 || past(row_width(&link[..header]) + b" {".len()) != 0
            }
            _ => true,
        }
}

/// Whether the lower layout is better (`prefer_next_line`): it takes one row, saves two rows, or does not break after
/// a delimiter on its first row.
pub(super) fn prefer_below(lim: crate::Limits, column: usize, beside: &[u8], below: &[u8]) -> bool {
    let breaks = |rows: &[u8]| rows.iter().filter(|&&b| b == b'\n').count();
    let row = first(beside);
    // The arguments after split type arguments fit only the width that the first row leaves.
    let split = row.ends_with(b"<")
        && beside
            .split(|&b| b == b'\n')
            .find_map(|row| row.trim_ascii_start().strip_prefix(b">"))
            .is_some_and(|tail| column + row_width(tail) + 2 > lim.max);
    split || breaks(below) == 0 || breaks(beside) > breaks(below) + 1 || opens(row) && row.last() != first(below).last()
}
