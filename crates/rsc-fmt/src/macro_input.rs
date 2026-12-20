//! Retain the delimiters, spellings, and punctuation spacing visible to a procedural macro.

use alloc::borrow::Cow;
use alloc::collections::BTreeSet;
use alloc::vec::Vec;
use rsc_syntax::{Doc, Edition, Kind, SyntaxNode, lex};

pub(super) enum Edit {
    Keep,
    Spacing(Vec<u8>),
    Original,
}

pub(super) fn compare(node: SyntaxNode<'_>, source: &[u8], candidate: &[u8], edition: Edition) -> Edit {
    compare_with(node, source, candidate, edition, None)
}

/// As [`compare`], and the candidate can add one comma before the source token at `comma`.
pub(super) fn compare_with(
    node: SyntaxNode<'_>,
    source: &[u8],
    candidate: &[u8],
    edition: Edition,
    comma: Option<usize>,
) -> Edit {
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
        let Some(mut token) = after.next() else {
            return Edit::Original;
        };
        if comma == Some(range.start) && token.kind == Kind::Punct(b',') && kind != token.kind {
            let Some(next) = after.next() else {
                return Edit::Original;
            };
            token = next;
        }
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

/// Return whether rustfmt changes a gap within a row of a group. Such a gap is a run of spaces before a token,
/// a gap before `,` or `;`, between an operand and `.` `:` `?`, or after `::` or a prefix operator.
/// It can also be a contact after a comma, a single colon or a record brace, or around a binary operator.
/// The list writer removes padding inside parentheses and brackets. The caller lays out only such a group.
pub(super) fn untidy(node: SyntaxNode<'_>) -> bool {
    let binary = |byte| b"+-*/%^=&".contains(&byte);
    let text = node.text();
    let start = node.range().start;
    // The last token and whether it ends an operand. The run is the punctuation that touches it, with its first byte and length.
    // A record brace follows an operand, as in `Test {`. A block or a braced macro keeps its own padding.
    let (mut last, mut run, mut after_operand, mut record) = (None, (0, 0), false, false);
    // A gap before the token, whether it spans rows, holds a comment or has more than one space.
    let (mut gap, mut row, mut noted, mut wide, mut found) = (false, false, false, false, false);
    for (kind, range) in node.tokens() {
        let bytes = &text[range.start - start..range.end - start];
        // Spaces that align a trailing comment are layout.
        if kind == Kind::Whitespace || kind == Kind::LineComment(Doc::None) {
            noted |= kind != Kind::Whitespace;
            row |= noted || bytes.contains(&b'\n');
            wide = kind == Kind::Whitespace && bytes.len() > 1;
            gap = true;
            continue;
        }
        found |= wide && !row;
        if trivia(kind) {
            return false;
        }
        let operand = match kind {
            Kind::Ident | Kind::RawIdent | Kind::Literal(_) | Kind::Punct(b')' | b']' | b'?') => true,
            Kind::Keyword => matches!(bytes, b"self" | b"Self" | b"true" | b"false" | b"crate" | b"super"),
            _ => false,
        };
        if let Some((prev, prev_operand)) = last {
            // Rustfmt keeps a list with a trailing comma vertical. The call layout would keep that comma on one row.
            // A line comment after the comma already ends its row.
            if prev == Kind::Punct(b',') && !noted && matches!(kind, Kind::Punct(b')' | b']' | b'}')) {
                return false;
            }
            // A line end is layout. Only a gap within a row can differ.
            let differs = if row {
                false
            } else if gap {
                matches!(kind, Kind::Punct(b',' | b';'))
                    || prev_operand && matches!(kind, Kind::Punct(b'.' | b':' | b'?'))
                    || run == (b':', 2)
                    || !after_operand && run.1 == 1 && matches!(prev, Kind::Punct(b'-' | b'*' | b'&' | b'!'))
            } else {
                prev_operand && matches!(kind, Kind::Punct(b) if binary(b) || b == b'{')
                    || record && prev == Kind::Punct(b'{') && kind != Kind::Punct(b'}')
                    || run == (b':', 1) && !punctuation(kind)
                    || !punctuation(kind)
                        && !matches!(
                            kind,
                            Kind::Punct(b')' | b']' | b'}') | Kind::Lifetime | Kind::RawLifetime
                        )
                        && (matches!(prev, Kind::Punct(b',' | b';'))
                            || after_operand && (binary(run.0) || run.1 == 2 && prev == Kind::Punct(b'=')))
            };
            found |= differs;
        }
        if punctuation(kind) {
            if gap || !last.is_some_and(|(k, _)| punctuation(k)) {
                after_operand = last.is_some_and(|(_, o)| o);
                run = (bytes[0], 0);
            }
            run.1 += 1;
        } else {
            run = (0, 0);
        }
        if kind == Kind::Punct(b'{') {
            record = last.is_some_and(|(_, o)| o);
        }
        last = Some((kind, operand));
        (gap, row, noted, wide) = (false, false, false, false);
    }
    found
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

/// Give each metavariable a name of the same width. Reject repetitions, nested definitions and name collisions.
/// Restore the dollar signs only in identifiers. A literal can contain the same text.
pub(super) fn expansion(
    body: SyntaxNode<'_>,
    edition: Edition,
    format: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
) -> Option<Vec<u8>> {
    let text = body.text();
    let mut input = text.to_vec();
    let mut names = BTreeSet::new();
    let mut tokens = lex(text, edition);
    while let Some(token) = tokens.next() {
        if token.kind == Kind::Punct(b'$') {
            let name = tokens.next()?;
            if !matches!(name.kind, Kind::Ident | Kind::Keyword) || token.range.end != name.range.start {
                return None;
            }
            names.insert(&text[name.range]);
            input[token.range.start] = b'z';
        } else if matches!(token.kind, Kind::Ident | Kind::Keyword)
            && matches!(&text[token.range], b"macro" | b"macro_rules")
        {
            // A nested definition would start another block parse.
            return None;
        }
    }
    let substitute = |word: &[u8]| word.strip_prefix(b"z").is_some_and(|name| names.contains(name));
    // Rustfmt also checks for a name collision in a literal or comment.
    if text
        .split(|&b| b.is_ascii() && !b.is_ascii_alphanumeric() && b != b'_')
        .any(substitute)
    {
        return None;
    }
    let output = format(&input)?;
    let mut restored = input;
    restored.clone_from(&output);
    for t in lex(&output, edition) {
        if t.kind == Kind::Ident && substitute(&output[t.range.clone()]) {
            restored[t.range.start] = b'$';
        }
    }
    same_gaps(body, &restored, edition).then_some(restored)
}

/// Rustfmt reads a tracing argument such as `?value` as a type with a `?` bound. A borrow has the same width and parses as an expression.
/// Return the group with each such `?` replaced by `&`, and the position of each replacement among the `&` tokens.
pub(super) fn sigils(text: &[u8], edition: Edition) -> (Cow<'_, [u8]>, Vec<usize>) {
    let tokens: Vec<_> = lex(text, edition).filter(|t| !trivia(t.kind)).collect();
    let (mut depth, mut amps, mut found) = (0usize, 0, Vec::new());
    for (i, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Punct(b'(' | b'[' | b'{') => depth += 1,
            Kind::Punct(b')' | b']' | b'}') => depth = depth.saturating_sub(1),
            Kind::Punct(b'&') => amps += 1,
            Kind::Punct(b'?') if depth == 1 && i > 0 && matches!(tokens[i - 1].kind, Kind::Punct(b'(' | b',')) => {
                let path = tokens[i + 1..]
                    .iter()
                    .take_while(|t| matches!(t.kind, Kind::Ident | Kind::Punct(b':')))
                    .count();
                if path > 0
                    && tokens[i + 1].range.start == token.range.end
                    && tokens
                        .get(i + 1 + path)
                        .is_some_and(|t| matches!(t.kind, Kind::Punct(b',' | b')')))
                {
                    found.push((token.range.start, amps));
                    amps += 1;
                }
            }
            _ => {}
        }
    }
    if found.is_empty() {
        return (Cow::Borrowed(text), found.into_iter().map(|(_, n)| n).collect());
    }
    let mut out = text.to_vec();
    for &(at, _) in &found {
        out[at] = b'&';
    }
    (Cow::Owned(out), found.into_iter().map(|(_, n)| n).collect())
}

/// Give back each `?` that `sigils` replaced.
pub(super) fn restore_sigils<'a>(layout: &'a [u8], ordinals: &[usize], edition: Edition) -> Cow<'a, [u8]> {
    if ordinals.is_empty() {
        return Cow::Borrowed(layout);
    }
    let mut out = layout.to_vec();
    let amps = lex(layout, edition).filter(|t| t.kind == Kind::Punct(b'&'));
    for (n, token) in amps.enumerate() {
        if ordinals.contains(&n) {
            out[token.range.start] = b'?';
        }
    }
    Cow::Owned(out)
}
