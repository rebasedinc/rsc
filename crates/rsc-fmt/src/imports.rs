//! Layout and ordering of imports and external crate declarations from the tokens of a parsed item.

use alloc::{boxed::Box, vec::Vec};
use core::{cmp::Ordering, iter::Peekable, ops::Range, str};
use rsc_syntax::{Children, Doc, Edition, Element, Kind, NodeKind, SyntaxNode};

use crate::StyleEdition;
use crate::output::Output;

type ImportResult<T> = Result<T, Range<usize>>;

#[derive(Clone, Copy)]
pub(super) enum ImportKind {
    Use { commented: bool },
    ExternCrate,
}

pub(super) struct Import<'s> {
    prefix: Option<SyntaxNode<'s>>,
    path: Path<'s>,
}

struct Path<'s> {
    absolute: bool,
    commented: bool,
    names: Names<'s>,
    tail: Tail<'s>,
    notes: Option<Box<Comments<'s>>>,
}

/// A use path ends in a binding or a group. Only a binding can have an alias.
enum Tail<'s> {
    Binding(Option<&'s str>),
    Group(Vec<Path<'s>>),
}

/// Standalone comments between names lead the next name. A final run follows the last name.
#[derive(Default)]
struct Comments<'s> {
    before: &'s [u8],
    prefix: &'s [u8],
    post: &'s [u8],
    inline: &'s [u8],
    after: [&'s [u8]; 2],
    extra: &'s [u8],
}

impl<'s> Comments<'s> {
    /// Walk source order once. Sort a group only after its comments have owners.
    fn attach(
        node: SyntaxNode<'s>,
        children: &mut Children<'s>,
        parent: &mut Path<'s>,
        style: StyleEdition,
    ) -> ImportResult<()> {
        let base = node.range().start;
        let Tail::Group(group) = &mut parent.tail else {
            return Err(node.range());
        };
        let mut count = 0;
        let mut named = false;
        let mut newline = false;
        let mut run = None;
        while let Some(child) = children.next() {
            match child {
                Element::Token(Kind::Whitespace, r) => {
                    newline = node.text()[r.start - base..r.end - base].contains(&b'\n');
                    continue;
                }
                Element::Token(Kind::Punct(b'{'), _) => {
                    Self::attach(node, children, group.get_mut(count).ok_or_else(|| node.range())?, style)?;
                    named = true;
                    run = None;
                }
                Element::Token(Kind::Punct(b'}'), _) => return parent.normalize(style, &node.range()),
                Element::Token(Kind::Punct(b','), _) => {
                    count += 1;
                    named = false;
                    run = None;
                }
                Element::Token(kind @ (Kind::LineComment(_) | Kind::BlockComment(_)), r) => {
                    parent.commented = true;
                    let last = count == group.len();
                    let line = matches!(kind, Kind::LineComment(_));
                    let previous = !named
                        && count != 0
                        && (last
                            || line
                                && !newline
                                && run.is_none()
                                && group[count - 1].notes.as_ref().is_none_or(|n| n.inline.is_empty()));
                    let single = group.len() == 1;
                    let path = group
                        .get_mut(count - usize::from(previous))
                        .ok_or_else(|| node.range())?;
                    let notes = path.notes.get_or_insert_with(Box::default);
                    if last && newline && !notes.extra.is_empty() && notes.after[1].is_empty() {
                        run = None;
                    }
                    let start = *run.get_or_insert(r.start);
                    let rows = node.text()[start - base..r.end - base].trim_ascii_end();
                    if !named && !previous {
                        // A standalone block between sorted names must not become the next name's prefix.
                        let tail = &node.text()[r.end - base..];
                        if !line && (single || !tail[..tail.len() - tail.trim_ascii_start().len()].contains(&b'\n')) {
                            let split = rows.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
                            notes.before = rows[..split].trim_ascii_end();
                            notes.prefix = rows[split..].trim_ascii_start();
                        } else {
                            notes.before = rows;
                            notes.prefix = b"";
                        }
                    } else if !notes.inline.is_empty() || last && (newline || !notes.after[1].is_empty()) {
                        // The comma can separate two independent runs. Neither run owns the other.
                        notes.after[usize::from(last)] = rows;
                    } else if line {
                        notes.inline = node.text()[r.start - base..r.end - base].trim_ascii_end();
                        run = None;
                    } else if last {
                        notes.extra = rows;
                    } else {
                        notes.post = rows;
                    }
                }
                _ => {
                    named = true;
                    run = None;
                }
            }
            newline = false;
        }
        Err(node.range())
    }

    fn flat(&self) -> bool {
        self.inline.is_empty()
            && self.after.iter().all(|r| r.is_empty())
            && self.before.is_empty()
            && !self.post.contains(&b'\n')
            && !self.extra.contains(&b'\n')
    }

    fn write(rows: &[u8], out: &mut Output<'_>, indent: usize) {
        if !rows.is_empty() {
            for row in rows.split(|&b| b == b'\n') {
                out.push(b'\n');
                if !row.trim_ascii().is_empty() {
                    out.spaces(indent);
                    out.extend_from_slice(row.trim_ascii());
                }
            }
        }
    }
}

/// A group often contains single names. A path such as `std::fmt` needs no segment buffer either.
enum Names<'s> {
    Single(&'s str),
    Pair([&'s str; 2]),
    Path(Vec<&'s str>),
}

impl<'s> Names<'s> {
    fn push(&mut self, name: &'s str) {
        match self {
            Self::Path(names) if names.is_empty() => *self = Self::Single(name),
            Self::Path(names) => names.push(name),
            Self::Single(first) => *self = Self::Pair([*first, name]),
            Self::Pair([first, second]) => {
                let mut names = Vec::new();
                names.extend([*first, *second, name]);
                *self = Self::Path(names);
            }
        }
    }
}

impl<'s> core::ops::Deref for Names<'s> {
    type Target = [&'s str];

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Single(name) => core::slice::from_ref(name),
            Self::Pair(pair) => pair,
            Self::Path(names) => names,
        }
    }
}

impl<'s> Import<'s> {
    /// Keep comments inside a compound name or an alias with the ordinary item layout.
    pub(super) fn comments(node: SyntaxNode<'_>) -> Option<bool> {
        if !node.text().contains(&b'/') {
            return Some(false);
        }
        enum Position {
            Open,
            Comma,
            Separator,
            Name,
            AfterName,
        }
        let mut position = Position::Name;
        let mut depth = 0;
        let mut commented = false;
        let base = node.range().start;
        for child in node.children() {
            position = match child {
                Element::Token(Kind::Whitespace, _) => continue,
                Element::Token(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None), r)
                    if depth != 0 && !matches!(position, Position::Separator) =>
                {
                    if node.text()[r.start - base..r.end - base].contains(&b'\n') {
                        return None;
                    }
                    commented = true;
                    if matches!(position, Position::Name) {
                        position = Position::AfterName;
                    }
                    continue;
                }
                Element::Token(Kind::BlockComment(Doc::None), r)
                    if !commented && depth == 0 && node.text()[r.end - base..].trim_ascii() == b";" =>
                {
                    return Some(true);
                }
                Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) => return None,
                Element::Token(Kind::Punct(b','), _) => Position::Comma,
                Element::Token(Kind::Punct(b'}'), _) => {
                    if matches!(position, Position::Open) && commented {
                        return None;
                    }
                    depth -= 1;
                    Position::Name
                }
                _ if matches!(position, Position::AfterName) => return None,
                Element::Token(Kind::Punct(b'{'), _) => {
                    depth += 1;
                    Position::Open
                }
                Element::Token(Kind::Punct(b':'), _) => Position::Separator,
                _ => Position::Name,
            };
        }
        Some(commented)
    }

    pub(super) fn read(
        node: SyntaxNode<'s>,
        source: &'s [u8],
        edition: Edition,
        style: StyleEdition,
        kind: ImportKind,
    ) -> Result<Self, Range<usize>> {
        let mut children = node.children();
        let commented = matches!(kind, ImportKind::Use { commented: true });
        let mut prefix = None;
        loop {
            match children.next() {
                Some(Element::Node(n)) if matches!(n.kind(), NodeKind::Attribute | NodeKind::Visibility) => {
                    prefix = Some(node);
                }
                Some(Element::Token(Kind::Whitespace, _)) => {}
                Some(Element::Token(Kind::Keyword, span)) => match (kind, &source[span]) {
                    (ImportKind::ExternCrate, b"extern") => {}
                    (ImportKind::ExternCrate, b"crate") | (ImportKind::Use { .. }, b"use") => break,
                    _ => return Err(node.range()),
                },
                _ => return Err(node.range()),
            }
        }
        let trailing = commented
            && node
                .text()
                .strip_suffix(b";")
                .is_some_and(|s| s.trim_ascii_end().ends_with(b"*/"));
        let mut notes = commented.then(|| children.clone());
        let mut tokens = children
            .filter_map(|child| match child {
                Element::Token(Kind::Whitespace | Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None), _) => {
                    None
                }
                Element::Token(Kind::Ident | Kind::Keyword | Kind::RawIdent | Kind::Punct(_), span) => {
                    Some(str::from_utf8(&source[span.clone()]).map_err(|_| span))
                }
                Element::Token(_, span) => Some(Err(span)),
                Element::Node(n) => Some(Err(n.range())),
            })
            .peekable();
        let mut path = Path::read(&mut tokens, style, 0, &node.range(), commented && !trailing)?;
        // Rust 2015 resolves a named import from the crate root before sorting.
        if edition == Edition::E2015
            && path
                .names
                .first()
                .is_some_and(|name| !matches!(*name, "*" | "self" | "super" | "crate"))
        {
            path.absolute = false;
        }
        if matches!(kind, ImportKind::ExternCrate) && path.crate_key().is_none() {
            return Err(node.range());
        }
        if let Some(ref mut children) = notes {
            if trailing {
                let Some(Element::Token(_, r)) =
                    children.find(|c| matches!(c, Element::Token(Kind::BlockComment(_), _)))
                else {
                    return Err(node.range());
                };
                path.notes.get_or_insert_with(Box::default).inline = &source[r];
            } else {
                children
                    .find(|c| matches!(c, Element::Token(Kind::Punct(b'{'), _)))
                    .ok_or_else(|| node.range())?;
                Comments::attach(node, children, &mut path, style)?;
            }
        }
        if tokens.next().transpose()? != Some(";") || tokens.next().transpose()?.is_some() {
            return Err(node.range());
        }
        Ok(Self { prefix, path })
    }

    pub(super) fn prefix(&self) -> impl Iterator<Item = SyntaxNode<'s>> {
        self.prefix.into_iter().flat_map(|item| {
            item.children()
                .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)))
                .map_while(|child| match child {
                    Element::Node(n) => Some(n),
                    _ => None,
                })
        })
    }

    pub(super) fn order(&self, other: &Self, style: StyleEdition, kind: ImportKind) -> Ordering {
        if matches!(kind, ImportKind::ExternCrate) {
            return self.path.crate_key().cmp(&other.path.crate_key());
        }
        self.path.order(&other.path, style)
    }

    pub(super) fn write_path(&self, lim: crate::Limits, out: &mut Output<'_>, depth: usize) {
        self.path.write(lim, out, depth);
        out.push(b';');
        if let Some(note) = &self.path.notes {
            out.push(b' ');
            out.extend_from_slice(note.inline);
        }
    }
}

