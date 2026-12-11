//! Measure method chains and nested calls with single-line paths, literals, and arguments.

use core::ops::Range;
use rsc_syntax::{Doc, Element, Kind, NodeKind, SyntaxNode};

pub(super) struct Shape {
    pub(super) span: Range<usize>,
    pub(super) receiver: usize,
    pub(super) first_dot: usize,
    pub(super) follow_receiver: bool,
    width: usize,
    closure: Option<(usize, ClosureHead)>,
    links: usize,
    assignment_width: Option<usize>,
}

impl Shape {
    pub(super) fn read(node: SyntaxNode<'_>) -> Option<Self> {
        let mut head = node;
        let mut first_dot = None;
        let mut last_dot = None;
        let mut links = 0;
        let mut link_width = 0;
        let mut tries = 0;
        let mut call = None;
        let mut empty_call = false;
        while head.kind() == NodeKind::Postfix {
            let mut children = head.children();
            let Some(Element::Node(receiver)) = children.next() else {
                return None;
            };
            let suffix =
                children.find(|e| !matches!(e, Element::Token(Kind::Whitespace | Kind::LineComment(Doc::None), _)));
            match suffix {
                Some(Element::Node(op))
                    if first_dot.is_none() && op.kind() == NodeKind::Operator && op.text() == b"?" =>
                {
                    tries += 1;
                }
                Some(Element::Node(op)) if op.kind() == NodeKind::Operator && op.text() == b"." => {
                    let at = op.range().start;
                    first_dot = Some(at);
                    last_dot.get_or_insert(at);
                    links += 1;
                    if let Some(Element::Token(Kind::Ident | Kind::Keyword | Kind::Literal(_), name)) =
                        children.find(|c| !matches!(c, Element::Token(Kind::Whitespace, _)))
                    {
                        link_width += 1 + name.len();
                    }
                }
                Some(Element::Token(Kind::Punct(b'('), r)) if first_dot.is_none() && call.is_none() => {
                    if children
                        .find(|e| !matches!(e, Element::Token(Kind::Whitespace, _)))
                        .is_some_and(|e| matches!(e, Element::Node(_)))
                    {
                        call = Some((head, r.end));
                    } else {
                        empty_call = true;
                    }
                }
                Some(Element::Token(Kind::Punct(b'['), _)) => break,
                _ => {}
            }
            head = receiver;
        }
        let dot = first_dot?;
        let span = node.range();
        // A final call that wraps its arguments leaves only the opening delimiter on the receiver line.
        let end = call
            .filter(|(method, _)| {
                multiline_call(*method)
                    || links == 1
                        && !(head.kind() == NodeKind::Expression
                            && sole_argument(*method).and_then(operand_width).is_some_and(|w| w <= 60))
            })
            .map_or(span.end, |(_, open)| open);
        let measured = if multiline_tuple(head) {
            Some((101, 101))
        } else {
            flat_width(node, dot, end, last_dot).or_else(|| {
                // A multiline final argument can still leave a receiver and method names that exceed the chain width.
                let (_, open) = call?;
                (open < end).then(|| flat_width(node, dot, open, last_dot))?
            })
        };
        // A receiver with an unknown flat width can still break while its arguments print.
        if measured.is_none() && links == 1 {
            return None;
        }
        let (mut width, receiver) = measured.unwrap_or_else(|| {
            (
                link_width,
                flat_width(node, dot, dot, None).map_or(5, |(width, _)| width),
            )
        });
        let mut closure = None;
        if measured.is_some()
            && links > 1
            && width > 60
            && let Some((method, open)) = call
            && end > open
            && let Some(argument) = sole_argument(method)
        {
            if is_closure(argument) {
                if let Some(header) = closure_head(argument).filter(|h| h.block) {
                    closure = Some((flat_width(node, dot, open, last_dot)?.0, header));
                }
            } else if let Some(group) = argument_break(argument) {
                width = flat_width(node, dot, group, last_dot)?.0;
            }
        }
        let array_break = head.kind() == NodeKind::Aggregate
            && head.text().starts_with(b"[")
            && receiver > 62
            && head
                .children()
                .any(|c| matches!(c, Element::Token(Kind::Punct(b','), _)));
        let assignment_width = if links == 1 && empty_call && call.is_none() {
            Some(width)
        } else if links == 1
            && call
                .and_then(|(method, _)| sole_argument(method))
                .is_some_and(is_closure)
        {
            flat_width(node, dot, span.end, last_dot).map(|(width, _)| width)
        } else {
            None
        };
        Some(Self {
            span,
            first_dot: dot,
            follow_receiver: measured.is_none(),
            closure,
            width: width + if links > 1 { tries } else { 0 },
            receiver: if array_break { 1 } else { receiver },
            links,
            assignment_width,
        })
    }

