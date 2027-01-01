//! The ported Clippy rules on a crate with its types. Each module gives rows of rules, and one walk of a file calls them.
//! A rule that misses a fact stays silent. The driver decides each project result, and a proposal authorizes no write.

mod amounts;
mod arithmetic;
mod attributes;
mod bindings;
mod body;
mod booleans;
mod borrows;
mod branches;
mod casts;
mod collections;
mod comparisons;
mod copies;
mod defaults;
mod definitions;
mod disallowed;
mod docs;
mod eager;
mod equal;
mod expressions;
mod external;
mod flow;
mod format;
mod futures;
mod gaps;
mod imports;
mod indexing;
mod iterators;
mod layout;
mod lengths;
mod lets;
mod lifetimes;
mod literals;
mod loops;
mod maps;
mod matches;
mod members;
mod methods;
mod minimum;
mod modules;
mod must_use;
mod numbers;
mod operands;
mod operators;
mod options;
mod package;
mod pairs;
mod parameters;
mod patterns;
mod platform;
mod ranges;
mod reachability;
mod recursion;
mod references;
mod repetitions;
mod returns;
mod settings;
mod signatures;
mod spacing;
mod spans;
mod spelling;
mod standard;
mod statements;
mod storage;
mod strings;
mod stripping;
mod temporaries;
mod text;
mod traits;
mod types;
mod units;
mod unwraps;
mod variants;
mod versions;

use std::{borrow::Cow, cell::OnceCell, collections::BTreeMap, ops::Range};

use crate::{Level, attribute::trivia, clippy::config::ClippyConfig};
use rsc_analysis::method_name;
use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};
use text::{receiver, written};

use body::Body;
use package::Levels;
pub use package::{Found, Package, check_crate};

type Node<'a> = SyntaxNode<'a>;
type Span = Range<usize>;

// How sure the driver is of an edit, in its own words.
const MACHINE: &str = "MachineApplicable";
const REVIEW: &str = "MaybeIncorrect";
const PLACEHOLDERS: &str = "HasPlaceholders";
const UNSPECIFIED: &str = "Unspecified";

/// A finding of a rule. The host decides whether one of its edits can change a file.
#[derive(Debug)]
pub struct Finding {
    /// The name of the rule in the pinned catalog.
    pub rule: &'static str,
    /// The primary range, in bytes of the file.
    pub range: Range<usize>,
    /// The primary message.
    pub message: Cow<'static, str>,
    /// The reason that `clippy.toml` gives for a disallowed name.
    pub note: Option<String>,
    /// The edits that the driver proposes: the range, the applicability and the new text of each one.
    pub edits: Vec<(Range<usize>, &'static str, String)>,
    /// Whether the edit is known to keep the behavior: it calls only methods of the library or deletes an import that no
    /// path uses, and it removes no panic and no comment. Only the rules on elements, iterators and imports prove it.
    pub proved: bool,
    /// The proved text of an edit whose driver proposal does not compile.
    pub correction: Option<String>,
}

/// A finding with the conditions that [`check_crate`] tests.
#[derive(Debug)]
struct Report {
    finding: Finding,
    // Each edit is a choice of its own. The edits of another finding belong together.
    alternatives: bool,
    // The minor number of the Rust 1.x version that this form of the rule needs. `check_crate` drops the finding below
    // that version.
    since: u32,
    // A macro can supply the diagnostic range while its call supplies the lint level.
    level_at: usize,
    // Another place whose lint level also decides, such as the type of a method or the module of an item: the index of
    // its file and its offset. `check_crate` drops the finding when the rule is off there.
    definition: Option<(usize, usize)>,
}

impl Report {
    fn new(rule: &'static str, message: impl Into<Cow<'static, str>>, range: Span) -> Self {
        let message = message.into();
        Self {
            level_at: range.end.saturating_sub(1).max(range.start),
            finding: Finding {
                rule,
                range,
                message,
                note: None,
                edits: Vec::new(),
                proved: false,
                correction: None,
            },
            alternatives: false,
            since: 0,
            definition: None,
        }
    }

    fn since(&mut self, minor: u32) -> &mut Self {
        self.since = minor;
        self
    }
    fn proved(&mut self, safe: bool) -> &mut Self {
        self.finding.proved = safe;
        self
    }
    fn replace(&mut self, mode: &'static str, text: impl Into<String>) {
        self.edit(self.finding.range.clone(), mode, text);
    }
    fn edit(&mut self, span: Span, mode: &'static str, text: impl Into<String>) {
        self.finding.edits = vec![(span, mode, text.into())];
    }
    fn parts(&mut self, mode: &'static str, parts: Vec<(Span, String)>) {
        self.finding.edits = parts.into_iter().map(|(span, text)| (span, mode, text)).collect();
    }
    fn alternatives(&mut self, mode: &'static str, choices: Vec<(Span, String)>) {
        self.parts(mode, choices);
        self.alternatives = true;
    }
    fn choices(&mut self, mode: &'static str, choices: Vec<Vec<(Span, String)>>) {
        self.alternatives(mode, choices.into_iter().flatten().collect());
    }
}

#[derive(Default)]
struct Output(Vec<Report>);

impl Output {
    fn add(&mut self, rule: &'static str, message: impl Into<Cow<'static, str>>, span: Span) -> &mut Report {
        self.0.push(Report::new(rule, message, span));
        self.0.last_mut().expect("just inserted a diagnostic")
    }
}

/// A check with the names of the rules that it can report, below `clippy::`. The walk calls it when one of these rules
/// can be on.
struct Row(&'static str, Check);

impl Row {
    fn rules(&self) -> impl Iterator<Item = &'static str> {
        self.0.split(' ')
    }
}

/// What the walk calls, and for which nodes.
enum Check {
    /// One time for each file.
    File(OnFile),
    /// Each node of these forms.
    Node(&'static [Form], OnNode),
    /// Each node of these forms in a body or in an array length of its signature.
    Body(&'static [Form], OnBody),
}

type OnFile = for<'a> fn(&Cx<'a>, &mut Output);
type OnNode = for<'a> fn(&Cx<'a>, Node<'a>, &mut Output);
type OnBody = for<'a> fn(&Body<'a>, Node<'a>, &mut Output);

/// A node in the walk of a file, with the facts that a rule reads there.
#[derive(Clone, Copy)]
struct Cx<'a> {
    krate: &'a Krate<'a>,
    config: &'a ClippyConfig,
    file: usize,
    root: Node<'a>,
    // The minor number of the minimum Rust 1.x version at the node, `u32::MAX` when nothing states one.
    minor: u32,
    // The items around the node: the innermost and the outermost item, the innermost and the outermost function.
    item: Option<Node<'a>>,
    top: Option<Node<'a>>,
    inner: Option<Node<'a>>,
    outer: Option<Node<'a>>,
}

/// The facts of a crate that its rules read. Each fact is made one time.
struct Krate<'a> {
    facts: &'a rsc_resolve::Crate<'a>,
    types: &'a rsc_analysis::Types<'a>,
    package: &'a Package<'a>,
    levels: &'a Levels<'a>,
    files: Vec<File<'a>>,
    // The names of the local macros that `#[clippy::format_args]` marks.
    marked: Vec<&'a str>,
    // The crates that a `#[macro_use] extern crate` of the crate root names. Their exported macros are in scope in each
    // module.
    macro_use: Vec<&'a str>,
    // Whether the crate root states `#![no_std]`. An attribute that the host cannot decide gives no answer.
    no_std: Option<bool>,
}

