//! Identify formatting directives from attribute paths and argument groups.

use alloc::vec::Vec;
use rsc_syntax::{Doc, Element, Kind, NodeKind, SyntaxNode};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Skip {
    None,
    Item,
    Scoped,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Target {
    Attribute,
    Macro,
}

#[derive(Clone)]
struct Directive<'s> {
    target: Target,
    name: &'s [u8],
    end: usize,
}

/// The traversal visits a scope before its children. Nested directives expire first.
#[derive(Clone, Default)]
pub(super) struct Directives<'s>(Vec<Directive<'s>>);

impl<'s> Directives<'s> {
    /// A directive can follow the attribute that it protects.
    pub(super) fn enter(&mut self, owner: SyntaxNode<'s>, source: &'s [u8]) -> Result<(), core::ops::Range<usize>> {
        self.expire(owner.range().start);
        for child in owner.children() {
            if let Element::Node(node) = child
                && node.kind() == NodeKind::Attribute
            {
                match skip(node, source) {
                    Skip::Scoped => self.read(node, source, owner.range().end).ok_or_else(|| node.range())?,
                    // The aggregate visits each skipped element at its own attribute.
                    Skip::Item if owner.kind() != NodeKind::Aggregate => return Err(node.range()),
                    Skip::Item | Skip::None => {}
                }
            }
        }
        Ok(())
    }

    fn read(&mut self, node: SyntaxNode<'s>, source: &'s [u8], end: usize) -> Option<()> {
        let mut parts = significant(node);
        let path = parts.find_map(path_text)?;
        let target = match path {
            b"rustfmt::skip::attributes" => Target::Attribute,
            b"rustfmt::skip::macros" => Target::Macro,
            _ => return None,
        };
        let Element::Node(group) = parts.next()? else {
            return None;
        };
        if group.kind() != NodeKind::TokenTree || !matches!(parts.next()?, Element::Token(Kind::Punct(b']'), _)) {
            return None;
        }
        let mut names = significant(group).peekable();
        if !matches!(names.next()?, Element::Token(Kind::Punct(b'('), _)) {
            return None;
        }
        loop {
            let Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, span) = names.next()? else {
                return None;
            };
            self.0.push(Directive {
                target,
                name: &source[span],
                end,
            });
            match names.next()? {
                Element::Token(Kind::Punct(b')'), _) => return Some(()),
                Element::Token(Kind::Punct(b','), _) => {
                    if matches!(names.peek(), Some(Element::Token(Kind::Punct(b')'), _))) {
                        return Some(());
                    }
                }
                _ => return None,
            }
        }
    }

    fn expire(&mut self, at: usize) {
        while self.0.last().is_some_and(|d| d.end <= at) {
            self.0.pop();
        }
    }

    /// The directives around a macro group, for the separate layout of the group. Each one covers the whole group.
    pub(super) fn around(&self) -> Self {
        let covers = |d: &Directive<'s>| Directive {
            end: usize::MAX,
            ..d.clone()
        };
        Self(self.0.iter().map(covers).collect())
    }

    pub(super) fn protects(&mut self, target: Target, node: SyntaxNode<'_>) -> bool {
        if self.0.is_empty() {
            return false;
        }
        self.expire(node.range().start);
        node.children()
            .find_map(path_text)
            .is_some_and(|path| self.0.iter().any(|d| d.target == target && d.name == path))
    }
}

fn path_text(element: Element<'_>) -> Option<&[u8]> {
    match element {
        Element::Node(n) if n.kind() == NodeKind::Path => Some(n.text()),
        _ => None,
    }
}

