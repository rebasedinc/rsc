//! The local names of one function: its generic parameters, its parameters, the bindings of its body and its labels.
//! Each name in the function that names one of them resolves to it under the scope rules of the language.
//!
//! The analysis reads syntax only. A single identifier in a pattern binds a name when it starts with a lowercase letter
//! or `_`, or when `@` follows it. Another one names a constant, a unit struct or a variant. A macro group that parses
//! as an expression is walked as one. In another group, each identifier that names a local value in scope is a use.
//! The inline arguments of each string literal of a macro group are uses, as `format_args!` reads them.

use core::ops::Range;

use rsc_syntax::{Element, Kind, Literal, NodeKind as N, SyntaxNode, format::Position};

/// The deepest node that the walk visits. A deeper node makes the result partial.
const DEPTH: usize = 256;

/// What a local name declares.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalKind {
    /// A type, lifetime or const parameter of the function.
    Generic,
    /// A parameter of the function, including `self`.
    Parameter,
    /// A binding of a pattern in the body: of `let`, `match`, `for`, `if let`, `while let` or a closure parameter.
    Binding,
    /// The label of a loop or a block.
    Label,
}

/// One local name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Local {
    /// What the name declares.
    pub kind: LocalKind,
    /// The bytes of the declaring name in the file.
    pub name: Range<usize>,
    /// The bytes of the type that a parameter, a const parameter or a `let` states, when its pattern binds this name
    /// alone.
    pub ty: Option<Range<usize>>,
    /// The bytes of the value of a `let`, when its pattern binds this name alone.
    pub value: Option<Range<usize>>,
    /// The bytes of the iterator of a `for` loop, when its pattern binds this name alone. The local is an item of it.
    pub iterator: Option<Range<usize>>,
}

/// The local names of one function item, and each name in that item that names one of them.
#[derive(Debug, Default)]
pub struct Locals {
    locals: Vec<Local>,
    /// The bytes of each declaring name and each use, with the index of its local, in source order.
    names: Vec<(Range<usize>, usize)>,
    /// The locals in scope at the byte of [`Locals::scope`], innermost first.
    visible: Vec<usize>,
    partial: bool,
}

impl Locals {
    /// The locals of `function`, the item node of a function or an argument of a macro. Another node has none.
    #[must_use]
    pub fn of(function: SyntaxNode<'_>) -> Self {
        Self::walked(function, Walk::default())
    }

    /// The locals of `function`, and the locals in scope at byte `at` of its file ([`Locals::visible`]).
    #[must_use]
    pub fn scope(function: SyntaxNode<'_>, at: usize) -> Self {
        let walk = Walk {
            probe: Some(at).filter(|probe| function.range().contains(probe)),
            ..Walk::default()
        };
        Self::walked(function, walk)
    }

    /// The locals of a function of file `file` in this build of the crate: without the code of the function that `cfg`
    /// removes, and under the hygiene of the macros in this view. Code that the host cannot decide makes them partial.
    #[must_use]
    pub fn in_crate(function: SyntaxNode<'_>, facts: &rsc_resolve::Crate<'_>, file: usize) -> Self {
        let whole = function.range();
        let inside = |part: &Range<usize>| whole.start <= part.start && part.end <= whole.end && *part != whole;
        let visible = |decl, usage| facts.local_visible(file, decl, usage);
        let walk = Walk {
            hygiene: facts.expansion().is_some().then_some(&visible),
            conditional: (facts.conditional(file).iter())
                .filter(|(part, _)| inside(part))
                .cloned()
                .collect(),
            ..Walk::default()
        };
        Self::walked(function, walk)
    }

    fn walked(function: SyntaxNode<'_>, mut walk: Walk<'_>) -> Self {
        let elements = significant(function);
        let word = |word: &[u8]| elements.iter().any(|element| keyword(function, Some(element), word));
        if function.kind() == N::Argument {
            walk.expr(function);
        } else if function.kind() == N::Item && word(b"fn") {
            walk.function(function);
        } else if function.kind() == N::Item
            && (word(b"const") || word(b"static"))
            && let Some(value) = function.child_nodes().last().filter(|v| v.kind() != N::Type)
        {
            walk.expr(value);
        }
        walk.names.sort_by_key(|(range, _)| range.start);
        walk.names.dedup_by_key(|(range, _)| range.start);
        Self {
            locals: walk.locals,
            names: walk.names,
            visible: walk.visible.unwrap_or_default(),
            partial: walk.partial,
        }
    }

