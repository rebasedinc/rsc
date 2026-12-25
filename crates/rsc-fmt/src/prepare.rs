//! The changes of a source that do not depend on the widths of its layout. The layout and its last check read the result.
//! The input and the body of a macro have no such change.

use crate::blocks::newlines;
use crate::{Options, guard};
use alloc::vec::Vec;
use core::iter::repeat_n;
use core::mem::replace;
use rsc_syntax::ast::{Ast, Form, Id, K, NONE, Role, pos};
use rsc_syntax::{Edition, SyntaxTree, parse};

/// The most turns. A turn leaves a change inside another one to the next turn. Only an item in a function of an
/// implementation needs more than two.
const MOST_TURNS: usize = 16;

/// A range of the source and its new text.
type Edit = ((u32, u32), Vec<u8>);

/// The source with the changes that `options` ask for, or nothing when it has them all.
pub(crate) fn prepared(tree: &SyntaxTree<'_>, options: Options) -> Option<Vec<u8>> {
    let mut last: Option<Vec<u8>> = None;
    if options.reorder_impl_items || options.condense_wildcard_suffixes {
        for _ in 0..MOST_TURNS {
            let next = match &last {
                None => turn(tree, options),
                Some(text) => turn(&parse(text, tree.edition()), options),
            };
            let Some(next) = next else { break };
            last = Some(next);
        }
    }
    last
}

fn turn(tree: &SyntaxTree<'_>, options: Options) -> Option<Vec<u8>> {
    let ast = Ast::new(tree)?;
    let mut edits: Vec<Edit> = Vec::new();
    let mut end = u32::MAX;
    for id in (0..pos(ast.nodes.len())).rev() {
        let n = ast.get(id);
        // The parts of a node stand in front of it in this list.
        if n.lo >= end {
            continue;
        }
        if n.kind == K::Mac || ast.attrs(id).iter().any(|a| a.role == Role::Skip) {
            end = n.lo;
            continue;
        }
        edits.extend(match n.kind {
            K::StItem if options.reorder_impl_items && ast.item_of(id).form == Form::Impl => {
                sorted_body(&ast, id, tree.edition())
            }
            K::PatTup | K::PatTupStruct if options.condense_wildcard_suffixes => wildcards(&ast, id),
            _ => None,
        });
    }
    if edits.is_empty() {
        return None;
    }
    edits.sort_unstable_by_key(|((lo, _), _)| *lo);
    let mut out = Vec::with_capacity(ast.src.len() + 64);
    let mut last = 0;
    for ((lo, hi), text) in edits {
        if lo >= last {
            out.extend_from_slice(ast.text(last, lo));
            out.extend_from_slice(&text);
            last = hi;
        }
    }
    out.extend_from_slice(&ast.src[last as usize..]);
    Some(out)
}

/// `condense_wildcard_suffixes`: two or more `_` at the end of a tuple pattern become `..`. Rustfmt also does it with a
/// comment between them, which it loses, and with a second `..`, which is an error.
fn wildcards(ast: &Ast<'_>, id: Id) -> Option<Edit> {
    let first = usize::from(ast.get(id).kind == K::PatTupStruct);
    let fields = &ast.kids(id)[first..];
    let count = fields
        .iter()
        .rev()
        .take_while(|f| ast.get(**f).kind == K::PatWild)
        .count();
    let (front, wild) = fields.split_at(fields.len() - count);
    let [first, .., last] = wild else { return None };
    let at = (ast.get(*first).lo, ast.get(*last).hi);
    let more = front.iter().any(|f| ast.get(*f).kind == K::PatRest);
    (!more && !ast.has_comment(at.0, at.1)).then(|| (at, b"..".to_vec()))
}

/// `visit_impl_items` of rustfmt with `reorder_impl_items`: the items of an implementation in their new order, with a
/// blank row between two of them, except between two types or two constants. Nothing when each item has its place.
///
/// A comment moves with the item behind it, or with the item in front of it in the same row. Rustfmt moves that one too
/// with the item behind it.
fn sorted_body(ast: &Ast<'_>, id: Id, edition: Edition) -> Option<Edit> {
    let inner = ast.attrs(id).iter().rfind(|a| a.inner);
    let start = ast.row_comments(inner.map_or_else(|| ast.item_of(id).open + 1, |a| a.hi));
    let mut end = start;
    let mut items = Vec::with_capacity(ast.kids(id).len());
    for item in ast.kids(id) {
        let lo = replace(&mut end, ast.row_comments(ast.get(*item).hi));
        let text = ast.text(lo, end);
        let code = text.trim_ascii_start();
        let blank = newlines(&text[..text.len() - code.len()]) > 1;
        items.push((order(ast, *item), blank, code));
    }
    let apart = |above: u8, group: u8| above != group || group > 2;
    let blanks = items
        .windows(2)
        .all(|pair| pair[1].1 == apart(pair[0].0.0, pair[1].0.0));
    if blanks && items.is_sorted_by_key(|(order, ..)| *order) {
        return None;
    }
    items.sort_by_key(|(order, ..)| *order);
    let (mut out, mut above) = (Vec::with_capacity((end - start) as usize + 64), None);
    for ((group, _), _, code) in items {
        let blank = above.replace(group).is_some_and(|above| apart(above, group));
        out.extend(repeat_n(b'\n', 1 + usize::from(blank)));
        out.extend_from_slice(code);
    }
    out.push(b'\n');
    // A defect of this rule keeps the order of the source.
    guard::same_tokens(ast.text(start, end), &out, edition).then_some(((start, end), out))
}

/// The group of an item in an implementation, and the name that sorts it in the group.
fn order<'a>(ast: &Ast<'a>, id: Id) -> (u8, &'a [u8]) {
    let it = ast.item_of(id);
    let group = match it.form {
        Form::TypeAlias if it.ty == NONE || ast.get(it.ty).kind != K::TyImpl => 0,
        Form::TypeAlias => 1,
        Form::Const => 2,
        Form::MacroCall => return (3, b""),
        _ => return (4, b""),
    };
    let name = ast.text(it.name.0, it.name.1);
    (group, name.strip_prefix(b"r#").unwrap_or(name))
}