    pub(super) fn wraps(&self, column: usize) -> bool {
        let width = self
            .closure
            .filter(|(open, head)| head.wraps(column + open))
            .map_or(self.width, |(open, _)| open);
        width + column > 100 || self.links > 1 && width > 60
    }

    pub(super) fn move_after_assignment(&self, column: usize, indent: usize, suffix: usize) -> bool {
        let overflows = |width| column + width > 100 && indent + width <= 100;
        !self.follow_receiver
            && (overflows(self.receiver) || self.assignment_width.is_some_and(|width| overflows(width + suffix)))
    }
}

pub(super) fn is_closure(value: SyntaxNode<'_>) -> bool {
    value.kind() == NodeKind::Expression
        && value
            .children()
            .any(|c| matches!(c, Element::Token(Kind::Punct(b'|'), _)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ClosureHead {
    width: u8,
    block: bool,
}

impl ClosureHead {
    pub(super) fn wraps(self, after_open: usize) -> bool {
        let width = usize::from(self.width);
        if self.block {
            width + 1 > 60 || after_open + width + 4 > 100
        } else {
            after_open + width + 2 > 100
        }
    }
}

/// Measure a closure through its closing pipe and the space that follows it.
pub(super) fn closure_head(value: SyntaxNode<'_>) -> Option<ClosureHead> {
    let end = value
        .children()
        .filter_map(|child| match child {
            Element::Token(Kind::Punct(b'|'), r) => Some(r.end),
            _ => None,
        })
        .nth(1)?;
    let (width, _) = flat_width(value, value.range().start, end, None)?;
    let block = value.children().any(|c| {
        matches!(c, Element::Node(n)
        if n.kind() == NodeKind::Block && n.text().len() > 2 && block_tail(n).is_none())
    });
    Some(ClosureHead {
        width: u8::try_from(width).unwrap_or(u8::MAX),
        block,
    })
}

pub(super) fn method_call(call: SyntaxNode<'_>) -> bool {
    matches!(call.children().next(), Some(Element::Node(receiver)) if receiver.kind() == NodeKind::Postfix
        && receiver.children().any(|c| matches!(c, Element::Node(op) if op.kind() == NodeKind::Operator && op.text() == b".")))
}

/// Return the only tail expression in a block with no comments or other statements.
pub(super) fn block_tail(block: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let mut children = block
        .children()
        .filter(|c| !matches!(c, Element::Token(Kind::Whitespace | Kind::Punct(b'{' | b'}'), _)));
    let Element::Node(statement) = children.next()? else {
        return None;
    };
    if children.next().is_some() || statement.kind() != NodeKind::Statement || statement.text().ends_with(b";") {
        return None;
    }
    let mut items = statement
        .children()
        .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
    let Element::Node(expression) = items.next()? else {
        return None;
    };
    items.next().is_none().then_some(expression)
}

/// Measure a block that can keep a single tail expression between its braces.
pub(super) fn single_tail_width(block: SyntaxNode<'_>) -> Option<u8> {
    let expression = block_tail(block)?;
    let mut operand = expression;
    while operand.kind() == NodeKind::Prefix {
        operand = operand.children().find_map(|c| match c {
            Element::Node(n) if n.kind() != NodeKind::Operator => Some(n),
            _ => None,
        })?;
    }
    if !matches!(operand.kind(), NodeKind::Postfix | NodeKind::Path | NodeKind::Literal) {
        return None;
    }
    let width = operand_width(expression)?;
    if width > 100 || width > 60 && Shape::read(operand).is_some_and(|shape| shape.wraps(0)) {
        return None;
    }
    u8::try_from(width).ok()
}

fn sole_argument(call: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let mut children = call.children();
    children.find(|c| matches!(c, Element::Token(Kind::Punct(b'('), _)))?;
    let mut values = children.filter(|c| !matches!(c, Element::Token(Kind::Whitespace | Kind::Punct(b',' | b')'), _)));
    let Element::Node(value) = values.next()? else {
        return None;
    };
    values.next().is_none().then_some(value)
}

/// Find the first line break inside a call or macro, through intervening calls with one argument.
fn argument_break(argument: SyntaxNode<'_>) -> Option<usize> {
    let mut value = argument;
    let mut closers = 0;
    let mut nested = None;
    while value.kind() == NodeKind::Postfix {
        if let Some(open) = value.children().find_map(|c| match c {
            Element::Token(Kind::Punct(b'('), r) => Some(r.end),
            _ => None,
        }) {
            if multiline_call(value) {
                return Some(open);
            }
            if !method_call(value)
                && flat_width(value, open, value.range().end, None)
                    .is_some_and(|(width, prefix)| nested_call_wraps(prefix, width))
            {
                nested = Some(open);
            }
        }
        let Some(next) = sole_argument(value) else {
            return nested;
        };
        value = next;
        closers += 1;
    }
    if value.kind() == NodeKind::Expression
        && let Some(group) = value.children().find_map(|c| match c {
            Element::Node(n) if n.kind() == NodeKind::TokenTree => Some(n),
            _ => None,
        })
        && let Some(shape) = crate::macro_args::Shape::read(group)
        && let Some((prefix, _)) = flat_width(argument, argument.range().start, group.range().start, None)
        && prefix + shape.width + closers > 60
    {
        return Some(group.range().start + 1);
    }
    nested
}

/// A nested function has 60 columns when its callee fits before the opening parenthesis.
pub(super) fn nested_call_wraps(prefix: usize, width: usize) -> bool {
    prefix <= 61 && width > 60
}

/// A tuple needs its own lines when its entries exceed the call width or a line comment separates them.
pub(super) fn multiline_tuple(mut node: SyntaxNode<'_>) -> bool {
    if !node.text().starts_with(b"(") {
        return false;
    }
    while node.kind() == NodeKind::Postfix {
        let Some(Element::Node(receiver)) = node.children().next() else {
            return false;
        };
        node = receiver;
    }
    if node.kind() != NodeKind::Aggregate || !node.text().starts_with(b"(") {
        return false;
    }
    let mut entries = 0;
    for child in node.children() {
        match child {
            Element::Token(Kind::LineComment(_), _) => return true,
            Element::Node(_) => entries += 1,
            _ => {}
        }
    }
    if entries < 2 || node.text().len() < 20 {
        return false;
    }
    if let Some(width) = operand_width(node) {
        return width > 62;
    }
    // A closure can extend its last argument onto another line. Its body does not set the tuple width.
    if node.children().any(|c| matches!(c, Element::Node(n) if !matches!(n.kind(), NodeKind::Path | NodeKind::Literal | NodeKind::Postfix))) {
        return false;
    }
    let mut width = 0;
    for (kind, range) in node.tokens() {
        if matches!(kind, Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Literal(_)) {
            width += range.len();
            if width > 60 {
                return true;
            }
        }
    }
    false
}

/// Measure the arguments through the opening brace of a final closure.
pub(super) fn wide_closure_arguments(call: SyntaxNode<'_>, start: usize) -> bool {
    let mut width = 0;
    for arg in call.children().filter_map(|c| match c {
        Element::Node(n) if n.range().start >= start => Some(n),
        _ => None,
    }) {
        if is_closure(arg)
            && let Some(block) = arg.children().find_map(|c| match c {
                Element::Node(n) if n.kind() == NodeKind::Block => Some(n),
                _ => None,
            })
        {
            return flat_width(arg, arg.range().start, block.range().start, None)
                .is_some_and(|(head, _)| width + head + 1 > 60);
        }
        let Some(size) = operand_width(arg) else { return false };
        width += size + 2;
    }
    width.saturating_sub(2) > 60
}

/// A call with several arguments wraps when its argument text exceeds the default call width.
pub(super) fn multiline_call(node: SyntaxNode<'_>) -> bool {
    let mut start = None;
    let mut arguments = 0;
    for child in node.children() {
        match child {
            Element::Token(Kind::Punct(b'('), r) => start = Some(r.end),
            Element::Node(_) if start.is_some() => arguments += 1,
            _ => {}
        }
    }
    arguments > 1 && start.is_some_and(|at| wide_arguments(node, at))
}

pub(super) fn wide_arguments(node: SyntaxNode<'_>, start: usize) -> bool {
    flat_width(node, start, node.range().end, None).is_some_and(|(width, prefix)| width.saturating_sub(prefix + 1) > 60)
}

pub(super) fn operand_width(node: SyntaxNode<'_>) -> Option<usize> {
    let span = node.range();
    flat_width(node, span.start, span.end, None).map(|(width, _)| width)
}

fn free_callee(node: SyntaxNode<'_>) -> bool {
    node.kind() == NodeKind::Path
        || node.kind() == NodeKind::Aggregate
            && node.text().starts_with(b"(")
            && !node
                .children()
                .any(|c| matches!(c, Element::Token(Kind::Punct(b','), _)))
}

/// Move an assignment value only when its full layout fits the continuation line.
pub(super) fn move_value(mut value: SyntaxNode<'_>, column: usize, indent: usize, suffix: usize) -> bool {
    let room = 100usize.saturating_sub(column + suffix);
    if value.range().len() <= room / 3 {
        return false;
    }
    if value.kind() == NodeKind::Postfix
        && matches!(value.children().next(), Some(Element::Node(n)) if free_callee(n))
        && let Some(closure) = sole_argument(value).filter(|&n| is_closure(n))
        && let Some(block) = closure.children().find_map(|c| match c {
            Element::Node(n) if n.kind() == NodeKind::Block => Some(n),
            _ => None,
        })
        && let Some((head, _)) = flat_width(value, value.range().start, block.range().start, None)
    {
        // Reserve both braces and the closing parenthesis when measuring the closure header.
        return head + 3 > room && indent + head + 3 + suffix <= 100;
    }
    if multiline_tuple(value)
        || !operand_width(value).is_some_and(|width| width > room && indent + width + suffix <= 100)
    {
        return false;
    }
    while value.kind() == NodeKind::Postfix {
        let mut children = value
            .children()
            .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
        let Some(Element::Node(receiver)) = children.next() else {
            return false;
        };
        match children.next() {
            Some(Element::Node(op)) if op.kind() == NodeKind::Operator && op.text() == b"?" => value = receiver,
            Some(Element::Token(Kind::Punct(b'('), _)) if free_callee(receiver) => {
                return !multiline_call(value);
            }
            _ => return false,
        }
    }
    matches!(value.kind(), NodeKind::Path | NodeKind::Literal)
        || value.kind() == NodeKind::Expression
            && value
                .children()
                .any(|c| matches!(c, Element::Node(n) if n.kind() == NodeKind::Block))
        || value.kind() == NodeKind::Aggregate && value.text().starts_with(b"(")
}

// The flat form has one space after an internal comma. Other grammatical forms use their existing layout owner.
fn flat_width(node: SyntaxNode<'_>, mark: usize, end: usize, last_dot: Option<usize>) -> Option<(usize, usize)> {
    let start = node.range().start;
    let source = node.text();
    let mut width = 0;
    let mut prefix = 0;
    let mut comma = false;
    let mut word = false;
    let mut parameters = false;
    let mut closed_pipe = false;
    let mut previous = &[][..];
    let mut groups = node
        .descendants()
        .filter(|n| n.kind() == NodeKind::TokenTree)
        .peekable();
    let mut tokens = node
        .tokens()
        .take_while(|(_, r)| r.start < end)
        .filter(|(k, _)| *k != Kind::Whitespace)
        .peekable();
    while let Some((kind, range)) = tokens.next() {
        let text = &source[range.start - start..range.end - start];
        if previous == b"!"
            && last_dot.is_some_and(|at| range.start < at)
            && (kind == Kind::Punct(b'{')
                || matches!(kind, Kind::Punct(b'(' | b'['))
                    && tokens.peek().is_some_and(|(k, _)| *k == Kind::Punct(b'{')))
        {
            while groups.next_if(|g| g.range().start < range.start).is_some() {}
            if let Some(group) = groups.next_if(|g| g.range().start == range.start && g.range().end <= end) {
                let raw = group.text();
                if raw.contains(&b'\n') {
                    return Some((101, prefix));
                }
                if !raw.is_ascii() {
                    return None;
                }
                width += raw.len() + usize::from(raw[0] == b'{');
                while tokens.next_if(|(_, r)| r.start < group.range().end).is_some() {}
                if group.range().end <= mark {
                    prefix = width;
                }
                previous = &raw[raw.len() - 1..];
                word = false;
                continue;
            }
        }
        let block_receiver = kind == Kind::Punct(b'{')
            && matches!(previous, b"unsafe" | b"async")
            && source[..range.start - start].trim_ascii_end() == previous;
        if kind == Kind::Punct(b'{')
            && (last_dot.is_some_and(|at| range.start < at) || block_receiver)
            && let Some((_, close)) = tokens.next_if(|(k, _)| *k == Kind::Punct(b'}'))
        {
            width += 2 + usize::from(word);
            if close.end <= mark {
                prefix = width;
            }
            previous = b"}";
            word = false;
            continue;
        }
        if block_receiver {
            let block = node
                .descendants()
                .find(|n| n.kind() == NodeKind::Block && n.range().start == range.start)?;
            width += 5 + usize::from(single_tail_width(block)?);
            let close = block.range().end;
            while tokens.next_if(|(_, r)| r.start < close).is_some() {}
            if close <= mark {
                prefix = width;
            }
            previous = b"}";
            word = false;
            continue;
        }
        if kind == Kind::Punct(b'{')
            && last_dot.is_some_and(|at| range.start < at)
            && node.descendants().any(|b| {
                match b.kind() {
                    NodeKind::Block => b.range().start == range.start && single_tail_width(b).is_none(),
                    NodeKind::Expression if b.text().starts_with(b"match") && b.range().contains(&range.start) => {
                        b.children().any(|c| matches!(c, Element::Token(Kind::Punct(b'{'), r) if r.start == range.start))
                    }
                    NodeKind::Aggregate if range.start > mark && b.range().contains(&range.start) => b.children().any(|c| {
                        matches!(c, Element::Token(Kind::Punct(b'{'), r) if r.start == range.start && crate::layout::wide_fields(b, r.end))
                    }),
                    _ => false,
                }
            })
        {
            return Some((101, prefix));
        }
        if kind == Kind::LineComment(Doc::None)
            && last_dot.is_some_and(|last| range.start >= mark && range.start < last)
        {
            return Some((101, prefix));
        }
        if !text.is_ascii() || text.contains(&b'\n') {
            return None;
        }
        if kind == Kind::Punct(b'{') && closed_pipe && range.start > mark {
            // A following method starts after the block's closing line. A final closure needs only its header here.
            return Some((if range.start < last_dot? { 101 } else { width + 1 }, prefix));
        }
        closed_pipe = false;
        let next_word = matches!(
            kind,
            Kind::Ident
                | Kind::RawIdent
                | Kind::Keyword
                | Kind::Lifetime
                | Kind::RawLifetime
                | Kind::Literal(_)
                | Kind::Punct(b'_')
        );
        if comma && !matches!(kind, Kind::Punct(b')' | b']' | b'>')) {
            width += 2;
        }
        comma = kind == Kind::Punct(b',');
        let closes_operand = matches!(previous, b")" | b"]" | b"?");
        if next_word {
            width += text.len() + usize::from(word || closes_operand && text == b"as");
        } else {
            width += match kind {
                Kind::Punct(b',') => 0,
                Kind::Punct(p @ (b'&' | b'|'))
                    if !parameters
                        && !matches!(previous, b"" | b"(" | b"[" | b"," | b"move" | b"async")
                        && tokens
                            .next_if(|(k, r)| *k == Kind::Punct(p) && r.start == range.end)
                            .is_some() =>
                {
                    4
                }
                Kind::Punct(b'|') if parameters => {
                    parameters = false;
                    closed_pipe = true;
                    2
                }
                Kind::Punct(b'|') if matches!(previous, b"" | b"(" | b"," | b"move" | b"async") => {
                    parameters = true;
                    1 + usize::from(matches!(previous, b"move" | b"async"))
                }
                Kind::Punct(b'=' | b'!' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^')
                    if tokens
                        .next_if(|(k, r)| *k == Kind::Punct(b'=') && r.start == range.end)
                        .is_some() =>
                {
                    4
                }
                Kind::Punct(b'&' | b'*') if previous == b"as" => 2,
                Kind::Punct(b'&') if closes_operand => 3,
                Kind::Punct(b'&' | b'*' | b'-') if !word && !closes_operand => 1,
                Kind::Punct(b'=') => 3,
                Kind::Punct(b'+' | b'-' | b'*' | b'/' | b'%') if word || closes_operand => 3,
                Kind::Punct(b':')
                    if parameters
                        && previous != b":"
                        && !tokens.peek().is_some_and(|(k, _)| *k == Kind::Punct(b':')) =>
                {
                    2
                }
                Kind::Punct(b'(' | b')' | b'[' | b']' | b'<' | b'>' | b'.' | b'?' | b':' | b'!') => 1,
                _ => return None,
            };
        }
        if range.end <= mark {
            prefix = width;
        }
        previous = text;
        word = next_word;
    }
    Some((width, prefix))
}
