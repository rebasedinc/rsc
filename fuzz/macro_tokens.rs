//! Compares the token trees visible to macros before and after a format request.

use rsc_syntax::{Doc, Edition, Kind, NodeKind, SyntaxTree, lex};

pub(crate) fn preserved(before: &SyntaxTree<'_>, after: &SyntaxTree<'_>, edition: Edition) -> bool {
    let mut old = groups(before);
    let mut new = groups(after);
    loop {
        match (old.next(), new.next()) {
            (None, None) => return true,
            (Some(left), Some(right)) if tokens(left, edition).eq(tokens(right, edition)) => {}
            _ => return false,
        }
    }
}

fn groups<'a>(tree: &'a SyntaxTree<'_>) -> impl Iterator<Item = &'a [u8]> {
    let mut end = 0;
    tree.root().descendants().filter_map(move |node| {
        if node.kind() != NodeKind::TokenTree || node.range().start < end {
            return None;
        }
        end = node.range().end;
        Some(node.text())
    })
}

fn tokens(source: &[u8], edition: Edition) -> impl Iterator<Item = (Kind, &[u8], bool)> {
    let mut tokens = lex(source, edition)
        .filter(|t| {
            !matches!(
                t.kind,
                Kind::Whitespace | Kind::BlockComment(Doc::None) | Kind::LineComment(Doc::None)
            )
        })
        .peekable();
    let punctuation =
        |kind| matches!(kind, Kind::Punct(b) if !matches!(b, b'(' | b')' | b'[' | b']' | b'{' | b'}' | b'_'));
    std::iter::from_fn(move || {
        let t = tokens.next()?;
        let joint = punctuation(t.kind)
            && tokens.peek().is_some_and(|n| {
                t.range.end == n.range.start
                    && (punctuation(n.kind) || matches!(n.kind, Kind::Lifetime | Kind::RawLifetime))
            });
        Some((t.kind, &source[t.range], joint))
    })
}
