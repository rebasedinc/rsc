//! Layout and ordering of use declarations from the tokens of a parsed item.

use alloc::{boxed::Box, vec::Vec};
use core::{cmp::Ordering, iter::Peekable, ops::Range, str};
use rsc_syntax::{Doc, Element, Kind, NodeKind, SyntaxNode};

use crate::StyleEdition;
use crate::output::Output;

type ImportResult<T> = Result<T, Range<usize>>;

pub(super) struct Import<'s> {
    prefix: Option<SyntaxNode<'s>>,
    path: Path<'s>,
}

struct Path<'s> {
    absolute: bool,
    commented: bool,
    names: Names<'s>,
    group: Option<Vec<Path<'s>>>,
    alias: Option<&'s str>,
}

/// Standalone comments between names lead the next name. A final run follows the last name.
#[derive(Default)]
struct Comments<'s> {
    before: &'s [u8],
    inline: &'s [u8],
    after: &'s [u8],
}

impl<'s> Comments<'s> {
    /// Each comma ends one name. Borrow consecutive standalone comments as one slice.
    fn attach(node: SyntaxNode<'s>, group: &mut [Path<'s>]) -> ImportResult<()> {
        let base = node.range().start;
        let mut count = 0;
        let mut newline = false;
        let mut run = None;
        for child in node.children() {
            match child {
                Element::Token(Kind::Whitespace, r) => {
                    newline = node.text()[r.start - base..r.end - base].contains(&b'\n');
                    continue;
                }
                Element::Token(Kind::LineComment(_), r) => {
                    let last = count == group.len();
                    let index = count
                        .checked_sub(usize::from(!newline || last))
                        .ok_or_else(|| node.range())?;
                    let path = group.get_mut(index).ok_or_else(|| node.range())?;
                    let Names::Single(_, notes) = &mut path.names else {
                        return Err(node.range());
                    };
                    let notes = notes.get_or_insert_with(Box::default);
                    if newline {
                        let start = *run.get_or_insert(r.start);
                        let rows = &node.text()[start - base..r.end - base];
                        if last {
                            notes.after = rows;
                        } else {
                            notes.before = rows;
                        }
                    } else {
                        notes.inline = node.text()[r.start - base..r.end - base].trim_ascii_end();
                    }
                }
                Element::Token(Kind::Punct(b','), _) => {
                    count += 1;
                    run = None;
                }
                _ => {}
            }
            newline = false;
        }
        Ok(())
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
    Single(&'s str, Option<Box<Comments<'s>>>),
    Pair([&'s str; 2]),
    Path(Vec<&'s str>),
}

impl<'s> Names<'s> {
    fn push(&mut self, name: &'s str) {
        match self {
            Self::Path(names) if names.is_empty() => *self = Self::Single(name, None),
            Self::Path(names) => names.push(name),
            Self::Single(first, notes) => {
                debug_assert!(notes.is_none());
                *self = Self::Pair([*first, name]);
            }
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
            Self::Single(name, _) => core::slice::from_ref(name),
            Self::Pair(pair) => pair,
            Self::Path(names) => names,
        }
    }
}

impl<'s> Import<'s> {
    /// The ordinary layout still owns nested groups and comments within a path.
    pub(super) fn comments(node: SyntaxNode<'_>) -> Option<bool> {
        if !node.text().contains(&b'/') {
            return Some(false);
        }
        let mut group = false;
        let mut names = 0;
        let mut expects_name = false;
        let mut newline = false;
        let mut commented = false;
        let mut simple = true;
        for child in node.children() {
            match child {
                Element::Token(Kind::Whitespace, r) => {
                    let base = node.range().start;
                    newline = node.text()[r.start - base..r.end - base].contains(&b'\n');
                    continue;
                }
                Element::Token(Kind::LineComment(Doc::None), _) if group && expects_name && (newline || names > 0) => {
                    commented = true
                }
                Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) => return None,
                Element::Token(Kind::Punct(b'{'), _) if !group => {
                    group = true;
                    expects_name = true;
                }
                Element::Token(Kind::Punct(b'}'), _) => group = false,
                Element::Token(Kind::Punct(b','), _) if group => expects_name = true,
                Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, _) if group && expects_name => {
                    names += 1;
                    expects_name = false;
                }
                _ if group => simple = false,
                _ => {}
            }
            newline = false;
        }
        // A slash in a leading attribute does not restrict the path grammar.
        (!commented || simple && names > 1).then_some(commented)
    }

    pub(super) fn read(
        node: SyntaxNode<'s>,
        source: &'s [u8],
        style: StyleEdition,
        commented: bool,
    ) -> Result<Self, Range<usize>> {
        let mut children = node.children();
        let mut prefix = None;
        loop {
            match children.next() {
                Some(Element::Node(n)) if matches!(n.kind(), NodeKind::Attribute | NodeKind::Visibility) => {
                    prefix = Some(node);
                }
                Some(Element::Token(Kind::Whitespace, _)) => {}
                Some(Element::Token(Kind::Keyword, span)) if &source[span.clone()] == b"use" => break,
                _ => return Err(node.range()),
            }
        }
        let mut tokens = children
            .filter_map(|child| match child {
                Element::Token(Kind::Whitespace | Kind::LineComment(Doc::None), _) => None,
                Element::Token(Kind::Ident | Kind::Keyword | Kind::RawIdent | Kind::Punct(_), span) => {
                    Some(str::from_utf8(&source[span.clone()]).map_err(|_| span))
                }
                Element::Token(_, span) => Some(Err(span)),
                Element::Node(n) => Some(Err(n.range())),
            })
            .peekable();
        let path = Path::read(&mut tokens, style, 0, &node.range(), commented.then_some(node))?;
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

    pub(super) fn order(&self, other: &Self, style: StyleEdition) -> Ordering {
        self.path.order(&other.path, style)
    }

    pub(super) fn write_path(&self, out: &mut Output<'_>, depth: usize) {
        self.path.write(out, depth);
    }
}

impl<'s> Path<'s> {
    fn read(
        tokens: &mut Peekable<impl Iterator<Item = ImportResult<&'s str>>>,
        style: StyleEdition,
        depth: usize,
        range: &Range<usize>,
        comments: Option<SyntaxNode<'s>>,
    ) -> ImportResult<Self> {
        // The parser also bounds nested import lists. Keep the layout stack bounded independently.
        if depth > 64 {
            return Err(range.clone());
        }
        let absolute = separator(tokens, range)?;
        let mut path = Self {
            absolute,
            commented: comments.is_some(),
            names: Names::Path(Vec::new()),
            group: None,
            alias: None,
        };
        loop {
            let first = tokens.next().transpose()?.ok_or_else(|| range.clone())?;
            if first == "{" {
                let mut list = Vec::new();
                while tokens.peek() != Some(&Ok("}")) {
                    list.push(Self::read(tokens, style, depth + 1, range, None)?);
                    if tokens.next_if_eq(&Ok(",")).is_none() {
                        break;
                    }
                }
                if tokens.next().transpose()? != Some("}") {
                    return Err(range.clone());
                }
                if let Some(node) = comments {
                    Comments::attach(node, &mut list)?;
                }
                list.sort_by(|a, b| a.order(b, style));
                if list.len() == 1 && list[0].names.first() != Some(&"self") {
                    let one = list.pop().expect("the group has one path");
                    if one.absolute {
                        if !path.names.is_empty() {
                            return Err(range.clone());
                        }
                        path.absolute = true;
                    }
                    if path.names.is_empty() {
                        path.names = one.names;
                    } else {
                        for &name in one.names.iter() {
                            path.names.push(name);
                        }
                    }
                    path.alias = one.alias;
                    path.group = one.group;
                } else {
                    path.group = Some(list);
                }
                break;
            }
            if matches!(first, "," | "}" | ";" | ":" | "as") {
                return Err(range.clone());
            }
            path.names.push(first);
            if !separator(tokens, range)? {
                if tokens.next_if_eq(&Ok("as")).is_some() {
                    path.alias = Some(tokens.next().transpose()?.ok_or_else(|| range.clone())?);
                }
                break;
            }
        }
        Ok(path)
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
                Ordering::Less if self.group.is_some() => Ordering::Greater,
                Ordering::Greater if other.group.is_some() => Ordering::Less,
                order => order,
            };
        }
        match (&self.group, &other.group) {
            (Some(a), Some(b)) => {
                for (x, y) in a.iter().zip(b) {
                    let ord = x.order(y, style);
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
                a.len().cmp(&b.len())
            }
            (Some(_), None) => Ordering::Greater,
            (None, Some(_)) => Ordering::Less,
            (None, None) => Ordering::Equal,
        }
    }

    fn write(&self, out: &mut Output<'_>, depth: usize) {
        if self.absolute {
            out.extend_from_slice(b"::");
        }
        for (i, name) in self.names.iter().enumerate() {
            if i > 0 {
                out.extend_from_slice(b"::");
            }
            out.extend_from_slice(name.as_bytes());
        }
        if let Some(group) = &self.group {
            if !self.names.is_empty() {
                out.extend_from_slice(b"::");
            }
            out.push(b'{');
            let line_start = out.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
            let column = out.len() - line_start;
            let nested = group.iter().any(|p| p.group.is_some());
            let commented = self.commented;
            let separators = group.len().saturating_sub(1) * 2;
            // Both launch profiles use at most 98 columns for the flat declaration, including its final two delimiters.
            let flat_width = || column + separators + group.iter().map(Self::path_width).sum::<usize>() + 2;
            if !commented && !nested && flat_width() <= 98 {
                for (i, p) in group.iter().enumerate() {
                    if i > 0 {
                        out.extend_from_slice(b", ");
                    }
                    p.write(out, depth + 1);
                }
            } else {
                let indent = (depth + 1) * 4;
                let mut previous_packable = false;
                let mut wrapped = false;
                let mut used = indent;
                for (i, path) in group.iter().enumerate() {
                    let notes = match &path.names {
                        Names::Single(_, notes) => notes.as_deref(),
                        _ => None,
                    };
                    if let Some(notes) = notes {
                        Comments::write(notes.before, out, indent);
                    }
                    let packable =
                        !commented && (!nested || path.group.is_none() && path.names.len() == 1 && !path.absolute);
                    // The final comma enters the budget once the names span more than one row.
                    let width = path.path_width() + usize::from(wrapped || i + 1 < group.len());
                    if previous_packable && packable && used + 1 + width < 100 {
                        out.push(b' ');
                        used += 1;
                    } else {
                        wrapped |= i != 0;
                        out.push(b'\n');
                        out.spaces(indent);
                        used = indent;
                    }
                    path.write(out, depth + 1);
                    out.push(b',');
                    if let Some(notes) = notes {
                        if !notes.inline.is_empty() {
                            out.push(b' ');
                            out.extend_from_slice(notes.inline);
                        }
                        Comments::write(notes.after, out, indent);
                    }
                    used += width;
                    previous_packable = packable;
                }
                out.push(b'\n');
                out.spaces(depth * 4);
            }
            out.push(b'}');
        }
        if let Some(alias) = self.alias {
            out.extend_from_slice(b" as ");
            out.extend_from_slice(alias.as_bytes());
        }
    }

    fn path_width(&self) -> usize {
        self.names.iter().map(|n| n.len()).sum::<usize>()
            + self.names.len().saturating_sub(1) * 2
            + self.alias.map_or(0, |a| a.len() + 4)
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
