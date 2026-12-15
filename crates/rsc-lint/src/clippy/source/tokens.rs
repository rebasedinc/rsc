//! Check the original token bytes. A decoded string loses the spelling of its escapes.

use super::{Change, SourceMatch};
use rsc_syntax::{Kind, SyntaxNode};

pub(super) const OCTAL: &str = "clippy::octal_escapes";
pub(super) const TABS: &str = "clippy::tabs_in_doc_comments";

pub(super) fn octal<'a>(node: SyntaxNode<'a>, mut emit: impl FnMut(SourceMatch<'a>)) {
    let text = node.text();
    let mut bytes = text.iter().copied().enumerate();
    while let Some((at, _)) = bytes.find(|&(_, byte)| byte == b'\\') {
        // Consume the escaped byte even for `\\`. Only an unescaped `\0` can start a warning.
        if !matches!(bytes.next(), Some((_, b'0'))) {
            continue;
        }
        let mut value = 0;
        let mut end = at + 2;
        for &digit in text[end..].iter().take(2) {
            if !matches!(digit, b'0'..=b'7') {
                break;
            }
            value = value * 8 + (digit - b'0');
            end += 1;
        }
        if end > at + 2 {
            let base = node.range().start;
            let mut hit = SourceMatch::new(OCTAL, base + at..base + end, "octal-looking escape in a literal")
                .advice(r"octal escapes are not supported, `\0` is always null");
            hit.change = Change::Octal(value);
            emit(hit);
        }
    }
}

pub(super) fn tabs<'a>(node: SyntaxNode<'a>, mut emit: impl FnMut(SourceMatch<'a>)) {
    if !matches!(node.single_token(), Some(Kind::LineComment(_) | Kind::BlockComment(_))) {
        return;
    }
    let mut start = node.range().start;
    for run in node.text().chunk_by(|a, b| (*a == b'\t') == (*b == b'\t')) {
        let end = start + run.len();
        if run[0] == b'\t' {
            let mut hit = SourceMatch::new(TABS, start..end, "using tabs in doc comments is not recommended")
                .advice("consider using four spaces per tab");
            hit.change = Change::Tabs;
            emit(hit);
        }
        start = end;
    }
}