pub(super) fn skip(node: SyntaxNode<'_>, source: &[u8]) -> Skip {
    if !node.text().starts_with(b"#") {
        return Skip::None;
    }
    let mut parts = significant(node);
    let Some(path) = parts.find_map(|e| match e {
        Element::Node(n) if n.kind() == NodeKind::Path => Some(n),
        _ => None,
    }) else {
        return Skip::None;
    };
    if path.text() == b"cfg_attr" {
        return match parts.next() {
            Some(Element::Node(args)) if args.kind() == NodeKind::TokenTree => conditional(args, source),
            _ => Skip::None,
        };
    }
    let policy = skip_path(significant(path).map(|e| spelling(e, source)));
    if policy == Skip::Item && !matches!(parts.next(), Some(Element::Token(Kind::Punct(b']'), _))) {
        return Skip::Scoped;
    }
    policy
}

fn conditional(mut group: SyntaxNode<'_>, source: &[u8]) -> Skip {
    loop {
        let mut parts = significant(group);
        if !matches!(parts.next(), Some(Element::Token(Kind::Punct(b'('), _)))
            || !parts.any(|e| matches!(e, Element::Token(Kind::Punct(b','), _)))
        {
            return Skip::None;
        }
        let mut attr = parts
            .by_ref()
            .take_while(|e| !matches!(e, Element::Token(Kind::Punct(b',' | b')'), _)));
        let Some(name) = attr.next().map(|e| spelling(e, source)) else {
            return Skip::None;
        };
        if name == b"cfg_attr" {
            let Some(Element::Node(inner)) = attr.next() else {
                return Skip::None;
            };
            if inner.kind() != NodeKind::TokenTree
                || attr.next().is_some()
                || parts.any(|e| !matches!(e, Element::Token(Kind::Punct(b')'), _)))
            {
                return Skip::None;
            }
            group = inner;
            continue;
        }
        let policy = skip_path(core::iter::once(name).chain(attr.by_ref().map(|e| spelling(e, source))));
        attr.for_each(drop);
        return if parts.all(|e| matches!(e, Element::Token(Kind::Punct(b')'), _))) {
            policy
        } else {
            Skip::None
        };
    }
}

fn skip_path<'s>(mut path: impl Iterator<Item = &'s [u8]>) -> Skip {
    match path.next() {
        Some(b"rustfmt_skip") if path.next().is_none() => Skip::Item,
        Some(b"rustfmt") if path.next() == Some(b":") && path.next() == Some(b":") && path.next() == Some(b"skip") => {
            if path.next().is_none() {
                Skip::Item
            } else {
                Skip::Scoped
            }
        }
        _ => Skip::None,
    }
}

fn significant(node: SyntaxNode<'_>) -> impl Iterator<Item = Element<'_>> {
    node.children().filter(|e| {
        !matches!(
            e,
            Element::Token(
                Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None),
                _
            )
        )
    })
}

fn spelling<'s>(element: Element<'s>, source: &'s [u8]) -> &'s [u8] {
    match element {
        Element::Token(_, span) => &source[span],
        Element::Node(node) => node.text(),
    }
}

