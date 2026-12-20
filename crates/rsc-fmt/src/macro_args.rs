//! Read comma-separated macro arguments whose boundary whitespace can change without affecting their tokens.

use alloc::vec::Vec;
use rsc_syntax::{Doc, Element, Kind, Literal, NodeKind, SyntaxNode};

pub(super) struct Row<'s> {
    pub(super) indent: Option<usize>,
    pub(super) text: &'s [u8],
    pub(super) comment: &'s [u8],
}

/// Only a single record argument owns the indentation of its field comments.
fn record(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    if !node.text().starts_with(b"(") || !node.text().contains(&b'/') {
        return None;
    }
    let mut parts = node
        .children()
        .skip(1)
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
    let Element::Token(Kind::Ident | Kind::RawIdent, _) = parts.next()? else {
        return None;
    };
    let Element::Node(fields) = parts.next()? else {
        return None;
    };
    (fields.text().starts_with(b"{") && matches!(parts.next(), Some(Element::Token(Kind::Punct(b')'), _))))
        .then_some(fields)
}

/// Return each row of a macro group and its indentation. Lines inside a literal or doc comment keep their prefix.
pub(super) fn rows(node: SyntaxNode<'_>) -> impl Iterator<Item = Row<'_>> {
    let mut start = node.range().start;
    let mut comments = record(node)
        .into_iter()
        .flat_map(|fields| fields.children())
        .filter_map(|e| match e {
            Element::Token(Kind::LineComment(Doc::None), r) => Some(r.start),
            _ => None,
        })
        .peekable();
    let mut protected = node
        .tokens()
        .filter(|(k, _)| {
            matches!(
                k,
                Kind::Literal(_)
                    | Kind::LineComment(Doc::Inner | Doc::Outer)
                    | Kind::BlockComment(Doc::Inner | Doc::Outer)
            )
        })
        .peekable();
    node.text().split(|&b| b == b'\n').map(move |row| {
        let end = start + row.len();
        while protected.next_if(|(_, r)| r.end <= start).is_some() {}
        let inside = protected.peek().is_some_and(|(_, r)| r.start < start);
        let trimmed = row.trim_ascii_end();
        while protected.next_if(|(_, r)| r.end <= start + trimmed.len()).is_some() {}
        let keep_end = protected.peek().is_some_and(|(_, r)| r.start < end);
        let row = if keep_end { row } else { trimmed };
        let comment = comments
            .next_if(|&at| at < end)
            .filter(|_| !inside && start != node.range().start);
        let (row, comment) = match comment {
            Some(at) => (row[..at - start].trim_ascii_end(), &row[at - start..]),
            None => (row, &[][..]),
        };
        start = end + 1;
        if inside || row.is_empty() {
            return Row {
                indent: None,
                text: row,
                comment,
            };
        }
        let body = row.trim_ascii_start();
        let indent = row[..row.len() - body.len()]
            .iter()
            .map(|&b| if b == b'\t' { 4 } else { 1 })
            .sum();
        Row {
            indent: Some(indent),
            text: body,
            comment,
        }
    })
}

/// Only a separate closing row lets the formatter shift an opaque macro as a block.
pub(super) fn block_group(group: SyntaxNode<'_>) -> bool {
    let text = group.text();
    !text.starts_with(b"{")
        && text.iter().rposition(|&b| b == b'\n').is_some_and(|at| {
            text[at + 1..]
                .trim_ascii()
                .iter()
                .all(|b| matches!(b, b')' | b']' | b'}'))
        })
}

pub(super) struct Shape {
    pub(super) width: usize,
    pub(super) count: usize,
    pub(super) short_values: bool,
    // Rustfmt uses the special layouts of a macro only when each argument is simple.
    pub(super) simple: bool,
    pub(super) wraps_arguments: bool,
    pub(super) alternative_prefix: usize,
    multiline: bool,
}

/// A nested method needs room for the literal on its own row, even in style 2024.
pub(super) fn literals_fit(
    lim: crate::Limits,
    node: SyntaxNode<'_>,
    indent: usize,
    style: crate::StyleEdition,
) -> bool {
    let start = node.range().start;
    let text = node.text();
    node.children().all(|e| match e {
        // Rustfmt keeps a raw string expression even when it exceeds the margin.
        Element::Token(Kind::Literal(Literal::RawStr), _) => true,
        Element::Token(Kind::Literal(_), r) => {
            let literal = &text[r.start - start..r.end - start];
            literal_fits(lim, literal, indent) || crate::chains::continued_string(literal, style)
        }
        Element::Node(group) if group.text().starts_with(b"(") => group.children().all(|item| match item {
            Element::Token(Kind::Literal(_), r) => literal_fits(lim, &text[r.start - start..r.end - start], indent + 4),
            _ => true,
        }),
        _ => true,
    })
}

/// The first row reserves indentation and a comma. Only the last row needs the comma after a newline.
fn literal_fits(lim: crate::Limits, text: &[u8], indent: usize) -> bool {
    let mut rows = text.split(|&b| b == b'\n').peekable();
    let mut prefix = indent;
    while let Some(row) = rows.next() {
        let reserve = usize::from(rows.peek().is_none() || prefix != 0);
        if crate::chains::token_width(row).is_none_or(|width| prefix + width + reserve > lim.max) {
            return false;
        }
        prefix = 0;
    }
    true
}

/// A format macro with one continued string can move the delimiters without changing the literal.
pub(super) fn continued_string(group: SyntaxNode<'_>) -> Option<(&[u8], usize)> {
    let text = group.text();
    if !text.contains(&b'\\') {
        return None;
    }
    let mut children = group
        .children()
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
    let (
        Some(Element::Token(Kind::Punct(b'('), _)),
        Some(Element::Token(Kind::Literal(_), r)),
        Some(Element::Token(Kind::Punct(b')'), _)),
        None,
    ) = (children.next(), children.next(), children.next(), children.next())
    else {
        return None;
    };
    let start = group.range().start;
    let literal = &text[r.start - start..r.end - start];
    let first = literal.iter().position(|&b| b == b'\n')?;
    (literal[..first].is_ascii() && literal[..first].trim_ascii_end().ends_with(b"\\")).then_some((literal, first))
}

/// A line comment needs its line end. Any other line end shows a layout of the source.
pub(super) fn source_rows(group: SyntaxNode<'_>) -> bool {
    let mut after_comment = false;
    group.tokens().any(|(kind, range)| {
        let row = group.source()[range].contains(&b'\n') && !(after_comment && kind == Kind::Whitespace);
        after_comment = matches!(kind, Kind::LineComment(_));
        row
    })
}

/// Whether each token that starts a source row of the group starts at a multiple of four columns. Rows inside a
/// nested brace group keep their spelling, so they do not count.
pub(super) fn indented_rows(group: SyntaxNode<'_>) -> bool {
    let source = group.source();
    let braces: Vec<_> = group
        .descendants()
        .filter(|n| n.kind() == NodeKind::TokenTree && n.text().starts_with(b"{"))
        .map(|n| n.range())
        .collect();
    group.tokens().all(|(kind, range)| {
        let gap = &source[range.clone()];
        kind != Kind::Whitespace
            || !gap.contains(&b'\n')
            || braces.iter().any(|b| b.start < range.start && range.end < b.end)
            || (gap.len() - 1 - gap.iter().rposition(|&b| b == b'\n').unwrap_or(0)) % 4 == 0
    })
}

/// Whether the macro name before the group, with its `!`, is shorter than four columns.
fn short_name(group: SyntaxNode<'_>) -> bool {
    group.source()[..group.range().start]
        .strip_suffix(b"!")
        .is_some_and(|path| {
            let name = path
                .iter()
                .rev()
                .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'_')
                .count();
            name + 1 < 4 && !path[..path.len() - name].ends_with(b"::")
        })
}

