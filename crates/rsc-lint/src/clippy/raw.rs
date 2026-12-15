//! Minimize raw delimiters without changing the literal kind or its contents.

use std::ops::Range;

use rsc_syntax::LiteralExpr;

/// Prefer a plain literal when its body needs no escapes.
pub const NEEDLESS_RAW_STRINGS: &str = "clippy::needless_raw_strings";

/// One diagnostic on a raw literal. Delete all indicated ranges together.
#[derive(Debug)]
pub struct RawStringMatch {
    /// Qualified Clippy name.
    pub rule: &'static str,
    /// Primary diagnostic text.
    pub message: &'static str,
    opening: Range<usize>,
    closing: Range<usize>,
}

impl RawStringMatch {
    pub(super) fn advice(&self, literal: LiteralExpr<'_>) -> String {
        let (kind, prefix) = match literal.text().first() {
            Some(b'b') => ("byte string", 2),
            Some(b'c') => ("C string", 2),
            _ => ("string", 1),
        };
        if self.rule == NEEDLESS_RAW_STRINGS {
            format!("use a plain {kind} literal instead")
        } else if self.opening.start == literal.range().start + prefix {
            format!("remove all the hashes around the {kind} literal")
        } else if self.opening.len() == 1 {
            format!("remove one hash from both sides of the {kind} literal")
        } else {
            format!(
                "remove {} hashes from both sides of the {kind} literal",
                self.opening.len()
            )
        }
    }

    /// Both ranges refer to the original source. A hashless string needs only the first deletion.
    pub fn removals(self) -> impl Iterator<Item = Range<usize>> {
        [self.opening, self.closing].into_iter().filter(|r| !r.is_empty())
    }
}

/// Compare an active, validated literal. Resolve `needless_raw_strings` before the hash preference.
/// Enable `plain` for a warning, denial or expectation. Supply the project's `allow-one-hash-in-raw-strings`.
pub fn raw_string(literal: LiteralExpr<'_>, plain: bool, allow_one_hash: bool) -> Option<RawStringMatch> {
    let (prefix, tail) = match literal.text() {
        [b'r', tail @ ..] => (1, tail),
        [b'b' | b'c', b'r', tail @ ..] => (2, tail),
        _ => return None,
    };
    let count = tail.iter().take_while(|&&b| b == b'#').count();
    let (hashes, quoted) = tail.split_at(count);
    let body = quoted.strip_prefix(b"\"")?.strip_suffix(hashes)?.strip_suffix(b"\"")?;
    // Every quote starts another possible terminator, even directly after a quote and its hashes.
    let required = body
        .split(|&b| b == b'"')
        .skip(1)
        .map(|part| 1 + part.iter().take_while(|&&b| b == b'#').count())
        .max()
        .unwrap_or(0);
    let range = literal.range();
    let start = range.start + prefix;
    if plain && required == 0 && !body.contains(&b'\\') {
        return Some(RawStringMatch {
            rule: NEEDLESS_RAW_STRINGS,
            message: "unnecessary raw string literal",
            opening: start - 1..start + count,
            closing: range.end - count..range.end,
        });
    }
    let keep = required.max(usize::from(allow_one_hash));
    (keep < count).then(|| RawStringMatch {
        rule: "clippy::needless_raw_string_hashes",
        message: "unnecessary hashes around raw string literal",
        opening: start + keep..start + count,
        closing: range.end - count..range.end - keep,
    })
}
