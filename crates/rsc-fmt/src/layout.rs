//! Single-file layout over the physical tokens and grammatical roles of the shared tree.

use alloc::{borrow::Cow, vec, vec::Vec};
use core::ops::Range;
use rsc_syntax::{Children, Element, Kind, NodeKind, SyntaxNode, SyntaxTree};

use crate::Options;
use crate::imports::Import;

type LayoutResult<T> = Result<T, Range<usize>>;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Body {
    Block,
    Fields,
    Match,
    Record,
    Function,
    Array,
}

enum Role<'s> {
    Word,
    Punct(u8),
    OpenPipe,
    ClosePipe,
    CallOpen,
    CallComma,
    CallClose,
    RecordOpen(bool),
    RecordComma,
    RecordClose,
    ParametersOpen(usize),
    ParametersComma,
    ParametersClose,
    ArrayOpen,
    ArrayComma,
    ArrayClose,
    RepeatSeparator(bool),
    WhereStart,
    WhereComma,
    WhereEnd,
    ListComma(bool),
    ArmComma,
    Prefix,
    Infix,
    Postfix,
    Range,
    Generic,
    Brace(Body),
    Attribute,
    Macro(SyntaxNode<'s>, bool),
    ProtectedItem,
    Import(Import<'s>),
    Comment,
}

struct Part<'s> {
    text: &'s [u8],
    range: Range<usize>,
    role: Role<'s>,
}

struct Frame<'s> {
    node: SyntaxNode<'s>,
    children: Children<'s>,
    body: Body,
    saw_pipe: bool,
    saw_comma: bool,
    wrapped: bool,
}

impl<'s> Frame<'s> {
    fn new(node: SyntaxNode<'s>, body: Body, wrapped: bool) -> Self {
        Self {
            node,
            children: node.children(),
            body,
            saw_pipe: false,
            saw_comma: false,
            wrapped,
        }
    }
}

struct Parts<'s> {
    source: &'s [u8],
    style: crate::StyleEdition,
    stack: Vec<Frame<'s>>,
}

