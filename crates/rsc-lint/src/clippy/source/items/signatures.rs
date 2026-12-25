//! Compare function bounds and explicit receivers. Only direct children separate parameters and predicates.

use super::{BTreeMap, Change, Element, Kind, N, Range, SourceMatch, SyntaxNode, trivia};
use crate::attribute::Attribute;

pub(crate) const INLINE_BOUNDS: &str = "clippy::inline_trait_bounds";
pub(crate) const SPLIT_BOUNDS: &str = "clippy::multiple_bound_locations";
pub(crate) const RECEIVER: &str = "clippy::needless_arbitrary_self_type";

fn parts(node: SyntaxNode<'_>) -> impl Iterator<Item = (Option<SyntaxNode<'_>>, Range<usize>)> {
    node.children().filter_map(|child| match child {
        Element::Node(n) => Some((Some(n), n.range())),
        Element::Token(k, _) if trivia(k) => None,
        Element::Token(_, r) => Some((None, r)),
    })
}

// A parameter can disappear in another build. A new predicate would still refer to its name.
fn conditional(node: SyntaxNode<'_>) -> bool {
    let Some(attr) = Attribute::cast(node, node.source()) else {
        return false;
    };
    let mut guarded = attr.name == b"cfg";
    attr.payloads(node.source(), &mut |payload| guarded |= payload.name == b"cfg");
    guarded
}

pub(super) fn check<'a>(
    item: SyntaxNode<'a>,
    inline: bool,
    split: bool,
    receiver: bool,
    emit: &mut impl FnMut(SourceMatch<'a>),
) {
    let mut params = None;
    let mut first = None;
    let mut clause = None;
    let mut end = None;
    for child in item.children() {
        match child {
            Element::Node(n) => match n.kind() {
                N::Generics => params = Some(n),
                N::Parameter if first.is_none() => first = Some(n),
                N::Type => end = Some(n.range().end),
                N::Where => clause = Some(n),
                N::Block => break,
                _ => {}
            },
            Element::Token(Kind::Punct(b')'), r) => end = Some(r.end),
            _ => {}
        }
    }
    if (inline || split && clause.is_some())
        && let (Some(params), Some(end)) = (params, end)
    {
        bounds(params, clause, end, inline, split, emit);
    }
    if receiver && let Some(hit) = first.and_then(explicit_self) {
        emit(hit);
    }
}

fn bounds<'a>(
    params: SyntaxNode<'a>,
    clause: Option<SyntaxNode<'a>>,
    end: usize,
    inline: bool,
    split: bool,
    emit: &mut impl FnMut(SourceMatch<'a>),
) {
    let src = params.source();
    let mut names = BTreeMap::new();
    let mut edits = Vec::new();
    let mut predicates = String::new();
    let mut safe = true;
    let mut guarded = false;
    let mut list = parts(params).peekable();
    while let Some((part, name)) = list.next() {
        if let Some(attr) = part.filter(|n| n.kind() == N::Attribute) {
            guarded |= inline && conditional(attr);
            continue;
        }
        let conditional = std::mem::take(&mut guarded);
        if !matches!(
            part.map(SyntaxNode::kind),
            Some(N::TypeParameter | N::LifetimeParameter)
        ) {
            continue;
        }
        let Some((_, colon)) = list.next_if(|(_, r)| &src[r.clone()] == b":") else {
            continue;
        };
        // A nested tuple, type argument list or higher-ranked binder occupies one child.
        let mut values = list
            .by_ref()
            .take_while(|(_, r)| !matches!(&src[r.clone()], b"," | b">" | b"="));
        let Some((_, first)) = values.next() else { continue };
        let last = values.last().map_or(first.end, |(_, r)| r.end);
        let ident = &src[name.clone()];
        if split && clause.is_some() {
            names.insert(ident.strip_prefix(b"r#").unwrap_or(ident), name);
        }
        if inline {
            // A trailing plus would remain after the deletion. A comment before the first bound would disappear.
            safe &=
                !conditional && !src[colon.end..first.start].contains(&b'/') && !src[first.start..last].ends_with(b"+");
            if let (Ok(lhs), Ok(rhs)) = (str::from_utf8(ident), str::from_utf8(&src[first.start..last])) {
                if !predicates.is_empty() {
                    predicates.push_str(", ");
                }
                predicates.push_str(lhs);
                predicates.push_str(": ");
                predicates.push_str(rhs);
            } else {
                safe = false;
            }
            edits.push((colon.start..last, String::new()));
        }
    }
    if names.is_empty() && edits.is_empty() {
        return;
    }
    let (at, separator) = clause.map_or((end, " where "), |n| where_bounds(n, &names, emit));
    if !edits.is_empty() {
        let mut hit = SourceMatch::new(INLINE_BOUNDS, params.range(), "inline trait bounds used");
        if safe {
            edits.push((at..at, format!("{separator}{predicates}")));
            hit.change = Change::Multipart(super::super::MACHINE, edits);
            hit = hit.advice("move bounds to a `where` clause");
        }
        emit(hit);
    }
}