pub(super) fn call_group(owner: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    if owner.kind() != NodeKind::Expression {
        return None;
    }
    let mut parts = owner.children();
    let Element::Node(path) = parts.next()? else {
        return None;
    };
    if path.kind() != NodeKind::Path || is_stringify(path.text()) {
        return None;
    }
    parts.find_map(|c| match c {
        Element::Node(n) if n.kind() == NodeKind::TokenTree => Some(n),
        _ => None,
    })
}

/// Split declarations at outer semicolons and empty function bodies. A macro can observe each token inside an item.
pub(super) fn items<'s>(node: SyntaxNode<'s>, mut emit: impl FnMut(&'s [u8])) -> Option<()> {
    let text = node.text();
    let offset = node.range().start;
    let is_function = |start: usize| text[start..].trim_ascii_start().starts_with(b"fn ");
    let mut start = 1;
    let mut function = is_function(start);
    for child in node.children() {
        let range = match child {
            Element::Token(Kind::Punct(b'#' | b'$'), _) => return None,
            Element::Token(Kind::Punct(b';'), r) => r,
            Element::Node(body) if function && body.text() == b"{}" => body.range(),
            _ => continue,
        };
        let end = range.end - offset;
        let part = &text[start..end];
        let item = part.trim_ascii_start();
        if start > 1 && item.len() == part.len()
            || !matches!(
                item.split(u8::is_ascii_whitespace).next()?,
                b"const" | b"static" | b"type" | b"fn"
            )
            || item.contains(&b'\n')
        {
            return None;
        }
        emit(item);
        start = end;
        function = is_function(start);
    }
    (start > 1 && matches!(text[start..].trim_ascii(), b")" | b"}")).then_some(())
}

/// A pattern guard or a fat arrow prevents rustfmt from treating this input as a list of expressions.
pub(super) fn guarded_input(group: SyntaxNode<'_>) -> bool {
    let text = group.text();
    let start = group.range().start;
    let mut operand = false;
    for part in group.children() {
        operand = match part {
            Element::Token(Kind::Whitespace, _) => continue,
            Element::Token(Kind::Punct(b'='), r) if text.get(r.end - start) == Some(&b'>') => return true,
            Element::Token(Kind::Keyword, r) if operand && &text[r.start - start..r.end - start] == b"if" => {
                return true;
            }
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Literal(_), _) | Element::Node(_) => true,
            _ => false,
        };
    }
    false
}

/// A guard or a fat arrow makes a nested macro the indivisible argument of its caller.
pub(super) fn guarded_call(group: SyntaxNode<'_>, source: &[u8]) -> bool {
    let mut parts = group
        .children()
        .filter(|p| !matches!(p, Element::Token(Kind::Whitespace, _)));
    matches!(parts.next(), Some(Element::Token(Kind::Punct(b'('), _)))
        && RuleCall::read(&mut parts, source)
            .is_some_and(|call| call.head.ends_with(b"!(") && guarded_input(call.group))
        && matches!(parts.next(), Some(Element::Token(Kind::Punct(b')'), _)))
}

impl Shape {
    pub(super) fn call(lim: crate::Limits, owner: SyntaxNode<'_>) -> Option<(SyntaxNode<'_>, Self)> {
        let group = call_group(owner)?;
        Some((group, Self::read(lim, group)?))
    }

    pub(super) fn read(lim: crate::Limits, node: SyntaxNode<'_>) -> Option<Self> {
        Self::measure(lim, node).filter(|shape| !shape.multiline)
    }

    pub(super) fn measure(lim: crate::Limits, node: SyntaxNode<'_>) -> Option<Self> {
        Self::with_prefix(lim, node, 0)
    }

    fn with_prefix(lim: crate::Limits, node: SyntaxNode<'_>, prefix: usize) -> Option<Self> {
        let mut width = 2;
        let mut count = 0;
        let mut short_values = true;
        let mut simple = true;
        let mut alternative_prefix = 0;
        let mut separated = false;
        let mut trailing_comma = false;
        let mut multiline = false;
        arguments(lim, node, false, |arg| {
            let columns = crate::chains::token_width(arg.text).unwrap_or(arg.text.len());
            alternative_prefix = alternative_prefix.max(arg.alternative_prefix());
            width += usize::from(arg.separated) + columns + usize::from(arg.comma);
            if let Some(Leading::Inline(comment)) = arg.leading {
                width += comment.len() + 1;
            }
            multiline |= arg.multiline || matches!(arg.leading, Some(Leading::Lines(_))) || arg.trailing.is_some();
            separated |= arg.separated;
            trailing_comma = arg.comma;
            short_values &= arg.simple && arg.text.len() <= 10;
            simple &= arg.simple;
            count += 1;
        })?;
        Some(Self {
            width,
            count,
            short_values,
            simple,
            multiline,
            alternative_prefix,
            wraps_arguments: multiline || separated && prefix + width - 2 - usize::from(trailing_comma) > lim.call,
        })
    }
}

pub(super) enum Leading<'s> {
    Inline(&'s [u8]),
    Lines(&'s [u8]),
}

pub(super) struct Argument<'s> {
    pub(super) text: &'s [u8],
    pub(super) leading: Option<Leading<'s>>,
    pub(super) trailing: Option<&'s [u8]>,
    pub(super) comma: bool,
    pub(super) separated: bool,
    pub(super) bars: &'s [usize],
    pub(super) dots: Option<&'s crate::layout::Stack<usize, 4>>,
    simple: bool,
    multiline: bool,
}

impl Argument<'_> {
    /// The reference checks the byte count before it adds the penultimate operand and final bar.
    pub(super) fn alternative_prefix(&self) -> usize {
        self.bars.iter().nth_back(1).map_or(0, |offset| offset + 3)
    }
}

/// Keep the gap between tokens. Rust ignores padding at the inside edges of parentheses.
pub(super) fn flatten(group: SyntaxNode<'_>, out: &mut Vec<u8>) -> Option<()> {
    let text = group.text();
    let base = group.range().start;
    for (kind, r) in group.tokens() {
        let from = r.start - base;
        let to = r.end - base;
        match kind {
            Kind::LineComment(_) | Kind::BlockComment(_) => return None,
            Kind::Punct(b'!' | b'$' | b'#') => return None,
            Kind::Punct(b'{') if from != 0 => return None,
            Kind::Whitespace => {
                // Keep a broken call or array. Only a gap between two arguments can contract.
                if text[0] == b'('
                    && text[from..to].contains(&b'\n')
                    && (text[from - 1] != b',' || matches!(text[to], b')' | b']'))
                {
                    return None;
                }
                if text[from - 1] != b'(' && text[to] != b')' {
                    out.push(b' ');
                }
            }
            _ if text[from..to].contains(&b'\n') => return None,
            _ => out.extend_from_slice(&text[from..to]),
        }
    }
    Some(())
}