impl<'s> Parts<'s> {
    /// Each visit consumes a child or closes its owner. The stack holds only active ancestors.
    fn read(&mut self) -> LayoutResult<Option<Part<'s>>> {
        while let Some(frame) = self.stack.last_mut() {
            let parent = frame.node.kind();
            match frame.children.next() {
                Some(Element::Node(node)) => {
                    let role = match node.kind() {
                        NodeKind::Statement if node.text() == b";" => continue,
                        NodeKind::Item
                            if node.children().any(|c| {
                                matches!(c, Element::Node(n)
                            if n.kind() == NodeKind::Attribute && item_skip(n.text()))
                            }) =>
                        {
                            Some(Role::ProtectedItem)
                        }
                        NodeKind::Item if let Some(import) = Import::read(node, self.source, self.style) => {
                            Some(Role::Import(import?))
                        }
                        NodeKind::Item if item_head(node, self.source) == b"macro_rules" => Some(Role::ProtectedItem),
                        NodeKind::Attribute => Some(Role::Attribute),
                        NodeKind::TokenTree => Some(Role::Macro(node, parent == NodeKind::Item)),
                        NodeKind::Operator => Some(match parent {
                            NodeKind::Prefix => Role::Prefix,
                            NodeKind::Range => Role::Range,
                            NodeKind::Postfix => Role::Postfix,
                            _ => Role::Infix,
                        }),
                        _ => None,
                    };
                    if let Some(role) = role {
                        return Ok(Some(Part {
                            role,
                            text: node.text(),
                            range: node.range(),
                        }));
                    }
                    let body = if node.kind() == NodeKind::Item {
                        match item_head(node, self.source) {
                            b"struct" | b"enum" | b"union" => Body::Fields,
                            _ if node.children().any(|c| {
                                matches!(c, Element::Token(Kind::Keyword, span)
                                if &self.source[span.clone()] == b"fn")
                            }) =>
                            {
                                Body::Function
                            }
                            _ => Body::Block,
                        }
                    } else if matches!(node.kind(), NodeKind::Pattern | NodeKind::Aggregate)
                        && node.text().starts_with(b"[")
                    {
                        Body::Array
                    } else if matches!(node.kind(), NodeKind::Pattern | NodeKind::Aggregate)
                        && node
                            .children()
                            .any(|e| matches!(e, Element::Token(Kind::Punct(b'{'), _)))
                    {
                        Body::Record
                    } else if node.kind() == NodeKind::Field
                        && node
                            .children()
                            .any(|e| matches!(e, Element::Token(Kind::Punct(b'{'), _)))
                    {
                        Body::Fields
                    } else if node.kind() == NodeKind::Expression && item_head(node, self.source) == b"match" {
                        Body::Match
                    } else {
                        Body::Block
                    };
                    let wrapped = parent == NodeKind::Postfix
                        && node.range().start == frame.node.range().start
                        && match node.kind() {
                            NodeKind::Literal => node.text().ends_with(b"."),
                            NodeKind::Expression => node
                                .children()
                                .any(|c| matches!(c, Element::Token(Kind::Punct(b'|'), _))),
                            _ => false,
                        };
                    self.stack.push(Frame::new(node, body, wrapped));
                    if wrapped {
                        let start = node.range().start;
                        return Ok(Some(Part {
                            text: b"(",
                            range: start..start,
                            role: Role::Punct(b'('),
                        }));
                    }
                }
                Some(Element::Token(kind, range)) => {
                    if kind == Kind::Punct(b'.') && parent == NodeKind::Pattern {
                        let bytes = &self.source[range.start..frame.node.range().end];
                        if bytes.starts_with(b"..") {
                            let len = if bytes.starts_with(b"..=") || bytes.starts_with(b"...") {
                                3
                            } else {
                                2
                            };
                            for &b in &bytes[1..len] {
                                if !matches!(frame.children.next(), Some(Element::Token(Kind::Punct(c), _)) if c == b) {
                                    return Err(range);
                                }
                            }
                            return Ok(Some(Part {
                                text: &bytes[..len],
                                range: range.start..range.start + len,
                                role: Role::Range,
                            }));
                        }
                    }
                    let role = match kind {
                        Kind::Whitespace | Kind::Bom => continue,
                        Kind::Punct(b'{' | b'}') if parent == NodeKind::Block => Role::Brace(Body::Block),
                        Kind::Punct(b'{' | b'}')
                            if parent == NodeKind::Item
                                || parent == NodeKind::Field && frame.body == Body::Fields
                                || parent == NodeKind::Expression && frame.body == Body::Match =>
                        {
                            Role::Brace(frame.body)
                        }
                        Kind::Keyword if parent == NodeKind::Where && &self.source[range.clone()] == b"where" => {
                            Role::WhereStart
                        }
                        Kind::Punct(b'[') if frame.body == Body::Array => Role::ArrayOpen,
                        Kind::Punct(b',') if frame.body == Body::Array => Role::ArrayComma,
                        Kind::Punct(b']') if frame.body == Body::Array => Role::ArrayClose,
                        Kind::Punct(b';') if frame.body == Body::Array || parent == NodeKind::Type => {
                            Role::RepeatSeparator(frame.body == Body::Array)
                        }
                        Kind::Punct(b'(') if frame.body == Body::Function => {
                            Role::ParametersOpen(signature_suffix(frame.node))
                        }
                        Kind::Punct(b',') if frame.body == Body::Function => Role::ParametersComma,
                        Kind::Punct(b')') if frame.body == Body::Function => Role::ParametersClose,
                        Kind::Punct(b'{') if frame.body == Body::Record => {
                            Role::RecordOpen(frame.node.descendants().any(|n| n.kind() == NodeKind::Block))
                        }
                        Kind::Punct(b'}') if frame.body == Body::Record => Role::RecordClose,
                        Kind::Punct(b',') if frame.body == Body::Record => Role::RecordComma,
                        Kind::Punct(b'(') if parent == NodeKind::Postfix => Role::CallOpen,
                        Kind::Punct(b',') if parent == NodeKind::Postfix => Role::CallComma,
                        Kind::Punct(b',') if parent == NodeKind::Field && frame.body != Body::Fields => {
                            Role::ListComma(false)
                        }
                        Kind::Punct(b')') if parent == NodeKind::Postfix => Role::CallClose,
                        Kind::Punct(b',') if parent == NodeKind::Where => Role::WhereComma,
                        Kind::Punct(b',') if parent == NodeKind::Expression && frame.body == Body::Match => {
                            Role::ArmComma
                        }
                        Kind::Punct(b',')
                            if matches!(
                                parent,
                                NodeKind::Aggregate
                                    | NodeKind::Pattern
                                    | NodeKind::Type
                                    | NodeKind::Postfix
                                    | NodeKind::Generics
                                    | NodeKind::Item
                            ) =>
                        {
                            let first = !core::mem::replace(&mut frame.saw_comma, true);
                            let tuple = first
                                && matches!(parent, NodeKind::Aggregate | NodeKind::Pattern | NodeKind::Type)
                                && frame.node.text().starts_with(b"(");
                            if parent == NodeKind::Item
                                && frame.body == Body::Fields
                                && !frame.node.text().ends_with(b";")
                            {
                                Role::Punct(b',')
                            } else {
                                Role::ListComma(tuple)
                            }
                        }
                        Kind::Punct(b'+')
                            if matches!(parent, NodeKind::Where | NodeKind::Type | NodeKind::Generics) =>
                        {
                            Role::Infix
                        }
                        Kind::Punct(b'<' | b'>') if parent == NodeKind::Generics => Role::Generic,
                        Kind::Punct(b'|') if parent == NodeKind::Expression => {
                            if core::mem::replace(&mut frame.saw_pipe, true) {
                                Role::ClosePipe
                            } else {
                                Role::OpenPipe
                            }
                        }
                        Kind::Punct(b'_') => Role::Word,
                        Kind::Punct(byte) => Role::Punct(byte),
                        Kind::LineComment(_) | Kind::BlockComment(_) | Kind::Shebang => Role::Comment,
                        Kind::Frontmatter | Kind::Invalid => return Err(range),
                        _ => Role::Word,
                    };
                    return Ok(Some(Part {
                        role,
                        text: &self.source[range.clone()],
                        range,
                    }));
                }
                None => {
                    let end = frame.node.range().end;
                    let wrapped = frame.wrapped;
                    let terminator = parent == NodeKind::Statement
                        && !frame.node.text().ends_with(b";")
                        && frame.node.children().any(|e| {
                            matches!(e, Element::Node(expr) if expr.kind() == NodeKind::Expression
                            && matches!(item_head(expr,self.source), b"return" | b"break" | b"continue"))
                        });
                    self.stack.pop();
                    if terminator {
                        return Ok(Some(Part {
                            text: b";",
                            range: end..end,
                            role: Role::Punct(b';'),
                        }));
                    }
                    if parent == NodeKind::Where {
                        return Ok(Some(Part {
                            text: b"",
                            range: end..end,
                            role: Role::WhereEnd,
                        }));
                    }
                    if wrapped {
                        return Ok(Some(Part {
                            text: b")",
                            range: end..end,
                            role: Role::Punct(b')'),
                        }));
                    }
                }
            }
        }
        Ok(None)
    }
}

