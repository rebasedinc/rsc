//! Select attribute scopes whose token streams can reach external Rust code.

use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};

pub(super) fn direct(node: SyntaxNode<'_>, rebound: Rebound) -> bool {
    node.children()
        .any(|e| matches!(e, Element::Node(n) if attribute(n, rebound)))
}

pub(super) fn inner(node: SyntaxNode<'_>) -> bool {
    node.kind() == NodeKind::Attribute
        && node
            .children()
            .any(|e| matches!(e, Element::Token(Kind::Punct(b'!'), _)))
}

/// An inner attribute at the start of a function body can observe the signature too.
pub(super) fn function_body(node: SyntaxNode<'_>, rebound: Rebound) -> bool {
    if node.kind() != NodeKind::Block {
        return false;
    }
    for child in node.children() {
        match child {
            Element::Node(n) if n.kind() == NodeKind::Attribute => {
                if inner(n) && attribute(n, rebound) {
                    return true;
                }
            }
            Element::Token(Kind::Punct(b'{') | Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => {}
            _ => break,
        }
    }
    false
}

pub(super) fn fragment(node: SyntaxNode<'_>, rebound: Rebound) -> bool {
    match node.kind() {
        NodeKind::Statement | NodeKind::Parameter | NodeKind::Field | NodeKind::Aggregate | NodeKind::Generics => {
            direct(node, rebound)
        }
        NodeKind::Expression if node.text().starts_with(b"match") => node
            .children()
            .any(|e| matches!(e, Element::Node(n) if inner(n) && attribute(n, rebound))),
        _ => false,
    }
}

/// The derive attribute of an item whose other attributes are inert, in a file that binds `derive` to no other macro.
/// No macro reads its list: the derives that it names receive the item without it. Returns the offset of its closing
/// parenthesis.
pub(super) fn free_derive(item: SyntaxNode<'_>, rebound: Rebound) -> Option<usize> {
    if rebound.derive || item.kind() != NodeKind::Item {
        return None;
    }
    let mut observable = item.child_nodes().filter(|&n| attribute(n, rebound));
    let derive = observable.next().filter(|_| observable.next().is_none())?;
    let mut parts = derive.child_nodes();
    let (path, args) = (parts.next()?, parts.next()?);
    (path.text() == b"derive" && args.kind() == NodeKind::TokenTree && args.text().starts_with(b"("))
        .then(|| args.range().end - 1)
}

/// The macros of the standard prelude that an item of the file binds to another macro. That macro can read tokens
/// that the standard one does not read. A glob import or another file can also bind one, as for rustfmt.
#[derive(Clone, Copy, Default)]
pub(super) struct Rebound {
    /// A `use` item mentions `derive`. Any mention counts.
    pub(super) derive: bool,
    /// A `use` item or a `macro_rules!` definition binds `test` or `bench`.
    pub(super) test: bool,
}

impl Rebound {
    pub(super) fn read(root: SyntaxNode<'_>, source: &[u8]) -> Self {
        let mut found = Self::default();
        for item in root.descendants().filter(|n| n.kind() == NodeKind::Item) {
            let mut words = item.children().filter_map(|c| match c {
                Element::Token(Kind::Keyword | Kind::Ident, r) => Some(r),
                _ => None,
            });
            let Some(head) = words.next() else { continue };
            if &source[head.clone()] == b"macro_rules" {
                found.test |= words.next().is_some_and(|name| standard_test(&source[name]));
            } else if &source[head.clone()] == b"use" {
                found.derive |= item.text().windows(6).any(|w| w == b"derive");
                // A name before `::` is a path segment, and a name before `as` gets another name.
                let mut tokens = item
                    .tokens()
                    .filter(|(kind, r)| {
                        r.start >= head.end
                            && !matches!(kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_))
                    })
                    .peekable();
                while let Some((_, name)) = tokens.next() {
                    found.test |= standard_test(&source[name])
                        && !tokens
                            .peek()
                            .is_some_and(|(_, next)| matches!(&source[next.clone()], b":" | b"as"));
                }
            }
        }
        found
    }
}

/// The standard `test` and `bench` attributes read the signature of their function and no other token.
fn standard_test(name: &[u8]) -> bool {
    matches!(name, b"test" | b"bench")
}

pub(super) fn attribute(node: SyntaxNode<'_>, rebound: Rebound) -> bool {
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
        // The standard attribute takes no argument.
        let standard = !rebound.test
            && standard_test(path.text())
            && children.all(|e| matches!(e, Element::Token(Kind::Punct(b']') | Kind::Whitespace, _)));
        return !(standard || inert(path.text()));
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