/// An index can select a named or tuple field. A call or an operator needs its own argument row.
fn simple_index(group: SyntaxNode<'_>) -> bool {
    let mut parts = group
        .children()
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
    if !matches!(parts.next(), Some(Element::Token(Kind::Punct(b'['), _))) {
        return false;
    }
    while let Some(Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Literal(_), _)) = parts.next() {
        match parts.next() {
            Some(Element::Token(Kind::Punct(b']'), _)) => return true,
            Some(Element::Token(Kind::Punct(b'.'), _)) => {}
            _ => break,
        }
    }
    false
}

/// Recognize the flat tuple forms supported by the value and type scanners.
fn simple_tuple(lim: crate::Limits, group: SyntaxNode<'_>, types: bool) -> bool {
    group.range().len() <= lim.call + 2
        && group.text().starts_with(b"(")
        && group.children().all(|part| match part {
            Element::Token(Kind::Punct(b'(' | b')' | b',') | Kind::Ident | Kind::Whitespace, _) => true,
            Element::Token(Kind::RawIdent, _) => types,
            Element::Token(Kind::Literal(_), _) => !types,
            _ => false,
        })
}

/// Visit each value with its original comma. Only named field and method dots can lose surrounding spaces.
pub(super) fn arguments(
    lim: crate::Limits,
    node: SyntaxNode<'_>,
    vertical: bool,
    mut emit: impl FnMut(Argument<'_>),
) -> Option<()> {
    let text = node.text();
    let start = node.range().start;
    let mut children = node
        .children()
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
    let Some(Element::Token(Kind::Punct(open @ (b'(' | b'[')), _)) = children.next() else {
        return None;
    };
    let close = if open == b'(' { b')' } else { b']' };
    let mut first = None;
    let mut previous_comma = None;
    let mut argument_name = None;
    let mut leading = None;
    let mut prefix = None;
    let mut trailing = None;
    let mut end = 0;
    let mut need_operand = true;
    // Rust rejects a second comparison without parentheses. Rustfmt then keeps the call unchanged.
    let mut compared = false;
    let mut simple = true;
    let mut literal = None;
    // The end of the last try. A macro reads `?.` as joint punctuation and `? .` as separate punctuation.
    let mut try_end = None;
    let mut compact = Vec::new();
    let mut bars = Vec::new();
    let mut dots = crate::layout::Stack::default();
    let single_line = !text.contains(&b'\n');
    // Width checks never write a continuation. Only a vertical list needs the positions of the dots.
    let track = vertical && text.len() > lim.call;
    let mut chain = track;
    let mut copied = 0;
    while let Some(child) = children.next() {
        match child {
            // Outer documentation belongs to the first argument. An inner attribute cannot attach to it.
            Element::Token(
                kind @ (Kind::LineComment(Doc::None | Doc::Outer)
                | Kind::BlockComment(Doc::None | Doc::Outer)
                | Kind::Punct(b'#')),
                mut r,
            ) if first.is_none() && previous_comma.is_none() => {
                if kind == Kind::Punct(b'#') {
                    let Element::Node(meta) = children.next()? else {
                        return None;
                    };
                    if !meta.text().starts_with(b"[") {
                        return None;
                    }
                    r.end = meta.range().end;
                }
                if text[r.start - start..r.end - start].contains(&b'\n') {
                    return None;
                }
                simple &= matches!(kind, Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None));
                let from = *prefix.get_or_insert(r.start);
                let note = &text[from - start..r.end - start];
                leading = Some(match kind {
                    Kind::BlockComment(Doc::None) if from == r.start => Leading::Inline(note),
                    Kind::LineComment(Doc::None) => Leading::Lines(note.trim_ascii_end()),
                    _ => Leading::Lines(note),
                });
            }
            Element::Token(Kind::LineComment(Doc::None), r)
                if !need_operand
                    && trailing.is_none()
                    && text[r.end - start..]
                        .trim_ascii_start()
                        .strip_prefix(b",")
                        .and_then(|s| s.first())
                        .is_some_and(u8::is_ascii_whitespace) =>
            {
                trailing = Some(&text[r.start - start..r.end - start]);
            }
            Element::Token(Kind::Punct(p), range) if p == close || p == b',' => {
                if let Some(begin) = first.take() {
                    if need_operand {
                        return None;
                    }
                    // The literal owns its internal newlines. Move only its delimiters and separators.
                    let multiline = text[begin - start..end - start].contains(&b'\n');
                    if multiline && literal != Some((begin, end)) {
                        let compact_bars = !bars.is_empty()
                            && !compact.contains(&b'\n')
                            && !text[copied - start..end - start].contains(&b'\n');
                        if compact.is_empty() || copied != end && !compact_bars {
                            return None;
                        }
                    }
                    let value = if compact.is_empty() {
                        &text[begin - start..end - start]
                    } else {
                        compact.extend_from_slice(&text[copied - start..end - start]);
                        compact.as_slice()
                    };
                    // Without a display width a list of alternatives must keep its original breaks.
                    if !bars.is_empty() && crate::chains::token_width(value).is_none() {
                        return None;
                    }
                    emit(Argument {
                        text: value,
                        leading: leading.take(),
                        trailing: trailing.take(),
                        comma: p == b',',
                        // A procedural macro reads a comma before an operator as joint. `stringify!` spacing is unstable.
                        separated: previous_comma.is_some_and(|end| {
                            end < begin || !matches!(text[begin - start], b'-' | b'!' | b'&' | b'*')
                        }),
                        bars: &bars,
                        dots: (chain && compact.is_empty()).then_some(&dots),
                        simple,
                        multiline: multiline && compact.is_empty(),
                    });
                    compact.clear();
                    bars.clear();
                    dots.truncate(0);
                    chain = track;
                } else if p == b',' || leading.is_some() {
                    return None;
                }
                if p == close {
                    return Some(());
                }
                previous_comma = Some(range.end);
                need_operand = true;
                compared = false;
                simple = true;
            }
            // `mut` belongs to the borrow before its operand.
            Element::Token(Kind::Keyword, r) if need_operand && &text[r.start - start..r.end - start] == b"mut" => {
                first.get_or_insert(r.start);
                chain = false;
            }
            Element::Token(kind @ (Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Literal(_)), r)
                if need_operand =>
            {
                if first.is_none() && matches!(kind, Kind::Ident | Kind::RawIdent) {
                    argument_name = Some(r.end);
                }
                if matches!(kind, Kind::Literal(_)) {
                    literal = Some((r.start, r.end));
                }
                first.get_or_insert(r.start);
                end = r.end;
                need_operand = false;
            }
            Element::Token(Kind::Punct(b'.'), dot) if !need_operand => {
                // No row starts inside `?.`. A row can start after `? `, because a line end keeps them apart.
                let after_try = try_end == Some(end);
                if chain && (dot.start == end) != after_try {
                    dots.push(dot.start - first?);
                }
                // Joining a literal to a dot can turn three tokens into a floating-point literal.
                need_operand = true;
                if !after_try
                    && literal.is_none_or(|(_, stop)| stop != end)
                    && (dot.start != end || text.get(dot.end - start).is_some_and(u8::is_ascii_whitespace))
                    && let Some(Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, name)) =
                        children.clone().next()
                {
                    if text[end - start..name.start - start].contains(&b'\n') {
                        return None;
                    }
                    let from = if compact.is_empty() { first? } else { copied };
                    compact.extend_from_slice(&text[from - start..end - start]);
                    compact.push(b'.');
                    copied = name.start;
                }
            }
            Element::Token(Kind::Punct(b'-' | b'!' | b'&' | b'*'), r) if need_operand => {
                first.get_or_insert(r.start);
                chain = false;
            }
            // A cast and a try are simple when their operand is simple. Rustfmt ignores the type of the cast.
            Element::Token(Kind::Punct(b'?'), r) if !need_operand => {
                end = r.end;
                try_end = Some(end);
            }
            Element::Token(Kind::Keyword, r) if !need_operand && &text[r.start - start..r.end - start] == b"as" => {
                chain = false;
                need_operand = true;
            }
            // An expression has no type arguments without `::`. `<=`, `>=`, `<<` and `>>` are one operator.
            Element::Token(Kind::Punct(p @ (b'<' | b'>')), r) if !need_operand => {
                let second = children.clone().next();
                let joint = matches!(&second, Some(Element::Token(Kind::Punct(q), s)) if s.start == r.end && (*q == b'=' || *q == p));
                if joint {
                    children.next();
                }
                if !joint || matches!(second, Some(Element::Token(Kind::Punct(b'='), _))) {
                    if compared {
                        return None;
                    }
                    compared = true;
                }
                chain = false;
                need_operand = true;
                simple = false;
            }
            Element::Token(Kind::Punct(b'+' | b'-' | b'*' | b'/' | b'%'), _) if !need_operand => {
                chain = false;
                need_operand = true;
                simple = false;
            }
            Element::Token(Kind::Punct(b'='), r)
                if !need_operand
                    && argument_name == Some(end)
                    && r.start > end
                    && let Some(Element::Token(Kind::Literal(_) | Kind::Ident | Kind::RawIdent, name)) =
                        children.clone().next()
                    && name.start > r.end
                    && !text[name.start - start..name.end - start].contains(&b'\n') =>
            {
                let from = if compact.is_empty() { first? } else { copied };
                compact.extend_from_slice(&text[from - start..end - start]);
                compact.extend_from_slice(b" = ");
                compact.extend_from_slice(&text[name.start - start..name.end - start]);
                copied = name.end;
                need_operand = true;
                simple = false;
            }
            // A pattern alternative and a bitwise OR both require another operand. Keep the gap around the bar.
            Element::Token(Kind::Punct(b'|'), r) if !need_operand && text.get(r.end - start) != Some(&b'|') => {
                if r.start > end {
                    let from = if compact.is_empty() { first? } else { copied };
                    compact.extend_from_slice(&text[from - start..end - start]);
                    bars.push(compact.len());
                    compact.push(b' ');
                    copied = r.start;
                }
                need_operand = true;
                simple = false;
            }
            Element::Token(Kind::Punct(p @ (b'&' | b'|' | b'=' | b'!')), r) if !need_operand => {
                let next = children.next()?;
                chain = false;
                // A nested invocation stays one operand when its arguments fit the call limit. Count both delimiters.
                if p == b'!'
                    && let Element::Node(group) = next
                    && group.range().len() <= lim.call + 2
                    && group.text().is_ascii()
                {
                    end = group.range().end;
                    simple = false;
                    continue;
                }
                let second = if matches!(p, b'!' | b'=') { b'=' } else { p };
                let adjacent = r.end;
                if !matches!(next, Element::Token(Kind::Punct(b), r) if b == second && r.start == adjacent)
                    || second == b'=' && core::mem::replace(&mut compared, true)
                {
                    return None;
                }
                compared &= second == b'=';
                need_operand = true;
                simple = false;
            }
            // Count a rest pattern in a flat condition. A path on its own row can already exceed the margin.
            Element::Node(group) if !need_operand && single_line && group.text() == b"{ .. }" => {
                end = group.range().end;
                simple = false;
                chain = false;
            }
            Element::Node(group)
                if need_operand
                    && group.text().starts_with(b"(")
                    && group.text().is_ascii()
                    && group.range().len() <= lim.call + 2
                    && !group.text().contains(&b'\n')
                    && (group.text()[1..].trim_ascii_start().starts_with(b"*")
                        || group.text().contains(&b',') && simple_tuple(lim, group, false)) =>
            {
                let range = group.range();
                let begin = *first.get_or_insert(range.start);
                let from = if compact.is_empty() { begin } else { copied };
                compact.extend_from_slice(&text[from - start..range.start - start]);
                flatten(group, &mut compact)?;
                end = range.end;
                copied = end;
                simple = false;
                need_operand = false;
            }
            Element::Node(group)
                if !need_operand
                    && matches!(group.text().first(), Some(b'(' | b'['))
                    && group.text().is_ascii()
                    && !interpolated(group) =>
            {
                // An index or a second application starts a new receiver. Closures have their own layout.
                chain = chain
                    && group.text().starts_with(b"(")
                    && !text[..group.range().start - start].ends_with(b")")
                    && !group.text().contains(&b'|');
                if group.text().contains(&b'\n') {
                    let from = if compact.is_empty() { first? } else { copied };
                    compact.extend_from_slice(&text[from - start..group.range().start - start]);
                    let start_args = compact.len();
                    flatten(group, &mut compact)?;
                    if compact.len() - start_args > lim.call + 2 {
                        return None;
                    }
                    copied = group.range().end;
                }
                end = group.range().end;
                simple &= simple_index(group);
            }
            Element::Token(Kind::Punct(b':'), r) if !need_operand => {
                if !matches!(children.next(), Some(Element::Token(Kind::Punct(b':'), s)) if r.end == s.start) {
                    return None;
                }
                // A simple type argument in a turbofish belongs to the path, including both angle brackets.
                if let Some(Element::Token(Kind::Punct(b'<'), left)) = children.clone().next()
                    && left.start == r.end + 1
                {
                    children.next()?;
                    let mut ty = match children.next()? {
                        Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, r) => r,
                        Element::Node(n) if simple_tuple(lim, n, true) => n.range(),
                        _ => return None,
                    };
                    // A path type such as `Self::Asset` keeps its joint separators.
                    while let Some(Element::Token(Kind::Punct(b':'), first)) = children.clone().next()
                        && first.start == ty.end
                    {
                        children.next();
                        let Element::Token(Kind::Punct(b':'), second) = children.next()? else {
                            return None;
                        };
                        let Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, name) = children.next()?
                        else {
                            return None;
                        };
                        if second.start != first.end || name.start != second.end {
                            return None;
                        }
                        ty.end = name.end;
                    }
                    let Element::Token(Kind::Punct(b'>'), right) = children.next()? else {
                        return None;
                    };
                    if left.end != ty.start || ty.end != right.start {
                        return None;
                    }
                    end = right.end;
                    simple = false;
                    continue;
                }
                if let Some(Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, name)) =
                    children.clone().next()
                    && (r.start > end + 1 || name.start > r.end + 2)
                {
                    let from = if compact.is_empty() { first? } else { copied };
                    compact.extend_from_slice(&text[from - start..end - start]);
                    if end < r.start {
                        compact.push(b' ');
                    }
                    compact.extend_from_slice(b"::");
                    if r.end + 1 < name.start {
                        compact.push(b' ');
                    }
                    copied = name.start;
                }
                simple = false;
                need_operand = true;
            }
            _ => return None,
        }
    }
    None
}