/// Format paths, literal values, and parenthesized metadata. Other attribute inputs keep their original bytes.
pub(super) fn write_meta(
    lim: crate::Limits,
    node: SyntaxNode<'_>,
    column: usize,
    style: crate::StyleEdition,
    comma: bool,
    free: bool,
    mut write: impl FnMut(&[u8]),
) -> bool {
    let raw = node.text();
    let Some(tail) = raw.strip_prefix(b"#") else {
        return false;
    };
    let (open, tail) = tail
        .strip_prefix(b"!")
        .map_or((b"#[".as_slice(), tail), |rest| (b"#![".as_slice(), rest));
    let Some(body) = tail.trim_ascii_start().strip_prefix(b"[") else {
        return false;
    };
    let prefix = raw.len() - body.len();
    if !raw.iter().any(|b| matches!(b, b'(' | b'=' | b' ' | b'\t' | b'\n')) {
        return false;
    }
    let path = node.children().find_map(|child| match child {
        Element::Node(n) if n.kind() == NodeKind::Path => Some(n.text()),
        _ => None,
    });
    let derive = path == Some(b"derive");
    let mut width = open.len();
    let mut assigned = false;
    let mut overlong = false;
    let mut comments = 0;
    let mut multiline = false;
    let mut trailing_comma = false;
    if metadata(node, prefix, derive, |text, space, depth, _| {
        width += text.len() + usize::from(space);
        if derive && depth != 0 {
            if text.starts_with(b"/") {
                comments += 1;
                multiline |= text.starts_with(b"//") || text.contains(&b'\n');
                return;
            }
            if text != b")" {
                trailing_comma = text == b",";
            }
        }
        // A separate argument needs one indentation level and room for a comma.
        // Style 2024 lets ordinary strings exceed that width. Named values keep their own layout.
        overlong |= depth != 0
            && !assigned
            && column + 4 + text.len() >= lim.max
            && (style == crate::StyleEdition::E2021 || !text.starts_with(b"\""));
        assigned = text == b"=";
    })
    .is_none()
        || overlong
    {
        return false;
    }
    let safety_wrapper = node.children().any(|c| {
        matches!(c, Element::Token(Kind::Keyword, r)
        if &raw[r.start - node.range().start..r.end - node.range().start] == b"unsafe")
    });
    // Measure a derive with the final comma that its vertical layout adds, as rustfmt does.
    let width = width + usize::from(derive && !trailing_comma);
    if derive && (multiline || column + width + 3 > lim.max) {
        // A vertical derive adds a final comma. Keep the source when a macro can read the list or a comment ends it.
        if !trailing_comma && (!free || comments != 0) {
            return false;
        }
        let items = width.saturating_sub(open.len() + b"derive(,)]".len());
        // The list budget charges six columns per comment. The flat width already includes a space.
        let vertical = multiline || column + 4 + items + (COMMENT_COST - 1) * comments > lim.max;
        write(open);
        write_derive(lim, node, prefix, column + 4, vertical, !trailing_comma, write);
        return true;
    }
    let mut groups = Vec::new();
    let limit = lim.max - usize::from(comma);
    if !derive && (column + width > limit || width - open.len() > lim.attr) {
        let mut current: Option<usize> = None;
        let mut offset = open.len();
        let mut item = offset;
        let mut after_comma = false;
        metadata(node, prefix, derive, |text, space, _, _| {
            if let Some(i) = current {
                let group: &mut MetaGroup = &mut groups[i];
                group.multiple |= after_comma && text != b")";
                group.has_child |= text == b"(";
                // A multiline value must fit its first row. A second argument needs a separate line.
                if text.contains(&b'\n') {
                    group.vertical |= group.multiple;
                    group.multiple = true;
                }
            }
            if text == b"(" {
                groups.push(MetaGroup {
                    parent: current,
                    item,
                    open: offset + 1,
                    width: offset + 1,
                    multiple: false,
                    has_child: false,
                    vertical: false,
                });
                current = Some(groups.len() - 1);
            } else if text == b")"
                && let Some(i) = current
            {
                let group = &mut groups[i];
                // A trailing comma stays, but the width limit of a horizontal list does not count it.
                group.width = offset - group.width - usize::from(after_comma);
                group.vertical = group.multiple && (group.vertical || group.width > lim.attr);
                current = group.parent;
                if group.vertical
                    && let Some(p) = current
                {
                    groups[p].vertical = true;
                }
            }
            after_comma = text == b",";
            offset += text.iter().position(|&b| b == b'\n').unwrap_or(text.len()) + usize::from(space);
            if matches!(text, b"(" | b",") {
                item = offset;
            }
        })
        .expect("the metadata passed validation");
        if groups.is_empty() && column + width > lim.max && path != Some(b"doc") {
            return false;
        }
    }

    write(open);
    let mut current: Option<usize> = None;
    let mut next = 0;
    let mut col = column + open.len();
    let mut indent = 0;
    let mut newline = false;
    metadata(node, prefix, derive, |text, space, _, _| {
        let closing = text == b")" && current.is_some_and(|i| groups[i].vertical);
        if closing {
            indent -= 1;
        }
        if newline || closing {
            write(b"\n");
            for _ in 0..indent {
                write(b"    ");
            }
            col = column + indent * 4;
        } else if space {
            write(b" ");
            col += 1;
        }
        write(text);
        col += text.len();
        newline = false;
        if text == b"(" && !groups.is_empty() {
            // Rustfmt takes one column for `]` from the width at each nested list, beside the column of each `)`.
            // It lays out an item of a list with more items at the indentation of a vertical list, with the full
            // row and a comma. The count of nested lists starts again at that item.
            let (mut root, mut levels) = (next, 0);
            let outer = loop {
                match groups[root].parent {
                    Some(parent) if groups[parent].multiple => break Some(parent),
                    Some(parent) => (root, levels) = (parent, levels + 1),
                    None => break None,
                }
            };
            let end = match outer {
                Some(list) if groups[list].vertical => col + 3,
                Some(_) => column + (indent + 1) * 4 + groups[next].open - groups[root].item + 3,
                None => col + 2,
            };
            let group = &mut groups[next];
            group.vertical |= !(safety_wrapper && group.parent.is_none())
                && (group.multiple || !group.has_child)
                && end + group.width + 2 * levels > limit;
            newline = group.vertical;
            indent += usize::from(newline);
            current = Some(next);
            next += 1;
        } else if text == b")"
            && let Some(i) = current
        {
            current = groups[i].parent;
        } else if text == b"," {
            newline = current.is_some_and(|i| groups[i].vertical);
        }
    })
    .expect("the same attribute passed metadata validation");
    true
}