// Reserve type storage only for bodies that a rule reads.
type Item<'a> = (Node<'a>, OnceCell<Option<Box<rsc_analysis::Typed<'a>>>>);

struct File<'a> {
    // The parent of each node.
    parents: Vec<u32>,
    // Items and macro arguments that move to another body, in order of their first byte.
    items: Vec<Item<'a>>,
    // The `use` items, in the order of the source, and the names in scope of the marked macros of other crates.
    uses: Vec<Node<'a>>,
    macros: Vec<(String, &'a str)>,
    scopes: minimum::Scopes,
}

impl<'a> File<'a> {
    fn item(&self, start: usize) -> Option<&Item<'a>> {
        let i = self
            .items
            .binary_search_by_key(&start, |(node, _)| node.range().start)
            .ok()?;
        self.items.get(i)
    }
}

impl<'a> Krate<'a> {
    fn new(
        facts: &'a rsc_resolve::Crate<'a>,
        types: &'a rsc_analysis::Types<'a>,
        package: &'a Package<'a>,
        levels: &'a Levels<'a>,
    ) -> Self {
        let mut stated = Vec::new();
        let mut macro_use = Vec::new();
        if let Some((_, tree)) = facts.files().next() {
            for n in tree.root().child_nodes() {
                if n.kind() == N::Attribute && src(n).starts_with('#') && src(n).contains("no_std") {
                    stated.push(n);
                } else if form(n) == Form::ExternCrate
                    && n.child_nodes()
                        .any(|a| a.kind() == N::Attribute && src(a) == "#[macro_use]")
                {
                    macro_use.extend(name(n));
                }
            }
        }
        let patch = match package.config.msrv() {
            Some([1, _, patch]) => u32::try_from(patch).unwrap_or(0),
            _ => package.patch,
        };
        let minor = package.config.msrv().filter(|v| v[0] == 1);
        let minor = minor.map_or(package.minor, |v| u32::try_from(v[1]).unwrap_or(u32::MAX));
        let mut marked = Vec::new();
        let mut files: Vec<File<'a>> = Vec::new();
        for (file, (_, tree)) in facts.files().enumerate() {
            // A file has the version of its `mod` item, which stands in an earlier file.
            let around = facts
                .declaration(file)
                .and_then(|(parent, offset)| Some(files.get(parent)?.scopes.at(offset)));
            // The walk visits each owner before its arguments. A moved argument can itself own another argument.
            let mut open: Vec<Node<'_>> = Vec::new();
            let mut items: Vec<Item<'_>> = Vec::new();
            for n in tree
                .root()
                .descendants()
                .filter(|n| matches!(n.kind(), N::Item | N::Argument))
            {
                while open.pop_if(|p| p.positions().end <= n.positions().start).is_some() {}
                if n.kind() == N::Argument && !types.moved(file, n, open.last().copied()) {
                    continue;
                }
                if n.kind() == N::Item {
                    marked.extend(marked_macro(n, false));
                }
                open.push(n);
                // An item can start at the first byte of its argument. The inner node owns that byte.
                items.pop_if(|(prior, _)| prior.range().start == n.range().start);
                items.push((n, OnceCell::new()));
            }
            let uses: Vec<_> = items.iter().map(|i| i.0).filter(|i| form(*i) == Form::Use).collect();
            files.push(File {
                parents: tree.parents(),
                macros: format::bound(&uses, &macro_use, package.macros),
                uses,
                items,
                scopes: minimum::Scopes::read(tree.root(), around.unwrap_or((minor, patch))),
            });
        }
        Self {
            facts,
            types,
            package,
            levels,
            files,
            marked,
            macro_use,
            no_std: match (facts.library(), stated.as_slice()) {
                (Some(library), _) => Some(library == "core"),
                (None, []) => Some(false),
                (None, [a]) if src(*a).split_whitespace().collect::<String>() == "#![no_std]" => Some(true),
                _ => None,
            },
        }
    }
}

impl<'a> Cx<'a> {
    // Whether the level of a rule at a byte of the file is not `allow`. An expected rule is on.
    fn on(&self, rule: &str, at: usize) -> bool {
        let level = |e| self.krate.levels.at(self.krate.facts, self.file, e, at);
        crate::catalog::clippy(rule).is_some_and(|e| level(e) != Some(Level::Allow))
    }

    // An integer of `clippy.toml`, or its pinned default.
    fn limit(&self, key: &str) -> usize {
        let value = self.config.integer(key).unwrap_or(u64::MAX);
        usize::try_from(value).unwrap_or(usize::MAX)
    }