/// A `quote!` interpolation such as `#name` is no expression. Rustfmt keeps the call unchanged.
fn interpolated(group: SyntaxNode<'_>) -> bool {
    group.children().any(|e| match e {
        Element::Token(Kind::Punct(b'#'), _) => true,
        Element::Node(n) => interpolated(n),
        _ => false,
    })
}

#[derive(Clone, Copy)]
pub(super) enum Layout {
    Separate,
    CfgSelect,
    Verbatim,
    Skipped,
    Array,
    Assertion,
    Format(u8),
}

pub(super) fn is_stringify(path: &[u8]) -> bool {
    path.rsplit(|&b| b == b':')
        .next()
        .is_some_and(|s| matches!(s.trim_ascii(), b"stringify" | b"r#stringify"))
}

/// The default styles group short array elements and operands around a format string.
pub(super) fn layout(owner: SyntaxNode<'_>, style: crate::StyleEdition) -> Layout {
    let path = owner.children().find_map(|e| match e {
        Element::Node(n) if n.kind() == rsc_syntax::NodeKind::Path => Some(n.text()),
        _ => None,
    });
    if path == Some(b"cfg_select")
        && owner
            .children()
            .any(|e| matches!(e, Element::Node(n) if n.kind() == NodeKind::TokenTree && n.text().starts_with(b"{")))
    {
        return Layout::CfgSelect;
    }
    path_layout(path.unwrap_or_default(), style)
}

