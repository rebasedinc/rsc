//! The changes of a source that do not depend on the place of a row in its layout. The layout and its last check read the
//! result. The input and the body of a macro have no such change.

use crate::blocks::newlines;
use crate::defs::code_block;
use crate::text::first_line;
use crate::{Cfg, NewlineStyle, Options, guard, layout};
use alloc::vec::Vec;
use core::iter::repeat_n;
use core::mem::replace;
use core::str::from_utf8;
use rsc_syntax::ast::{Ast, Attr, Form, Id, K, NONE, REST, Role, pos};
use rsc_syntax::{Edition, Literal, SyntaxTree, parse};

/// The most turns. A turn leaves a change inside another one to the next turn. Only an item in a function of an
/// implementation needs more than two.
const MOST_TURNS: usize = 16;

/// A range of the source and its new text.
type Edit = ((u32, u32), Vec<u8>);

/// The source with the changes that `options` ask for, or nothing when it has them all.
pub(crate) fn prepared(tree: &SyntaxTree<'_>, options: Options) -> Option<Vec<u8>> {
    let mut last: Option<Vec<u8>> = None;
    if options.reorder_impl_items
        || options.condense_wildcard_suffixes
        || options.normalize_doc_attributes
        || options.format_code_in_doc_comments.is_some()
    {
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
    let (mut end, mut doc_end) = (u32::MAX, u32::MAX);
    for id in (0..pos(ast.nodes.len())).rev() {
        let (n, attrs) = (ast.get(id), ast.attrs(id));
        // The parts of a node stand in front of it in this list.
        if n.lo >= end {
            continue;
        }
        let has = |role| attrs.iter().any(|a| a.role == role);
        if n.kind == K::Mac || has(Role::Skip) {
            end = n.lo;
            continue;
        }
        if has(Role::SkipAttributes) {
            doc_end = n.lo;
        }
        if options.normalize_doc_attributes && n.lo < doc_end {
            edits.extend(attrs.iter().filter_map(|a| doc_comment(&ast, a)));
        }
        if options.format_code_in_doc_comments.is_some() {
            for rows in attrs.chunk_by(|above, a| is_next(&ast, above, a)) {
                code_in(&ast, rows, options, tree.edition(), &mut edits);
            }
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

/// `normalize_doc_attributes`: `#[doc = " a"]` as documentation comments. It stays when a row would have another meaning.
fn doc_comment(ast: &Ast<'_>, a: &Attr) -> Option<Edit> {
    if a.meta == NONE || a.is_unsafe || ast.has_comment(a.lo, a.hi) {
        return None;
    }
    let meta = ast.get(a.meta);
    if meta.flags & REST == 0 || ast.text(meta.a, meta.b) != b"doc" {
        return None;
    }
    let value = ast.get(ast.kid(a.meta, 0));
    let literal = from_utf8(ast.text(value.lo, value.hi)).ok()?;
    let text = [Literal::Str, Literal::RawStr]
        .iter()
        .find_map(|kind| kind.string_value(literal))?;
    let rows = || text.strip_suffix('\n').unwrap_or(&text).split('\n');
    // `////` starts no documentation.
    if text.contains('\r') || !a.inner && rows().any(|row| row.starts_with('/')) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() + 8);
    for row in rows() {
        if !out.is_empty() {
            out.push(b'\n');
        }
        out.extend_from_slice(if a.inner { b"//!" } else { b"///" });
        out.extend_from_slice(row.as_bytes());
    }
    let behind = first_line(&ast.src[a.hi as usize..]);
    if !behind.trim_ascii().is_empty() {
        out.push(b'\n');
    }
    Some(((a.lo, a.hi), out))
}

/// Is `a` the next row of the documentation in `above`?
fn is_next(ast: &Ast<'_>, above: &Attr, a: &Attr) -> bool {
    let is_row = |a: &Attr| a.role == Role::Doc && ast.text(a.lo, a.hi).starts_with(b"//");
    let gap = ast.text(above.hi, a.lo);
    is_row(above) && is_row(a) && above.inner == a.inner && gap.trim_ascii().is_empty() && newlines(gap) == 1
}

/// The mark of rustfmt for a hidden row in the code of documentation. The layout reads it as a comment.
const HIDDEN: &[u8] = b"//#### ";

/// `format_code_in_doc_comments`: the layout of the Rust code in rows of documentation. Code without a layout keeps its
/// rows, and so does the code in the documentation of that code.
fn code_in(ast: &Ast<'_>, rows: &[Attr], options: Options, edition: Edition, edits: &mut Vec<Edit>) {
    let Some(width) = options.format_code_in_doc_comments else {
        return;
    };
    let options = Options {
        width,
        wrap_comments: false,
        format_code_in_doc_comments: None,
        newline_style: NewlineStyle::Unix,
        ..options
    };
    let text = |a: &Attr| {
        let text = ast.text(a.lo + 3, a.hi);
        text.strip_prefix(b" ").unwrap_or(text)
    };
    let mut fences = (0..rows.len()).filter(|i| text(&rows[*i]).starts_with(b"```"));
    while let (Some(open), Some(close)) = (fences.next(), fences.next()) {
        let code = &rows[open + 1..close];
        if !text(&rows[open])[3..].split(|b| *b == b',').all(is_rust) {
            continue;
        }
        let mut old = Vec::new();
        for a in code {
            let row = text(a);
            if matches!(row.trim_ascii(), [b'#'] | [b'#', b' ', ..]) {
                old.extend_from_slice(HIDDEN);
            }
            old.extend_from_slice(row);
            old.push(b'\n');
        }
        let new = code_block(&old, Cfg::new(options), |text| {
            let found = layout(parse(text, edition), options, true).ok()?;
            found.kept.is_empty().then(|| found.text.into_owned())
        });
        let Some(new) = new.filter(|new| !new.is_empty() && *new != old.trim_ascii_end()) else {
            continue;
        };
        let (first, last) = (code[0], code[code.len() - 1]);
        let mut out = Vec::with_capacity(new.len() + 8 * code.len());
        for row in new.split(|b| *b == b'\n') {
            if !out.is_empty() {
                out.push(b'\n');
            }
            out.extend_from_slice(ast.text(first.lo, first.lo + 3));
            let row = row.trim_ascii_start().strip_prefix(HIDDEN).unwrap_or(row);
            if !row.is_empty() {
                out.push(b' ');
                out.extend_from_slice(row);
            }
        }
        edits.push(((first.lo, last.hi), out));
    }
}

/// `CodeBlockAttribute`: does rustfmt format a code block with this word behind its fence?
fn is_rust(word: &[u8]) -> bool {
    matches!(
        word.trim_ascii(),
        b"" | b"rust" | b"should_panic" | b"no_run" | b"edition2015" | b"edition2018" | b"edition2021"
    )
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
