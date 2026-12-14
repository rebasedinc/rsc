//! Visibility checks on the original tokens of one item.

use std::ops::Range;

use rsc_syntax::{Kind, NodeKind, SyntaxNode};

use crate::attribute::trivia;

/// A restricted visibility can trigger both the redundancy rule and a spelling preference.
#[derive(Debug)]
pub struct VisibilityMatch {
    /// Qualified Clippy name.
    pub rule: &'static str,
    /// Primary diagnostic text.
    pub message: &'static str,
    /// Complete visibility in original source bytes.
    pub range: Range<usize>,
    /// An empty replacement removes the visibility. A comment in the range blocks the edit.
    pub suggestion: Option<(&'static str, &'static str)>,
}

/// Compare one active free item in validated source. Exclude associated items and external expansions.
/// Resolve the source policy separately for each result. Two alternatives can cover the same bytes.
pub fn item_visibility(item: SyntaxNode<'_>, emit: impl FnMut(VisibilityMatch)) {
    if item.kind() != NodeKind::Item {
        return;
    }
    let Some(vis) = item.child_nodes().find(|n| n.kind() != NodeKind::Attribute) else {
        return;
    };
    if vis.kind() != NodeKind::Visibility {
        return;
    }
    restricted(vis, emit);
}

pub(super) fn restricted(vis: SyntaxNode<'_>, mut emit: impl FnMut(VisibilityMatch)) {
    let range = vis.range();
    let text = vis.text();
    let mut comment = false;
    let mut words = vis.tokens().filter_map(|(kind, span)| {
        if trivia(kind) {
            comment |= matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_));
            return None;
        }
        Some(&text[span.start - range.start..span.end - range.start])
    });
    if words.next() != Some(b"pub") || words.next() != Some(b"(") {
        return;
    }
    let first = words.next();
    let long = first == Some(b"in");
    let scope = if long { words.next() } else { first };
    let (short_form, long_form) = match scope {
        Some(b"self") => ("pub(self)", "pub(in self)"),
        Some(b"super") => ("pub(super)", "pub(in super)"),
        Some(b"crate") => ("pub(crate)", "pub(in crate)"),
        _ => return,
    };
    if words.next() != Some(b")") || words.next().is_some() {
        return;
    }
    let mut report = |rule, message, text| {
        emit(VisibilityMatch {
            rule,
            message,
            range: range.clone(),
            suggestion: (!comment).then_some(("MachineApplicable", text)),
        });
    };
    if scope == Some(b"self") {
        let message = if long {
            "unnecessary `pub(in self)`"
        } else {
            "unnecessary `pub(self)`"
        };
        report("clippy::needless_pub_self", message, "");
    }
    if long {
        report("clippy::pub_without_shorthand", "usage of `pub` with `in`", short_form);
    } else {
        report("clippy::pub_with_shorthand", "usage of `pub` without `in`", long_form);
    }
}
