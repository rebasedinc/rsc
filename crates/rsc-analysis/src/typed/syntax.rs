//! Small questions to the written tree.

use rsc_syntax::{Element, Kind as Token, NodeKind as N, SyntaxNode};

/// The names of a path, with its only list of generic arguments and the number of names before the list.
pub(super) type Names<'a> = (Vec<&'a str>, Option<(SyntaxNode<'a>, usize)>);

pub(super) fn text(node: SyntaxNode<'_>) -> &str {
    str::from_utf8(node.text()).unwrap_or_default()
}

/// The direct tokens of a node without white space and comments.
pub(super) fn words(node: SyntaxNode<'_>) -> impl Iterator<Item = (Token, &str)> {
    node.children().filter_map(move |c| match c {
        Element::Token(Token::Whitespace | Token::LineComment(_) | Token::BlockComment(_), _) | Element::Node(_) => {
            None
        }
        Element::Token(kind, range) => Some((kind, str::from_utf8(node.source().get(range)?).ok()?)),
    })
}

pub(super) fn has(node: SyntaxNode<'_>, word: &str) -> bool {
    words(node).any(|(_, w)| w == word)
}

pub(super) fn child(node: SyntaxNode<'_>, kind: N) -> Option<SyntaxNode<'_>> {
    node.child_nodes().find(|c| c.kind() == kind)
}

pub(super) fn macro_name(item: SyntaxNode<'_>) -> Option<&str> {
    let mut tokens = words(item);
    let (_, "macro" | "macro_rules") = tokens.next()? else {
        return None;
    };
    tokens.find_map(|(kind, name)| matches!(kind, Token::Ident | Token::RawIdent).then_some(name))
}

/// Whether a path names this item of the standard library, which stands after the name of its crate.
pub(super) fn library(whole: &str, path: &str) -> bool {
    ["core::", "std::"].iter().any(|c| whole.strip_prefix(c) == Some(path))
}

/// The value of a constant or a static.
pub(super) fn initial(item: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let valued = (has(item, "const") || has(item, "static")) && !has(item, "fn") && has(item, "=");
    item.child_nodes().last().filter(|_| valued)
}

/// A path with `<T as Trait>` or a leading `::` has no names here.
pub(super) fn spelled(path: SyntaxNode<'_>) -> Option<Names<'_>> {
    let (mut names, mut arguments, mut separated) = (Vec::new(), None, true);
    for c in path.children() {
        match c {
            Element::Token(Token::Whitespace | Token::LineComment(_) | Token::BlockComment(_), _) => {}
            Element::Token(Token::Ident | Token::RawIdent | Token::Keyword, range) if separated => {
                names.push(str::from_utf8(path.source().get(range)?).ok()?);
                separated = false;
            }
            Element::Token(Token::Punct(b':'), _) if !names.is_empty() => separated = true,
            Element::Node(g) if g.kind() == N::Generics && arguments.is_none() && !names.is_empty() => {
                arguments = Some((g, names.len()));
            }
            _ => return None,
        }
    }
    (!names.is_empty()).then_some((names, arguments))
}

/// The bounds that the generic parameters and the `where` clause of an item state: each path after the name of a
/// parameter or after a bounded type, up to the next `,`, with that name or type.
#[must_use]
pub fn bounds(item: SyntaxNode<'_>) -> Vec<(&str, SyntaxNode<'_>)> {
    let mut found = Vec::new();
    for (list, kind) in [
        (child(item, N::Generics), N::TypeParameter),
        (child(item, N::Where), N::Type),
    ] {
        let mut current = None;
        for c in list.iter().flat_map(|l| l.children()) {
            match c {
                Element::Node(n) if n.kind() == kind => current = Some(text(n)),
                Element::Node(n) if n.kind() == N::Path => found.extend(current.map(|name| (name, n))),
                Element::Node(_) | Element::Token(Token::Punct(b','), _) => current = None,
                Element::Token(..) => {}
            }
        }
    }
    found
}

/// The path of the trait of a binary operator.
#[must_use]
pub fn operation(sign: &str) -> Option<&'static str> {
    Some(match sign {
        "+" => "ops::Add",
        "-" => "ops::Sub",
        "*" => "ops::Mul",
        "/" => "ops::Div",
        "%" => "ops::Rem",
        "&" => "ops::BitAnd",
        "|" => "ops::BitOr",
        "^" => "ops::BitXor",
        "<<" => "ops::Shl",
        ">>" => "ops::Shr",
        "==" | "!=" => "cmp::PartialEq",
        "<" | "<=" | ">" | ">=" => "cmp::PartialOrd",
        _ => return None,
    })
}