// Append before a trailing comma. Match the entire subject of each predicate, including its original spelling.
fn where_bounds<'a>(
    clause: SyntaxNode<'a>,
    names: &BTreeMap<&[u8], Range<usize>>,
    emit: &mut impl FnMut(SourceMatch<'a>),
) -> (usize, &'static str) {
    let src = clause.source();
    let mut children = parts(clause).peekable();
    let mut previous = clause.range().start..clause.range().start;
    let mut separator = " ";
    let mut binder = false;
    while let Some((part, r)) = children.next() {
        match &src[r.clone()] {
            b"," => {
                binder = false;
                continue;
            }
            b":" => {
                separator = ", ";
                if let Some(name) = names.get(&src[previous.clone()])
                    && (binder || children.peek().is_some_and(|(_, next)| &src[next.clone()] != b","))
                {
                    let mut hit =
                        SourceMatch::new(SPLIT_BOUNDS, name.clone(), "bound is defined in more than one place");
                    hit.related = Some((previous, "".into()));
                    emit(hit);
                }
            }
            _ if let Some(n) = part
                && n.kind() == N::Generics =>
            {
                binder = n.child_nodes().next().is_some()
            }
            _ => {}
        }
        previous = r;
    }
    (previous.end, separator)
}

fn explicit_self(param: SyntaxNode<'_>) -> Option<SourceMatch<'_>> {
    let src = param.source();
    let (_, start) = parts(param).find(|(n, _)| n.is_none_or(|node| node.kind() != N::Attribute))?;
    let mut words = param.tokens().filter(|(k, r)| r.start >= start.start && !trivia(*k));
    let mutable = &src[start.clone()] == b"mut";
    let (_, name) = words.nth(usize::from(mutable))?;
    if &src[name.clone()] != b"self" || &src[words.next()?.1] != b":" {
        return None;
    }
    let mut ty = words.peekable();
    let mut prefix = String::new();
    if !mutable && ty.next_if(|(_, r)| &src[r.clone()] == b"&").is_some() {
        prefix.push('&');
        if let Some((_, lt)) = ty.next_if(|(k, _)| matches!(k, Kind::Lifetime | Kind::RawLifetime)) {
            prefix.push_str(str::from_utf8(&src[lt]).ok()?);
            prefix.push(' ');
        }
        if ty.next_if(|(_, r)| &src[r.clone()] == b"mut").is_some() {
            prefix.push_str("mut ");
        }
    }
    let (_, last) = ty.next()?;
    if &src[last.clone()] != b"Self" || ty.next().is_some() {
        return None;
    }
    let mut hit = SourceMatch::new(
        RECEIVER,
        start.start..last.end,
        "the type of the `self` parameter does not need to be arbitrary",
    );
    if !src[name.end..last.end].contains(&b'/') {
        let mut edits = vec![(name.end..last.end, String::new())];
        if !prefix.is_empty() {
            edits.push((start.start..start.start, prefix));
        }
        hit.change = Change::Multipart(super::super::MACHINE, edits);
        hit = hit.advice("remove the type");
    }
    Some(hit)
}