impl<'s> Path<'s> {
    fn read(
        tokens: &mut Peekable<impl Iterator<Item = ImportResult<&'s str>>>,
        style: StyleEdition,
        depth: usize,
        range: &Range<usize>,
        commented: bool,
    ) -> ImportResult<Self> {
        // The parser also bounds nested import lists. Keep the layout stack bounded independently.
        if depth > 64 {
            return Err(range.clone());
        }
        let absolute = separator(tokens, range)?;
        let mut path = Self {
            absolute,
            commented: false,
            names: Names::Path(Vec::new()),
            tail: Tail::Binding(None),
            notes: None,
        };
        loop {
            let first = tokens.next().transpose()?.ok_or_else(|| range.clone())?;
            if first == "{" {
                let mut list = Vec::new();
                while tokens.peek() != Some(&Ok("}")) {
                    list.push(Self::read(tokens, style, depth + 1, range, commented)?);
                    if tokens.next_if_eq(&Ok(",")).is_none() {
                        break;
                    }
                }
                if tokens.next().transpose()? != Some("}") {
                    return Err(range.clone());
                }
                path.tail = Tail::Group(list);
                if !commented {
                    path.normalize(style, range)?;
                }
                break;
            }
            if matches!(first, "," | "}" | ";" | ":" | "as") {
                return Err(range.clone());
            }
            path.names.push(first);
            if !separator(tokens, range)? {
                if tokens.next_if_eq(&Ok("as")).is_some() {
                    path.tail = Tail::Binding(Some(tokens.next().transpose()?.ok_or_else(|| range.clone())?));
                }
                break;
            }
        }
        Ok(path)
    }