fn signature_suffix(node: SyntaxNode<'_>) -> usize {
    let mut terminator = if node.text().ends_with(b";") { 1 } else { 2 };
    let mut width = 0;
    for child in node.children() {
        if let Element::Node(n) = child {
            match n.kind() {
                NodeKind::Type => width = 4 + n.text().len(),
                NodeKind::Where => terminator = 0,
                _ => {}
            }
        }
    }
    width + terminator
}

fn item_head<'s>(node: SyntaxNode<'s>, source: &'s [u8]) -> &'s [u8] {
    node.children()
        .find_map(|c| match c {
            Element::Token(Kind::Ident | Kind::Keyword, range) => Some(&source[range]),
            _ => None,
        })
        .unwrap_or_default()
}

pub(super) fn file<'s>(tree: &'s SyntaxTree<'_>, options: Options) -> LayoutResult<Cow<'s, [u8]>> {
    let source = tree.source();
    let root = tree.root();
    if root
        .children()
        .any(|c| matches!(c, Element::Node(n) if n.kind() == NodeKind::Attribute && file_skip(n.text())))
    {
        return Ok(Cow::Borrowed(source));
    }
    let mut parts = Parts {
        source,
        style: options.style_edition,
        stack: vec![Frame::new(root, Body::Block, false)],
    };
    render(source, &mut parts, options)
}

fn file_skip(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .copied()
        .filter(|b| !b.is_ascii_whitespace())
        .eq(b"#![rustfmt::skip]".iter().copied())
}

fn item_skip(bytes: &[u8]) -> bool {
    file_skip(bytes)
        || bytes
            .iter()
            .copied()
            .filter(|b| !b.is_ascii_whitespace())
            .eq(b"#[rustfmt::skip]".iter().copied())
}