    // The nodes around a node of the file, the innermost first.
    fn parents<'n>(&self, n: Node<'n>) -> impl Iterator<Item = Node<'n>> + use<'n, 'a> {
        let parents = &*self.krate.files[self.file].parents;
        let own = n.shares_tree(self.root);
        std::iter::successors(own.then(|| n.parent(parents)).flatten(), |p| p.parent(parents))
    }

    // The smallest node that contains the name in this file.
    fn holding(&self, name: &Span) -> Option<Node<'a>> {
        let (_, tree) = self.krate.facts.files().nth(self.file)?;
        tree.holding(name, &self.krate.files[self.file].parents)
    }

    // A comment can separate `mut` from its binding. An unknown binding proves neither case.
    fn binding_mutable(&self, name: &Span) -> Option<bool> {
        let node = self.holding(name)?;
        let pattern = std::iter::once(node)
            .chain(self.parents(node))
            .find(|p| matches!(p.kind(), N::Pattern | N::Parameter))?;
        Some(word(pattern, "mut"))
    }

    // The nodes around a node up to and with `end`, the innermost first.
    fn between<'n>(&self, end: Node<'_>, n: Node<'n>) -> impl Iterator<Item = Node<'n>> + use<'n, 'a> {
        let from = end.positions().start;
        self.parents(n).take_while(move |p| p.positions().start >= from)
    }

    // The range of a loop or a block with its label, and that label. The label is a token of the node around it.
    fn looped(&self, n: Node<'_>) -> (Span, Option<Span>) {
        let label = self.parents(n).next().and_then(|p| {
            p.children()
                .take_while(|c| !matches!(c, Element::Node(c) if c.range() == n.range()))
                .filter_map(|c| match c {
                    Element::Token(Kind::Lifetime | Kind::RawLifetime, r) => Some(r),
                    _ => None,
                })
                .last()
        });
        let mut span = n.range();
        if let Some(label) = &label {
            span.start = label.start;
        }
        (span, label)
    }

    // The expression with the parentheses around it. rustc gives a parenthesized expression the range of its parentheses
    // and no node of its own.
    fn enclosed<'n>(&self, n: Node<'n>) -> Node<'n> {
        let around = self.parents(n).take_while(|p| bare(*p).range() != p.range());
        around.last().unwrap_or(n)
    }

    // The range of an expression as the driver reports it, with the parentheses around it.
    fn span(&self, n: Node<'_>) -> Span {
        self.enclosed(n).range()
    }

    // The `if` whose `else` holds this `if`.
    fn chained<'n>(&self, n: Node<'n>) -> Option<Node<'n>> {
        let next = |p: &Node<'_>| {
            branches(*p)
                .and_then(|(_, _, no)| no)
                .is_some_and(|e| e.range() == n.range())
        };
        self.parents(n).next().filter(next)
    }

    // The function whose outermost block holds a statement, and that block.
    fn owner<'n>(&self, s: Node<'n>) -> Option<(Node<'n>, Node<'n>)> {
        let mut around = self.parents(s);
        let block = around.next().filter(|b| b.kind() == N::Block)?;
        Some((around.next().filter(|f| function(*f))?, block))
    }

    // The types of the expressions of a function of the file.
    fn typed(&self, f: Node<'_>) -> Option<&'a rsc_analysis::Typed<'a>> {
        let (f, typed) = self.krate.files[self.file].item(f.range().start)?;
        typed
            .get_or_init(|| rsc_analysis::Typed::of(self.krate.types, self.file, *f).map(Box::new))
            .as_deref()
    }

    // Whether the source writes the first node around `n` that passes the test. The rules of a macro can write the nodes
    // around its arguments, and an unknown one gives no.
    fn authored(&self, n: Node<'_>, test: impl Fn(Node<'_>) -> bool) -> bool {
        let written = self.parents(n).find(|p| p.kind() == N::Argument || test(*p));
        written.filter(|p| p.kind() == N::Argument).is_none_or(|argument| {
            let types = self.krate.types;
            let mut around = types.around(self.file, &argument.range()).skip(1);
            around
                .find(|(_, p)| test(*p))
                .is_some_and(|(file, p)| types.authored(file, p))
        })
    }

    // The place at the start of another file of the crate.
    fn other(&self, file: usize) -> Option<Self> {
        let (_, tree) = self.krate.facts.files().nth(file)?;
        Some(Self {
            file,
            root: tree.root(),
            item: None,
            top: None,
            inner: None,
            outer: None,
            ..*self
        })
    }

    // The facts of an item, a member, a field or a variant of the file. Inactive code has none.
    fn facts(&self, n: Node<'_>) -> Option<rsc_resolve::Item> {
        self.krate.facts.item(self.file, n)
    }

    // The item of the crate that starts at this byte of a file.
    fn definition(&self, file: usize, start: usize) -> Option<Node<'a>> {
        self.krate.files.get(file)?.item(start).map(|(item, _)| *item)
    }

    // An item can disable the prelude of its module, also across file boundaries.
    fn implicit_prelude(&self, item: Node<'_>) -> bool {
        let facts = self.krate.facts;
        let start = item.range().start;
        // Each declaring module is in an earlier file.
        std::iter::successors(Some((self.file, start)), |(file, _)| facts.declaration(*file))
            .take(self.file + 1)
            .all(|(file, offset)| {
                let Some(n) = self.definition(file, offset) else {
                    return false;
                };
                let parents = &self.krate.files[file].parents;
                !std::iter::successors(Some(n), |i| i.parent(parents)).any(|i| {
                    i.child_nodes().any(|a| {
                        a.kind() == N::Attribute
                            && token(a, "no_implicit_prelude").is_some()
                            && facts.active(file, &a.range()) != Some(false)
                    })
                })
            })
    }

    // The item that adds the file to the crate, in the tree of another file. The crate root has none.
    fn declaring(&self) -> Option<Node<'a>> {
        let (file, start) = self.krate.facts.declaration(self.file)?;
        self.definition(file, start)
    }

    // Whether a `mod` item written `pub` holds the file at some depth.
    fn public_module(&self) -> bool {
        let Some((file, start)) = self.krate.facts.declaration(self.file) else {
            return false;
        };
        let Some(item) = self
            .definition(file, start)
            .and_then(|n| self.krate.facts.item(file, n))
        else {
            return false;
        };
        let public = |i: rsc_resolve::Item| i.nominal == rsc_resolve::Visibility::Public;
        public(item)
            || std::iter::successors(Some(item.module), |m| self.krate.facts.parent(*m))
                .any(|m| self.krate.facts.module(m).is_some_and(public))
    }

    // The node is active in the configuration of the host. A `cfg` that the host cannot decide counts as inactive.
    fn active(&self, n: Node<'_>) -> bool {
        self.krate.facts.active(self.file, &n.range()) == Some(true)
    }

    // The source of the crate exports the definition at the re-exported level.
    fn public(&self, n: Node<'_>) -> bool {
        self.facts(n)
            .and_then(|i| i.effective)
            .is_some_and(|e| e.reexported == rsc_resolve::Visibility::Public)
    }

    /// Whether `#[doc(hidden)]` stands on an item around the `mod` item that adds this file, or with `chain` on any
    /// module above it. rustc merges the attributes of `mod m;` with the inner attributes of `m.rs`.
    fn hidden(&self, chain: bool) -> bool {
        if chain {
            self.above(|n| n.kind() == N::Item && hidden_item(n))
        } else {
            self.declaring().is_some_and(hidden_item)
        }
    }

    // Check the nodes that contain this byte, from the innermost to the file.
    fn within(&self, at: usize, test: fn(Node<'_>) -> bool) -> bool {
        self.holding(&(at..at + 1))
            .is_some_and(|n| std::iter::once(n).chain(self.parents(n)).any(test))
    }

    // Each declaring module inherits the attributes of its enclosing scopes.
    fn above(&self, test: fn(Node<'_>) -> bool) -> bool {
        let parent = |file| self.krate.facts.declaration(file);
        std::iter::successors(parent(self.file), |(file, _)| parent(*file))
            .take(64)
            .any(|(file, start)| self.other(file).is_some_and(|cx| cx.within(start, test)))
    }

    // No source and no macro output can export the definition. Partial facts prove no absence.
    fn private(&self, n: Node<'_>) -> bool {
        self.krate.facts.partial().is_none()
            && self.facts(n).is_some_and(|i| {
                i.largest
                    .is_none_or(|e| e.reexported != rsc_resolve::Visibility::Public)
            })
    }
}

/// The kind of a node, with the keyword or the ending that decides what an item or an expression is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Form {
    File,
    Attribute,
    Visibility,
    Generics,
    TypeParameter,
    LifetimeParameter,
    Where,
    Parameter,
    Field,
    Block,
    Statement,
    Path,
    Type,
    Pattern,
    PatternField,
    Literal,
    Prefix,
    Binary,
    Range,
    Aggregate,
    Let,
    LetChain,
    Condition,
    Operator,
    TokenTree,
    Argument,
    Error,
    // Items.
    Fn,
    Const,
    Static,
    Struct,
    Enum,
    Union,
    Trait,
    Impl,
    Mod,
    Use,
    Alias,
    ExternCrate,
    ExternBlock,
    MacroRules,
    /// A macro call or another item.
    Item,
    // Postfix expressions.
    Call,
    Method,
    Member,
    Index,
    Try,
    // Expressions with a keyword, closures and macro calls.
    If,
    Match,
    For,
    While,
    Loop,
    Jump,
    Closure,
    /// An `async` block.
    Async,
    /// A macro call.
    Macro,
    /// Another expression, such as an `unsafe` block.
    Expression,
}