    /// The locals that a name typed at the byte of [`Locals::scope`] can name, innermost first, each once: the values,
    /// then the types. A local that a later local of its name or an item of a block hides is left out. Labels and
    /// lifetimes are left out. A byte outside the function gives none, and so does [`Locals::of`].
    #[must_use]
    pub fn visible(&self) -> &[usize] {
        &self.visible
    }

    /// The local that the name at byte `at` declares or names. A name holds the byte after its end too.
    #[must_use]
    pub fn at(&self, at: usize) -> Option<usize> {
        let index = self
            .names
            .partition_point(|(range, _)| range.start <= at)
            .checked_sub(1)?;
        let (range, local) = self.names.get(index)?;
        (at <= range.end).then_some(*local)
    }

    /// Local number `index`.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&Local> {
        self.locals.get(index)
    }

    /// The declaring name and each use of local number `index`, in source order.
    pub fn names(&self, index: usize) -> impl Iterator<Item = Range<usize>> + '_ {
        (self.names.iter())
            .filter(move |(_, local)| *local == index)
            .map(|(range, _)| range.clone())
    }

    /// Each declaring name and each use in `range`, with the number of its local, in source order.
    pub fn within(&self, range: Range<usize>) -> impl Iterator<Item = (Range<usize>, usize)> + '_ {
        let first = self.names.partition_point(|(name, _)| name.start < range.start);
        self.names
            .iter()
            .skip(first)
            .take_while(move |(name, _)| name.end <= range.end)
            .cloned()
    }

    /// A part of the function was deeper than the walk visits, or the host cannot decide its `cfg`. A name can lack its
    /// local or have the wrong one.
    #[must_use]
    pub fn partial(&self) -> bool {
        self.partial
    }
}

/// A namespace of local names.
#[derive(Clone, Copy)]
enum Space {
    Value,
    Type,
    Lifetime,
    Label,
}

/// The names that a pattern binds, with their bytes in the file, in source order.
type Bound = Vec<(Box<[u8]>, Range<usize>)>;

/// The names in scope in one namespace, innermost last. `None` is an item of a block, which hides outer locals.
type Scope = Vec<(Box<[u8]>, Option<usize>)>;

#[derive(Default)]
struct Walk<'a> {
    hygiene: Option<&'a dyn Fn(usize, usize) -> bool>,
    /// The parts of the function that have no effect, or that the host cannot decide ([`rsc_resolve::Crate::active`]).
    conditional: Vec<(Range<usize>, Option<bool>)>,
    locals: Vec<Local>,
    names: Vec<(Range<usize>, usize)>,
    /// The names in scope in each namespace.
    scopes: [Scope; 4],
    /// The byte whose locals in scope the walk keeps, and those locals once the walk reaches it.
    probe: Option<usize>,
    visible: Option<Vec<usize>>,
    depth: usize,
    partial: bool,
}

/// The tokens and nodes of `node`, without white space and comments.
fn significant(node: SyntaxNode<'_>) -> Vec<Element<'_>> {
    (node.children())
        .filter(|element| {
            !matches!(
                element,
                Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _)
            )
        })
        .collect()
}

fn punct(element: Option<&Element<'_>>, byte: u8) -> bool {
    matches!(element, Some(Element::Token(Kind::Punct(found), _)) if *found == byte)
}

/// The name of a token, without the `r#` of a raw identifier.
fn name(source: &[u8], range: &Range<usize>) -> Box<[u8]> {
    let text = source.get(range.clone()).unwrap_or_default();
    text.strip_prefix(b"r#").unwrap_or(text).into()
}

/// The single identifier of a path with one segment and no arguments.
fn single(path: SyntaxNode<'_>) -> Option<Range<usize>> {
    match significant(path).as_slice() {
        [Element::Token(Kind::Ident | Kind::RawIdent, range)] => Some(range.clone()),
        _ => None,
    }
}

