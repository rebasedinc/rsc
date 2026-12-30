//! The arguments of a macro as expressions.

use alloc::vec::Vec;
use core::ops::Range;

use crate::Kind;
use crate::parser::{Fragments, fragments, stream::Fragment};
use crate::tree::{NodeKind as N, Record, SyntaxNode, SyntaxTree, Table};

/// How many macro calls can stand in the arguments of each other.
const DEPTH: usize = 32;

/// What the group of a macro holds.
#[derive(Clone, Copy)]
enum Input<'r> {
    /// Expressions.
    Values,
    /// This number of expressions, then a format string and its arguments.
    Format(usize),
    /// An expression, then a pattern with an optional guard.
    Matches,
    /// Expressions between other tokens.
    Any,
    /// An expression at each of these ranges.
    Known(&'r [Range<usize>]),
}

impl Input<'_> {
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
        if let Self::Known(ranges) = self {
            p.arguments(ranges);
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
    /// There, each of `arguments` that is one expression gets an [`N::Argument`]. These ranges have different starts and
    /// their order. A result of this function stays the same.
    #[must_use]
    pub fn open(self, standard: impl Fn(&[u8]) -> bool, arguments: &[Range<usize>]) -> Self {
        self.opened(&By {
            cursor: usize::MAX,
            standard: &standard,
            arguments,
        })
    }

    /// The same, where the group of any macro at `cursor` also holds each expression in it. A person still writes this
    /// group, so its other tokens can be anything.
    #[must_use]
    pub fn open_at(self, cursor: usize, standard: impl Fn(&[u8]) -> bool) -> Self {
        self.opened(&By {
            cursor,
            standard: &standard,
            arguments: &[],
        })
    }

    fn opened(mut self, by: &By<'_>) -> Self {
        // Only a token tree can receive new nodes. Keep the original tables for ordinary expressions.
        if !self.opened && self.tables.nodes.iter().any(|n| n.kind == N::TokenTree) {
            let mut nodes = Vec::with_capacity(self.tables.nodes.len());
            graft(self.root(), 0, by, DEPTH, &mut nodes);
            nodes.shrink_to_fit();
            self.tables.nodes = Table::new(nodes, false);
        }
        self.opened = true;
        self
    }
}

/// What tells the input of a group.
struct By<'b> {
    cursor: usize,
    standard: &'b dyn Fn(&[u8]) -> bool,
    arguments: &'b [Range<usize>],
}

/// The group of a call of a macro, with the input of a standard one.
fn group<'a>(call: SyntaxNode<'a>, by: &By<'_>) -> Option<(SyntaxNode<'a>, Option<Input<'static>>)> {
    let value = call.kind() == N::Expression;
    if !value && (by.arguments.is_empty() || !matches!(call.kind(), N::Item | N::Type | N::Pattern)) {
        return None;
    }
    let mut parts = call.child_nodes().skip_while(|c| c.kind() == N::Attribute);
    let path = parts.next().filter(|p| p.kind() == N::Path)?.text();
    let crates: [&[u8]; 3] = [b"std::", b"core::", b"alloc::"];
    let path = path.strip_prefix(b"::").unwrap_or(path);
    let name = crates.iter().find_map(|c| path.strip_prefix(*c)).unwrap_or(path);
    let group = parts.next().filter(|g| g.kind() == N::TokenTree)?;
    Some((group, Input::of(name).filter(|_| value && (by.standard)(name))))
}

/// The parts of a group in a tree with the offsets of the file. `None` when the group has other input.
fn parts<'a>(group: SyntaxNode<'a>, input: Input<'_>) -> Option<SyntaxTree<'a>> {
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
fn graft(root: SyntaxNode<'_>, base: u32, by: &By<'_>, depth: usize, nodes: &mut Vec<Record>) {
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
        if let Some((group, input)) = next.take_if(|(g, _): &mut (SyntaxNode<'_>, _)| g.id == node.id) {
            let range = group.range();
            let known = &by.arguments[by.arguments.partition_point(|r| r.start < range.start)..];
            let known = known
                .first()
                .filter(|r| r.end <= range.end)
                .map(|_| Input::Known(known));
            let any = range.contains(&by.cursor).then_some(Input::Any);
            let mut inputs = [input, known, any].into_iter().flatten();
            if let Some(tree) = inputs.find_map(|input| parts(group, input)) {
                for part in tree.root().child_nodes() {
                    graft(part, base + record.first + 1, by, depth - 1, nodes);
                }
                id = record.edge;
            }
        }
        next = group(node, by).or(next);
    }
}