    fn normalize(&mut self, style: StyleEdition, range: &Range<usize>) -> ImportResult<()> {
        let Tail::Group(list) = &mut self.tail else {
            return Err(range.clone());
        };
        list.sort_by(|a, b| a.order(b, style));
        if !self.commented && list.len() == 1 && list[0].names.first() != Some(&"self") {
            let one = list.pop().expect("the group has one path");
            if one.absolute {
                if !self.names.is_empty() {
                    return Err(range.clone());
                }
                self.absolute = true;
            }
            if self.names.is_empty() {
                self.names = one.names;
            } else {
                for &name in one.names.iter() {
                    self.names.push(name);
                }
            }
            self.tail = one.tail;
            self.commented = one.commented;
        }
        Ok(())
    }

    // Both supported styles compare crate names lexically, with the original binding before its aliases.
    fn crate_key(&self) -> Option<(&str, Option<&str>)> {
        let Tail::Binding(alias) = self.tail else {
            return None;
        };
        Some((
            self.names.first()?.trim_start_matches("r#"),
            alias.map(|s| s.trim_start_matches("r#")),
        ))
    }

    fn sort_names(&self) -> impl Iterator<Item = &'s str> + '_ {
        // An absolute glob or group has an empty first segment before the separator.
        let root = self.absolute && self.names.first().is_none_or(|&name| name == "*");
        root.then_some("").into_iter().chain(self.names.iter().copied())
    }