fn path_layout(path: &[u8], style: crate::StyleEdition) -> Layout {
    if is_stringify(path) {
        return Layout::Verbatim;
    }
    match path {
        b"vec" => Layout::Array,
        b"format" | b"format_args" | b"print" | b"println" | b"eprint" | b"eprintln" | b"panic" | b"unreachable"
        | b"debug" | b"error" | b"info" | b"warn" => Layout::Format(0),
        b"trace" if style == crate::StyleEdition::E2024 => Layout::Format(0),
        b"assert" | b"debug_assert" => Layout::Assertion,
        b"write" | b"writeln" => Layout::Format(1),
        b"assert_eq" | b"assert_ne" | b"debug_assert_eq" | b"debug_assert_ne" => Layout::Format(2),
        _ => Layout::Separate,
    }
}

/// Split only at the outer dots and comments. A macro can observe joint punctuation such as `?.`.
fn links(node: SyntaxNode<'_>, receiver: usize) -> impl Iterator<Item = &[u8]> {
    let text = node.text();
    let start = node.range().start;
    let mut from = 1;
    node.children().filter_map(move |child| {
        let Element::Token(Kind::Punct(b'.' | b')') | Kind::LineComment(_), r) = child else {
            return None;
        };
        let to = r.start - start;
        if to < receiver || text[to] == b'.' && text[to - 1] == b'?' {
            return None;
        }
        let link = text[from..to].trim_ascii();
        from = to;
        Some(link)
    })
}

/// The last method can take a closure whose body is a two-argument macro.
/// Keep both arguments and the original comma. Only existing whitespace can become a line break.
pub(super) struct Predicate<'s> {
    suffix: usize,
    pub(super) header: &'s [u8],
    pub(super) first: &'s [u8],
    pub(super) second: &'s [u8],
    pub(super) layout: PredicateLayout,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PredicateLayout {
    Inline,
    Closure,
    Arguments,
}

impl<'s> Predicate<'s> {
    fn read(call: SyntaxNode<'s>) -> Option<Self> {
        let mut parts = call
            .children()
            .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
        let [
            Some(Element::Token(Kind::Punct(b'('), _)),
            Some(Element::Token(Kind::Punct(b'|'), _)),
            Some(Element::Token(Kind::Ident, _)),
            Some(Element::Token(Kind::Punct(b'|'), _)),
            Some(Element::Token(Kind::Ident | Kind::RawIdent, name)),
            Some(Element::Token(Kind::Punct(b'!'), _)),
            Some(Element::Node(group)),
            Some(Element::Token(Kind::Punct(b')'), _)),
            None,
        ] = core::array::from_fn(|_| parts.next())
        else {
            return None;
        };
        let start = call.range().start;
        if is_stringify(&call.text()[name.start - start..name.end - start])
            || !group.text().starts_with(b"(")
            || group.range().end + 1 != call.range().end
            || call.text()[..group.range().start - start].contains(&b'\n')
        {
            return None;
        }
        let text = group.text();
        let mut tokens = group
            .children()
            .skip(1)
            .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
        let Some(Element::Token(Kind::Ident, first)) = tokens.next() else {
            return None;
        };
        let Some(Element::Token(Kind::Punct(b','), comma)) = tokens.next() else {
            return None;
        };
        let offset = group.range().start;
        let tail = &text[comma.end - offset..text.len() - 1];
        let second = tail.trim_ascii();
        if first.end != comma.start
            || second.is_empty()
            || tail.len() == tail.trim_ascii_start().len()
            || !second.is_ascii()
            || second.contains(&b'\n')
            || group
                .tokens()
                .any(|(kind, _)| matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)))
        {
            return None;
        }
        // A guard prevents the macro parser from reading a list. Keep its existing argument rows.
        let guarded = tail.contains(&b'\n')
            && tokens.any(
                |t| matches!(t, Element::Token(Kind::Keyword, r) if &text[r.start - offset..r.end - offset] == b"if"),
            );
        Some(Self {
            suffix: call.text().len() - 1,
            header: &call.text()[1..offset + 1 - start],
            first: &text[first.start - offset..comma.end - offset],
            second,
            layout: if guarded {
                PredicateLayout::Arguments
            } else {
                PredicateLayout::Inline
            },
        })
    }
}

pub(super) enum MethodEnd<'s> {
    Macro(Predicate<'s>),
    Call {
        group: SyntaxNode<'s>,
        closure: bool,
        vertical: bool,
    },
}

/// The last method can take a literal or a callback that ends in a call.
/// Move the argument delimiters only when all arguments retain their original tokens.
fn final_arguments(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<(SyntaxNode<'_>, Shape, bool)> {
    let mut tokens = call
        .children()
        .skip(1)
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
    let group = match tokens.next()? {
        Element::Token(Kind::Literal(_), _) => call,
        Element::Token(Kind::Punct(b'|'), _) => {
            let [
                Some(Element::Token(Kind::Ident, _)),
                Some(Element::Token(Kind::Punct(b'|'), _)),
                Some(Element::Token(Kind::Ident | Kind::Keyword, _)),
                Some(Element::Token(Kind::Punct(b'.'), _)),
                Some(Element::Token(Kind::Ident, _)),
                Some(Element::Node(group)),
            ] = core::array::from_fn(|_| tokens.next())
            else {
                return None;
            };
            if group.range().end + 1 != call.range().end
                || call.text()[..group.range().start - call.range().start].contains(&b'\n')
            {
                return None;
            }
            group
        }
        _ => return None,
    };
    if !matches!(tokens.next(), Some(Element::Token(Kind::Punct(b')'), _))) || !group.text().starts_with(b"(") {
        return None;
    }
    let shape = Shape::read(lim, group)?;
    Some((group, shape, call.range() != group.range()))
}

pub(super) struct MethodChain<'s> {
    end: Option<MethodEnd<'s>>,
    pub(super) separate: bool,
    receiver: usize,
    inline: usize,
    pub(super) indent: bool,
}