/// The name that an item of a block declares in the value or type namespace.
fn item_name(item: SyntaxNode<'_>) -> Option<Box<[u8]>> {
    const NAMED: [&[u8]; 9] = [
        b"fn", b"const", b"static", b"struct", b"enum", b"union", b"type", b"trait", b"mod",
    ];
    if item.kind() != N::Item {
        return None;
    }
    let elements = significant(item);
    let start = elements.iter().position(|element| {
        matches!(element, Element::Token(Kind::Keyword, range) if item.source().get(range.clone()).is_some_and(|word| NAMED.contains(&word)))
    })?;
    elements.iter().skip(start + 1).find_map(|element| match element {
        Element::Token(Kind::Ident | Kind::RawIdent, range) => Some(name(item.source(), range)),
        _ => None,
    })
}

/// Whether `node`, a pattern or a parameter, binds one name by value: `x` or `mut x`, also with a type.
fn sole(node: SyntaxNode<'_>, bound: &Bound) -> bool {
    let pattern = if node.kind() == N::Pattern {
        Some(node)
    } else {
        node.child_nodes().find(|n| n.kind() == N::Pattern)
    };
    let words: Vec<_> = pattern
        .map(|p| {
            p.tokens()
                .filter(|(kind, _)| !matches!(kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
                .collect()
        })
        .unwrap_or_default();
    bound.len() == 1
        && match words.as_slice() {
            [(Kind::Ident | Kind::RawIdent, _)] => true,
            [(Kind::Keyword, range), (Kind::Ident | Kind::RawIdent, _)] => {
                node.source().get(range.clone()) == Some(b"mut".as_slice())
            }
            _ => false,
        }
}

/// The elements of `node` after its attributes.
fn unattributed(node: SyntaxNode<'_>) -> Vec<Element<'_>> {
    let mut elements = significant(node);
    let attributes = (elements.iter())
        .take_while(|element| matches!(element, Element::Node(child) if child.kind() == N::Attribute))
        .count();
    elements.drain(..attributes);
    elements
}

fn keyword(node: SyntaxNode<'_>, element: Option<&Element<'_>>, word: &[u8]) -> bool {
    matches!(element, Some(Element::Token(Kind::Keyword, range)) if node.source().get(range.clone()) == Some(word))
}

impl Walk<'_> {
    fn mark(&self) -> [usize; 4] {
        self.scopes.each_ref().map(Vec::len)
    }

    /// Ends the names after `mark`, whose scope ends at byte `end`. A probe inside that scope keeps them first.
    fn reset(&mut self, mark: [usize; 4], end: usize) {
        if self.probe.is_some_and(|probe| probe < end) {
            self.reached();
        }
        for (scope, len) in self.scopes.iter_mut().zip(mark) {
            scope.truncate(len);
        }
    }

    /// Keeps the values and the types in scope as those of the probe, innermost first, once.
    fn reached(&mut self) {
        if self.probe.is_none() || self.visible.is_some() {
            return;
        }
        let mut visible = Vec::new();
        for space in [Space::Value, Space::Type] {
            let mut seen: Vec<&[u8]> = Vec::new();
            for (name, local) in self.scopes[space as usize].iter().rev() {
                if !seen.contains(&&**name) {
                    seen.push(name);
                    visible.extend(*local);
                }
            }
        }
        self.visible = Some(visible);
    }

    /// Whether the probe is in `range` or at its end, as a cursor after a name is.
    fn holds(&self, range: &Range<usize>) -> bool {
        self.probe
            .is_some_and(|probe| range.start <= probe && probe <= range.end)
    }

    fn declare(&mut self, space: Space, kind: LocalKind, name: Box<[u8]>, range: Range<usize>) -> usize {
        let index = self.locals.len();
        self.locals.push(Local {
            kind,
            name: range.clone(),
            ty: None,
            value: None,
            iterator: None,
        });
        self.names.push((range, index));
        self.scopes[space as usize].push((name, Some(index)));
        index
    }

    /// Declares each name of `bound`. A name that `bound` holds again, in another alternative of an or-pattern, is a
    /// local of its own that no use names, as in rustc.
    fn bind(&mut self, bound: Bound, kind: LocalKind) {
        let mut seen: Vec<Box<[u8]>> = Vec::new();
        for (name, range) in bound {
            if seen.contains(&name) {
                self.locals.push(Local {
                    kind,
                    name: range.clone(),
                    ty: None,
                    value: None,
                    iterator: None,
                });
                self.names.push((range, self.locals.len() - 1));
            } else {
                seen.push(name.clone());
                self.declare(Space::Value, kind, name, range);
            }
        }
    }

    /// The local in scope for `name` in `space`. `None` also for a name that an item of a block hides.
    fn lookup(&self, space: Space, name: &[u8], at: usize) -> Option<usize> {
        let scope = &self.scopes[space as usize];
        scope
            .iter()
            .rev()
            .find(|(found, local)| {
                **found == *name
                    && local.is_none_or(|i| {
                        self.hygiene
                            .is_none_or(|visible| visible(self.locals[i].name.start, at))
                    })
            })?
            .1
    }

    /// Records the name at `range` of `source` as a use of its local in `space`, when one is in scope.
    fn used(&mut self, space: Space, source: &[u8], range: &Range<usize>) -> bool {
        if self.holds(range) {
            self.reached();
        }
        let Some(local) = self.lookup(space, &name(source, range), range.start) else {
            return false;
        };
        self.names.push((range.clone(), local));
        true
    }

    /// Whether `cfg` removes the code at `range` of a node. Code that the host cannot decide stays in the walk.
    fn removed(&mut self, range: &Range<usize>) -> bool {
        let mut undecided = false;
        for (part, active) in &self.conditional {
            if part.start <= range.start && range.end <= part.end {
                if *active == Some(false) {
                    return true;
                }
                undecided = true;
            }
        }
        self.partial |= undecided;
        false
    }

    /// Enters a node. `false` when the node is too deep for the walk.
    fn enter(&mut self) -> bool {
        if self.depth >= DEPTH {
            self.partial = true;
            return false;
        }
        self.depth += 1;
        true
    }

    fn function(&mut self, item: SyntaxNode<'_>) {
        for child in item.child_nodes() {
            match child.kind() {
                N::Generics => self.generics(child),
                N::Parameter => self.parameter(child, LocalKind::Parameter),
                N::Type | N::Where => self.ty(child),
                N::Block => self.expr(child),
                _ => {}
            }
        }
    }

    /// Declares each parameter of a generic list, then walks the bounds.
    fn generics(&mut self, generics: SyntaxNode<'_>) {
        let source = generics.source();
        let elements = significant(generics);
        for (index, element) in elements.iter().enumerate() {
            match element {
                Element::Node(node) if node.kind() == N::TypeParameter => {
                    if let Some(range) = single(*node) {
                        self.declare(Space::Type, LocalKind::Generic, name(source, &range), range);
                    }
                }
                Element::Node(node) if node.kind() == N::LifetimeParameter => {
                    if let Some(Element::Token(Kind::Lifetime | Kind::RawLifetime, range)) = significant(*node).first()
                    {
                        self.declare(Space::Lifetime, LocalKind::Generic, name(source, range), range.clone());
                    }
                }
                Element::Token(Kind::Ident | Kind::RawIdent, range)
                    if keyword(generics, index.checked_sub(1).and_then(|i| elements.get(i)), b"const") =>
                {
                    let local = self.declare(Space::Value, LocalKind::Generic, name(source, range), range.clone());
                    // The type follows the name and the `:`.
                    if let Some(Element::Node(ty)) = elements.get(index + 2) {
                        self.locals[local].ty = Some(ty.range());
                    }
                }
                _ => {}
            }
        }
        for element in &elements {
            match element {
                Element::Node(node) if node.kind() == N::LifetimeParameter => {
                    for (kind, range) in node.tokens().skip(1) {
                        if matches!(kind, Kind::Lifetime | Kind::RawLifetime) {
                            self.used(Space::Lifetime, source, &range);
                        }
                    }
                }
                Element::Node(node) if node.kind() != N::TypeParameter => self.ty(*node),
                _ => {}
            }
        }
    }

    /// Declares the names of a parameter, with the type that it states for a single name.
    fn parameter(&mut self, parameter: SyntaxNode<'_>, kind: LocalKind) {
        let mut bound = Bound::new();
        self.pattern_names(parameter, &mut bound);
        let alone = sole(parameter, &bound);
        self.bind(bound, kind);
        if alone && let Some(local) = self.locals.last_mut() {
            local.ty = parameter.child_nodes().find(|n| n.kind() == N::Type).map(|n| n.range());
        }
    }

    /// Walks the type of a parameter and gives the names that its pattern binds, `self` included.
    fn pattern_names(&mut self, parameter: SyntaxNode<'_>, bound: &mut Bound) {
        if self.removed(&parameter.range()) {
            return;
        }
        for element in significant(parameter) {
            match element {
                Element::Node(node) if node.kind() == N::Pattern => self.pattern(node, bound),
                Element::Node(node) if node.kind() == N::Type => self.ty(node),
                Element::Token(Kind::Keyword, range)
                    if parameter.source().get(range.clone()) == Some(b"self".as_slice()) =>
                {
                    bound.push((name(parameter.source(), &range), range));
                }
                _ => {}
            }
        }
    }

    /// Gives the names that `pattern` binds, and walks its other parts.
    fn pattern(&mut self, pattern: SyntaxNode<'_>, bound: &mut Bound) {
        if self.removed(&pattern.range()) || !self.enter() {
            return;
        }
        let source = pattern.source();
        let elements = significant(pattern);
        // A range pattern holds `..` and its bounds. A bare `..` is a rest pattern.
        let ranged = elements.iter().any(|element| punct(Some(element), b'.'))
            && elements.iter().any(|element| matches!(element, Element::Node(_)));
        for (index, element) in elements.iter().enumerate() {
            match element {
                Element::Node(node) if node.kind() == N::Path => {
                    let next = elements.get(index + 1);
                    let constructor = punct(next, b'(') || punct(next, b'{') || punct(next, b'!');
                    let named = punct(next, b'@');
                    let binding = single(*node).filter(|range| {
                        let first = source
                            .get(range.clone())
                            .and_then(|text| text.strip_prefix(b"r#").unwrap_or(text).first());
                        named
                            || first.is_some_and(|byte| byte.is_ascii_lowercase() || *byte == b'_' || !byte.is_ascii())
                    });
                    match binding {
                        Some(range) if !constructor && !ranged => bound.push((name(source, &range), range)),
                        _ => self.type_path(*node),
                    }
                }
                Element::Token(Kind::Ident | Kind::RawIdent, range) => {
                    bound.push((name(source, range), range.clone()));
                }
                Element::Node(node) if node.kind() == N::Pattern => self.pattern(*node, bound),
                Element::Node(node) if node.kind() == N::PatternField && !self.removed(&node.range()) => {
                    let parts = significant(*node);
                    match parts.iter().find_map(|part| match part {
                        Element::Node(inner) if inner.kind() == N::Pattern => Some(*inner),
                        _ => None,
                    }) {
                        Some(inner) => self.pattern(inner, bound),
                        None => {
                            if let Some(Element::Token(Kind::Ident | Kind::RawIdent, range)) = parts.last() {
                                bound.push((name(source, range), range.clone()));
                            }
                        }
                    }
                }
                Element::Node(node) if node.kind() == N::Block => self.expr(*node),
                _ => {}
            }
        }
        self.depth -= 1;
    }

    /// Walks a type, its paths and its lifetimes.
    fn ty(&mut self, node: SyntaxNode<'_>) {
        if node.kind() == N::Path {
            self.type_path(node);
            return;
        }
        if !self.enter() {
            return;
        }
        for element in significant(node) {
            match element {
                Element::Node(child) => match child.kind() {
                    N::Path => self.type_path(child),
                    N::Type | N::Generics | N::Where | N::Parameter => self.ty(child),
                    N::Pattern | N::Literal | N::TokenTree | N::Attribute => {}
                    _ => self.expr(child),
                },
                Element::Token(Kind::Lifetime | Kind::RawLifetime, range) => {
                    self.used(Space::Lifetime, node.source(), &range);
                }
                Element::Token(..) => {}
            }
        }
        self.depth -= 1;
    }

    /// A path in a type: its first segment can name a type parameter, or a const parameter when it is alone.
    fn type_path(&mut self, path: SyntaxNode<'_>) {
        let elements = significant(path);
        if let Some(Element::Token(Kind::Ident | Kind::RawIdent, range)) = elements.first()
            && !self.used(Space::Type, path.source(), range)
            && elements.len() == 1
            && let Some(local) = self.lookup(Space::Value, &name(path.source(), range), range.start)
            && self
                .locals
                .get(local)
                .is_some_and(|local| local.kind == LocalKind::Generic)
        {
            self.names.push((range.clone(), local));
        }
        for child in path.child_nodes() {
            self.ty(child);
        }
    }

    /// A path in an expression: a value when it has one segment, else its first segment can name a type parameter.
    fn value_path(&mut self, path: SyntaxNode<'_>) {
        let elements = significant(path);
        match elements.as_slice() {
            [Element::Token(Kind::Ident | Kind::RawIdent, range)] => {
                self.used(Space::Value, path.source(), range);
            }
            [Element::Token(Kind::Keyword, range)] if path.source().get(range.clone()) == Some(b"self".as_slice()) => {
                self.used(Space::Value, path.source(), range);
            }
            [Element::Token(Kind::Ident | Kind::RawIdent, range), ..] => {
                self.used(Space::Type, path.source(), range);
            }
            _ => {}
        }
        for child in path.child_nodes() {
            self.ty(child);
        }
    }

    /// Walks an expression, a statement or a block.
    fn expr(&mut self, node: SyntaxNode<'_>) {
        if node.kind() == N::Attribute || self.removed(&node.range()) || !self.enter() {
            return;
        }
        match node.kind() {
            N::Block => {
                let mark = self.mark();
                // Each item of the block hides an outer local of its name in the whole block.
                for item in node.child_nodes() {
                    if let Some(named) = item_name(item).filter(|_| !self.removed(&item.range())) {
                        self.scopes[Space::Value as usize].push((named.clone(), None));
                        self.scopes[Space::Type as usize].push((named, None));
                    }
                }
                self.sequence(node, &significant(node));
                self.reset(mark, node.range().end);
            }
            N::Statement if keyword(node, unattributed(node).first(), b"let") => self.local(node),
            N::Path => self.value_path(node),
            N::Expression => self.expression(node),
            N::Aggregate => self.aggregate(node),
            N::Condition | N::LetChain | N::Let => self.condition(node),
            N::Pattern => {
                let mut bound = Bound::new();
                self.pattern(node, &mut bound);
                self.bind(bound, LocalKind::Binding);
            }
            N::Type | N::Generics | N::Where => self.ty(node),
            N::Item | N::Visibility | N::TokenTree | N::Literal | N::Operator | N::Error => {}
            _ => self.sequence(node, &significant(node)),
        }
        self.depth -= 1;
    }

    /// Walks the nodes of `elements`, which belong to `node`. A lifetime and a colon before a node label it, and a path,
    /// `!` and a group are a macro call.
    fn sequence(&mut self, node: SyntaxNode<'_>, elements: &[Element<'_>]) {
        let mut index = 0;
        while let Some(element) = elements.get(index) {
            let start = match element {
                Element::Token(_, range) => range.start,
                Element::Node(child) => child.range().start,
            };
            if self.probe.is_some_and(|probe| probe <= start) {
                self.reached();
            }
            match element {
                Element::Token(Kind::Lifetime | Kind::RawLifetime, range) if punct(elements.get(index + 1), b':') => {
                    if let Some(Element::Node(target)) = elements.get(index + 2) {
                        let mark = self.mark();
                        self.declare(
                            Space::Label,
                            LocalKind::Label,
                            name(node.source(), range),
                            range.clone(),
                        );
                        self.expr(*target);
                        self.reset(mark, target.range().end);
                        index += 2;
                    }
                }
                Element::Node(path) if path.kind() == N::Path && punct(elements.get(index + 1), b'!') => {
                    if let Some(Element::Node(group)) = elements.get(index + 2)
                        && group.kind() == N::TokenTree
                    {
                        self.macro_call(*group);
                        index += 2;
                    }
                }
                Element::Node(child) => self.expr(*child),
                Element::Token(..) => {}
            }
            index += 1;
        }
    }

    /// A `let` statement: its type, initializer and `else` block see the names before it, and its names follow it.
    fn local(&mut self, statement: SyntaxNode<'_>) {
        let mut bound = Bound::new();
        let (mut patterned, mut assigned, mut alone, mut ty) = (false, false, false, None);
        let mut rest = Vec::new();
        for element in significant(statement) {
            match element {
                Element::Node(node) if node.kind() == N::Pattern && !patterned => {
                    patterned = true;
                    self.pattern(node, &mut bound);
                    alone = sole(node, &bound);
                }
                Element::Node(node) if node.kind() == N::Type && !assigned => {
                    ty = Some(node.range());
                    self.ty(node);
                }
                Element::Token(Kind::Punct(b'='), _) if !assigned => assigned = true,
                _ if assigned => rest.push(element),
                _ => {}
            }
        }
        self.sequence(statement, &rest);
        // The names of a `let` follow it, so a probe inside it does not see them.
        let range = statement.range();
        if self.probe.is_some_and(|probe| range.start < probe && probe < range.end) {
            self.reached();
        }
        self.bind(bound, LocalKind::Binding);
        if alone && let Some(local) = self.locals.last_mut() {
            local.ty = ty;
            local.value = rest.iter().find_map(|element| match element {
                Element::Node(node) => Some(node.range()),
                Element::Token(..) => None,
            });
        }
    }

    /// The `let` of a condition binds names for the rest of its chain and for the block that the condition guards.
    fn condition(&mut self, node: SyntaxNode<'_>) {
        if node.kind() == N::Let {
            let mut bound = Bound::new();
            for child in node.child_nodes() {
                if child.kind() == N::Pattern {
                    self.pattern(child, &mut bound);
                } else {
                    self.expr(child);
                }
            }
            self.bind(bound, LocalKind::Binding);
            return;
        }
        for child in node.child_nodes() {
            match child.kind() {
                N::Let | N::LetChain | N::Condition => self.condition(child),
                _ => self.expr(child),
            }
        }
    }

    fn expression(&mut self, node: SyntaxNode<'_>) {
        let elements = significant(node);
        let first = elements.first();
        let word = |word: &[u8]| keyword(node, first, word);
        if word(b"if") || word(b"while") {
            // The names of the condition reach the first block only.
            let mark = self.mark();
            let mut guarded = false;
            for child in node.child_nodes() {
                match child.kind() {
                    N::Condition if !guarded => self.condition(child),
                    N::Block if !guarded => {
                        self.expr(child);
                        self.reset(mark, child.range().end);
                        guarded = true;
                    }
                    _ => self.expr(child),
                }
            }
            self.reset(mark, node.range().end);
        } else if word(b"for") {
            // `for`, the pattern, `in`, the iterator, and the body last. The pattern binds names for the body.
            let nodes: Vec<_> = node.child_nodes().collect();
            if let [pattern, iterator @ .., body] = nodes.as_slice()
                && pattern.kind() == N::Pattern
            {
                let mut bound = Bound::new();
                self.pattern(*pattern, &mut bound);
                let alone = sole(*pattern, &bound);
                for node in iterator {
                    self.expr(*node);
                }
                let mark = self.mark();
                self.bind(bound, LocalKind::Binding);
                if alone
                    && let [single] = iterator
                    && let Some(local) = self.locals.last_mut()
                {
                    local.iterator = Some(single.range());
                }
                self.expr(*body);
                self.reset(mark, body.range().end);
            }
        } else if word(b"match") {
            self.arms(node, &elements);
        } else if word(b"break") || word(b"continue") {
            for element in &elements {
                match element {
                    Element::Token(Kind::Lifetime | Kind::RawLifetime, range) => {
                        self.used(Space::Label, node.source(), range);
                    }
                    Element::Node(child) => self.expr(*child),
                    Element::Token(..) => {}
                }
            }
        } else if elements.iter().any(|element| punct(Some(element), b'|')) {
            self.closure(node);
        } else {
            self.sequence(node, &elements);
        }
    }

    /// The arms of a `match`: each pattern binds names for its guard and its body.
    fn arms(&mut self, node: SyntaxNode<'_>, elements: &[Element<'_>]) {
        let mut opened = false;
        let mut arm = None;
        let mut body = false;
        for element in elements {
            match element {
                Element::Node(child) if !opened => self.expr(*child),
                Element::Token(Kind::Punct(b'{'), _) if !opened => opened = true,
                Element::Node(child) if child.kind() == N::Pattern && arm.is_none() => {
                    let mark = self.mark();
                    let mut bound = Bound::new();
                    self.pattern(*child, &mut bound);
                    self.bind(bound, LocalKind::Binding);
                    arm = Some(mark);
                    body = false;
                }
                Element::Node(child) if child.kind() == N::Condition && !body => self.condition(*child),
                Element::Token(Kind::Punct(b'>'), _) if arm.is_some() => body = true,
                Element::Node(child) if body => {
                    self.expr(*child);
                    if let Some(mark) = arm.take() {
                        self.reset(mark, child.range().end);
                    }
                    body = false;
                }
                _ => {}
            }
        }
        if let Some(mark) = arm {
            self.reset(mark, node.range().end);
        }
    }

    /// A closure: its parameters bind names for its body.
    fn closure(&mut self, node: SyntaxNode<'_>) {
        let mark = self.mark();
        for child in node.child_nodes() {
            match child.kind() {
                N::Parameter => self.parameter(child, LocalKind::Binding),
                N::Type => self.ty(child),
                _ => self.expr(child),
            }
        }
        self.reset(mark, node.range().end);
    }

    /// A struct expression: a field with no value names a local of its name.
    fn aggregate(&mut self, node: SyntaxNode<'_>) {
        let elements = significant(node);
        let fields = matches!(elements.first(), Some(Element::Node(path)) if path.kind() == N::Path)
            && punct(elements.get(1), b'{');
        if !fields {
            self.sequence(node, &elements);
            return;
        }
        for (index, element) in elements.iter().enumerate().skip(1) {
            match element {
                Element::Token(Kind::Ident | Kind::RawIdent, range)
                    if !punct(elements.get(index + 1), b':') && !self.removed(range) =>
                {
                    self.used(Space::Value, node.source(), range);
                }
                Element::Node(child) => self.expr(*child),
                Element::Token(..) => {}
            }
        }
    }

    /// A macro call: the inline arguments of its strings, then its group as an expression, or each known argument and
    /// each other identifier of the group that names a local value in scope.
    fn macro_call(&mut self, group: SyntaxNode<'_>) {
        let source = group.source();
        for element in group.children() {
            if let Element::Token(Kind::Literal(form), range) = element {
                self.format(form, source, &range);
            }
        }
        // The arguments of an opened group. `matches!` has a pattern, and its names end with the group.
        if group
            .child_nodes()
            .any(|part| !matches!(part.kind(), N::TokenTree | N::Argument))
        {
            let mark = self.mark();
            group.child_nodes().for_each(|part| self.expr(part));
            self.reset(mark, group.range().end);
            return;
        }
        if let Some(tree) = group.parse_expression() {
            self.expr(tree.root());
            return;
        }
        let tokens: Vec<_> = (group.tokens())
            .filter(|(kind, _)| !matches!(kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
            .collect();
        let mut arguments = group.descendants().filter(|n| n.kind() == N::Argument).peekable();
        let mut end = 0;
        for (index, (kind, range)) in tokens.iter().enumerate() {
            if range.start < end {
                continue;
            }
            // An argument can hold a call with arguments of its own.
            while arguments.next_if(|n| n.range().start < range.start).is_some() {}
            if let Some(argument) = arguments.next_if(|n| n.range().start == range.start) {
                end = argument.range().end;
                self.sequence(argument, &significant(argument));
                continue;
            }
            let member = index
                .checked_sub(1)
                .and_then(|before| tokens.get(before))
                .is_some_and(|(kind, _)| *kind == Kind::Punct(b'.'));
            let named = matches!(kind, Kind::Ident | Kind::RawIdent)
                || *kind == Kind::Keyword && source.get(range.clone()) == Some(b"self".as_slice());
            if named && !member {
                self.used(Space::Value, source, range);
            }
        }
    }

    /// The inline arguments of a format string. An invalid placeholder hides no other one.
    fn format(&mut self, form: Literal, source: &[u8], range: &Range<usize>) {
        let text = source
            .get(range.clone())
            .and_then(|text| core::str::from_utf8(text).ok());
        let Some(placeholders) = text.and_then(|text| form.placeholders(text)) else {
            return;
        };
        for argument in placeholders
            .flatten()
            .flat_map(|p| [Some(p.value), p.precision, p.width])
            .flatten()
        {
            if matches!(argument.position, Position::Name(_)) {
                self.used(
                    Space::Value,
                    source,
                    &(range.start + argument.range.start..range.start + argument.range.end),
                );
            }
        }
    }
}
