//! Measure method chains and nested calls with single-line paths, literals, and arguments.

use core::ops::Range;
use rsc_syntax::{Doc, Element, Kind, NodeKind, SyntaxNode};

/// A stored width only needs to distinguish columns through the 100-column limit.
pub(super) fn line_width(width: usize) -> u8 {
    u8::try_from(width).unwrap_or(u8::MAX)
}

pub(super) struct Shape<'s> {
    pub(super) span: Range<usize>,
    pub(super) receiver: usize,
    pub(super) first_dot: usize,
    pub(super) follow_receiver: bool,
    root: SyntaxNode<'s>,
    width: usize,
    closure: Option<ChainClosure>,
    flat_closure: Option<ClosureWidth>,
    pub(super) argument_chain: bool,
    pub(super) packed: Option<MethodHeaders>,
    links: usize,
    assignment_width: Option<usize>,
    closure_tries: Option<u8>,
    final_call: Option<SyntaxNode<'s>>,
    tail_call: Option<SyntaxNode<'s>>,
    last_method: Option<LastMethod>,
}

/// A method whose closure returns a path or a call can split before the dot or inside the closure.
#[derive(Clone, Copy)]
pub(super) struct ClosureCall {
    pub(super) short_receiver: bool,
    open: u8,
    header: u8,
    full: u8,
    method: u8,
    tries: u8,
}

#[derive(PartialEq, Eq)]
pub(super) enum Placement {
    Inline,
    Argument,
    Method,
    Block,
}

/// A method with a single flat argument can break before the dot or inside the parentheses.
#[derive(Clone, Copy)]
pub(super) struct PlainMethod {
    width: u8,
    method: u8,
    can_wrap: bool,
}

impl PlainMethod {
    pub(super) fn placement(
        self,
        lim: crate::Limits,
        used: usize,
        indent: usize,
        suffix: usize,
        short: bool,
    ) -> Placement {
        let fits = used + usize::from(self.width) <= lim.max;
        if indent + usize::from(self.method) + suffix > lim.max {
            return Placement::Block;
        }
        if indent + usize::from(self.width) < lim.max {
            return if fits { Placement::Inline } else { Placement::Argument };
        }
        if self.can_wrap {
            Placement::Block
        } else if short && !fits {
            Placement::Method
        } else {
            Placement::Argument
        }
    }
}

impl ClosureCall {
    #[expect(clippy::too_many_arguments, reason = "the line limits travel with the measured node")]
    fn read(
        lim: crate::Limits,
        node: SyntaxNode<'_>,
        argument: SyntaxNode<'_>,
        body: SyntaxNode<'_>,
        receiver: usize,
        open: usize,
        measured: Option<usize>,
        tries: usize,
    ) -> Option<Self> {
        let tail = if body.kind() == NodeKind::Block {
            block_tail(body)?
        } else {
            body
        };
        if tail.kind() != NodeKind::Path
            && !inline_call_body(lim, tail)
            && simple_method_width(lim, tail).is_none()
            && !(tail.kind() == NodeKind::Aggregate
                && tail.text().starts_with(b"(")
                && !multiline_tuple(lim, tail)
                && closure_call_width(lim, tail).is_some())
            && short_chain(lim, tail).is_none()
        {
            return None;
        }
        let (full, prefix) = measure_flat(lim, node, body.range().start, node.range().end, None, true)?;
        // Optional braces can change the measured range from the argument list to its opening parenthesis.
        let open = match measured {
            Some(width) => width,
            None => flat_width(lim, node, open, open, None)?.0,
        };
        Some(Self {
            short_receiver: receiver <= 4,
            open: line_width(open),
            // Budget the parameter list, opening brace and method delimiter before moving the closure.
            header: if prefix >= open + lim.call {
                lim.over
            } else {
                line_width(prefix + 2 + closure_reserve(argument) + 3 * tries)
            },
            full: line_width(full),
            method: line_width(full.saturating_sub(receiver) + tries),
            tries: line_width(tries),
        })
    }

    // The receiver and the method each reserve the tries. A separate method line needs only the second reservation.
    fn together(self) -> usize {
        usize::from(self.full) + 2 * usize::from(self.tries)
    }

    fn fits_method(self, lim: crate::Limits, indent: usize, suffix: usize) -> bool {
        indent + usize::from(self.method) + suffix <= lim.max
    }

    pub(super) fn fits_argument(self, lim: crate::Limits, indent: usize) -> bool {
        indent + self.together() < lim.max
    }

    // A wrapper first tries the method on its own line. Only a short callee can share that break.
    // A flat argument on a separate line can move back beside the callee at its printed width.
    pub(super) fn placement(
        self,
        lim: crate::Limits,
        used: usize,
        indent: usize,
        suffix: usize,
        short: bool,
    ) -> Placement {
        let split = used + self.together() > lim.max;
        if split && !self.fits_method(lim, indent, suffix) {
            // A vertical closure still leaves the method name beside the receiver.
            return if used + usize::from(self.open) + usize::from(self.tries) <= lim.max {
                Placement::Block
            } else {
                Placement::Argument
            };
        }
        if self.fits_argument(lim, indent) {
            // A short call can replace a two-line argument with its flat form before adding the closing parenthesis.
            if used + usize::from(self.full) <= lim.max + usize::from(short && split) {
                return Placement::Inline;
            }
        } else if short && split {
            return Placement::Method;
        }
        Placement::Argument
    }
}

enum ClosureWidth {
    Call(ClosureCall),
    Value(u8),
    Record { full: u8, tries: u8 },
    Method { full: u8, method: u8 },
    MatchHeader { full: u8, head: ClosureHead, tries: u8 },
}

#[derive(Clone, Copy, Default)]
pub(super) struct LastMethod {
    width: u8,
    through_open: u8,
    macro_width: u8,
    split_list: bool,
    inner_open: u8,
    tall_width: u8,
    inner_width: u8,
    nested_method: Option<(u8, u8)>,
}

/// A list of short arguments can break after several nested method names.
/// Store the space needed to reach the first header beyond each argument's 60 columns.
#[derive(Clone, Copy)]
pub(super) struct MethodHeaders {
    first: u8,
    outer_limit: u8,
    inner_limit: u8,
    min_prefix: Option<u8>,
}

impl MethodHeaders {
    fn read(lim: crate::Limits, method: SyntaxNode<'_>, chain: bool) -> Option<Self> {
        let mut last = method;
        while let Some(next) = sole_argument(last) {
            if next.kind() != NodeKind::Postfix || !method_call(next) {
                return None;
            }
            last = next;
        }
        if last
            .children()
            .skip(1)
            .any(|c| matches!(c, Element::Node(arg) if !short_argument(lim, arg)))
            || !multiline_call(lim, last)
        {
            return None;
        }
        let (total, first) = flat_width(lim, method, call_open(method)?, call_open(last)?, None)?;
        let mut headers = Self {
            first: line_width(first),
            outer_limit: lim.over,
            inner_limit: lim.over,
            min_prefix: chain.then_some(lim.over),
        };
        let mut width = first;
        let mut current = method;
        let mut closers = 0;
        while width + closers <= lim.max {
            let required = line_width(width + closers);
            if width > lim.call {
                headers.outer_limit = headers.outer_limit.min(required);
            }
            if width > lim.call + first {
                headers.inner_limit = headers.inner_limit.min(required);
            }
            // A forced chain cannot split on the next line either. Leave at most 60 columns for that line.
            if let Some(min_prefix) = &mut headers.min_prefix
                && width + lim.call >= total
            {
                *min_prefix = (*min_prefix).min(required);
            }
            if current.range() == last.range() {
                break;
            }
            current = sole_argument(current)?;
            let open = call_open(current)?;
            width += flat_width(lim, current, open, open, None)?.0;
            closers += 1;
        }
        Some(headers)
    }

    pub(super) fn move_argument(self, lim: crate::Limits, room: usize, indent: usize, short: bool) -> bool {
        if self.min_prefix.is_some() {
            // A short caller permits a break before a method. Other callers must move the whole chain.
            !short
                && (room < usize::from(self.first)
                    || room >= usize::from(self.outer_limit)
                    || self.next_line_wraps(lim, room, indent))
        } else {
            self.wraps(lim, room, indent)
        }
    }

    fn next_line_wraps(self, lim: crate::Limits, room: usize, indent: usize) -> bool {
        self.min_prefix.is_some_and(|limit| room < usize::from(limit))
            && indent + usize::from(self.outer_limit) < lim.max
    }

    fn wraps(self, lim: crate::Limits, room: usize, indent: usize) -> bool {
        // A break inside the next method shortens this argument's first line.
        room < usize::from(self.first)
            || !self.next_line_wraps(lim, room, indent)
                && (usize::from(self.outer_limit)..usize::from(self.inner_limit)).contains(&room)
    }
}

/// Position of a nested method after its caller has chosen the argument line.
struct MethodPosition {
    indent: usize,
    column: usize,
    suffix: usize,
    breaks: usize,
}

impl MethodPosition {
    /// Return true when the first line ends at the receiver instead of an opening parenthesis.
    fn place(
        &mut self,
        lim: crate::Limits,
        chain: &Shape<'_>,
        headers: MethodHeaders,
        last: usize,
        short: bool,
    ) -> bool {
        let room = lim.max.saturating_sub(self.column + self.suffix);
        if headers.move_argument(lim, room, self.indent, short) {
            // The argument and its closing parenthesis each need a line.
            self.breaks += 2;
            self.column = self.indent;
            self.indent += 4;
            self.suffix = 1;
        }
        let split = chain.links > 1 && chain.split_at(lim, self.column, self.indent, self.suffix);
        let receiver_first = split && self.breaks == 0;
        if split {
            let keep_first = self.column + chain.receiver <= self.indent;
            self.breaks += chain.links - usize::from(keep_first);
            self.column = self.indent + last;
            self.indent += 4;
        } else {
            self.column += usize::from(headers.first);
        }
        self.suffix += 1;
        receiver_first
    }
}

impl LastMethod {
    /// A method that cannot fit on its own line can share the caller's line through its opening parenthesis.
    fn shares_line(&self, lim: crate::Limits, used: usize, continuation: usize) -> bool {
        if usize::from(self.through_open) > lim.call
            || used + usize::from(self.through_open) > lim.max
            || self.nested_method.is_some_and(|(head, tail)| {
                used + usize::from(head) <= lim.max && continuation + usize::from(tail) > lim.max
            })
        {
            return false;
        }
        let separate = continuation + usize::from(self.width) > lim.max;
        let together = used + usize::from(self.tall_width) > lim.max;
        // A callback with a single expression must need a break in both positions.
        if self.split_list && self.width != 0 && self.tall_width != 0 {
            return separate && (together || usize::from(self.tall_width) > lim.call + 1);
        }
        separate || together
    }

    /// A multiline cast has to leave room for the argument comma if the method moves down.
    pub(super) fn cast_fills_line(&self, lim: crate::Limits, call: SyntaxNode<'_>, indent: usize) -> bool {
        indent + usize::from(self.width) == lim.max
            && sole_argument(call)
                .and_then(sole_argument)
                .and_then(crate::binary::cast_operand)
                .is_some()
    }

    /// Sharing the caller's line prevents a break before any method in the argument.
    pub(super) fn fits_argument(&self, lim: crate::Limits, column: usize, indent: usize, suffix: usize) -> bool {
        indent + usize::from(self.inner_width) < lim.max && self.shares_line(lim, column + suffix, indent + suffix)
    }

    /// Measure the final method on a continuation line. Only a flat chain supplies the full argument width.
    #[expect(clippy::too_many_arguments, reason = "the line limits travel with the measured node")]
    fn measure(
        lim: crate::Limits,
        node: SyntaxNode<'_>,
        dot: usize,
        (method, open): (SyntaxNode<'_>, usize),
        argument: Option<SyntaxNode<'_>>,
        chain_width: Option<usize>,
        inner_width: u8,
        tries: usize,
    ) -> Option<Self> {
        let header = || flat_width(lim, node, dot, open, Some(dot));
        // A list with at least five lines can keep its opening beside the method.
        if let Some(width) = chain_width
            && let Some(group) = argument.and_then(|arg| {
                if width > lim.call
                    && let Some(group) = tall_sequence(lim, arg)
                {
                    return Some(group);
                }
                let (group, shape) = crate::macro_args::Shape::call(lim, arg)?;
                (shape.count >= 4).then_some(group)
            })
        {
            let (head, _) = flat_width(lim, node, dot, group.range().start + 1, Some(dot))?;
            return Some(Self {
                through_open: line_width(head),
                tall_width: line_width(width + tries),
                ..Self::default()
            });
        }
        if let Some(width) = chain_width
            && let Some(arg) = argument.filter(|arg| arg.text().contains(&b'{'))
            && let Some(branch) = if arg.kind() == NodeKind::Postfix {
                sole_argument(arg)
            } else {
                Some(arg)
            }
            && is_if(branch)
            && crate::layout::short_if_width(lim, branch).is_some()
        {
            // Beyond the margin a short conditional expands to five lines. Keep its opening brace with the method.
            let (head, _) = flat_width(lim, node, dot, branch.range().start, Some(dot))?;
            let brace = control_header_width(lim, branch)?;
            return Some(Self {
                through_open: line_width(head + brace),
                tall_width: line_width(width + tries),
                inner_width,
                ..Self::default()
            });
        }
        let braced = chain_width.is_some_and(|w| w > lim.call)
            && method.text().contains(&b'{')
            && method.child_nodes().last().is_some_and(keyword_block);
        // Moving the final method cannot save a line when its arguments still need separate lines.
        // Even a short chain can exhaust the remaining width inside a deeply nested block.
        if let Some(width) = chain_width
            && (width > lim.call || argument.is_none_or(|arg| flat_method_argument(lim, arg) || flat_call(lim, arg)))
            && (braced
                || argument
                    .filter(|&a| is_closure(a))
                    .and_then(closure_tail)
                    .and_then(macro_tail_width)
                    .is_some()
                || argument.is_none_or(|arg| {
                    matches!(arg.kind(), NodeKind::Path | NodeKind::Literal | NodeKind::Postfix)
                        || arg.kind() == NodeKind::Prefix && flat_method_argument(lim, arg)
                        || arg.kind() == NodeKind::Binary && !short_callee(method)
                        || range_argument(arg)
                        || arg.kind() == NodeKind::Aggregate
                            && arg.text().ends_with(b"}")
                            && operand_width(lim, arg).is_some()
                }))
        {
            let (through_open, before_method) = header()?;
            let argument_width = width.checked_sub(through_open + 1 + tries)?;
            // A nested call with three separate arguments can keep its opening on this line.
            let nested = argument
                .filter(|arg| arg.kind() == NodeKind::Postfix && tall_arguments(lim, *arg))
                .and_then(call_open);
            let inner = argument
                .filter(|_| argument_width > lim.call && nested.is_none())
                .and_then(|a0| wide_method(lim, a0));
            // A short method can keep the start of a binary expression on its own line.
            if through_open + tries > lim.call
                || !braced
                    && nested.is_none()
                    && inner.is_none()
                    && argument_width > lim.call
                    && argument.is_none_or(|arg| {
                        !is_closure(arg) && !range_argument(arg) && {
                            arg.kind() == NodeKind::Postfix
                                && (!method_call(arg) || sole_argument(arg).is_none())
                                && free_call_head(lim, arg, lim.call).is_none_or(|head| head <= lim.call)
                                || operand_width(lim, arg) != Some(argument_width)
                        }
                    })
            {
                return None;
            }
            // A function inside the last method can put its arguments on separate lines.
            // In that case the first line must also fit the function name and its opening parenthesis.
            let through_open = match nested {
                Some(end) => flat_width(lim, node, dot, end, None)?.0,
                None if argument.and_then(BlockPrefix::read) == Some(BlockPrefix::AsyncMove) => {
                    through_open + b"async move {".len()
                }
                None => through_open,
            };
            return Some(Self {
                // A final block can break inside its braces to keep the method beside its receiver.
                width: if braced && argument.is_none_or(nested_argument) && argument_width > lim.call {
                    lim.over
                } else {
                    line_width(width - before_method + tries)
                },
                through_open: line_width(through_open),
                nested_method: inner
                    .filter(|&(head, _, _)| head <= lim.call && through_open + head > lim.call)
                    .map(|(head, tail, _)| (line_width(through_open + head + 1), line_width(tail + 1))),
                tall_width: if nested.is_some() || argument.is_none() && tall_arguments(lim, method) {
                    // A final callback can replace its expression with an opening brace.
                    // Only the first row decides whether the whole argument list must split.
                    let header = if argument.is_none()
                        && argument_width <= lim.call
                        && let Some(arg) = last_argument(method).filter(|&arg| is_closure(arg))
                        && let Some(body) = closure_tail(arg)
                        && (arguments_width(lim, method, open) == Some(argument_width)
                            || body.kind() == NodeKind::Block
                                && closure_arguments(lim, method, open).is_some_and(|list| {
                                    list.call_tail
                                        && list.first.is_none()
                                        && usize::from(list.required) == argument_width
                                }))
                        && !method.children().skip(1).any(|e| {
                            matches!(e, Element::Node(n)
                            if n.range().start < arg.range().start && is_closure(n))
                        }) {
                        let body = block_tail(body).unwrap_or(body);
                        if body.kind() == NodeKind::Path
                            || body.kind() == NodeKind::Prefix && flat_method_argument(lim, body)
                        {
                            width.saturating_sub(operand_width(lim, body)?) + 1 + closure_reserve(arg)
                        } else {
                            closure_call_width(lim, body).map_or(width, |tail| width.saturating_sub(tail) + 1)
                        }
                    } else {
                        width
                    };
                    line_width(header + 2 * tries)
                } else {
                    0
                },
                inner_width,
                ..Self::default()
            });
        }
        let arg = argument?;
        // A multiline record and its two enclosing delimiters already take five lines.
        if let Some(width) = chain_width.filter(|&width| width > lim.call)
            && crate::layout::record_open(lim, arg).is_some()
            && !short_callee(method)
        {
            return Some(Self {
                through_open: line_width(header()?.0 + tries),
                tall_width: line_width(width + 1 + 2 * tries),
                ..Self::default()
            });
        }
        if arg.kind() != NodeKind::Expression || !arg.text().ends_with(b"}") {
            return None;
        }
        let group = arg.children().find_map(|c| match c {
            Element::Node(n) if n.kind() == NodeKind::TokenTree && n.text().starts_with(b"{") => Some(n),
            _ => None,
        })?;
        if !group.text().is_ascii() || group.text().contains(&b'\n') {
            return None;
        }
        let name = flat_width(lim, arg, arg.range().start, group.range().start, None)?.0;
        let (through_open, before_method) = header()?;
        let macro_width = name + 1 + group.range().len();
        Some(Self {
            width: line_width(through_open - before_method + macro_width + 1),
            through_open: line_width(through_open),
            macro_width: line_width(macro_width),
            ..Self::default()
        })
    }
}

impl<'s> Shape<'s> {
    /// Compare both positions in one walk. Each step visits the sole argument of a smaller call.
    fn move_packed(
        mut self,
        lim: crate::Limits,
        mut caller: SyntaxNode<'s>,
        column: usize,
        indent: usize,
        prefix: usize,
        suffix: usize,
    ) -> bool {
        let start = |column, indent| MethodPosition {
            column: column + prefix + 1,
            indent,
            suffix: suffix + 1,
            breaks: 0,
        };
        let mut here = start(column, indent);
        let mut below = start(indent, indent + 4);
        while let Some(headers) = self.packed {
            let Some(method) = sole_argument(caller) else {
                return false;
            };
            let Some(Element::Node(callee)) = method.children().next() else {
                return false;
            };
            let Some(name) = method_suffix(callee) else {
                return false;
            };
            // Include the dot and opening parenthesis on a separate method line.
            let last = name.len() + 2;
            let short = short_callee(caller);
            let receiver = here.place(lim, &self, headers, last, short);
            if below.place(lim, &self, headers, last, short) && !receiver {
                return true;
            }
            let Some(child) = sole_argument(method) else {
                // Moving the initializer itself costs one line.
                return here.breaks > below.breaks + 1;
            };
            let Some(chain) = Self::read(lim, child) else {
                return false;
            };
            caller = method;
            self = chain;
        }
        false
    }

    pub(super) fn read(lim: crate::Limits, node: SyntaxNode<'s>) -> Option<Self> {
        // Calling a returned function starts a new argument list. Measure its callee separately.
        if let Some(callee) = returned_function(node)
            && let Some((method, tries)) = before_tries(callee)
            && let Some(arg) = sole_argument(method)
            && (is_closure(arg)
                || arg.kind() == NodeKind::Literal && token_width(arg.text()).is_some_and(|w| w > lim.call)
                || crate::macro_args::call_group(chain_operand(arg))
                    .is_some_and(|g| g.text().contains(&b'\n') || g.range().len() <= lim.max))
            && let Some(open) = call_open(method)
        {
            let mut shape = Self::measure(lim, callee, true)?;
            shape.span = node.range();
            if is_closure(arg) {
                // The binding still reserves both argument lists when the body fits inline.
                if let Some(width) = operand_width(lim, node) {
                    shape.assignment_width = Some(width);
                }
                return Some(shape);
            }
            let prefix = flat_width(lim, method, open, open, None)?.0 + tries;
            shape.width = prefix;
            shape.final_call = Some(node);
            if crate::macro_args::call_group(arg).is_some_and(|g| g.text().starts_with(b"{"))
                && let Some((first, _)) = arg.text().split_once(|&b| b == b'\n')
            {
                shape.assignment_width = Some(prefix + token_width(first)? + 1);
            }
            return Some(shape);
        }
        Self::measure(lim, node, true)
    }

    fn measure(lim: crate::Limits, node: SyntaxNode<'s>, inspect_argument: bool) -> Option<Self> {
        let mut head = node;
        let mut root = node;
        let mut first_dot = None;
        let mut last_dot = None;
        let mut links = 0;
        let mut link_width = 0;
        let mut tries = 0;
        let mut call = None;
        let mut generic_break = None;
        let mut leading_comment = false;
        let mut empty_call = false;
        let mut returned = None;
        let mut commented = false;
        let mut before_dot = false;
        while head.kind() == NodeKind::Postfix {
            let mut children = head.children();
            let mut receiver = children.next()?;
            while matches!(receiver, Element::Node(n) if n.kind() == NodeKind::Attribute) {
                receiver = children.find(|e| !matches!(e, Element::Token(Kind::Whitespace, _)))?;
            }
            let Element::Node(receiver) = receiver else {
                return None;
            };
            let mut comment = false;
            let suffix = children.find(|e| match e {
                Element::Token(Kind::Whitespace, _) => false,
                Element::Token(Kind::LineComment(Doc::None) | Kind::BlockComment(Doc::None), _) => {
                    comment = true;
                    false
                }
                _ => true,
            });
            match suffix {
                Some(Element::Node(op)) if op.kind() == NodeKind::Operator && op.text() == b"?" => {
                    if first_dot.is_none() {
                        tries += 1;
                    } else if before_dot {
                        // The receiver takes the question mark before the comment.
                        commented |= comment;
                    }
                }
                Some(Element::Node(op)) if op.kind() == NodeKind::Operator && op.text() == b"." => {
                    let at = op.range().start;
                    before_dot = true;
                    commented |= comment;
                    root = receiver;
                    first_dot = Some(at);
                    last_dot.get_or_insert(at);
                    links += 1;
                    if let Some(callee) = returned_function(receiver)
                        && let Some((inner, inner_tries)) = before_tries(callee)
                        && (sole_argument(inner).is_some_and(|arg| {
                            arg.kind() == NodeKind::Literal
                                && (arg.range().len() > lim.call
                                    || inner_tries != 0 && receiver.text().ends_with(b"()"))
                        }) || call_open(inner).is_some()
                            && inner.text().ends_with(b"()")
                            && !inner.text().contains(&b'?')
                            && operand_width(lim, callee).is_some_and(|w| w <= lim.call))
                    {
                        head = receiver;
                        break;
                    }
                    if let Some(Element::Token(Kind::Ident | Kind::Keyword | Kind::Literal(_), name)) =
                        children.find(|c| !matches!(c, Element::Token(Kind::Whitespace, _)))
                    {
                        link_width += 1 + name.len();
                        if links == 1 {
                            generic_break = children.find_map(|c| match c {
                                Element::Node(n) if n.kind() == NodeKind::Generics => {
                                    crate::type_width::tuple_break(lim, n)
                                }
                                _ => None,
                            });
                        }
                    }
                }
                Some(Element::Token(Kind::Punct(b'('), r)) if first_dot.is_none() && call.is_none() => {
                    if receiver.kind() != NodeKind::Postfix {
                        return None;
                    }
                    // The tries before the call of a returned function belong to its callee.
                    if method_suffix(receiver).is_none() {
                        let width = flat_width(lim, head, r.start, head.range().end, None);
                        returned = Some((tries, width.map_or(1, |(full, callee)| full - callee)));
                    }
                    let first = children.find(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
                    leading_comment = matches!(first, Some(Element::Token(Kind::LineComment(_), _)));
                    if leading_comment || matches!(first, Some(Element::Node(_))) {
                        call = Some((head, r.end));
                    } else {
                        empty_call = true;
                    }
                }
                Some(Element::Token(Kind::Punct(b'['), _)) => {
                    // An index stays with the final field. Earlier fields still have their own chain limit.
                    if first_dot.is_none()
                        || method_suffix(receiver).is_none() && !method_call(receiver)
                        || !matches!(receiver.children().next(), Some(Element::Node(inner))
                            if method_suffix(inner).is_some() || method_call(inner))
                        || !operand_width(lim, receiver).is_some_and(|width| width > lim.call)
                    {
                        break;
                    }
                }
                _ => before_dot = false,
            }
            head = receiver;
        }
        let dot = first_dot?;
        let span = node.range();
        // A tuple with a multiline callback ends the receiver line. Only its header must fit beside a binding.
        let tuple = multiline_tuple(lim, head);
        let callback = if tuple && root.text().contains(&b'|') {
            closure_arguments(lim, root, root.range().start + 1).and_then(|list| list.tuple_header(lim))
        } else {
            None
        };
        // A comment between links forces a break even before the first dot.
        // Comments in arguments belong to the argument list.
        let broken = || {
            let end = root.range().end;
            Some(Self {
                span: span.clone(),
                receiver: match callback {
                    Some(width) => usize::from(width) + 2,
                    None => flat_width(lim, root, end, end, None).map_or(5, |(width, _)| width),
                },
                first_dot: dot,
                follow_receiver: false,
                root,
                width: lim.max + 1,
                links,
                closure: None,
                flat_closure: None,
                argument_chain: false,
                packed: None,
                assignment_width: None,
                closure_tries: None,
                final_call: None,
                tail_call: None,
                last_method: None,
            })
        };
        if commented || callback.is_some() {
            return broken();
        }
        if inspect_argument
            && let Some(group) = grouped_operand(root)
            && group.kind() == NodeKind::Binary
            && let Some(Element::Node(left)) = group.children().next()
            && left.kind() == NodeKind::Postfix
            && Self::measure(lim, left, false).is_some_and(|shape| shape.wraps(lim, 0))
        {
            return broken();
        }
        // A final call that wraps its arguments leaves only the opening delimiter on the receiver line.
        let argument = call.and_then(|(method, _)| sole_argument(method));
        // The argument list can stay beside the receiver even when the final closure needs a block.
        let closure_list = call
            .filter(|(method, _)| !leading_comment && argument.is_none() && method.text().contains(&b'|'))
            .and_then(|(method, open)| closure_arguments(lim, method, open));
        // A vertical callback list shares only its opening parenthesis with the enclosing chain.
        let nested_open = argument
            .filter(|arg| links > 1 && arg.kind() == NodeKind::Postfix && arg.text().contains(&b'|'))
            .and_then(|arg| {
                let open = call_open(arg)?;
                let list = closure_arguments(lim, arg, open)?;
                if usize::from(list.required) > lim.call {
                    return Some(open);
                }
                // The outer call can also move a nested method intact to the next line.
                let first = list
                    .first
                    .filter(|_| list.call_tail && method_call(arg) && sole_argument(arg).is_none())?;
                let prefix = flat_width(lim, arg, arg.range().start, open, None)?.0;
                (prefix + usize::from(first) > lim.call).then_some(arg.range().start)
            });
        let vertical_call = leading_comment
            || closure_list
                .as_ref()
                .is_some_and(|args| usize::from(args.required) > lim.call || args.first.is_some())
            || argument.is_none()
                && call.is_some_and(|(method, open)| {
                    multiline_call(lim, method) || closure_list.is_none() && contains_block_closure(lim, method, open)
                })
            || inspect_argument
                && links > 1
                && argument.is_some()
                && call.is_some_and(|(method, _)| !short_callee(method) && nested_chain_breaks(lim, method, None));
        let closure_list = closure_list.filter(|args| usize::from(args.required) <= lim.call);
        let end = call
            .filter(|_| {
                vertical_call
                    || links == 1
                        && !argument.is_some_and(|arg| {
                            (head.kind() == NodeKind::Expression || is_closure(arg))
                                && operand_width(lim, arg).is_some_and(|width| width <= lim.call)
                        })
            })
            .map_or(span.end, |(_, open)| open);
        let end = nested_open.map_or(end, |open| open.min(end));
        let end = generic_break.map_or(end, |open| open.min(end));
        let closure_body = argument
            .filter(|&arg| (links == 1 || end == span.end) && is_closure(arg))
            .and_then(closure_tail);
        // Measure the body without optional braces. A split can give the last method a full line.
        let first_row = argument
            .filter(|_| links > 1)
            .and_then(|a0| first_argument_row(lim, a0));
        let flat_tail = closure_body
            .filter(|_| links > 1 && first_row.is_none())
            .and_then(|body| {
                let tail = if body.kind() == NodeKind::Block {
                    block_tail(body)?
                } else {
                    body
                };
                predicate_width(lim, tail)
                    .or_else(|| flat_closure_body(lim, tail))
                    .or_else(|| method_tail_width(lim, tail))
                    .or_else(|| {
                        let block = sole_argument(tail).filter(|&arg| keyword_block(arg) && !is_closure(arg))?;
                        let (full, width) = block_call_width(lim, tail, block, 0)?;
                        (width <= lim.call).then_some(full)
                    })
                    .or_else(|| {
                        let Element::Node(callee) = tail.children().next()? else {
                            return None;
                        };
                        if tail.text().contains(&b'|')
                            || matches!(callee.children().next(), Some(Element::Node(n)) if n.kind() == NodeKind::Path)
                        {
                            return None;
                        }
                        short_chain(lim, tail)
                    })
                    .or_else(|| {
                        if tail.kind() != NodeKind::Postfix || !inline_call_body(lim, tail) {
                            return None;
                        }
                        // A call within the chain limit still needs the full width when the caller adds a comma.
                        let size = operand_width(lim, tail)?;
                        let (prefix, _) = flat_width(lim, node, dot, body.range().start, last_dot)?;
                        (prefix + size + 1 > lim.call).then_some(size)
                    })
            });
        let conditional = closure_body.and_then(|body| {
            // The enclosing call must see the same width after optional closure braces disappear.
            let expr = if !inspect_argument && body.kind() == NodeKind::Block {
                block_tail(body)?
            } else {
                body
            };
            if !is_if(expr) {
                return None;
            }
            let tail = crate::layout::short_if_width(lim, expr)?;
            let (prefix, receiver) = flat_width(lim, node, dot, body.range().start, last_dot)?;
            Some((prefix + usize::from(tail) + 1 + tries, receiver))
        });
        let match_head = closure_body.and_then(|a0| match_width(lim, a0));
        let record_head = closure_body.filter(|_| links > 1 && end == span.end).and_then(|body| {
            let record = if body.kind() == NodeKind::Block {
                block_tail(body)?
            } else {
                body
            };
            Some((body.range().start, record_start(lim, record)?))
        });
        let macro_tail = closure_body
            .filter(|_| links > 1)
            .and_then(|body| Some((body.range().start, macro_tail_width(body)?)));
        let single_body = closure_body.filter(|_| links == 1);
        let single_block = single_body.filter(|body| body.kind() == NodeKind::Block);
        let closure_body = closure_body
            .filter(|&body| flat_tail.is_some() || match_head.is_some() || multiline_closure_body(lim, body));
        let flat_list = closure_list.as_ref().filter(|list| {
            list.first.is_none()
                && list.call_tail
                && (links > 1
                    || root.kind() == NodeKind::Path && root.range().len() > 4
                    || call.is_some_and(|(method, _)| !tall_arguments(lim, method)))
        });
        let mut measured = if tuple {
            Some((lim.max + 1, lim.max + 1))
        } else if conditional.is_some() {
            conditional
        } else if links > 1
            && let Some(arg) = argument
            && let Some(row) = first_row
        {
            flat_width(lim, node, dot, arg.range().start, last_dot).map(|(open, receiver)| (open + row, receiver))
        } else if links > 1
            && let Some(block) = argument.filter(|a| a.kind() == NodeKind::Block && block_tail(*a).is_none())
        {
            // A block with statements shares its opening brace with the chain.
            flat_width(lim, node, dot, block.range().start, last_dot).map(|(open, receiver)| (open + 1, receiver))
        } else if links > 1
            && let Some(arg) = argument.filter(|a| a.text().starts_with(b"async") && BlockPrefix::read(*a).is_some())
            && let Some(body) = closure_tail(arg)
        {
            let (open, receiver) = flat_width(lim, node, dot, arg.range().start, last_dot)?;
            let first = if let Some(width) = block_value_width(lim, arg) {
                width + 1 + tries
            } else {
                flat_width(lim, arg, arg.range().start, body.range().start, None)?.0 + 2
            };
            Some((open + first, receiver))
        } else if links > 1
            && let Some(array) = argument.map(chain_operand).filter(|n| multiline_array(lim, *n))
        {
            // An array can share its opening bracket. A method on that array needs a separate argument line.
            let bracket = usize::from(array.kind() == NodeKind::Aggregate);
            flat_width(lim, node, dot, array.range().start + bracket, last_dot)
        } else if links == 1
            && let Some(arg) = argument
            && let Some(block) = single_block
            && block_tail(block).is_some_and(is_predicate)
            && let Some(width) = guard_width(lim, arg).filter(|&w| w <= lim.call)
        {
            // A short predicate can lose its braces when the method moves below its receiver.
            flat_width(lim, node, dot, arg.range().start, last_dot)
                .map(|(header, receiver)| (header + width + 1 + tries, receiver))
        } else if let Some(list) = flat_list
            && let Some((_, open)) = call
        {
            flat_width(lim, node, dot, open, last_dot).map(|(w, r)| (w + usize::from(list.required) + 1 + tries, r))
        } else if let Some((start, tail)) = macro_tail {
            flat_width(lim, node, dot, start, last_dot).map(|(width, receiver)| (width + tail + 1, receiver))
        } else if links > 1
            && let Some(first) = closure_list.as_ref().and_then(|args| args.first)
        {
            flat_width(lim, node, dot, end, last_dot).map(|(width, receiver)| (width + usize::from(first), receiver))
        } else if let Some((start, _)) = record_head {
            flat_width(lim, node, dot, start, last_dot).map(|(width, receiver)| (width + 1, receiver))
        } else if links > 1
            && end == span.end
            && let Some((brace, _)) = argument.and_then(|a0| record_header(lim, a0))
        {
            measure_flat(lim, node, dot, brace, last_dot, true).map(|(width, receiver)| (width + 2, receiver))
        } else if let Some(body) = closure_body.filter(|_| end == span.end) {
            flat_width(lim, node, dot, body.range().start, last_dot).map(|(width, receiver)| (width + 1, receiver))
        } else {
            // A closure inside a tuple can lose its braces before the chain chooses a line.
            let nested_closure =
                root.kind() == NodeKind::Aggregate && root.text().starts_with(b"(") && root.text().contains(&b'|')
                    || argument.is_none()
                        && closure_list.is_none()
                        && node.text().contains(&b'|')
                        && call.is_some_and(|(method, open)| {
                            method.children().any(|c| {
                        matches!(c, Element::Node(n) if n.range().start >= open && n.kind() == NodeKind::Aggregate
                        && n.text().starts_with(b"(") && n.text().contains(&b'|'))
                    })
                        });
            measure_flat(lim, node, dot, end, last_dot, nested_closure).or_else(|| {
                // A multiline final argument can still leave a receiver and method names that exceed the chain width.
                let (method, open) = call?;
                // Only the opening brace counts against the chain limit. Reserve the closing parenthesis for line fit.
                if links > 1
                    && argument.is_none()
                    && let Some(arg) = last_argument(method).filter(|n| n.kind() == NodeKind::Block)
                    && let Some(block) = BlockArgument::read(lim, method, open, arg, false)
                    && let Some((prefix, receiver)) = flat_width(lim, node, dot, open, last_dot)
                {
                    let header = prefix + usize::from(block.preceding) + 1;
                    if header > lim.call && !block.vertical(lim, lim.call, 0) {
                        return Some((header + 1, receiver));
                    }
                }
                // A wrapper around a vertical method still contributes both names to the chain.
                // The argument check below can move the method below the wrapper.
                if links > 1
                    && let Some(wrapper) = argument.filter(|&a| function_open(a).is_some())
                    && let Some(inner) = sole_argument(wrapper)
                    && method_call(inner)
                    && multiline_call(lim, inner)
                    && let Some(first) = call_open(inner)
                    && let Some(header) = flat_width(lim, node, dot, first, last_dot)
                {
                    return Some(header);
                }
                (open < end).then(|| flat_width(lim, node, dot, open, last_dot))?
            })
        };
        // An attribute on an earlier argument takes its own row, so each link takes a row.
        if links > 1
            && let Some(last) = last_dot
            && node
                .descendants()
                .any(|n| n.kind() == NodeKind::Attribute && n.range().start > dot && n.range().end <= last)
        {
            return broken();
        }
        // Only the last method can put part of its argument below an inline chain.
        if measured.is_none()
            && links > 1
            && let Some(last) = last_dot
            && node.descendants().take_while(|n| n.range().start < last).any(|n| {
                n.range().start > dot
                    && n.range().end <= last
                    && n.kind() == NodeKind::TokenTree
                    && crate::macro_args::Shape::measure(lim, n)
                        .map_or_else(|| crate::macro_args::block_group(n), |shape| shape.wraps_arguments)
            })
        {
            return broken();
        }
        if measured.is_none()
            && let Some(last) = last_dot
            && (links > 1
                && node.text().contains(&b'/')
                && node
                    .tokens()
                    .take_while(|(_, r)| r.start < last)
                    .any(|(k, r)| r.start > dot && matches!(k, Kind::LineComment(_)))
                || node.descendants().take_while(|n| n.range().start < last).any(|n| {
                    n.range().end <= last
                        && (n.range().start > dot && n.kind() == NodeKind::Expression && BlockPrefix::read(n).is_some()
                            || is_closure(n)
                                && closure_head(lim, n)
                                    .is_some_and(|h| h.typed_body.is_some() && usize::from(h.width) >= lim.call)
                            || n.kind() == NodeKind::Pattern && n.text().contains(&b'{') && n.range().start > dot
                            || n.kind() == NodeKind::Literal && n.text().contains(&b'\n')
                            || n.kind() == NodeKind::Postfix && long_argument_list(lim, n))
                }))
        {
            measured = Some((lim.max + 1, flat_width(lim, node, dot, dot, None).map_or(5, |(w, _)| w)));
        }
        // A receiver with an unknown flat width can still break while its arguments print.
        if measured.is_none() && links == 1 && !crate::layout::block_argument(lim, root) {
            return None;
        }
        let (mut width, receiver) = measured.unwrap_or_else(|| {
            (
                link_width,
                flat_width(lim, node, dot, dot, None).map_or(5, |(width, _)| width),
            )
        });
        let flat_closure = if let Some((arg, body)) = argument.zip(single_body)
            && let Some((_, open)) = call
        {
            ClosureCall::read(
                lim,
                node,
                arg,
                body,
                receiver,
                open,
                (end == open).then_some(width),
                tries,
            )
            .map(ClosureWidth::Call)
        } else if links > 1 && width <= lim.call && end == span.end && macro_tail.is_none() {
            argument.filter(|&arg| is_closure(arg)).and_then(|arg| {
                if let Some((_, head)) = record_head {
                    return Some(ClosureWidth::Record {
                        full: line_width(width + head - 1),
                        tries: line_width(tries),
                    });
                }
                if let Some(head) = match_head {
                    return Some(ClosureWidth::MatchHeader {
                        full: line_width(width + head - 1),
                        head: closure_head(lim, arg)?,
                        tries: line_width(tries),
                    });
                }
                let method_line = |body: SyntaxNode<'_>, tail: usize| {
                    let (_, before_method) = flat_width(lim, node, last_dot?, body.range().start, last_dot)?;
                    let full = width + tail + 2 * tries;
                    Some(ClosureWidth::Method {
                        full: line_width(full),
                        method: line_width(full.saturating_sub(before_method)),
                    })
                };
                if let Some(tail) = flat_tail {
                    let body = closure_body?;
                    if tail > lim.call
                        && sole_argument(block_tail(body).unwrap_or(body)).is_some_and(|n| {
                            function_open(n)
                                .and_then(|open| flat_width(lim, n, open, open, None))
                                .is_some_and(|(head, _)| head <= lim.call)
                                && operand_width(lim, n).is_none_or(|w| w > lim.call)
                        })
                    {
                        return Some(ClosureWidth::Value(line_width(width + tail + tries)));
                    }
                    return method_line(body, tail);
                }
                for child in arg.children() {
                    match child {
                        Element::Node(n) if n.kind() == NodeKind::Type => break,
                        Element::Node(n) if n.kind() == NodeKind::Block => {
                            // Replace the opening brace with the tail. Only a flat value needs a closing parenthesis here.
                            if let Some(tail) = single_tail_width(lim, n, true) {
                                if block_tail(n).is_some_and(is_predicate) {
                                    return method_line(n, usize::from(tail));
                                }
                                return Some(ClosureWidth::Value(line_width(width + usize::from(tail) + tries)));
                            }
                            return None;
                        }
                        _ => {}
                    }
                }
                None
            })
        } else {
            None
        };
        // The last method can keep its opening delimiter on this line even when its argument breaks.
        // Inspect one level only. Its full chain width includes all deeper calls.
        let mut inner_receiver = None;
        let (argument_chain, inner_width) = argument
            .filter(|arg| inspect_argument && arg.range().len() > 30)
            .map(chain_operand)
            .filter(|arg| arg.kind() == NodeKind::Postfix)
            .and_then(|arg| Self::measure(lim, arg, false))
            .map_or((false, 0), |s| {
                if s.links > 1 {
                    if s.links >= 4 && !s.wraps(lim, 0) {
                        inner_receiver = Some(s.receiver);
                    }
                    (s.wraps(lim, 0), line_width(s.width))
                } else if s.receiver_call() {
                    // The outer call can share a line only if the nested method stays with its receiver.
                    let required = s.assignment_width.or_else(|| {
                        let arg = s.final_call?;
                        sole_argument(arg).filter(|a| a.kind() == NodeKind::Postfix && !multiline_call(lim, *a))?;
                        operand_width(lim, arg)
                    });
                    (s.receiver_wraps(lim), line_width(required.unwrap_or(s.width)))
                } else {
                    (false, 0)
                }
            });
        let mut closure = None;
        let mut outer_break = None;
        if measured.is_some()
            && links > 1
            && width > lim.call
            && let Some((_, open)) = call
            && end > open
            && let Some(argument) = argument
        {
            let direct = is_closure(argument);
            let callback = if direct {
                closure_head(lim, argument)
                    .filter(|h| h.block || usize::from(h.match_width) > lim.call)
                    .map(|head| (0, head))
            } else if argument.kind() == NodeKind::Postfix {
                method_closure(lim, argument)
            } else {
                None
            };
            if let Some((nested, head)) = callback {
                closure = Some(ChainClosure {
                    outer: line_width(flat_width(lim, node, dot, open, last_dot)?.0),
                    nested,
                    head,
                });
            } else if argument_chain {
                // Only the final argument can overflow on the receiver. An earlier block can force every link down.
                let Some((through, _)) = flat_width(lim, node, dot, open, last_dot) else {
                    return broken();
                };
                width = through;
            } else if !direct && let Some(group) = argument_break(lim, argument, true) {
                width = flat_width(lim, node, dot, group, last_dot)?.0;
                // The two enclosing calls reserve their closing parentheses. If the inner
                // opening no longer fits, the outer function breaks its argument instead.
                let wrapper =
                    function_open(argument).filter(|&outer| group > outer && sole_argument(argument).is_some());
                if wrapper.is_none()
                    && let Some(inner) =
                        sole_argument(argument).filter(|&inner| method_call(inner) && tall_arguments(lim, inner))
                    && let Some(inner_open) = call_open(inner)
                    && group < inner_open
                {
                    // The method can split its own list before its wrapper moves the argument.
                    width = flat_width(lim, node, dot, inner_open, last_dot)?.0;
                }
                let split_list = if width + tries > lim.call {
                    function_open(argument_value(argument)) == Some(group)
                } else {
                    crate::macro_args::call_group(sole_argument(argument).unwrap_or(argument)).is_some()
                };
                if split_list {
                    let inner_open = if let Some(outer) = wrapper {
                        line_width(flat_width(lim, node, dot, outer, last_dot)?.0 + 1 + 3 * tries)
                    } else {
                        0
                    };
                    outer_break = Some(LastMethod {
                        through_open: line_width(flat_width(lim, node, dot, open, last_dot)?.0 + tries),
                        tall_width: line_width(width + 1 + usize::from(wrapper.is_some()) + 3 * tries),
                        inner_open,
                        split_list: true,
                        ..LastMethod::default()
                    });
                } else if let Some(outer) = wrapper {
                    outer_break = Some(LastMethod {
                        through_open: line_width(flat_width(lim, node, dot, outer, last_dot)?.0 + tries),
                        tall_width: line_width(width + 2 + tries),
                        ..LastMethod::default()
                    });
                }
            }
        }
        let array_break = head.kind() == NodeKind::Aggregate
            && head.text().starts_with(b"[")
            && receiver > lim.call + 2
            && head
                .children()
                .any(|c| matches!(c, Element::Token(Kind::Punct(b','), _)));
        // Rustfmt fits the callee of a returned function before it adds the returned call (`rewrite_call`). Only the
        // tries of the callee count again, and the columns of the returned call hold them.
        let method_tries = returned.map_or(2 * tries, |(outer, call)| (2 * (tries - outer)).saturating_sub(call));
        // A field or await reserves each try once. A single method also reserves it when fitting the call.
        let try_width = if links > 1 || call.is_none() && !empty_call {
            tries
        } else if end == span.end {
            method_tries
        } else {
            // A vertical argument list reserves the try at its opening. A callback has its own reserve.
            usize::from(argument.is_none()) * tries
        };
        let mut closure_tries = None;
        let assignment_width = if let Some(ClosureWidth::Call(call)) = flat_closure {
            Some(call.together())
        } else if let Some((full, _)) = conditional {
            Some(full + tries)
        } else if links == 1 && flat_list.is_some() {
            Some(width + 2 * tries)
        } else if let Some(list) = &closure_list
            && let Some(first) = list.first
        {
            // A chain already counts the first argument line. The method and receiver also reserve each try.
            let open = if links == 1 {
                width
            } else {
                width.saturating_sub(usize::from(first))
            };
            let header = open + usize::from(list.required) + 1 + 3 * tries;
            if links > 1 {
                (width + tries <= lim.call).then_some(header)
            } else if list.call_tail
                && receiver > 4
                && call.is_some_and(|(method, _)| {
                    !tall_arguments(lim, method)
                        && (tries == 0
                            || !last_argument(method)
                                .and_then(closure_tail)
                                .is_some_and(|a0| tall_callback(lim, a0)))
                })
            {
                width = header - try_width;
                None
            } else {
                closure_tries = Some(line_width(tries));
                width += tries;
                Some(header)
            }
        } else if links > 1 && vertical_call {
            // A vertical list leaves the chain through its opening parenthesis on the assignment line.
            (width + tries <= lim.call).then_some(width + tries)
        } else if let Some(arg) = argument.filter(|&a| is_closure(a))
            && let Some(head) = closure_head(lim, arg).filter(|h| {
                h.block
                    || matches!(flat_closure, Some(ClosureWidth::Record { .. }))
                    || single_block
                        .and_then(block_tail)
                        .is_some_and(|a0| multiline_closure_body(lim, a0))
            })
            && let Some((open, _)) = measure_flat(
                lim,
                node,
                dot,
                arg.range().start,
                last_dot,
                root.kind() == NodeKind::Aggregate,
            )
        {
            let first = open + usize::from(head.width) + 1;
            if links == 1 {
                closure_tries = Some(line_width(tries));
                width = open + tries;
            }
            (usize::from(head.width) < lim.call && (links == 1 || first + tries <= lim.call))
                .then_some(first + usize::from(head.reserve) + 1 + 3 * tries)
        } else if links == 1 && call.is_none() && (empty_call || tries != 0) && !multiline_call(lim, root) {
            Some(width + try_width)
        } else if links == 1
            && closure_body.is_none()
            && (argument.is_some_and(|arg| {
                is_closure(arg)
                    || flat_method_argument(lim, arg) && !multiline_tuple(lim, root) && !multiline_call(lim, root)
            }) || argument.is_none() && call.is_some_and(|(method, _)| returned_function(method).is_some()))
        {
            // Rustfmt reserves each try when it fits the receiver and again when it fits the method.
            if tries != 0
                && let Some((method, _)) = call
                && let Some((w, _)) = argument
                    .filter(|&arg| is_closure(arg))
                    .and_then(|arg| block_call_width(lim, method, arg, tries))
            {
                Some(w + 2 * tries)
            } else {
                // The closing parenthesis replaces the opening brace when the closure prints on one line.
                let tail = single_block
                    .and_then(block_tail)
                    .and_then(|a0| closure_call_width(lim, a0));
                flat_width(lim, node, dot, span.end, last_dot)
                    .map(|(width, _)| width + tail.map_or(0, |body| body + tries) + method_tries)
            }
        } else {
            None
        };
        let last_method = call.filter(|_| inspect_argument && links > 1).and_then(|call| {
            // A vertical cast operand or a list with a nested block already takes at least five rows.
            if width > lim.call
                && (argument
                    .and_then(crate::binary::cast_operand)
                    .and_then(|n| Self::measure(lim, n, false))
                    .is_some_and(|s| s.links > 1 && s.wraps(lim, 0))
                    || argument.is_none()
                        && tall_arguments(lim, call.0)
                        && call.0.child_nodes().skip(1).any(|arg| {
                            method_call(arg)
                                && sole_argument(arg).is_some_and(is_closure)
                                && operand_width(lim, arg).is_none()
                        }))
            {
                return Some(LastMethod {
                    through_open: line_width(flat_width(lim, node, last_dot?, call.1, last_dot)?.0 + tries),
                    width: lim.over,
                    ..LastMethod::default()
                });
            }
            if width > lim.call
                && let Some(inner) =
                    argument.filter(|&n| method_call(n) && n.child_nodes().nth(3).is_some() && tall_arguments(lim, n))
                && let Some(last) = last_argument(inner).filter(|&n| is_closure(n))
                && closure_head(lim, last).is_some_and(|h| h.block)
            {
                return Some(LastMethod {
                    through_open: line_width(flat_width(lim, node, last_dot?, call_open(inner)?, last_dot)?.0 + tries),
                    width: lim.over,
                    ..LastMethod::default()
                });
            }
            if flat_list.is_some() && !tall_arguments(lim, call.0) {
                return None;
            }
            // Keeping the list together saves a line only when the callback body fits
            // one level below a separate method.
            if let Some(list) = &closure_list
                && argument.is_none()
                && let Some(arg) = call.0.child_nodes().last()
                && let Some(tail) = closure_tail(arg).and_then(block_tail)
                && (tail.kind() == NodeKind::Binary && !is_predicate(tail)
                    || function_open(tail).is_some() && sole_argument(tail).is_none() && !multiline_call(lim, tail))
                && let Some(body) = guard_width(lim, tail).or_else(|| operand_width(lim, tail))
                && (list.first.is_some() || body > lim.call)
                && let Some((through, _)) = flat_width(lim, node, last_dot?, call.1, last_dot)
            {
                return Some(LastMethod {
                    width: line_width(4 + body),
                    through_open: line_width(through + tries),
                    split_list: true,
                    tall_width: line_width(through + usize::from(list.required) + 1 + tries),
                    ..LastMethod::default()
                });
            }
            // A short method can put four or more inner links below their receiver.
            if let Some(receiver) = inner_receiver
                && width > lim.call
                && short_callee(call.0)
            {
                let (open, _) = flat_width(lim, node, last_dot?, call.1, last_dot)?;
                return Some(LastMethod {
                    through_open: line_width(open + receiver + tries),
                    tall_width: line_width(width + tries),
                    ..LastMethod::default()
                });
            }
            // A nested method can move below the final opening parenthesis. Its own argument
            // list can break first, so only the nested method name and opening must fit here.
            if argument_chain
                && width <= lim.call
                && usize::from(inner_width) > lim.max
                && let Some(inner) = argument
                && let Some(Element::Node(callee)) = inner.children().next()
                && let Some(method) = method_suffix(callee)
                && let Some(value) = sole_argument(inner).filter(|v| v.kind() == NodeKind::Postfix && method_call(*v))
                && let Some(len) = operand_width(lim, value)
                && let Some((open, _)) = flat_width(lim, inner, inner.range().start, value.range().start, None)
                && open <= lim.call
                && width + open > lim.call
                && open + len + 1 == usize::from(inner_width)
                && inline_chain(lim, value, len, lim.max, false)
            {
                // The inner method can keep its receiver only if its argument fits one indent below.
                return Some(LastMethod {
                    width: line_width(4 + method.len() + 3 + len),
                    through_open: line_width(width + tries),
                    split_list: true,
                    inner_width: line_width(4 + len),
                    ..LastMethod::default()
                });
            }
            if (width > lim.call || closure_list.is_some() || argument.is_some_and(is_closure))
                && !argument_chain
                && !matches!(flat_closure, Some(ClosureWidth::Method { method, .. }) if usize::from(method) <= lim.max)
                && let Some(required) =
                    first_row.or_else(|| overflow_header(lim, call.0, argument, closure_list.as_ref()))
                && let Some((through, before)) = flat_width(lim, node, last_dot?, call.1, last_dot)
                && through + tries <= lim.call
                && (through + required > lim.call || first_row.is_none())
            {
                let flat = first_row.is_some()
                    && argument.is_some_and(|arg| {
                        is_closure(arg)
                            && closure_head(lim, arg)
                                .is_some_and(|h| h.typed_body.is_some_and(|w| usize::from(w) < lim.max + 1))
                    });
                return Some(LastMethod {
                    width: if flat {
                        line_width(width.checked_sub(before)? + tries)
                    } else {
                        0
                    },
                    through_open: line_width(through + tries),
                    split_list: true,
                    tall_width: if flat {
                        0
                    } else {
                        line_width(through + required + 1 + tries)
                    },
                    ..LastMethod::default()
                });
            }
            // Three separate arguments can keep the method on its receiver. Count the closing parenthesis here.
            let chain_width = if let Some(list) = &closure_list
                && let Some(first) = list.first
                && tall_arguments(lim, call.0)
            {
                Some(width + usize::from(list.required - first) + 1 + tries)
            } else {
                (end == span.end && !argument_chain).then_some(width)
            };
            outer_break
                .or_else(|| LastMethod::measure(lim, node, last_dot?, call, argument, chain_width, inner_width, tries))
        });
        Some(Self {
            first_dot: dot,
            root,
            follow_receiver: measured.is_none(),
            closure,
            flat_closure,
            argument_chain,
            packed: if inspect_argument
                && call.is_some()
                && span.len() > 40
                && node.text().contains(&b',')
                && (vertical_call || argument.is_some_and(|arg| arg.kind() == NodeKind::Postfix && method_call(arg)))
            {
                MethodHeaders::read(lim, node, links > 1)
            } else {
                None
            },
            width: width + try_width,
            receiver: if array_break { 1 } else { receiver },
            links,
            assignment_width,
            closure_tries,
            last_method,
            final_call: call
                .filter(|(method, _)| {
                    links == 1
                        && end != span.end
                        && closure_body.is_none()
                        && !vertical_call
                        && (argument.is_some() || flat_list.is_some() || !tall_arguments(lim, *method))
                })
                .map(|_| node),
            tail_call: call.map(|(method, _)| method),
            span,
        })
    }

    /// A short outer call can share the first line of a receiver that breaks inside its own arguments.
    pub(super) fn receiver_wraps(&self, lim: crate::Limits) -> bool {
        multiline_array(lim, self.root)
            || crate::macro_args::Shape::call(lim, self.root).is_some_and(|(_, shape)| shape.wraps_arguments)
            || self.follow_receiver
                && (self.root.kind() == NodeKind::Postfix && crate::layout::block_argument(lim, self.root)
                    || crate::layout::record_open(lim, self.root).is_some())
            || self.receiver > lim.call
                && (multiline_call(lim, self.root) || crate::layout::block_argument(lim, self.root))
            || self.root.kind() == NodeKind::Postfix
                && self.root.text().contains(&b'|')
                && self
                    .root
                    .child_nodes()
                    .skip(1)
                    .filter(|&n| is_closure(n))
                    .nth(1)
                    .is_some()
                && tall_arguments(lim, self.root)
    }

    /// A record in a receiver call shares its opening line until the receiver itself must break.
    pub(super) fn record_receiver(&self, lim: crate::Limits) -> Option<u8> {
        if self.root.kind() != NodeKind::Postfix || self.root.range().len() < 30 || !self.root.text().contains(&b'{') {
            return None;
        }
        function_open(self.root)?;
        let (header, prefix) = record_call_head(lim, self.root, sole_argument(self.root)?)?;
        (header > lim.call && header.saturating_sub(prefix) <= lim.call).then_some(line_width(header + 1))
    }

    /// A method on an async block must fit as a unit or start on a new argument line.
    pub(super) fn block_method(&self, lim: crate::Limits) -> Option<BlockArgument> {
        if self.links != 1
            || self.root.kind() != NodeKind::Expression
            || BlockPrefix::read(self.root) != Some(BlockPrefix::AsyncMove)
        {
            return None;
        }
        let width = block_value_width(lim, self.root).map(line_width);
        Some(BlockArgument {
            header: if width.is_some() {
                line_width(self.width)
            } else {
                lim.over
            },
            width,
            prefix: BlockPrefix::AsyncMove,
            preceding: 0,
            extend: false,
            method: true,
        })
    }

    /// A method on a multiline literal starts below its first row.
    pub(super) fn literal_row(&self) -> Option<u8> {
        if self.root.kind() != NodeKind::Literal {
            return None;
        }
        let (first, _) = self.root.text().split_once(|&b| b == b'\n')?;
        token_width(first).map(line_width)
    }

    pub(super) fn string_receiver_overflows(
        &self,
        lim: crate::Limits,
        indent: usize,
        style: crate::StyleEdition,
    ) -> bool {
        self.root.kind() == NodeKind::Literal
            && self.root.text().starts_with(b"\"")
            && self.root.text().contains(&b'\n')
            && string_overflow(lim, self.root.text(), indent, style, true)
    }

    /// Measure the whole chain before a short caller moves a receiver with a block and a try operator.
    pub(super) fn block_receiver_width(&self) -> Option<u8> {
        if self.links != 1 || !self.root.text().ends_with(b"?") {
            return None;
        }
        let (call, _) = before_tries(self.root)?;
        BlockPrefix::read(sole_argument(call)?)?;
        Some(line_width(self.width))
    }

    /// A final method can exhaust a short caller's argument budget even when the receiver fits.
    pub(super) fn wide_receiver_call(&self, lim: crate::Limits) -> bool {
        self.links == 1 && self.width > lim.call && self.receiver_call()
    }

    pub(super) fn receiver_call(&self) -> bool {
        self.root.kind() == NodeKind::Postfix && self.root.text().ends_with(b")")
            || self.root.kind() == NodeKind::Expression
                && self.root.child_nodes().any(|n| n.kind() == NodeKind::TokenTree)
    }

    pub(super) fn wraps(&self, lim: crate::Limits, column: usize) -> bool {
        let width = self
            .closure
            .as_ref()
            .and_then(|call| call.break_width(lim, column))
            .unwrap_or(self.width);
        width + column > lim.max
            || self.links > 1 && width > lim.call && !self.nested_overflow(lim)
            || match self.flat_closure {
                Some(ClosureWidth::Value(full) | ClosureWidth::Method { full, .. }) => {
                    usize::from(full) > lim.call && column + usize::from(full) <= lim.max
                }
                Some(ClosureWidth::Record { full, tries }) => {
                    column != 0
                        && usize::from(full) + usize::from(tries) > lim.call
                        && column + usize::from(full) + 1 + 3 * usize::from(tries) <= lim.max
                }
                // An outer call can still put the arguments on separate lines during a provisional measurement.
                Some(ClosureWidth::MatchHeader { full, .. }) => {
                    column != 0 && usize::from(full) > lim.call && column + usize::from(full) < lim.max
                }
                Some(ClosureWidth::Call(_)) | None => false,
            }
    }

    /// Whether the last method keeps a sole nested call that passes the call width on the chain row: the call breaks
    /// below the receiver too (`last_item_shape` of rustfmt), and the chain through its opening parenthesis fits the
    /// chain width.
    fn nested_overflow(&self, lim: crate::Limits) -> bool {
        let Some((call, tries)) = self.tail_call.and_then(before_tries) else {
            return false;
        };
        let Some(arg) = sole_argument(call) else {
            return false;
        };
        let inner = chain_operand(arg);
        if inner.kind() != NodeKind::Postfix || method_call(inner) {
            return false;
        }
        // The first row runs through the opening delimiter of each nested sole call (`could_fit_single_line`).
        let Some(mut end) = function_open(inner) else {
            return false;
        };
        let mut node = inner;
        while let Some(next) = sole_argument(node).map(chain_operand) {
            if let Some((call, _)) = before_tries(next)
                && let Some(open) = call_open(call).filter(|_| call.text().ends_with(b")"))
            {
                (node, end) = (call, open);
                continue;
            }
            if let Some(group) = crate::macro_args::call_group(next) {
                end = group.range().start + 1;
            }
            break;
        }
        let Some((head, _)) = flat_width(lim, arg, end, end, None) else {
            return false;
        };
        let Some((prefix, _)) = call_open(call).and_then(|open| flat_width(lim, call, open, open, None)) else {
            return false;
        };
        operand_width(lim, arg).is_some_and(|width| width > lim.call) && prefix + head + tries <= lim.call
    }

    /// A sole array element can keep its receiver beside the bracket when at least two links need new rows.
    pub(super) fn split_in_array(&self, room: usize) -> bool {
        self.links > 1 && self.receiver < room && self.width >= room
    }

    /// A short outer call can keep the receiver when the inner links take the following rows.
    pub(super) fn split_in_argument(&self, lim: crate::Limits, indent: usize) -> bool {
        self.links >= 4 && self.width <= lim.call
            || self.links == 1
                && (self.root.text().ends_with(b"?") && self.width > lim.call
                    || self.final_call.is_some_and(|call| {
                        sole_argument(call).is_some_and(|arg| {
                            method_call(arg) && operand_width(lim, arg).is_some_and(|w| w > lim.call)
                                || crate::macro_args::Shape::call(lim, arg)
                                    .is_some_and(|(_, shape)| !shape.wraps_arguments)
                                    && operand_width(lim, call).is_some_and(|w| indent + w >= lim.max)
                        }) && operand_width(lim, call)
                            .is_some_and(|w| indent + w.saturating_sub(self.receiver) < lim.max)
                    }))
            || self.links > 1
                && self
                    .last_method
                    .is_some_and(|m| m.tall_width != 0 && m.width != 0 && !m.split_list)
    }

    /// A callback can keep its header beside the caller if the final method needs a block on its own line.
    pub(super) fn callback_method(&self, lim: crate::Limits) -> Option<(u8, u8)> {
        match self.flat_closure {
            Some(ClosureWidth::Method { full, method }) if usize::from(full) > lim.call => {
                Some((line_width(self.width), method))
            }
            _ => None,
        }
    }

    pub(super) fn method_body(&self) -> bool {
        matches!(self.flat_closure, Some(ClosureWidth::Method { .. }))
    }

    pub(super) fn closure_call(&self) -> Option<ClosureCall> {
        match self.flat_closure {
            Some(ClosureWidth::Call(call)) => Some(call),
            _ => None,
        }
    }

    /// A condition must budget the full closure even when its block stays on a separate line.
    pub(super) fn closure_width(&self) -> Option<usize> {
        match self.flat_closure {
            Some(ClosureWidth::Value(width) | ClosureWidth::Method { full: width, .. }) => Some(usize::from(width)),
            _ => None,
        }
    }

    /// A match can stay beside the parameters or move inside a block.
    /// Keep the method prefix separate until the outer call supplies its column.
    pub(super) fn match_closure(&self, lim: crate::Limits, value: SyntaxNode<'_>) -> Option<(u8, ClosureHead)> {
        if self.links < 2 || !value.text().contains(&b'|') {
            return None;
        }
        let (method, tries) = before_tries(value)?;
        let closure = sole_argument(method).filter(|&a| is_closure(a))?;
        let mut head = closure_head(lim, closure).filter(|h| h.match_width != 0)?;
        head.method_tries = line_width(tries);
        let open = flat_width(lim, value, self.first_dot, closure.range().start, None)?.0;
        Some((line_width(open), head))
    }

    /// A function with a vertical list still shares its name with the preceding method.
    pub(super) fn nested_function(&self, lim: crate::Limits, value: SyntaxNode<'_>) -> Option<(u8, u8, u8)> {
        if self.links != 1 || value.range().len() <= 20 || !method_call(value) {
            return None;
        }
        let mut function = sole_argument(value)?;
        if function.kind() == NodeKind::Prefix && function.text().starts_with(b"&") {
            function = chain_operand(function);
            if !function.text().starts_with(b"[") {
                return None;
            }
        }
        let open = if function.kind() == NodeKind::Aggregate && function.text().starts_with(b"[") {
            function.range().start + 1
        } else {
            function_open(function)?
        };
        let mut end = open;
        if !tall_arguments(lim, function) && !multiline_call(lim, function) {
            // A single wrapper can keep the next function name when that function splits its own list.
            if let Some(inner) = sole_argument(function)
                && let Some(next) = function_open(inner)
                && inner
                    .children()
                    .any(|c| matches!(c, Element::Token(Kind::Punct(b','), _)))
            {
                end = next;
            } else if function.kind() != NodeKind::Postfix {
                return None;
            }
            let (width, first) = flat_width(lim, function, end, function.range().end, None)?;
            if width <= lim.call || first > lim.call {
                return None;
            }
        }
        let (full, prefix) = flat_width(lim, value, function.range().start, end, None)?;
        // Reserve a closing parenthesis for each function that remains on this row.
        Some((line_width(prefix), line_width(full), 1 + u8::from(end != open)))
    }

    /// A method can take a second method chain that ends in a match closure.
    /// Keep the outer prefix separate until the inner method chooses its first break.
    pub(super) fn nested_match(&self, lim: crate::Limits, value: SyntaxNode<'s>) -> Option<(u8, u8, ClosureHead)> {
        if self.links != 1 || !value.text().contains(&b'|') {
            return None;
        }
        let argument = sole_argument(value).filter(|n| n.kind() == NodeKind::Postfix)?;
        let (open, head) = Self::measure(lim, argument, false)?.match_closure(lim, argument)?;
        let prefix = flat_width(lim, value, self.first_dot, argument.range().start, None)?.0;
        Some((line_width(prefix), open, head))
    }

    pub(super) fn record_closure(&self) -> bool {
        matches!(self.flat_closure, Some(ClosureWidth::Record { .. }))
    }

    /// A single method with an indivisible argument can move as a unit or break at the dot.
    pub(super) fn plain_method(
        &self,
        lim: crate::Limits,
        value: SyntaxNode<'_>,
        include_short_receiver: bool,
    ) -> Option<PlainMethod> {
        let call = self.final_call?;
        // A short caller can move the whole method even when its receiver keeps the dot.
        if self.receiver > lim.call || self.receiver <= 4 && !include_short_receiver || !method_call(call) {
            return None;
        }
        let arg = sole_argument(call)?;
        let literal_method = empty_literal_method(arg);
        let function = include_short_receiver
            && self.links == 1
            && (function_open(arg).is_some()
                || arg.text().ends_with(b"()") && arg.method_receiver().is_some_and(|r| r.kind() == NodeKind::Path))
            && flat_call(lim, arg);
        if is_closure(arg) || !(flat_method_argument(lim, arg) || literal_method || function) {
            return None;
        }
        let (width, receiver) = flat_width(lim, value, self.first_dot, value.range().end, None)?;
        // Ignore indentation in the source when applying the short argument cutoff from list_open.
        let method = width.checked_sub(receiver)?;
        (self.receiver + method > 30).then_some(PlainMethod {
            width: line_width(width),
            can_wrap: function && self.receiver <= 4 && arg.child_nodes().nth(1).is_some(),
            // A method on a literal needs the continuation indent below the separate receiver.
            method: line_width(method + 4 * usize::from(literal_method)),
        })
    }

    /// A chain that ends in a conditional closure can break before the closure or inside it.
    pub(super) fn conditional_closure(
        &self,
        lim: crate::Limits,
        value: SyntaxNode<'_>,
        style: crate::StyleEdition,
    ) -> Option<ConditionalClosure> {
        if !value.text().contains(&b'|') || !method_call(value) {
            return None;
        }
        let closure = sole_argument(value).filter(|&n| is_closure(n))?;
        let body = closure_tail(closure)?;
        let value_expr = if body.kind() == NodeKind::Block {
            block_tail(body)?
        } else {
            body
        };
        if !is_if(value_expr) || commented(body) {
            return None;
        }
        let tail = crate::layout::short_if_width(lim, value_expr)?;
        let (head, typed) = closure_prefix_width(lim, closure, body)?;
        if typed {
            return None;
        }
        let open = flat_width(lim, value, value.range().start, closure.range().start, None)?.0;
        Some(ConditionalClosure {
            open: line_width(open),
            head: line_width(head),
            tail,
            braced: body.kind() == NodeKind::Block,
            single: self.links == 1,
            expand: style == crate::StyleEdition::E2021,
        })
    }

    /// Moving the caller before its dot can keep a short conditional argument on one line.
    pub(super) fn move_conditional(
        &self,
        lim: crate::Limits,
        node: SyntaxNode<'s>,
        used: usize,
        next: usize,
        style: crate::StyleEdition,
    ) -> bool {
        let Some(call) = self
            .final_call
            .or_else(|| (self.argument_chain && style == crate::StyleEdition::E2021).then_some(node))
            .filter(|n| used + self.receiver > next && n.text().contains(&b'|'))
        else {
            return false;
        };
        let Some(argument) = sole_argument(call).filter(|n| n.kind() == NodeKind::Postfix && n.text().contains(&b'|'))
        else {
            return false;
        };
        let Some(inner) = Self::measure(lim, argument, false).and_then(|s| s.conditional_closure(lim, argument, style))
        else {
            return false;
        };
        let Some((open, _)) = flat_width(lim, call, self.first_dot, argument.range().start, None) else {
            return false;
        };
        let inline = inner.placement(lim, used + open + 1);
        (inline == Placement::Method || inner.expand && inner.braced && inline == Placement::Block)
            && inner.placement(lim, next + open.saturating_sub(self.receiver) + 1) == Placement::Inline
    }

    pub(super) fn argument_method(&self, lim: crate::Limits) -> Option<LastMethod> {
        self.last_method
            .filter(|m| m.macro_width == 0 && (self.width > lim.call || m.split_list || m.tall_width != 0))
    }

    pub(super) fn split_last_list(
        &self,
        lim: crate::Limits,
        value: SyntaxNode<'_>,
        used: usize,
        continuation: usize,
    ) -> Option<usize> {
        let method = self
            .last_method
            .filter(|m| m.split_list && m.shares_line(lim, used, continuation))?;
        let (call, _) = before_tries(value)?;
        let split = if method.inner_open != 0 && used + usize::from(method.inner_open) <= lim.max {
            sole_argument(call)?
        } else {
            call
        };
        Some(split.range().end)
    }

    /// A nested method may fit with the argument comma alone. A closing parenthesis costs another column.
    pub(super) fn split_before_comma(&self, lim: crate::Limits, indent: usize) -> bool {
        self.links == 1
            && self.receiver > 4
            && self.argument_chain
            && self
                .final_call
                .and_then(sole_argument)
                .and_then(|arg| Self::measure(lim, arg, false)?.callback_method(lim))
                .is_some_and(|(_, method)| indent + 4 + usize::from(method) + 1 == lim.max)
    }

    /// A short method can keep a constructor on its line and move the next dot.
    /// Compare the argument at both indents. A separate argument ends with a comma.
    fn nested_receiver(&self, lim: crate::Limits, column: usize, indent: usize, suffix: usize) -> Option<Placement> {
        let call = self.final_call.filter(|&call| short_callee(call))?;
        let arg = sole_argument(call)?;
        let inner = Self::measure(lim, arg, false)?;
        if function_open(inner.root).is_none() || !flat_call(lim, inner.root) {
            return None;
        }
        let method = inner.plain_method(lim, arg, false)?;
        let open = self.width.checked_sub(self.receiver)?;
        let used = column + self.width + 1 + suffix;
        let next = indent + open + 1 + suffix;
        let full = usize::from(method.width);
        if used + full <= lim.max || next + inner.receiver > lim.max {
            return None;
        }
        if next + full <= lim.max {
            return Some(Placement::Method);
        }
        if indent + full >= lim.max && used + inner.receiver <= lim.max {
            return Some(Placement::Inline);
        }
        if indent + 4 + full >= lim.max {
            return Some(Placement::Method);
        }
        Some(Placement::Argument)
    }

    pub(super) fn split_at(&self, lim: crate::Limits, column: usize, indent: usize, suffix: usize) -> bool {
        // Splitting before the method can keep an async block on one line.
        if self.links == 1
            && self.receiver > 4
            && column + self.width <= lim.max
            && let Some(arg) = self.final_call.and_then(sole_argument)
            && BlockPrefix::read(arg) == Some(BlockPrefix::AsyncMove)
            && let Some(width) = block_value_width(lim, arg).filter(|&w| w <= lim.call)
            && column + self.width + width + 1 + suffix > lim.max
            && indent + self.width.saturating_sub(self.receiver) + width + 1 + suffix <= lim.max
        {
            return true;
        }
        if self.links > 1
            && let Some(headers) = self.packed
        {
            return headers.wraps(lim, lim.max.saturating_sub(column + suffix), indent);
        }
        if self
            .last_method
            .is_some_and(|method| method.shares_line(lim, column + suffix, indent + suffix))
        {
            return false;
        }
        if let Some(ClosureWidth::MatchHeader { full, head, tries }) = self.flat_closure
            && column != 0
        {
            let after_open = column + usize::from(full.saturating_sub(head.match_width));
            // Even a braced closure cannot keep an overlong chain prefix on the binding line.
            return column + self.width + suffix > lim.max
                || usize::from(full) > lim.call
                    && head.match_layout(
                        lim,
                        after_open,
                        suffix + 3 * usize::from(tries),
                        usize::from(tries),
                        false,
                    ) == MatchLayout::Inline;
        }
        if let Some(call) = self.closure_call() {
            return if call.fits_method(lim, indent, suffix) {
                column + call.together() + suffix > lim.max
            } else {
                column + usize::from(call.open) + usize::from(call.tries) + suffix > lim.max
            };
        }
        // A split can remove the closure block if the body fits beside the final method.
        if let Some(ClosureWidth::Method { full, method }) = self.flat_closure
            && usize::from(full) > lim.call
            && indent + usize::from(method) + suffix <= lim.max
        {
            return true;
        }
        if indent + self.width.saturating_sub(self.receiver) + suffix > lim.max
            && let Some((call, tries)) = self.final_call.and_then(before_tries)
            && let Some((open, required)) = callback_row(lim, call)
        {
            let line = open + required + 1 + suffix + 3 * tries;
            return column + line > lim.max
                && indent + line.saturating_sub(self.receiver) <= lim.max
                && call.child_nodes().nth(3).is_none();
        }
        // After other arguments, a closure with one expression overflows in fewer than five rows. Rustfmt keeps the
        // method on a row of its own when it takes one row there, because that takes fewer rows
        // (`format_last_child`). The arguments take one row only within the call width. A receiver of four
        // characters or fewer joins its method.
        if self.links == 1
            && self.receiver > 4
            && let Some(method) = self
                .tail_call
                .filter(|m| m.range().end == self.span.end && sole_argument(*m).is_none())
            && let Some(link) = last_link_width(lim, method)
            && column + self.receiver + link + suffix > lim.max
            && indent + link + suffix <= lim.max
            && let Some(open) = call_open(method)
            && flat_width(lim, method, open, method.range().end, None)
                // The prefix includes the opening parenthesis.
                .is_some_and(|(width, prefix)| width - prefix - 1 <= lim.call)
        {
            return true;
        }
        if self.wraps(lim, column + suffix) && self.returned_callee().is_none() {
            return true;
        }
        let Some(call) = self.final_call.filter(|call| {
            (self.receiver > 4 || column + self.receiver > indent)
                && call.range().len() > lim.max.saturating_sub(column + suffix) / 3
        }) else {
            return false;
        };
        let Some((method, tries)) = before_tries(call) else {
            return false;
        };
        // Rustfmt lays out the callee of a returned function in the width of the whole call (`rewrite_call`). The
        // callee takes one row when it fits with its tries reserved three times. Otherwise its method takes a row
        // below the receiver when it fits there with its tries reserved twice (`format_last_child`).
        if let Some(callee) = returned_function(method) {
            let reserve = suffix + tries;
            return before_tries(callee)
                .and_then(|(inner, tries)| Some((link_width(lim, inner)?, tries)))
                .is_some_and(|(link, tries)| {
                    column + self.receiver + link + 3 * tries + reserve > lim.max
                        && indent + link + 2 * tries + reserve <= lim.max
                });
        }
        let argument = sole_argument(method);
        if let Some(placement) = self.nested_receiver(lim, column, indent, suffix) {
            return placement == Placement::Method;
        }
        if self.links == 1
            && let Some(arg) = argument
            && let Some(group) = tall_sequence(lim, arg)
        {
            return borrow_width(lim, arg, group)
                .is_some_and(|prefix| column + self.width + suffix + prefix + 2 > lim.max);
        }
        if let Some(arg) = argument.filter(|n| n.kind() == NodeKind::Prefix && nested_argument(*n))
            && operand_width(lim, arg).is_some_and(|width| width > lim.call)
            && let Some(open) = sole_argument(chain_operand(arg)).and_then(function_open)
            && flat_width(lim, method, open, open, None).is_some_and(|(width, _)| column + width + suffix <= lim.max)
        {
            return false;
        }
        // A nested function with three separate arguments already occupies at least five lines.
        if let Some(arg) = argument
            && arg.kind() == NodeKind::Postfix
            && let Some(open) = call_open(arg)
            && tall_arguments(lim, arg)
            && flat_width(lim, call, open, open, None).is_some_and(|(width, _)| column + width + suffix <= lim.max)
        {
            return false;
        }
        if let Some(arg) = argument
            && let Some((width, _)) = block_call_width(lim, method, arg, tries)
        {
            return column + width + suffix > lim.max
                && indent + width.saturating_sub(self.receiver) + suffix + tries <= lim.max;
        }
        if let Some(arg) = argument.filter(|&arg| is_closure(arg))
            && let Some(body) =
                closure_tail(arg).filter(|b| b.kind() == NodeKind::Expression && BlockPrefix::read(*b).is_some())
            && let Some(block) = block_value_width(lim, body)
            && let Some((head, _)) = flat_width(lim, method, method.range().start, body.range().start, None)
        {
            let full = head + block + 1 + suffix + tries;
            return column + full > lim.max && indent + full.saturating_sub(self.receiver) <= lim.max;
        }
        let Some(width) = operand_width(lim, call) else {
            return false;
        };
        // A short method can share its line with a field or binary expression.
        // Otherwise the method and the receiver each reserve the try operators.
        let combined = tries != 0
            && short_callee(method)
            && argument.is_some_and(|arg| matches!(arg.kind(), NodeKind::Postfix | NodeKind::Binary));
        let extra = if combined { 0 } else { tries };
        column + width + suffix + tries + extra > lim.max
            && indent + width.saturating_sub(self.receiver) + suffix + extra <= lim.max
            && (argument.is_some_and(|a0| flat_method_argument(lim, a0))
                || argument.is_some_and(|arg| {
                    crate::macro_args::call_group(arg).is_some_and(|g| {
                        !g.text().contains(&b'\n')
                            && crate::macro_args::Shape::read(lim, g)
                                .is_none_or(|shape| self.receiver_call() && !shape.wraps_arguments)
                            // Expression arguments past the call width also wrap below the receiver (`last_item_shape`).
                            && !(operand_width(lim, arg).is_some_and(|w| w > lim.call)
                                && !g.text().starts_with(b"{")
                                && g.parse_expression().is_some())
                    })
                        || method_call(arg) && sole_argument(arg).is_some_and(is_closure)
                            && Self::measure(lim, arg, false).is_some_and(|s| s.links == 1 && !s.wraps(lim, 0))
                })
                || tries != 0 && argument.is_some_and(|arg| method_call(arg)
                    && sole_argument(arg).and_then(|a0| macro_receiver(lim, a0)).is_some_and(|(prefix, shape)| prefix + shape.width <= lim.call))
                // A tuple has its own argument budget, excluding its two delimiters.
                || method_call(method) && argument.is_some_and(|arg| arg.kind() == NodeKind::Aggregate && arg.text().starts_with(b"(")
                    && !multiline_tuple(lim, arg) && guard_width(lim, arg).is_some_and(|w| w <= lim.call + 2))
                // The receiver stays on the first line. Only the method must fit below it.
                || self.receiver > lim.call
                    && (self.root.kind() == NodeKind::Aggregate && self.root.text().starts_with(b"(")
                        || crate::macro_args::call_group(self.root).is_some())
                    && flat_call(lim, method)
                // A long function name has no earlier break unless its type arguments wrap. Rustfmt keeps the method
                // beside its receiver when the wrapped arguments take five rows or more, or when they also wrap on a
                // row of their own: the name then passes the call width at the closing bracket
                // (`format_last_child`, `last_item_shape`).
                || argument.is_some_and(|arg| {
                    function_open(arg).is_some_and(|open| {
                        !arg.descendants().any(|n| {
                            let end = n.range().end;
                            n.kind() == NodeKind::Generics
                                && end <= open
                                && (n.children().filter(|c| matches!(c, Element::Token(Kind::Punct(b','), _))).count() > 1
                                    || flat_width(lim, arg, end, end, None).is_none_or(|(name, _)| name > lim.call))
                        }) && flat_width(lim, arg, open, open, None).is_some_and(|(prefix, _)| prefix > lim.call)
                    }) && !multiline_call(lim, arg)
                })
                || inline_chain(lim,
                    call,
                    width,
                    (lim.max + self.receiver + if argument.is_none() { tries } else { 0 }).saturating_sub(indent + suffix),
                    column != 0,
                ))
    }

    /// The callee of a returned function when this chain is that callee with one method.
    fn returned_callee(&self) -> Option<SyntaxNode<'s>> {
        let (method, _) = before_tries(self.final_call.filter(|_| self.links == 1)?)?;
        returned_function(method)
    }

    /// A constructor can stay after `in` if its method can start below it.
    pub(super) fn move_iterator(
        &self,
        lim: crate::Limits,
        value: SyntaxNode<'_>,
        column: usize,
        indent: usize,
        legacy: bool,
    ) -> bool {
        self.wraps(lim, column) && !self.wraps(lim, indent) && function_open(self.root).is_none()
            || self.move_after_assignment(lim, value, column, indent, 0, legacy)
    }

    pub(super) fn move_after_assignment(
        &self,
        lim: crate::Limits,
        value: SyntaxNode<'_>,
        column: usize,
        indent: usize,
        suffix: usize,
        expand_conditional: bool,
    ) -> bool {
        let overflows = |width| column + width > lim.max && indent + width <= lim.max;
        if self.nested_receiver(lim, column, indent, suffix) == Some(Placement::Argument) {
            return self.nested_receiver(lim, indent, indent + 4, suffix) == Some(Placement::Method);
        }
        if let Some(first) = self.literal_row() {
            return overflows(usize::from(first) + suffix);
        }
        if let Some(width) = self.record_receiver(lim) {
            return overflows(usize::from(width) + suffix);
        }
        // The receiver can keep a nested callback header before the following links move down.
        if self.receiver > lim.call
            && function_open(self.root).is_some()
            && self.root.text().contains(&b'|')
            && let Some(head) = argument_opening_width(lim, self.root, lim.max.saturating_sub(column + suffix))
            && overflows(head + suffix)
        {
            return true;
        }
        // A borrowed brace macro keeps its token tree on the same line as the method.
        if self.links == 1
            && value.text().contains(&b'!')
            && let Some(arg) = sole_argument(value)
            && let Some(group) = crate::macro_args::call_group(chain_operand(arg))
            && group.text().starts_with(b"{")
            && !group.text().contains(&b'\n')
            && let Some((width, prefix)) =
                flat_width(lim, value, arg.range().start, value.range().end, Some(self.first_dot))
            && width <= prefix + lim.call + 1
        {
            return overflows(width + suffix);
        }
        if self.root.kind() == NodeKind::Expression
            && BlockPrefix::read(self.root).is_some()
            && let Some(block) = closure_tail(self.root)
        {
            // A multiline block needs only its opening brace beside the binding.
            if inline_block_width(lim, block).is_none() {
                return flat_width(lim, self.root, self.root.range().start, block.range().start, None)
                    .is_some_and(|(head, _)| overflows(head + 2));
            }
            return (self.links == 1 || self.width <= lim.call) && overflows(self.width + suffix)
                || overflows(self.receiver + suffix);
        }
        // Move a long callback header only if a separate method still needs a multiline body.
        if self.links == 1
            && self.width + column > lim.call
            && let Some(arg) = sole_argument(value).filter(|&arg| is_closure(arg))
            && let Some(body) = closure_tail(arg).filter(|b| BlockPrefix::read(*b) == Some(BlockPrefix::AsyncMove))
            && let Some(block) = closure_tail(body)
            && let Some((prefix, _)) = flat_width(lim, value, block.range().start, block.range().start, None)
            && overflows(prefix + b" {)".len() + suffix)
            && block_value_width(lim, body).is_none_or(|width| {
                flat_width(lim, value, body.range().start, body.range().start, None)
                    .is_some_and(|(head, _)| indent + head.saturating_sub(self.receiver) + width + 1 + suffix > lim.max)
            })
        {
            return true;
        }
        // Moving the binding can keep a nested constructor on one line below a short method.
        if self.links == 1
            && value.range().len() > lim.call
            && short_callee(value)
            && let Some(arg) = sole_argument(value)
            && let Some((_, tail, full)) = wide_method(lim, arg)
            && full - tail > lim.call
            && indent + 4 + full < lim.max
            && let Some((prefix, _)) = flat_width(lim, value, arg.range().start, arg.range().start, None)
            && overflows(prefix + full - tail + 1 + suffix)
        {
            return true;
        }
        if self.root.kind() == NodeKind::Aggregate
            && let Some((head, flat)) = record_argument(lim, self.root)
        {
            if indent + usize::from(flat) + suffix > lim.max {
                return overflows(usize::from(head) + suffix);
            }
            if overflows(usize::from(flat) + suffix)
                || self.links == 1 && method_suffix(value).is_some() && overflows(self.width + suffix)
            {
                return true;
            }
        }
        // Moving the binding can replace four or more link breaks with a two-break closure block.
        // Check the final method at both continuation indents.
        if self.links >= 4
            && let Some(ClosureWidth::Method { full, method }) = self.flat_closure
            && usize::from(full) > lim.call
            && indent + usize::from(method) + suffix <= lim.max
            && indent + 4 + usize::from(method) + suffix > lim.max
            && !self.wraps(lim, indent + suffix)
        {
            return true;
        }
        // A generic method needs room for its parentheses when the preceding links still fit.
        if self.links > 1
            && column > 40
            && value.text().contains(&b'<')
            && let Some(callee) = value.child_nodes().next().filter(|n| n.text().ends_with(b">"))
            && sole_argument(value).is_some_and(is_closure)
            && let Some(receiver) = callee.child_nodes().next()
            && let Some((full, prior)) = flat_width(lim, value, receiver.range().end, value.range().end, None)
            && (lim.max - 2..lim.max).contains(&(column + prior + suffix))
            && indent + 4 + full.saturating_sub(prior) + suffix <= lim.max
        {
            return true;
        }
        // The extra indent can let a long method type break where the inline binding cannot.
        let types = self.receiver > 4
            && self.links > 1
            && value.range().len() + column >= lim.max
            && value.text().contains(&b'<');
        let callbacks = self.links > 2 && self.width > lim.call && value.text().contains(&b'|');
        if types || callbacks {
            let mut part = value;
            let mut passed_last = false;
            while part.kind() == NodeKind::Postfix {
                if passed_last
                    && let Some(Element::Node(args)) = part.children().last()
                    && args.kind() == NodeKind::Generics
                    && let width = indent + usize::from(crate::type_width::method_type(lim, args))
                    && (lim.max - 3..=lim.max).contains(&width)
                {
                    return true;
                }
                passed_last |= types && method_suffix(part).is_some();
                let Some(Element::Node(inner)) = part.children().next() else {
                    break;
                };
                part = inner;
                // A separate binding gives a nested callback one more level of space before it needs a block.
                if callbacks
                    && let Some(inner) =
                        sole_argument(part).filter(|a| a.kind() == NodeKind::Postfix && a.text().contains(&b'|'))
                    && let Some((header, method)) =
                        Shape::measure(lim, inner, false).and_then(|s| s.callback_method(lim))
                    && (lim.max - 3..=lim.max).contains(&(indent + 4 + usize::from(method) + 1))
                    && let Some(name) = part.child_nodes().next().and_then(method_suffix)
                    && indent + 4 + name.len() + 3 + usize::from(header) <= lim.max
                {
                    return true;
                }
            }
        }
        // Moving a long call can free an argument whose path must split at the opening angle bracket.
        if self.receiver > lim.call
            && self.root.text().contains(&b'<')
            && self.root.children().skip(1).any(|child| {
                matches!(child, Element::Node(arg) if arg.kind() == NodeKind::Postfix
                && matches!(arg.children().next(), Some(Element::Node(path))
                    if path.kind() == NodeKind::Path && path.text().ends_with(b">")
                    && operand_width(lim, path).is_some_and(|w| (lim.max..=lim.max + 1).contains(&(indent + w)))))
            })
        {
            return true;
        }
        if column + self.receiver + suffix > lim.max
            && let Some(fits) = generic_receiver(lim, self.root, column, suffix)
            && (!fits && generic_receiver(lim, self.root, indent, suffix) == Some(true)
                || indent + self.receiver + suffix <= lim.max
                    && flat_call(lim, before_tries(self.root).map_or(self.root, |(call, _)| call)))
        {
            return true;
        }
        // A vertical macro contributes only its opening delimiter to the receiver's first line.
        if let Some((prefix, shape)) = macro_receiver(lim, self.root) {
            if shape.wraps_arguments {
                return overflows(prefix + 1);
            }
            if self.links > 1 && overflows(prefix + shape.width + suffix) {
                return true;
            }
        }
        // Starting a row with a short field can save two breaks before the next method.
        if self.receiver <= 2 && self.links >= 3 && !self.follow_receiver && self.wraps(lim, 0) && !commented(value) {
            let mut tail = value
                .tokens()
                .filter(|(kind, r)| r.start > self.first_dot && *kind != Kind::Whitespace);
            // A literal can contain both tuple indexes. The first dot still ends the first field.
            if let Some((Kind::Ident | Kind::Literal(_), field)) = tail.next() {
                let start = value.range().start;
                let dot = value.text()[field.start - start..field.end - start]
                    .iter()
                    .position(|&b| b == b'.');
                if self.receiver + 1 + dot.unwrap_or_else(|| field.len()) <= 4
                    && (dot.is_some() || matches!(tail.next(), Some((Kind::Punct(b'.'), _))))
                {
                    return true;
                }
            }
        }
        // A closure that needs a block can still move with the receiver and its opening brace.
        if let Some(call) = self.closure_call()
            && !call.fits_method(lim, indent, suffix)
            && overflows(usize::from(call.header) + suffix)
        {
            return column + usize::from(call.open) + usize::from(call.tries) + suffix <= lim.max
                || column + self.receiver + suffix > lim.max;
        }
        // Moving the binding can avoid a break after the opening parenthesis even if the method chain still splits.
        if self.links > 1
            && value.text().contains(&b'|')
            && let Some((call, tries)) = before_tries(value)
            && let Some(arg) = sole_argument(call).filter(|&arg| is_closure(arg))
            && let Some(head) = closure_head(lim, arg)
            && let Some((open, _)) = flat_width(lim, value, self.first_dot, arg.range().start, None)
            && open + tries <= lim.call
            && head.block_wraps(lim, column + open + suffix + 3 * tries)
            && !head.block_wraps(lim, indent + open + suffix + 3 * tries)
            && (column + open + suffix + tries <= lim.max
                || head.record_width == 0 && !self.wraps(lim, indent + suffix))
            && !flat_callback_method(lim, call, arg, head, indent + suffix + tries)
        {
            return true;
        }
        // The conditional first gets all the space after the opening parenthesis.
        // Moving the chain helps if this keeps the conditional flat and the closure header fits here.
        if self.links > 1
            && self.width > lim.call
            && expand_conditional
            && let Some(condition) = self
                .conditional_closure(lim, value, crate::StyleEdition::E2021)
                .filter(|c| !c.braced)
            && usize::from(condition.open.saturating_add(condition.head)) < lim.call
        {
            let start = usize::from(condition.open);
            return column + start + usize::from(condition.head) + 2 + suffix <= lim.max
                && overflows(start + usize::from(condition.tail) + 1 + suffix);
        }
        // A multiline final argument cannot become flat when the preceding arguments use its budget.
        if method_suffix(before_tries(value).map_or(value, |(node, _)| node)) == Some(b"await")
            && let Some(open) = function_open(self.root)
            && sole_argument(self.root).is_none()
            && let Some(arg) = last_argument(self.root)
            && BlockPrefix::read(arg) == Some(BlockPrefix::AsyncMove)
            && let Some((before, prefix)) = flat_width(lim, self.root, open, arg.range().start, None)
            && column + before + 2 + b"async move {".len() + suffix <= lim.max
            && block_value_width(lim, arg).is_some_and(|w| before + 2 + w > prefix + lim.call)
        {
            return false;
        }
        // The first line of a nested call must fit through the inner opening delimiter.
        if self.links == 1
            && let Some((method, tries)) = before_tries(value)
            && let Some(arg) = sole_argument(method)
            && let Some(end) = function_open(arg)
                .filter(|_| multiline_call(lim, arg) || operand_width(lim, arg).is_some_and(|w| indent + w >= lim.max))
                .or_else(|| {
                    let group = crate::macro_args::call_group(arg)?;
                    group.text().contains(&b',').then_some(group.range().start + 1)
                })
            && let Some((head, outer)) = flat_width(lim, method, arg.range().start, end, None)
            && column + outer + suffix + tries <= lim.max
            && head <= outer + lim.call
            && overflows(head + 1 + suffix + 3 * tries)
            // A method that fits a row of its own below the receiver breaks the chain beside the binding instead.
            && !(method_call(method)
                && column + self.receiver <= lim.max
                && link_width(lim, method).is_some_and(|link| indent + link + tries + suffix <= lim.max))
        {
            return true;
        }
        // A method argument can stay flat through the opening of its inner function.
        if self.links > 1
            && !self.argument_chain
            && self.width > lim.call
            && let Some(method) = sole_argument(value).filter(|&n| method_call(n))
            && let Some(inner) = sole_argument(method)
            && let Some(end) = function_open(inner)
            && operand_width(lim, inner).is_some_and(|w| w > lim.call)
            && let Some((first, open)) = flat_width(lim, value, method.range().start, end, None)
            && first <= open + lim.call
            && overflows(first + 1 + suffix)
        {
            return true;
        }
        // A tuple can keep the opening of its final block beside the receiver.
        if self.receiver > lim.call
            && let Some(tuple) =
                sole_argument(self.root).filter(|n| n.kind() == NodeKind::Aggregate && n.text().starts_with(b"("))
            && let Some(last) = tuple.child_nodes().last()
            && BlockPrefix::read(last).is_some()
            && let Some(body) = closure_tail(last)
            && let Some((head, _)) = flat_width(lim, self.root, body.range().start, body.range().start, None)
        {
            return overflows(head + 2 + suffix);
        }
        // A receiver may itself contain a vertical call. Measure its first line, including the outer closer.
        if self.links > 1
            && function_open(self.root).is_some()
            && let Some(inner) = sole_argument(self.root)
            && let Some(open) = function_open(inner)
            && (multiline_call(lim, inner) || inner.text().contains(&b'\n') && operand_width(lim, inner).is_none())
            && let Some((head, prefix)) = flat_width(lim, self.root, inner.range().start, open, None)
            && head <= prefix + lim.call
            && overflows(head + 1 + suffix)
        {
            return true;
        }
        // A chain can save two breaks when its final method moves only the argument.
        // Compare the method at both continuation depths before moving the receiver.
        if value.text().contains(&b'!')
            && let Some((method, tries)) = before_tries(value)
            && let Some(arg) = sole_argument(method)
            && let Some((group, shape)) = crate::macro_args::Shape::call(lim, sole_argument(arg).unwrap_or(arg))
            && let Some((width, open)) = flat_width(lim, method, arg.range().start, group.range().start, None)
        {
            let fits = column + open + suffix + tries <= lim.max;
            if self.links == 1 {
                if tries > 0
                    && !shape.wraps_arguments
                    && argument_break(lim, arg, true).is_none()
                    && let Some(full) = operand_width(lim, method)
                {
                    return column + full + 3 * tries + suffix > lim.max
                        && indent + full + 3 * tries + suffix <= lim.max;
                }
            } else if self.width == width + 1 + tries {
                if self.width <= lim.call {
                    return !fits && indent + open + suffix + tries <= lim.max;
                }
                if fits && open + tries <= lim.call {
                    let mut first = width + 2 + usize::from(arg.kind() == NodeKind::Postfix);
                    if arg.kind() == NodeKind::Postfix
                        && let Some(inner) = call_open(arg)
                        && let Some((head, _)) = flat_width(lim, method, inner, inner, None)
                        && head + tries > lim.call
                    {
                        first = head + 1;
                    }
                    return column + first + suffix + 3 * tries > lim.max;
                }
            } else if let Some(last) = self.last_method.filter(|m| m.width > 0 && m.tall_width == 0)
                && method_call(arg)
            {
                let next = indent + suffix + usize::from(last.width);
                return next + 4 > lim.max && (next > lim.max && !fits || next <= lim.max && self.links > 3);
            }
        }
        // A tall list can stay beside the receiver through its opening parenthesis.
        // Moving the binding helps only if that opening still fits and the callback can then share it.
        if value.text().contains(&b'|')
            && let Some((method, tries)) = before_tries(value)
            && sole_argument(method).is_none()
            && let Some(arg) = last_argument(method).filter(|&n| is_closure(n))
            && let Some(body) = closure_tail(arg)
            && let Some(open) = call_open(method)
            && let Some(list) =
                closure_arguments(lim, method, open).filter(|list| usize::from(list.required) <= lim.call)
            && (self.links > 1
                && (is_match(body)
                    || self.width <= lim.call
                        && block_tail(body).is_some_and(|n| {
                            n.kind() == NodeKind::Binary
                                && operand_width(lim, n).is_some_and(|w| usize::from(list.required) + w > lim.call)
                        }))
                || self.links == 1
                    && list.first.is_some()
                    && list.call_tail
                    && (suffix == 0
                        || tall_callback(lim, body)
                        || method.child_nodes().nth(3).is_some()
                            && simple_method_width(lim, block_tail(body).unwrap_or(body)).is_some()))
            && let Some((prefix, _)) = flat_width(lim, method, open, open, None)
            && prefix + tries <= lim.call
            && column + prefix + suffix + tries <= lim.max
            && overflows(prefix + usize::from(list.required) + 1 + suffix + 3 * tries)
        {
            return true;
        }
        // A split before the final method already leaves its arguments on the continuation.
        if self.last_method.is_some_and(|m| {
            (!m.split_list
                || before_tries(value)
                    .is_some_and(|(method, _)| sole_argument(method).is_none_or(|arg| function_open(arg).is_some())))
                && (m.width != 0 || !short_callee(value))
                && m.tall_width != 0
                && overflows(usize::from(m.tall_width) + suffix)
                && m.shares_line(lim, column + suffix, indent + suffix)
        }) {
            return true;
        }
        // A complete chain can move as a unit. A partial width through a closure header cannot.
        let complete = self.closure_width().unwrap_or(self.width);
        if self.links > 1
            && complete <= lim.call
            && overflows(complete + suffix)
            && operand_width(lim, value).is_some_and(|width| width <= complete)
        {
            return true;
        }
        if overflows(self.receiver)
            && index_width(lim, self.root).is_some_and(|width| {
                column + self.receiver.saturating_sub(width) <= lim.max && indent + width <= lim.max
            })
        {
            return false;
        }
        if let Some(group) = grouped_operand(self.root) {
            // A record can put its fields below the opening brace without moving the receiver.
            if let Some((head, flat)) = record_argument(lim, group)
                && column + usize::from(flat) + 2 > lim.max
            {
                return overflows(usize::from(head) + 1);
            }
            // Moving a chain that still wraps saves no lines. A repeated condition can save two breaks.
            let inner = chain_operand(group);
            if inner.kind() == NodeKind::Postfix && Self::read(lim, inner).is_some_and(|shape| shape.wraps(lim, 0)) {
                return false;
            }
            if group.kind() == NodeKind::Binary
                && let Some(Element::Node(left)) = group.children().next()
                && left.kind() == NodeKind::Postfix
            {
                // Moving the binding cannot join links that already need separate lines.
                let shape = Self::measure(lim, left, false);
                if shape.as_ref().is_some_and(|s| s.wraps(lim, 0)) {
                    return false;
                }
                if let Some(width) = operand_width(lim, left) {
                    let first = width + 2 + suffix;
                    let receiver_fits = indent + self.receiver + suffix <= lim.max;
                    if column + first > lim.max && indent + first <= lim.max {
                        if function_open(left).is_some() || shape.as_ref().is_some_and(|s| s.links > 1) {
                            return true;
                        }
                        if shape.is_some()
                            && crate::binary::operator(group).is_some_and(crate::binary::arithmetic_or_bitwise)
                        {
                            return receiver_fits;
                        }
                        // A method and a cast each have a break. Moving helps when the closing parenthesis
                        // would overflow or when the method receiver itself must break.
                        if receiver_fits
                            && let Some(method) = shape
                            && (column + width + 1 == lim.max || column + method.receiver + 1 >= lim.max)
                        {
                            return true;
                        }
                    }
                }
            }
            // A method on a calculation can split after the operator and before the method.
            // A vertical argument list leaves only the opening parenthesis on the receiver's line.
            if self.links == 1
                && column + self.receiver + suffix > lim.max
                && crate::binary::right_operand(group).is_some_and(is_if)
                && let Some((method, _)) = before_tries(value)
                && method_call(method)
            {
                return if multiline_call(lim, method) {
                    overflows(self.width + suffix)
                } else {
                    operand_width(lim, value).is_some_and(|width| overflows(width + suffix))
                };
            }
            if group.kind() == NodeKind::Range
                && overflows(self.receiver + suffix)
                && let Some(right) = crate::binary::right_operand(group)
                && let Some(end) = Self::measure(lim, right, false)
                && end.links > 1 && !end.wraps(lim, 0)
                && let Some((prefix, _)) = flat_width(lim, self.root, right.range().start, right.range().start, None)
                // Only a range start no wider than one indent keeps the operator beside it.
                && prefix <= 1 + 4 && column + prefix + end.receiver + suffix <= lim.max
            {
                return true;
            }
            if self.receiver > lim.call
                && column + self.receiver + suffix <= lim.max
                && self.links == 1
                && flat_call(lim, value)
                && operand_width(lim, value).is_some_and(|w| overflows(w + suffix))
            {
                return true;
            }
            // A single calculation can break before the operator. Keep the binding
            // when the left operand fits and moving the whole call saves no lines.
            if column + self.receiver + suffix > lim.max
                && (crate::binary::single_break(group)
                    || crate::binary::operator(group).is_some_and(crate::binary::arithmetic_or_bitwise)
                        && matches!(group.children().next(), Some(Element::Node(left))
                            if left.kind() != NodeKind::Binary && operand_width(lim, left).is_some_and(|w| column + 1 + w <= lim.max)))
            {
                // A block has no flat width. Moving it can still save both breaks before the opening brace.
                let width = operand_width(lim, value).or_else(|| {
                    let argument = sole_argument(self.final_call?)?;
                    is_closure(argument).then_some(self.assignment_width?)
                });
                if width.is_none_or(|width| indent + width + suffix > lim.max || self.links > 1 && width > lim.call) {
                    return false;
                }
            }
        }
        // Moving a call below its binding can trade one vertical list for another.
        // Keep the receiver beside the binding when both first lines end at an opening parenthesis.
        if self.links == 1
            && overflows(self.receiver + suffix)
            && let Some(open) = function_open(self.root)
            && sole_argument(self.root).is_some_and(|arg| arg.kind() == NodeKind::Postfix && call_open(arg).is_some())
            && let Some((method, tries)) = before_tries(value)
            && let Some(arg) = sole_argument(method).filter(|&arg| is_closure(arg))
            && let Some(head) = closure_head(lim, arg)
            && let Some((start, _)) = flat_width(lim, self.root, open, open, None)
            && column + start + suffix <= lim.max
            && let Some((prefix, _)) = flat_width(lim, method, self.first_dot, arg.range().start, None)
            && indent + prefix + tries + suffix <= lim.max
            && head.header_overflows(lim, indent + prefix + 3 * tries + suffix)
            && closure_tail(arg).is_some_and(|body| {
                body.kind() == NodeKind::Block
                    || crate::macro_args::call_group(body).is_some()
                    || sole_argument(body).and_then(crate::macro_args::call_group).is_some()
                        && !flat_callback_method(lim, method, arg, head, indent + 4 + suffix + 2 * tries)
            })
        {
            return false;
        }
        // A call reserves the statement suffix in both positions. If its arguments still wrap,
        // move it only when the opening parenthesis cannot stay beside the binding.
        let move_receiver = if self.root.kind() == NodeKind::Postfix && self.root.text().ends_with(b")") {
            overflows(self.receiver + suffix)
                && flat_call(lim, self.root)
                // A final callback whose header passes the call width keeps the list vertical on the next row too.
                && callback_row(lim, self.root).is_none_or(|(_, required)| required <= lim.call)
                && !sole_argument(self.root).is_some_and(|arg| {
                    // A receiver that already splits its argument cannot move as a single line.
                    nested_argument(arg) && operand_width(lim, arg).is_some_and(|w| w > lim.call)
                        || crate::layout::record_open(lim, arg).is_some()
                        || multiline_array(lim, chain_operand(arg))
                })
                || overflows(self.receiver + suffix)
                    && call_open(self.root)
                        .and_then(|open| flat_width(lim, self.root, open, open, None))
                        .is_some_and(|(header, _)| column + header > lim.max)
                || column + self.receiver > lim.max
                    && free_call_head(lim, self.root, lim.max.saturating_sub(column + suffix))
                        .is_some_and(|head| overflows(head + suffix))
        } else if let Some(group) = crate::macro_args::call_group(self.root)
            .filter(|g| !g.text().starts_with(b"{") && g.parse_expression().is_some())
            && token_width(&self.root.text()[..group.range().start - self.root.range().start])
                .is_some_and(|head| self.receiver > head + 2 + lim.call)
        {
            // Expression arguments past the call width wrap below the binding too. The macro keeps its opening row.
            false
        } else {
            overflows(self.receiver + suffix)
        };
        // Moving a single method below its receiver saves the same line as moving the binding.
        // The receiver still needs space for the tries. A vertical list reserves only the printed tries.
        let split_method = self.closure_tries.is_some_and(|tries| {
            let reserve = if self.root.kind() == NodeKind::Postfix {
                0
            } else {
                3 * usize::from(tries)
            };
            column + self.receiver + suffix + reserve <= lim.max && column + self.width + suffix > lim.max
        });
        !self.follow_receiver
            && (move_receiver
                || self.last_method.is_some_and(|m| {
                    m.tall_width != 0
                        && overflows(usize::from(m.through_open) + suffix)
                        && m.shares_line(lim, indent + suffix, indent + 4 + suffix)
                        && before_tries(value).is_some_and(|(call, _)| {
                            sole_argument(call).is_none() && last_argument(call).is_some_and(is_closure)
                        })
                })
                || self.assignment_width.is_some_and(|width| {
                    column + width + suffix > lim.max
                        && !split_method
                        // A chain past the chain width breaks below the binding too.
                        && !(self.links > 1 && width > lim.call)
                        // An array past its width heuristic stays vertical below the binding too.
                        && !multiline_array(lim, self.root)
                        // A vertical receiver still occupies the same lines below the binding.
                        && !(self.links == 1
                            && self.root.kind() == NodeKind::Postfix
                            && before_tries(self.root).is_some_and(|(call, _)| !flat_call(lim, call)))
                        // A chain that already breaks before the method can expose the record on that line.
                        && (!self.record_closure() || column + self.width <= lim.max)
                        && (indent + width + suffix <= lim.max
                            || self.receiver <= 4
                                && value.text().ends_with(b"?")
                                && operand_width(lim, value).is_some_and(|w| indent + w + suffix <= lim.max))
                }))
            && !(self.receiver > lim.call
                && before_tries(self.root)
                    .and_then(|(root, _)| sole_argument(root))
                    .is_some_and(|arg| multiline_array(lim, chain_operand(arg))))
    }

    pub(super) fn block_root(&self) -> bool {
        block_expr(self.root)
    }

    #[expect(clippy::too_many_arguments, reason = "the line limits travel with the measured node")]
    pub(super) fn retain_statement(
        &self,
        lim: crate::Limits,
        node: SyntaxNode<'_>,
        column: usize,
        indent: usize,
        suffix: usize,
        direct: bool,
        at_start: bool,
    ) -> bool {
        if (direct || at_start)
            && self
                .last_method
                .is_some_and(|m| indent + usize::from(m.width) + suffix == lim.max + 1)
            && sole_argument(node).and_then(crate::binary::cast_operand).is_some()
        {
            return true;
        }
        if direct
            && self.receiver <= 4
            && self.root.kind() == NodeKind::Path
            && (suffix != 0 || self.width > 4)
            && self.span.len() > lim.max.saturating_sub(column) / 3
            && let Some(call) = self.final_call.filter(|&call| short_callee(call))
            && let Some(arg) = sole_argument(call)
            && matches!(arg.kind(), NodeKind::Postfix | NodeKind::Binary)
            && let Some(width) = operand_width(lim, arg)
            && column + self.width + width + 1 + suffix == lim.max + 1
            && (crate::binary::flat_value(lim, arg) || inline_chain(lim, arg, width, width, false))
        {
            return true;
        }
        if !self.wraps(lim, column) {
            return false;
        }
        // Both launch styles measure a const block without its prefix. If the prefix alone
        // overflows the receiver line, rustfmt leaves the whole chain statement unchanged.
        if direct
            && self.root.kind() == NodeKind::Expression
            && (lim.max + 1..=lim.max + b"const ".len()).contains(&(column + self.receiver + suffix))
            && matches!(self.root.children().next(), Some(Element::Token(Kind::Keyword, r)) if &self.root.text()[..r.len()] == b"const")
        {
            return true;
        }
        // An argument that consists of one token still needs its comma after the receiver call breaks.
        if self.root.kind() == NodeKind::Postfix
            && indent + self.root.range().len() > lim.max
            && let Some(arg) = sole_argument(self.root)
            && arg.single_token().is_some_and(is_word)
            && operand_width(lim, arg).is_some_and(|width| indent + width + 1 > lim.max)
        {
            return true;
        }
        // A vertical argument uses its own column. A binding can retry below the equals sign.
        if self.receiver + column.max(indent) + suffix > lim.max
            && let Some(fits) = generic_receiver(lim, self.root, column, suffix)
        {
            if !fits && (at_start || generic_receiver(lim, self.root, indent, suffix) == Some(false)) {
                return true;
            }
        } else if (!direct || suffix != 0)
            && let start = if at_start { column } else { indent }
            && self.receiver + start > lim.max
            && free_call_head(lim, self.root, lim.max.saturating_sub(start + suffix))
                .is_some_and(|head| start + head + suffix > lim.max)
        {
            return true;
        }
        let receiver_indent = if at_start { column } else { indent };
        self.last_method.as_ref().is_some_and(|method| {
            method.macro_width != 0 && receiver_indent + usize::from(method.macro_width) + 1 > lim.max
        }) || (self.root.kind() == NodeKind::Literal
            || self.root.kind() == NodeKind::Path && self.root.single_token().is_some())
            && token_width(self.root.text()).is_some_and(|width| receiver_indent + width + suffix > lim.max)
    }
}

/// A closure can return an async or unsafe block. Its own braces follow different layout rules.
/// Whether rustfmt reads `root` as a block when it spans rows (`is_block_expr`): a call, a method, a macro, a block,
/// an array or a record. Parentheses, a binary operator, an index, a prefix and a try defer to their last operand.
/// A field, an await, a tuple and a borrow are not blocks.
pub(super) fn block_expr(mut root: SyntaxNode<'_>) -> bool {
    while let Some(inner) = grouped_operand(root).or_else(|| match root.kind() {
        NodeKind::Binary => crate::binary::right_operand(root),
        NodeKind::Postfix if root.text().ends_with(b"]") => root.child_nodes().nth(1),
        NodeKind::Postfix if root.text().ends_with(b"?") => root.child_nodes().next(),
        NodeKind::Prefix if matches!(root.text().first(), Some(b'!' | b'-' | b'*')) => closure_tail(root),
        _ => None,
    }) {
        root = inner;
    }
    if root.kind() == NodeKind::Postfix
        && (root.text().ends_with(b"]") || method_suffix(root).is_some_and(|suffix| !suffix.ends_with(b")")))
    {
        return false;
    }
    if matches!(root.kind(), NodeKind::Postfix | NodeKind::Expression | NodeKind::Block)
        || root.kind() == NodeKind::Aggregate && !root.text().starts_with(b"(")
    {
        return true;
    }
    let mut rows = root.text().rsplitn(2, |&b| b == b'\n');
    root.kind() == NodeKind::Literal
        && rows.next().is_some_and(|last| last.trim_ascii_start().len() <= 4)
        && rows.next().is_some()
}

fn keyword_block(mut value: SyntaxNode<'_>) -> bool {
    if value.kind() == NodeKind::Postfix
        && nested_argument(value)
        && let Some(child) = sole_argument(value)
    {
        value = child;
    }
    if is_closure(value)
        && let Some(Element::Node(body)) = value.children().last()
    {
        value = body;
    }
    value.kind() == NodeKind::Expression
        && matches!(value.children().next(), Some(Element::Token(Kind::Keyword, _)))
        && matches!(value.children().last(), Some(Element::Node(n)) if n.kind() == NodeKind::Block)
}

pub(super) fn is_closure(value: SyntaxNode<'_>) -> bool {
    value.kind() == NodeKind::Expression
        && value
            .children()
            .any(|c| matches!(c, Element::Token(Kind::Punct(b'|'), _)))
}

fn is_predicate(body: SyntaxNode<'_>) -> bool {
    matches!(
        crate::binary::operator(body),
        Some(b"==" | b"!=" | b"<" | b"<=" | b">" | b">=" | b"&&" | b"||")
    )
}

pub(super) fn predicate_width(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    is_predicate(body).then(|| binary_tail_width(lim, body)).flatten()
}

pub(super) fn closure_tail(value: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let Element::Node(body) = value.children().last()? else {
        return None;
    };
    Some(body)
}

#[derive(Clone, Copy)]
pub(super) struct ConditionalClosure {
    open: u8,
    head: u8,
    tail: u8,
    braced: bool,
    single: bool,
    expand: bool,
}

impl ConditionalClosure {
    pub(super) fn placement(self, lim: crate::Limits, used: usize) -> Placement {
        let open = usize::from(self.open);
        let head = usize::from(self.head);
        let tail = usize::from(self.tail);
        if open > lim.call || used + open > lim.max {
            return Placement::Argument;
        }
        // Reserve the method's closing parenthesis. The condition first gets the whole argument line.
        let room = lim.max.saturating_sub(used + open + 1);
        if self.braced && (head + 1 > room || tail <= room && head + tail > room) {
            return Placement::Block;
        }
        if self.expand && tail > room && head < room && open + head < lim.call {
            return Placement::Inline;
        }
        if !self.single && open + head + tail >= lim.call {
            return Placement::Argument;
        }
        if head + tail > room {
            Placement::Method
        } else {
            Placement::Inline
        }
    }
}

/// A loop with an empty body can stay on the line with its closure parameters.
pub(super) fn multiline_loop(body: SyntaxNode<'_>) -> Option<&[u8]> {
    if body.kind() != NodeKind::Expression {
        return None;
    }
    let Element::Token(Kind::Keyword, word) = body.children().next()? else {
        return None;
    };
    let keyword = &body.text()[..word.len()];
    if !matches!(keyword, b"while" | b"for" | b"loop") {
        return None;
    }
    let block = closure_tail(body)?;
    (block.kind() == NodeKind::Block && block.text()[1..].trim_ascii_start() != b"}").then_some(keyword)
}

/// A closure needs braces when its call or tuple takes more than one line.
pub(super) fn multiline_closure_body(lim: crate::Limits, body: SyntaxNode<'_>) -> bool {
    if is_if(body) {
        return crate::layout::short_if_width(lim, body).is_none();
    }
    if body.range().len() <= 20 {
        return false;
    }
    match body.kind() {
        NodeKind::Postfix => {
            matches!(body.children().next(), Some(Element::Node(callee))
            if matches!(callee.kind(), NodeKind::Path | NodeKind::Postfix))
                && (multiline_call(lim, body)
                    || method_call(body)
                        && sole_argument(body).is_some_and(|arg| {
                            is_closure(arg)
                                && closure_tail(arg).is_some_and(|tail| {
                                    tail.kind() == NodeKind::Block && block_tail(tail).is_none() && !empty_group(tail)
                                })
                        }))
        }
        NodeKind::Aggregate => multiline_tuple(lim, body),
        NodeKind::Expression => crate::macro_args::Shape::call(lim, body).is_some_and(|(_, s)| s.wraps_arguments),
        _ => false,
    }
}

pub(super) fn short_argument(lim: crate::Limits, value: SyntaxNode<'_>) -> bool {
    match value.kind() {
        NodeKind::Literal => value.text().len() <= 10,
        NodeKind::Path => value.range().len() <= 10 && single_segment(value),
        NodeKind::Prefix | NodeKind::Postfix | NodeKind::Aggregate | NodeKind::Binary => {
            (value.range().len() <= 10
                || value
                    .text()
                    .iter()
                    .filter(|b| !b.is_ascii_whitespace())
                    .nth(10)
                    .is_none())
                && simple_operand(value)
                && operand_width(lim, value).is_some_and(|width| width <= 10)
        }
        _ => false,
    }
}

fn single_segment(path: SyntaxNode<'_>) -> bool {
    path.children()
        .filter(|c| matches!(c, Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, _)))
        .take(2)
        .count()
        == 1
}

/// Each operand of a short borrow, field, index, repeat, or cast must also be simple.
fn simple_operand(node: SyntaxNode<'_>) -> bool {
    match node.kind() {
        NodeKind::Literal => return true,
        NodeKind::Path => return single_segment(node),
        NodeKind::Prefix if matches!(node.text().first(), Some(b'&' | b'*' | b'!' | b'-')) => {}
        NodeKind::Postfix
            if !node.children().any(|c| match c {
                Element::Token(Kind::Punct(b'('), _) => true,
                Element::Token(Kind::Keyword, r) => {
                    &node.text()[r.start - node.range().start..r.end - node.range().start] == b"await"
                }
                _ => false,
            }) => {}
        NodeKind::Aggregate
            if node.text().starts_with(b"[")
                && node
                    .children()
                    .any(|c| matches!(c, Element::Token(Kind::Punct(b';'), _))) => {}
        NodeKind::Binary if crate::binary::operator(node) == Some(b"as") => {}
        _ => return false,
    }
    node.children().all(|c| match c {
        Element::Node(n) if !matches!(n.kind(), NodeKind::Operator | NodeKind::Type) => simple_operand(n),
        _ => true,
    })
}

struct ChainClosure {
    outer: u8,
    nested: u8,
    head: ClosureHead,
}

impl ChainClosure {
    fn break_width(&self, lim: crate::Limits, column: usize) -> Option<usize> {
        let outer = usize::from(self.outer);
        if self.nested != 0 {
            // The outer call also reserves its closing parenthesis.
            return match self.head.placement(lim, self.nested, column + outer + 1) {
                Placement::Argument => Some(outer),
                Placement::Block => Some(outer + usize::from(self.nested)),
                Placement::Inline | Placement::Method => None,
            };
        }
        let end = column + outer;
        let wraps = if self.head.block {
            self.head.block_wraps(lim, end)
        } else {
            self.head.wraps(lim, end)
        };
        wraps.then_some(outer)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ClosureHead {
    width: u8,
    reserve: u8,
    block: bool,
    typed_body: Option<u8>,
    record_width: u8,
    pub(super) fixed_width: u8,
    pub(super) method_tries: u8,
    pub(super) call: bool,
    wide_method: bool,
    pub(super) match_width: u8,
    subject: Option<NodeKind>,
    match_call: bool,
}

impl ClosureHead {
    /// The record name shares the first argument line unless the closure needs a block.
    pub(super) fn wide_record(self, lim: crate::Limits, used: usize) -> bool {
        usize::from(self.record_width) > lim.call
            && (usize::from(self.width) >= lim.call || used + usize::from(self.record_width) <= lim.max)
    }

    fn block_wraps(self, lim: crate::Limits, used: usize) -> bool {
        usize::from(self.width) >= lim.call || self.header_overflows(lim, used)
    }

    /// A nested method can move its closure below the opening parenthesis.
    /// Only the part that stays on the first line counts toward the outer argument limit.
    pub(super) fn placement(self, lim: crate::Limits, open: u8, used: usize) -> Placement {
        let open = usize::from(open);
        // A vertical call reserves the printed tries. An inline method also budgets them on the receiver and method.
        let tries = usize::from(self.method_tries);
        if open > lim.call || used + open + tries > lim.max {
            Placement::Argument
        } else if self.block_wraps(lim, used + open + 3 * tries) {
            Placement::Block
        } else if open + usize::from(self.width) + 1 > lim.call {
            Placement::Argument
        } else {
            Placement::Inline
        }
    }

    /// A tuple or a chain can break inside the subject. Keep the block when that would split the condition.
    fn match_layout(self, lim: crate::Limits, column: usize, suffix: usize, tries: usize, nested: bool) -> MatchLayout {
        let argument = usize::from(self.match_width);
        let end = column + argument;
        // A nested method can move the closure before splitting a field access.
        let split_subject = self.subject == Some(NodeKind::Aggregate)
            || self.subject == Some(NodeKind::Postfix) && (!nested || self.match_call);
        if end + tries > lim.max + 2 || split_subject && end + suffix >= lim.max {
            return MatchLayout::Block;
        }
        // A simple name can keep its own line and move the opening brace to the next one.
        let brace = usize::from(end > lim.max) * 2;
        if argument - brace > lim.call || end - brace + 1 + suffix > lim.max {
            MatchLayout::Vertical
        } else {
            MatchLayout::Inline
        }
    }

    /// Fit the first line that the inner method will actually print.
    pub(super) fn match_placement(
        self,
        lim: crate::Limits,
        open: u8,
        column: usize,
        suffix: usize,
    ) -> (Placement, usize) {
        let tries = usize::from(self.method_tries);
        let after_open = column + usize::from(open);
        let width = match self.match_layout(lim, after_open, suffix + 3 * tries, tries, true) {
            MatchLayout::Inline => self.match_width,
            MatchLayout::Block if !self.block_wraps(lim, after_open + suffix + 3 * tries) => self.width + 1,
            MatchLayout::Block | MatchLayout::Vertical => 0,
        };
        if usize::from(open.saturating_add(width)) > lim.call || after_open + suffix + tries > lim.max {
            (Placement::Argument, 0)
        } else if width == 0 {
            (Placement::Block, usize::from(open))
        } else {
            (Placement::Inline, usize::from(open + width))
        }
    }

    /// A method body can lose its braces when the closure moves to a line of its own.
    pub(super) fn move_nested(&mut self, lim: crate::Limits, room: usize) -> bool {
        self.call |= self.wide_method;
        (self.block || self.call) && self.header_overflows(lim, lim.max.saturating_sub(room))
    }

    fn header_overflows(self, lim: crate::Limits, used: usize) -> bool {
        used + usize::from(self.width) + 2 + usize::from(self.reserve) > lim.max
    }

    pub(super) fn split_call(self, lim: crate::Limits, call: SyntaxNode<'_>, after_open: usize, suffix: usize) -> bool {
        self.header_overflows(lim, after_open + suffix)
            && Shape::measure(lim, call, false).is_some_and(|shape| shape.closure_call().is_some())
    }

    /// Save the decision while the caller still knows the closing punctuation.
    pub(super) fn move_match(&mut self, lim: crate::Limits, column: usize, suffix: usize, tries: usize) -> bool {
        let layout = self.match_layout(lim, column, suffix, tries, false);
        self.block = layout == MatchLayout::Block;
        layout == MatchLayout::Vertical
    }

    pub(super) fn match_block(self) -> bool {
        self.match_width != 0 && self.block
    }

    /// A short conditional can use a separate argument line before it expands into a block.
    pub(super) fn split_conditional(self, lim: crate::Limits, call: SyntaxNode<'_>, column: usize) -> bool {
        if !self.block
            && !self.call
            // A short conditional has at most 50 columns of the 60-column argument budget.
            && usize::from(self.width) > lim.call.saturating_sub(lim.single)
            && let Some(body) = sole_argument(call).and_then(closure_tail)
            && let tail = block_tail(body).unwrap_or(body)
            && is_if(tail)
            && let Some(width) = crate::layout::short_if_width(lim, tail)
        {
            let total = usize::from(self.width) + usize::from(width);
            return total > lim.call && column + total + 2 > lim.max;
        }
        false
    }

    pub(super) fn wraps(self, lim: crate::Limits, after_open: usize) -> bool {
        self.wraps_at(lim, after_open, false)
    }

    pub(super) fn wraps_at(self, lim: crate::Limits, after_open: usize, tail: bool) -> bool {
        let width = usize::from(self.width);
        if let Some(body) = self.typed_body {
            // A typed callback can use the whole line when both braces fit.
            let end = after_open + width + 2;
            width >= lim.call && end + usize::from(body) > lim.max || end >= lim.max
        } else if self.match_width != 0 || self.call {
            width + 1 > lim.call
        } else if self.block {
            // A block tail ends at the brace. Other expressions reserve their final punctuation.
            width + 1 > lim.call
                || after_open + width + 2 + usize::from(!tail) + usize::from(self.reserve != 0) > lim.max
        } else {
            after_open + width + 2 > lim.max
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MatchLayout {
    Inline,
    Vertical,
    Block,
}

/// Measure a closure through the space before its body, including an explicit return type.
pub(super) fn closure_head(lim: crate::Limits, value: SyntaxNode<'_>) -> Option<ClosureHead> {
    let body = closure_tail(value)?;
    let (width, typed) = closure_prefix_width(lim, value, body)?;
    let subject = if typed {
        None
    } else if is_match(body) {
        // A comment inside an arm does not move the opening brace of a direct match.
        let subject = body.child_nodes().next()?;
        let commented = body
            .tokens()
            .take_while(|(kind, r)| *kind != Kind::Punct(b'{') || r.start < subject.range().end)
            .any(|(kind, _)| matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)));
        (!commented).then_some(subject)
    } else {
        match_subject(body)
    };
    let match_width = subject
        .and_then(|a0| match_header_width(lim, a0))
        .map_or(0, |head| line_width(width + head));
    let tail = if body.kind() == NodeKind::Block {
        block_tail(body)
    } else {
        Some(body)
    };
    // A macro with braces keeps the surrounding closure block.
    let block = tail.is_some_and(|expr| {
        crate::binary::operator(expr).is_some_and(crate::binary::assignment)
            && operand_width(lim, expr).is_some_and(|w| width + w > lim.call)
    }) || multiline_loop(body) == Some(b"loop")
        || body.kind() == NodeKind::Block
            && body.range().len() > 2
            && tail.is_none_or(|expr| {
                multiline_tuple(lim, expr)
                    || width >= lim.call && flat_closure_body(lim, expr).is_none_or(|tail| width + tail > lim.max)
                    || multiline_loop(expr).is_some()
                    || is_if(expr) && (width >= lim.call || multiline_closure_body(lim, expr))
                    || crate::macro_args::call_group(expr).is_some_and(|g| g.text().starts_with(b"{"))
            });
    Some(ClosureHead {
        width: line_width(width),
        reserve: line_width(closure_reserve(value)),
        block,
        typed_body: typed.then(|| {
            if body.text() == b"{}" {
                2
            } else {
                inline_block_width(lim, body).map_or(lim.over, |w| w.saturating_add(4))
            }
        }),
        record_width: tail
            .and_then(|a0| record_start(lim, a0))
            .map_or(0, |head| line_width(width + head)),
        method_tries: 0,
        call: tail.is_some_and(|a0| inline_call_body(lim, a0)),
        wide_method: tail.is_some_and(|n| {
            n.kind() == NodeKind::Postfix
                && method_call(n)
                && (closure_call_width(lim, n).is_some_and(|w| width + w > lim.call)
                    || sole_argument(n).is_some_and(is_closure)
                    || n.method_receiver().and_then(sole_argument).is_some_and(is_closure))
        }),
        fixed_width: macro_tail_width(body)
            .or_else(|| crate::binary::starts_with_block(body).then(|| operand_width(lim, body))?)
            .map_or(0, |tail| line_width(width + tail)),
        match_width,
        subject: subject.map(|node| node.kind()),
        match_call: subject.and_then(function_open).is_some(),
    })
}

/// A comment inside a match keeps the source block around it.
fn match_width(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    match_header_width(lim, match_subject(body)?)
}

/// A match subject can break after its receiver or function name. Include any prefix on that name.
fn match_base_width(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    let subject = match_subject(body)?;
    let mut base = chain_operand(subject);
    if base.kind() != NodeKind::Postfix {
        return None;
    }
    while base.kind() == NodeKind::Postfix && (method_suffix(base).is_some() || call_open(base).is_some()) {
        let Element::Node(receiver) = base.children().next()? else {
            return None;
        };
        base = receiver;
    }
    flat_width(lim, subject, subject.range().start, base.range().end, None).map(|(width, _)| width)
}

/// A call in the match subject can put its arguments below the closure parameters.
pub(super) fn match_first_line(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    let subject = match_subject(body)?;
    // Preserve the original block when the arguments contain an unmeasured expression.
    let full = match_header_width(lim, subject)?;
    if let Some(open) = function_open(subject) {
        return Some(b"match ".len() + flat_width(lim, subject, open, open, None)?.0);
    }
    Some(full)
}

fn function_open(subject: SyntaxNode<'_>) -> Option<usize> {
    if subject.kind() != NodeKind::Postfix
        || !matches!(subject.children().next(), Some(Element::Node(path)) if path.kind() == NodeKind::Path)
    {
        return None;
    }
    call_open(subject)
}

fn match_header_width(lim: crate::Limits, subject: SyntaxNode<'_>) -> Option<usize> {
    Some(b"match  {".len() + operand_width(lim, subject)?)
}

/// A call or a tuple gives the subject a parenthesis where it can break.
fn grouped_subject(subject: SyntaxNode<'_>) -> bool {
    subject.text().contains(&b'(')
}

/// Rustfmt moves a flat match below the arrow when its subject would break at a parenthesis beside the arrow.
pub(super) fn grouped_match(tail: SyntaxNode<'_>) -> bool {
    is_match(tail) && match_subject(tail).is_some_and(grouped_subject)
}

fn match_subject(body: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let tail = if body.kind() == NodeKind::Block {
        block_tail(body)?
    } else {
        body
    };
    if !is_match(tail)
        || tail
            .tokens()
            .any(|(kind, _)| matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)))
    {
        return None;
    }
    tail.child_nodes().next()
}

pub(super) fn is_match(node: SyntaxNode<'_>) -> bool {
    node.kind() == NodeKind::Expression
        && matches!(node.children().next(), Some(Element::Token(Kind::Keyword, r)) if &node.text()[..r.len()] == b"match")
}

pub(super) fn is_if(node: SyntaxNode<'_>) -> bool {
    node.kind() == NodeKind::Expression
        && matches!(node.children().next(), Some(Element::Token(Kind::Keyword, r)) if &node.text()[..r.len()] == b"if")
}

fn method_suffix(callee: SyntaxNode<'_>) -> Option<&[u8]> {
    if callee.kind() != NodeKind::Postfix {
        return None;
    }
    callee.children().find_map(|c| match c {
        Element::Node(op) if op.kind() == NodeKind::Operator && op.text() == b"." => {
            Some(callee.text()[op.range().end - callee.range().start..].trim_ascii())
        }
        _ => None,
    })
}

/// A borrow or unary operator stays beside the receiver when the argument breaks.
pub(super) fn chain_operand(mut value: SyntaxNode<'_>) -> SyntaxNode<'_> {
    while value.kind() == NodeKind::Prefix {
        let Some(Element::Node(inner)) = value.children().last() else {
            break;
        };
        value = inner;
    }
    value
}

pub(super) fn method_call(call: SyntaxNode<'_>) -> bool {
    matches!(call.children().next(), Some(Element::Node(callee)) if method_suffix(callee).is_some())
}

/// A method of this chain holds only a comment between its parentheses. Rustfmt drops that comment, detects the
/// loss and returns the whole chain as written (`recover_comment_removed`).
pub(super) fn commented_method(mut link: SyntaxNode<'_>) -> bool {
    while link.kind() == NodeKind::Postfix {
        if method_call(link) && link.text().contains(&b'/') {
            let mut comment = false;
            let empty = link
                .children()
                .skip_while(|c| !matches!(c, Element::Token(Kind::Punct(b'('), _)))
                .skip(1)
                .all(|c| match c {
                    Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) => {
                        comment = true;
                        true
                    }
                    Element::Token(Kind::Whitespace | Kind::Punct(b')'), _) => true,
                    _ => false,
                });
            if empty && comment {
                return true;
            }
        }
        let Some(Element::Node(receiver)) = link.children().next() else {
            break;
        };
        link = receiver;
    }
    false
}

/// A chain can end its first line inside the final method's type argument.
pub(super) fn method_type_break(lim: crate::Limits, call: SyntaxNode<'_>, column: usize, continuation: usize) -> bool {
    if call.range().len() + column <= lim.max {
        return false;
    }
    let Some(Element::Node(callee)) = call.children().next() else {
        return false;
    };
    if callee.kind() != NodeKind::Postfix || !callee.text().ends_with(b">") {
        return false;
    }
    let Some(Element::Node(receiver)) = callee.children().next() else {
        return false;
    };
    if receiver.range().len() > lim.call {
        return false;
    }
    let Some(Element::Node(args)) = callee
        .children()
        .find(|e| matches!(e, Element::Node(n) if n.kind() == NodeKind::Generics))
    else {
        return false;
    };
    let Some(width) = operand_width(lim, receiver) else {
        return false;
    };
    if column + width + usize::from(crate::type_width::method_type(lim, args)) <= lim.max
        || operand_width(lim, call).is_some_and(|full| full.saturating_sub(width) + continuation <= lim.max)
    {
        return false;
    }
    let Some(Element::Node(ty)) = args
        .children()
        .find(|e| matches!(e, Element::Node(n) if n.kind() == NodeKind::Type))
    else {
        return false;
    };
    let Some(open) = crate::type_width::inner_break(lim, ty, lim.call) else {
        return false;
    };
    let Some(prefix) = crate::type_width::flat_until(lim, args, args.range().start, open + 1) else {
        return false;
    };
    let limit = if receiver.kind() == NodeKind::Postfix {
        lim.call
    } else {
        lim.max
    };
    flat_width(lim, callee, callee.range().start, args.range().start, None)
        .is_some_and(|(head, _)| head + usize::from(prefix) <= limit.min(lim.max.saturating_sub(column)))
}

/// A callback can align the links with their receiver if one more indent would overflow the method name.
pub(super) fn align_callback_method(lim: crate::Limits, call: SyntaxNode<'_>, column: usize) -> bool {
    let Some(Element::Node(callee)) = call.children().next() else {
        return false;
    };
    method_suffix(callee).is_some_and(|name| {
        let end = column + name.len() + 2;
        end <= lim.max && end + 4 > lim.max && name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
    })
}

/// Even a short caller must fit the first row of a multiline argument in its list.
pub(super) fn wide_argument_head(
    lim: crate::Limits,
    outer: SyntaxNode<'_>,
    room: usize,
    indent: usize,
    short: bool,
    nested: Option<usize>,
    column: usize,
) -> bool {
    let Some(call) = sole_argument(outer).filter(|n| n.kind() == NodeKind::Postfix && n.range().len() > 30) else {
        return false;
    };
    // The outer call has to break first if a path cannot split inside the argument budget.
    if let Some(Element::Node(callee)) = call.children().next()
        && callee.text().ends_with(b">")
        && (callee.kind() == NodeKind::Postfix
            && matches!(callee.children().next(), Some(Element::Node(n)) if n.kind() == NodeKind::Path)
            || path_break(lim, callee, lim.call + 2).is_some_and(|head| head > lim.call))
        && operand_width(lim, call).is_some_and(|width| width > room || indent + width + 1 > lim.max)
    {
        return true;
    }
    if !method_call(call) {
        // A type list on a nested receiver can break when the whole call moves to the next line.
        return call.text().contains(&b'<')
            && multiline_call(lim, call)
            && call.children().skip(1).any(|arg| {
                matches!(arg, Element::Node(n) if n.kind() == NodeKind::Postfix
                    && Shape::measure(lim, n, false).is_some_and(|s| s.receiver + indent >= lim.max
                        && s.root.text().contains(&b'<')
                        && s.retain_statement(lim, n, indent, indent + 4, 1, false, true)))
            });
    }
    // A method with a nested method argument must fit both openings before the inner list can split.
    if !short
        && method_call(outer)
        && call
            .method_receiver()
            .is_some_and(|receiver| function_open(receiver).is_some())
        && let Some(inner) = sole_argument(call).filter(|&arg| method_call(arg) && sole_argument(arg).is_none())
        && let Some(open) = call_open(inner)
        && flat_width(lim, call, open, open, None).is_some_and(|(head, _)| head > room.min(lim.call))
        && operand_width(lim, call).is_some_and(|width| width > room)
    {
        return true;
    }
    // A short caller can keep the receiver beside it and break before a dot.
    // Otherwise a method with wrapping arguments must fit through its opening parenthesis.
    if !short
        && let Some(open) = call_open(call)
        && let Some((head, _)) = flat_width(lim, call, open, open, None)
        && (head > room || nested.is_some_and(|left| head > left))
    {
        if multiline_call(lim, call)
            && !call
                .children()
                .any(|c| matches!(c, Element::Node(arg) if is_closure(arg)))
        {
            return true;
        }
        if head > room && sole_argument(call).is_some_and(|arg| range_argument(arg) || function_open(arg).is_some()) {
            return true;
        }
    }
    if let Some(inner) = sole_argument(call) {
        if let Some(array) =
            sole_argument(inner).filter(|a| a.kind() == NodeKind::Aggregate && a.text().starts_with(b"["))
            && let Some((width, _)) = flat_width(lim, call, array.range().start, array.range().start, None)
            && operand_width(lim, array).is_some_and(|w| width + w + 2 > room)
        {
            return width >= lim.call && width + 2 <= room;
        }
        if BlockPrefix::read(inner) == Some(BlockPrefix::AsyncMove)
            && let Some((prefix, _)) = flat_width(lim, call, inner.range().start, inner.range().start, None)
            && block_value_width(lim, inner).is_some_and(|width| width > lim.call && indent + prefix + width < lim.max)
        {
            return true;
        }
        // A range or cast that fits beside the last method can shed the callback braces.
        if is_closure(inner)
            && let Some(block) = closure_tail(inner)
            && let Some(tail) = (if block.kind() == NodeKind::Block {
                block_tail(block)
            } else {
                Some(block)
            })
            && (tail.kind() == NodeKind::Range || crate::binary::operator(tail) == Some(b"as"))
            && let Some(Element::Node(callee)) = call.children().next()
            && let Some(Element::Node(receiver)) = callee.children().next()
            && let Some((prefix, head)) = flat_width(lim, call, receiver.range().end, block.range().start, None)
            && let Some(width) = operand_width(lim, tail)
            && prefix + width + 1 > room.max(lim.call)
            && Shape::measure(lim, call, false).is_some_and(|shape| shape.links <= 2)
        {
            return indent + prefix - head + width + 2 <= lim.max;
        }
    }
    if !call.text().contains(&b'{') {
        return false;
    }
    let Some(arg) = sole_argument(call) else {
        return short
            && Shape::measure(lim, call, false).is_some_and(|s| s.links == 1)
            && move_closure_call(lim, call, room, indent, column) == Some(true);
    };
    let (end, extra) = if let Some(brace) = crate::layout::record_open(lim, arg) {
        (brace - 1, 2)
    } else {
        let mut block = arg;
        while block.kind() == NodeKind::Postfix {
            let Some(inner) = sole_argument(block) else {
                return false;
            };
            block = inner;
        }
        if is_closure(block) && closure_tail(block).is_some_and(|a0| tall_callback(lim, a0)) {
            let Some(head) = closure_head(lim, block) else {
                return false;
            };
            (block.range().start, usize::from(head.width) + 1)
        } else if block.kind() == NodeKind::Block && block.text()[1..].trim_ascii_start() != b"}" {
            (block.range().start, 1)
        } else {
            return false;
        }
    };
    flat_width(lim, call, call.range().start, end, None)
        .is_some_and(|(head, _)| head + extra > lim.call && head + extra < room)
}

/// When a nested method shares a caller's line, its own arguments cannot break before a dot.
pub(super) fn nested_chain_breaks(lim: crate::Limits, outer: SyntaxNode<'_>, column: Option<usize>) -> bool {
    // A first measurement only checks the chain width. The list then supplies its argument column.
    let indent = column.unwrap_or(0);
    let Some(method) = sole_argument(outer).filter(|&arg| method_call(arg) && arg.range().len() > 30) else {
        return false;
    };
    let chained = |value: SyntaxNode<'_>| {
        value.kind() == NodeKind::Postfix
            && value.range().len() > 20
            && Shape::measure(lim, value, column.is_some()).is_some_and(|s| s.split_at(lim, indent, indent + 4, 1))
    };
    let direct = |value: SyntaxNode<'_>| {
        value
            .children()
            .skip(1)
            .any(|e| matches!(e, Element::Node(n) if chained(n)))
    };
    if direct(method) {
        return true;
    }
    method.children().skip(1).any(|child| {
        let Element::Node(value) = child else { return false };
        if value.kind() == NodeKind::Aggregate && value.text().starts_with(b"[") {
            return if column.is_some() {
                array_chain_breaks(lim, value, indent) && array_chain_breaks(lim, value, indent + 4)
            } else {
                direct(value)
            };
        }
        value.kind() == NodeKind::Postfix && value.range().len() > 30 && direct(value)
    })
}

/// A break before the array indents each element one level further.
/// With less space, a final method can break inside its own argument list.
pub(super) fn array_chain_breaks(lim: crate::Limits, array: SyntaxNode<'_>, indent: usize) -> bool {
    array.children().any(|child| {
        matches!(child, Element::Node(n) if n.kind() == NodeKind::Postfix && n.range().len() > 20
            && Shape::read(lim, n).is_some_and(|s| s.split_at(lim, indent, indent + 4, 1)))
    })
}

/// A method beside an outer callee cannot split a chain inside a record or array.
pub(super) fn aggregate_chain_breaks(lim: crate::Limits, method: SyntaxNode<'_>, indent: usize) -> bool {
    let Some(value) = sole_argument(method) else {
        return false;
    };
    let array = value.kind() == NodeKind::Aggregate && value.text().starts_with(b"[");
    // A vertical function list can contain a record. Its fields inherit the method's chain restriction.
    let nested_record = !array
        && function_open(value).is_some()
        && sole_argument(value).is_none()
        && value
            .children()
            .skip(1)
            .any(|c| matches!(c, Element::Node(n) if crate::layout::record_open(lim, n).is_some()));
    if !array && !nested_record && crate::layout::record_open(lim, value).is_none() {
        return false;
    }
    let mut start = None;
    value.descendants().any(|n| {
        if n.kind() != NodeKind::Postfix || start == Some(n.range().start) {
            return false;
        }
        // An array element can break inside the final method instead of before a dot.
        // Look for a method with a multiline conditional before measuring its chain.
        if array && !sole_argument(n).is_some_and(|a| is_if(a) && crate::layout::short_if_width(lim, a).is_none()) {
            return false;
        }
        start = Some(n.range().start);
        n.range().len() > 20 && Shape::measure(lim, n, false).is_some_and(|s| s.split_at(lim, indent, indent + 4, 1))
    })
}

/// A single name or boolean before `&& let` can carry unary operators, grouping and tries.
pub(super) fn simple_condition(mut value: SyntaxNode<'_>) -> bool {
    loop {
        let Some((inner, _)) = before_tries(chain_operand(value)) else {
            return false;
        };
        if let Some(group) = grouped_operand(inner) {
            value = group;
        } else if inner.range() == value.range() {
            return matches!(inner.text(), b"true" | b"false")
                || inner.kind() == NodeKind::Path && single_segment(inner);
        } else {
            value = inner;
        }
    }
}

/// Measure a long nested method with a flat receiver and several arguments that fit on one line.
pub(super) fn wide_method(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<(usize, usize, usize)> {
    let receiver = call.method_receiver()?;
    if !call.text().contains(&b',') && (receiver.range().len() <= lim.call || function_open(receiver).is_none())
        || sole_argument(call).is_some()
        || multiline_call(lim, call)
        || tall_arguments(lim, call)
    {
        return None;
    }
    if receiver.kind() != NodeKind::Path && !inline_call_body(lim, receiver) {
        return None;
    }
    let open = call_open(call)?;
    let (width, head) = flat_width(lim, call, open, call.range().end, None)?;
    (width > lim.call).then_some((head, width.checked_sub(operand_width(lim, receiver)?)?, width))
}

/// A short path can keep its first method at the start of a continuation.
pub(super) fn short_receiver(call: SyntaxNode<'_>) -> Option<&[u8]> {
    let receiver = call.method_receiver()?;
    (receiver.kind() == NodeKind::Path && receiver.range().len() <= 4).then(|| receiver.text())
}

/// The flat width of two or more arguments whose last cannot overflow (`can_be_overflowed_expr` of rustfmt): only a
/// closure or a block can, also behind a prefix, a try or a cast. Such arguments take one row within the call width, or
/// one row each. `None` for another list or an argument without a flat width. An argument with an attribute takes
/// more rows.
pub(super) fn fixed_arguments_width(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<usize> {
    let open = call_open(call)?;
    let (count, width, last) = (call.child_nodes()).filter(|arg| arg.range().start >= open).fold(
        (0, Some(0), None),
        |(count, width, _), arg| {
            let own = if arg.descendants().any(|n| n.kind() == NodeKind::Attribute) {
                Some(lim.max + 1)
            } else {
                operand_width(lim, arg).or_else(|| condition_width(lim, arg))
            };
            let width = width.zip(own).map(|(a, b)| a + b + 2 * usize::from(count > 0));
            (count + 1, width, Some(arg))
        },
    );
    let mut last = last.filter(|_| count > 1)?;
    while let Some(inner) = crate::binary::cast_operand(last).or_else(|| before_tries(last).map(|(n, _)| n)) {
        if inner.range() == last.range() {
            break;
        }
        last = inner;
    }
    let last = chain_operand(last);
    let block = last.kind() == NodeKind::Block
        || last.kind() == NodeKind::Expression && BlockPrefix::read(last).is_some() && last.text().ends_with(b"}");
    width.filter(|_| !is_closure(last) && !block)
}

/// The flat width of the method `call` from its dot.
fn link_width(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<usize> {
    let Some(Element::Node(callee)) = call.children().next() else {
        return None;
    };
    let dot = callee.children().find_map(|c| match c {
        Element::Node(op) if op.kind() == NodeKind::Operator && op.text() == b"." => Some(op.range().start),
        _ => None,
    })?;
    let (width, prefix) = flat_width(lim, call, dot, call.range().end, None)?;
    Some(width - prefix)
}

/// The receiver and the last method each reserve the trailing tries on a continuation line.
/// A final closure can split its body before the method needs another line.
pub(super) fn method_continuation(lim: crate::Limits, arg: SyntaxNode<'_>) -> Option<usize> {
    let (call, tries) = before_tries(chain_operand(arg))?;
    if !method_call(call) || is_closure(argument_value(last_argument(call)?)) {
        return None;
    }
    Some(link_width(lim, call)? + 2 * tries)
}

/// The flat width of the last link of a method argument, from its dot through its tries, when the link ends in a
/// closure with one expression. Its overflow takes fewer than five rows, which rustfmt keeps (`format_last_child`).
pub(super) fn last_link_width(lim: crate::Limits, arg: SyntaxNode<'_>) -> Option<usize> {
    let (call, tries) = before_tries(chain_operand(arg))?;
    let Some(Element::Node(callee)) = call.children().next().filter(|_| method_call(call)) else {
        return None;
    };
    let body = last_argument(call)
        .filter(|&arg| is_closure(arg))
        .and_then(closure_tail)?;
    let tail = if body.kind() == NodeKind::Block {
        block_tail(body)?
    } else {
        body
    };
    // A conditional can keep five rows or more.
    if is_if(tail) || is_match(tail) {
        return None;
    }
    let dot = callee.children().find_map(|c| match c {
        Element::Node(op) if op.kind() == NodeKind::Operator && op.text() == b"." => Some(op.range().start),
        _ => None,
    })?;
    let (width, prefix) = flat_width(lim, call, dot, call.range().end, None)?;
    Some(width - prefix + tries)
}

/// The flat width of a method argument through the opening parenthesis of its last method. `None` for another argument.
pub(super) fn method_head(lim: crate::Limits, arg: SyntaxNode<'_>) -> Option<usize> {
    let (call, _) = before_tries(chain_operand(arg))?;
    let open = call_open(call).filter(|_| method_call(call))?;
    flat_width(lim, call, open, open, None).map(|(width, _)| width + arg.range().len() - call.range().len())
}

/// Whether a field or `.await` ends the argument, also behind a prefix, a cast or a try.
pub(super) fn ends_in_field(arg: SyntaxNode<'_>) -> bool {
    method_suffix(argument_value(arg)).is_some()
}

pub(super) fn short_callee(call: SyntaxNode<'_>) -> bool {
    matches!(call.children().next(), Some(Element::Node(callee))
        if callee.kind() == NodeKind::Path && callee.range().len() < 4
            || method_suffix(callee).is_some_and(|name| name.len() + 1 < 4))
}

fn tall_sequence(lim: crate::Limits, arg: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let group = chain_operand(arg);
    (group.kind() == NodeKind::Aggregate
        && matches!(group.text().first(), Some(b'(' | b'['))
        && tall_arguments(lim, group))
    .then_some(group)
}

/// Three unpacked arguments or a second argument with a multiline block need at least five lines.
pub(super) fn tall_arguments(lim: crate::Limits, call: SyntaxNode<'_>) -> bool {
    let mut count = 0;
    let mut short = true;
    for child in call.children().skip(1) {
        if let Element::Node(arg) = child {
            count += 1;
            short = short && short_argument(lim, arg);
            if !short && count >= 3
                || count == 2
                    && (arg.kind() == NodeKind::Block && block_value_width(lim, arg).is_none()
                        || is_closure(arg) && closure_head(lim, arg).is_some_and(|head| head.block))
            {
                return true;
            }
        }
    }
    false
}

/// A vertical method can keep a receiver's closing line if it needs at least five lines.
/// A final closure can first put its body below the opening brace.
pub(super) fn closing_row_width(lim: crate::Limits, call: SyntaxNode<'_>, start: usize) -> Option<usize> {
    if !tall_arguments(lim, call) {
        return None;
    }
    let list = closure_arguments(lim, call, start)?;
    let width = usize::from(list.required);
    if list.first.is_none()
        && let Some(arg) = call.child_nodes().filter(|&n| n.range().start >= start).last()
        && is_closure(arg)
        && let Some(body) = closure_tail(arg)
        && body.kind() == NodeKind::Path
    {
        return Some(width.saturating_sub(operand_width(lim, body)?) + 1 + closure_reserve(arg));
    }
    Some(width)
}

/// A function or macro call keeps its argument budget through borrows, casts, and try operators.
pub(super) fn nested_argument(node: SyntaxNode<'_>) -> bool {
    let value = argument_value(node);
    match value.kind() {
        NodeKind::Expression => value.child_nodes().any(|n| n.kind() == NodeKind::TokenTree),
        NodeKind::Postfix => call_open(value).is_some() && !method_call(value),
        _ => false,
    }
}

/// Follow the operand of each prefix, cast and try operator to the expression that controls layout.
pub(super) fn argument_value(mut node: SyntaxNode<'_>) -> SyntaxNode<'_> {
    loop {
        match node.kind() {
            NodeKind::Prefix => {}
            NodeKind::Binary if crate::binary::operator(node) == Some(b"as") => {}
            NodeKind::Postfix if node.text().ends_with(b"?") => {}
            _ => return node,
        }
        let Some(inner) = node.child_nodes().find(|&n| n.kind() != NodeKind::Operator) else {
            return node;
        };
        node = inner;
    }
}

/// A block, also behind `unsafe`, `async`, `const` or a `try` block with its type (`try bikeshed T { .. }`).
fn block_like(value: SyntaxNode<'_>) -> bool {
    BlockPrefix::read(value).is_some()
        || value.kind() == NodeKind::Expression
            && value.text().starts_with(b"try")
            && value.child_nodes().last().is_some_and(|n| n.kind() == NodeKind::Block)
}

/// Rustfmt gives each item of a list its own row when an item takes several rows, unless only the last item does
/// and it can overflow: a closure or a block behind any prefix, try or cast (`can_be_overflowed_expr`).
pub(super) fn holds_multi_row_item(lim: crate::Limits, list: SyntaxNode<'_>, start: usize) -> bool {
    let mut items = list.child_nodes().filter(|n| n.range().start >= start).peekable();
    while let Some(item) = items.next() {
        if items.peek().is_none() && (is_closure(argument_value(item)) || block_like(argument_value(item))) {
            return false;
        }
        // A line comment, a literal of several rows, a match with arms, a block with a statement or a record wider than
        // the record limit takes several rows in every layout.
        if item.tokens().any(|(kind, r)| {
            matches!(kind, Kind::LineComment(_))
                || matches!(kind, Kind::Literal(_)) && item.source()[r].contains(&b'\n')
        }) || item.descendants().any(|n| {
            n.kind() == NodeKind::Block
                && n.child_nodes()
                    .filter(|s| s.kind() == NodeKind::Statement)
                    .enumerate()
                    .any(|(i, s)| i > 0 || s.text().ends_with(b";"))
                || is_match(n) && n.text().windows(2).any(|pair| pair == b"=>")
                || crate::layout::record_open(lim, n).is_some()
                // A macro group keeps the row breaks of its source.
                || n.kind() == NodeKind::TokenTree && n.text().contains(&b'\n')
        }) {
            return true;
        }
    }
    false
}

/// A single statement without a semicolon can supply a block value.
pub(super) fn tail_statement(block: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let mut children = block
        .children()
        .filter(|c| !matches!(c, Element::Token(Kind::Whitespace | Kind::Punct(b'{' | b'}'), _)));
    let Element::Node(statement) = children.next()? else {
        return None;
    };
    if children.next().is_some() || statement.kind() != NodeKind::Statement || statement.text().ends_with(b";") {
        return None;
    }
    Some(statement)
}

/// Return the only tail expression in a block with no comments or other statements.
pub(super) fn block_tail(block: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let statement = tail_statement(block)?;
    let mut items = statement
        .children()
        .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
    let Element::Node(expression) = items.next()? else {
        return None;
    };
    items.next().is_none().then_some(expression)
}

/// Only a lone attributed expression can move the opening brace below the arrow.
pub(super) fn attributed_tail(block: SyntaxNode<'_>) -> bool {
    if block.kind() != NodeKind::Block
        || !block
            .text()
            .strip_prefix(b"{")
            .is_some_and(|body| body.trim_ascii_start().starts_with(b"#["))
    {
        return false;
    }
    tail_statement(block).is_some_and(|statement| {
        statement.children().all(|part| match part {
            Element::Node(n) => n.kind() != NodeKind::Block && crate::macro_args::call_group(n).is_none(),
            Element::Token(kind, _) => kind == Kind::Whitespace,
        })
    })
}

/// A block can keep its braces around a short comparison or tuple.
/// A closure that drops its braces needs a separate measurement at the call site.
pub(super) fn inline_block_width(lim: crate::Limits, block: SyntaxNode<'_>) -> Option<u8> {
    single_tail_width(lim, block, false).or_else(|| {
        let tail = block_tail(block)?;
        if is_closure(tail) {
            return single_tail_width(lim, block, true);
        }
        if tail.kind() == NodeKind::Expression
            && let Some(Element::Token(Kind::Keyword, word)) = tail.children().next()
            && matches!(&tail.text()[..word.len()], b"loop" | b"while" | b"for")
            && let Some(body) = closure_tail(tail)
            && body.kind() == NodeKind::Block
            && body.text()[1..].trim_ascii_start() == b"}"
        {
            if tail.descendants().any(|part| {
                part.kind() == NodeKind::Postfix
                    && part.range().len() > 30
                    && operand_width(lim, part)
                        .is_some_and(|w| w > lim.call && !inline_chain(lim, part, w, lim.max, false))
            }) {
                return None;
            }
            let (header, _) = flat_width(lim, tail, tail.range().start, body.range().start, None)?;
            return Some(line_width(header + b" {}".len()));
        }
        // A prefix operator stays beside the macro call that it applies to.
        let mut call = tail;
        while call.kind() == NodeKind::Prefix {
            call = call.child_nodes().find(|&n| n.kind() != NodeKind::Operator)?;
        }
        if let Some((group, shape)) = crate::macro_args::Shape::call(lim, call)
            && !shape.wraps_arguments
        {
            let (head, _) = flat_width(lim, tail, tail.range().start, group.range().start, None)?;
            let width = head + shape.width;
            return (width <= lim.max).then(|| line_width(width));
        }
        // Count an opaque macro input as written. An async block also keeps its original tokens.
        if let Some(group) = crate::macro_args::call_group(call)
            && !tail.text().contains(&b'\n')
            && (group.text().starts_with(b"(async ") && group.text().ends_with(b"})")
                || matches!(group.text().first(), Some(b'(' | b'['))
                    && crate::macro_args::Shape::measure(lim, group).is_none())
        {
            return token_width(tail.text())
                .filter(|&width| width <= lim.max)
                .map(line_width);
        }
        if crate::binary::flat_value(lim, tail)
            || crate::binary::operator(tail).is_some_and(crate::binary::assignment)
            || tail.kind() == NodeKind::Aggregate
                && matches!(tail.text().first(), Some(b'(' | b'['))
                && !multiline_tuple(lim, tail)
                && !multiline_array(lim, tail)
                && aggregate_fits(lim, tail, 0, false) != Some(false)
        {
            let width = operand_width(lim, tail)?;
            if width <= lim.call
                || width <= lim.max
                    && !tail
                        .descendants()
                        .any(|n| n.kind() == NodeKind::Postfix && multiline_call(lim, n))
            {
                return u8::try_from(width).ok();
            }
        }
        None
    })
}

fn commented(block: SyntaxNode<'_>) -> bool {
    block.text().contains(&b'/')
        && block
            .tokens()
            .any(|(kind, _)| matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)))
}

/// Only a block that contains another block as its entire tail can lose this outer pair of braces.
pub(super) fn closure_block(mut block: SyntaxNode<'_>) -> SyntaxNode<'_> {
    if !block
        .text()
        .get(1..)
        .is_some_and(|s| s.trim_ascii_start().starts_with(b"{"))
        || commented(block)
    {
        return block;
    }
    while let Some(inner) = block_tail(block).filter(|n| n.kind() == NodeKind::Block) {
        block = inner;
    }
    block
}

/// A single-line macro with opaque arguments must move as one unit with its closure parameters.
fn macro_tail_width(body: SyntaxNode<'_>) -> Option<usize> {
    let value = if body.kind() == NodeKind::Block {
        if !body.text().contains(&b'!') {
            return None;
        }
        block_tail(body)?
    } else {
        body
    };
    let group = crate::macro_args::call_group(value)?;
    let text = value.text();
    (group.text().starts_with(b"(")
        && text.is_ascii()
        && !text.contains(&b'\n')
        && crate::macro_args::guarded_input(group))
    .then_some(text.len())
}

pub(super) fn binary_tail_width(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    (body.kind() == NodeKind::Binary && crate::binary::flat_value(lim, body) && !body.descendants().any(is_closure))
        .then(|| operand_width(lim, body))
        .flatten()
}

/// The row of a binary closure body. A nested closure counts without the braces that it can gain.
pub(super) fn binary_body_width(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    binary_tail_width(lim, body).or_else(|| {
        (body.kind() == NodeKind::Binary && crate::binary::flat_value(lim, body))
            .then(|| guard_width(lim, body))
            .flatten()
    })
}

/// Measure a block that can keep a single tail expression between its braces.
pub(super) fn single_tail_width(lim: crate::Limits, block: SyntaxNode<'_>, closure: bool) -> Option<u8> {
    let block = if closure { closure_block(block) } else { block };
    if closure
        && block
            .text()
            .strip_prefix(b"{")
            .is_some_and(|s| s.trim_ascii_start() == b"}")
    {
        return Some(2);
    }
    if closure && commented(block) {
        return None;
    }
    let expression = block_tail(block)?;
    if closure && let Some(width) = macro_tail_width(expression) {
        return Some(line_width(width.min(lim.max + 1)));
    }
    if closure && is_if(expression) {
        return crate::layout::short_if_width(lim, expression);
    }
    if closure && expression.kind() == NodeKind::Prefix && expression.text().starts_with(b"!") {
        return flat_closure_body(lim, expression).map(line_width);
    }
    if closure && expression.kind() == NodeKind::Range {
        return operand_width(lim, expression).filter(|&w| w <= lim.max).map(line_width);
    }
    // Nested closures need their own line budget. An enclosing chain cannot assume that they lose their braces.
    if closure
        && matches!(expression.kind(), NodeKind::Binary | NodeKind::Aggregate)
        && !expression.descendants().any(is_closure)
    {
        if expression.kind() == NodeKind::Aggregate && expression.text().ends_with(b"}") {
            return operand_width(lim, expression)
                .filter(|_| record_start(lim, expression).is_none())
                .map(line_width);
        }
        return inline_block_width(lim, block);
    }
    let mut operand = expression;
    while operand.kind() == NodeKind::Prefix {
        operand = operand.child_nodes().find(|&n| n.kind() != NodeKind::Operator)?;
    }
    if !matches!(operand.kind(), NodeKind::Postfix | NodeKind::Path | NodeKind::Literal)
        && !(expression.kind() == NodeKind::Prefix && free_callee(operand))
        && !(operand.kind() == NodeKind::Expression
            && operand.text().starts_with(b"unsafe")
            && operand.child_nodes().any(|n| n.kind() == NodeKind::Block))
        && !(closure
            && operand.kind() == NodeKind::Expression
            && operand.children().any(|c| match c {
                Element::Token(Kind::Punct(b'|'), _) => true,
                Element::Node(n) if n.kind() == NodeKind::TokenTree && n.text().starts_with(b"(") => {
                    crate::macro_args::Shape::read(lim, n).is_some_and(|s| !s.wraps_arguments)
                }
                _ => false,
            }))
    {
        return None;
    }
    let start = expression.range().start;
    let nested = !closure && expression.text().contains(&b'|');
    let open = if nested || !closure && expression.text().contains(&b'{') && expression.child_nodes().any(is_if) {
        call_open(expression)
    } else {
        None
    };
    let (width, head) = measure_flat(
        lim,
        expression,
        open.unwrap_or(start),
        expression.range().end,
        None,
        closure || nested,
    )?;
    if width > lim.max
        || open.is_some() && width > head + lim.call + 1 && sole_argument(expression).is_none()
        || width > lim.call
            && (Shape::read(lim, operand).is_some_and(|shape| shape.wraps(lim, 0))
                || operand
                    .descendants()
                    .any(|n| n.kind() == NodeKind::Postfix && (multiline_call(lim, n) || wide_arguments(lim, n)))
                || sole_argument(operand).is_some_and(|arg| {
                    argument_break(lim, arg, true).is_some()
                        || arg.kind() == NodeKind::Postfix
                            && Shape::measure(lim, arg, false).is_some_and(|s| s.wraps(lim, 0))
                }))
    {
        return None;
    }
    if closure && let Some(required) = wrapped_call_width(lim, expression) {
        return Some(line_width(required));
    }
    u8::try_from(width).ok()
}

fn before_tries(mut call: SyntaxNode<'_>) -> Option<(SyntaxNode<'_>, usize)> {
    let mut tries = 0;
    while call.kind() == NodeKind::Postfix && call.text().ends_with(b"?") {
        let Some(Element::Node(inner)) = call.children().next() else {
            return None;
        };
        call = inner;
        tries += 1;
    }
    Some((call, tries))
}

pub(super) struct ArmWidth {
    pub(super) inline: u8,
    pub(super) block: usize,
}

/// A block argument shares its opening brace with the arm. Its callee must fit below the arrow.
pub(super) fn block_arm_width(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<ArmWidth> {
    let open = function_open(call)?;
    sole_argument(call).filter(|arg| arg.kind() == NodeKind::Block)?;
    let head = flat_width(lim, call, call.range().start, open, None)?.0;
    Some(ArmWidth {
        inline: line_width(head + 1),
        block: head.saturating_sub(1),
    })
}

/// A nested match or a call with a multiline record shares only its header with the pattern.
pub(super) fn arm_tail_width(lim: crate::Limits, tail: SyntaxNode<'_>) -> Option<ArmWidth> {
    if let Some(group) = crate::macro_args::call_group(tail) {
        let (prefix, shape) = macro_receiver(lim, tail)?;
        let mut input = group
            .children()
            .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
        if !matches!(
            (input.next(), input.next(), input.next(), input.next()),
            (
                Some(Element::Token(Kind::Punct(b'('), _)),
                Some(Element::Token(Kind::Ident | Kind::Literal(_), _)),
                Some(Element::Token(Kind::Punct(b')'), _)),
                None
            )
        ) {
            return None;
        }
        let block = prefix + shape.width;
        return Some(ArmWidth {
            inline: line_width(block),
            block,
        });
    }
    if is_match(tail) {
        let subject = match_subject(tail)?;
        let block = match_header_width(lim, subject)?;
        // A call, a tuple or a record in the subject can break at its own width limit before the line limit.
        if grouped_subject(subject) && (block > b"match  {".len() + lim.call || subject.text().contains(&b'{')) {
            return None;
        }
        return Some(ArmWidth {
            inline: line_width(block),
            block,
        });
    }
    // A jump cannot share the arrow line when its operand needs several lines.
    if tail.kind() == NodeKind::Expression
        && let Some(value) = tail.child_nodes().next()
        && let Some(open) = function_open(value)
        && (multiline_call(lim, value)
            || sole_argument(value).is_some_and(|arg| argument_break(lim, arg, true).is_some()))
    {
        return Some(ArmWidth {
            inline: lim.over,
            block: flat_width(lim, tail, open, open, None)?.0,
        });
    }
    let (call, tries) = before_tries(tail)?;
    if tries == 0
        && let Some(arg) = sole_argument(call)
        && let Some(header) = record_start(lim, arg).filter(|&width| width <= lim.call)
    {
        // The arm already reserves its comma. Both layouts reserve the call's closing parenthesis.
        let prefix = flat_width(lim, call, call.range().start, arg.range().start, None)?.0;
        let block = prefix + header + 1;
        return Some(ArmWidth {
            inline: line_width(block),
            block,
        });
    }
    if multiline_tuple(lim, tail)
        || multiline_array(lim, tail)
        || !flat_call(lim, call)
        || sole_argument(call).is_some_and(|arg| multiline_array(lim, arg) || argument_break(lim, arg, true).is_some())
    {
        return None;
    }
    let shape = Shape::read(lim, tail);
    if shape.as_ref().is_some_and(|s| s.wraps(lim, 0)) {
        return None;
    }
    let width = operand_width(lim, tail)?;
    // A short calculation can fit in full. A longer one can break before the operator.
    if tail.kind() == NodeKind::Binary && width > lim.call {
        return None;
    }
    // A jump with an operand reserves a statement terminator. A bare jump needs only the arm comma.
    let extra = if tail.kind() == NodeKind::Expression && tail.child_nodes().next().is_some() {
        1
    } else if tries != 0 && method_call(call) {
        2 * tries
    } else {
        0
    };
    // At the left margin a short receiver keeps its first method. Only the printed tries take space.
    let keep_first = shape.is_some_and(|s| s.receiver <= 4 && s.links == 1);
    Some(ArmWidth {
        inline: u8::try_from(width + extra).ok()?,
        block: if keep_first { width } else { width + extra },
    })
}

/// Count the preceding arguments, separator and closure header through its opening brace.
pub(super) fn callback_row(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<(usize, usize)> {
    let arg = last_argument(call)?;
    if !is_closure(arg) || sole_argument(call).is_some() {
        return None;
    }
    let head = closure_head(lim, arg)?;
    let (width, open) = flat_width(lim, call, call_open(call)?, arg.range().start, None)?;
    let required = width.checked_sub(open)? + b", {".len() + usize::from(head.width) + usize::from(head.reserve);
    Some((open, required))
}

fn last_argument(call: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    call.children()
        .skip(1)
        .filter_map(|e| match e {
            Element::Node(n) => Some(n),
            Element::Token(_, _) => None,
        })
        .last()
}

pub(super) fn sole_argument(call: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let (call, _) = before_tries(call)?;
    let mut children = call.children();
    children.find(|c| matches!(c, Element::Token(Kind::Punct(b'('), _)))?;
    let mut values = children.filter(|c| !matches!(c, Element::Token(Kind::Whitespace | Kind::Punct(b',' | b')'), _)));
    let Element::Node(value) = values.next()? else {
        return None;
    };
    values.next().is_none().then_some(value)
}

/// A method that takes a callback constructor can break at either opening parenthesis.
pub(super) fn callback_method_open(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<usize> {
    let method = sole_argument(call).filter(|n| n.kind() == NodeKind::Postfix && method_call(*n))?;
    let wrapper = sole_argument(method).filter(|n| n.kind() == NodeKind::Postfix && !method_call(*n))?;
    let closure = sole_argument(wrapper).filter(|&n| is_closure(n))?;
    let head = closure_head(lim, closure)?;
    if !head.block && !head.wide_method {
        return None;
    }
    Some(flat_width(lim, method, method.range().start, wrapper.range().start, None)?.0)
}

/// A method can move its own argument before the outer list moves the receiver.
pub(super) fn nested_method_open(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<(usize, SyntaxNode<'_>)> {
    let method = sole_argument(call)?;
    let inner = sole_argument(method).filter(|&arg| method_call(arg))?;
    Some((
        flat_width(lim, method, method.range().start, inner.range().start, None)?.0,
        inner,
    ))
}

/// Measure a nested method through the opening parenthesis before a block closure.
pub(super) fn method_closure(lim: crate::Limits, argument: SyntaxNode<'_>) -> Option<(u8, ClosureHead)> {
    let (argument, tries) = before_tries(argument)?;
    if !argument.text().contains(&b'|') || !method_call(argument) {
        return None;
    }
    let mut value = argument;
    while value.kind() == NodeKind::Postfix {
        value = sole_argument(value)?;
    }
    // A pipe inside an async block can belong to a nested closure.
    if !is_closure(value) {
        return None;
    }
    let mut head = closure_head(lim, value).filter(|h| h.block)?;
    head.method_tries = line_width(tries);
    let (open, _) = flat_width(lim, argument, argument.range().start, value.range().start, None)?;
    Some((line_width(open), head))
}

/// A method in a single argument first tries to keep every chain on one line.
/// A block around the callback record lets a field break its own chain.
pub(super) fn record_callback_width(lim: crate::Limits, method: SyntaxNode<'_>) -> Option<u8> {
    if !method.text().contains(&b'|') || !method_call(method) {
        return None;
    }
    let closure = sole_argument(method).filter(|&arg| is_closure(arg))?;
    let body = closure_tail(closure)?;
    let record = if body.kind() == NodeKind::Block {
        block_tail(body)?
    } else {
        body
    };
    crate::layout::record_open(lim, record)?;
    if commented(method)
        || !record.children().any(|child| {
            matches!(child, Element::Node(chain) if chain.kind() == NodeKind::Postfix
            && Shape::measure(lim, chain, false).is_some_and(|s| s.wraps(lim, 0)))
        })
    {
        return None;
    }
    let (head, false) = closure_prefix_width(lim, closure, body)? else {
        return None;
    };
    let (open, _) = flat_width(lim, method, method.range().start, closure.range().start, None)?;
    Some(line_width(open + head + 1))
}

/// Keep a nested chain together when moving its final method still leaves the closure on a separate line.
pub(super) fn split_nested_closure(
    lim: crate::Limits,
    call: SyntaxNode<'_>,
    room: usize,
    continuation: usize,
) -> Option<bool> {
    let method = sole_argument(call)?;
    let Element::Node(callee) = method.children().next()? else {
        return None;
    };
    let name = method_suffix(callee)?;
    let arg = sole_argument(method).filter(|&a| is_closure(a))?;
    let body = closure_tail(arg)?;
    let tail = if body.kind() == NodeKind::Block {
        block_tail(body)?
    } else {
        body
    };
    if !method_call(tail) {
        return None;
    }
    let head = closure_head(lim, arg)?;
    let open = flat_width(lim, method, method.range().start, arg.range().start, None)?.0;
    // The header includes the space after the closing pipe. Count the dot and both parentheses.
    let width = name.len() + 3 + usize::from(head.width) + operand_width(lim, tail)?;
    Some(
        width > continuation && head.placement(lim, line_width(open), lim.max.saturating_sub(room)) == Placement::Block,
    )
}

/// Count the borrow, the space before the brace and each nested call's closing delimiter.
fn record_call_head(lim: crate::Limits, call: SyntaxNode<'_>, arg: SyntaxNode<'_>) -> Option<(usize, usize)> {
    let (brace, closers) = record_header(lim, chain_operand(arg))?;
    let (head, prefix) = measure_flat(lim, call, arg.range().start, brace, None, true)?;
    Some((head + 2 + closers, prefix))
}

/// Find the opening brace and count the closing parentheses that share the record's last line.
fn record_header(lim: crate::Limits, mut arg: SyntaxNode<'_>) -> Option<(usize, usize)> {
    if !arg.text().contains(&b'{') {
        return None;
    }
    let mut closers = 0;
    while arg.kind() == NodeKind::Postfix {
        let (call, tries) = before_tries(arg)?;
        arg = sole_argument(call)?;
        closers += 1 + tries * if method_call(call) { 3 } else { 1 };
    }
    if is_closure(arg) {
        arg = closure_tail(arg)?;
        if arg.kind() == NodeKind::Block {
            arg = block_tail(arg)?;
        }
    }
    Some((crate::layout::record_open(lim, arg)? - 1, closers))
}

/// Find the first line break inside a call or macro, through intervening calls with one argument.
fn argument_break(lim: crate::Limits, argument: SyntaxNode<'_>, as_argument: bool) -> Option<usize> {
    let mut value = chain_operand(argument);
    let mut closers = 0;
    let mut nested = None;
    let mut first = argument;
    while value.kind() == NodeKind::Postfix {
        if value
            .child_nodes()
            .any(|op| op.kind() == NodeKind::Operator && op.text() == b"?")
            && let Some(Element::Node(inner)) = value.children().next()
        {
            value = inner;
            continue;
        }
        let next = sole_argument(value);
        if let Some(open) = call_open(value) {
            if multiline_call(lim, value) {
                return Some(open);
            }
            // A nested control expression keeps its header with the innermost function.
            if as_argument
                && closers != 0
                && let Some(header) = next.and_then(|a0| fixed_control_header(lim, a0))
                && let Some(first) = function_open(argument)
                && let Some((width, _)) = flat_width(lim, argument, first, open, None)
                && width + header + closers > lim.call
            {
                return Some(first);
            }
            if !as_argument && value.text().contains(&b'{') {
                let mut args = value.child_nodes().filter(|&arg| arg.range().start >= open).peekable();
                let mut count = 0;
                while let Some(arg) = args.next() {
                    count += 1;
                    if (count > 1 || args.peek().is_some()) && crate::layout::block_argument(lim, arg) {
                        return Some(open);
                    }
                    if count > 1
                        && args.peek().is_none()
                        && is_closure(arg)
                        && let Some((brace, _)) = record_header(lim, arg)
                    {
                        return Some(brace + 1);
                    }
                }
            }
            if (as_argument || closers != 0) && !method_call(value) {
                // A multiline closure still leaves the inner method on the first line.
                if let Some((method, _)) = next.and_then(|a0| method_closure(lim, a0))
                    && let Some((prefix, _)) = flat_width(lim, value, open, open, None)
                    && nested_call_wraps(lim, prefix, prefix + usize::from(method) + 1)
                {
                    return Some(open);
                }
                // A wrapper can force its argument onto multiple lines even when that
                // argument fits alone. Both function names must fit the argument budget.
                if flat_width(lim, value, open, value.range().end, None).is_some_and(|(width, prefix)| {
                    if nested.is_some() && closers != 0 && function_open(argument).is_some() {
                        width > prefix + 1
                            && flat_width(lim, argument, open, open, None)
                                .is_some_and(|(n, _)| n + closers <= lim.call + 1)
                    } else {
                        nested_call_wraps(lim, prefix, width)
                    }
                }) {
                    // A method can break after its first function name. Moving a second opening saves no lines.
                    if !as_argument
                        && first.range() != argument.range()
                        && let Some(head) = function_open(first)
                    {
                        return Some(head);
                    }
                    nested = Some(open);
                }
            }
        }
        let Some(next) = next else {
            return nested;
        };
        if method_call(value) {
            first = next;
            closers = 0;
        } else {
            closers += 1;
        }
        value = next;
    }
    if as_argument && multiline_tuple(lim, value) {
        return Some(value.range().start + 1);
    }
    if let Some((group, shape)) = crate::macro_args::Shape::call(lim, value)
        && let Some((prefix, _)) = flat_width(lim, first, first.range().start, group.range().start, None)
        && prefix + shape.width + closers > lim.call
        && (as_argument || first.range() == argument.range())
    {
        return Some(group.range().start + 1);
    }
    nested
}

/// A cast budgets its left operand through the first unavoidable list break.
pub(super) fn cast_head(lim: crate::Limits, operand: SyntaxNode<'_>) -> Option<(usize, bool)> {
    let value = chain_operand(operand);
    if operand.single_token().is_some()
        || grouped_operand(operand).is_some_and(|a0| crate::binary::flat_value(lim, a0))
        || value.kind() == NodeKind::Postfix && value.text().ends_with(b"]")
    {
        return Some((operand_width(lim, operand)?, false));
    }
    if operand.kind() != NodeKind::Postfix || !operand.text().ends_with(b")") && !operand.text().ends_with(b"?") {
        return None;
    }
    if let Some(shape) = Shape::read(lim, operand)
        && shape.links > 1
        && shape.wraps(lim, 0)
    {
        return (shape.receiver > lim.call && shape.root.kind() == NodeKind::Path).then_some((shape.receiver, true));
    }
    if let Some(inner) = sole_argument(operand)
        && let Some((function, tries)) = before_tries(inner)
        && let Some(open) = function_open(function)
        && (operand_width(lim, inner)? > lim.call || multiline_call(lim, function))
    {
        let next = sole_argument(function).and_then(function_open);
        let through = if let Some(end) = next
            && let Some((width, _)) = flat_width(lim, function, end, end, None)
            && width + 1 + tries <= lim.call
        {
            end
        } else {
            open
        };
        let through = if flat_width(lim, function, through, through, None)?.0 > lim.call {
            call_open(operand)?
        } else {
            through
        };
        return Some((flat_width(lim, operand, through, through, None)?.0, true));
    }
    if let Some(open) = argument_break(lim, operand, false) {
        return Some((flat_width(lim, operand, open, open, None)?.0, true));
    }
    Some((operand_width(lim, operand)?, false))
}

/// A nested call can break after the opening parenthesis if that entire prefix fits.
fn nested_call_wraps(lim: crate::Limits, prefix: usize, width: usize) -> bool {
    prefix <= lim.call && width > lim.call
}

/// A try uses one column after a nested call. The tuple comma belongs to the enclosing list.
pub(super) fn element_call(value: SyntaxNode<'_>) -> Option<u8> {
    if !nested_argument(value) {
        return None;
    }
    let (_, tries) = before_tries(chain_operand(value))?;
    Some(line_width(tries))
}

/// A single element needs room for a comma on its own row. A nested call also has a 60-column limit.
/// A tuple comma can force an enclosing array or call to split. Optional array commas never do.
fn aggregate_fits(
    lim: crate::Limits,
    mut value: SyntaxNode<'_>,
    mut indent: usize,
    comma_overflow: bool,
) -> Option<bool> {
    let mut array = false;
    let mut tuple = false;
    while value.kind() == NodeKind::Aggregate && matches!(value.text().first(), Some(b'(' | b'[')) {
        let mut element = None;
        let mut comma = false;
        for child in value.children() {
            match child {
                Element::Token(Kind::Punct(b';'), _) => return None,
                Element::Token(Kind::Punct(b','), _) => comma = true,
                Element::Node(_) if element.is_some() => {
                    return if comma_overflow {
                        None
                    } else {
                        operand_width(lim, value).map(|w| w <= lim.call + 2)
                    };
                }
                Element::Node(node) => element = Some(node),
                _ => {}
            }
        }
        if value.text().starts_with(b"[") {
            array = true;
        } else {
            if !comma || comma_overflow && tuple {
                return None;
            }
            // With no enclosing array the caller must give the tuple a separate row.
            if comma_overflow && !array {
                indent += 4;
            }
            tuple = true;
        }
        value = element?;
        indent += 4;
        if comma_overflow && !(tuple && array) {
            continue;
        }
        if matches!(value.kind(), NodeKind::Path | NodeKind::Literal) {
            return operand_width(lim, value).map(|w| indent + w < lim.max);
        }
        if nested_argument(value) {
            return operand_width(lim, value).map(|w| w <= lim.call);
        }
    }
    None
}

/// A single array can enclose another array. The first list with several elements sets the break.
fn multiline_array(lim: crate::Limits, mut node: SyntaxNode<'_>) -> bool {
    if !node.text().starts_with(b"[") {
        return false;
    }
    while node.kind() == NodeKind::Postfix {
        let Some(Element::Node(receiver)) = node.children().next() else {
            return false;
        };
        node = receiver;
    }
    while node.kind() == NodeKind::Aggregate && node.text().starts_with(b"[") {
        let mut first = None;
        for child in node.children() {
            match child {
                Element::Token(Kind::Punct(b';'), _) => return false,
                Element::Node(_) if first.is_some() => {
                    return operand_width(lim, node).is_some_and(|width| width > lim.call + 2);
                }
                Element::Node(element) => first = Some(element),
                _ => {}
            }
        }
        let Some(inner) = first else {
            return false;
        };
        node = inner;
    }
    false
}

/// The earlier entries of a list and the first row of its final block through the opening brace. A final block can
/// overflow only when this row fits the call width (`last_item_shape`).
pub(super) fn final_block_row(lim: crate::Limits, list: SyntaxNode<'_>) -> Option<usize> {
    let last = list.child_nodes().last()?;
    let value = argument_value(last);
    if !block_like(value) {
        return None;
    }
    let block = value.child_nodes().last()?;
    // The width from the opening delimiter counts it once. The block adds ` {`.
    let (width, _) = measure(lim, list, last.range().start, block.range().start, None, true, true)?;
    Some(width + 1)
}

/// A tuple needs its own lines when its entries exceed the call width or a line comment separates them.
pub(super) fn multiline_tuple(lim: crate::Limits, mut node: SyntaxNode<'_>) -> bool {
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
    let mut macro_rows = false;
    for child in node.children() {
        match child {
            Element::Token(Kind::LineComment(_), _) => return true,
            Element::Node(n) if n.kind() == NodeKind::Attribute || n.text().starts_with(b"#") => return true,
            Element::Node(n) if is_if(n) && crate::layout::short_if_width(lim, n).is_none() => return true,
            Element::Node(n) => {
                entries += 1;
                // A macro call that keeps the rows of its source, or holds a literal of several rows.
                macro_rows |= crate::macro_args::call_group(n).is_some_and(|group| {
                    group.text().contains(&b'\n')
                        && (crate::macro_args::Shape::measure(lim, group).is_none()
                            || group
                                .tokens()
                                .any(|(kind, r)| matches!(kind, Kind::Literal(_)) && n.source()[r].contains(&b'\n')))
                });
            }
            _ => {}
        }
    }
    if entries < 2 || node.text().len() < 20 {
        return false;
    }
    if macro_rows {
        return true;
    }
    if contains_block_closure(lim, node, node.range().start)
        || node.text().contains(&b'{')
            && node
                .children()
                .any(|c| matches!(c, Element::Node(n) if crate::layout::record_open(lim, n).is_some()))
    {
        return true;
    }
    if final_block_row(lim, node).is_some_and(|row| row > lim.call) {
        return true;
    }
    if let Some(width) = guard_width(lim, node) {
        return width > lim.call + 2;
    }
    // A closure can extend its last argument onto another line. Its body does not set the tuple width.
    if node.children().any(|c| matches!(c, Element::Node(n) if !matches!(argument_value(n).kind(), NodeKind::Path | NodeKind::Literal | NodeKind::Postfix))) {
        return false;
    }
    let mut width = 0;
    for (kind, range) in node.tokens() {
        if matches!(kind, Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Literal(_)) {
            width += range.len();
            if width > lim.call {
                return true;
            }
        }
    }
    false
}

/// A caller sees only the first line. The closure also needs room for its delimiters.
#[derive(Clone, Copy)]
pub(super) struct ClosureList {
    pub(super) first: Option<u8>,
    pub(super) required: u8,
    pub(super) match_block: Option<u8>,
    pub(super) call_tail: bool,
}

impl ClosureList {
    pub(super) fn tuple_header(self, lim: crate::Limits) -> Option<u8> {
        (self.call_tail && self.first.is_some() && usize::from(self.required) <= lim.call).then_some(self.required)
    }

    /// A required block already sets the first line width. A path can move the brace before it needs a block.
    pub(super) fn match_block_at(self, lim: crate::Limits, column: usize) -> Option<u8> {
        self.match_block
            .filter(|&block| block == self.required || column + usize::from(self.required) > lim.max + 2)
    }
}

fn inline_call_body(lim: crate::Limits, tail: SyntaxNode<'_>) -> bool {
    tail.text().ends_with(b")")
        && match tail.kind() {
            NodeKind::Postfix => {
                matches!(tail.children().next(), Some(Element::Node(callee)) if free_callee(callee))
                    && !multiline_call(lim, tail)
                    // A sole method argument past the chain width takes more rows.
                    && !sole_argument(tail).map(chain_operand).is_some_and(|arg| {
                        method_call(arg) && Shape::read(lim, arg).is_some_and(|chain| chain.wraps(lim, 0))
                    })
            }
            NodeKind::Expression => crate::macro_args::Shape::call(lim, tail).is_some_and(|(_, s)| !s.wraps_arguments),
            _ => false,
        }
}

/// A closure can move a simple method body below its parameters before the method breaks its own list.
pub(super) fn method_tail_width(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    sole_argument(body)?;
    simple_method_width(lim, body)
}

fn short_chain(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    if body.kind() != NodeKind::Postfix || !method_call(body) {
        return None;
    }
    operand_width(lim, body).filter(|&w| w <= lim.call && inline_chain(lim, body, w, lim.call, false))
}

pub(super) fn simple_method_width(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    if body.kind() != NodeKind::Postfix || !method_call(body) {
        return None;
    }
    let mut children = body.children();
    let Element::Node(callee) = children.next()? else {
        return None;
    };
    // A flat function call can receive another method. Measure a callback without its optional braces.
    if matches!(callee.children().next(), Some(Element::Node(receiver)) if inline_call_body(lim, receiver))
        && sole_argument(body).is_some_and(|arg| arg.kind() == NodeKind::Path || is_closure(arg) || method_call(arg))
        && !multiline_call(lim, body)
    {
        return guard_width(lim, body);
    }
    if !matches!(callee.children().next(), Some(Element::Node(receiver)) if receiver.kind() == NodeKind::Path)
        || !children.any(|child| matches!(child, Element::Node(_)))
        || multiline_call(lim, body)
    {
        return None;
    }
    operand_width(lim, body)
}

/// Moving the final method can leave the entire callback on one line.
fn flat_callback_method(
    lim: crate::Limits,
    call: SyntaxNode<'_>,
    arg: SyntaxNode<'_>,
    head: ClosureHead,
    indent: usize,
) -> bool {
    if head.block || head.match_width != 0 {
        return false;
    }
    let Some(Element::Node(callee)) = call.children().next() else {
        return false;
    };
    let Some(name) = method_suffix(callee) else {
        return false;
    };
    let tail = closure_tail(arg).and_then(|body| {
        if body.kind() == NodeKind::Block {
            block_tail(body)
        } else {
            Some(body)
        }
    });
    tail.and_then(|a0| guard_width(lim, a0))
        .is_some_and(|body| indent + name.len() + b".()".len() + usize::from(head.width) + body <= lim.max)
}

fn empty_group(inner: SyntaxNode<'_>) -> bool {
    let text = inner.text();
    match inner.kind() {
        NodeKind::Aggregate | NodeKind::Block => match text.split_first() {
            Some((b'(', rest)) => rest.trim_ascii() == b")",
            Some((b'[', rest)) => rest.trim_ascii() == b"]",
            Some((b'{', rest)) => rest.trim_ascii() == b"}",
            _ => false,
        },
        NodeKind::Postfix => {
            function_open(inner).is_some_and(|open| text[open - inner.range().start..].trim_ascii() == b")")
        }
        _ => false,
    }
}

/// A closure can return a call around a chain. The chain and its final method each reserve the tries.
pub(super) fn wrapped_call_width(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    function_open(body)?;
    let arg = sole_argument(body).filter(|n| n.kind() == NodeKind::Postfix)?;
    let (inner, tries) = before_tries(arg)?;
    // A nested call that already requires a break cannot share the closure line.
    if function_open(inner).is_some() && argument_break(lim, arg, true).is_some() {
        return Some(lim.max + 1);
    }
    let width = operand_width(lim, body)?;
    if let Some(shape) = Shape::measure(lim, inner, false)
        && shape.links > 1
    {
        let reserve = tries * (1 + usize::from(method_call(inner)));
        if shape.width + reserve > lim.call {
            return Some(lim.max + 1);
        }
        return Some(width + reserve);
    }
    Some(width)
}

/// The final argument uses the same width before and after the formatter adds closure braces.
pub(super) fn closure_call_width(lim: crate::Limits, body: SyntaxNode<'_>) -> Option<usize> {
    match body.kind() {
        NodeKind::Postfix => {}
        NodeKind::Aggregate if body.text().starts_with(b"(") => {}
        NodeKind::Expression if crate::macro_args::Shape::call(lim, body).is_some_and(|(_, s)| !s.wraps_arguments) => {}
        _ => return None,
    }
    operand_width(lim, body)
        .or_else(|| {
            let arg = sole_argument(body)?;
            if arg.kind() != NodeKind::Block || !empty_group(arg) {
                return None;
            }
            let open = call_open(body)?;
            Some(flat_width(lim, body, open, open, None)?.0 + b"{})".len())
        })
        .filter(|&width| width <= lim.call)
}

/// A lone identifier needs no separator. A singleton tuple already includes its comma.
pub(super) fn closure_reserve(arg: SyntaxNode<'_>) -> usize {
    let mut params = arg.child_nodes().filter(|&n| n.kind() == NodeKind::Parameter);
    let Some(first) = params.next() else { return 2 };
    if params.next().is_some() {
        return 1;
    }
    if matches!(first.single_token(), Some(Kind::Ident | Kind::RawIdent)) {
        return 0;
    }
    if let Some(Element::Node(tuple)) = first.children().last()
        && tuple.text().starts_with(b"(")
        && tuple
            .text()
            .strip_suffix(b")")
            .is_some_and(|s| s.trim_ascii_end().ends_with(b","))
        && tuple.child_nodes().take(2).count() == 1
    {
        return 0;
    }
    1
}

/// Include the return type and the space before the closure body.
fn closure_prefix_width(lim: crate::Limits, arg: SyntaxNode<'_>, block: SyntaxNode<'_>) -> Option<(usize, bool)> {
    if let Some(result) = arg.child_nodes().find(|&n| n.kind() == NodeKind::Type) {
        let end = arg
            .children()
            .filter_map(|child| match child {
                Element::Token(Kind::Punct(b'|'), r) => Some(r.end),
                _ => None,
            })
            .nth(1)?;
        let (head, _) = flat_width(lim, arg, arg.range().start, end, None)?;
        let width = crate::type_width::flat(lim, result, result.range().start)?;
        Some((head + 4 + usize::from(width), true))
    } else {
        flat_width(lim, arg, arg.range().start, block.range().start, None).map(|(head, _)| (head, false))
    }
}

fn borrow_width(lim: crate::Limits, argument: SyntaxNode<'_>, operand: SyntaxNode<'_>) -> Option<usize> {
    let end = operand.range().start;
    let prefix = &argument.text()[..end - argument.range().start];
    Some(flat_width(lim, argument, end, end, None)?.0 + usize::from(prefix.trim_ascii_end().ends_with(b"mut")))
}

/// A borrowed callback can split its parameters and keep the preceding arguments on the first line.
pub(super) fn split_borrowed_parameters(lim: crate::Limits, call: SyntaxNode<'_>, column: usize) -> Option<bool> {
    let argument = call.child_nodes().last()?;
    let closure = chain_operand(argument);
    if !argument.text().starts_with(b"&") || !is_closure(closure) {
        return None;
    }
    let open = call_open(call)?;
    // The flat measurement defers the comma and space until the next token.
    let (prefix, callee) = flat_width(lim, call, open, argument.range().start, None)?;
    let before = prefix.checked_sub(callee)? + b", ".len();
    let align = before + borrow_width(lim, argument, closure)? + 1;
    let mut params = closure.child_nodes().filter(|&n| n.kind() == NodeKind::Parameter);
    let first = crate::type_width::field(lim, params.next()?)?;
    let mut rest = 0;
    for parameter in params {
        rest = rest.max(usize::from(crate::type_width::field(lim, parameter)?) + 1);
    }
    Some(rest != 0 && align + usize::from(first) < lim.call && column + align + rest + before <= lim.call)
}

/// Measure the arguments through the opening brace of a final closure.
pub(super) fn closure_arguments(lim: crate::Limits, call: SyntaxNode<'_>, start: usize) -> Option<ClosureList> {
    let mut width = 0;
    let mut closures = 0;
    let mut args = call.child_nodes().filter(|&n| n.range().start >= start).peekable();
    // Rustfmt counts only unborrowed closures when it refuses to overflow one of several (`args_have_many_closure`).
    let many = call
        .child_nodes()
        .filter(|&n| n.range().start >= start && is_closure(n))
        .nth(1)
        .is_some();
    while let Some(arg) = args.next() {
        let inner = chain_operand(arg);
        let closure = is_closure(inner);
        let borrowed = closure && inner.range() != arg.range();
        let arg = if borrowed {
            width += borrow_width(lim, arg, inner)?;
            inner
        } else {
            arg
        };
        // Only one final closure can extend the line. Measure earlier closures in full.
        let extend = closure && (borrowed || !many) && args.peek().is_none();
        closures += usize::from(closure);
        // An async block keeps its own braces. Its opening line must fit after the closure parameters.
        if extend
            && width != 0
            && let Some(body) = closure_tail(arg)
            && body.text().starts_with(b"async")
            && BlockPrefix::read(body).is_some()
        {
            let (head, _) = closure_prefix_width(lim, arg, body)?;
            // A short async callback can stay flat after the method moves below its receiver.
            if let Some(size) = block_value_width(lim, body).filter(|size| width + head + size <= lim.call) {
                return Some(ClosureList {
                    first: None,
                    required: line_width(width + head + size),
                    match_block: None,
                    call_tail: true,
                });
            }
            let block = closure_tail(body)?;
            let prefix = flat_width(lim, body, body.range().start, block.range().start, None)?.0;
            let first = line_width(width + head + prefix + 2);
            return Some(ClosureList {
                first: Some(first),
                required: first,
                match_block: None,
                call_tail: false,
            });
        }
        if extend
            && width != 0
            && let Some(body) = closure_tail(arg)
            && body.kind() == NodeKind::Block
            && arg.text().windows(2).any(|s| s == b"->")
            && let Some((_, true)) = closure_prefix_width(lim, arg, body)
            && let Some(full) = block_value_width(lim, arg)
            && width + full <= lim.call
        {
            return Some(ClosureList {
                first: None,
                required: line_width(width + full),
                match_block: None,
                call_tail: true,
            });
        }
        if extend
            && let Some(body) = closure_tail(arg)
            && multiline_loop(body) == Some(b"loop")
        {
            let (head, _) = closure_prefix_width(lim, arg, body)?;
            let first = line_width(width + head + if borrowed { b"loop {".len() } else { 1 });
            return Some(ClosureList {
                first: Some(first),
                required: first,
                match_block: None,
                call_tail: false,
            });
        }
        // A match can move inside a block if its function name or method receiver fits the list.
        // Measure the same first line before and after removing optional braces.
        if extend
            && width != 0
            && let Some(head) = closure_head(lim, arg).filter(|h| h.match_width != 0)
        {
            let full = width + usize::from(head.match_width);
            let match_block = full > lim.call
                && match_base_width(lim, closure_tail(arg)?)
                    .is_some_and(|base| width + usize::from(head.width) + b"match  {".len() + base <= lim.call);
            let block = line_width(width + usize::from(head.width) + 1);
            let first = if match_block { block } else { line_width(full) };
            return Some(ClosureList {
                first: Some(first),
                required: first,
                match_block: if match_block {
                    Some(block)
                } else {
                    (head.subject == Some(NodeKind::Path)).then_some(block.saturating_add(head.reserve))
                },
                call_tail: false,
            });
        }
        // A block on the left of an operator cannot take a second pair of braces.
        if closure
            && !extend
            && let Some(body) = closure_tail(arg).filter(|&n| crate::binary::starts_with_block(n))
        {
            width += closure_prefix_width(lim, arg, body)?.0 + operand_width(lim, body)? + 2;
            continue;
        }
        // Only the last callback can extend beyond the argument list's first line.
        if closure
            && !extend
            && let Some(body) =
                closure_tail(arg).filter(|&b| b.kind() == NodeKind::Expression && BlockPrefix::read(b).is_some())
        {
            if let Some(size) = block_value_width(lim, body) {
                width += closure_prefix_width(lim, arg, body)?.0 + size + 2;
                continue;
            }
            return Some(ClosureList {
                first: None,
                required: lim.over,
                match_block: None,
                call_tail: false,
            });
        }
        // With another callback in the list, a match must fit in full. Only an empty match can do so.
        if closure
            && !extend
            && let Some(body) = closure_tail(arg)
            && (is_match(body) || multiline_loop(body).is_some())
        {
            if is_match(body) && body.child_nodes().nth(1).is_none() {
                width += closure_prefix_width(lim, arg, body)?.0 + match_width(lim, body)? + b"}, ".len();
                continue;
            }
            return Some(ClosureList {
                first: None,
                required: lim.over,
                match_block: None,
                call_tail: false,
            });
        }
        if closure
            && let Some(Element::Node(block)) = arg.children().last()
            && (block.kind() == NodeKind::Block
                || extend
                    && (matches!(block.kind(), NodeKind::Postfix | NodeKind::Aggregate)
                        || flat_closure_body(lim, block).is_some()))
        {
            let (head, typed) = closure_prefix_width(lim, arg, block)?;
            if block.kind() == NodeKind::Block
                && block
                    .text()
                    .strip_prefix(b"{")
                    .is_some_and(|s| s.trim_ascii_start() == b"}")
            {
                width += head + b"{}, ".len();
                continue;
            }
            if extend {
                let tail = if block.kind() == NodeKind::Block {
                    block_tail(block)
                        .filter(|&value| !commented(block) && !(is_if(value) && multiline_closure_body(lim, value)))
                } else {
                    Some(block)
                };
                // A free call can keep an empty inner list one column past its budget.
                // Split the outer list when this leaves no room for the closing parenthesis.
                if !typed
                    && width != 0
                    && let Some(body) = tail
                    && let Some(full) = closure_call_width(lim, body).map(|w| width + head + w)
                    && full == lim.call + 1
                    && function_open(before_tries(body)?.0).is_some()
                    && sole_argument(body).map(chain_operand).is_some_and(empty_group)
                {
                    return Some(ClosureList {
                        first: None,
                        required: line_width(full),
                        match_block: None,
                        call_tail: false,
                    });
                }
                // The fields can break inside the final argument. Only the opening brace must fit.
                if width != 0
                    && let Some((opening, full)) = tail.and_then(|a0| record_argument(lim, a0))
                    && width + head + usize::from(full) > lim.call
                {
                    let record = width + head + usize::from(opening);
                    let (first, reserve) = if record <= lim.call {
                        (record, 0)
                    } else {
                        (width + head + 1, closure_reserve(arg))
                    };
                    return Some(ClosureList {
                        first: Some(line_width(first)),
                        required: line_width(first + reserve),
                        match_block: None,
                        call_tail: false,
                    });
                }
                // A method can split before an earlier field to keep the callback flat.
                // A method on a simple receiver can do this with one earlier argument.
                let method_tail = tail.filter(|_| width != 0).and_then(|a0| simple_method_width(lim, a0));
                let split_method = method_tail.is_some()
                    && method_call(call)
                    && (call.child_nodes().nth(3).is_none()
                        || call.method_receiver().is_some_and(|r| method_suffix(r).is_some()));
                let flat = tail
                    .and_then(|a0| flat_closure_body(lim, a0))
                    .or_else(|| method_tail.filter(|_| split_method && tail.and_then(sole_argument).is_some()))
                    .or_else(|| {
                        let method = tail.filter(|&n| width != 0 && method_call(n) && n.text().ends_with(b"()"))?;
                        closure_call_width(lim, method)
                    })
                    .or_else(|| {
                        // A braced calculation can be the same single expression as an unbraced callback.
                        let expr = tail.filter(|n| width != 0 && n.kind() == NodeKind::Binary)?;
                        operand_width(lim, expr).filter(|w| width + head + w <= lim.call)
                    });
                let fixed = tail.is_none_or(|n| {
                    // A nested call with one callback must also account for a long method chain in its body.
                    let size = if n.kind() == NodeKind::Aggregate && n.text().starts_with(b"(") {
                        operand_width(lim, n)
                    } else if n.kind() == NodeKind::Postfix
                        && (width == 0 && method_call(n) || width != 0 && sole_argument(n).is_none())
                    {
                        guard_width(lim, n)
                    } else if width != 0
                        && n.kind() == NodeKind::Binary
                        && (is_predicate(n) || crate::binary::operator(n).is_some_and(crate::binary::assignment))
                    {
                        operand_width(lim, n)
                    } else {
                        flat.or_else(|| closure_call_width(lim, n))
                    };
                    method_tail.is_some() && !split_method || size.is_some_and(|w| width + head + w > lim.call)
                });
                if !fixed && let Some(w) = flat {
                    return Some(ClosureList {
                        first: None,
                        required: line_width(width + head + w),
                        match_block: None,
                        call_tail: true,
                    });
                }
                if !fixed && block.kind() != NodeKind::Block {
                    return None;
                }
                return Some(ClosureList {
                    // After earlier arguments, an unmeasured block still needs room for its opening brace.
                    first: (fixed || width != 0).then_some(line_width(width + head + 1)),
                    required: line_width(width + head + 1 + closure_reserve(arg)),
                    match_block: None,
                    call_tail: fixed && tail.is_some_and(|n| n.kind() != NodeKind::Aggregate),
                });
            }
            let Some(size) = block_tail(block).and_then(|a0| operand_width(lim, a0)) else {
                return Some(ClosureList {
                    first: None,
                    required: lim.over,
                    match_block: None,
                    call_tail: false,
                });
            };
            width += head + size + 2;
            continue;
        }
        let size = operand_width(lim, arg)?;
        width += size + 2;
    }
    let required = line_width(width.saturating_sub(2));
    Some(ClosureList {
        // A method can break at its argument list when three or more entries need separate lines.
        first: (closures > 1 && call.child_nodes().nth(3).is_some() && method_call(call)).then_some(required),
        required,
        match_block: None,
        call_tail: false,
    })
}

fn call_open(call: SyntaxNode<'_>) -> Option<usize> {
    call.children().find_map(|c| match c {
        Element::Token(Kind::Punct(b'('), r) => Some(r.end),
        _ => None,
    })
}

/// Count the entire callback when the result type requires braces around a short body.
fn first_argument_row(lim: crate::Limits, arg: SyntaxNode<'_>) -> Option<usize> {
    // An array with one nested call can break after the first name. The chain still includes that name.
    if arg.kind() == NodeKind::Aggregate && arg.text().starts_with(b"[") {
        let mut items = arg.child_nodes();
        let item = items.next()?;
        if items.next().is_some() {
            return None;
        }
        let outer = function_open(item)?;
        let inner = function_open(sole_argument(item)?)?;
        let (both, first) = flat_width(lim, arg, outer, inner, None)?;
        return (both > lim.call).then_some(first);
    }
    if !is_closure(arg) {
        // A call on a conditional shares its first line with the condition.
        let header = if arg.kind() == NodeKind::Postfix {
            let callee = arg.child_nodes().next()?;
            if let Some(group) = grouped_operand(callee) {
                control_argument_width(lim, group)? + 1
            } else {
                control_argument_width(lim, callee)?
            }
        } else {
            control_argument_width(lim, arg)?
        };
        return Some(if header > lim.call { 0 } else { header });
    }
    let body = closure_tail(arg)?;
    let (head, typed) = closure_prefix_width(lim, arg, body)?;
    if multiline_loop(body) == Some(b"loop") {
        return Some(head + 1);
    }
    if typed {
        let flat = block_value_width(lim, arg);
        if let Some(full) = flat.filter(|&w| w <= lim.max) {
            return Some(full + 1);
        }
        return Some(if head >= lim.call { 0 } else { head + 1 });
    }
    if body.kind() != NodeKind::Expression || BlockPrefix::read(body).is_none() {
        return None;
    }
    if block_value_width(lim, body).is_some_and(|width| width <= lim.call) {
        return None;
    }
    let block = closure_tail(body)?;
    let (prefix, _) = flat_width(lim, body, body.range().start, block.range().start, None)?;
    let first = head + prefix + 2;
    Some(if first > lim.call { 0 } else { first })
}

/// A method can share the chain if moving it below the receiver cannot save a line.
fn overflow_header(
    lim: crate::Limits,
    call: SyntaxNode<'_>,
    argument: Option<SyntaxNode<'_>>,
    list: Option<&ClosureList>,
) -> Option<usize> {
    if let Some(list) = list.filter(|_| !tall_arguments(lim, call))
        && call
            .child_nodes()
            .last()
            .is_some_and(|arg| is_closure(arg) && closure_tail(arg).is_some_and(|a0| tall_callback(lim, a0)))
    {
        return Some(usize::from(list.required));
    }
    let arg = argument?;
    if is_closure(arg) {
        let head = closure_head(lim, arg)?;
        let body = closure_tail(arg)?;
        if head.block || head.typed_body.is_some() {
            return None;
        }
        if usize::from(head.width) + usize::from(head.reserve) + 1 > lim.call {
            return Some(lim.max + 1);
        }
        if !tall_callback(lim, body)
            && !block_tail(body)
                .is_some_and(|expr| is_predicate(expr) && guard_width(lim, expr).is_none_or(|w| w > lim.call))
        {
            return None;
        }
        return Some(usize::from(head.width) + 1 + usize::from(head.reserve));
    }
    if !method_call(arg) {
        return None;
    }
    // A function with three separate arguments already puts the receiver on its own lines.
    if let Some(Element::Node(callee)) = arg.children().next()
        && let Some(Element::Node(receiver)) = callee.children().next()
        && let Some(open) = function_open(receiver)
        && tall_arguments(lim, receiver)
        && (multiline_call(lim, receiver) || contains_block_closure(lim, receiver, open))
    {
        return Some(lim.max + 1);
    }
    let tall = if let Some(inner) = sole_argument(arg) {
        crate::layout::record_open(lim, inner).is_some()
            || multiline_array(lim, inner)
            || is_closure(inner) && closure_tail(inner).is_some_and(|a0| tall_callback(lim, a0))
            || method_closure(lim, arg).is_some()
    } else {
        tall_arguments(lim, arg) && (multiline_call(lim, arg) || arg.text().contains(&b'|'))
    };
    if !tall {
        return None;
    }
    let (prefix, _) = flat_width(lim, arg, arg.range().start, call_open(arg)?, None)?;
    Some(if prefix > lim.call { lim.max + 1 } else { prefix })
}

fn tall_callback(lim: crate::Limits, body: SyntaxNode<'_>) -> bool {
    body.kind() == NodeKind::Block
        && (body.child_nodes().nth(1).is_some()
            || block_tail(body).is_some_and(|expr| {
                expr.kind() == NodeKind::Postfix
                    && (multiline_call(lim, expr)
                        || method_call(expr)
                            && expr.range().len() > 30
                            && operand_width(lim, expr)
                                .is_none_or(|w| w > lim.call && !inline_chain(lim, expr, w, lim.max, false)))
            }))
}

/// A nested function inherits the argument limit. A method tries the full line first.
fn move_closure_call(
    lim: crate::Limits,
    arg: SyntaxNode<'_>,
    room: usize,
    indent: usize,
    column: usize,
) -> Option<bool> {
    let open = call_open(arg)?;
    if sole_argument(arg).is_some() {
        return None;
    }
    let args = closure_arguments(lim, arg, open)?;
    let first = args.first?;
    let prefix = flat_width(lim, arg, arg.range().start, open, None)?.0;
    let block = args.match_block_at(lim, column + prefix);
    let required = block.unwrap_or(args.required);
    // A single expression can keep its braces when the method moves below its receiver.
    let separate = args.call_tail
        && arg.children().skip(1).filter(|c| matches!(c, Element::Node(_))).count() == 2
        && matches!(arg.children().next(), Some(Element::Node(callee))
        if method_suffix(callee).is_some_and(|name| indent + name.len() + 4 + usize::from(args.required) < lim.max));
    Some(
        prefix > lim.call
            || method_call(arg)
                && usize::from(required) <= lim.call
                && (prefix + usize::from(required) < room || separate)
                && prefix + usize::from(block.unwrap_or(first)) > lim.call,
    )
}

/// A call with several arguments wraps when its argument text exceeds the default call width.
pub(super) fn multiline_call(lim: crate::Limits, node: SyntaxNode<'_>) -> bool {
    let mut start = None;
    let mut arguments = 0;
    for child in node.children() {
        match child {
            Element::Token(Kind::Punct(b'('), r) => start = Some(r.end),
            Element::Node(_) if start.is_some() => arguments += 1,
            _ => {}
        }
    }
    arguments > 1
        && start.is_some_and(|at| {
            arguments_width(lim, node, at).is_some_and(|width| width > lim.call)
                || holds_multi_row_item(lim, node, at)
                || node.children().any(|c| {
                    matches!(c, Element::Node(arg) if arg.range().start >= at
                && (multiline_tuple(lim, arg) || crate::layout::block_argument(lim, arg)))
                })
        })
}

/// Check nested closures only after the enclosing list has at least two arguments.
pub(super) fn contains_block_closure(lim: crate::Limits, list: SyntaxNode<'_>, start: usize) -> bool {
    list.text()[start - list.range().start..].contains(&b'|')
        && list.children().any(|c| {
            let Element::Node(arg) = c else { return false };
            if arg.range().start < start {
                return false;
            }
            let mut call = argument_value(arg);
            if !matches!(call.kind(), NodeKind::Postfix | NodeKind::Aggregate) {
                return false;
            }
            // A long callback can acquire braces on the first pass. Measure its array without optional braces.
            let array = list.text().starts_with(b"[") || call.text().starts_with(b"[");
            if call.descendants().any(|n| {
                is_closure(n)
                    && (array && guard_width(lim, n).is_some_and(|width| width > lim.call)
                        || closure_tail(n).is_some_and(|body| {
                            body.kind() == NodeKind::Block
                                && body.text()[1..].trim_ascii_start() != b"}"
                                && block_tail(body).is_none()
                        }))
            }) {
                return true;
            }
            // Each wrapper contributes one argument. A sibling argument ends the descent.
            while let Some(inner) = sole_argument(call)
                .map(argument_value)
                .filter(|n| n.kind() == NodeKind::Postfix)
            {
                call = inner;
            }
            call_open(call)
                .and_then(|open| closure_arguments(lim, call, open))
                .is_some_and(|args| args.first.is_some())
        })
}

pub(super) fn arguments_width(lim: crate::Limits, node: SyntaxNode<'_>, start: usize) -> Option<usize> {
    flat_width(lim, node, start, node.range().end, None).map(|(width, prefix)| width.saturating_sub(prefix + 1))
}

/// A function call as the sole argument of a call must fit the call width (`last_item_shape` for a nested call). A
/// qualified path keeps its row.
fn wide_arguments(lim: crate::Limits, call: SyntaxNode<'_>) -> bool {
    sole_argument(call).is_some_and(|arg| {
        function_open(arg).is_some()
            && !arg.text().starts_with(b"<")
            && operand_width(lim, arg).is_some_and(|width| width > lim.call)
    })
}

/// Simple arguments alone can require a vertical call even when another argument contains a block.
pub(super) fn long_argument_list(lim: crate::Limits, node: SyntaxNode<'_>) -> bool {
    if node.range().len() <= 20 {
        return false;
    }
    let mut parts = node.children();
    if !parts.any(|c| matches!(c, Element::Token(Kind::Punct(b'('), _))) {
        return false;
    }
    let mut width = 0;
    let mut count = 0;
    let mut multiline = false;
    for child in parts {
        if let Element::Node(arg) = child {
            count += 1;
            // A nested conditional must fit in full when another argument shares the list.
            if arg.kind() == NodeKind::Postfix
                && let Some(branch) = sole_argument(arg).filter(|&inner| is_if(inner))
            {
                let Some(size) = crate::layout::short_if_width(lim, branch) else {
                    multiline = true;
                    continue;
                };
                if let Some((head, _)) = flat_width(lim, arg, branch.range().start, branch.range().start, None) {
                    width += head + usize::from(size) + 1;
                    continue;
                }
            }
            // A preceding chain comment can prevent measurement from the receiver.
            // Count tuple arguments from their own delimiters in that case.
            if matches!(
                arg.kind(),
                NodeKind::Path | NodeKind::Literal | NodeKind::Postfix | NodeKind::Prefix | NodeKind::Binary
            ) || arg.kind() == NodeKind::Aggregate && arg.text().starts_with(b"(")
            {
                // A nested closure can gain a block after the surrounding argument list has split.
                width += if arg.kind() == NodeKind::Postfix && arg.text().contains(&b'|') {
                    guard_width(lim, arg)
                } else {
                    operand_width(lim, arg)
                }
                .unwrap_or(0);
            }
        }
    }
    count > 1 && (multiline || width + 2 * (count - 1) > lim.call)
}

/// A guard counts the tail expression before it decides whether a closure needs its braces.
pub(super) fn guard_width(lim: crate::Limits, condition: SyntaxNode<'_>) -> Option<usize> {
    let span = condition.range();
    measure_flat(lim, condition, span.start, span.end, None, true).map(|(width, _)| width)
}

/// Unicode 15.1 lists these single characters and components in emoji-test.txt. See unicode/LICENSE.txt.
fn emoji_presentation(ch: char) -> bool {
    matches!(ch as u32,
        0x231a..=0x231b
        | 0x23e9..=0x23ec
        | 0x23f0
        | 0x23f3
        | 0x25fd..=0x25fe
        | 0x2614..=0x2615
        | 0x2648..=0x2653
        | 0x267f
        | 0x2693
        | 0x26a1
        | 0x26aa..=0x26ab
        | 0x26bd..=0x26be
        | 0x26c4..=0x26c5
        | 0x26ce
        | 0x26d4
        | 0x26ea
        | 0x26f2..=0x26f3
        | 0x26f5
        | 0x26fa
        | 0x26fd
        | 0x2705
        | 0x270a..=0x270b
        | 0x2728
        | 0x274c
        | 0x274e
        | 0x2753..=0x2755
        | 0x2757
        | 0x2795..=0x2797
        | 0x27b0
        | 0x27bf
        | 0x2b1b..=0x2b1c
        | 0x2b50
        | 0x2b55
        | 0x1f004
        | 0x1f0cf
        | 0x1f18e
        | 0x1f191..=0x1f19a
        | 0x1f201
        | 0x1f21a
        | 0x1f22f
        | 0x1f232..=0x1f236
        | 0x1f238..=0x1f23a
        | 0x1f250..=0x1f251
        | 0x1f300..=0x1f320
        | 0x1f32d..=0x1f335
        | 0x1f337..=0x1f37c
        | 0x1f37e..=0x1f393
        | 0x1f3a0..=0x1f3ca
        | 0x1f3cf..=0x1f3d3
        | 0x1f3e0..=0x1f3f0
        | 0x1f3f4
        | 0x1f3f8..=0x1f3ff
        | 0x1f400..=0x1f43e
        | 0x1f440
        | 0x1f442..=0x1f4fc
        | 0x1f4ff..=0x1f53d
        | 0x1f54b..=0x1f54e
        | 0x1f550..=0x1f567
        | 0x1f57a
        | 0x1f595..=0x1f596
        | 0x1f5a4
        | 0x1f5fb..=0x1f64f
        | 0x1f680..=0x1f6c5
        | 0x1f6cc
        | 0x1f6d0..=0x1f6d2
        | 0x1f6d5..=0x1f6d7
        | 0x1f6dc..=0x1f6df
        | 0x1f6eb..=0x1f6ec
        | 0x1f6f4..=0x1f6fc
        | 0x1f7e0..=0x1f7eb
        | 0x1f7f0
        | 0x1f90c..=0x1f93a
        | 0x1f93c..=0x1f945
        | 0x1f947..=0x1f9ff
        | 0x1fa70..=0x1fa7c
        | 0x1fa80..=0x1fa88
        | 0x1fa90..=0x1fabd
        | 0x1fabf..=0x1fac5
        | 0x1face..=0x1fadb
        | 0x1fae0..=0x1fae8
        | 0x1faf0..=0x1faf8)
}

/// Use the byte count when the row contains an unsupported character.
pub(super) fn row_width(text: &[u8]) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        token_width(text).unwrap_or(text.len())
    }
}

/// Count display cells. A joined emoji, a skin tone sequence and a keycap each occupy two cells.
/// Return no width for characters outside the supported ranges.
pub(super) fn token_width(text: &[u8]) -> Option<usize> {
    if text.contains(&b'\n') {
        return None;
    }
    if text.is_ascii() {
        return Some(text.len());
    }
    let mut chars = core::str::from_utf8(text).ok()?.chars().peekable();
    let mut width = 0;
    let mut joined = false;
    while let Some(ch) = chars.next() {
        let symbol =
            matches!(ch, '#' | '*' | '0'..='9' | '©' | '®' | '\u{2000}'..='\u{3299}' | '\u{1f000}'..='\u{1faff}');
        if symbol && (emoji_presentation(ch) || matches!(chars.peek(), Some('\u{fe0f}' | '\u{1f3fb}'..='\u{1f3ff}'))) {
            if !joined {
                width += 2;
            }
            chars.next_if_eq(&'\u{fe0f}');
            chars.next_if(|c| matches!(c, '\u{1f3fb}'..='\u{1f3ff}' | '\u{20e3}'));
            joined = chars.next_if_eq(&'\u{200d}').is_some();
            continue;
        }
        joined = false;
        width += match ch {
            '\u{300}'..='\u{36f}' | '\u{200b}'..='\u{200d}' | '\u{fe0e}'..='\u{fe0f}' | '\u{e0020}'..='\u{e007f}' => 0,
            ' '..='~'
            | '\u{a0}'..='\u{2ff}'
            | '\u{370}'..='\u{482}'
            | '\u{1e00}'..='\u{1eff}'
            | '\u{2010}'..='\u{2027}'
            | '\u{2030}'..='\u{205e}'
            | '\u{2190}'..='\u{22ff}'
            | '\u{232b}'..='\u{23df}'
            | '\u{2400}'..='\u{2426}'
            | '\u{2500}'..='\u{28ff}'
            | '\u{1f1e6}'..='\u{1f1ff}'
            | '\u{1f3cb}'..='\u{1f3df}' => 1,
            '\u{3000}'..='\u{301f}'
            | '\u{3041}'..='\u{3096}'
            | '\u{30a1}'..='\u{30fa}'
            | '\u{30fc}'
            | '\u{ff01}'..='\u{ff60}' => 2,
            '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}' => 2,
            _ => return None,
        };
    }
    Some(width)
}

pub(super) fn operand_width(lim: crate::Limits, node: SyntaxNode<'_>) -> Option<usize> {
    if node.single_token().is_some_and(is_word) {
        return token_width(node.text());
    }
    let span = node.range();
    flat_width(lim, node, span.start, span.end, None).map(|(width, _)| width)
}

/// A call on a method result has its own line budget.
pub(super) fn returned_function(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let (outer, _) = before_tries(node)?;
    if outer.kind() != NodeKind::Postfix || !outer.text().ends_with(b")") {
        return None;
    }
    let Element::Node(callee) = outer.children().next()? else {
        return None;
    };
    let (inner, _) = before_tries(callee)?;
    (inner.kind() == NodeKind::Postfix && inner.text().ends_with(b")") && method_call(inner)).then_some(callee)
}

/// An index has its own line budget. The chain ends before the first trailing bracket.
pub(super) fn before_indices(mut node: SyntaxNode<'_>) -> SyntaxNode<'_> {
    while node.kind() == NodeKind::Postfix
        && node.text().ends_with(b"]")
        && let Some(Element::Node(receiver)) = node.children().next()
    {
        node = receiver;
    }
    node
}

/// Returns the width of a single-line index, including both brackets.
pub(super) fn index_width(lim: crate::Limits, node: SyntaxNode<'_>) -> Option<usize> {
    if node.kind() != NodeKind::Postfix || !node.text().ends_with(b"]") {
        return None;
    }
    let mut children = node.children();
    children.find(|c| matches!(c, Element::Token(Kind::Punct(b'['), _)))?;
    children.find_map(|c| match c {
        Element::Node(index) => operand_width(lim, index).map(|width| width + 2),
        _ => None,
    })
}

/// A free call in a range still has a 60-column argument limit.
pub(super) fn range_call_wraps(lim: crate::Limits, bound: SyntaxNode<'_>) -> bool {
    bound.kind() == NodeKind::Postfix && function_open(bound).is_some() && argument_break(lim, bound, false).is_some()
}

/// A range can occupy its own argument row. A range inside an index needs both bounds to split.
pub(super) fn range_argument(value: SyntaxNode<'_>) -> bool {
    if value.kind() == NodeKind::Range {
        return true;
    }
    let index = chain_operand(value);
    index.kind() == NodeKind::Postfix && index.text().ends_with(b"]")
        && index.children().any(|child| matches!(child, Element::Node(n) if n.kind() == NodeKind::Range && crate::binary::operator(n).is_some()))
}

pub(super) fn is_word(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Ident
            | Kind::RawIdent
            | Kind::Keyword
            | Kind::Lifetime
            | Kind::RawLifetime
            | Kind::Literal(_)
            | Kind::Punct(b'_')
    )
}

pub(super) fn grouped_operand(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    if node.kind() != NodeKind::Aggregate || !node.text().starts_with(b"(") {
        return None;
    }
    let mut operand = None;
    for child in node.children() {
        match child {
            Element::Token(Kind::Punct(b','), _) => return None,
            Element::Node(inner) => operand = Some(inner),
            _ => {}
        }
    }
    operand
}

fn free_callee(node: SyntaxNode<'_>) -> bool {
    node.kind() == NodeKind::Path || grouped_operand(node).is_some()
}

/// A path receiver and simple arguments can move together without breaking an inner list.
fn inline_chain(lim: crate::Limits, node: SyntaxNode<'_>, width: usize, budget: usize, wide_methods: bool) -> bool {
    let start = node.range().start;
    let mut links = 0;
    let mut indexed = false;
    let mut argument = start..start;
    for part in node.descendants() {
        match part.kind() {
            NodeKind::Postfix if part.range().start == start && !indexed => {
                if width > lim.call && multiline_call(lim, part) {
                    return false;
                }
                for child in part.children() {
                    match child {
                        Element::Node(op) if op.kind() == NodeKind::Operator && op.text() == b"." => links += 1,
                        Element::Token(Kind::Punct(b'['), _) => indexed = true,
                        _ => {}
                    }
                }
            }
            // Each index has its own width. Its receiver can exceed the argument limit.
            NodeKind::Postfix if indexed && part.range().start == start && index_width(lim, part).is_some() => {}
            // The accepted method already includes the receiver. Only its own argument list can force a break.
            NodeKind::Postfix if part.range().start == argument.start && !indexed && !multiline_call(lim, part) => {}
            NodeKind::Postfix | NodeKind::Aggregate
                if operand_width(lim, part).is_some_and(|inner| {
                    inner <= lim.call
                        || wide_methods
                            && inner <= budget
                            && part.kind() == NodeKind::Postfix
                            && (method_call(part)
                                || indexed && part.range().start == start
                                || method_suffix(part).is_some()
                                    && matches!(part.children().next(),
                                    Some(Element::Node(r)) if r.kind() == NodeKind::Path))
                            && Shape::measure(lim, part, false).is_some_and(|shape| !shape.wraps(lim, 0))
                            && argument_break(lim, part, true).is_none()
                }) =>
            {
                if part.range().end > argument.end {
                    argument = part.range();
                }
            }
            NodeKind::Generics
                if (width <= lim.call
                    || part.range().end <= argument.end
                    || wide_methods && links == 1 && !crate::type_width::breaks_tuple(lim, part))
                    && crate::type_width::flat(lim, part, part.range().start).is_some() => {}
            NodeKind::Expression
                if (is_closure(part)
                    // The renderer joins the arguments of a receiver that it can read. Only a copied group keeps its rows.
                    || crate::macro_args::call_group(part).is_some_and(|g| {
                        !g.text().starts_with(b"{")
                            && (!g.text().contains(&b'\n')
                                || part.range().start == start && crate::macro_args::Shape::read(lim, g).is_some())
                    }))
                    && (operand_width(lim, part).is_some_and(|w| w <= lim.call)
                        || wide_methods
                            && part.range().start == start
                            && links == 1
                            && macro_receiver(lim, part).is_some_and(|(_, shape)| !shape.wraps_arguments)) => {}
            NodeKind::Postfix | NodeKind::Aggregate | NodeKind::Expression | NodeKind::Generics => return false,
            _ => {}
        }
    }
    let tries = node
        .text()
        .iter()
        .rev()
        .filter(|b| !b.is_ascii_whitespace())
        .take_while(|&&b| b == b'?')
        .count();
    let full = width + tries * if links == 1 { 2 } else { 1 };
    (links == 1 || links == 0 && indexed || links > 1 && full <= lim.call) && full <= budget
}

fn flat_call(lim: crate::Limits, value: SyntaxNode<'_>) -> bool {
    !multiline_call(lim, value)
        && !sole_argument(value).is_some_and(|arg| {
            let arg = chain_operand(arg);
            multiline_array(lim, arg)
                || arg.kind() == NodeKind::Postfix
                    && (multiline_call(lim, arg)
                        || Shape::read(lim, arg).is_some_and(|s| s.wraps(lim, 0))
                        || !method_call(arg) && argument_break(lim, arg, true).is_some())
        })
}

/// A method used as a receiver shares its first row with the chain's final punctuation.
pub(super) fn method_argument_width(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<usize> {
    let arg = sole_argument(call)?;
    if !method_call(arg)
        && !matches!(chain_operand(arg).kind(), NodeKind::Path | NodeKind::Literal)
        && !matches!(call.children().next(), Some(Element::Node(callee)) if callee.text().ends_with(b">"))
    {
        return None;
    }
    operand_width(lim, arg)
}

/// Check the printed argument when a try and semicolon must share the method line.
pub(super) fn single_argument_overflows(lim: crate::Limits, call: SyntaxNode<'_>, room: usize) -> bool {
    sole_argument(call).is_some_and(|arg| {
        // Only the comma of a singleton tuple can make the whole argument move after its element fits.
        if arg.kind() == NodeKind::Aggregate && sole_argument(arg).is_some() {
            return operand_width(lim, arg) == Some(room + 1);
        }
        (arg.kind() == NodeKind::Path || !short_callee(call) && flat_method_argument(lim, arg))
            && operand_width(lim, arg).is_some_and(|w| w > room)
    })
}

/// A method without arguments on a literal cannot split its own argument list.
fn empty_literal_method(arg: SyntaxNode<'_>) -> bool {
    arg.kind() == NodeKind::Postfix
        && arg.text().ends_with(b")")
        && !arg.children().skip(1).any(|child| matches!(child, Element::Node(_)))
        && matches!(arg.children().next(), Some(Element::Node(callee))
            if method_suffix(callee).is_some()
                && matches!(callee.children().next(), Some(Element::Node(receiver)) if receiver.kind() == NodeKind::Literal))
}

/// A method can take a flat argument on its continuation line. A prefix uses line width outside the chain.
fn flat_method_argument(lim: crate::Limits, arg: SyntaxNode<'_>) -> bool {
    let prefixed = arg.kind() == NodeKind::Prefix;
    let arg = chain_operand(arg);
    if matches!(arg.kind(), NodeKind::Path | NodeKind::Literal)
        || range_argument(arg)
        || prefixed && short_chain(lim, arg).is_some()
    {
        return true;
    }
    if arg.kind() == NodeKind::Postfix
        && method_suffix(arg).is_some()
        && matches!(arg.children().next(), Some(Element::Node(n)) if n.kind() == NodeKind::Path)
    {
        return true;
    }
    is_closure(arg)
        && matches!(arg.children().last(), Some(Element::Node(body))
        if !matches!(body.kind(), NodeKind::Block | NodeKind::Aggregate)
            && !body.descendants().any(|n| n.kind() == NodeKind::Postfix && multiline_call(lim, n)))
}

/// A match on a simple name cannot break inside its subject.
fn fixed_control_header(lim: crate::Limits, value: SyntaxNode<'_>) -> Option<usize> {
    if is_match(value) && value.child_nodes().next()?.kind() == NodeKind::Path {
        control_header_width(lim, value)
    } else {
        None
    }
}

/// The opening brace ends the first line of a control-flow argument.
pub(super) fn control_argument_width(lim: crate::Limits, value: SyntaxNode<'_>) -> Option<usize> {
    if is_if(value) && crate::layout::short_if_width(lim, value).is_some() {
        return None;
    }
    control_header_width(lim, value)
}

fn control_header_width(lim: crate::Limits, value: SyntaxNode<'_>) -> Option<usize> {
    if value.kind() != NodeKind::Expression {
        return None;
    }
    let mut children = value.children();
    let Element::Token(Kind::Keyword, keyword) = children.next()? else {
        return None;
    };
    match &value.text()[..keyword.len()] {
        b"if" | b"match" | b"while" | b"for" => {}
        _ => return None,
    }
    let brace = children.find_map(|child| match child {
        Element::Node(block) if block.kind() == NodeKind::Block => Some(block.range().start),
        Element::Token(Kind::Punct(b'{'), r) => Some(r.start),
        _ => None,
    })?;
    Some(flat_width(lim, value, keyword.start, brace, None)?.0 + b" {".len())
}

/// Keep a binary expression or method call intact when it fits on its own argument line.
pub(super) fn move_argument(
    lim: crate::Limits,
    call: SyntaxNode<'_>,
    room: usize,
    indent: usize,
    nested: Option<usize>,
    column: usize,
    short: bool,
) -> bool {
    if call.range().len() <= room / 3 {
        return false;
    }
    let Some(arg) = sole_argument(call).filter(|arg| arg.range().len() > room / 3) else {
        return false;
    };
    // Once a literal writes its second line, the closing delimiter can no longer move the first.
    if arg.kind() == NodeKind::Literal {
        return arg.range().len() > room
            && arg
                .text()
                .iter()
                .position(|&b| b == b'\n')
                .is_some_and(|end| end > room && arg.text()[..end].is_ascii());
    }
    if grouped_operand(arg).is_some_and(|inner| inner.kind() == NodeKind::Binary) {
        return operand_width(lim, arg).is_some_and(|width| width > room);
    }
    // A receiver after a borrow, `-`, `!` or `*` can move with its method or leave the method on a continuation.
    if !short
        && arg.kind() == NodeKind::Prefix
        && let method = chain_operand(arg)
        && let Some(receiver) = method.method_receiver()
        && let Some(width) = operand_width(lim, arg).filter(|&width| width > room)
    {
        if receiver.kind() == NodeKind::Aggregate
            && receiver.text().starts_with(b"[")
            && operand_width(lim, receiver).is_some_and(|w| w <= lim.call + 2)
            && !multiline_array(lim, receiver)
        {
            return true;
        }
        // The prefix stays on the receiver row. A final method that fits by itself would break the chain
        // before the dot, so the caller must give the argument its own row (`force_one_line_chain`).
        if flat_call(lim, method)
            && ((width <= lim.call || nested.is_some()) && indent + width < lim.max
                || function_open(receiver).is_some() && operand_width(lim, receiver).is_some_and(|n| n >= lim.call)
                || !tall_arguments(lim, method) && link_width(lim, method).is_some_and(|link| link <= room))
        {
            return true;
        }
    }
    // Move the argument before deciding where to break the receiver or its field access.
    if method_suffix(arg).is_some()
        && let Some(Element::Node(receiver)) = arg.children().next()
        && function_open(receiver).is_some()
        && flat_call(lim, receiver)
        && operand_width(lim, arg).is_some_and(|width| width > room)
    {
        return true;
    }
    let prefix_room = nested.unwrap_or(room);
    if let Some((brace, closers)) = record_header(lim, arg)
        && let Some((width, _)) = measure_flat(lim, arg, arg.range().start, brace, None, true)
    {
        // A nested function inherits the caller's budget. A method can use the full line before it wraps.
        return if closers == 0 {
            width + 2 > room.min(prefix_room).min(lim.call)
        } else {
            method_call(arg) && width + 2 > lim.call && width + 2 + closers <= room
        };
    }
    if arg.kind() == NodeKind::Postfix
        && arg.text().contains(&b'|')
        && let Some(split) = move_closure_call(lim, arg, room, indent, column)
    {
        return split;
    }
    if !matches!(arg.kind(), NodeKind::Binary | NodeKind::Postfix) {
        return false;
    }
    if !short && arg.kind() == NodeKind::Binary && crate::binary::operator(arg) == Some(b"as") {
        return Shape::read(lim, argument_value(arg)).is_some_and(|shape| shape.wraps(lim, 0));
    }
    if !short
        && arg.kind() == NodeKind::Binary
        && crate::binary::operator(arg).is_some_and(crate::binary::breakable)
        && !crate::binary::flat_value(lim, arg)
    {
        return true;
    }
    // Breaking the inner arguments cannot shorten the callee on the first line.
    let limit = prefix_room.min(room).min(lim.call);
    if !short && nested.is_some() && free_call_head(lim, arg, limit).is_some_and(|head| head > limit) {
        return true;
    }
    let Some(width) = operand_width(lim, arg).filter(|&w| w > room + usize::from(short)) else {
        return false;
    };
    let fits = indent + width < lim.max;
    if arg.kind() == NodeKind::Binary {
        return (!short || fits) && crate::binary::operator(arg).is_some_and(crate::binary::breakable);
    }
    let Some((inner, tries)) = before_tries(arg) else {
        return false;
    };
    if fits
        && !short
        && tries == 0
        && (inner.text().ends_with(b"]")
            || method_suffix(inner).is_some()
                && matches!(inner.children().next(), Some(Element::Node(n)) if n.kind() == NodeKind::Postfix))
    {
        return inline_chain(lim, inner, width, lim.max.saturating_sub(indent + 1), true);
    }
    // A try can follow a method call, a field access or `.await`.
    if method_call(inner) || tries != 0 && method_suffix(inner).is_some() {
        // A method inside a sequence of single arguments can supply all the required breaks.
        let mut last = inner;
        while let Some(inner) = sole_argument(last).filter(|n| n.kind() == NodeKind::Postfix && method_call(*n)) {
            last = inner;
        }
        if tall_arguments(lim, last) {
            return false;
        }
        // A caller that keeps its argument beside the opening parenthesis cannot split an inner chain.
        if !short
            && last.range() != inner.range()
            && last.range().len() > 30
            && Shape::measure(lim, last, false).is_some_and(|s| s.links > 1 && s.wraps(lim, 0))
        {
            return true;
        }
        if fits && prefix_room >= room {
            return inline_chain(lim, arg, width, lim.max.saturating_sub(indent + 1), true);
        }
        let Some(shape) = Shape::read(lim, arg) else {
            return false;
        };
        if !fits && (shape.receiver > lim.call || shape.links > 1) {
            return shape.split_at(lim, indent, indent + 4, 1);
        }
        // The receiver can stay behind when the method fits the continuation with the parent's closing punctuation.
        let budget = (column + prefix_room.min(room) + shape.receiver).saturating_sub(indent);
        if !short && width > budget && last.range() != inner.range() {
            return sole_argument(arg)
                .and_then(|a0| Shape::read(lim, a0))
                .is_some_and(|s| s.split_at(lim, indent, indent + 4, 1));
        }
        return !short && width <= budget && inline_chain(lim, arg, width, budget, true);
    }
    let mut children = inner.children();
    let Some(Element::Node(callee)) = children.next() else {
        return false;
    };
    if let Some(head) = path_break(lim, callee, limit + 2) {
        return !short && head > limit;
    }
    !short
        && tries == 0
        && free_callee(callee)
        && children.any(|e| matches!(e, Element::Token(Kind::Punct(b'('), _)))
        && operand_width(lim, callee).is_some_and(|head| head + 1 > limit)
        && flat_call(lim, arg)
}

/// Compare the condition or match operand at both columns. The body has its own lines.
fn move_control(
    lim: crate::Limits,
    value: SyntaxNode<'_>,
    column: usize,
    indent: usize,
    style: crate::StyleEdition,
) -> Option<bool> {
    let mut children = value.children();
    let Element::Token(Kind::Keyword, keyword) = children.next()? else {
        return None;
    };
    let prefix = match &value.text()[..keyword.len()] {
        b"if" => 3,
        b"match" => 6,
        _ => return None,
    };
    let Element::Node(header) = children.find(|c| !matches!(c, Element::Token(Kind::Whitespace, _)))? else {
        return Some(false);
    };
    // Moving the whole condition can keep a nested assignment on its original line.
    if prefix == 3
        && value.text().contains(&b'=')
        && value.text().contains(&b'.')
        && value
            .descendants_pruned(|k| {
                matches!(
                    k,
                    NodeKind::Postfix | NodeKind::Item | NodeKind::Binary | NodeKind::TokenTree
                )
            })
            .any(|stmt| {
                stmt.kind() == NodeKind::Statement
                    && stmt.text().ends_with(b";")
                    && assignment_shortens(lim, stmt, value, indent)
            })
    {
        return Some(true);
    }
    if header.range().len() <= lim.max.saturating_sub(column + prefix) / 3 {
        return Some(false);
    }
    // Keep the first word of the condition beside its keyword, even for a multiline body.
    let first = header.tokens().find(|(k, r)| {
        *k != Kind::Whitespace
            && !(*k == Kind::Keyword && r.start == header.range().start && header.text().starts_with(b"let"))
    });
    if first.is_some_and(|(k, r)| {
        let used = prefix + r.end - header.range().start;
        is_word(k) && column + used > lim.max && indent + used <= lim.max
    }) {
        return Some(true);
    }
    let operand = if header.kind() == NodeKind::Condition {
        header.child_nodes().next()?
    } else {
        header
    };
    let (test, width) = if operand.kind() == NodeKind::Let {
        let mut parts = operand.child_nodes();
        let pattern = parts.next()?;
        let test = parts.next()?;
        if crate::layout::multiline_record_pattern(lim, pattern) {
            return Some(false);
        }
        // The pattern and equals sign can fit below the binding even if the value needs another line.
        let binding = b"let  =".len() + usize::from(crate::type_width::flat(lim, pattern, pattern.range().start)?);
        if column + prefix + binding > lim.max && indent + prefix + binding <= lim.max {
            return Some(true);
        }
        (test, operand_width(lim, test).map(|width| binding + 1 + width))
    } else {
        // A method can remove the braces of a single-expression closure below the binding.
        let width = if prefix == 6 && header.kind() == NodeKind::Postfix && header.text().contains(&b'|') {
            Shape::read(lim, header).and_then(|s| s.closure_width())
        } else {
            None
        };
        (operand, width.or_else(|| operand_width(lim, header)))
    };
    let Some(width) = width else { return Some(false) };
    let mut required = prefix + width;
    let mut below = required + 3;
    if prefix == 6 && test.kind() == NodeKind::Postfix {
        let (call, tries) = before_tries(test)?;
        let method = method_call(call);
        if method {
            required += 2 * tries;
        } else if method_suffix(call) == Some(b"await") {
            if let Some(Element::Node(receiver)) = call.children().next() {
                if multiline_call(lim, receiver) {
                    return Some(false);
                }
                // An awaited function can keep all its arguments even when the await needs another line.
                if function_open(receiver).is_some()
                    && let Some(head) = operand_width(lim, receiver)
                    && head > lim.call
                    && column + prefix + head > lim.max
                    && indent + prefix + head < lim.max
                    && indent + required > lim.max
                {
                    return Some(true);
                }
            }
            required += tries;
        } else if indent + required + 2 > lim.max && function_open(call).is_some() {
            // Moving a free call can remove the break after `(` even when the brace needs its own line.
            // A break before a method already leaves the arguments together.
            below -= 2;
        }
        if let Some(open) = call_open(call)
            && let Some(Element::Node(callee)) = call.children().next()
            && let Some(Element::Node(args)) = callee.children().last()
            && args.kind() == NodeKind::Generics
            && let Some((head, _)) = flat_width(lim, call, open, open, None)
            && column + prefix + head > lim.max
        {
            // A method keeps its type arguments together. A path can split them into separate rows.
            if method {
                return Some(true);
            }
            if indent + required > lim.max
                && indent + prefix + head < lim.max
                && sole_argument(call).is_some()
                && args.child_nodes().nth(1).is_some()
            {
                return Some(true);
            }
        }
    }
    if column + required <= lim.max || indent + below > lim.max {
        return Some(false);
    }
    // The header width already includes the borrow. Check the borrowed value for internal breaks.
    let borrowed = operand.kind() == NodeKind::Let && test.kind() == NodeKind::Prefix && test.text().starts_with(b"&");
    let test = if borrowed { chain_operand(test) } else { test };
    // A shorter header saves one line unless the extra indent splits an arm.
    if prefix == 6 && width <= lim.call && !matches!(test.kind(), NodeKind::Binary) {
        return Some(!crate::layout::arm_breaks_below(lim, value, indent));
    }
    let flat = match test.kind() {
        NodeKind::Postfix => {
            flat_call(lim, before_tries(test)?.0)
                && !Shape::read(lim, test).is_some_and(|s| s.wraps(lim, indent + prefix))
        }
        NodeKind::Binary => crate::binary::flat_value(lim, test),
        NodeKind::Aggregate => aggregate_fits(lim, test, indent + prefix, false) == Some(true),
        NodeKind::Literal | NodeKind::Path => true,
        NodeKind::Expression => {
            crate::macro_args::Shape::call(lim, test).is_some_and(|(_, shape)| !shape.wraps_arguments)
        }
        _ => false,
    };
    // A comparison that splits the left chain, operator and brace saves at least four lines.
    // A new block around a callback costs two of those lines.
    let split_chain = test.kind() == NodeKind::Binary
        && test
            .child_nodes()
            .next()
            .and_then(|a0| Shape::read(lim, a0))
            .is_some_and(|s| s.links > 1 && s.receiver > 4 && s.wraps(lim, column + prefix));
    // Joining the conditions saves one line for each logical operator and one for the brace.
    let repeated = test.kind() == NodeKind::Binary
        && crate::binary::operator(test).is_some_and(|op| {
            matches!(op, b"&&" | b"||")
                && test
                    .child_nodes()
                    .next()
                    .is_some_and(|n| crate::binary::operator(n) == Some(op))
        });
    // Moving the header also indents the statements and their continuation lines.
    let end = header.range().end;
    let minimum = lim.max.saturating_sub(indent + 4) / 3;
    Some(flat && !value.descendants().any(|n| {
        let span = n.range();
        if span.start < end || span.len() <= minimum {
            return false;
        }
        match n.kind() {
            // Only the first row of a macro literal moves with the binding.
            NodeKind::TokenTree => n.children().any(|child| {
                let Element::Token(Kind::Literal(_), r) = child else { return false };
                let used = indent + 8 + usize::from(style == crate::StyleEdition::E2021);
                if used + r.len() <= lim.max {
                    return false;
                }
                let token = &n.text()[r.start - span.start..r.end - span.start];
                let mut rows = token.split(|&b| b == b'\n');
                used + rows.next().expect("first literal row").len() > lim.max || rows.any(|row| row.len() > lim.max)
            }),
            NodeKind::Postfix if n.text().ends_with(b")") => literal_call_overflows(lim, n, indent, style),
            // A nested return can split its operand when the borrowed condition moves the body.
            NodeKind::Expression if borrowed && n.text().starts_with(b"return ") => true,
            NodeKind::Statement if !repeated && !(split_chain && n.child_nodes().any(is_closure)) => {
                let tail = usize::from(n.text().ends_with(b";"));
                flat_width(lim, n, span.start, span.end - tail, None)
                    .is_some_and(|(width, _)| (lim.max - 3..=lim.max).contains(&(indent + width + tail)))
                    // A pattern can break before its value. For a plain condition, only direct statements
                    // use this indentation. A nested block already adds at least one level.
                    && (prefix == 6 || operand.kind() == NodeKind::Let || child_at(value, span.start)
                        .and_then(|block| child_at(block, span.start))
                        .is_some_and(|direct| direct.range() == span))
                    && !matches!(n.children().next(), Some(Element::Node(expr)) if multiline_tuple(lim, expr)
                        || prefix == 6 && expr.text().starts_with(b"return ")
                        || split_chain && sole_argument(expr).is_some_and(is_closure)
                        || expr.kind() == NodeKind::Postfix && Shape::read(lim, expr).is_some_and(|s| s.links > 1 && s.wraps(lim, indent))
                        || crate::macro_args::Shape::call(lim, expr).is_some_and(|(_, s)| s.wraps_arguments))
            }
            NodeKind::Expression if !split_chain && is_closure(n) => operand_width(lim, n).or_else(|| {
                let call = block_tail(closure_tail(n)?)?;
                function_open(call)?;
                if sole_argument(call)?.kind() != NodeKind::Postfix {
                    return None;
                }
                guard_width(lim, n)
            })
                .is_some_and(|w| {
                    let (extra, own_line) = nested_indent(lim, value, span.start);
                    let end = indent + extra + w + 1;
                    // A callback on its own line may already need a block at the old indentation.
                    end > lim.max && (!own_line || end <= lim.max + 4)
                }),
            _ => false,
        }
    }))
}

/// A method can fit on its own line even when the full statement needs several lines.
fn literal_call_overflows(lim: crate::Limits, call: SyntaxNode<'_>, indent: usize, style: crate::StyleEdition) -> bool {
    let Some(argument) = sole_argument(call).filter(|n| n.kind() == NodeKind::Literal) else {
        return false;
    };
    let Some(width) = token_width(argument.text()) else {
        return false;
    };
    let Some(Element::Node(callee)) = call.children().next() else {
        return false;
    };
    let Some(method) = method_suffix(callee) else {
        return indent + 8 + width + usize::from(style == crate::StyleEdition::E2021) > lim.max;
    };
    // A chain puts the argument one level below the method. A single method can stay beside its receiver.
    let chained = matches!(callee.children().next(), Some(Element::Node(receiver)) if method_call(receiver));
    indent + 8 + 4 * usize::from(chained) + width + 1 > lim.max
        || token_width(method).is_some_and(|name| (lim.max - 3..=lim.max).contains(&(indent + 4 + name + 3 + width)))
}

/// One extra indent can force the last method to put its constructor on a separate line.
/// This lets the receiver and methods share the assignment line.
fn assignment_shortens(lim: crate::Limits, stmt: SyntaxNode<'_>, parent: SyntaxNode<'_>, indent: usize) -> bool {
    let Some(mut rhs) = stmt.child_nodes().last() else {
        return false;
    };
    if crate::binary::operator(rhs) == Some(b"=") {
        let Some(value) = rhs.child_nodes().last() else {
            return false;
        };
        rhs = value;
    }
    if rhs.range().start > stmt.range().start
        && rhs.kind() == NodeKind::Postfix
        && before_tries(rhs)
            .and_then(|(call, _)| sole_argument(call))
            .and_then(function_open)
            .is_some()
        && let Some(last) = Shape::read(lim, rhs).and_then(|shape| shape.last_method)
        && last.split_list
        && usize::from(last.tall_width) > lim.call
    {
        let (extra, own_line) = nested_indent(lim, parent, stmt.range().start);
        let below = indent + extra;
        return own_line
            && (lim.max - 3..=lim.max).contains(&(below + usize::from(last.tall_width) + 1))
            && flat_width(lim, stmt, stmt.range().start, rhs.range().start, None)
                .is_some_and(|(prefix, _)| below + prefix + usize::from(last.through_open) < lim.max);
    }
    false
}

/// Count the indentation between the control expression and a statement or callback.
fn nested_indent(lim: crate::Limits, mut parent: SyntaxNode<'_>, at: usize) -> (usize, bool) {
    let mut indent = 0;
    while indent < lim.max
        && parent.range().start < at
        && let Some(child) = child_at(parent, at)
    {
        if matches!(parent.kind(), NodeKind::Block | NodeKind::Aggregate)
            || parent.kind() == NodeKind::Postfix
                && child.kind() != NodeKind::Block
                && child.range().start > parent.range().start
            || parent.kind() == NodeKind::Expression && parent.text().starts_with(b"match")
        {
            indent += 4;
        }
        parent = child;
    }
    (
        indent,
        parent.kind() == NodeKind::Statement && parent.range().start == at,
    )
}

/// The array limit includes the space and opening brace of its only record.
pub(super) fn record_start(lim: crate::Limits, value: SyntaxNode<'_>) -> Option<usize> {
    let brace = crate::layout::record_open(lim, value)? - 1;
    flat_width(lim, value, value.range().start, brace, None).map(|(path, _)| path + 2)
}

/// Three fields take five lines with the two braces. A trailing comma adds no field.
fn three_fields(record: SyntaxNode<'_>) -> bool {
    let mut fields = record
        .children()
        .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
    fields
        .by_ref()
        .filter(|c| matches!(c, Element::Token(Kind::Punct(b','), _)))
        .nth(1)
        .is_some()
        && !matches!(fields.next(), None | Some(Element::Token(Kind::Punct(b'}'), _)))
}

/// Measure a record argument before either the call or the fields choose their first break.
pub(super) fn record_argument(lim: crate::Limits, value: SyntaxNode<'_>) -> Option<(u8, u8)> {
    if let Some(head) = record_start(lim, value) {
        return Some((line_width(head), lim.over));
    }
    if value.kind() != NodeKind::Aggregate || !value.text().ends_with(b"}") {
        return None;
    }
    let brace = value.children().find_map(|c| match c {
        Element::Token(Kind::Punct(b'{'), r) => Some(r.start),
        _ => None,
    })?;
    let (flat, path) = flat_width(lim, value, brace, value.range().end, None)?;
    Some((line_width(path + 2), line_width(flat)))
}

/// Count the first line and the closing delimiters that the binding must reserve.
fn assignment_record(lim: crate::Limits, value: SyntaxNode<'_>, indent: usize) -> Option<usize> {
    let inner = chain_operand(value);
    if inner.kind() != NodeKind::Aggregate {
        return None;
    }
    if !inner.text().starts_with(b"[") {
        let (head, flat) = record_argument(lim, inner)?;
        let prefix = borrow_width(lim, value, inner)?;
        return Some(
            prefix
                + 1
                + usize::from(if indent + prefix + usize::from(flat) < lim.max {
                    flat
                } else {
                    head
                }),
        );
    }
    let mut items = inner.child_nodes();
    let item = items.next()?;
    if items.next().is_some() {
        return None;
    }
    let brace = crate::layout::record_open(lim, item)? - 1;
    let (head, prefix) = flat_width(lim, value, item.range().start, brace, None)?;
    (head - prefix + 2 <= lim.call).then_some(head + 4)
}

/// A split path still needs room for its name and the opening angle bracket.
fn path_break(lim: crate::Limits, path: SyntaxNode<'_>, limit: usize) -> Option<usize> {
    if path.kind() != NodeKind::Path || !path.text().contains(&b'<') {
        return None;
    }
    path.children().find_map(|child| {
        let Element::Node(args) = child else {
            return None;
        };
        if args.kind() != NodeKind::Generics {
            return None;
        }
        let width = |end| crate::type_width::flat_until(lim, path, path.range().start, end).map(usize::from);
        if width(args.range().end)? <= limit {
            return None;
        }
        width(args.range().start + 1)
    })
}

/// A nested path can split its type arguments within 60 columns. Its first row must fit beside the caller.
/// An argument of an outer list keeps the first source row of a commented macro group. Rustfmt can place the
/// whole argument at its nested indentation there.
pub(super) fn nested_head_overflows(lim: crate::Limits, call: SyntaxNode<'_>, room: usize, nested: bool) -> bool {
    let limit = room.min(lim.call);
    call.range().len() > limit
        && sole_argument(call).is_some_and(|arg| {
            // A borrow stays on the same line as the inner callee, including the space after `mut`.
            let value = chain_operand(arg);
            let prefix = if arg.kind() == NodeKind::Prefix {
                let Some(width) = borrow_width(lim, arg, value) else {
                    return false;
                };
                width
            } else {
                0
            };
            // A macro must fit through its opening delimiter before it can wrap its own arguments.
            if let Some(group) = crate::macro_args::call_group(value)
                && !group.text().starts_with(b"{")
            {
                let open = group.range().start;
                // An array group that is joined except after its line comments gets a new layout.
                let rows = if nested || !group.text().starts_with(b"[") {
                    group.text().contains(&b'\n')
                } else {
                    crate::macro_args::source_rows(group)
                };
                let first = if rows && crate::macro_args::Shape::measure(lim, group).is_none() {
                    let row = group.text().split(|&b| b == b'\n').next().expect("first macro row");
                    row_width(row)
                } else {
                    1
                };
                return flat_width(lim, value, open, open, None).is_some_and(|(path, _)| prefix + path + first > limit)
                    && (prefix == 0 || operand_width(lim, arg).is_some());
            }
            if value.text().contains(&b'{')
                && let Some(header) = sole_argument(value).and_then(|a0| fixed_control_header(lim, a0))
                && let Some(open) = function_open(value)
                && let Some((head, _)) = flat_width(lim, value, open, open, None)
            {
                return header <= lim.call && prefix + head + header + 1 > limit;
            }
            // A single argument can exceed 60 columns if it fits without a break.
            // A comment stops the flat measurement. Keep a short commented call on its row.
            call_head(lim, value, limit.saturating_sub(prefix), true).is_some_and(|head| {
                prefix + head > limit
                    && operand_width(lim, arg)
                        .map_or_else(|| arg.range().len() > room || !commented(arg), |width| width > room)
            })
        })
}

/// A receiver shares its first row with the chain suffix. Its try operators stay on the final row.
fn generic_receiver(lim: crate::Limits, value: SyntaxNode<'_>, column: usize, suffix: usize) -> Option<bool> {
    let (call, tries) = before_tries(value)?;
    let Element::Node(path) = call.children().next()? else {
        return None;
    };
    if path.kind() != NodeKind::Path || !path.text().ends_with(b">") || call_open(call).is_none() {
        return None;
    }
    let room = lim.max.saturating_sub(column + suffix);
    if let Some(head) = path_break(lim, path, room.saturating_sub(tries) + 2) {
        return Some(head <= room);
    }
    Some(operand_width(lim, path)? < room)
}

/// A binding measures an expression path before it inserts the colons before the final type arguments.
pub(super) fn binding_call_head(lim: crate::Limits, value: SyntaxNode<'_>, room: usize) -> Option<usize> {
    let head = free_call_head(lim, value, room)?;
    if let Some(Element::Node(path)) = value.children().next()
        && path.kind() == NodeKind::Path
        && path.text().ends_with(b">")
    {
        Some(path_break(lim, path, room + 1).unwrap_or(head).saturating_sub(2))
    } else {
        Some(head)
    }
}

/// A record or call can split after its opening delimiter. A generic path can split inside its type arguments.
pub(super) fn record_value_head(lim: crate::Limits, value: SyntaxNode<'_>, room: usize) -> Option<usize> {
    match value.kind() {
        NodeKind::Aggregate => {
            let path = value.child_nodes().next()?;
            return if path.text().ends_with(b">") {
                None
            } else {
                record_start(lim, value)
            };
        }
        NodeKind::Postfix => {}
        _ => return operand_width(lim, value),
    }
    // The receiver still reserves the field comma.
    free_call_head(lim, value, room).or_else(|| {
        let shape = Shape::measure(lim, value, false)?;
        (shape.receiver > 4 && matches!(shape.root.kind(), NodeKind::Path | NodeKind::Literal))
            .then_some(shape.receiver + 1)
    })
}

/// A path can break within type arguments. A plain name must fit with the opening parenthesis.
pub(super) fn free_call_head(lim: crate::Limits, value: SyntaxNode<'_>, room: usize) -> Option<usize> {
    call_head(lim, value, room, false)
}

/// A plain callee must fit with its opening parenthesis and trailing tries.
pub(super) fn path_call_overflows(lim: crate::Limits, value: SyntaxNode<'_>, indent: usize) -> bool {
    value.range().len() + indent > lim.max
        && before_tries(value).is_some_and(|(call, tries)| {
            call_open(call).is_some()
                && call.child_nodes().next().is_some_and(|path| {
                    path.kind() == NodeKind::Path && crate::type_width::path_overflows(lim, path, indent + 1 + tries)
                })
        })
}

fn call_head(lim: crate::Limits, value: SyntaxNode<'_>, room: usize, nested: bool) -> Option<usize> {
    if value.kind() != NodeKind::Postfix || value.range().len() <= room {
        return None;
    }
    let (call, tries) = before_tries(value)?;
    let Element::Node(path) = call.children().next()? else {
        return None;
    };
    if path.kind() != NodeKind::Path || path.range().len() + 1 + tries < room {
        return None;
    }
    call_open(call)?;
    // A nested call reserves its tries before fitting type arguments. The final segment fits before inserting `::`.
    let final_args = path.text().ends_with(b">");
    let limit = room + 1 + usize::from(final_args || nested);
    if let Some(head) = path_break(lim, path, if nested { limit.saturating_sub(tries) } else { limit }) {
        return Some(head);
    }
    // The first try can share the closing line. A final type argument list already accounted for its tries.
    let tries = match (nested, final_args) {
        (false, _) => tries,
        (true, true) => 0,
        (true, false) => tries.saturating_sub(1),
    };
    if path.text().contains(&b'(') {
        // A tuple in the last segment can split before the opening parenthesis.
        if !path.children().any(
            |e| matches!(e, Element::Node(n) if n.kind() == NodeKind::Generics && n.range().end < path.range().end),
        ) {
            return None;
        }
        return Some(usize::from(crate::type_width::flat(lim, path, path.range().start)?) + 1 + tries);
    }
    Some(operand_width(lim, path)? + 1 + tries)
}

/// Measure the callback body independently of the enclosing pipes and braces.
pub(super) fn flat_closure_body(lim: crate::Limits, tail: SyntaxNode<'_>) -> Option<usize> {
    // A closure can lose its braces only when its call stays on one line.
    let flat = match tail.kind() {
        NodeKind::Path | NodeKind::Literal => true,
        // Wrap an assignment in braces before splitting its right operand.
        NodeKind::Binary if crate::binary::operator(tail).is_some_and(crate::binary::assignment) => true,
        NodeKind::Binary
            if tail.children().all(|child| match child {
                Element::Node(n) => matches!(n.kind(), NodeKind::Operator | NodeKind::Path | NodeKind::Literal),
                Element::Token(_, _) => true,
            }) =>
        {
            return binary_tail_width(lim, tail);
        }
        NodeKind::Prefix | NodeKind::Binary
            if tail.kind() == NodeKind::Prefix && tail.text().starts_with(b"!") || is_predicate(tail) =>
        {
            return operand_width(lim, tail).filter(|&w| w <= lim.call && !tail.descendants().any(is_closure));
        }
        NodeKind::Postfix => {
            sole_argument(tail).is_some_and(|n| matches!(n.kind(), NodeKind::Path | NodeKind::Literal))
                && matches!(tail.children().next(), Some(Element::Node(callee)) if free_callee(callee))
        }
        // A macro with one identifier or a short literal can share the method's line.
        NodeKind::Expression => crate::macro_args::call_group(tail).is_some_and(|group| {
            let mut parts = group
                .children()
                .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
            matches!(
                [parts.next(), parts.next(), parts.next(), parts.next()],
                [
                    Some(Element::Token(Kind::Punct(b'('), _)),
                    Some(Element::Token(Kind::Ident | Kind::RawIdent | Kind::Literal(_), _)),
                    Some(Element::Token(Kind::Punct(b')'), _)),
                    None
                ]
            )
        }),
        _ => false,
    };
    if !flat {
        return None;
    }
    operand_width(lim, tail)
}

/// Count the braces that remain after a short block or closure moves below a binding.
fn block_value_width(lim: crate::Limits, value: SyntaxNode<'_>) -> Option<usize> {
    let (prefix, block) = match value.kind() {
        NodeKind::Block => (0, value),
        NodeKind::Expression if is_closure(value) => {
            let body = closure_tail(value)?;
            let (head, typed) = closure_prefix_width(lim, value, body)?;
            if !typed {
                let tail = if body.kind() == NodeKind::Block {
                    block_tail(body)?
                } else {
                    body
                };
                if tail.kind() == NodeKind::Expression {
                    let (_, shape) = crate::macro_args::Shape::call(lim, tail)?;
                    return (!shape.wraps_arguments)
                        .then(|| Some(head + operand_width(lim, tail)?))
                        .flatten();
                }
                return Some(head + flat_closure_body(lim, tail)?);
            }
            (head, body)
        }
        NodeKind::Expression => {
            let Element::Token(Kind::Keyword, first) = value.children().next()? else {
                return None;
            };
            if !matches!(&value.text()[..first.len()], b"async" | b"unsafe" | b"const" | b"try") {
                return None;
            }
            let block = closure_tail(value)?;
            let (head, _) = flat_width(lim, value, value.range().start, block.range().start, None)?;
            (head + 1, block)
        }
        _ => return None,
    };
    if block.kind() != NodeKind::Block {
        return None;
    }
    Some(prefix + b"{  }".len() + usize::from(inline_block_width(lim, block)?))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BlockPrefix {
    AsyncMove,
    Const,
    Other,
}

impl BlockPrefix {
    fn read(arg: SyntaxNode<'_>) -> Option<Self> {
        if arg.kind() == NodeKind::Block {
            return Some(Self::Other);
        }
        if arg.kind() != NodeKind::Expression {
            return None;
        }
        let mut parts = arg
            .children()
            .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
        let Element::Token(Kind::Keyword, first) = parts.next()? else {
            return None;
        };
        let mut next = parts.next()?;
        let prefix = match &arg.text()[..first.len()] {
            b"const" => Self::Const,
            b"async" if matches!(&next, Element::Token(Kind::Keyword, _)) => {
                next = parts.next()?;
                Self::AsyncMove
            }
            b"async" | b"unsafe" | b"try" => Self::Other,
            _ => return None,
        };
        matches!(next, Element::Node(n) if n.kind() == NodeKind::Block).then_some(prefix)
    }

    /// Both supported styles measure the block without the const prefix or the move modifier.
    fn omitted(self) -> usize {
        match self {
            Self::AsyncMove => b"move ".len(),
            Self::Const => b"const ".len(),
            Self::Other => 0,
        }
    }
}

/// Style 2024 can inline a final if expression except inside a typed closure.
pub(super) fn expression_block_width(
    lim: crate::Limits,
    block: SyntaxNode<'_>,
    owner: SyntaxNode<'_>,
    style: crate::StyleEdition,
) -> Option<u8> {
    inline_block_width(lim, block).or_else(|| {
        if let Some(tail) = block_tail(block) {
            return (style == crate::StyleEdition::E2024 && is_if(tail) && !is_closure(owner))
                .then(|| crate::layout::short_if_width(lim, tail))?;
        }
        // Rustfmt includes the unsafe keyword in the span when it checks for a comment between braces.
        if owner.kind() == NodeKind::Expression && owner.text().starts_with(b"unsafe") {
            return None;
        }
        crate::layout::single_block_comment(lim, block)
    })
}

/// Use the same width check as the renderer before splitting the surrounding list.
pub(super) fn multiline_block(
    lim: crate::Limits,
    value: SyntaxNode<'_>,
    style: crate::StyleEdition,
) -> Option<BlockPrefix> {
    let prefix = BlockPrefix::read(value)?;
    let block = if value.kind() == NodeKind::Block {
        value
    } else {
        closure_tail(value)?
    };
    let empty = block.text().strip_prefix(b"{")?.trim_ascii_start() == b"}";
    (!empty && expression_block_width(lim, block, value, style).is_none()).then_some(prefix)
}

#[derive(Clone, Copy)]
pub(super) struct BlockArgument {
    width: Option<u8>,
    header: u8,
    prefix: BlockPrefix,
    preceding: u8,
    extend: bool,
    pub(super) method: bool,
}

impl BlockArgument {
    pub(super) fn read(
        lim: crate::Limits,
        call: SyntaxNode<'_>,
        start: usize,
        arg: SyntaxNode<'_>,
        single: bool,
    ) -> Option<Self> {
        let prefix = BlockPrefix::read(arg)?;
        if prefix == BlockPrefix::Other && single && !short_callee(call) {
            return None;
        }
        let header = if single || prefix == BlockPrefix::Const {
            0
        } else if arg.kind() == NodeKind::Block {
            1
        } else {
            let block = closure_tail(arg)?;
            flat_width(lim, arg, arg.range().start, block.range().start, None)?.0 + 2
        };
        let mut preceding = 0;
        if !single {
            for child in call.children() {
                if let Element::Node(value) = child
                    && value.range().start >= start
                {
                    if value.range().start == arg.range().start {
                        break;
                    }
                    preceding += operand_width(lim, value)? + 2;
                }
            }
        }
        let width = block_value_width(lim, arg).map(line_width);
        if header == 0 && width.is_none() {
            return None;
        }
        Some(Self {
            width,
            header: line_width(header),
            prefix,
            preceding: line_width(preceding),
            extend: prefix != BlockPrefix::Const || single && short_callee(call),
            method: false,
        })
    }

    pub(super) fn vertical(self, lim: crate::Limits, room: usize, indent: usize) -> bool {
        let room = if self.preceding == 0 { room } else { room.min(lim.call) };
        if usize::from(self.preceding) + usize::from(self.header) > room {
            return true;
        }
        let Some(width) = self.width else {
            return false;
        };
        let needed = usize::from(self.preceding) + usize::from(width);
        // The block can stay on one line, but the complete argument cannot share the caller's line.
        if needed <= room {
            return indent + usize::from(width) >= lim.max + self.prefix.omitted();
        }
        !self.extend || needed <= room + self.prefix.omitted()
    }
}

/// Measure a call that can keep its block on one line after the binding moves.
fn compact_block_call(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<usize> {
    let open = call_open(call)?;
    let (prefix, _) = flat_width(lim, call, open, open, None)?;
    if let Some(arg) = sole_argument(call) {
        if let Some(inner) = sole_argument(arg)
            && BlockPrefix::read(inner).is_some()
            && let Some((first, _)) = flat_width(lim, arg, inner.range().start, inner.range().start, None)
        {
            let width = first + block_value_width(lim, inner)? + 1;
            return (width <= lim.call).then_some(prefix + width + 1);
        }
        if is_closure(arg) {
            let body = closure_tail(arg)?;
            if BlockPrefix::read(body) == Some(BlockPrefix::AsyncMove) {
                return Some(prefix + closure_prefix_width(lim, arg, body)?.0 + block_value_width(lim, body)? + 1);
            }
        }
        return None;
    }
    let mut args = call.child_nodes().filter(|&n| n.range().start >= open);
    let first = args.next()?;
    if !first.text().starts_with(b"unsafe") {
        return None;
    }
    let mut width = block_value_width(lim, first)?;
    for arg in args {
        width += 2 + operand_width(lim, arg)?;
    }
    (width <= lim.call).then_some(prefix + width + 1)
}

/// A method that cannot print an overlong const argument can try the next indentation level.
/// There the block can break inside its braces and the statement no longer needs its original layout.
fn move_vertical_block<'s>(
    lim: crate::Limits,
    call: SyntaxNode<'s>,
    single: Option<SyntaxNode<'s>>,
    indent: usize,
) -> bool {
    if !method_call(call) || single.is_some() && short_callee(call) {
        return false;
    }
    let Some(arg) = single.or_else(|| last_argument(call)) else {
        return false;
    };
    if BlockPrefix::read(arg) != Some(BlockPrefix::Const) {
        return false;
    }
    block_value_width(lim, arg).is_some_and(|width| {
        let limit = lim.max + BlockPrefix::Const.omitted();
        indent + width < limit && indent + 4 + width >= limit
    })
}

/// A nested call can keep a final callback beside its arguments. Count both closing parentheses.
fn nested_callback_width(lim: crate::Limits, call: SyntaxNode<'_>) -> Option<usize> {
    let open = call_open(call)?;
    let (prefix, _) = flat_width(lim, call, open, open, None)?;
    let header = if let Some(arg) = sole_argument(call) {
        if !is_closure(arg) {
            return None;
        }
        let head = closure_head(lim, arg)?;
        // A single expression can lose its braces when the method moves below the receiver.
        let body = closure_tail(arg)?;
        let tail = (body.kind() == NodeKind::Block).then(|| block_tail(body)).flatten();
        if tail.is_some_and(|expr| {
            function_open(expr).is_some() && operand_width(lim, expr).is_some_and(|w| w <= lim.call)
        }) {
            return None;
        }
        if head.block
            || head.wide_method
            || tail.is_some_and(|expr| {
                expr.kind() == NodeKind::Postfix
                    && operand_width(lim, expr).is_none_or(|w| prefix + usize::from(head.width) + w + 1 > lim.call)
            })
        {
            usize::from(head.width) + 1 + usize::from(head.reserve)
        } else {
            if BlockPrefix::read(body) == Some(BlockPrefix::AsyncMove)
                && block_value_width(lim, body).is_some_and(|w| w + usize::from(head.width) > lim.call)
            {
                usize::from(head.width) + b"async move {".len()
            } else {
                first_argument_row(lim, arg)?
            }
        }
    } else {
        let list = closure_arguments(lim, call, open)?;
        list.first?;
        usize::from(list.required)
    };
    (header != 0 && prefix + header <= lim.call).then_some(prefix + header + 1)
}

/// A final block or callback can share the opening line with preceding arguments. An array must stand alone.
/// The first line must fit its opening delimiter and reserve the call's closing parenthesis.
fn argument_opening_width(lim: crate::Limits, call: SyntaxNode<'_>, room: usize) -> Option<usize> {
    let open = call_open(call)?;
    let mut args = call.child_nodes().filter(|&arg| arg.range().start >= open);
    let mut last = args.next()?;
    for next in args {
        let inner = chain_operand(last);
        if is_closure(inner) || multiline_array(lim, inner) || operand_width(lim, last)? > lim.call {
            return None;
        }
        last = next;
    }
    let value = chain_operand(last);
    let (width, prefix) = flat_width(lim, call, open, value.range().start, None)?;
    // The flat measurement charges a comma and its space to the following token.
    let before = width + 2 * usize::from(width > prefix && value.range().start == last.range().start);
    let opening = match value.kind() {
        NodeKind::Postfix if before == prefix && value.text().contains(&b'|') => {
            let (method, tries) = before_tries(value)?;
            let width = nested_callback_width(lim, method)? + 3 * tries;
            if before + width < room {
                return None;
            }
            width
        }
        // A bracket macro can keep a record header on the first line. Leave its tokens untouched.
        NodeKind::Expression
            if before == prefix
                && let Some(group) = crate::macro_args::call_group(value)
                && group.text().starts_with(b"[")
                && let Some(row) = crate::macro_args::rows(group).next()
                && row.text.ends_with(b"{") =>
        {
            token_width(&value.text()[..group.range().start - value.range().start])? + token_width(row.text)?
        }
        NodeKind::Aggregate if sole_argument(call).is_some() && multiline_array(lim, value) => 1,
        NodeKind::Block if inline_block_width(lim, value).is_none() => 1,
        // After earlier arguments, a block of one row still opens on this row when the list passes the call width.
        // A const block cannot overflow (`can_be_overflowed_expr`).
        NodeKind::Expression
            if let Some(kind) = BlockPrefix::read(value)
                && block_value_width(lim, value).is_none_or(|width| {
                    kind != BlockPrefix::Const && before > prefix && before - prefix + width > lim.call
                }) =>
        {
            let block = closure_tail(value)?;
            flat_width(lim, value, value.range().start, block.range().start, None)?.0 + 2
        }
        NodeKind::Expression if is_closure(value) => {
            let body = closure_tail(value)?;
            let (head, typed) = closure_prefix_width(lim, value, body)?;
            if typed {
                return None;
            }
            if body.text().starts_with(b"async")
                && BlockPrefix::read(body).is_some()
                && block_value_width(lim, body).is_none()
            {
                let block = closure_tail(body)?;
                head + flat_width(lim, body, body.range().start, block.range().start, None)?.0 + 2
            } else if before > prefix
                && !method_call(call)
                && body.kind() == NodeKind::Block
                && block_tail(body)
                    .filter(|&n| !multiline_call(lim, n))
                    .and_then(|a0| guard_width(lim, a0))
                    .is_some_and(|w| before - prefix + head + w > lim.call)
            {
                head + 1 + closure_reserve(value)
            } else {
                return None;
            }
        }
        _ => return None,
    };
    // If the method itself must move, splitting at the dot can save the same line.
    if prefix > room
        && method_call(call)
        && let Some(shape) = Shape::read(lim, call)
        && shape.links == 1
        && shape.receiver <= room
    {
        return Some(shape.receiver);
    }
    let first = before + opening;
    (first <= prefix + lim.call).then_some(first + 1)
}

/// A path receiver can split independently of the final method.
fn block_call_width(
    lim: crate::Limits,
    call: SyntaxNode<'_>,
    arg: SyntaxNode<'_>,
    tries: usize,
) -> Option<(usize, usize)> {
    let Element::Node(callee) = call.children().next()? else {
        return None;
    };
    if !free_callee(callee)
        && short_receiver(call).is_none()
        && (is_closure(arg)
            || method_suffix(callee).is_none()
            || !matches!(callee.children().next(), Some(Element::Node(n)) if n.kind() == NodeKind::Path))
    {
        return None;
    }
    let width = if arg.kind() == NodeKind::Postfix && arg.text().starts_with(b"async") {
        usize::from(Shape::measure(lim, arg, false)?.block_method(lim)?.header)
    } else {
        block_value_width(lim, arg)?
    };
    let (open, _) = flat_width(lim, call, call.range().start, arg.range().start, None)?;
    Some((open + width + 1 + tries, width))
}

fn macro_receiver(lim: crate::Limits, node: SyntaxNode<'_>) -> Option<(usize, crate::macro_args::Shape)> {
    let (group, shape) = crate::macro_args::Shape::call(lim, node)?;
    let (prefix, _) = flat_width(lim, node, node.range().start, group.range().start, None)?;
    Some((prefix, shape))
}

/// Style 2024 permits overlong strings only when every physical newline has a continuation.
pub(super) fn continued_string(text: &[u8], style: crate::StyleEdition) -> bool {
    style == crate::StyleEdition::E2024
        && text.starts_with(b"\"")
        && text
            .split(|&b| b == b'\n')
            .rev()
            .skip(1)
            .all(|line| line.strip_suffix(b"\r").unwrap_or(line).ends_with(b"\\"))
}

/// Moving a literal changes the indentation of its first line only. Later rows retain their original columns.
pub(super) fn string_overflow(
    lim: crate::Limits,
    text: &[u8],
    indent: usize,
    style: crate::StyleEdition,
    receiver: bool,
) -> bool {
    let continued = continued_string(text, style);
    if continued && !receiver {
        return false;
    }
    let mut lines = text.split(|&b| b == b'\n');
    let Some(first) = lines.next() else { return false };
    if token_width(first).is_some_and(|width| indent + width >= lim.max) {
        return true;
    }
    if let Some(last) = lines.next_back()
        && token_width(last).is_some_and(|width| width + usize::from(!continued) > lim.max)
    {
        return true;
    }
    lines.any(|row| row.len() > lim.max && token_width(row).is_some_and(|width| width > lim.max))
}

/// Move an assignment value when its first line fits below the binding.
pub(super) fn move_value(
    lim: crate::Limits,
    mut value: SyntaxNode<'_>,
    column: usize,
    indent: usize,
    suffix: usize,
    style: crate::StyleEdition,
) -> bool {
    let room = lim.max.saturating_sub(column + suffix);
    if value.range().len() <= room / 3 {
        return false;
    }
    let fits_below = |width: usize| width > room && indent + width + suffix <= lim.max;
    if value.kind() == NodeKind::Literal
        && value.text().starts_with(b"\"")
        && let Some((first, _)) = value.text().split_once(|&b| b == b'\n')
    {
        // Style 2024 permits a continued string to extend past the margin.
        return !continued_string(value.text(), style) && token_width(first).is_some_and(fits_below);
    }
    if value.kind() == NodeKind::Expression
        && value.text().starts_with(b"try")
        && let Some(ty) = value.child_nodes().find(|&n| n.kind() == NodeKind::Type)
        && let Some(width) = crate::type_width::flat(lim, ty, ty.range().start)
        && let Some(block) = closure_tail(value)
    {
        // Move the header only when it can keep the type and opening brace together below the binding.
        let head = b"try bikeshed ".len() + usize::from(width) + 2;
        if head > room {
            return fits_below(head);
        }
        if block.text().strip_prefix(b"{").is_some_and(|s| s.trim_ascii() == b"}") {
            return fits_below(head + 1);
        }
    }
    if let Some(width) = block_value_width(lim, value)
        && (indent + width + suffix <= lim.max || !is_closure(value))
    {
        return fits_below(width)
            && (value.kind() != NodeKind::Block
                || block_tail(value).and_then(|tail| aggregate_fits(lim, tail, indent, false)) != Some(false));
    }
    // A borrow includes the space after `mut`. A field can follow a compact block on its own line.
    if value.kind() == NodeKind::Prefix
        && value.text().contains(&b'{')
        && let field = chain_operand(value)
        && let Some(name) = method_suffix(field)
        && let Some(Element::Node(block)) = field.children().next()
        && let Some(width) = block_value_width(lim, block)
        && let Some(prefix) = borrow_width(lim, value, field)
    {
        return fits_below(prefix + width + 1 + name.len()) || fits_below(prefix + width);
    }
    if matches!(value.kind(), NodeKind::Aggregate | NodeKind::Prefix)
        && value.range().len() + 5 > room
        && value.text().contains(&b'{')
        && let Some(width) = assignment_record(lim, value, indent)
    {
        return column + width > lim.max && indent + width <= lim.max;
    }
    let grouped = grouped_operand(value);
    let control = grouped.unwrap_or(value);
    let offset = usize::from(grouped.is_some());
    if control.kind() == NodeKind::Expression
        && let Some(moved) = move_control(lim, control, column + offset, indent + offset, style)
    {
        return moved;
    }
    if is_closure(value)
        && let Some(body) = closure_tail(value)
        && let Some(head) = closure_head(lim, value)
    {
        let width = usize::from(head.width);
        if head.match_width != 0 {
            return column + usize::from(head.match_width) > lim.max + 2
                && indent + usize::from(head.match_width) + suffix <= lim.max;
        }
        if head.typed_body.is_some() {
            // The complete block did not fit below the binding. Keep its required braces.
            return column + width + 1 > lim.max && indent + width < lim.max;
        }
        let tail = if body.kind() == NodeKind::Block {
            block_tail(body)
        } else {
            Some(body)
        };
        if let Some(record) = tail.filter(|n| n.kind() == NodeKind::Aggregate && n.text().ends_with(b"}"))
            && let Some(first) = record_start(lim, record).or_else(|| operand_width(lim, record))
        {
            return fits_below(width + first);
        }
        if let Some(call) = tail.and_then(|a0| wrapped_call_width(lim, a0)) {
            return fits_below(width + call);
        }
        if body.kind() == NodeKind::Postfix
            && let Some(call) = operand_width(lim, body)
            && fits_below(width + call)
            && flat_call(lim, body)
            && !Shape::read(lim, body).is_some_and(|s| s.wraps(lim, indent + width + suffix))
        {
            return true;
        }
        if let Some(binary) = tail.and_then(|a0| binary_body_width(lim, a0)) {
            return fits_below(width + binary);
        }
        if head.block {
            return fits_below(width + 2);
        }
    }
    // A try stays beside the closing delimiter. A binary operator can break after the left macro.
    if let Some((call, tries)) = before_tries(value)
        && tries != 0
        && let Some((prefix, shape)) = macro_receiver(lim, call)
    {
        return !shape.wraps_arguments && fits_below(prefix + shape.width + tries);
    }
    // A cast of an unsafe block moves when it then takes one row, or when only there the block keeps one row
    // (`prefer_next_line` of rustfmt: a first row that ends in `{` beside the binding).
    if let Some(left) = crate::binary::cast_operand(value)
        && left.kind() == NodeKind::Expression
        && left.text().starts_with(b"unsafe")
        && let Some(block) = condition_width(lim, left)
        && let Some(ty) = crate::binary::right_operand(value).and_then(|ty| token_width(ty.text()))
    {
        return fits_below(block + b" as ".len() + ty) || column + block > lim.max && indent + block <= lim.max;
    }
    // A cast can leave its type below the call. Move only if the callback header fits there.
    if let Some(call) = crate::binary::cast_operand(value)
        && let Some(open) = function_open(call)
        && let Some(arg) = sole_argument(call).filter(|&arg| is_closure(arg))
        && let Some(head) = closure_head(lim, arg).filter(|head| head.block)
        && let Some((prefix, _)) = flat_width(lim, call, open, open, None)
    {
        return head.wraps_at(lim, column + prefix, true) && !head.wraps_at(lim, indent + prefix, true);
    }
    if value.kind() == NodeKind::Binary
        && let Some(Element::Node(left)) = value.children().next()
        && let Some((prefix, shape)) = macro_receiver(lim, left)
    {
        if shape.wraps_arguments {
            return false;
        }
        if fits_below(prefix + shape.width) {
            return true;
        }
    }
    // A prefix operator such as `&` stays beside its macro call.
    let mut call = value;
    while call.kind() == NodeKind::Prefix
        && let Some(inner) = call.child_nodes().find(|&n| n.kind() != NodeKind::Operator)
    {
        call = inner;
    }
    if let Some(group) = crate::macro_args::call_group(call)
        && let Some((prefix, _)) = flat_width(lim, value, value.range().start, group.range().start, None)
    {
        if group.text().starts_with(b"[")
            && matches!(crate::macro_args::layout(call, style), crate::macro_args::Layout::Array)
            && crate::macro_args::repeated_tuple(lim, group, indent).is_some()
        {
            return fits_below(prefix + 1);
        }
        if let Some((inner, _, _)) = crate::macro_args::nested_arguments(lim, group, style)
            && matches!(
                crate::macro_args::layout(call, style),
                crate::macro_args::Layout::Separate
            )
        {
            return fits_below(prefix + inner.range().start - group.range().start + 1);
        }
        if let Some(shape) = crate::macro_args::Shape::read(lim, group) {
            // A chain that breaks on either row keeps the indentation of the binding.
            return (shape.count <= 1 || shape.width <= lim.call + 2)
                && fits_below(prefix + shape.width)
                && !crate::macro_args::MethodChain::breaks(lim, group, shape.width);
        }
        // A vector can keep a multiline record unchanged. Only its first row shares the binding.
        let mut row = group.text();
        if row.starts_with(b"[")
            && matches!(crate::macro_args::layout(call, style), crate::macro_args::Layout::Array)
            && crate::macro_args::block_group(group)
            && let Some((first, _)) = row.split_once(|&b| b == b'\n')
        {
            row = first.trim_ascii_end();
        }
        // A brace macro of one row is copied as written. It moves below the binding when it fits only there.
        return (!row.starts_with(b"{") || !group.text().contains(&b'\n'))
            && token_width(row).is_some_and(|w| fits_below(prefix + w));
    }
    // An awaited call can put the await on its own line. Its head must still fit above it.
    if method_suffix(value) == Some(b"await")
        && let Some(Element::Node(receiver)) = value.children().next()
        && let Some(arg) = sole_argument(receiver)
        && arg.kind() == NodeKind::Postfix
        && arg.text().contains(&b'|')
        && let Some(width) = argument_opening_width(lim, receiver, room)
    {
        return fits_below(width);
    }
    if value.kind() == NodeKind::Postfix
        && (value.text().contains(&b'{') || value.text().contains(&b'['))
        && let Some((call, tries)) = before_tries(value)
        // A final `.await` starts its own row after a multiline call.
        && let call = match call.children().next() {
            Some(Element::Node(receiver)) if method_suffix(call) == Some(b"await") => receiver,
            _ => call,
        }
        && let Some(width) = argument_opening_width(lim, call, room.saturating_sub(tries))
    {
        return fits_below(width + tries);
    }
    if value.kind() == NodeKind::Postfix
        && (value.text().contains(&b'{') || value.text().contains(&b'|'))
        && let Some((call, tries)) = before_tries(value)
    {
        let argument = sole_argument(call);
        if let Some(width) = compact_block_call(lim, call)
            && fits_below(width + tries)
        {
            return true;
        }
        if move_vertical_block(lim, call, argument, indent) {
            return true;
        }
        if !method_call(call)
            && call.text().contains(&b'|')
            && argument.is_none_or(|arg| is_closure(arg) && closure_head(lim, arg).is_some_and(|h| h.block))
            && let Some(open) = call_open(call)
            && let Some(list) = closure_arguments(lim, call, open)
            && let Some(first) = list.first
            && usize::from(list.required) <= lim.call
            && let Some((prefix, _)) = flat_width(lim, call, open, open, None)
        {
            // A function can keep the entire callback flat below the binding.
            // Replace the opening brace with the method body and the closing parenthesis.
            if list.call_tail
                && let Some(body) = last_argument(call).and_then(closure_tail)
                && let Some(width) = simple_method_width(lim, block_tail(body).unwrap_or(body))
                && usize::from(first) + width <= lim.call + 1
                && fits_below(prefix + usize::from(first) + width + tries)
            {
                return true;
            }
            return fits_below(prefix + usize::from(list.required) + 1 + tries);
        }
        if let Some(arg) = argument {
            // A short record can still need separate fields inside two constructors.
            if !method_call(call)
                && let Some(inner) = function_open(arg)
                && let Some(record) = sole_argument(arg)
                && let Some((opening, flat)) = record_argument(lim, record)
                && usize::from(flat) <= lim.call
                && let Some((head, outer)) = flat_width(lim, call, arg.range().start, inner, None)
                && head + usize::from(opening) < outer + lim.call
                && head + usize::from(flat) + 1 > outer + lim.call
                && fits_below(head + usize::from(opening) + 2 + tries)
            {
                return true;
            }
            if is_if(arg)
                && (!method_call(call) || Shape::measure(lim, call, false).is_some_and(|shape| shape.links == 1))
                && let Some(width) = crate::layout::short_if_width(lim, arg)
                && let Some((open, _)) = flat_width(lim, call, call.range().start, arg.range().start, None)
            {
                return fits_below(open + usize::from(width) + 1 + tries);
            }
            // Moving a free call cannot save a line if its typed callback still starts below the callee.
            if !method_call(call)
                && is_closure(arg)
                && let Some(head) = closure_head(lim, arg).filter(|h| h.typed_body.is_some())
                && let Some((open, _)) = flat_width(lim, call, call.range().start, arg.range().start, None)
                && head.wraps(lim, indent + open)
            {
                return fits_below(open);
            }
            if let Some(width) = control_argument_width(lim, arg)
                && let Some((open, _)) = flat_width(lim, call, call.range().start, arg.range().start, None)
            {
                return width <= lim.call && fits_below(open + width + 1 + tries);
            }
            if let Some((width, block)) = block_call_width(lim, call, arg, tries) {
                let method = method_call(call);
                let extra = if method && !is_closure(arg) { 2 * tries } else { 0 };
                let below = if short_receiver(call).is_none() { extra } else { 0 };
                if width + extra > room && indent + width + suffix + below <= lim.max {
                    return true;
                }
                // Prefer a separate method line when it can keep the argument intact.
                if let Some(prefix) = BlockPrefix::read(arg)
                    && (prefix == BlockPrefix::AsyncMove || short_callee(call))
                    && width > room + prefix.omitted()
                    && indent + width + suffix <= lim.max + prefix.omitted()
                    && (indent + 4 + block < lim.max || indent + 4 + block >= lim.max + prefix.omitted())
                    && (!method
                        || short_receiver(call).is_some_and(|receiver| {
                            indent + width.saturating_sub(receiver.len()) + suffix + tries > lim.max
                        }))
                {
                    return true;
                }
            }
            if is_closure(arg)
                && let Some(header) = closure_head(lim, arg).filter(|h| h.match_width != 0)
                && let Some((open, _)) = flat_width(lim, call, call.range().start, arg.range().start, None)
            {
                let end = open + usize::from(header.match_width);
                let method_tries = if method_call(call) { tries } else { 0 };
                // Moving a call cannot restore the horizontal layout of an overlong argument.
                let move_below =
                    if usize::from(header.match_width) > lim.call && header.subject != Some(NodeKind::Postfix) {
                        column + end + method_tries > lim.max + 2
                    } else {
                        column + end + 1 + suffix + tries + 2 * method_tries > lim.max
                    };
                return move_below
                    && indent + end + method_tries <= lim.max + 2
                    && (open + usize::from(header.width) + 1 + tries <= lim.call && column + open + suffix <= lim.max
                        || !Shape::read(lim, call).is_some_and(|s| s.links > 1));
            }
            if arg.kind() == NodeKind::Aggregate
                && method_call(call)
                && let Some((opening, flat)) = record_argument(lim, arg)
                && usize::from(flat) <= lim.call
                && three_fields(arg)
                && let Some((prefix, _)) = flat_width(lim, call, arg.range().start, arg.range().start, None)
                && Shape::read(lim, call).is_some_and(|s| s.links > 1)
            {
                let header = prefix + usize::from(opening);
                if header + tries <= lim.call && column + header + 1 + suffix + 3 * tries <= lim.max {
                    return fits_below(prefix + usize::from(flat) + 1 + 3 * tries);
                }
            }
            if let Some((header, prefix)) = record_call_head(lim, call, arg) {
                // Moving the call can recover line width, but cannot increase the argument limit.
                let width = header + 1 + suffix + tries * if method_call(call) { 3 } else { 1 };
                if header.saturating_sub(prefix) > lim.call || column + width <= lim.max {
                    return false;
                }
                // A break before the method already gives the record its own line.
                if column + prefix + suffix + tries > lim.max
                    && method_call(call)
                    && Shape::read(lim, call).is_some_and(|s| {
                        (s.links == 1 || arg.kind() == NodeKind::Aggregate && header + tries > lim.call)
                            && column + s.receiver + suffix <= lim.max
                    })
                {
                    return false;
                }
                if is_closure(arg)
                    && let Some(head) = closure_head(lim, arg)
                    && let Some(chain) = Shape::read(lim, call).filter(|shape| shape.links > 1)
                {
                    let braced = prefix + usize::from(head.width) + 1;
                    if braced + tries > lim.call {
                        return false;
                    }
                    let fits = column + prefix + suffix + tries <= lim.max;
                    // A block can keep more than two links together even if the opening call must move.
                    if indent + width > lim.max {
                        return (fits || chain.links > 2) && column + braced + 1 + suffix + 3 * tries > lim.max;
                    }
                    return header + tries <= lim.call || fits;
                }
                return indent + width <= lim.max;
            }
        }
    }
    if value.kind() == NodeKind::Postfix
        && let Some(Element::Node(callee)) = value.children().next()
        && free_callee(callee)
        && let Some(arg) = sole_argument(value)
    {
        // Moving a call below the binding also moves the continuation of its nested method by one level.
        if arg.kind() == NodeKind::Postfix
            && arg.range().len() > 30
            && let Some(chain) = Shape::read(lim, arg)
            && let Some(prefix) = operand_width(lim, callee)
        {
            let short = short_callee(value);
            let used = |start| start + prefix + 2 + suffix;
            // A short receiver keeps its dot when the binding moves below the equals sign.
            if let Some(method) = chain.plain_method(lim, arg, false) {
                // Below the binding the continuation can trade the closing punctuation for an argument comma.
                let here = method.placement(lim, used(column), indent, suffix + 1, short);
                let below = method.placement(lim, used(indent), indent + 4, 1, short);
                if here == Placement::Argument && matches!(below, Placement::Method | Placement::Block) {
                    return true;
                }
            }
            if let Some(call) = chain.closure_call() {
                let below = call.placement(lim, used(indent), indent + 4, suffix + 1, short);
                let here = call.placement(lim, used(column), indent, suffix + 1, short);
                // Moving a braced closure can save a line even when its body cannot fit beside the binding.
                return match below {
                    Placement::Inline => fits_below(prefix + 2 + usize::from(call.full)),
                    Placement::Argument => false,
                    Placement::Method => here == Placement::Argument,
                    Placement::Block => {
                        here == Placement::Argument || used(column) + usize::from(call.header) > lim.max
                    }
                };
            }
            if arg.text().contains(&b'{')
                && arg.text().contains(&b'|')
                && sole_argument(arg).is_some_and(is_closure)
                && guard_width(lim, value).is_some_and(fits_below)
                && flat_call(lim, value)
            {
                return true;
            }
            if chain.packed.is_some() {
                return chain.move_packed(lim, value, column, indent, prefix, suffix);
            }
            if let Some(method) = chain.argument_method(lim) {
                // With two links, splitting two arguments can cost the line that the shorter chain saves.
                if chain.links == 2 && sole_argument(arg).is_none() && indent + 4 + usize::from(method.width) < lim.max
                {
                    return false;
                }
                let fits = |start, depth| method.fits_argument(lim, start + prefix + 1, depth, suffix + 1);
                return !fits(column, indent) && fits(indent, indent + 4);
            }
        }
        if is_closure(arg)
            && let Some(body) = closure_tail(arg)
            && (body.kind() == NodeKind::Block || multiline_closure_body(lim, body))
            && let Some((head, _)) = flat_width(lim, value, value.range().start, body.range().start, None)
        {
            // Moving the binding cannot restore a callback header wider than the argument limit.
            return head + 3 > room
                && indent + head + 3 + suffix <= lim.max
                && closure_head(lim, arg).is_none_or(|header| usize::from(header.width) < lim.call);
        }
    }
    if value.kind() == NodeKind::Postfix
        && value.range().len() > room
        // The final try operator does not shorten a function name beside the binding.
        && let Some((call, _)) = before_tries(value)
        && let Some(open) = argument_break(lim, call, false)
        && let Some((head, _)) = flat_width(lim, value, value.range().start, open, None)
        && column + head + usize::from(method_call(value)) * suffix > lim.max
        && indent + head + suffix <= lim.max
        && !Shape::read(lim, value).is_some_and(|shape| {
            shape.split_at(lim, column, indent, suffix)
                && (shape.links == 1 || head > lim.call || !value.text().contains(&b'{') && shape.wraps(lim, indent))
        })
        // A free call stays beside the binding when its sole argument then takes one row and the call also breaks
        // after an opening parenthesis below the binding (`prefer_next_line` compares the row counts).
        && !(!method_call(call)
            && value.source().get(open - 1) == Some(&b'(')
            && call_open(call).is_some_and(|outer| {
                outer < open
                    && flat_width(lim, value, value.range().start, outer, None)
                        .is_some_and(|(width, _)| column + width + suffix <= lim.max)
                    && arguments_width(lim, call, outer).is_some_and(|width| width > lim.call)
            })
            && sole_argument(call).is_some_and(|arg| {
                let inner = chain_operand(arg);
                operand_width(lim, arg).is_some_and(|width| indent + width < lim.max)
                    && call_open(inner)
                        .and_then(|at| arguments_width(lim, inner, at))
                        .is_none_or(|width| width <= lim.call)
            }))
    {
        return true;
    }
    let Some(width) = operand_width(lim, value) else {
        return false;
    };
    if matches!(value.kind(), NodeKind::Binary | NodeKind::Range)
        && let Some(Element::Node(left)) = value.children().next()
    {
        // Moving a binding cannot flatten a call whose arguments already require separate lines.
        let operand = chain_operand(left);
        if operand.kind() == NodeKind::Postfix && !flat_call(lim, operand)
            || crate::binary::right_operand(value).is_some_and(|right| {
                let right = chain_operand(right);
                right.kind() == NodeKind::Postfix && multiline_call(lim, right)
                    || crate::macro_args::Shape::call(lim, right).is_some_and(|(_, shape)| shape.wraps_arguments)
            })
        {
            return false;
        }
        // A function receiver can stay flat even when the method and operator each need another line.
        if value.kind() == NodeKind::Binary
            && operand.kind() == NodeKind::Postfix
            && let Some(shape) = Shape::measure(lim, operand, false)
            && shape.receiver > lim.call
            && fits_below(shape.receiver)
            && function_open(shape.root).is_some()
            && !multiline_call(lim, shape.root)
            && shape.root.child_nodes().nth(2).is_some()
        {
            return true;
        }
        // An operator can start the next line. Keep the left operand intact if this saves two breaks.
        if indent + width + suffix > lim.max
            && operand_width(lim, left).is_some_and(|width| {
                // The left operand can use the last column before the cast or range operator moves.
                fits_below(width)
                    && (column + width > lim.max
                        || value.kind() != NodeKind::Range && crate::binary::operator(value) != Some(b"as"))
            })
            && (operand.kind() == NodeKind::Postfix
                && Shape::read(lim, operand).is_none_or(|shape| {
                    // The prefix stays with the receiver. A short receiver can share its first link.
                    !shape.wraps(lim, indent + suffix)
                        && (shape.links >= 3
                            || shape.links == 2
                                && shape.receiver > 4
                                && value.kind() == NodeKind::Binary
                                && crate::binary::operator(value) != Some(b"as")
                            || shape.receiver <= 4 && crate::binary::operator(value) == Some(b"as"))
                })
                || left.kind() == NodeKind::Binary
                    && !crate::binary::single_break(left)
                    && matches!(left.children().next(), Some(Element::Node(first)) if crate::binary::operator(first) == crate::binary::operator(left))
                    && crate::binary::operator(left) != crate::binary::operator(value))
        {
            return true;
        }
    }
    if indent + width + suffix > lim.max {
        // A singleton tuple contributes its comma after the element chooses a line.
        if indent + width + suffix == lim.max + 1
            && value.kind() == NodeKind::Postfix
            && let Some(Element::Node(callee)) = value.children().next()
            && free_callee(callee)
            && let Some(arg) = sole_argument(value)
        {
            return aggregate_fits(lim, arg, indent, true) == Some(true);
        }
        return false;
    }
    // A short receiver at the start of the new line counts only the printed tries.
    if value.kind() == NodeKind::Postfix
        && value.text().ends_with(b"?")
        && let Some((method, tries)) = before_tries(value)
        && width + 2 * tries > room
        && method_call(method)
        && sole_argument(method).is_none()
    {
        let reserve = if short_receiver(method).is_some() { 0 } else { 2 * tries };
        return inline_chain(
            lim,
            method,
            width + reserve,
            lim.max.saturating_sub(indent + suffix),
            true,
        );
    }
    if width <= room {
        return false;
    }
    if value.kind() == NodeKind::Postfix
        && let Some(arg) = sole_argument(value)
        && arg.kind() == NodeKind::Prefix
        && nested_argument(arg)
        && operand_width(lim, arg).is_some_and(|w| w > lim.call)
    {
        return false;
    }
    while value.kind() == NodeKind::Prefix {
        let Some(Element::Node(operand)) = value.children().last() else {
            return false;
        };
        value = operand;
    }
    if multiline_tuple(lim, value) {
        return false;
    }
    if let Some(fits) = aggregate_fits(lim, value, indent, false) {
        return fits;
    }
    if matches!(value.kind(), NodeKind::Literal | NodeKind::Path)
        || crate::binary::flat_value(lim, value)
        || value.kind() == NodeKind::Postfix
            && inline_chain(lim, value, width, lim.max.saturating_sub(indent + suffix), true)
    {
        return true;
    }
    if value.kind() == NodeKind::Postfix
        && method_call(value)
        && tall_arguments(lim, value)
        && !(value.text().contains(&b'|')
            && Shape::measure(lim, value, false).is_some_and(|s| s.links > 1)
            && last_argument(value).is_some_and(is_closure))
        && let Some(Element::Node(callee)) = value.children().next()
        && operand_width(lim, callee).is_some_and(|prefix| {
            prefix < lim.call && column + prefix < lim.max && width.saturating_sub(prefix + 2) <= lim.call
        })
    {
        return true;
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
                if let Some(arg) = sole_argument(value) {
                    if let Some(fits) = aggregate_fits(lim, arg, indent + 4, false) {
                        return fits;
                    }
                    if matches!(arg.kind(), NodeKind::Expression | NodeKind::Prefix)
                        && nested_argument(arg)
                        && operand_width(lim, arg).is_some_and(|w| w > lim.call)
                    {
                        return false;
                    }
                }
                return flat_call(lim, value);
            }
            _ => return false,
        }
    }
    // A repeat array is a pair, not a list. Below the binding it takes one row unless a record must break.
    if value.kind() == NodeKind::Aggregate
        && value.text().starts_with(b"[")
        && value
            .children()
            .any(|c| matches!(c, Element::Token(Kind::Punct(b';'), _)))
    {
        return !value
            .descendants()
            .any(|n| crate::layout::record_open(lim, n).is_some());
    }
    matches!(value.kind(), NodeKind::Path | NodeKind::Literal)
        || value.kind() == NodeKind::Expression && value.child_nodes().any(|n| n.kind() == NodeKind::Block)
        || value.kind() == NodeKind::Aggregate
            && (value.text().starts_with(b"(")
                || value.text().starts_with(b"[")
                    && operand_width(lim, value).is_some_and(|w| w <= lim.call + 2)
                    && !value.text().contains(&b'{'))
}

// The flat form has one space after an internal comma. Other grammatical forms use their existing layout owner.
fn flat_width(
    lim: crate::Limits,
    node: SyntaxNode<'_>,
    mark: usize,
    end: usize,
    last_dot: Option<usize>,
) -> Option<(usize, usize)> {
    measure_flat(lim, node, mark, end, last_dot, false)
}

// Child ranges are in source order. Skip subtrees that end before the token.
fn child_at(node: SyntaxNode<'_>, at: usize) -> Option<SyntaxNode<'_>> {
    match node.children().find(|child| match child {
        Element::Node(n) => n.range().end > at,
        Element::Token(_, r) => r.end > at,
    }) {
        Some(Element::Node(n)) => Some(n),
        _ => None,
    }
}

fn token_owner(mut node: SyntaxNode<'_>, at: usize) -> SyntaxNode<'_> {
    while let Some(child) = child_at(node, at) {
        node = child;
    }
    node
}

fn measure_flat(
    lim: crate::Limits,
    node: SyntaxNode<'_>,
    mark: usize,
    end: usize,
    last_dot: Option<usize>,
    closure: bool,
) -> Option<(usize, usize)> {
    measure(lim, node, mark, end, last_dot, closure, false)
}

/// The width of an operand on one row. An unsafe or async block with one expression and an empty closure body stay on
/// the row, as `rewrite_single_line_block` of rustfmt keeps them.
pub(super) fn condition_width(lim: crate::Limits, node: SyntaxNode<'_>) -> Option<usize> {
    let span = node.range();
    measure(lim, node, span.start, span.end, None, true, true).map(|(width, _)| width)
}

fn measure(
    lim: crate::Limits,
    node: SyntaxNode<'_>,
    mark: usize,
    end: usize,
    last_dot: Option<usize>,
    closure: bool,
    single_blocks: bool,
) -> Option<(usize, usize)> {
    let start = node.range().start;
    let source = node.text();
    let mut width = 0;
    let mut prefix = 0;
    let mut comma = false;
    let mut word = false;
    let mut parameters = false;
    let mut closed_pipe = false;
    // An argument list must fit every short conditional before any branch takes another line.
    let list = last_dot.is_none()
        && mark > start
        && end == node.range().end
        && matches!(node.kind(), NodeKind::Postfix | NodeKind::Aggregate)
        && matches!(source.get(mark - start - 1), Some(b'(' | b'['));
    let mut closure_blocks = 0;
    let mut inline_blocks = 0;
    let mut removed_groups = 0;
    let mut record = None;
    let mut previous = &[][..];
    let mut verbatim = false;
    let mut blocks = node.descendants().filter(|n| n.kind() == NodeKind::Block);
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
        // Outer attributes have their own lines above the receiver.
        if kind == Kind::Punct(b'#')
            && width == 0
            && last_dot.is_some()
            && let attribute = token_owner(node, range.start)
            && attribute.kind() == NodeKind::Attribute
        {
            while tokens.next_if(|(_, r)| r.end <= attribute.range().end).is_some() {}
            continue;
        }
        let arguments = list && range.start >= mark;
        if (kind == Kind::Punct(b'(') && source[range.end - start..].trim_ascii_start().starts_with(b"(")
            || removed_groups != 0 && kind == Kind::Punct(b')') && previous == b")")
            && let owner = token_owner(node, range.start)
            && owner.kind() == NodeKind::Aggregate
            && crate::layout::nested_group(owner).is_some()
        {
            if kind == Kind::Punct(b'(') {
                removed_groups += 1;
            } else {
                removed_groups -= 1;
            }
            continue;
        }
        // Measure associated bindings, tuple commas and trait bounds in both casts and method arguments.
        if kind == Kind::Punct(b'<')
            && (previous == b":" || word)
            && let group = token_owner(node, range.start)
            && group.kind() == NodeKind::Generics
            && group.range().end <= end
        {
            width += usize::from(crate::type_width::flat(lim, group, range.start)?);
            while tokens.next_if(|(_, r)| r.end <= group.range().end).is_some() {}
            if group.range().end <= mark {
                prefix = width;
            }
            previous = b">";
            word = false;
            continue;
        }
        if kind == Kind::Punct(b'!') {
            verbatim = crate::macro_args::is_stringify(previous);
        }
        if previous == b"!"
            && (matches!(kind, Kind::Punct(b'(' | b'['))
                || kind == Kind::Punct(b'{')
                    && (last_dot.is_some()
                        || function_open(node).is_some() && node.child_nodes().nth(2).is_some()
                        || arguments && source[mark - start - 1] == b'[' && {
                            let group = token_owner(node, range.start);
                            group.kind() == NodeKind::TokenTree && !group.text().contains(&b'\n')
                        }))
        {
            while groups.next_if(|g| g.range().start < range.start).is_some() {}
            let group = groups.next_if(|g| g.range().start == range.start && g.range().end <= end);
            let arguments = group
                .filter(|_| !verbatim && kind != Kind::Punct(b'{'))
                .and_then(|a0| crate::macro_args::Shape::read(lim, a0));
            // A wrapped macro after the last dot shares only its opening delimiter with the method.
            if last_dot.is_some_and(|at| range.start > at)
                && kind == Kind::Punct(b'(')
                && group.is_some_and(|g| g.range().len() > lim.call + 2)
                && arguments.as_ref().is_some_and(|s| s.wraps_arguments)
            {
                return Some((width + 1, prefix));
            }
            // A record pattern or an alternative inside the macro is not a block or closure here.
            if let (Some(group), Some(shape)) = (group, &arguments)
                && (group.text().contains(&b'|')
                    || group.text().contains(&b'{') && group.tokens().any(|(kind, _)| kind == Kind::Punct(b'{')))
            {
                width += shape.width;
                while tokens.next_if(|(_, r)| r.start < group.range().end).is_some() {}
                if group.range().end <= mark {
                    prefix = width;
                }
                previous = b")";
                word = false;
                continue;
            }
            // The renderer copies an unrecognized macro group. Count its spelling, including internal spaces.
            if let Some(group) = group
                && (verbatim
                    || kind == Kind::Punct(b'{')
                    || last_dot.is_some_and(|at| range.start < at)
                        && tokens.peek().is_some_and(|(k, _)| *k == Kind::Punct(b'{'))
                    || (!group.text().contains(&b'\n')
                        || last_dot.is_some_and(|at| range.start > at) && crate::macro_args::block_group(group))
                        && arguments.is_none())
            {
                let raw = group.text();
                if raw.contains(&b'\n') {
                    if range.start < last_dot? {
                        return Some((lim.max + 1, prefix));
                    }
                    // Only the first row shares the final method's line.
                    let first = crate::macro_args::rows(group).next()?.text;
                    let space = if raw[0] == b'{' {
                        1
                    } else {
                        let before = &source[..range.start - start];
                        before.len() - before.trim_ascii_end().len()
                    };
                    return Some((width + space + token_width(first)?, prefix));
                }
                width += token_width(raw)? + usize::from(raw[0] == b'{');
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
            && (range.start == start && node.kind() == NodeKind::Postfix
                || matches!(previous, b"unsafe" | b"async")
                    && source[..range.start - start].trim_ascii_end() == previous);
        if kind == Kind::Punct(b'{')
            && (last_dot.is_some_and(|at| range.start < at) || block_receiver || previous == b"|")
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
            let block = blocks.find(|n| n.range().start == range.start)?;
            width += b"{  }".len() + usize::from(word) + usize::from(single_tail_width(lim, block, false)?);
            let close = block.range().end;
            while tokens.next_if(|(_, r)| r.start < close).is_some() {}
            if close <= mark {
                prefix = width;
            }
            previous = b"}";
            word = false;
            continue;
        }
        let owner = matches!(kind, Kind::Punct(b'{' | b';')).then(|| token_owner(node, range.start));
        // Count the braces and spaces of a short block without measuring its argument list again.
        if kind == Kind::Punct(b'{')
            && matches!(previous, b"async" | b"move" | b"unsafe" | b"const" | b"try")
            && let Some(block) = owner.filter(|n| n.kind() == NodeKind::Block)
            && (last_dot.is_some()
                || previous == b"const"
                || single_blocks && matches!(previous, b"unsafe" | b"async" | b"move")
                || closure && source.contains(&b'|') && matches!(previous, b"async" | b"move" | b"unsafe")
                || arguments
                    && source[block.range().end - start..]
                        .trim_ascii_start()
                        .strip_prefix(b",")
                        .is_some_and(|rest| !rest.trim_ascii_start().starts_with(b")")))
            && block_tail(block).is_some_and(|tail| {
                matches!(
                    chain_operand(tail).kind(),
                    NodeKind::Literal | NodeKind::Path | NodeKind::Postfix
                ) || is_predicate(tail)
                    || crate::macro_args::Shape::call(lim, tail).is_some_and(|(_, shape)| !shape.wraps_arguments)
            })
        {
            inline_blocks += 1;
            width += 3;
            word = false;
            previous = b"{";
            continue;
        }
        if inline_blocks != 0 && kind == Kind::Punct(b'}') && record.is_none() && closure_blocks == 0 {
            inline_blocks -= 1;
            width += 2;
            if range.end <= mark {
                prefix = width;
            }
            word = false;
            previous = b"}";
            continue;
        }
        if kind == Kind::Punct(b'{')
            && let Some(dot) = last_dot
            && owner.is_some_and(is_match)
        {
            return Some((if range.start < dot { lim.max + 1 } else { width + 2 }, prefix));
        }
        if kind == Kind::Punct(b'{')
            && last_dot.is_some_and(|at| range.start < at)
            && owner.is_some_and(|n| match n.kind() {
                NodeKind::Block => {
                    n.range().start == range.start
                        && single_tail_width(lim, n, closed_pipe && range.start > mark).is_none()
                }
                NodeKind::Aggregate => range.start > mark && crate::layout::wide_fields(lim, n, range.end),
                _ => false,
            })
        {
            return Some((lim.max + 1, prefix));
        }
        if kind == Kind::LineComment(Doc::None)
            && last_dot.is_some_and(|last| range.start >= mark && range.start < last)
        {
            return Some((lim.max + 1, prefix));
        }
        if kind == Kind::Punct(b'{')
            && !closed_pipe
            && record.is_none()
            && let Some(aggregate) =
                owner.filter(|n| n.kind() == NodeKind::Aggregate || parameters && n.kind() == NodeKind::Pattern)
        {
            width += 3;
            record = Some((aggregate.range().end, width));
            word = false;
            previous = b"{";
            continue;
        }
        if let Some((close, fields)) = record
            && close == range.end
            && kind == Kind::Punct(b'}')
        {
            if width - fields > lim.record {
                let dot = last_dot?;
                if close <= dot {
                    return Some((lim.max + 1, prefix));
                }
                return sole_argument(node)
                    .filter(|arg| arg.range().end == close && (arg.kind() == NodeKind::Aggregate || is_closure(*arg)))
                    .map(|_| (fields - 1, prefix));
            }
            width += usize::from(width != fields) * 2;
            record = None;
            comma = false;
            previous = b"}";
            word = false;
            if close <= mark {
                prefix = width;
            }
            continue;
        }
        let columns = token_width(text)?;
        if text == b"if"
            && (arguments
                || last_dot.is_some()
                || comma
                || closure && (closed_pipe || closure_blocks != 0)
                || previous == b"(" && matches!(node.kind(), NodeKind::Binary | NodeKind::Aggregate)
                || crate::binary::arithmetic_or_bitwise(previous))
        {
            let branch = token_owner(node, range.start);
            if !is_if(branch) {
                return None;
            }
            let final_argument = last_dot.is_some_and(|dot| range.start > dot);
            let Some(tail) = crate::layout::short_if_width(lim, branch) else {
                // A multiline branch before a dot splits the chain. A final list can still break at its opening.
                return last_dot.filter(|&dot| range.start < dot).map(|_| (lim.max + 1, prefix));
            };
            // Count a comma inside the list. The receiver can move the entire list to a new line.
            if comma
                && !arguments
                && !final_argument
                && token_owner(node, range.start - previous.len()).kind() != NodeKind::Aggregate
            {
                // Before another dot, an overlong prefix already requires a split.
                return last_dot
                    .filter(|_| width + 2 + usize::from(tail) > lim.call)
                    .map(|_| (lim.max + 1, prefix));
            }
            width += usize::from(tail) + 2 * usize::from(comma);
            comma = false;
            while tokens.next_if(|(_, r)| r.end <= branch.range().end).is_some() {}
            closed_pipe = false;
            previous = b"}";
            word = false;
            continue;
        }
        if closure && closed_pipe && kind == Kind::Punct(b'{') {
            // Count the tail as it will print. Nested closures can lose several pairs of braces in the same pass.
            let block = blocks.find(|n| n.range().start == range.start)?;
            block_tail(block)?;
            closure_blocks += 1;
            closed_pipe = false;
            continue;
        }
        if closure_blocks != 0 && kind == Kind::Punct(b'}') {
            closure_blocks -= 1;
            continue;
        }
        if kind == Kind::Punct(b'{') && closed_pipe && range.start > mark {
            if last_dot.is_some_and(|dot| range.start < dot)
                && let Some(block) = blocks.find(|n| n.range().start == range.start)
                && let Some(tail) = single_tail_width(lim, block, true)
            {
                width += usize::from(tail);
                while tokens.next_if(|(_, r)| r.end <= block.range().end).is_some() {}
                closed_pipe = false;
                previous = b"}";
                word = false;
                continue;
            }
            // A following method starts after the block's closing line. A final closure needs only its header here.
            return Some((
                if range.start < last_dot? {
                    lim.max + 1
                } else {
                    width + 1
                },
                prefix,
            ));
        }
        closed_pipe = false;
        let next_word = is_word(kind);
        if comma && !matches!(kind, Kind::Punct(b')' | b']' | b'>')) {
            width += 2;
        } else if comma && kind == Kind::Punct(b')') {
            // A tuple with one element keeps its comma in expressions, patterns and types.
            let tuple = token_owner(node, range.start);
            if (tuple.kind() == NodeKind::Aggregate
                || parameters && matches!(tuple.kind(), NodeKind::Pattern | NodeKind::Type))
                && tuple.text().starts_with(b"(")
                && tuple.child_nodes().count() == 1
            {
                width += 1;
            }
        }
        comma = kind == Kind::Punct(b',');
        let closes_operand = matches!(previous, b")" | b"]" | b"?") || arguments && previous == b"}";
        let closure_prefix = matches!(previous, b"move" | b"async" | b"mut") || closure && previous == b"use";
        if next_word {
            width += columns + usize::from(word || closes_operand && text == b"as");
        } else {
            width += match kind {
                Kind::BlockComment(Doc::None) if matches!(previous, b"," | b"(" | b"[") => {
                    columns + usize::from(!tokens.peek().is_some_and(|(k, _)| *k == Kind::Punct(b')')))
                }
                Kind::Punct(b',') => 0,
                // A slice or tuple type keeps one space after `mut`, `const` or a lifetime.
                Kind::Punct(b'[' | b'(')
                    if matches!(previous, b"mut" | b"const")
                        || previous.len() > 1 && previous[0] == b'\'' && !previous.ends_with(b"'") =>
                {
                    2
                }
                Kind::Punct(p @ (b'&' | b'|'))
                    if !parameters
                        && !matches!(previous, b"" | b"(" | b"[" | b"," | b"&")
                        && !closure_prefix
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
                Kind::Punct(b'|') if matches!(previous, b"" | b"(" | b"," | b"&") || closure_prefix => {
                    parameters = true;
                    1 + usize::from(closure_prefix)
                }
                Kind::Punct(b'=' | b'!' | b'<' | b'>' | b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^')
                    if tokens
                        .next_if(|(k, r)| *k == Kind::Punct(b'=') && r.start == range.end)
                        .is_some() =>
                {
                    4
                }
                Kind::Punct(b'&' | b'*') if matches!(previous, b"as" | b"mut" | b"const") => 2,
                // A keyword that starts an operand leaves a prefix operator after one space.
                Kind::Punct(b'-' | b'*' | b'&' | b'!')
                    if matches!(
                        previous,
                        b"return" | b"break" | b"in" | b"if" | b"match" | b"while" | b"yield"
                    ) =>
                {
                    2
                }
                Kind::Punct(b'&' | b'*' | b'-') if !word && !closes_operand => 1,
                Kind::Punct(b'=') if source[..range.start - start].ends_with(b"..") => 1,
                Kind::Punct(b'=') => 3,
                Kind::Punct(b'+' | b'-' | b'*' | b'/' | b'%' | b'&' | b'|' | b'^') if word || closes_operand => 3,
                Kind::Punct(p @ (b'<' | b'>'))
                    if (word || closes_operand) && token_owner(node, range.start).kind() == NodeKind::Operator =>
                {
                    3 + usize::from(
                        tokens
                            .next_if(|(k, r)| *k == Kind::Punct(p) && r.start == range.end)
                            .is_some(),
                    )
                }
                Kind::Punct(b':')
                    if (parameters || record.is_some())
                        && previous != b":"
                        && !tokens.peek().is_some_and(|(k, _)| *k == Kind::Punct(b':')) =>
                {
                    2
                }
                Kind::Punct(b';')
                    if owner.is_some_and(|n| {
                        matches!(n.kind(), NodeKind::Aggregate | NodeKind::Type) && n.text().starts_with(b"[")
                    }) =>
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

/// Whether rustfmt can have written the source rows of a parsed macro call that starts at the column. Rustfmt breaks a
/// list, a chain or an operation only when it must. One that breaks although it fits proves another layout, and so
/// does one that passes its width on one row.
pub(super) fn possible_rows(
    lim: crate::Limits,
    call: SyntaxNode<'_>,
    style: crate::StyleEdition,
    column: Option<usize>,
) -> bool {
    // The first list is the macro call. Style 2021 lets a chain in it break beside the parenthesis.
    let mut in_place = style == crate::StyleEdition::E2021;
    // The flat measure has no width for a comment. A macro group that holds no expression keeps its rows when it moves.
    commented(call)
        || call.descendants().any(|node| {
            node.kind() == NodeKind::TokenTree && node.text().contains(&b'\n') && node.parse_expression().is_none()
        })
        || !column.is_some_and(|column| fits_row(lim, call, column, style))
            && call.descendants().all(|node| {
                if !node.text().contains(&b'\n') {
                    possible_row(lim, node, style)
                } else if let Some(open) = list_open(node) {
                    possible_list(lim, node, open, style, core::mem::take(&mut in_place))
                } else {
                    // Each operator starts a row.
                    !node.child_nodes().any(|op| {
                        op.kind() == NodeKind::Operator
                            && crate::binary::breakable(op.text())
                            && ends_row(node, op.range().end)
                    })
                }
            })
}

/// Whether the token that ends at the offset ends its source row.
fn ends_row(node: SyntaxNode<'_>, at: usize) -> bool {
    let rest = &node.source()[at..];
    rest[..rest.len() - rest.trim_ascii_start().len()].contains(&b'\n')
}

/// Whether the item takes one row that starts at the column. A sole array element must also fit one level deeper.
/// Rustfmt counts the bytes of some operands, so only an ASCII item has one width.
fn fits_row(lim: crate::Limits, item: SyntaxNode<'_>, column: usize, style: crate::StyleEdition) -> bool {
    item.text().is_ascii()
        && operand_width(lim, item).is_some_and(|width| column + width + 4 <= lim.max)
        && item.descendants().all(|n| possible_row(lim, n, style))
}

/// Whether a list, a chain, a record or a macro call can stay on one row at its own width limit.
fn possible_row(lim: crate::Limits, node: SyntaxNode<'_>, style: crate::StyleEdition) -> bool {
    // Style 2021 keeps a packed list on one row inside a macro (`wrap_items`).
    let packs = style == crate::StyleEdition::E2021;
    let wide = |open| {
        let items = || node.child_nodes().filter(|n| n.range().start >= open);
        items().nth(1).is_some()
            && arguments_width(lim, node, open).is_some_and(|width| width > lim.call)
            && !(packs && items().all(|n| short_argument(lim, n)))
    };
    !(list_open(node).is_some_and(wide)
        || node.kind() == NodeKind::Postfix
            && (wide_arguments(lim, node) || Shape::read(lim, node).is_some_and(|s| s.wraps(lim, 0)))
        || crate::layout::record_open(lim, node).is_some()
        || crate::macro_args::Shape::call(lim, node)
            .is_some_and(|(_, s)| s.wraps_arguments && !(packs && s.short_values)))
}

/// The end of the opening delimiter of a call, a tuple or an array.
fn list_open(node: SyntaxNode<'_>) -> Option<usize> {
    match node.kind() {
        NodeKind::Postfix if node.text().ends_with(b")") => {}
        NodeKind::Aggregate if !node.text().ends_with(b"}") && grouped_operand(node).is_none() => {}
        _ => return None,
    }
    node.children().find_map(|c| match c {
        Element::Token(Kind::Punct(b'(' | b'['), r) => Some(r.end),
        _ => None,
    })
}

/// Whether rustfmt can have broken the list where the source breaks it.
fn possible_list(
    lim: crate::Limits,
    list: SyntaxNode<'_>,
    open: usize,
    style: crate::StyleEdition,
    in_place: bool,
) -> bool {
    // Rustfmt measures the count of a repeated value from the first row.
    if list
        .children()
        .any(|c| matches!(c, Element::Token(Kind::Punct(b';'), _)))
    {
        return true;
    }
    let source = list.source();
    let breaks = |from: usize, to: usize| source[from..to].contains(&b'\n');
    // The first item decides whether the list is vertical. Its closing delimiter then starts a row too.
    let vertical = ends_row(list, open);
    let mut items = list.child_nodes().filter(|n| n.range().start >= open).peekable();
    let mut end = open;
    while let Some(item) = items.next() {
        let (first, range) = (end == open, item.range());
        let own = breaks(end, range.start);
        end = range.end;
        if own && !vertical {
            return false;
        }
        if !breaks(range.start, range.end) {
            continue;
        }
        if vertical {
            let row = source[..range.start]
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |n| n + 1);
            if own && fits_row(lim, item, range.start - row, style) {
                return false;
            }
            continue;
        }
        // Only the last item of a horizontal list takes more rows, and only a closure, a block or a sole item can
        // (`can_be_overflowed_expr`).
        let value = argument_value(item);
        let last = items.peek().is_none();
        if last && (is_closure(value) || block_like(value) || value.kind() == NodeKind::Literal) {
            continue;
        }
        if !last || !first {
            return false;
        }
        if short_callee(list) {
            continue;
        }
        // An operation cannot, and neither can a chain with a method on its own row (`force_one_line_chain`).
        if matches!(value.kind(), NodeKind::Binary | NodeKind::Range) {
            return false;
        }
        let mut link = value;
        while !in_place && let Some(receiver) = link.method_receiver() {
            let range = receiver.range();
            if ends_row(receiver, range.end) && !breaks(range.start, range.end) {
                return false;
            }
            link = receiver;
        }
    }
    end == open || vertical == breaks(end, list.range().end - 1)
}