const COMMENT_COST: usize = 6;

/// Keep a short leading comment with its name. A trailing comment follows the name's comma.
fn write_derive(
    lim: crate::Limits,
    node: SyntaxNode<'_>,
    prefix: usize,
    indent: usize,
    vertical: bool,
    add_comma: bool,
    mut write: impl FnMut(&[u8]),
) {
    let raw = node.text();
    let mut newline = false;
    let mut comment_width = 0;
    let mut moved_comma = false;
    let mut pending_comma = false;
    let mut after_comments = 0;
    let mut tokens = node
        .tokens()
        .filter(|(k, _)| !matches!(k, Kind::Whitespace | Kind::BlockComment(_) | Kind::LineComment(_)));
    metadata(node, prefix, true, |text, space, depth, at| {
        if text == b"," && moved_comma {
            moved_comma = false;
            newline = true;
            return;
        }
        if !vertical && text == b"," {
            pending_comma = true;
            return;
        }
        let comment = text.starts_with(b"/");
        let closing = depth == 1 && text == b")";
        let mut separate = false;
        let mut trailing = comment && at < after_comments;
        if comment {
            let after = &raw[at + text.len()..];
            separate = after[..after.len() - after.trim_ascii_start().len()].contains(&b'\n');
            // Advance to the end of the group once, even when several comments precede the same comma.
            if at >= after_comments {
                let start = node.range().start;
                after_comments = tokens
                    .find(|(_, r)| r.start > start + at)
                    .map_or(raw.len(), |(_, r)| r.start - start);
                let before = &raw[..at];
                let prior = before.trim_ascii_end();
                trailing = prior.ends_with(b",")
                    && !before[prior.len()..].contains(&b'\n')
                    && (raw[at..after_comments].contains(&b'\n') || raw.get(after_comments) == Some(&b')'));
                newline &= !trailing;
                separate |= trailing && text.contains(&b'\n');
                if vertical && raw.get(after_comments) == Some(&b',') {
                    write(b",");
                    moved_comma = true;
                }
            }
        }
        if pending_comma && !trailing {
            write(b",");
            pending_comma = false;
        }
        if vertical && !newline && !comment && comment_width > 0 && !closing {
            let name = raw[at..]
                .iter()
                .take_while(|&&b| !matches!(b, b',' | b')' | b'/'))
                .filter(|b| !b.is_ascii_whitespace())
                .count();
            newline = indent + comment_width + COMMENT_COST + name + b", ".len() > lim.max;
        }
        if closing {
            if add_comma {
                write(b",");
            }
            write(b"\n");
        } else if newline {
            write(b"\n");
            write(b"    ");
        } else if space {
            write(b" ");
        }
        write(text);
        newline = depth == 0 && text == b"(" || vertical && (text == b"," || separate);
        comment_width = if comment { text.len() } else { 0 };
    })
    .expect("the derive passed metadata validation");
}