/// A method argument can end in a closure whose receiver stays beside its parameters.
/// Only the dots of that receiver may occupy the continuation lines.
fn closure_chain(group: SyntaxNode<'_>) -> bool {
    let mut rows = group.text().split(|&b| b == b'\n');
    let Some(first) = rows.next() else { return false };
    let mut parts = first.split(|&b| b == b'|');
    let Some(prefix) = parts.next() else { return false };
    (prefix.trim_ascii_end().ends_with(b",") || prefix == b"(")
        && parts.next().is_some()
        && parts.next().is_some_and(|body| !body.trim_ascii().is_empty())
        && parts.next().is_none()
        && rows.all(|row| row.trim_ascii_start().starts_with(b"."))
}

impl<'s> MethodChain<'s> {
    /// A chain with several links breaks even on a fresh row when it passes 60 columns.
    pub(super) fn breaks(lim: crate::Limits, group: SyntaxNode<'_>, width: usize) -> bool {
        width > lim.call + 2 + usize::from(group.text()[..group.range().len() - 1].trim_ascii_end().ends_with(b","))
            && Self::plain(group)
            && group
                .children()
                .filter(|c| matches!(c, Element::Token(Kind::Punct(b'.'), _)))
                .nth(1)
                .is_some()
    }

    /// Accept a single receiver followed by fields and calls. Leave other macro grammars opaque.
    pub(super) fn plain(node: SyntaxNode<'_>) -> bool {
        let text = node.text();
        if !matches!(text.first(), Some(b'(' | b'[')) || !text.contains(&b'.') {
            return false;
        }
        let mut parts = node
            .children()
            .skip(1)
            .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
        if !matches!(
            parts.next(),
            Some(Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, _))
        ) {
            return false;
        }
        let mut call = false;
        let mut method = false;
        while let Some(part) = parts.next() {
            match part {
                Element::Token(Kind::Punct(b':'), first) if !method && !call => {
                    if !matches!(parts.next(), Some(Element::Token(Kind::Punct(b':'), second)) if first.end == second.start)
                        || !matches!(
                            parts.next(),
                            Some(Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, _))
                        )
                    {
                        return false;
                    }
                }
                Element::Token(Kind::Punct(b'.'), _) => {
                    if !matches!(
                        parts.next(),
                        Some(Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, _))
                    ) {
                        return false;
                    }
                    call = false;
                    method = true;
                }
                Element::Node(group) if !call && group.text().starts_with(b"(") => {
                    call = true;
                }
                Element::Node(group) if group.text().starts_with(b"[") && !group.text().contains(&b'\n') => {}
                Element::Token(Kind::Punct(b'?'), _) if call => {}
                Element::Token(Kind::Punct(b','), _) if text.starts_with(b"[") => {
                    return method && call && matches!(parts.next(), Some(Element::Token(Kind::Punct(b']'), _)));
                }
                Element::Token(Kind::Punct(b')' | b']'), _) => return method && call,
                _ => return false,
            }
        }
        false
    }

    pub(super) fn read(
        lim: crate::Limits,
        node: SyntaxNode<'s>,
        style: crate::StyleEdition,
        layout: Layout,
        column: usize,
        indent: usize,
        suffix: usize,
    ) -> Option<Self> {
        let text = node.text();
        let value = text.strip_prefix(b"(")?.strip_suffix(b")")?.trim_ascii();
        if !text.contains(&b'\n') || text.contains(&b'$') && node.tokens().any(|(kind, _)| kind == Kind::Punct(b'$')) {
            return None;
        }
        let start = node.range().start;
        let multiline_token = |n: SyntaxNode<'_>| {
            n.tokens()
                .any(|(kind, r)| kind != Kind::Whitespace && text[r.start - start..r.end - start].contains(&b'\n'))
        };
        let body = text[1..].trim_ascii_start();
        let first_break = body
            .iter()
            .position(|&b| b == b'\n')
            .map(|n| start + text.len() - body.len() + n);
        let mut receiver = 1;
        let mut angles = 0usize;
        let mut dotted = false;
        let mut prior = None;
        let mut multiline = false;
        let mut multiline_link = false;
        let mut predicate = None;
        let mut final_block = false;
        let mut final_chain = false;
        let mut arguments = None;
        for child in node.children() {
            match &child {
                Element::Token(Kind::Whitespace, _) => continue,
                Element::Token(Kind::Punct(b'.'), r) => {
                    match prior {
                        Some((b'?', end)) => multiline |= end != r.start,
                        Some(_) => return None,
                        None if angles != 0 => return None,
                        _ => {}
                    }
                    dotted = true;
                }
                // A call of a returned function starts a new receiver.
                Element::Node(n) if n.text().starts_with(b"(") && text[..n.range().start - start].ends_with(b")") => {
                    if multiline || n.text().contains(&b'\n') {
                        return None;
                    }
                    receiver = n.range().end - start;
                    dotted = false;
                }
                // An index ends the preceding chain. The next field starts a new one.
                Element::Node(n)
                    if n.text().starts_with(b"[") && first_break.is_some_and(|end| n.range().end <= end) =>
                {
                    receiver = n.range().end - start;
                    dotted = false;
                }
                Element::Token(Kind::Punct(b'<'), r) if text[..r.start - start].ends_with(b"::") || angles != 0 => {
                    angles += 1;
                }
                Element::Token(Kind::Punct(b'>'), _) if angles != 0 => angles -= 1,
                // A comparison has two receivers with independent continuation depths.
                Element::Token(Kind::Punct(b'=' | b'<' | b'>'), _) if angles == 0 => return None,
                Element::Token(Kind::Punct(b','), r)
                    if angles == 0 && text[r.end - start..].trim_ascii_start() != b")" =>
                {
                    return None;
                }
                Element::Token(Kind::LineComment(Doc::None), r) => {
                    if text[r.end - start..].trim_ascii_start() == b")" {
                        return None;
                    }
                    multiline = true;
                }
                Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) => return None,
                Element::Token(_, r) if text[r.start - start..r.end - start].contains(&b'\n') => return None,
                Element::Node(n)
                    if dotted && n.text().starts_with(b"(") && text[n.range().end - start..].trim_ascii() == b")" =>
                {
                    predicate = Predicate::read(*n);
                    if predicate.is_none() {
                        arguments = final_arguments(lim, *n);
                    }
                    if predicate.is_none() && arguments.is_none() && n.text().contains(&b'\n') {
                        // A block in the last callback can move with its method. Never shift rows inside literals.
                        final_chain = Self::plain(*n) && links(*n, 1).map(<[u8]>::len).sum::<usize>() > lim.call;
                        if !block_group(*n)
                            || !(n.text().ends_with(b"})") && n.text().starts_with(b"(|") || final_chain)
                            || multiline_token(*n)
                        {
                            return None;
                        }
                        final_block = true;
                        multiline_link = true;
                    }
                }
                Element::Node(n)
                    if !dotted
                        && n.range().start > start + 1
                        && !value.starts_with(b"{")
                        && n.text().starts_with(b"{")
                        && n.text().contains(&b'\n')
                        && text[n.range().end - start..].trim_ascii_start().starts_with(b".")
                        && !multiline_token(*n) =>
                {
                    multiline = true;
                }
                Element::Node(n) if n.text().contains(&b'\n') => {
                    // An intermediate method can keep its argument rows when the chain changes indentation.
                    let followed = text[n.range().end - start..].trim_ascii_start().starts_with(b".")
                        && (block_group(*n) || closure_chain(*n));
                    if !n.text().starts_with(b"(")
                        || dotted
                            && !followed
                            && (first_break.is_none_or(|end| n.range().start <= end)
                                || !n.children().any(|c| matches!(c, Element::Token(Kind::Punct(b'!'), _))))
                        || multiline_token(*n)
                    {
                        return None;
                    }
                    multiline = true;
                    multiline_link |= dotted;
                }
                _ => {}
            }
            prior = match child {
                Element::Token(Kind::Punct(p), r) => Some((p, r.end)),
                _ => None,
            };
        }
        if !dotted
            || angles != 0
            || predicate.is_none()
                && !value.contains(&b'\n')
                && !(matches!(layout, Layout::Separate)
                    && style == crate::StyleEdition::E2021
                    && column + value.len() + 2 > lim.max
                    && Self::plain(node))
        {
            return None;
        }
        let mut parts = links(node, receiver);
        let head = parts.next()?;
        if head.is_empty() || head.starts_with(b"//") {
            return None;
        }
        let root = head.split(|&b| b == b'\n').next()?.len();
        let mut width = head.len();
        let mut count = 0;
        let mut last = 0;
        let mut indexed = false;
        let mut parts = parts.peekable();
        let first_multiline = parts.peek().is_some_and(|link| link.contains(&b'\n'));
        while let Some(link) = parts.next() {
            if let Some(tail) = predicate.as_ref().filter(|_| parts.peek().is_none()) {
                last =
                    link.len().checked_sub(tail.suffix)? + tail.header.len() + tail.first.len() + tail.second.len() + 3;
            } else if let Some((group, shape, _)) = arguments.as_ref().filter(|_| parts.peek().is_none()) {
                last = link.len().checked_sub(group.text().len())? + shape.width;
            } else if final_block && parts.peek().is_none() {
                last = link.split(|&b| b == b'\n').next()?.len();
            } else if link.is_empty() || link.contains(&b'\n') && !multiline_link {
                return None;
            } else {
                last = link.len();
            }
            if parts.peek().is_some() {
                indexed = link.ends_with(b"]");
            }
            count += 1;
            width += last;
        }
        let legacy = style == crate::StyleEdition::E2021;
        let mut flat = !multiline && column + width + 2 + suffix <= lim.max && (count == 1 || width <= lim.call);
        let tail = value.strip_suffix(b",").unwrap_or(value).trim_ascii_end();
        // A macro name shorter than four columns with `!` keeps its sole argument beside the parenthesis in both styles
        // (`combine_arg_with_callee`).
        let mut share =
            (legacy || short_name(node)) && root <= lim.call && tail.strip_suffix(b"?").unwrap_or(tail).ends_with(b")");
        // A trailing comma counts on the closure line, outside the macro's argument budget.
        // Style 2024 moves a method with a chained argument below the opening parenthesis.
        let mut join_methods = final_chain && flat && !legacy;
        flat &= !join_methods;
        if let Some(tail) = &mut predicate {
            let comma = usize::from(tail.second.ends_with(b","));
            let shared = indent + 4 + last + 1 + suffix;
            let args = tail.first.len() + 1 + tail.second.len() - comma;
            let guarded = tail.layout == PredicateLayout::Arguments;
            share |= shared - comma > lim.max || args > lim.call;
            let end = if share { shared } else { indent + 8 + last + 1 };
            if guarded {
                share = indent + 4 + tail.second.len() <= lim.max;
                join_methods = true;
            } else if !flat && (end > lim.max || args > lim.call) {
                join_methods = end - comma > lim.max || args > lim.call;
                tail.layout = if join_methods {
                    PredicateLayout::Arguments
                } else {
                    PredicateLayout::Closure
                };
            }
        }
        let end = if let Some((group, shape, closure)) = arguments.filter(|_| !head.ends_with(b")") && !multiline) {
            // Try the chain below the assertion before splitting its only method.
            let mut split = shape.wraps_arguments;
            if count == 1 && !closure {
                flat |= column + width + 2 + suffix <= lim.max + usize::from(legacy);
                if !flat {
                    let below = indent + 4 + width < lim.max;
                    let method = indent + 4 + last + 1 + suffix <= lim.max;
                    share = !below && (legacy || !method);
                    split = !below && (!method || !legacy && indent + 8 + last >= lim.max);
                    join_methods = below || split;
                    if split && indent + 4 + shape.width - 2 >= lim.max {
                        return None;
                    }
                }
            } else {
                let line = indent + if share { 4 + suffix + 1 } else { 8 + 1 };
                split |= !flat && line + last > lim.max;
                if split && count == 1 {
                    share = true;
                    join_methods = true;
                } else if split && !closure && width - shape.width < lim.call {
                    share = indexed && (legacy || indent + 4 + last + 1 + suffix > lim.max);
                    join_methods = true;
                }
            }
            Some(MethodEnd::Call {
                group,
                closure,
                vertical: split,
            })
        } else {
            predicate.map(MethodEnd::Macro)
        };
        Some(Self {
            end,
            separate: !flat && !share,
            receiver,
            inline: if flat || join_methods {
                count
            } else {
                usize::from(!share && root <= 4 && !head.ends_with(b"?"))
            },
            // After a multiline method on a short receiver, the next dot aligns with the receiver.
            indent: !head.contains(&b'\n') && (share || root > 4 || !first_multiline || head.ends_with(b"?")),
        })
    }

    pub(super) fn rows(&self, node: SyntaxNode<'s>) -> impl Iterator<Item = (bool, &'s [u8], Option<&MethodEnd<'s>>)> {
        let mut parts = links(node, self.receiver).enumerate().peekable();
        core::iter::from_fn(move || {
            let (index, link) = parts.next()?;
            let new_line = index > self.inline || link.starts_with(b"//");
            let tail = self.end.as_ref().filter(|_| parts.peek().is_none());
            let end = link.len()
                - match tail {
                    Some(MethodEnd::Macro(p)) => p.suffix,
                    Some(MethodEnd::Call { group, closure, .. }) => group.text().len() + usize::from(*closure),
                    None => 0,
                };
            Some((new_line, &link[..end], tail))
        })
    }
}