    fn order(&self, other: &Self, style: StyleEdition) -> Ordering {
        for (index, (a, b)) in self.sort_names().zip(other.sort_names()).enumerate() {
            // Rustfmt compares the leading double colon as part of the first name.
            let by_name = match (
                index == 0 && self.absolute && !a.is_empty(),
                index == 0 && other.absolute && !b.is_empty(),
            ) {
                (true, false) => name_order("::", b, style),
                (false, true) => name_order(a, "::", style),
                (true, true) => match style {
                    StyleEdition::E2021 => a.cmp(b),
                    StyleEdition::E2024 => version_order(a.as_bytes(), b.as_bytes()),
                },
                (false, false) => name_order(a, b, style),
            };
            if by_name != Ordering::Equal {
                return by_name;
            }
        }
        let by_length = self.names.len().cmp(&other.names.len());
        if by_length != Ordering::Equal {
            return match by_length {
                Ordering::Less if matches!(self.tail, Tail::Group(_)) => Ordering::Greater,
                Ordering::Greater if matches!(other.tail, Tail::Group(_)) => Ordering::Less,
                order => order,
            };
        }
        match (&self.tail, &other.tail) {
            (Tail::Group(a), Tail::Group(b)) => {
                for (x, y) in a.iter().zip(b) {
                    let ord = x.order(y, style);
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                a.len().cmp(&b.len())
            }
            (Tail::Group(_), _) => Ordering::Greater,
            (_, Tail::Group(_)) => Ordering::Less,
            _ => Ordering::Equal,
        }
    }

    fn write(&self, lim: crate::Limits, out: &mut Output<'_>, depth: usize) {
        let notes = self.notes.as_deref();
        if let Some(prefix) = notes.map(|n| n.prefix).filter(|p| !p.is_empty()) {
            out.extend_from_slice(prefix);
            out.push(b' ');
        }
        if self.absolute {
            out.extend_from_slice(b"::");
        }
        for (i, name) in self.names.iter().enumerate() {
            if i > 0 {
                out.extend_from_slice(b"::");
            }
            out.extend_from_slice(name.as_bytes());
        }
        if let Tail::Group(group) = &self.tail {
            if !self.names.is_empty() {
                out.extend_from_slice(b"::");
            }
            out.push(b'{');
            let line_start = out.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            let column = out.len() - line_start;
            let nested = group.iter().any(|p| matches!(p.tail, Tail::Group(_)));
            let commented = self.commented;
            let separators = group.len().saturating_sub(1) * 2;
            // Both launch profiles use at most 98 columns for the flat declaration, including its final two delimiters.
            let flat_width = || column + separators + group.iter().map(Self::path_width).sum::<usize>() + 2;
            if !nested
                && (!commented || group.iter().all(|p| p.notes.as_deref().is_none_or(Comments::flat)))
                && flat_width() <= lim.max - 2
            {
                for (i, p) in group.iter().enumerate() {
                    if i > 0 {
                        out.extend_from_slice(b", ");
                    }
                    p.write(lim, out, depth + 1);
                }
            } else {
                let indent = (depth + 1) * 4;
                let mut previous_packable = false;
                let mut wrapped = false;
                let mut used = indent;
                for (i, path) in group.iter().enumerate() {
                    let notes = path.notes.as_deref();
                    if let Some(notes) = notes {
                        Comments::write(notes.before, out, indent);
                    }
                    let packable = !commented
                        && (!nested
                            || matches!(path.tail, Tail::Binding(_)) && path.names.len() == 1 && !path.absolute);
                    // The final comma enters the budget once the names span more than one row.
                    let width = path.path_width() + usize::from(wrapped || i + 1 < group.len());
                    if previous_packable && packable && used + 1 + width < lim.max {
                        out.push(b' ');
                        used += 1;
                    } else {
                        wrapped |= i != 0;
                        out.push(b'\n');
                        out.spaces(indent);
                        used = indent;
                    }
                    path.write(lim, out, depth + 1);
                    out.push(b',');
                    if let Some(notes) = notes {
                        if !notes.inline.is_empty() {
                            out.push(b' ');
                            out.extend_from_slice(notes.inline);
                        }
                        let mut column = indent;
                        if !notes.inline.is_empty() && i + 1 == group.len() && notes.after.iter().any(|r| !r.is_empty())
                        {
                            column = out.iter().rev().take_while(|&&b| b != b'\n').count() - notes.inline.len();
                        }
                        for rows in notes.after {
                            Comments::write(rows, out, column);
                        }
                    }
                    used += width;
                    previous_packable = packable;
                }
                out.push(b'\n');
                out.spaces(depth * 4);
            }
            out.push(b'}');
        } else if let Tail::Binding(Some(alias)) = self.tail {
            out.extend_from_slice(b" as ");
            out.extend_from_slice(alias.as_bytes());
        }
        if let Some(notes) = notes {
            for text in [notes.post, notes.extra] {
                if !text.is_empty() {
                    out.push(b' ');
                    out.extend_from_slice(text);
                }
            }
        }
    }

    fn path_width(&self) -> usize {
        self.names.iter().map(|n| n.len()).sum::<usize>()
            + self.names.len().saturating_sub(1) * 2
            + if let Tail::Binding(Some(alias)) = self.tail {
                alias.len() + 4
            } else {
                0
            }
            + self.notes.as_deref().map_or(0, |n| {
                [n.prefix, n.post, n.extra]
                    .iter()
                    .map(|s| s.len() + usize::from(!s.is_empty()))
                    .sum::<usize>()
            })
            + usize::from(self.absolute) * 2
    }
}

fn separator<'s>(
    tokens: &mut Peekable<impl Iterator<Item = ImportResult<&'s str>>>,
    range: &Range<usize>,
) -> ImportResult<bool> {
    if tokens.next_if_eq(&Ok(":")).is_none() {
        return Ok(false);
    }
    if tokens.next().transpose()? != Some(":") {
        return Err(range.clone());
    }
    Ok(true)
}