struct MetaGroup {
    parent: Option<usize>,
    // The flat offsets of the name and of the first item.
    item: usize,
    open: usize,
    width: usize,
    multiple: bool,
    has_child: bool,
    vertical: bool,
}

/// Each token comes from the parsed attribute. Accept the complete metadata grammar subset before emitting any text.
fn metadata(
    node: SyntaxNode<'_>,
    prefix: usize,
    derive: bool,
    mut visit: impl FnMut(&[u8], bool, usize, usize),
) -> Option<()> {
    let start = node.range().start;
    let raw = node.text();
    let mut tokens = node
        .tokens()
        .filter(|(k, r)| r.start >= start + prefix && *k != Kind::Whitespace);
    let mut previous = &b"["[..];
    let mut name = false;
    let mut value = false;
    let mut depth = 0usize;
    let mut after_comment = false;
    while let Some((kind, r)) = tokens.next() {
        let mut text = &raw[r.start - start..r.end - start];
        // A comment does not replace a derive name or consume its comma.
        if derive
            && depth == 1
            && matches!(kind, Kind::BlockComment(Doc::None) | Kind::LineComment(Doc::None))
            && text.is_ascii()
        {
            visit(text, after_comment || previous != b"(", depth, r.start - start);
            after_comment = true;
            continue;
        }
        let atom = name || value || previous == b")";
        match kind {
            Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Literal(_)
                if matches!(previous, b"[" | b"(" | b"," | b"::" | b"=") =>
            {
                value = matches!(kind, Kind::Literal(_)) || previous == b"=";
                if previous == b"=" && !matches!(kind, Kind::Literal(_)) && !matches!(text, b"true" | b"false") {
                    return None;
                }
                name = !value;
            }
            Kind::Punct(b':') if name || derive && depth == 1 && matches!(previous, b"(" | b",") => {
                let (Kind::Punct(b':'), next) = tokens.next()? else {
                    return None;
                };
                if r.end != next.start {
                    return None;
                }
                text = b"::";
                name = false;
                value = false;
            }
            Kind::Punct(b'(' | b'=') if name => {
                name = false;
                value = false;
            }
            Kind::Punct(b',') if depth != 0 && atom => {
                name = false;
                value = false;
            }
            Kind::Punct(b')') if depth != 0 && (atom || matches!(previous, b"(" | b",")) => {
                name = false;
                value = false;
            }
            Kind::Punct(b']') if depth == 0 && atom => {
                visit(text, false, depth, r.start - start);
                return (r.end == node.range().end).then_some(());
            }
            _ => return None,
        }
        // A named string keeps its internal line breaks, even when its delimiters move.
        if !text.is_ascii()
            || text.contains(&b'\n') && !(depth == 1 && previous == b"=" && matches!(kind, Kind::Literal(_)))
        {
            return None;
        }
        visit(
            text,
            text == b"="
                || previous == b"="
                || previous == b"," && text != b")"
                || after_comment && !matches!(text, b"," | b")"),
            depth,
            r.start - start,
        );
        after_comment = false;
        if text == b"(" {
            depth += 1;
        } else if text == b")" {
            depth -= 1;
        }
        previous = text;
    }
    None
}