/// Only a semicolon between the outer brackets separates a value from its count.
pub(super) fn repetition(node: SyntaxNode<'_>) -> bool {
    node.text().starts_with(b"[")
        && node.text().contains(&b';')
        && node
            .children()
            .any(|part| matches!(part, Element::Token(Kind::Punct(b';'), _)))
}

/// A repeated tuple can split at its commas and semicolon. A macro can observe a newly inserted space.
pub(super) fn repeated_tuple(
    lim: crate::Limits,
    node: SyntaxNode<'_>,
    indent: usize,
) -> Option<(SyntaxNode<'_>, &[u8])> {
    let text = node.text();
    if text.len() <= lim.call + 2 || !text.starts_with(b"[") {
        return None;
    }
    let mut parts = node
        .children()
        .skip(1)
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
    let (Some(Element::Node(tuple)), Some(Element::Token(Kind::Punct(b';'), semi))) = (parts.next(), parts.next())
    else {
        return None;
    };
    let tail = &text[semi.end - node.range().start..text.len() - 1];
    let count = tail.trim_ascii();
    if !tail.first()?.is_ascii_whitespace()
        || count.is_empty()
        || indent + crate::chains::token_width(count)? > lim.max
        || !tuple.text().starts_with(b"(")
        || !Shape::read(lim, tuple)?.wraps_arguments
    {
        return None;
    }
    let mut fits = true;
    let mut first = true;
    arguments(lim, tuple, false, |arg| {
        // Measure the comma even when the last element omits it.
        fits &= (first || arg.separated) && indent + 4 + arg.text.len() < lim.max;
        first = false;
    })?;
    fits.then_some((tuple, count))
}