const FORMS: usize = Form::Expression as usize + 1;

fn form(n: Node<'_>) -> Form {
    match n.kind() {
        N::File => Form::File,
        N::Item => item_form(n),
        N::Attribute => Form::Attribute,
        N::Visibility => Form::Visibility,
        N::Generics => Form::Generics,
        N::TypeParameter => Form::TypeParameter,
        N::LifetimeParameter => Form::LifetimeParameter,
        N::Where => Form::Where,
        N::Parameter => Form::Parameter,
        N::Field => Form::Field,
        N::Block => Form::Block,
        N::Statement => Form::Statement,
        N::Path => Form::Path,
        N::Type => Form::Type,
        N::Pattern => Form::Pattern,
        N::PatternField => Form::PatternField,
        N::Literal => Form::Literal,
        N::Prefix => Form::Prefix,
        N::Binary => Form::Binary,
        N::Range => Form::Range,
        N::Postfix => match n.text().last() {
            Some(b')') if n.method_receiver().is_some() => Form::Method,
            Some(b')') => Form::Call,
            Some(b']') => Form::Index,
            Some(b'?') => Form::Try,
            _ => Form::Member,
        },
        N::Aggregate => Form::Aggregate,
        N::Expression => expression_form(n),
        N::Let => Form::Let,
        N::LetChain => Form::LetChain,
        N::Condition => Form::Condition,
        N::Operator => Form::Operator,
        N::TokenTree => Form::TokenTree,
        N::Argument => Form::Argument,
        N::Error => Form::Error,
    }
}

// The significant tokens of the node itself, and none for each child node other than an attribute.
fn marks(n: Node<'_>) -> impl Iterator<Item = Option<&str>> {
    n.children().filter_map(move |c| match c {
        Element::Node(a) => (a.kind() != N::Attribute).then_some(None),
        Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => None,
        Element::Token(_, r) => Some(Some(slice(n, r))),
    })
}

