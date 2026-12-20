//! Select attribute scopes whose token streams can reach external Rust code.

use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};

pub(super) fn direct(node: SyntaxNode<'_>) -> bool {
    node.children().any(|e| matches!(e, Element::Node(n) if attribute(n)))
}

pub(super) fn inner(node: SyntaxNode<'_>) -> bool {
    node.kind() == NodeKind::Attribute
        && node
            .children()
            .any(|e| matches!(e, Element::Token(Kind::Punct(b'!'), _)))
}

/// An inner attribute at the start of a function body can observe the signature too.
pub(super) fn function_body(node: SyntaxNode<'_>) -> bool {
    if node.kind() != NodeKind::Block {
        return false;
    }
    for child in node.children() {
        match child {
            Element::Node(n) if n.kind() == NodeKind::Attribute => {
                if inner(n) && attribute(n) {
                    return true;
                }
            }
            Element::Token(Kind::Punct(b'{') | Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => {}
            _ => break,
        }
    }
    false
}

pub(super) fn fragment(node: SyntaxNode<'_>) -> bool {
    match node.kind() {
        NodeKind::Statement | NodeKind::Parameter | NodeKind::Field | NodeKind::Aggregate | NodeKind::Generics => {
            direct(node)
        }
        NodeKind::Expression if node.text().starts_with(b"match") => node
            .children()
            .any(|e| matches!(e, Element::Node(n) if inner(n) && attribute(n))),
        _ => false,
    }
}

/// The derive attribute of an item whose other attributes are inert. No macro reads its list: the derives that it
/// names receive the item without it. Returns the offset of its closing parenthesis.
pub(super) fn free_derive(item: SyntaxNode<'_>) -> Option<usize> {
    if item.kind() != NodeKind::Item {
        return None;
    }
    let mut observable = item.child_nodes().filter(|&n| attribute(n));
    let derive = observable.next().filter(|_| observable.next().is_none())?;
    let mut parts = derive.child_nodes();
    let (path, args) = (parts.next()?, parts.next()?);
    (path.text() == b"derive" && args.kind() == NodeKind::TokenTree && args.text().starts_with(b"("))
        .then(|| args.range().end - 1)
}

/// A `use` item can bind `derive` to another attribute macro, which reads its own list. Any mention counts.
pub(super) fn imports_derive(root: SyntaxNode<'_>, source: &[u8]) -> bool {
    root.descendants().any(|n| {
        n.kind() == NodeKind::Item
            && n.children()
                .any(|c| matches!(c, Element::Token(Kind::Keyword, r) if &source[r.clone()] == b"use"))
            && n.text().windows(6).any(|w| w == b"derive")
    })
}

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

// These built-in attributes have no procedural macro entry point, and an import cannot shadow them. `test`, `derive`
// and `global_allocator` are macros of the standard prelude, so an import can replace them. Unknown paths retain the
// full token contract.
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
            | b"track_caller"
            | b"macro_export"
            | b"macro_use"
            | b"windows_subsystem"
            | b"cold"
            | b"must_use"
            | b"deprecated"
            | b"path"
            | b"target_feature"
            | b"no_mangle"
            | b"export_name"
            | b"link"
            | b"link_name"
            | b"link_section"
            | b"link_ordinal"
            | b"no_link"
            | b"used"
            | b"non_exhaustive"
            | b"automatically_derived"
            | b"ignore"
            | b"should_panic"
            | b"panic_handler"
            | b"no_builtins"
            | b"instruction_set"
            | b"debugger_visualizer"
            | b"collapse_debuginfo"
            | b"recursion_limit"
            | b"type_length_limit"
            | b"crate_name"
            | b"crate_type"
            | b"no_implicit_prelude"
            | b"proc_macro"
            | b"proc_macro_derive"
            | b"proc_macro_attribute"
    )
}