pub(super) fn rows_fit(lim: crate::Limits, node: SyntaxNode<'_>, format: usize, available: usize) -> bool {
    let mut index = 0;
    let mut before = 0;
    let mut after = 0;
    let mut simple = true;
    arguments(lim, node, false, |arg| {
        if index != format {
            simple &= arg.simple;
            let row = if index < format { &mut before } else { &mut after };
            *row += usize::from(*row != 0 && arg.separated) + arg.text.len() + usize::from(arg.comma);
        }
        index += 1;
    })
    .is_some()
        && simple
        && before <= available
        && after <= available
}

/// Read a call in a rule expansion. The path can start with a metavariable such as `$crate`.
/// Borrow the group so that nested macro calls can use the same argument layout as outer calls.
pub(super) struct RuleCall<'s> {
    pub(super) head: &'s [u8],
    pub(super) group: SyntaxNode<'s>,
}

impl<'s> RuleCall<'s> {
    pub(super) fn read(parts: &mut impl Iterator<Item = Element<'s>>, source: &'s [u8]) -> Option<Self> {
        let mut start = None;
        for part in parts {
            match part {
                Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Punct(b'$' | b':' | b'!'), r) => {
                    start.get_or_insert(r.start);
                }
                Element::Node(group) if group.text().starts_with(b"{") && group.text().contains(&b'\n') => {
                    let head = &source[start?..group.range().start + 1];
                    return (!head.contains(&b'\n') && !head.contains(&b'$')).then_some(Self { head, group });
                }
                Element::Node(group) if group.text().starts_with(b"(") => {
                    let head = &source[start?..group.range().start + 1];
                    let args = source[group.range().start + 1..group.range().end - 1].trim_ascii();
                    if head.contains(&b'\n') || args.contains(&b'\n') || head.trim_ascii_end().ends_with(b"$(") {
                        return None;
                    }
                    // Repetition groups are part of the macro grammar. Keep their original layout.
                    let mut dollar = false;
                    for (token, _) in group.tokens().filter(|(k, _)| *k != Kind::Whitespace) {
                        if matches!(token, Kind::LineComment(_) | Kind::BlockComment(_))
                            || dollar && matches!(token, Kind::Punct(b'(' | b'[' | b'{'))
                        {
                            return None;
                        }
                        dollar = token == Kind::Punct(b'$');
                    }
                    return Some(Self { head, group });
                }
                _ => return None,
            }
        }
        None
    }

    pub(super) fn args(&self) -> &'s [u8] {
        let bytes = self.group.text();
        bytes[1..bytes.len() - 1].trim_ascii()
    }

    pub(super) fn width(&self) -> usize {
        self.head.len() + self.args().len() + 1
    }
}

pub(super) struct ComparisonArray<'s> {
    pub(super) first: &'s [u8],
    pub(super) prefix: &'s [u8],
    pub(super) array: SyntaxNode<'s>,
    pub(super) shape: Shape,
    pub(super) comma: bool,
}

/// A comparison can put its second operand on a separate row and still pack the array inside it.
pub(super) fn comparison_array(lim: crate::Limits, node: SyntaxNode<'_>) -> Option<ComparisonArray<'_>> {
    let text = node.text();
    if text.len() <= lim.call + 2 || !text.starts_with(b"(") || !text.contains(&b'[') {
        return None;
    }
    let start = node.range().start;
    let mut parts = node.children();
    let Element::Token(_, comma) = parts.find(|c| matches!(c, Element::Token(Kind::Punct(b','), _)))? else {
        return None;
    };
    let Element::Node(array) = parts.find(|c| matches!(c, Element::Node(_)))? else {
        return None;
    };
    let first = text[1..comma.end - start].trim_ascii_start();
    let before = &text[comma.end - start..array.range().start - start];
    let prefix = before.trim_ascii_start();
    let tail = text[array.range().end - start..].strip_suffix(b")")?.trim_ascii();
    if first.contains(&b'\n')
        || !before.contains(&b'\n')
        || !matches!(prefix, b"" | b"&" | b"vec!")
        || !array.text().starts_with(b"[")
        || !matches!(tail, b"" | b",")
    {
        return None;
    }
    let shape = Shape::read(lim, array)?;
    (shape.wraps_arguments && shape.short_values).then_some(ComparisonArray {
        first,
        prefix,
        array,
        shape,
        comma: !tail.is_empty(),
    })
}

/// A single nested call shares the outer argument limit. Only existing gaps can become line breaks.
pub(super) fn nested_arguments(
    lim: crate::Limits,
    node: SyntaxNode<'_>,
    style: crate::StyleEdition,
) -> Option<(SyntaxNode<'_>, Layout, Shape)> {
    if node.range().len() <= lim.call + 2 || !node.text().starts_with(b"(") {
        return None;
    }
    let mut group = node;
    // Each call consumes part of the 60 columns before the argument list.
    loop {
        let mut parts = group.children().skip(1);
        let Element::Node(call) = parts.find(|part| {
            !matches!(
                part,
                Element::Token(Kind::Ident | Kind::RawIdent | Kind::Punct(b':' | b'!'), _)
            )
        })?
        else {
            return None;
        };
        let head = &group.text()[1..call.range().start - group.range().start];
        if head.is_empty()
            || call.range().start - node.range().start > lim.call
            || !call.text().starts_with(b"(")
            || !matches!(parts.next(), Some(Element::Token(Kind::Punct(b')'), _)))
        {
            return None;
        }
        let layout = head
            .strip_suffix(b"!")
            .map_or(Layout::Separate, |path| path_layout(path, style));
        if matches!(layout, Layout::Verbatim) {
            return None;
        }
        let outer = node.range().len() - call.range().len();
        if let Some(shape) = Shape::with_prefix(lim, call, outer) {
            if shape.count > 1 {
                return (shape.wraps_arguments && !shape.multiline && !shape.short_values)
                    .then_some((call, layout, shape));
            }
            // A nested format string can keep its spelling when its delimiters move apart.
            if matches!(layout, Layout::Format(0))
                && shape.count == 1
                && !shape.multiline
                && outer + shape.width - 2 > lim.call
                && call
                    .children()
                    .any(|c| matches!(c, Element::Token(Kind::Literal(_), _)))
            {
                return Some((call, layout, shape));
            }
        }
        group = call;
    }
}