fn item_form(n: Node<'_>) -> Form {
    let mut constant = false;
    let mut external = false;
    // The visibility is a node. Each other step reads a keyword before the name.
    for mark in marks(n).flatten() {
        return match mark {
            "const" => {
                constant = true;
                continue;
            }
            "extern" => {
                external = true;
                continue;
            }
            "unsafe" | "async" | "safe" | "default" | "auto" | "gen" => continue,
            "fn" => Form::Fn,
            "static" => Form::Static,
            "struct" => Form::Struct,
            "enum" => Form::Enum,
            "union" => Form::Union,
            "trait" => Form::Trait,
            "impl" => Form::Impl,
            "mod" => Form::Mod,
            "use" => Form::Use,
            "type" => Form::Alias,
            "macro_rules" => Form::MacroRules,
            "crate" if external => Form::ExternCrate,
            "{" if external => Form::ExternBlock,
            _ if external && mark.starts_with(['"', 'r']) => continue,
            _ if constant => Form::Const,
            _ => Form::Item,
        };
    }
    Form::Item
}

fn expression_form(n: Node<'_>) -> Form {
    let mut marks = marks(n);
    match marks.next() {
        Some(None) => Form::Macro,
        Some(Some(mark)) => match mark {
            "if" => Form::If,
            "match" => Form::Match,
            "for" => Form::For,
            "while" => Form::While,
            "loop" => Form::Loop,
            "return" | "break" | "continue" => Form::Jump,
            "|" | "move" | "static" => Form::Closure,
            "async" if marks.any(|m| m == Some("|")) => Form::Closure,
            "async" => Form::Async,
            _ => Form::Expression,
        },
        None => Form::Expression,
    }
}

// Whether each part of a type is known.
fn certain(ty: &rsc_analysis::Ty) -> bool {
    use rsc_analysis::Ty;
    match ty {
        Ty::Unknown => false,
        Ty::Ref(_, inner) | Ty::Slice(inner) | Ty::Array(inner, _) => certain(inner),
        Ty::Tuple(parts) | Ty::Std(_, parts) | Ty::Local(_, _, parts) => parts.iter().all(certain),
        Ty::Param(_) | Ty::Other(_) => true,
    }
}

/// The names of the macros that `#[clippy::format_args]` marks in one source file of a dependency: each `macro_rules!`
/// item with `#[macro_export]`. The pinned driver treats a call of such a macro as a call of `format_args!`. A file
/// that does not name the attribute is not parsed.
#[must_use]
pub fn format_macros(source: &[u8]) -> Vec<String> {
    const MARK: &[u8] = b"clippy::format_args";
    if !source.windows(MARK.len()).any(|w| w == MARK) {
        return Vec::new();
    }
    let tree = rsc_syntax::parse(source, rsc_syntax::Edition::E2021);
    nodes(tree.root(), N::Item)
        .filter_map(|i| marked_macro(i, true))
        .map(str::to_owned)
        .collect()
}

fn marked_macro(item: Node<'_>, exported: bool) -> Option<&str> {
    if name(item) != Some("macro_rules") {
        return None;
    }
    let attrs = || item.child_nodes().filter(|a| a.kind() == N::Attribute).map(src);
    if attrs().any(|a| a == "#[clippy::format_args]") && (!exported || attrs().any(|a| a.starts_with("#[macro_export")))
    {
        return title(item).map(|r| slice(item, r));
    }
    None
}

