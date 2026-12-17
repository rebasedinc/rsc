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

/// `stringify!` prints no space after punctuation that touches the next token. Return whether each such contact stays.
/// `compare` restores a contact between two punctuation marks. This checks a contact with any other token but a closing delimiter.
pub(super) fn same_contacts(node: SyntaxNode<'_>, candidate: &[u8], edition: Edition) -> bool {
    let new = lex(candidate, edition).filter(|t| !trivia(t.kind));
    let mut previous: Option<(Kind, usize, usize)> = None;
    for ((kind, range), token) in node.tokens().filter(|&(kind, _)| !trivia(kind)).zip(new) {
        if let Some((last, old_end, new_end)) = previous
            && punctuation(last)
            && !punctuation(kind)
            && !matches!(
                kind,
                Kind::Lifetime | Kind::RawLifetime | Kind::Punct(b')' | b']' | b'}')
            )
            && (old_end == range.start) != (new_end == token.range.start)
        {
            return false;
        }
        previous = Some((kind, range.end, token.range.end));
    }
    true
}

/// Give back the comma of the source before each closing delimiter. A list layout adds or removes that comma, and a macro can read it.
pub(super) fn source_commas(node: SyntaxNode<'_>, candidate: &[u8], edition: Edition) -> Vec<u8> {
    let closer = |kind| matches!(kind, Kind::Punct(b')' | b']' | b'}'));
    let old: Vec<_> = node.tokens().filter(|&(kind, _)| !trivia(kind)).collect();
    let new: Vec<_> = lex(candidate, edition).filter(|t| !trivia(t.kind)).collect();
    let mut out = Vec::with_capacity(candidate.len());
    let (mut i, mut copied) = (0, 0);
    for (j, token) in new.iter().enumerate() {
        let Some(&(kind, _)) = old.get(i) else { break };
        if token.kind == Kind::Punct(b',') && kind != token.kind && new.get(j + 1).is_some_and(|t| closer(t.kind)) {
            out.extend_from_slice(&candidate[copied..token.range.start]);
            copied = token.range.end;
            continue;
        }
        if kind == Kind::Punct(b',') && token.kind != kind && closer(token.kind) && j > 0 {
            out.extend_from_slice(&candidate[copied..new[j - 1].range.end]);
            out.push(b',');
            copied = new[j - 1].range.end;
            i += 1;
        }
        i += 1;
    }
    out.extend_from_slice(&candidate[copied..]);
    out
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
