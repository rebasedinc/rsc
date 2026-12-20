//! Compares the token trees visible to macros before and after a format request.

use rsc_syntax::{Doc, Edition, Element, Kind, NodeKind, SyntaxNode, SyntaxTree, lex};
use std::iter::Peekable;

#[path = "../crates/rsc-fmt/src/observable.rs"]
mod observable;

pub(crate) fn preserved(before: &SyntaxTree<'_>, after: &SyntaxTree<'_>, edition: Edition) -> bool {
    let mut old = groups(before).into_iter().peekable();
    let mut new = groups(after).into_iter().peekable();
    loop {
        match (old.next(), new.next()) {
            (None, None) => return true,
            (Some((left, a)), Some((right, b))) if a == b => {
                if !tokens(left, edition).eq(tokens(right, edition))
                    && (!a || import_groups(left, &mut old, edition) != import_groups(right, &mut new, edition))
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

/// Compare moved import attributes by token spelling and punctuation spacing. The tree check tests each binding.
fn import_groups<'a>(
    first: &'a [u8],
    groups: &mut Peekable<impl Iterator<Item = (&'a [u8], bool)>>,
    edition: Edition,
) -> Vec<Vec<(&'a [u8], bool)>> {
    let following = std::iter::from_fn(|| groups.next_if(|(_, import)| *import).map(|(text, _)| text));
    let mut keys: Vec<_> = std::iter::once(first)
        .chain(following)
        .map(|group| {
            tokens(group, edition)
                .map(|(_, text, joint)| (text, joint))
                .collect::<Vec<_>>()
        })
        .collect();
    keys.sort_unstable();
    keys
}

fn attributed_import(node: SyntaxNode<'_>, source: &[u8]) -> bool {
    let mut attributed = false;
    for child in node.children() {
        match child {
            Element::Node(a) if a.kind() == NodeKind::Attribute => attributed = true,
            Element::Node(v) if v.kind() == NodeKind::Visibility => {}
            Element::Token(Kind::Whitespace, _) => {}
            Element::Token(Kind::Keyword, r) => return attributed && &source[r] == b"use",
            _ => break,
        }
    }
    false
}

fn groups<'a>(tree: &'a SyntaxTree<'_>) -> Vec<(&'a [u8], bool)> {
    let mut end = 0;
    let mut import_end = 0;
    let rebound = observable::Rebound::read(tree.root(), tree.source());
    let mut groups = Vec::new();
    for node in tree.root().descendants() {
        if node.range().start < end {
            continue;
        }
        let observed = match node.kind() {
            NodeKind::TokenTree => true,
            NodeKind::File => observable::direct(node, rebound),
            NodeKind::Item => node.children().any(
                |e| matches!(e, Element::Node(n) if observable::attribute(n, rebound) || observable::function_body(n, rebound)),
            ),
            _ => observable::fragment(node, rebound),
        };
        if !observed {
            if node.kind() == NodeKind::Item && attributed_import(node, tree.source()) {
                import_end = node.range().end;
            }
            continue;
        }
        end = node.range().end;
        let import = node.range().start < import_end;
        // No macro reads the list of a free derive. Compare the item around that attribute.
        let start = node.range().start;
        match observable::free_derive(node, rebound) {
            Some(close) => {
                let derive = node
                    .child_nodes()
                    .find(|n| n.range().contains(&close))
                    .expect("an attribute holds the list");
                groups.push((&node.text()[..derive.range().start - start], import));
                groups.push((&node.text()[derive.range().end - start..], import));
            }
            None => groups.push((node.text(), import)),
        }
    }
    groups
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
