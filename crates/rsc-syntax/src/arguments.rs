//! The arguments of the macros of the standard prelude as expressions.

use alloc::vec::Vec;

use crate::Kind;
use crate::parser::{Fragments, fragments, stream::Fragment};
use crate::tree::{NodeKind as N, Record, SyntaxNode, SyntaxTree, Table};

/// How many macro calls can stand in the arguments of each other.
const DEPTH: usize = 32;

/// What the group of a macro holds.
#[derive(Clone, Copy)]
enum Input {
    /// Expressions.
    Values,
    /// This number of expressions, then a format string and its arguments.
    Format(usize),
    /// An expression, then a pattern with an optional guard.
    Matches,
    /// Expressions between other tokens.
    Any,
}

impl Input {
    fn of(name: &[u8]) -> Option<Self> {
        Some(match name {
            b"dbg" | b"vec" => Self::Values,
            b"eprint" | b"eprintln" | b"format" | b"format_args" | b"panic" | b"print" | b"println" | b"todo"
            | b"unimplemented" | b"unreachable" => Self::Format(0),
            b"assert" | b"debug_assert" | b"write" | b"writeln" => Self::Format(1),
            b"assert_eq" | b"assert_ne" | b"debug_assert_eq" | b"debug_assert_ne" => Self::Format(2),
            b"matches" => Self::Matches,
            _ => return None,
        })
    }

    /// Read the parts of a group. `None` for other input, also when a token is left.
    fn read(self, p: &mut Fragments<'_, '_>) -> Option<()> {
        let value = |p: &mut Fragments<'_, '_>| p.read(Fragment::Expr).then_some(());
        if let Self::Matches = self {
            value(p)?;
            if !(p.eat(",") && p.read(Fragment::Pat)) {
                return None;
            }
            if p.eat("if") {
                value(p)?;
            }
            p.eat(",");
            return Some(());
        }
        if let Self::Any = self {
            while !p.at_end() {
                if !p.read(Fragment::Expr) {
                    p.bump();
                }
            }
            return Some(());
        }
        for index in 0.. {
            match (self, p.peek()) {
                (_, None) => break,
                // The format string and the name of a named argument stay tokens.
                (Self::Format(at), Some((Kind::Literal(_), _))) if at == index => p.bump(),
                (Self::Format(at), Some((Kind::Ident | Kind::RawIdent, _))) if at < index && p.named() => {
                    p.bump();
                    p.bump();
                    value(p)?;
                }
                _ => value(p)?,
            }
            if !(p.eat(",") || p.eat(";")) {
                break;
            }
        }
        Some(())
    }
}

impl SyntaxTree<'_> {
    /// The same tree, where the group of a call of `println!`, `assert!`, `vec!`, `matches!` or another macro of the
    /// standard prelude holds the nodes of its arguments. A format string and the name of a named argument stay tokens.
    /// A group with other input stays opaque, and so does each group where `standard` denies the name of the macro.
    /// A result of this function stays the same.
    #[must_use]
    pub fn open(self, standard: impl Fn(&[u8]) -> bool) -> Self {
        self.open_at(usize::MAX, standard)
    }

    /// The same, where the group of any macro at `cursor` also holds each expression in it. A person still writes this
    /// group, so its other tokens can be anything.
    #[must_use]
    pub fn open_at(mut self, cursor: usize, standard: impl Fn(&[u8]) -> bool) -> Self {
        if !self.opened {
            let mut nodes = Vec::with_capacity(self.tables.nodes.len());
            graft(self.root(), 0, (cursor, &standard), DEPTH, &mut nodes);
            nodes.shrink_to_fit();
            self.tables.nodes = Table::new(nodes, false);
            self.opened = true;
        }
        self
    }
}

/// Whether a name is that of a standard macro.
type Standard<'s> = &'s dyn Fn(&[u8]) -> bool;

/// The group of a call of a macro, with the input of a standard one.
fn group<'a>(call: SyntaxNode<'a>, standard: Standard<'_>) -> Option<(SyntaxNode<'a>, Option<Input>)> {
    if call.kind() != N::Expression {
        return None;
    }
    let mut parts = call.child_nodes().skip_while(|c| c.kind() == N::Attribute);
    let path = parts.next().filter(|p| p.kind() == N::Path)?.text();
    let crates: [&[u8]; 3] = [b"std::", b"core::", b"alloc::"];
    let path = path.strip_prefix(b"::").unwrap_or(path);
    let name = crates.iter().find_map(|c| path.strip_prefix(*c)).unwrap_or(path);
    let group = parts.next().filter(|g| g.kind() == N::TokenTree)?;
    Some((group, Input::of(name).filter(|_| standard(name))))
}

/// The parts of a group in a tree with the offsets of the file. `None` when the group has other input.
fn parts(group: SyntaxNode<'_>, input: Input) -> Option<SyntaxTree<'_>> {
    let record = group.record();
    let leaves = group
        .tree
        .tables
        .leaves
        .get(record.first as usize..record.end as usize)?;
    let [_, inner @ .., close] = leaves else { return None };
    let source = group.source().get(..close.start as usize)?;
    if group.damaged() {
        return None;
    }
    fragments(source, group.edition(), inner.to_vec(), |p| input.read(p))
}

/// Copy the nodes from `root` on. Its tree starts at token `base` of the file.
fn graft(root: SyntaxNode<'_>, base: u32, by: (usize, Standard<'_>), depth: usize, nodes: &mut Vec<Record>) {
    let end = root.record().edge;
    // Each copy whose last descendant did not come yet, with the end of its original.
    let mut waiting: Vec<(usize, u32)> = Vec::new();
    let mut next = None;
    let mut id = root.id;
    loop {
        while let Some((copy, _)) = waiting.pop_if(|(_, edge)| *edge <= id) {
            nodes[copy].edge = u32::try_from(nodes.len()).unwrap_or(u32::MAX);
        }
        if id >= end {
            return;
        }
        let node = SyntaxNode { tree: root.tree, id };
        let record = node.record();
        waiting.push((nodes.len(), record.edge));
        nodes.push(Record {
            first: record.first + base,
            end: record.end + base,
            ..record
        });
        id += 1;
        if depth == 0 {
            continue;
        }
        if let Some((group, input)) = next.take_if(|(g, _): &mut (SyntaxNode<'_>, Option<Input>)| g.id == node.id) {
            let any = group.range().contains(&by.0).then_some(Input::Any);
            if let Some(tree) = [input, any].into_iter().flatten().find_map(|input| parts(group, input)) {
                for part in tree.root().child_nodes() {
                    graft(part, base + record.first + 1, by, depth - 1, nodes);
                }
                id = record.edge;
            }
        }
        next = group(node, by.1).or(next);
    }
}
