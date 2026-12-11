//! Layout and ordering of use declarations from the tokens of a parsed item.

use alloc::vec::Vec;
use core::{cmp::Ordering, ops::Range, str};
use rsc_syntax::{Element, Kind, NodeKind, SyntaxNode};

use crate::StyleEdition;
use crate::output::Output;

pub(super) struct Import<'s> {
    visibility: &'s [u8],
    path: Path<'s>,
}

struct Path<'s> {
    absolute: bool,
    names: Vec<&'s str>,
    group: Option<Vec<Path<'s>>>,
    alias: Option<&'s str>,
}

impl<'s> Import<'s> {
    pub(super) fn read(node: SyntaxNode<'s>, source: &'s [u8], style: StyleEdition) -> Result<Self, Range<usize>> {
        let mut children = node.children();
        let mut visibility = &[][..];
        loop {
            match children.next() {
                Some(Element::Node(n)) if n.kind() == NodeKind::Visibility => visibility = n.text(),
                Some(Element::Token(Kind::Whitespace, _)) => {}
                Some(Element::Token(Kind::Keyword, span)) if &source[span.clone()] == b"use" => break,
                _ => return Err(node.range()),
            }
        }
        let mut tokens = Vec::new();
        for child in children {
            match child {
                Element::Token(Kind::Whitespace, _) => {}
                Element::Token(Kind::Ident | Kind::Keyword | Kind::RawIdent | Kind::Punct(_), span) => {
                    let Ok(text) = str::from_utf8(&source[span.clone()]) else {
                        return Err(span);
                    };
                    tokens.push(text);
                }
                Element::Token(_, span) => return Err(span),
                Element::Node(n) => return Err(n.range()),
            }
        }
        let mut remaining = tokens.as_slice();
        Path::read(&mut remaining, style, 0)
            .filter(|_| remaining == [";"])
            .map(|path| Self { visibility, path })
            .ok_or_else(|| node.range())
    }

    pub(super) fn order(&self, other: &Self, style: StyleEdition) -> Ordering {
        self.path.order(&other.path, style)
    }

    pub(super) fn write(&self, out: &mut Output<'_>, depth: usize) {
        out.spaces(depth * 4);
        if !self.visibility.is_empty() {
            out.extend_from_slice(self.visibility);
            out.push(b' ');
        }
        out.extend_from_slice(b"use ");
        self.path.write(out, depth);
        out.push(b';');
    }
}

impl<'s> Path<'s> {
    fn read(tokens: &mut &[&'s str], style: StyleEdition, depth: usize) -> Option<Self> {
        // The parser also bounds nested import lists. Keep the layout stack bounded independently.
        if depth > 64 {
            return None;
        }
        let absolute = eat_pair(tokens);
        let mut path = Self {
            absolute,
            names: Vec::new(),
            group: None,
            alias: None,
        };
        loop {
            let (first, rest) = tokens.split_first()?;
            *tokens = rest;
            if *first == "{" {
                let mut list = Vec::new();
                while tokens.first() != Some(&"}") {
                    list.push(Self::read(tokens, style, depth + 1)?);
                    if !eat(tokens, ",") {
                        break;
                    }
                }
                if !eat(tokens, "}") {
                    return None;
                }
                list.sort_by(|a, b| a.order(b, style));
                if list.len() == 1 && list[0].names.first() != Some(&"self") {
                    let one = list.pop()?;
                    if one.absolute {
                        if !path.names.is_empty() {
                            return None;
                        }
                        path.absolute = true;
                    }
                    path.names.extend(one.names);
                    path.alias = one.alias;
                    path.group = one.group;
                } else {
                    path.group = Some(list);
                }
                break;
            }
            if matches!(*first, "," | "}" | ";" | ":" | "as") {
                return None;
            }
            path.names.push(*first);
            if !eat_pair(tokens) {
                if eat(tokens, "as") {
                    let (name, rest) = tokens.split_first()?;
                    path.alias = Some(*name);
                    *tokens = rest;
                }
                break;
            }
        }
        Some(path)
    }

    fn order(&self, other: &Self, style: StyleEdition) -> Ordering {
        for (a, b) in self.names.iter().zip(&other.names) {
            let by_name = name_order(a, b, style);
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
            (None, None) => match (self.alias, other.alias) {
                (Some(a), Some(b)) => name_order(a, b, style),
                (a, b) => a.cmp(&b),
            },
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
            let separators = group.len().saturating_sub(1) * 2;
            // Both launch profiles use at most 98 columns for the flat declaration, including its final two delimiters.
            let flat_width = || column + separators + group.iter().map(Self::path_width).sum::<usize>() + 2;
            if !nested && flat_width() <= 98 {
                for (i, p) in group.iter().enumerate() {
                    if i > 0 {
                        out.extend_from_slice(b", ");
                    }
                    p.write(out, depth + 1);
                }
            } else {
                let indent = (depth + 1) * 4;
                let mut previous_packable = false;
                let mut used = indent;
                for path in group {
                    let packable = !nested || path.group.is_none() && path.names.len() == 1 && !path.absolute;
                    let width = path.path_width() + 1; // Include the comma after this path.
                    if previous_packable && packable && used + 1 + width <= 100 {
                        out.push(b' ');
                        used += 1;
                    } else {
                        out.push(b'\n');
                        out.spaces(indent);
                        used = indent;
                    }
                    path.write(out, depth + 1);
                    out.push(b',');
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

fn eat(tokens: &mut &[&str], expected: &str) -> bool {
    if tokens.first() != Some(&expected) {
        return false;
    }
    *tokens = &tokens[1..];
    true
}

fn eat_pair(tokens: &mut &[&str]) -> bool {
    if !tokens.starts_with(&[":", ":"]) {
        return false;
    }
    *tokens = &tokens[2..];
    true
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