fn name_order(a: &str, b: &str, style: StyleEdition) -> Ordering {
    let rank = |name| match name {
        "self" => 0,
        "super" => 1,
        "crate" => 2,
        "*" => 4,
        _ => 3,
    };
    let by_rank = rank(a).cmp(&rank(b));
    if by_rank != Ordering::Equal {
        return by_rank;
    }
    match style {
        StyleEdition::E2021 => old_name_key(a).cmp(&old_name_key(b)),
        StyleEdition::E2024 => version_order(
            a.trim_start_matches("r#").as_bytes(),
            b.trim_start_matches("r#").as_bytes(),
        ),
    }
}

fn old_name_key(s: &str) -> (bool, bool, &str) {
    (
        s.chars().all(|c| c.is_uppercase() || c == '_' || c.is_numeric()),
        s.starts_with(char::is_uppercase),
        s,
    )
}

fn chunk(s: &[u8]) -> (u8, &[u8], &[u8]) {
    let class = |b: u8| {
        if b == b'_' {
            0
        } else if b.is_ascii_digit() {
            2
        } else {
            1
        }
    };
    let kind = class(s[0]);
    let end = if kind == 0 {
        1
    } else {
        s.iter().position(|b| class(*b) != kind).unwrap_or(s.len())
    };
    (kind, &s[..end], &s[end..])
}

fn version_order(mut a: &[u8], mut b: &[u8]) -> Ordering {
    let mut zero_order = Ordering::Equal;
    while !a.is_empty() && !b.is_empty() {
        let (ka, x, rest_a) = chunk(a);
        let (kb, y, rest_b) = chunk(b);
        let order = if ka == 2 && kb == 2 {
            let x_number = &x[x.iter().position(|b| *b != b'0').unwrap_or(x.len())..];
            let y_number = &y[y.iter().position(|b| *b != b'0').unwrap_or(y.len())..];
            if zero_order == Ordering::Equal {
                zero_order = y.len().cmp(&x.len());
            }
            x_number.len().cmp(&y_number.len()).then_with(|| x_number.cmp(y_number))
        } else if ka == 0 || kb == 0 {
            ka.cmp(&kb)
        } else {
            x.cmp(y)
        };
        if order != Ordering::Equal {
            return order;
        }
        a = rest_a;
        b = rest_b;
    }
    a.len().cmp(&b.len()).then(zero_order)
}