struct Lines {
    bytes: Vec<u8>,
    start: usize,
    depth: usize,
}

impl Lines {
    fn new() -> Self {
        Self {
            bytes: Vec::new(),
            start: 0,
            depth: 0,
        }
    }

    fn at_start(&self) -> bool {
        self.start == self.bytes.len()
    }

    fn space(&mut self) {
        if !self.at_start() && self.bytes.last() != Some(&b' ') {
            self.bytes.push(b' ');
        }
    }

    fn line(&mut self) {
        if !self.at_start() {
            self.bytes.push(b'\n');
            self.start = self.bytes.len();
        }
    }

    fn write(&mut self, text: &[u8]) {
        if self.at_start() {
            self.bytes.resize(self.bytes.len() + self.depth * 4, b' ');
        }
        self.bytes.extend_from_slice(text);
        if let Some(last) = text.iter().rposition(|&b| b == b'\n') {
            self.start = self.bytes.len() - (text.len() - last - 1);
        }
    }
}

fn blank_line(gap: &[u8]) -> bool {
    gap.iter().filter(|&&b| b == b'\n').take(2).count() == 2
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListKind {
    Arguments,
    Record,
    Parameters(usize),
    Array,
    Repeat,
}

struct List {
    kind: ListKind,
    vertical: bool,
    start: usize,
    commas: Vec<usize>,
    chain: Option<usize>,
}

impl List {
    /// Compare the emitted width with the width available after punctuation and indentation.
    fn close(self, lines: &mut Lines, next: Option<&Part<'_>>) {
        let end = lines.bytes.len();
        if self.kind == ListKind::Repeat {
            lines.write(b"]");
            return;
        }
        let record = self.kind == ListKind::Record;
        if self.vertical {
            if !lines.at_start() && !lines.bytes[self.start..].trim_ascii_start().starts_with(b"..") {
                lines.write(b",");
            }
            lines.line();
            lines.depth -= 1;
            lines.write(b"}");
            return;
        }
        let suffix = match self.kind {
            ListKind::Parameters(width) => width,
            _ => usize::from(next.is_some_and(|p| p.text == b";")),
        };
        let jump = lines.bytes[lines.start..].trim_ascii_start().starts_with(b"return ");
        let chain = self.kind == ListKind::Arguments
            && self.commas.is_empty()
            && self
                .chain
                .is_some_and(|at| at >= lines.start && at - self.start <= 60 && at - lines.start + 2 <= 100);
        let columns = end - lines.start + 1 + suffix + usize::from(jump && suffix != 0 && !chain);
        let size = end - self.start;
        let full = columns + usize::from(record) > 100
            || if record {
                size.saturating_sub(1) > 18
            } else {
                matches!(self.kind, ListKind::Arguments | ListKind::Array) && !self.commas.is_empty() && size > 60
            };
        let vertical = self.start >= lines.start && end > self.start && full;
        if vertical {
            let fields = lines.bytes.split_off(self.start);
            lines.line();
            lines.depth += 1;
            let ends = self
                .commas
                .iter()
                .map(|n| n - self.start)
                .chain(core::iter::once(fields.len()));
            let mut from = 0;
            let packed = self.kind == ListKind::Array
                && ends.clone().all(|to| {
                    let item = fields[from..to].trim_ascii_start();
                    from = to + 1;
                    item.len() <= 10 && item.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
                });
            from = 0;
            for to in ends {
                let field = fields[from..to].trim_ascii_start();
                if packed && !lines.at_start() {
                    if lines.bytes.len() - lines.start + field.len() + 2 > 100 {
                        lines.line();
                    } else {
                        lines.space();
                    }
                }
                lines.write(field);
                if !(chain || record && field.starts_with(b"..")) {
                    lines.write(b",");
                }
                if !packed {
                    lines.line();
                }
                from = to + 1;
            }
            lines.line();
            lines.depth -= 1;
        } else if record && end > self.start {
            lines.space();
        }
        lines.write(match self.kind {
            ListKind::Record => b"}",
            ListKind::Array => b"]",
            _ => b")",
        });
    }
}

fn render<'s>(source: &'s [u8], parts: &mut Parts<'s>, options: Options) -> LayoutResult<Cow<'s, [u8]>> {
    let mut lines = Lines::new();
    let mut bodies = Vec::new();
    let mut lists: Vec<List> = Vec::new();
    let mut previous: Option<Part<'_>> = None;
    let mut current = parts.read()?;
    while let Some(mut part) = current {
        let mut next = parts.read()?;
        let gap = previous
            .as_ref()
            .map_or(&[][..], |p| &source[p.range.end..part.range.start]);
        if lines.at_start() && !lines.bytes.is_empty() && blank_line(gap) {
            lines.bytes.push(b'\n');
            lines.start = lines.bytes.len();
        }
        match part.role {
            Role::RepeatSeparator(array) => {
                if array {
                    lists.last_mut().ok_or_else(|| part.range.clone())?.kind = ListKind::Repeat;
                }
                lines.write(b";");
                lines.space();
            }
            Role::CallOpen | Role::RecordOpen(_) | Role::ParametersOpen(_) | Role::ArrayOpen => {
                let record = matches!(part.role, Role::RecordOpen(_));
                let vertical = matches!(part.role, Role::RecordOpen(true));
                if record {
                    lines.space();
                }
                lines.write(match part.role {
                    Role::ArrayOpen => b"[",
                    Role::RecordOpen(_) => b"{",
                    _ => b"(",
                });
                let kind = match part.role {
                    Role::RecordOpen(_) => ListKind::Record,
                    Role::ParametersOpen(suffix) => ListKind::Parameters(suffix),
                    Role::ArrayOpen => ListKind::Array,
                    _ => ListKind::Arguments,
                };
                lists.push(List {
                    kind,
                    vertical,
                    start: lines.bytes.len(),
                    commas: Vec::new(),
                    chain: None,
                });
                if vertical {
                    lines.depth += 1;
                    lines.line();
                } else if record && !next.as_ref().is_some_and(|p| matches!(p.role, Role::RecordClose)) {
                    lines.space();
                }
            }
            Role::CallComma | Role::RecordComma | Role::ParametersComma | Role::ArrayComma => {
                if !next.as_ref().is_some_and(|p| {
                    matches!(
                        p.role,
                        Role::CallClose | Role::RecordClose | Role::ParametersClose | Role::ArrayClose
                    )
                }) {
                    let call = lists.last_mut().ok_or_else(|| part.range.clone())?;
                    if call.vertical {
                        lines.write(b",");
                        lines.line();
                        call.start = lines.bytes.len();
                    } else {
                        call.commas.push(lines.bytes.len());
                        lines.write(b",");
                        lines.space();
                    }
                }
            }
            Role::CallClose | Role::RecordClose | Role::ParametersClose | Role::ArrayClose => {
                lists
                    .pop()
                    .ok_or_else(|| part.range.clone())?
                    .close(&mut lines, next.as_ref());
            }
            Role::Import(_) => {
                let mut group = Vec::new();
                while let Role::Import(import) = part.role {
                    group.push(import);
                    part.role = Role::ProtectedItem;
                    if !next.as_ref().is_some_and(|p| {
                        matches!(p.role, Role::Import(_)) && !blank_line(&source[part.range.end..p.range.start])
                    }) {
                        break;
                    }
                    part = next.take().expect("the following part is an import");
                    next = parts.read()?;
                }
                group.sort_by(|a, b| a.order(b, options.style_edition));
                lines.line();
                for import in group {
                    import.write(&mut lines.bytes, lines.depth);
                }
                lines.start = lines.bytes.len();
            }
            Role::Brace(body) if part.text == b"{" => {
                lines.space();
                lines.write(b"{");
                if next.as_ref().is_some_and(|n| n.text == b"}") {
                    if previous.as_ref().is_some_and(|p| matches!(p.role, Role::WhereEnd)) {
                        lines.line();
                    }
                    lines.write(b"}");
                    part = next.take().expect("closing brace");
                    next = parts.read()?;
                    if next_is_item(next.as_ref()) {
                        lines.line();
                    }
                } else {
                    bodies.push(body);
                    lines.depth += 1;
                    lines.line();
                }
            }
            Role::Brace(_) if part.text == b"}" => {
                let body = bodies.pop();
                if matches!(body, Some(Body::Fields | Body::Match))
                    && previous.as_ref().is_some_and(|p| {
                        !matches!(p.role, Role::Comment | Role::Attribute)
                            && !matches!(p.text, b"," | b"{")
                            && (body != Some(Body::Match) || p.text != b"}")
                    })
                {
                    lines.write(b",");
                }
                lines.line();
                lines.depth = lines.depth.checked_sub(1).ok_or_else(|| part.range.clone())?;
                lines.write(b"}");
                let last_variant =
                    bodies.last() == Some(&Body::Fields) && next.as_ref().is_some_and(|p| p.text == b"}");
                if !last_variant && next_is_item(next.as_ref()) {
                    lines.line();
                }
            }
            _ => {
                if matches!(part.role, Role::Postfix)
                    && part.text == b"."
                    && let Some(call) = lists.last_mut()
                {
                    call.chain.get_or_insert(lines.bytes.len());
                }
                let pair = next
                    .as_ref()
                    .filter(|p| part.range.end == p.range.start && matches!(p.role, Role::Punct(_)));
                match (part.text, pair.map(|p| p.text)) {
                    (b":", Some(b":")) | (b"-", Some(b">")) | (b"=", Some(b">")) => {
                        let spaced = part.text != b":";
                        let second = next.take().expect("second punctuation token");
                        if spaced {
                            lines.space();
                        }
                        lines.write(&source[part.range.start..second.range.end]);
                        if spaced {
                            lines.space();
                        }
                        part = second;
                        next = parts.read()?;
                    }
                    _ => write_part(&mut lines, &part, previous.as_ref(), next.as_ref(), &bodies)?,
                }
            }
        }
        if lists.is_empty() && lines.bytes.len() - lines.start > 100 {
            return Err(part.range);
        }
        previous = Some(part);
        current = next;
    }
    lines.line();
    if lines.bytes.is_empty() {
        lines.bytes.push(b'\n');
    }
    Ok(if lines.bytes == source {
        Cow::Borrowed(source)
    } else {
        Cow::Owned(lines.bytes)
    })
}

fn next_is_item(next: Option<&Part<'_>>) -> bool {
    next.is_some_and(|p| {
        !matches!(p.role, Role::Generic | Role::Infix | Role::Postfix | Role::RecordClose)
            && !matches!(p.text, b";" | b"," | b"." | b"?" | b")" | b"]" | b"else")
    })
}

fn write_part(
    lines: &mut Lines,
    part: &Part<'_>,
    previous: Option<&Part<'_>>,
    next: Option<&Part<'_>>,
    bodies: &[Body],
) -> LayoutResult<()> {
    let prior = previous.map_or(&[][..], |p| p.text);
    match part.role {
        Role::Macro(node, item) => {
            if part.text.starts_with(b"{") {
                lines.space();
            }
            let bytes = macro_arguments(node);
            lines.write(&bytes);
            if item && next.is_none_or(|p| p.text != b";") {
                lines.line();
            }
        }
        Role::ProtectedItem => {
            lines.write(part.text);
            lines.line();
        }
        Role::Attribute => {
            if !part.text.starts_with(b"#[")
                && !part.text.starts_with(b"#![")
                && !part.text.starts_with(b"//")
                && !part.text.starts_with(b"/*")
            {
                return Err(part.range.clone());
            }
            if part.text.windows(4).any(|w| w == b"skip") {
                return Err(part.range.clone());
            }
            lines.write(part.text);
            lines.line();
        }
        Role::Comment => {
            if !lines.at_start() {
                lines.space();
            }
            lines.write(part.text.trim_ascii_end());
            lines.line();
        }
        Role::RepeatSeparator(_) => return Err(part.range.clone()),
        Role::WhereStart => {
            lines.line();
            lines.write(b"where");
            lines.line();
            lines.depth += 1;
        }
        Role::WhereComma => {
            if !next.is_some_and(|p| matches!(p.role, Role::WhereEnd)) {
                lines.write(b",");
                lines.line();
            }
        }
        Role::WhereEnd => {
            if previous.is_none_or(|p| matches!(p.role, Role::WhereStart | Role::Comment)) {
                return Err(part.range.clone());
            }
            if !next.is_some_and(|p| p.text == b";") {
                lines.write(b",");
                lines.line();
            }
            lines.depth = lines.depth.checked_sub(1).ok_or_else(|| part.range.clone())?;
        }
        Role::ArmComma => {
            lines.write(b",");
            lines.line();
        }
        Role::OpenPipe => {
            if previous.is_some_and(|p| matches!(p.role, Role::Word)) {
                lines.space();
            }
            lines.write(b"|");
        }
        Role::ClosePipe => {
            lines.write(b"|");
            lines.space();
        }
        Role::Generic | Role::Postfix => {
            if part.text == b"."
                && previous
                    .is_some_and(|p| p.range.end < part.range.start && p.text.last().is_some_and(u8::is_ascii_digit))
                && next.is_some_and(|p| p.text.first().is_some_and(u8::is_ascii_digit))
            {
                lines.space();
            }
            lines.write(part.text);
        }
        Role::Range => {
            if prior.ends_with(b".") {
                lines.space();
            }
            lines.write(part.text);
        }
        Role::Prefix => {
            if previous.is_some_and(|p| matches!(p.role, Role::Word)) {
                lines.space();
            }
            lines.write(part.text);
            if part.text.last().is_some_and(u8::is_ascii_alphabetic) {
                lines.space();
            }
        }
        Role::Infix => {
            lines.space();
            lines.write(part.text);
            lines.space();
        }
        Role::Punct(b';') => {
            lines.write(b";");
            lines.line();
        }
        Role::Punct(b',') | Role::ListComma(_) => {
            if !next.is_some_and(|n| matches!(n.text, b")" | b"]" | b">")) {
                lines.write(b",");
                if matches!(part.role, Role::Punct(_)) && bodies.last() == Some(&Body::Fields) {
                    lines.line();
                } else if !next.is_some_and(|n| n.text == b"}") {
                    lines.space();
                }
            } else {
                match part.role {
                    Role::ListComma(true) => lines.write(b","),
                    Role::ListComma(false) => {}
                    _ => return Err(part.range.clone()),
                }
            }
        }
        Role::Punct(b':') => {
            lines.write(b":");
            lines.space();
        }
        Role::Punct(b'=') => {
            lines.space();
            lines.write(b"=");
            lines.space();
        }
        Role::Punct(b'&' | b'*') => {
            if matches!(prior, b"let" | b"return" | b"mut" | b"const") {
                lines.space();
            }
            lines.write(part.text);
        }
        Role::Punct(b'{') | Role::Punct(b'}') => return Err(part.range.clone()),
        Role::Punct(_) => lines.write(part.text),
        Role::Word => {
            if matches!(part.text, b"where" | b"macro_rules") {
                return Err(part.range.clone());
            }
            if previous.is_some_and(|p| matches!(p.role, Role::Word) || matches!(p.text, b")" | b"]" | b"}" | b">")) {
                lines.space();
            }
            lines.write(part.text);
            if part.text == b"extern" && next.is_some_and(|p| matches!(p.text, b"fn" | b"{")) {
                lines.write(b" \"C\"");
            }
        }
        Role::CallOpen
        | Role::CallComma
        | Role::CallClose
        | Role::RecordOpen(_)
        | Role::RecordComma
        | Role::RecordClose
        | Role::ParametersOpen(_)
        | Role::ParametersComma
        | Role::ParametersClose
        | Role::ArrayOpen
        | Role::ArrayComma
        | Role::ArrayClose
        | Role::Brace(_)
        | Role::Import(_) => return Err(part.range.clone()),
    }
    Ok(())
}

/// Only isolated names and literals can move here. A macro can observe adjacent punctuation.
fn macro_arguments(node: SyntaxNode<'_>) -> Cow<'_, [u8]> {
    let text = node.text();
    let mut tokens = node
        .children()
        .filter(|e| !matches!(e, Element::Token(Kind::Whitespace, _)));
    let Some(Element::Token(Kind::Punct(open @ (b'(' | b'[')), _)) = tokens.next() else {
        return Cow::Borrowed(text);
    };
    let close = if open == b'(' { b')' } else { b']' };
    let offset = node.range().start;
    let mut out = vec![open];
    let mut expect_value = true;
    for token in tokens {
        match token {
            Element::Token(Kind::Punct(b), _) if b == close => {
                out.push(close);
                return if out == text {
                    Cow::Borrowed(text)
                } else {
                    Cow::Owned(out)
                };
            }
            Element::Token(Kind::Punct(b','), _) if !expect_value => {
                out.push(b',');
                expect_value = true;
            }
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Literal(_), range) if expect_value => {
                if out.last() == Some(&b',') {
                    out.push(b' ');
                }
                out.extend_from_slice(&text[range.start - offset..range.end - offset]);
                expect_value = false;
            }
            _ => return Cow::Borrowed(text),
        }
    }
    Cow::Borrowed(text)
}
