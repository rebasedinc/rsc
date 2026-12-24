//! Read direct attributes, conditional payloads and top-level arguments from the shared tree.

use rsc_syntax::{Doc, Element, Kind, Literal, NodeKind, SyntaxNode};

pub(super) fn trivia(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Whitespace
            | Kind::Bom
            | Kind::Shebang
            | Kind::Frontmatter
            | Kind::LineComment(Doc::None)
            | Kind::BlockComment(Doc::None)
    )
}

#[derive(Clone, Copy)]
enum Part<'a> {
    Text(&'a [u8]),
    Colon(usize),
    String,
    Node(SyntaxNode<'a>),
}

fn parts<'a>(node: SyntaxNode<'a>, source: &'a [u8]) -> impl Iterator<Item = Part<'a>> {
    node.children().filter_map(move |element| match element {
        Element::Node(n) => Some(Part::Node(n)),
        Element::Token(k, _) if trivia(k) => None,
        Element::Token(k, range) => {
            let start = range.start;
            let bytes = &source[range];
            if matches!(k, Kind::Literal(Literal::Str | Literal::RawStr))
                && bytes
                    .iter()
                    .rposition(|&b| b == b'"')
                    .is_some_and(|last| bytes[last + 1..].iter().all(|&b| b == b'#'))
            {
                Some(Part::String)
            } else if bytes == b":" {
                Some(Part::Colon(start))
            } else if k == Kind::RawIdent {
                Some(Part::Text(bytes.strip_prefix(b"r#").unwrap_or(bytes)))
            } else {
                Some(Part::Text(bytes))
            }
        }
    })
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum LintTarget<'a> {
    Warnings,
    Clippy(&'a str),
    /// A lint or a group of rustc.
    Rustc(&'a str),
}

impl<'a> LintTarget<'a> {
    /// The target of a rule or a group by its name in the catalog.
    pub(super) fn named(name: &'a str) -> Self {
        name.strip_prefix("clippy::").map_or(Self::Rustc(name), Self::Clippy)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Arguments {
    pub reason: bool,
    pub native_target: bool,
    pub unsupported: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Attribute<'a> {
    pub name: &'a [u8],
    pub inner: bool,
    pub conditional: bool,
    start: usize,
    end: usize,
    args: SyntaxNode<'a>,
}

// Keep the path and the source bounds independent of the argument list.
#[derive(Clone, Copy)]
pub(super) struct Meta<'a> {
    pub name: &'a [u8],
    pub inner: bool,
    pub conditional: bool,
    start: usize,
    end: usize,
    pub body: Option<SyntaxNode<'a>>,
}

impl<'a> Meta<'a> {
    pub(super) fn cast(node: SyntaxNode<'a>, source: &'a [u8]) -> Option<Self> {
        let mut fields = parts(node, source);
        if !matches!(fields.next(), Some(Part::Text(b"#"))) {
            return None;
        }
        let next = fields.next();
        let inner = matches!(next, Some(Part::Text(b"!")));
        let open = if inner { fields.next() } else { next };
        if !matches!(open, Some(Part::Text(b"["))) {
            return None;
        }
        let Some(Part::Node(path)) = fields.next() else {
            return None;
        };
        if path.kind() != NodeKind::Path {
            return None;
        }
        let body = match fields.next()? {
            Part::Text(b"]") => None,
            Part::Node(args) if args.kind() == NodeKind::TokenTree => {
                if !matches!(fields.next(), Some(Part::Text(b"]"))) {
                    return None;
                }
                Some(args)
            }
            Part::Text(b"=") => {
                let (Some(Part::Node(value)), Some(Part::Text(b"]"))) = (fields.next(), fields.next()) else {
                    return None;
                };
                Some(value)
            }
            _ => return None,
        };
        if fields.next().is_some() {
            return None;
        }
        let name = path.text();
        Some(Self {
            name: name.strip_prefix(b"r#").unwrap_or(name),
            inner,
            conditional: false,
            start: node.range().start,
            end: node.range().end,
            body,
        })
    }

    pub(super) fn range(self) -> std::ops::Range<usize> {
        self.start..self.end
    }

    pub(super) fn list(self) -> Option<Attribute<'a>> {
        let args = self.body?;
        (args.kind() == NodeKind::TokenTree && args.text().starts_with(b"(")).then_some(Attribute {
            name: self.name,
            inner: self.inner,
            conditional: self.conditional,
            start: self.start,
            end: self.end,
            args,
        })
    }
}

impl<'a> From<Attribute<'a>> for Meta<'a> {
    fn from(attr: Attribute<'a>) -> Self {
        Self {
            name: attr.name,
            inner: attr.inner,
            conditional: attr.conditional,
            start: attr.start,
            end: attr.end,
            body: Some(attr.args),
        }
    }
}

impl<'a> Attribute<'a> {
    pub(super) fn cast(node: SyntaxNode<'a>, source: &'a [u8]) -> Option<Self> {
        Meta::cast(node, source)?.list()
    }

    pub(super) fn range(self) -> std::ops::Range<usize> {
        self.start..self.end
    }

    // Visit every possible crate directive in source order. None means the host lacks the predicate.
    // A disabled parent disables its entire subtree. The parser bounds nested token trees.
    pub(super) fn crate_payloads(
        self,
        source: &'a [u8],
        parent: Option<bool>,
        reachable: &mut Option<bool>,
        active: &mut impl FnMut(&'a [u8]) -> Option<bool>,
        visit: &mut impl FnMut(Self, Option<bool>) -> bool,
    ) -> bool {
        if self.name == b"cfg" {
            // Clippy still checks the manifest. A false crate condition removes the rest of the
            // attributes, including later payloads in the same cfg_attr. Earlier levels survive.
            let Some(predicate) = self.args.text().strip_prefix(b"(").and_then(|s| s.strip_suffix(b")")) else {
                return false;
            };
            *reachable = match (parent, active(predicate)) {
                (_, Some(true)) => *reachable,
                (Some(true), Some(false)) => Some(false),
                _ => None,
            };
            return true;
        }
        if self.name != b"cfg_attr" {
            return visit(self, parent.and(*reachable));
        }
        let start = self.args.range().start + 1;
        let Some(end) = self.args.children().find_map(|e| match e {
            Element::Token(Kind::Punct(b','), span) => Some(span.start),
            _ => None,
        }) else {
            return false;
        };
        let mut fields = parts(self.args, source).skip(1).peekable();
        if fields.by_ref().take_while(|p| !matches!(p, Part::Text(b","))).count() == 0 {
            return false;
        }
        let enabled = match active(&source[start..end]) {
            Some(false) => return true,
            Some(true) => parent,
            None => None,
        };
        let mut found = false;
        while let Some(head) = fields.next() {
            match head {
                Part::Text(b")") => return found,
                Part::Text(b"no_std" | b"no_core" | b"rustfmt_skip") => (),
                Part::Text(name) => match fields.next() {
                    Some(Part::Node(args)) if args.text().starts_with(b"(") => {
                        if !matches!(name, b"doc" | b"feature" | b"unstable" | b"debugger_visualizer") {
                            let item = Self {
                                name,
                                inner: true,
                                conditional: true,
                                start: source.subslice_range(name).expect("attribute name in source").start,
                                end: args.range().end,
                                args,
                            };
                            if !item.crate_payloads(source, enabled, reachable, active, visit) {
                                return false;
                            }
                            if *reachable == Some(false) {
                                return true;
                            }
                        }
                    }
                    // A literal Clippy MSRV sets a version. Keep checking every later payload.
                    Some(Part::Colon(first)) if name == b"clippy" => {
                        if !matches!(fields.next(), Some(Part::Colon(second)) if second == first + 1)
                            || !matches!(fields.next(), Some(Part::Text(b"msrv")))
                            || !matches!(fields.next(), Some(Part::Text(b"=")))
                            || !matches!(fields.next(), Some(Part::String))
                        {
                            return false;
                        }
                    }
                    Some(Part::Text(b"=")) if name == b"doc" => {
                        // A macro in a documentation value produces a value, not a sibling directive.
                        // Only the top-level comma can introduce the next payload.
                        if fields.next_if(|p| !matches!(p, Part::Text(b"," | b")"))).is_none() {
                            return false;
                        }
                        while fields.next_if(|p| !matches!(p, Part::Text(b"," | b")"))).is_some() {}
                    }
                    Some(Part::Text(b"="))
                        if name == b"recursion_limit" && matches!(fields.next(), Some(Part::String)) => {}
                    _ => return false,
                },
                _ => return false,
            }
            found = true;
            match fields.next() {
                Some(Part::Text(b",")) => (),
                Some(Part::Text(b")")) => return true,
                _ => return false,
            }
        }
        false
    }

    // Each nested token tree is one element. Only top-level commas separate payloads.
    // The parser bounds token tree depth. Each call reads only the immediate children of its group.
    pub(super) fn payloads(self, source: &'a [u8], visit: &mut impl FnMut(Self)) {
        if self.name != b"cfg_attr" {
            return;
        }
        let mut fields = self
            .args
            .children()
            .filter(|elem| !matches!(elem, Element::Token(k, _) if trivia(*k)))
            .peekable();
        // Skip the predicate, even when it contains an attribute-like name or nested commas.
        if !fields.any(|elem| matches!(elem, Element::Token(Kind::Punct(b','), _))) {
            return;
        }
        while fields.peek().is_some() {
            let mut field = fields
                .by_ref()
                .take_while(|elem| !matches!(elem, Element::Token(Kind::Punct(b',' | b')'), _)));
            let (first, second) = (field.next(), field.next());
            // Consume the entire field before considering the next one, including unsupported syntax.
            let (
                Some(Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, token)),
                Some(Element::Node(args)),
                0,
            ) = (first, second, field.count())
            else {
                continue;
            };
            if args.kind() != NodeKind::TokenTree || !args.text().starts_with(b"(") {
                continue;
            }
            let name = &source[token.clone()];
            let payload = Self {
                name: name.strip_prefix(b"r#").unwrap_or(name),
                inner: self.inner,
                conditional: true,
                start: token.start,
                end: args.range().end,
                args,
            };
            visit(payload);
            payload.payloads(source, visit);
        }
    }

    // The parser supplies a parenthesized token tree. Only top-level commas separate arguments.
    // Each recognized argument needs at most four parts. Drain longer fields before reading the next.
    fn fields(self, source: &'a [u8]) -> impl Iterator<Item = Option<[Option<Part<'a>>; 4]>> {
        let mut fields = parts(self.args, source).skip(1).peekable();
        std::iter::from_fn(move || {
            fields.peek()?;
            let mut field = fields
                .by_ref()
                .take_while(|part| !matches!(part, Part::Text(b"," | b")")));
            let parts = std::array::from_fn(|_| field.next());
            Some((field.count() == 0).then_some(parts))
        })
    }

    pub(super) fn arguments(self, source: &'a [u8]) -> Arguments {
        self.lint_arguments(source, |_, _| {})
    }

    // The compiler validates stock targets before the host supplies this file.
    pub(super) fn lint_arguments(
        self,
        source: &'a [u8],
        mut visit: impl FnMut(LintTarget<'a>, std::ops::Range<usize>),
    ) -> Arguments {
        let span = |token: &[u8]| {
            source
                .subslice_range(token)
                .expect("lint selector belongs to the source")
        };
        let mut args = Arguments::default();
        for field in self.fields(source) {
            let Some(parts) = field else {
                args.unsupported = true;
                continue;
            };
            match parts {
                [
                    Some(Part::Text(b"reason")),
                    Some(Part::Text(b"=")),
                    Some(Part::String),
                    None,
                ] => {
                    args.reason = true;
                }
                [
                    Some(Part::Text(b"sr" | b"workspace")),
                    Some(Part::Colon(first)),
                    Some(Part::Colon(second)),
                    Some(Part::Text(name)),
                ] if self.name == b"expect"
                    && second == first + 1
                    && str::from_utf8(name).is_ok_and(crate::definition::identifier) =>
                {
                    args.native_target = true;
                }
                [
                    Some(Part::Text(tool)),
                    Some(Part::Colon(a)),
                    Some(Part::Colon(b)),
                    Some(Part::Text(name)),
                ] if b == a + 1
                    && str::from_utf8(tool).is_ok_and(crate::definition::identifier)
                    && str::from_utf8(name).is_ok_and(crate::definition::identifier) =>
                {
                    if tool == b"clippy"
                        && let Ok(name) = str::from_utf8(name)
                    {
                        visit(LintTarget::Clippy(name), span(tool).start..span(name.as_bytes()).end);
                    }
                }
                [Some(Part::Text(name @ b"warnings")), None, None, None] => {
                    visit(LintTarget::Warnings, span(name).into())
                }
                [Some(Part::Text(name)), None, None, None]
                    if str::from_utf8(name).is_ok_and(crate::definition::identifier) =>
                {
                    if let Ok(name) = str::from_utf8(name) {
                        visit(LintTarget::Rustc(name), span(name.as_bytes()).into());
                    }
                }
                [None, None, None, None] => (),
                _ => args.unsupported = true,
            }
        }
        args
    }

    /// Recognize only a native expectation in the approved inert wrapper.
    /// A native expectation with invalid arguments is a policy error.
    pub(super) fn expectation(self, source: &'a [u8]) -> Result<Option<(&'a str, &'a str)>, ()> {
        if self.name != b"cfg_attr" {
            return Ok(None);
        }
        let mut outer = parts(self.args, source);
        let [
            Some(Part::Text(b"(")),
            Some(Part::Text(b"any")),
            Some(Part::Node(any)),
            Some(Part::Text(b",")),
            Some(Part::Text(b"expect")),
            Some(Part::Node(expect)),
        ] = std::array::from_fn(|_| outer.next())
        else {
            return Ok(None);
        };
        let mut empty = parts(any, source);
        if !matches!(
            (empty.next(), empty.next(), empty.next()),
            (Some(Part::Text(b"(")), Some(Part::Text(b")")), None)
        ) {
            return Ok(None);
        }
        let mut arguments = parts(expect, source);
        let (Some(Part::Text(b"(")), Some(Part::Text(prefix @ (b"sr" | b"workspace")))) =
            (arguments.next(), arguments.next())
        else {
            return Ok(None);
        };
        let [
            Some(Part::Colon(first)),
            Some(Part::Colon(second)),
            Some(Part::Text(name)),
            Some(Part::Text(b",")),
            Some(Part::Text(b"reason")),
            Some(Part::Text(b"=")),
            Some(Part::String),
        ] = std::array::from_fn(|_| arguments.next())
        else {
            return Err(());
        };
        if second - first != 1 {
            return Err(());
        }
        let end = |it: &mut dyn Iterator<Item = Part<'a>>| {
            let close = match it.next() {
                Some(Part::Text(b",")) => it.next(),
                other => other,
            };
            matches!((close, it.next()), (Some(Part::Text(b")")), None))
        };
        if !end(&mut arguments) || !end(&mut outer) {
            return Err(());
        }
        let name = str::from_utf8(name).map_err(|_| ())?;
        if !crate::definition::identifier(name) {
            return Err(());
        }
        let namespace = if prefix == b"sr" { "sr" } else { "workspace" };
        Ok(Some((namespace, name)))
    }
}