fn src(node: Node<'_>) -> &str {
    slice(node, node.range())
}
fn slice(node: Node<'_>, span: Span) -> &str {
    node.slice(span).expect("token boundaries in valid text")
}
fn child(n: Node<'_>, k: N) -> Option<Node<'_>> {
    n.child_nodes().find(|c| c.kind() == k)
}
fn first(n: Node<'_>) -> Option<Node<'_>> {
    n.child_nodes().next()
}
fn arg(n: Node<'_>) -> Option<Node<'_>> {
    n.child_nodes().nth(1)
}
fn one(n: Node<'_>) -> Option<Node<'_>> {
    let mut it = n.child_nodes();
    let c = it.next()?;
    it.next().is_none().then_some(c)
}
fn inner(n: Node<'_>) -> Option<Node<'_>> {
    one(n).and_then(one)
}
// The value in parentheses. The tuple `(x,)` keeps its own.
fn bare(n: Node<'_>) -> Node<'_> {
    if n.kind() == N::Aggregate && src(n).starts_with('(') && !word(n, ",") {
        one(n).unwrap_or(n)
    } else {
        n
    }
}
// The value in each level of parentheses.
fn unwrapped(n: Node<'_>) -> Node<'_> {
    let mut n = n;
    // Each step enters a child, so the depth of the tree bounds the loop.
    while bare(n).range() != n.range() {
        n = bare(n);
    }
    n
}
fn op<'a>(n: Node<'a>, symbol: &str) -> Option<(Node<'a>, Node<'a>)> {
    let [a, o, b] = binary(bare(n))?;
    (src(o) == symbol).then_some((a, b))
}
// The value of a block that holds nothing else, through nested blocks.
fn unblocked(n: Node<'_>) -> Node<'_> {
    let mut n = n;
    while n.kind() == N::Block
        && let Some(statement) = one(n).filter(|s| !src(*s).ends_with(';'))
        && let Some(value) = one(statement)
    {
        n = value;
    }
    n
}
fn method<'a>(n: Node<'a>, name: &str) -> Option<Node<'a>> {
    if method_name(n)? == name {
        n.method_receiver()
    } else {
        None
    }
}
fn identifier(n: Node<'_>) -> bool {
    matches!(n.single_token(), Some(Kind::Ident | Kind::RawIdent))
}
// A local, a field chain of one or an integer literal. It has no call, no index and no side effect.
fn place(n: Node<'_>) -> bool {
    src(n)
        .split('.')
        .all(|field| field != "await" && field.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

// Only two unguarded arms can become a binding with an early exit.
fn option_match<'a>(n: Node<'a>, exit: &str) -> Option<(Node<'a>, Node<'a>, Node<'a>)> {
    let mut parts = n.child_nodes();
    let (value, some, body, none, tail) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    let bound = child(some, N::Pattern)?;
    (parts.next().is_none()
        && word(n, "match")
        && identifier(bound)
        && src(some).starts_with("Some(")
        && src(none) == "None"
        && src(tail) == exit)
        .then_some((value, bound, body))
}

fn ident(n: Node<'_>) -> Option<Span> {
    n.children().find_map(|c| match c {
        Element::Token(Kind::Ident, r) => Some(r),
        _ => None,
    })
}
fn name(n: Node<'_>) -> Option<&str> {
    Some(slice(n, ident(n)?))
}
// The name of an item, a field or a variant. `macro_rules` and `union` stand before the name.
fn title(n: Node<'_>) -> Option<Span> {
    let mut names = n.children().filter_map(|c| match c {
        Element::Token(Kind::Ident, r) => Some(r),
        _ => None,
    });
    names.next().and_then(|r| {
        if matches!(slice(n, r.clone()), "macro_rules" | "union") {
            names.next()
        } else {
            Some(r)
        }
    })
}
// Whether a token of the node itself has this text.
#[inline]
fn word(n: Node<'_>, w: &str) -> bool {
    n.children().any(|c| match c {
        Element::Token(_, r) => r.len() == w.len() && n.source()[r] == *w.as_bytes(),
        Element::Node(_) => false,
    })
}
/// `#[doc(hidden)]`, also in a list such as `#[doc(hidden, alias = "x")]`.
fn doc_hidden(a: Node<'_>) -> bool {
    if !src(a).starts_with('#') {
        return false;
    }
    let text: String = src(a).chars().filter(|c| !c.is_whitespace()).collect();
    text.strip_prefix("#![")
        .or_else(|| text.strip_prefix("#["))
        .and_then(|t| t.strip_prefix("doc("))
        .and_then(|t| t.strip_suffix(")]"))
        .is_some_and(|list| list.split(',').any(|p| p == "hidden"))
}
fn hidden_item(n: Node<'_>) -> bool {
    n.child_nodes().any(|a| a.kind() == N::Attribute && doc_hidden(a))
}
// A restricted form such as `pub(crate)` never exports the item.
fn exported(n: Node<'_>) -> Option<Node<'_>> {
    child(n, N::Visibility).filter(|v| src(*v) == "pub")
}
// The visibility of a `pub` item that the crate exports.
fn open<'a>(n: Node<'a>, cx: &Cx<'_>) -> Option<Node<'a>> {
    exported(n).filter(|_| cx.public(n))
}
// Clippy reports an item without its attributes and documentation.
fn declared(n: Node<'_>) -> Span {
    let r = n.range();
    let start = n.children().find_map(|c| match c {
        Element::Node(v) if v.kind() != N::Attribute => Some(v.range().start),
        Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) | Element::Node(_) => None,
        Element::Token(_, t) => Some(t.start),
    });
    start.unwrap_or(r.start)..r.end
}
// The name that a node of a pattern binds: the name token of the binding with its `ref` or `mut`.
// A name that starts with an uppercase letter is a constant or a constructor.
fn bound_name(p: Node<'_>) -> Option<Span> {
    let last = || {
        let names = p.children().filter_map(|c| match c {
            Element::Token(Kind::Ident | Kind::RawIdent, r) => Some(r),
            _ => None,
        });
        names.last()
    };
    let head = || first(p).filter(|path| path.kind() == N::Path && identifier(*path));
    let token = match p.kind() {
        N::Pattern if first(p).is_none() => last().filter(|_| word(p, "mut") || word(p, "ref")),
        N::PatternField if first(p).is_none() => last(),
        N::Pattern | N::PatternField if arg(p).is_none() || word(p, "@") => head().map(|path| path.range()),
        _ => None,
    }?;
    (!slice(p, token.clone()).starts_with(char::is_uppercase)).then_some(token)
}
// Each name that a pattern binds, with its binding.
fn bound(pattern: Node<'_>) -> Vec<(Span, Node<'_>)> {
    pattern
        .descendants()
        .filter_map(|p| Some((bound_name(p)?, p)))
        .collect()
}
fn items(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child_nodes().filter(|c| c.kind() == N::Item)
}
fn params(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child_nodes().filter(|c| c.kind() == N::Parameter)
}
// The declared type of parameter `key`. A binding of the body that shadows it, or a partial walk, gives none.
fn ty<'a>(item: Node<'a>, key: &str) -> Option<&'a str> {
    let p = params(item).find(|p| first(*p).is_some_and(|v| src(v).trim_start_matches("mut ") == key))?;
    let locals = rsc_analysis::Locals::of(item);
    let shadowed = (0..).map_while(|i| locals.get(i)).any(|l| {
        l.kind == rsc_analysis::LocalKind::Binding && item.source().get(l.name.clone()) == Some(key.as_bytes())
    });
    (!shadowed && !locals.partial()).then(|| child(p, N::Type).map(src))?
}
// The target of a reference type, and whether the reference is `&mut`.
fn target(t: &str) -> Option<(&str, bool)> {
    let rest = t.strip_prefix('&')?.trim_start();
    let rest = rest.strip_prefix('\'').map_or(rest, |l| {
        l.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')
            .trim_start()
    });
    Some(
        rest.strip_prefix("mut ")
            .map_or((rest, false), |p| (p.trim_start(), true)),
    )
}
fn integer_type(t: &str) -> bool {
    rsc_analysis::INTEGERS.contains(&t)
}
fn standalone(f: Node<'_>, n: Node<'_>) -> bool {
    child(f, N::Block).is_some_and(|body| body.child_nodes().filter_map(one).any(|v| v.range() == n.range()))
}
// The condition, the then block and the `else` part of an `if`. A match arm with a guard also holds `if`, but no block
// follows its condition (heapless, ureq).
fn branches(n: Node<'_>) -> Option<(Node<'_>, Node<'_>, Option<Node<'_>>)> {
    if n.kind() != N::Expression || !word(n, "if") {
        return None;
    }
    let mut it = n.child_nodes();
    Some((one(it.next()?)?, it.next().filter(|b| b.kind() == N::Block)?, it.next()))
}
// A const function, a constant, a static or a const block. Only const functions can run in them.
fn const_context(n: Node<'_>) -> bool {
    matches!(n.kind(), N::Item | N::Expression) && (word(n, "const") || word(n, "static"))
}
// An integer literal. A path such as `_0` is no literal (criterion).
fn integer(n: Node<'_>) -> Option<u64> {
    if n.kind() == N::Path {
        return None;
    }
    let s = src(n).replace('_', "");
    if let Some(hex) = s.strip_prefix("0x") {
        u64::from_str_radix(hex, 16).ok()
    } else {
        s.parse().ok()
    }
}
fn indent(n: Node<'_>) -> &str {
    let before = slice(n, 0..n.range().start);
    let line = before.rsplit('\n').next().unwrap_or_default();
    line.get(..line.len() - line.trim_start().len()).unwrap_or_default()
}

// Restrict subranges to direct tokens or to slices of an already matched syntax node.
fn nodes(n: Node<'_>, kind: N) -> impl Iterator<Item = Node<'_>> {
    n.descendants().filter(move |x| x.kind() == kind)
}
fn fields(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child_nodes().filter(|x| x.kind() == N::Field)
}
fn sub(n: Node<'_>, part: &str) -> Option<Span> {
    let start = n.range().start + src(n).find(part)?;
    Some(start..start + part.len())
}
// The operands and the operator of a binary expression or of a range with both ends.
fn binary(n: Node<'_>) -> Option<[Node<'_>; 3]> {
    let known = matches!(n.kind(), N::Binary | N::Range);
    let mut children = n.child_nodes().filter(|c| known && c.kind() != N::Attribute);
    let [left, op, right] = [children.next()?, children.next()?, children.next()?];
    (op.kind() == N::Operator && children.next().is_none()).then_some([left, op, right])
}
// The tokens of a node without white space and comments, with their text.
fn tokens(n: Node<'_>) -> impl Iterator<Item = (&str, Span)> {
    let all = n.tokens().filter(|(kind, _)| !trivia(*kind));
    all.map(move |(_, r)| (slice(n, r.clone()), r))
}
// The tokens and the nodes directly in a node, without white space and comments, with their text.
fn parts(n: Node<'_>) -> Vec<(&str, Span)> {
    let all = n.children().filter_map(|c| match c {
        Element::Node(n) => Some(n.range()),
        Element::Token(kind, r) => (!trivia(kind)).then_some(r),
    });
    all.map(|r| (slice(n, r.clone()), r)).collect()
}
fn token(n: Node<'_>, text: &str) -> Option<Span> {
    n.tokens().find_map(|(_, r)| (slice(n, r.clone()) == text).then_some(r))
}
/// A macro group whose names are tokens and no nodes.
fn opaque(group: Node<'_>) -> bool {
    let named = |kind| matches!(kind, Kind::Ident | Kind::RawIdent | Kind::Keyword);
    let unread = |n: Node<'_>| matches!(n.kind(), N::TokenTree | N::Argument);
    group.child_nodes().all(unread) && group.tokens().any(|(kind, _)| named(kind))
}
// Clippy reports the signature of an item without its attributes and documentation.
fn signature(n: Node<'_>) -> Span {
    let r = declared(n);
    let brace = || slice(n, r.clone()).find('{').map_or(r.end, |i| r.start + i);
    let end = child(n, N::Block).map_or_else(brace, |b| b.range().start);
    r.start..r.start + slice(n, r.start..end).trim_end().len()
}
fn tail(n: Node<'_>) -> Option<Node<'_>> {
    child(n, N::Block).and_then(inner)
}
/// The value of a block: its last statement without a semicolon.
fn result(block: Node<'_>) -> Option<Node<'_>> {
    let last = block.child_nodes().last().filter(|s| s.kind() == N::Statement)?;
    let value = last.child_nodes().find(|v| v.kind() != N::Attribute);
    value.filter(|_| !word(last, ";") && !word(last, "let"))
}
fn binding(n: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    if n.kind() != N::Statement || !word(n, "let") || !word(n, "=") {
        return None;
    }
    Some((child(n, N::Pattern)?, n.child_nodes().last()?))
}
fn has_derive(n: Node<'_>, key: &str) -> Option<Span> {
    n.child_nodes()
        .filter(|a| a.kind() == N::Attribute && src(*a).starts_with("#[derive("))
        .find_map(|a| token(a, key))
}
fn symbol(text: &str) -> &str {
    text.strip_prefix("r#").unwrap_or(text)
}

// The path of a name of the standard prelude, below its crate. A primitive type has no module.
fn prelude(name: &str) -> Option<String> {
    let module = match name {
        "ToOwned" => "borrow",
        "Box" => "boxed",
        "Clone" => "clone",
        "Eq" | "Ord" | "PartialEq" | "PartialOrd" => "cmp",
        "AsMut" | "AsRef" | "From" | "Into" | "TryFrom" | "TryInto" => "convert",
        "Default" => "default",
        "Future" | "IntoFuture" => "future",
        "DoubleEndedIterator" | "ExactSizeIterator" | "Extend" | "FromIterator" | "IntoIterator" | "Iterator" => "iter",
        "Copy" | "Send" | "Sized" | "Sync" | "Unpin" => "marker",
        "align_of" | "align_of_val" | "drop" | "size_of" | "size_of_val" => "mem",
        "AsyncFn" | "AsyncFnMut" | "AsyncFnOnce" | "Drop" | "Fn" | "FnMut" | "FnOnce" => "ops",
        "Option" => "option",
        "Result" => "result",
        "String" | "ToString" => "string",
        "Vec" => "vec",
        _ => return rsc_resolve::PRELUDE.contains(&name).then(|| name.to_owned()),
    };
    Some(format!("{module}::{name}"))
}

fn occurrences(n: Node<'_>, part: &str) -> impl Iterator<Item = Span> {
    // Raw and ordinary identifiers can name the same binding. Keep their full ranges for edits.
    let name = symbol(part);
    n.tokens().filter_map(move |(kind, r)| {
        let token = slice(n, r.clone());
        let same = match kind {
            Kind::Ident | Kind::RawIdent => symbol(token) == name,
            _ => token == part,
        };
        same.then_some(r)
    })
}

fn single_use(n: Node<'_>, key: &str) -> Option<Span> {
    let mut uses = occurrences(n, key);
    let first = uses.next()?;
    uses.next().is_none().then_some(first)
}

fn two_uses(n: Node<'_>, key: &str) -> Option<(Span, Span)> {
    let mut uses = occurrences(n, key);
    let pair = (uses.next()?, uses.next()?);
    uses.next().is_none().then_some(pair)
}

fn function(n: Node<'_>) -> bool {
    n.kind() == N::Item && word(n, "fn")
}
// Whether the evaluation of an expression can have an effect, as the compiler decides for its edits. A call of a
// constructor such as `Some(x)` has none.
fn effects(n: Node<'_>) -> bool {
    match n.kind() {
        N::Path | N::Literal => false,
        N::Prefix => n.child_nodes().last().is_none_or(effects),
        N::Binary => binary(n).is_none_or(|[a, o, b]| match src(o) {
            "as" => effects(a),
            o if o.ends_with('=') && !matches!(o, "==" | "!=" | "<=" | ">=") => true,
            _ => effects(a) || effects(b),
        }),
        N::Postfix if src(n).ends_with(')') => {
            let constructor = first(n).is_some_and(|f| {
                f.kind() == N::Path
                    && src(f)
                        .rsplit("::")
                        .next()
                        .is_some_and(|s| s.starts_with(char::is_uppercase))
            });
            !constructor || n.child_nodes().skip(1).any(effects)
        }
        N::Postfix => src(n).ends_with('?') || word(n, "await") || first(n).is_none_or(effects),
        N::Aggregate => n
            .child_nodes()
            .filter(|c| !matches!(c.kind(), N::Path | N::Field))
            .any(effects),
        _ => true,
    }
}
// A closure or an async block. Its exits stay inside it.
fn closure(n: Node<'_>) -> bool {
    n.kind() == N::Expression
        && n.tokens()
            .next()
            .is_some_and(|(_, r)| matches!(slice(n, r), "|" | "move" | "async"))
}
/// The rules that read a macro call only where the source writes the node around it.
const CALLS: [&str; 17] = [
    "clippy::assert_is_empty",
    "clippy::assertions_on_result_states",
    "clippy::debug_assert_with_mut_call",
    "clippy::format_in_format_args",
    "clippy::pointer_format",
    "clippy::print_with_newline",
    "clippy::rc_clone_in_vec_init",
    "clippy::single_range_in_vec_init",
    "clippy::to_string_in_format_args",
    "clippy::uninlined_format_args",
    "clippy::unit_cmp",
    "clippy::unnecessary_debug_formatting",
    "clippy::unnecessary_trailing_comma",
    "clippy::unused_format_specs",
    "clippy::unused_io_amount",
    "clippy::useless_borrows_in_formatting",
    "clippy::write_with_newline",
];
// Whether a report is about a macro call that another macro takes as an argument. The node around that call comes from
// the outer macro, so the driver does not read it as a call. `useless_format` reads it unless the macro borrows it.
fn nested(cx: &Cx<'_>, report: &Report) -> bool {
    let (rule, span) = (report.finding.rule, &report.finding.range);
    if !CALLS.contains(&rule) && rule != "clippy::useless_format" {
        return false;
    }
    let mut chain = vec![cx.root];
    // Each step enters a child, so the depth of the tree bounds the loop.
    while let Some(next) = chain.last().and_then(|n| {
        n.child_nodes()
            .find(|c| c.range().start <= span.start && span.end <= c.range().end)
    }) {
        chain.push(next);
    }
    let Some(i) = chain.iter().rposition(|n| called(*n).is_some()) else {
        return false;
    };
    // The driver skips a statement around the call.
    let direct = |p: Node<'_>| bare(p).range() == p.range() && (p.kind() != N::Statement || word(p, "let"));
    let above = argument(chain[i], chain[..i].iter().rev().copied());
    above == Some(true) || rule != "clippy::useless_format" && (above.is_some() || !cx.authored(chain[i], direct))
}
/// Whether the macro call that takes `n` as a direct argument borrows it, as `println!` and `assert_eq!` do. `above`
/// gives the nodes around `n` from the inside.
fn argument<'a>(n: Node<'a>, above: impl Iterator<Item = Node<'a>>) -> Option<bool> {
    let mut above = above.filter(|p| bare(*p).range() == p.range());
    let mut parent = above.next()?;
    // A named argument of a format string.
    if op(parent, "=").is_some_and(|(name, _)| identifier(name)) {
        parent = above.next()?;
    }
    let first = first(parent).filter(|_| parent.kind() == N::TokenTree)?;
    Some(match called(above.next()?)? {
        "dbg" | "matches" | "vec" => false,
        "assert" | "debug_assert" | "write" | "writeln" => n.range().start >= first.range().end,
        _ => true,
    })
}
// The last name of the path of the macro that `n` calls.
fn called(n: Node<'_>) -> Option<&str> {
    let path = first(n).filter(|_| n.kind() == N::Expression && child(n, N::TokenTree).is_some())?;
    src(path).rsplit("::").next()
}
fn end_of(n: Node<'_>) -> Span {
    n.range().end..n.range().end
}

// A direct call with a single argument cannot hide another use in the receiver or a sibling argument.
fn passes(call: Node<'_>, value: Node<'_>) -> bool {
    call.kind() == N::Postfix
        && src(call).ends_with(')')
        && first(call).is_some_and(identifier)
        && arg(call).is_some_and(|v| v.range() == value.range())
        && call.child_nodes().nth(2).is_none()
}
// The last name of a path, before its arguments.
fn leaf(path: Node<'_>) -> Option<&str> {
    path.children()
        .filter_map(|c| match c {
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, r) => Some(slice(path, r)),
            _ => None,
        })
        .last()
        .filter(|_| path.kind() == N::Path)
}
fn direct_call<'a>(n: Node<'a>, path: &str) -> Option<Node<'a>> {
    (n.kind() == N::Postfix && first(n).is_some_and(|p| src(p) == path))
        .then(|| arg(n))
        .flatten()
}
fn start_of(n: Node<'_>) -> Span {
    n.range().start..n.range().start
}
