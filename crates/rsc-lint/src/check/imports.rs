//! Read the `use` items of the modules of one file, so that a written path can name the item that it imports.

use std::{collections::BTreeMap, ops::Range};

use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};

use crate::attribute::trivia;

/// One leaf of a `use` tree: its whole path, the range of its written segments and the name that it binds.
/// A glob binds `*`. A rename to `_` binds no name.
pub(super) type Leaf<'t> = (Vec<&'t [u8]>, Range<usize>, Option<&'t [u8]>);

/// Each leaf of a `use` item. `self` in a group names the group's own path.
pub(super) fn leaves<'t>(item: SyntaxNode<'t>, source: &'t [u8]) -> Vec<Leaf<'t>> {
    let mut out = Vec::new();
    let mut tokens = item.children().filter_map(|element| match element {
        Element::Token(kind, range) if !trivia(kind) => Some((kind, range)),
        Element::Token(..) | Element::Node(_) => None,
    });
    if tokens.next().is_none_or(|(_, range)| &source[range] != b"use") {
        return out;
    }
    let (mut path, mut groups, mut leaf, mut name, mut alias) =
        (Vec::new(), Vec::new(), None::<Range<usize>>, None, false);
    for (kind, range) in tokens {
        let text = &source[range.clone()];
        match text {
            b"{" => {
                groups.push(path.len());
                leaf = None;
            }
            b"*" => name = Some(&b"*"[..]),
            b"as" => (name, alias) = (None, true),
            b"," | b"}" | b";" => {
                if let Some(written) = leaf.take()
                    && !path.is_empty()
                {
                    out.push((path.clone(), written, name));
                }
                (name, alias) = (None, false);
                if text == b"}" {
                    groups.pop();
                }
                path.truncate(groups.last().copied().unwrap_or(0));
            }
            _ if matches!(kind, Kind::Ident | Kind::RawIdent | Kind::Keyword) => {
                let word = text.strip_prefix(b"r#").unwrap_or(text);
                if std::mem::take(&mut alias) {
                    name = Some(word);
                    continue;
                }
                leaf = Some(leaf.map_or(range.start, |written| written.start)..range.end);
                if text != b"self" || groups.last() != Some(&path.len()) {
                    path.push(word);
                }
                name = path.last().copied();
            }
            _ => {}
        }
    }
    out
}

/// The `use` bindings of the file and of its inline modules, in preorder. A `use` in a function body is not read.
#[derive(Debug, Default)]
pub(super) struct Imports<'t> {
    modules: Vec<Module<'t>>,
    ranges: Vec<Range<usize>>,
}

#[derive(Debug, PartialEq)]
struct Module<'t> {
    parent: Option<usize>,
    name: &'t [u8],
    /// `use super::*` makes the bindings of the parent visible.
    inherits: bool,
    names: BTreeMap<&'t [u8], Vec<&'t [u8]>>,
}

impl<'t> Imports<'t> {
    pub(super) fn read(root: SyntaxNode<'t>, source: &'t [u8]) -> Self {
        let mut imports = Self::default();
        imports.module(root, None, b"", source);
        imports
    }

    // The parser bounds the depth of inline modules.
    fn module(&mut self, body: SyntaxNode<'t>, parent: Option<usize>, name: &'t [u8], source: &'t [u8]) {
        let index = self.modules.len();
        self.modules.push(Module {
            parent,
            name,
            inherits: false,
            names: BTreeMap::new(),
        });
        self.ranges.push(body.range());
        for item in body.child_nodes().filter(|n| n.kind() == NodeKind::Item) {
            for (path, _, binding) in leaves(item, source) {
                let module = &mut self.modules[index];
                match binding {
                    Some(b"*") => module.inherits |= path == [&b"super"[..]],
                    Some(binding) => {
                        module.names.insert(binding, path);
                    }
                    None => {}
                }
            }
            let mut words = item.children().filter_map(|element| match element {
                Element::Token(kind, range) if !trivia(kind) => Some(&source[range]),
                Element::Token(..) | Element::Node(_) => None,
            });
            if let (Some(b"mod"), Some(inner), Some(b"{")) = (words.next(), words.next(), words.next()) {
                self.module(item, Some(index), inner, source);
            }
        }
    }

    /// Replace the first segment of a written path at `at` with the path of the `use` that binds it.
    pub(super) fn expand(&self, at: usize, words: &mut Vec<&'t [u8]>) {
        let Some(&first) = words.first() else {
            return;
        };
        let mut module = self.ranges.iter().rposition(|range| range.contains(&at));
        while let Some(index) = module {
            let current = &self.modules[index];
            if let Some(path) = current.names.get(first) {
                words.splice(..1, path.iter().copied());
                return;
            }
            module = current.parent.filter(|_| current.inherits);
        }
    }

    /// Whether two revisions bind the same names in the same modules. Offsets do not count.
    pub(super) fn same(&self, other: &Imports<'_>) -> bool {
        self.modules == other.modules
    }
}
