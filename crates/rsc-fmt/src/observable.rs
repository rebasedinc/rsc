//! Select attribute scopes whose token streams can reach external Rust code.

use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};

pub(super) fn attribute(node: SyntaxNode<'_>) -> bool {
    if node.kind() != NodeKind::Attribute || !node.text().starts_with(b"#") {
        return false;
    }
    let mut children = node.children();
    let Some(path) = children.find_map(|e| match e {
        Element::Node(p) if p.kind() == NodeKind::Path => Some(p),
        _ => None,
    }) else {
        return true;
    };
    if path.text() != b"cfg_attr" {
        return !inert(path.text());
    }
    let Some(args) = children.find_map(|e| match e {
        Element::Node(n) if n.kind() == NodeKind::TokenTree => Some(n),
        _ => None,
    }) else {
        return true;
    };
    let start = args.range().start;
    let mut target = false;
    for child in args.children() {
        match child {
            Element::Token(Kind::Punct(b','), _) => target = true,
            Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => {}
            Element::Token(Kind::Punct(b')'), _) => break,
            Element::Token(Kind::Ident | Kind::Keyword, r) if target => {
                if !inert(&args.text()[r.start - start..r.end - start]) {
                    return true;
                }
                target = false;
            }
            Element::Token(Kind::Punct(b':'), _) => return true,
            _ if target => return true,
            _ => {}
        }
    }
    false
}

// These built-in attributes have no procedural macro entry point. Unknown paths retain the full token contract.
fn inert(path: &[u8]) -> bool {
    matches!(
        path,
        b"cfg"
            | b"doc"
            | b"allow"
            | b"warn"
            | b"deny"
            | b"forbid"
            | b"expect"
            | b"no_std"
            | b"no_main"
            | b"feature"
            | b"repr"
            | b"inline"
            | b"cold"
            | b"must_use"
            | b"deprecated"
            | b"path"
    )
}
