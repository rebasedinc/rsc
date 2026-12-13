//! Retain the delimiters, spellings, and punctuation spacing visible to a procedural macro.

use alloc::vec::Vec;
use rsc_syntax::{Doc, Edition, Kind, SyntaxNode, lex};

pub(super) enum Edit {
    Keep,
    Spacing(Vec<u8>),
    Original,
}

pub(super) fn compare(node: SyntaxNode<'_>, source: &[u8], candidate: &[u8], edition: Edition) -> Edit {
    if candidate == node.text() || candidate.trim_ascii() == node.text() {
        return Edit::Keep;
    }
    let mut after = lex(candidate, edition).filter(|t| !trivia(t.kind));
    let mut last_punct = false;
    let mut old_end = 0;
    let mut new_end = 0;
    let mut copied = 0;
    let mut replacement = None;
    for (kind, range) in node.tokens().filter(|&(kind, _)| !trivia(kind)) {
        let Some(token) = after.next() else {
            return Edit::Original;
        };
        if token.error.is_some() || token.kind != kind || source[range.clone()] != candidate[token.range.clone()] {
            return Edit::Original;
        }
        let was_joint = old_end == range.start;
        if last_punct
            && (punctuation(kind) || matches!(kind, Kind::Lifetime | Kind::RawLifetime))
            && was_joint != (new_end == token.range.start)
        {
            if !candidate[new_end..token.range.start]
                .iter()
                .all(|b| matches!(b, b' ' | b'\t'))
            {
                return Edit::Original;
            }
            let out = replacement.get_or_insert_with(|| Vec::with_capacity(candidate.len()));
            out.extend_from_slice(&candidate[copied..new_end]);
            if !was_joint {
                out.push(b' ');
            }
            copied = token.range.start;
        }
        last_punct = punctuation(kind);
        old_end = range.end;
        new_end = token.range.end;
    }
    if after.next().is_some() {
        return Edit::Original;
    }
    match replacement {
        Some(mut bytes) => {
            bytes.extend_from_slice(&candidate[copied..]);
            Edit::Spacing(bytes)
        }
        None => Edit::Keep,
    }
}

/// A forwarded token stream can expose even the gap between a name and an operator.
pub(super) fn same_gaps(node: SyntaxNode<'_>, candidate: &[u8], edition: Edition) -> bool {
    let mut after = lex(candidate, edition);
    let start = node.range().start;
    for (kind, range) in node.tokens() {
        let Some(token) = after.next() else { return false };
        if token.error.is_some()
            || token.kind != kind
            || kind != Kind::Whitespace && node.text()[range.start - start..range.end - start] != candidate[token.range]
        {
            return false;
        }
    }
    after.next().is_none()
}

fn trivia(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None)
    )
}

fn punctuation(kind: Kind) -> bool {
    matches!(kind, Kind::Punct(b) if !matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'_'))
}
