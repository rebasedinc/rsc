//! Collect the scopes, definitions, imports and macro names of one crate from its syntax trees.

use std::collections::{BTreeMap, BTreeSet};

use rsc_syntax::{Edition, Element, Kind, NodeKind as N, ParseError, SyntaxNode, SyntaxTree, list_member};

use crate::{
    Input, Rewritten, Visibility, directory,
    expand::{Form, Site},
    join,
};

/// The bound of each walk along a chain of scopes, imports or aliases.
pub(crate) const DEPTH: usize = 256;

/// The standard derives. Their implementations reach no type that the item does not name.
const DERIVES: &[&str] = &[
    "Clone",
    "Copy",
    "Debug",
    "Default",
    "Eq",
    "Hash",
    "Ord",
    "PartialEq",
    "PartialOrd",
];

/// The attributes that add no named item: the registry of the pin and the macros `alloc_error_handler`, `define_opaque`
/// and `global_allocator`. [`Attrs::meta`] reads the others.
/// It accepts each name that starts with `rustc`, because the pin reserves them.
const INERT: &[&str] = &[
    "alloc_error_handler",
    "allow",
    "allow_internal_unsafe",
    "automatically_derived",
    "cfi_encoding",
    "cold",
    "collapse_debuginfo",
    "compiler_builtins",
    "const_continue",
    "coroutine",
    "coverage",
    "crate_name",
    "crate_type",
    "custom_mir",
    "debugger_visualizer",
    "default_lib_allocator",
    "define_opaque",
    "deny",
    "deprecated",
    "doc",
    "expect",
    "export_name",
    "export_stable",
    "ffi_const",
    "ffi_pure",
    "forbid",
    "force_target_feature",
    "fundamental",
    "global_allocator",
    "ignore",
    "inline",
    "instruction_set",
    "instrument_fn",
    "lang",
    "link",
    "link_name",
    "link_ordinal",
    "link_section",
    "linkage",
    "loop_match",
    "marker",
    "may_dangle",
    "move_size_limit",
    "must_not_suspend",
    "must_use",
    "naked",
    "needs_allocator",
    "needs_panic_runtime",
    "no_builtins",
    "no_link",
    "no_main",
    "no_mangle",
    "non_exhaustive",
    "optimize",
    "panic_handler",
    "panic_runtime",
    "patchable_function_entry",
    "pattern_complexity_limit",
    "pin_v2",
    "proc_macro",
    "proc_macro_attribute",
    "proc_macro_derive",
    "profiler_runtime",
    "recursion_limit",
    "reexport_test_harness_main",
    "register_lint_tool",
    "repr",
    "sanitize",
    "should_panic",
    "stable",
    "target_feature",
    "test_runner",
    "thread_local",
    "track_caller",
    "type_length_limit",
    "unstable",
    "unstable_feature_bound",
    "unstable_removed",
    "used",
    "warn",
    "windows_subsystem",
];

/// The predefined tools of the pin. Their attributes add no item.
const TOOLS: &[&str] = &["clippy", "diagnostic", "miri", "rust_analyzer", "rustfmt"];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
/// The namespace of an item or import.
pub enum Ns {
    /// Modules, types and traits.
    Type,
    /// Functions, constants and other values.
    Value,
    /// Declarative and built-in macros.
    Macro,
}

/// The key of a binding. An underscore import has a unique non-zero `anon`.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Key<'t> {
    pub(crate) name: &'t str,
    pub(crate) ns: Ns,
    pub(crate) anon: usize,
}

/// A binding: a definition, a single import in one namespace, one name of a glob import, or an item of another crate.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Decl<'t> {
    Def(usize),
    Single(usize, Ns),
    Glob(usize, Key<'t>),
    Linked(crate::expand::Address),
    Foreign,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Space {
    Module,
    Block,
    Enum,
    Trait,
}

pub(crate) struct Scope<'t> {
    /// The scope that holds this one. The crate root has none.
    pub(crate) parent: Option<usize>,
    pub(crate) space: Space,
    /// Textual macros escape this module through `#[macro_use]`.
    pub(crate) macro_use: bool,
    /// This module or an enclosing module disables implicit names.
    pub(crate) no_prelude: bool,
    /// The definition of a module, an enum or a trait. A block has the definition of the root.
    pub(crate) def: usize,
    pub(crate) names: BTreeMap<Key<'t>, Decl<'t>>,
    /// The glob bindings that a single import shadows. The single import can still name them.
    pub(crate) shadowed: BTreeMap<Key<'t>, Decl<'t>>,
    /// The item definitions of the scope in source order.
    pub(crate) items: Vec<usize>,
    /// A glob import of an output. Before the next round it can name each word that the scope does not bind.
    pub(crate) open: Option<usize>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Transparency {
    Opaque,
    SemiOpaque,
    Transparent,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Macro {
    pub(crate) legacy: bool,
    pub(crate) features: Features,
    pub(crate) transparency: Transparency,
    /// `allow_internal_unstable(edition_panic)`. The caller of this macro selects the panic edition.
    pub(crate) edition_panic: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Features {
    pub(crate) decl_macro: bool,
    pub(crate) macro_metavar_expr: bool,
    pub(crate) macro_metavar_expr_concat: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DefKind {
    Mod(usize),
    Struct,
    Enum(usize),
    Union,
    Trait(usize),
    Alias,
    Fn,
    Const,
    Static,
    ExternCrate,
    Use,
    Impl(bool),
    Variant,
    Field,
    AssocFn,
    AssocConst,
    AssocTy,
    ForeignTy,
    Macro(Macro),
}

pub(crate) struct Def<'t> {
    pub(crate) node: SyntaxNode<'t>,
    pub(crate) file: usize,
    pub(crate) kind: DefKind,
    /// The scope that binds the definition, or that holds it when it has no binding.
    pub(crate) scope: usize,
    /// The scope that resolves the paths in its syntax.
    pub(crate) at: usize,
    /// The nearest module that holds the definition.
    pub(crate) module: usize,
    /// The visibility of its binding.
    pub(crate) nominal: Visibility,
    /// The enum, struct, variant, trait or implementation that holds a variant, field or associated item.
    pub(crate) owner: Option<usize>,
    pub(crate) children: Vec<usize>,
    /// Its own generic type and const parameters.
    pub(crate) params: Vec<&'t str>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Target {
    Unknown,
    Lexical,
    Scope(usize),
    Linked(crate::expand::Address),
    External,
    Missing,
}

pub(crate) struct Import<'t> {
    pub(crate) textual: Option<usize>,
    pub(crate) root: Option<usize>,
    pub(crate) scope: usize,
    /// The `use` item.
    pub(crate) def: usize,
    pub(crate) path: Vec<&'t str>,
    /// The path starts with `::`.
    pub(crate) global: bool,
    /// The imported name. A glob has none.
    pub(crate) name: Option<&'t str>,
    pub(crate) binding: &'t str,
    pub(crate) anon: usize,
    /// A `self` import binds the type namespace only.
    pub(crate) types: bool,
    pub(crate) nominal: Visibility,
    pub(crate) target: Target,
    /// The import found an accessible name.
    pub(crate) resolved: bool,
}

/// A macro of a textual scope, or a call. The output of a call can define macros for the code after it.
struct Textual<'t> {
    rules: Option<(&'t str, usize, Option<usize>)>,
    previous: Option<usize>,
}

impl Model<'_> {
    // Save the textual scope at each invocation. A child can name a different
    // macro from its parent, including one brought in through `#[macro_use]`.
    pub(crate) fn textual<'a>(&'a self, start: Option<usize>, name: &'a str) -> impl Iterator<Item = usize> + 'a {
        self.textual_in(start, name, None)
    }

    pub(crate) fn textual_in<'a>(
        &'a self,
        start: Option<usize>,
        name: &'a str,
        mark: Option<usize>,
    ) -> impl Iterator<Item = usize> + 'a {
        std::iter::successors(start, |&index| self.textual[index].previous)
            .take(self.textual.len())
            .filter_map(move |index| {
                let (own, def, marked) = self.textual[index].rules?;
                (own == name && marked == mark).then_some(def)
            })
    }

    /// Skip the calls that end at `start`. Each of them is complete, so each later lookup finds the macro before them.
    pub(crate) fn settle(&mut self, start: Option<usize>) {
        let mut end = start;
        while let Some(call) = end
            && self.textual[call].rules.is_none()
        {
            end = self.textual[call].previous;
        }
        let mut at = start;
        while at != end
            && let Some(call) = at
        {
            at = std::mem::replace(&mut self.textual[call].previous, end);
        }
    }
}

pub(crate) struct Model<'t> {
    textual: Vec<Textual<'t>>,
    pub(crate) features: BTreeSet<&'t str>,
    /// Source unit, file, byte and context of an opaque macro in this round.
    pub(crate) definitions: BTreeMap<(usize, usize, usize, usize), usize>,
    /// Names introduced by opaque templates cannot replace names in the enclosing scope.
    pub(crate) marked: BTreeMap<(usize, usize, Ns, &'t str), usize>,
    pub(crate) links: Option<&'t crate::expand::Links>,
    /// The path of each import that names a macro of another crate and nothing else.
    pub(crate) macros: Option<&'t BTreeSet<String>>,
    pub(crate) unavailable: BTreeMap<usize, crate::expand::Error>,
    pub(crate) sites: Vec<Site<'t>>,
    pub(crate) attributes: Vec<(usize, SyntaxNode<'t>, &'t str)>,
    pub(crate) rewritten: Rewritten,
    pub(crate) scopes: Vec<Scope<'t>>,
    pub(crate) defs: Vec<Def<'t>>,
    pub(crate) imports: Vec<Import<'t>>,
    /// Only the last prelude glob supplies implicit names. None adds names to its module.
    pub(crate) preludes: BTreeSet<usize>,
    /// The crate whose prelude the compiler adds. A `no_core` crate has none.
    pub(crate) library: Option<&'static str>,
    /// Each `#[macro_use]` crate in source order, with the names that its attribute lists. No list means all macros.
    pub(crate) macro_crates: Vec<(usize, Vec<&'t str>)>,
    /// Definition index to compiler operation. A re-export can change the path to the definition.
    pub(crate) builtins: BTreeMap<usize, &'t str>,
    /// The names that the output of an unexpanded macro can write.
    pub(crate) seeds: BTreeSet<&'t str>,
    /// Each definition whose binding a later definition of its name replaced. Only a macro rewrite allows the pair.
    pub(crate) lost: Vec<usize>,
    pub(crate) externs: Vec<String>,
    /// Rust 2018 or later.
    pub(crate) modern: bool,
    pub(crate) partial: Option<&'static str>,
    /// A macro that is not known can add any item. A derive adds impls of its own type alone.
    pub(crate) open: bool,
    /// The names that an item with an undecided `cfg` can bind and those of two definitions, each with its scope. The empty
    /// name is any name.
    pub(crate) undecided: Vec<(usize, &'t str)>,
    /// Glob bindings with distinct definitions in the same namespace.
    pub(crate) ambiguous: BTreeSet<Decl<'t>>,
}

enum Registration<'t> {
    ByName,
    Named(&'t str),
}

/// The facts of the attributes of one item.
struct Attrs<'t> {
    active: Option<bool>,
    features: BTreeSet<&'t str>,
    transparency: Option<Transparency>,
    edition_panic: bool,
    path: Option<&'t str>,
    export: bool,
    /// The names in the list of the attribute.
    macro_use: Option<Vec<&'t str>>,
    prelude: bool,
    no_prelude: bool,
    no_std: bool,
    no_core: bool,
    builtin: Option<Registration<'t>>,
    /// The tools that the attributes of a crate root register.
    tools: Vec<&'t str>,
    /// An attribute macro or a derive outside the standard library can add items.
    unknown: Option<&'t str>,
    derive: Option<&'t str>,
    /// The first and last names of each path attribute outside the predefined tools.
    paths: Vec<[&'t str; 2]>,
}

pub(crate) type Cfg<'c> = &'c dyn Fn(&str, Option<&str>) -> Option<bool>;
type Token<'t> = (&'t str, Kind);

fn trivia(kind: Kind) -> bool {
    matches!(kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_))
}

fn word(kind: Kind) -> bool {
    matches!(kind, Kind::Ident | Kind::RawIdent | Kind::Keyword)
}

fn name(kind: Kind) -> bool {
    matches!(kind, Kind::Ident | Kind::RawIdent)
}

fn text(node: SyntaxNode<'_>, range: std::ops::Range<usize>) -> &str {
    let text = node.slice(range).unwrap_or_default();
    text.strip_prefix("r#").unwrap_or(text)
}

/// The tokens of a node and its descendants without trivia.
pub(crate) fn tokens(node: SyntaxNode<'_>) -> Vec<Token<'_>> {
    words(node).collect()
}

fn words(node: SyntaxNode<'_>) -> impl Iterator<Item = Token<'_>> {
    let tokens = node.tokens().filter(|(kind, _)| !trivia(*kind));
    tokens.map(move |(kind, range)| (text(node, range), kind))
}

/// An attribute that adds no item and that no rule of [`Attrs::meta`] reads.
fn inert(name: &str) -> bool {
    let reserved = name.starts_with("rustc") && !matches!(name, "rustc_macro_transparency" | "rustc_builtin_macro");
    reserved || INERT.contains(&name)
}

/// The kind and name that identify a named item within its parent.
pub(crate) fn header<'t>(words: &[Token<'t>]) -> (&'t str, &'t str) {
    let kind = if words.iter().any(|t| t.0 == "fn") {
        "fn"
    } else {
        words
            .iter()
            .map(|t| t.0)
            .find(|w| {
                matches!(
                    *w,
                    "mod"
                        | "struct"
                        | "enum"
                        | "union"
                        | "trait"
                        | "type"
                        | "use"
                        | "impl"
                        | "const"
                        | "static"
                        | "extern"
                        | "macro_rules"
                        | "macro"
                )
            })
            .unwrap_or_default()
    };
    // `const` qualifies a trait or implementation. Only direct keywords can change the item kind.
    let kind = if kind == "const" {
        words
            .iter()
            .find_map(|&(word, token)| (token == Kind::Keyword && matches!(word, "impl" | "trait")).then_some(word))
            .unwrap_or(kind)
    } else {
        kind
    };
    let name = words
        .iter()
        .skip_while(|t| t.0 != kind)
        .skip(1)
        .find(|(_, k)| name(*k))
        .map_or("_", |t| t.0);
    (kind, name)
}

/// The direct tokens of a node without trivia.
pub(crate) fn direct(node: SyntaxNode<'_>) -> Vec<Token<'_>> {
    direct_tokens(node).collect()
}

fn direct_tokens(node: SyntaxNode<'_>) -> impl Iterator<Item = Token<'_>> {
    node.children().filter_map(move |element| match element {
        Element::Token(kind, range) if !trivia(kind) => Some((text(node, range), kind)),
        _ => None,
    })
}

/// The last name of a path.
fn last(path: SyntaxNode<'_>) -> &str {
    direct_tokens(path).filter(|(_, k)| word(*k)).last().map_or("", |t| t.0)
}

fn child(node: SyntaxNode<'_>, kind: N) -> Option<SyntaxNode<'_>> {
    node.child_nodes().find(|c| c.kind() == kind)
}

/// Split tokens at each comma outside a group.
fn commas<'a, 't>(tokens: &'a [Token<'t>]) -> Vec<&'a [Token<'t>]> {
    let mut parts = Vec::new();
    let (mut depth, mut start) = (0usize, 0);
    for (i, (t, _)) in tokens.iter().enumerate() {
        match *t {
            "(" | "[" | "{" => depth += 1,
            ")" | "]" | "}" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                parts.extend(tokens.get(start..i));
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.extend(tokens.get(start..).filter(|rest| !rest.is_empty()));
    parts
}

/// The tokens inside the parentheses that follow the first token.
fn group<'a, 't>(tokens: &'a [Token<'t>]) -> Option<&'a [Token<'t>]> {
    if tokens.first()?.0 != "(" || tokens.last()?.0 != ")" {
        return None;
    }
    tokens.get(1..tokens.len() - 1)
}

/// The value of a string literal.
fn unquote(literal: &str) -> &str {
    let raw = literal
        .trim_start_matches('r')
        .trim_start_matches('#')
        .trim_end_matches('#');
    raw.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(raw)
}

/// Structural collection cannot select an item on either invalid syntax or an unknown option.
fn evaluate(tokens: &[Token<'_>], cfg: Cfg<'_>) -> Option<bool> {
    predicate(tokens, cfg, 0).ok().flatten()
}

/// Check the entire predicate. Only a valid predicate can depend on an unknown host option.
pub(crate) fn predicate(tokens: &[Token<'_>], cfg: Cfg<'_>, depth: usize) -> Result<Option<bool>, ParseError> {
    let invalid = ParseError::Expected("configuration predicate");
    let ((name, kind), rest) = tokens.split_first().ok_or(invalid)?;
    if depth > DEPTH {
        return Err(ParseError::DepthLimit);
    }
    if !word(*kind) {
        return Err(invalid);
    }
    let name = name.strip_prefix("r#").unwrap_or(name);
    match rest {
        [] if *kind != Kind::RawIdent && matches!(name, "true" | "false") => Ok(Some(name == "true")),
        [] => Ok(cfg(name, None)),
        [("=", _), (s, Kind::Literal(kind))] => Ok(cfg(name, Some(&kind.string_value(s).ok_or(invalid)?))),
        _ => {
            let parts = commas(group(rest).ok_or(invalid)?);
            let mut values = parts.iter().map(|p| predicate(p, cfg, depth + 1));
            match name {
                "all" => values.try_fold(Some(true), |a, b| Ok(both(a, b?))),
                "any" => values.try_fold(Some(false), |a, b| {
                    Ok(match (a, b?) {
                        (Some(true), _) | (_, Some(true)) => Some(true),
                        (Some(false), Some(false)) => Some(false),
                        _ => None,
                    })
                }),
                "not" if parts.len() == 1 => Ok(predicate(parts[0], cfg, depth + 1)?.map(|v| !v)),
                "version" | "target" => Ok(None),
                _ => Err(invalid),
            }
        }
    }
}

/// Both conditions hold. An undecided condition stays undecided unless the other one fails.
fn both(a: Option<bool>, b: Option<bool>) -> Option<bool> {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

/// The names of the macros that the active code of a file defines.
pub(crate) fn macros(tree: &SyntaxTree<'_>, cfg: Cfg<'_>) -> Vec<Vec<u8>> {
    let items = tree.root().descendants().filter(|n| n.kind() == N::Item);
    let name = |item| {
        let mut words = direct_tokens(item)
            .skip_while(|(w, _)| *w == "pub")
            .filter(|(w, _)| *w != "!");
        matches!(words.next()?.0, "macro_rules" | "macro").then(|| words.next())?
    };
    let mut found = items
        .filter_map(|item| Some((item.range().start, name(item)?.0)))
        .peekable();
    // Most files define no macro.
    let conditions = found.peek().map(|_| conditions(tree, cfg)).unwrap_or_default();
    let inactive = conditions.iter().filter(|c| c.1 == Some(false)).map(|c| &c.0);
    let active = found.filter(|(at, _)| !inactive.clone().any(|range| range.contains(at)));
    active.map(|(_, name)| name.as_bytes().to_vec()).collect()
}

/// Whether an inner `cfg` of a module file removes the module under the host's decisions.
pub(crate) fn removed(tree: &SyntaxTree<'_>, cfg: Cfg<'_>) -> bool {
    Attrs::read(tree.root(), cfg, true).active == Some(false)
}

/// Code whose outer `cfg` or `cfg_attr` attributes are not active, with these attributes, or a `cfg_attr` attribute that
/// has no effect: `Some(false)` when the condition is false, `None` when the host cannot decide it.
pub type Condition = (std::ops::Range<usize>, Option<bool>);

/// The inactive parts of each node of `tree`.
pub fn conditions(tree: &SyntaxTree<'_>, cfg: Cfg<'_>) -> Vec<Condition> {
    if !tree.root().descendants().any(|n| n.kind() == N::Attribute) {
        return Vec::new();
    }
    // The outermost call, field or index with the start of the current one.
    let mut whole = 0..0;
    let nodes = tree.root().descendants();
    nodes
        .flat_map(|n| {
            if n.kind() == N::Postfix && n.range().start != whole.start {
                whole = n.range();
            }
            match n.kind() {
                N::Attribute => conditional(n, cfg),
                _ if attributed(n) => {
                    let mut parts = inactive(n, cfg);
                    // An attribute in front of a call, a field or an index decides the whole expression.
                    if let Some((part, _)) = parts.first_mut().filter(|(part, _)| *part == n.range())
                        && part.start == whole.start
                    {
                        part.end = part.end.max(whole.end);
                    }
                    parts
                }
                _ => Vec::new(),
            }
        })
        .collect()
}

/// The inactive parts of a `cfg_attr`. A nested condition applies only to its own attributes.
fn conditional(attribute: SyntaxNode<'_>, cfg: Cfg<'_>) -> Vec<Condition> {
    let mut head = words(attribute).skip(1).filter(|t| t.0 != "!").skip(1);
    if head.next().map(|t| t.0) != Some("cfg_attr") {
        return Vec::new();
    }
    // Each descent removes one pair of parentheses from the bounded syntax tree.
    fn visit(
        node: SyntaxNode<'_>,
        args: &[Token<'_>],
        cfg: Cfg<'_>,
        range: std::ops::Range<usize>,
        out: &mut Vec<Condition>,
    ) {
        let parts = commas(args);
        let active = parts.first().and_then(|p| evaluate(p, cfg));
        if active != Some(true) {
            out.push((range, active));
            return;
        }
        for part in parts.iter().skip(1) {
            if let [(first @ "cfg_attr", _), ("(", _), inner @ .., (last @ ")", _)] = *part
                && let Some(first) = node.source().subslice_range(first.as_bytes())
                && let Some(last) = node.source().subslice_range(last.as_bytes())
            {
                visit(node, inner, cfg, first.start..last.end, out);
            }
        }
    }
    let mut out = Vec::new();
    let all = tokens(attribute);
    if let Some(open) = all.iter().position(|t| t.0 == "(")
        && let Some(args) = all.get(open..all.len().saturating_sub(1)).and_then(group)
    {
        visit(attribute, args, cfg, attribute.range(), &mut out);
    }
    out
}

fn attributed(node: SyntaxNode<'_>) -> bool {
    node.child_nodes().any(|c| c.kind() == N::Attribute)
}

/// The attributes before byte `at` of `tree` that keep the code there out of the crate.
pub fn hiding(tree: &SyntaxTree<'_>, at: usize, cfg: Cfg<'_>) -> Vec<std::ops::Range<usize>> {
    let around = std::iter::successors(Some(tree.root()), |n| n.child_nodes().find(|c| c.range().contains(&at)))
        .filter(|n| attributed(*n));
    let parts = around.flat_map(parts).filter(|(part, _)| part.contains(&at));
    let hides = |x: &SyntaxNode<'_>| x.range().end <= at && Attrs::of([*x], cfg, false).active != Some(true);
    parts
        .flat_map(|(_, attributes)| attributes)
        .filter(hides)
        .map(|x| x.range())
        .collect()
}

/// The parts of a node with their attributes. Attributes at its start decide the whole node. Each other one decides the
/// argument, the field value or the match arm that it precedes.
fn parts(node: SyntaxNode<'_>) -> Vec<(std::ops::Range<usize>, Vec<SyntaxNode<'_>>)> {
    let mut parts = vec![(node.range(), Vec::new())];
    let mut children = node.children().peekable();
    let mut leading = true;
    for element in node.children() {
        match element {
            Element::Token(kind, _) if trivia(kind) => {}
            Element::Node(n) if n.kind() == N::Attribute => {
                let at = n.range().start;
                if !leading && !parts[1..].last().is_some_and(|(part, _)| part.contains(&at)) {
                    let Ok(part) = list_member(&mut children, at, false, |_| Ok::<_, !>(()));
                    parts.push((part, Vec::new()));
                }
                if let Some((_, attributes)) = parts.last_mut() {
                    attributes.push(n);
                }
            }
            _ => leading = false,
        }
    }
    parts
}

/// The inactive parts of a node.
fn inactive(node: SyntaxNode<'_>, cfg: Cfg<'_>) -> Vec<Condition> {
    let decided = parts(node)
        .into_iter()
        .map(|(part, attributes)| (part, Attrs::of(attributes, cfg, false).active));
    decided.filter(|(_, active)| *active != Some(true)).collect()
}

impl<'t> Attrs<'t> {
    /// Read the outer attributes of an item, or the inner attributes of a module body.
    fn read(node: SyntaxNode<'t>, cfg: Cfg<'_>, inner: bool) -> Self {
        Self::of(node.child_nodes().filter(|c| c.kind() == N::Attribute), cfg, inner)
    }

    fn of(attributes: impl IntoIterator<Item = SyntaxNode<'t>>, cfg: Cfg<'_>, inner: bool) -> Self {
        let mut attrs = Self {
            active: Some(true),
            features: BTreeSet::new(),
            transparency: None,
            edition_panic: false,
            path: None,
            export: false,
            macro_use: None,
            prelude: false,
            no_prelude: false,
            no_std: false,
            no_core: false,
            builtin: None,
            tools: Vec::new(),
            unknown: None,
            derive: None,
            paths: Vec::new(),
        };
        for attribute in attributes {
            let mut head = words(attribute).skip(1).peekable();
            let is_inner = head.next_if(|t| t.0 == "!").is_some();
            if is_inner != inner {
                continue;
            }
            // Most attributes have one inert name. The token after the name shows that no path continues it.
            if let (Some(_), Some((name, kind)), Some((next, after))) = (head.next(), head.next(), head.next())
                && word(kind)
                && !word(after)
                && next != ":"
                && inert(name)
            {
                continue;
            }
            let all = tokens(attribute);
            let Some(body) = all.get(if is_inner { 3 } else { 2 }..all.len().saturating_sub(1)) else {
                continue;
            };
            let body = match body {
                [("unsafe", _), ("(", _), rest @ .., (")", _)] => rest,
                _ => body,
            };
            attrs.meta(body, cfg);
        }
        attrs
    }

    fn meta(&mut self, body: &[Token<'t>], cfg: Cfg<'_>) {
        let length = body.iter().take_while(|(t, kind)| word(*kind) || *t == ":").count();
        let (head, rest) = body.split_at(length);
        let mut path = head.iter().filter_map(|&(name, _)| (name != ":").then_some(name));
        let mut name = path.next().unwrap_or("attribute");
        if let Some(last) = path.next_back() {
            if !matches!(name, "core" | "std") {
                if !TOOLS.contains(&name) {
                    self.paths.push([name, last]);
                }
                return;
            }
            // The library exports each attribute macro of the compiler under its own name.
            name = last;
        }
        match name {
            "cfg" => self.active = both(self.active, group(rest).and_then(|p| evaluate(p, cfg))),
            "cfg_attr" => {
                let parts = group(rest).map(commas).unwrap_or_default();
                match parts
                    .split_first()
                    .map(|(predicate, attrs)| (evaluate(predicate, cfg), attrs))
                {
                    Some((Some(true), attrs)) => {
                        for attr in attrs {
                            self.meta(attr, cfg);
                        }
                    }
                    Some((Some(false), _)) => {}
                    _ => self.active = both(self.active, None),
                }
            }
            "test" | "bench" => self.active = both(self.active, cfg("test", None)),
            "path" => {
                self.path = rest
                    .get(1)
                    .filter(|_| rest.first().is_some_and(|t| t.0 == "="))
                    .map(|t| unquote(t.0))
            }
            "derive" | "derive_const" => {
                for derive in group(rest).map(commas).unwrap_or_default() {
                    let name = derive.iter().rev().find(|(_, kind)| word(*kind)).map(|t| t.0);
                    if !name.is_some_and(|n| DERIVES.contains(&n)) {
                        self.derive = Some(name.unwrap_or("derive"));
                    }
                }
            }
            "macro_use" | "macro_escape" => {
                let names = group(rest).map(commas).unwrap_or_default();
                self.macro_use = Some(names.iter().filter_map(|n| n.first()).map(|t| t.0).collect());
            }
            "macro_export" => self.export = true,
            "feature" => {
                for feature in group(rest).map(commas).unwrap_or_default() {
                    if let [(name, kind)] = feature
                        && word(*kind)
                    {
                        self.features.insert(name);
                    }
                }
            }
            "rustc_macro_transparency" => {
                let value = match rest {
                    [("=", _), (s, Kind::Literal(kind))] => kind.string_value(s),
                    _ => None,
                };
                self.transparency = match value.as_deref() {
                    Some("opaque") => Some(Transparency::Opaque),
                    Some("semiopaque") => Some(Transparency::SemiOpaque),
                    Some("transparent") => Some(Transparency::Transparent),
                    _ => {
                        self.unknown = Some("rustc_macro_transparency");
                        None
                    }
                };
            }
            "allow_internal_unstable" => {
                self.edition_panic |= group(rest)
                    .map(commas)
                    .unwrap_or_default()
                    .iter()
                    .any(|feature| matches!(feature, [("edition_panic", _)]));
            }
            "register_tool" | "register_attribute_tool" => {
                let tools = group(rest).map(commas).unwrap_or_default();
                self.tools
                    .extend(tools.iter().filter_map(|tool| tool.first()).map(|t| t.0));
            }
            "prelude_import" => self.prelude = true,
            "no_implicit_prelude" => self.no_prelude = true,
            // Without `cfg(doc)` this macro of the library keeps the body of its function.
            "rustdoc_skip_body" if cfg("doc", None) == Some(false) => {}
            "no_std" => self.no_std = true,
            "no_core" => self.no_core = true,
            "rustc_builtin_macro" => match rest {
                [] => self.builtin = Some(Registration::ByName),
                // A derive can also declare its helper attributes: `(Default, attributes(default))`.
                [("(", _), (name, k), (")" | ",", _), ..] if word(*k) => self.builtin = Some(Registration::Named(name)),
                _ => self.unknown = Some("rustc_builtin_macro"),
            },
            _ if inert(name) => {}
            _ => self.unknown = Some(name),
        }
    }

    /// The attribute that can add items, and whether it is a derive. The path attribute of a registered tool adds none.
    fn adds(&self, tools: &[&str]) -> Option<(&'t str, bool)> {
        let path = || self.paths.iter().find(|path| !tools.contains(&path[0]));
        let attribute = self.unknown.or_else(|| path().map(|path| path[1]));
        let derive = self.derive.map(|name| (name, true));
        attribute.map(|name| (name, false)).or(derive)
    }
}

/// A tree that a module body adds to its crate, keyed by the start of its item.
pub(crate) enum Next<'s> {
    /// An external module: its candidate paths, and whether a `path` attribute names them.
    Module(Vec<String>, bool),
    /// A selected branch or forwarded item group with the places of its module.
    Branch(SyntaxTree<'s>, [String; 3]),
    /// No branch was active in the structural view.
    Empty,
}

/// The trees that one tree adds to its crate: each active external module and each selected macro branch.
pub(crate) struct Declared<'a, 's> {
    pub(crate) tree: &'a SyntaxTree<'s>,
    pub(crate) cfg: Cfg<'a>,
    /// Predict the branch of a `cfg_if!` or `cfg_select!` call. A project resolves the actual macro first.
    pub(crate) structural: bool,
    /// The path of the file that an `include!` put at a byte of the tree.
    pub(crate) included: &'a dyn Fn(usize) -> Option<&'a str>,
    /// Whether a call at this path returned its source items unaltered.
    pub(crate) forwarded: &'a dyn Fn(usize) -> bool,
    /// Each tree with the start of its item.
    pub(crate) found: Vec<(usize, Next<'s>)>,
    pub(crate) partial: Option<&'static str>,
}

impl Declared<'_, '_> {
    /// Read one module body. `places` holds the directory of a `path` attribute, the directory of child modules, and the
    /// path of the included file that has the body.
    pub(crate) fn read(&mut self, body: SyntaxNode<'_>, places: [&str; 3]) {
        for item in body.child_nodes().filter(|c| c.kind() == N::Item) {
            let mut words = direct_tokens(item).peekable();
            let call = match words.next().map(|t| t.0) {
                Some("!") => true,
                Some("mod") => false,
                _ => continue,
            };
            let attrs = Attrs::read(item, self.cfg, false);
            match attrs.active {
                Some(true) => {}
                Some(false) => continue,
                None => {
                    self.partial = Some("cfg");
                    continue;
                }
            }
            let start = item.range().start;
            // rustc looks for the modules of an included file beside that file.
            let [own, base, within] = match (self.included)(start) {
                Some(path) if path != places[2] => [directory(path), directory(path), path],
                _ => places,
            };
            if call {
                let forwarded = || {
                    let path = child(item, N::Path)?;
                    (self.forwarded)(path.range().start).then(|| child(item, N::TokenTree))
                };
                if self.structural
                    && let Some(branch) = forwarded().or_else(|| select(item, self.cfg))
                {
                    let next = match branch {
                        Some(n) => {
                            let Some(items) = self.tree.parse_items(n) else {
                                continue;
                            };
                            Next::Branch(items, [own, base, within].map(str::to_owned))
                        }
                        None => Next::Empty,
                    };
                    self.found.push((start, next));
                }
                continue;
            }
            let Some(&(name, _)) = words.peek() else {
                continue;
            };
            let named = attrs.path.map(|path| join(own, path));
            if words.any(|t| t.0 == "{") {
                let dir = named.unwrap_or_else(|| join(base, name));
                self.read(item, [&dir, &dir, within]);
            } else {
                let attribute = named.is_some();
                let candidates = named.map_or_else(
                    || vec![join(base, &format!("{name}.rs")), join(base, &format!("{name}/mod.rs"))],
                    |path| vec![path],
                );
                self.found.push((start, Next::Module(candidates, attribute)));
            }
        }
    }
}

/// The selected item group. Only `cfg_if!` can omit the fallback without a matching branch.
/// Another macro, another form, or a predicate that the host cannot decide before the selection gives `None`.
fn select<'t>(item: SyntaxNode<'t>, cfg: Cfg<'_>) -> Option<Option<SyntaxNode<'t>>> {
    let name = last(child(item, N::Path)?);
    if !matches!(name, "cfg_if" | "cfg_select") {
        return None;
    }
    let body = child(item, N::TokenTree)?;
    if name == "cfg_select" {
        return crate::expand::selected_item(body, cfg).map(Some);
    }
    // Each token or group between the delimiters. A group has the token of its opening delimiter.
    let parts: Vec<(Token<'t>, Option<SyntaxNode<'t>>)> = body
        .children()
        .filter_map(|element| match element {
            Element::Token(kind, range) if !trivia(kind) => Some(((text(body, range), kind), None)),
            Element::Node(n) => n.tokens().next().map(|(kind, range)| ((text(n, range), kind), Some(n))),
            Element::Token(..) => None,
        })
        .collect();
    let mut rest = parts.get(1..parts.len().checked_sub(1)?)?;
    loop {
        let (active, branch, tail) = match rest {
            [] => return Some(None),
            // `cfg_if! { if #[cfg(predicate)] { items } else if #[cfg(predicate)] { items } else { items } }`.
            [
                (("if", _), None),
                (("#", _), None),
                (_, Some(attribute)),
                (_, Some(branch)),
                tail @ ..,
            ] => {
                let active = match tokens(*attribute).as_slice() {
                    [("[", _), ("cfg", _), predicate @ .., ("]", _)] => group(predicate).and_then(|p| evaluate(p, cfg)),
                    _ => return None,
                };
                match tail {
                    [] => (active, *branch, tail),
                    [(("else", _), None), more @ ..] if !more.is_empty() => (active, *branch, more),
                    _ => return None,
                }
            }
            [(_, Some(branch))] => (Some(true), *branch, &[][..]),
            _ => return None,
        };
        match active {
            Some(true) => return Some(Some(branch)),
            Some(false) => rest = tail,
            None => return None,
        }
    }
}

impl<'t> Site<'t> {
    /// One macro argument of an eager built-in in `within`, or only the `first` argument.
    /// Leave each child token tree opaque until its call resolves.
    /// A captured operand has an invisible group. The pin rejects a written group.
    pub(crate) fn operand(
        &self,
        within: SyntaxNode<'t>,
        first: bool,
        invisible: &dyn Fn(usize) -> bool,
    ) -> Option<Self> {
        let mut parts = Vec::new();
        let mut start = None;
        let mut global = false;
        let mut bang = None;
        for element in within.children() {
            match element {
                Element::Token(k, _) if trivia(k) => {}
                Element::Token(Kind::Punct(b','), _) if first => return None,
                Element::Token(Kind::Punct(b','), _) => {
                    parts.clear();
                    start = None;
                    bang = None;
                    global = false;
                }
                Element::Token(k, r) if word(k) => {
                    start.get_or_insert(r.start);
                    parts.push(text(within, r));
                }
                Element::Token(Kind::Punct(b':'), r) if start.is_none() => {
                    start = Some(r.start);
                    global = true;
                }
                Element::Token(Kind::Punct(b'!'), r) => bang = Some(r.start),
                Element::Node(group) if bang.is_some() && !parts.is_empty() => {
                    return Some(Self {
                        file: self.file,
                        node: within,
                        group,
                        scope: self.scope,
                        form: Form::Expression,
                        path: start?..bang?,
                        range: start?..group.range().end,
                        replaced: start?..group.range().end,
                        ended: false,
                        textual: self.textual,
                        binds: None,
                        member: None,
                        parts,
                        global,
                        owners: self.owners.clone(),
                    });
                }
                Element::Node(group) if invisible(group.range().start) => {
                    if let Some(site) = self.operand(group, first, invisible) {
                        return Some(site);
                    }
                }
                _ => {}
            }
        }
        None
    }
}

pub(crate) struct Collector<'t, 'c> {
    files: &'t [(String, SyntaxTree<'t>)],
    view: Option<&'c crate::expand::Expanded<'c>>,
    links: &'c BTreeMap<(usize, usize), usize>,
    /// The `mod` items whose file an inner `cfg` removes.
    removed: &'c BTreeSet<(usize, usize)>,
    cfg: Cfg<'c>,
    /// The tools that the crate root registers.
    tools: Vec<&'t str>,
    pub(crate) model: Model<'t>,
    /// Each item-level macro call: the macro name and its tokens.
    calls: Vec<(&'t str, SyntaxNode<'t>)>,
    /// The template or rule list of each local macro by name.
    bodies: BTreeMap<&'t str, Vec<SyntaxNode<'t>>>,
    expanding: bool,
    textual: Option<usize>,
    owners: Vec<&'t str>,
    /// An output declares a `#[macro_use]` module in a file. The code after it can use the macros of that file.
    pub(crate) unread: bool,
}

impl Model<'_> {
    /// The edition that a macro without `edition_panic` gives to each panic call of its expansion.
    pub(crate) fn panic_edition(&self, def: usize, own: Edition) -> Option<Edition> {
        matches!(self.defs[def].kind, DefKind::Macro(kind) if !kind.edition_panic).then_some(own)
    }
}

/// Collect the scopes, definitions and imports of the crate. Index 0 is the root file, its scope and its definition.
pub(crate) fn collect<'t, 'c>(
    files: &'t [(String, SyntaxTree<'_>)],
    links: &'c BTreeMap<(usize, usize), usize>,
    removed: &'c BTreeSet<(usize, usize)>,
    input: &Input<'c>,
    expanding: bool,
    view: Option<&'c crate::expand::Expanded<'c>>,
) -> Collector<'t, 'c> {
    let mut collector = Collector {
        files,
        view,
        links,
        removed,
        cfg: input.cfg,
        tools: Vec::new(),
        expanding,
        textual: None,
        owners: Vec::new(),
        unread: false,
        model: Model {
            textual: Vec::new(),
            features: BTreeSet::new(),
            definitions: BTreeMap::new(),
            marked: BTreeMap::new(),
            links: None,
            macros: None,
            unavailable: BTreeMap::new(),
            sites: Vec::new(),
            attributes: Vec::new(),
            rewritten: BTreeMap::new(),
            scopes: Vec::new(),
            defs: Vec::new(),
            imports: Vec::new(),
            preludes: BTreeSet::new(),
            library: None,
            macro_crates: Vec::new(),
            builtins: BTreeMap::new(),
            seeds: BTreeSet::new(),
            lost: Vec::new(),
            externs: input.crates.iter().map(|c| (*c).to_owned()).collect(),
            modern: input.edition >= Edition::E2018,
            partial: None,
            open: false,
            undecided: Vec::new(),
            ambiguous: BTreeSet::new(),
        },
        calls: Vec::new(),
        bodies: BTreeMap::new(),
    };
    let Some((_, tree)) = files.first() else {
        collector.model.partial = Some("module file");
        return collector;
    };
    let root = tree.root();
    collector.scope(None, Space::Module, 0);
    collector.add(
        Def {
            node: root,
            file: 0,
            kind: DefKind::Mod(0),
            scope: 0,
            at: 0,
            module: 0,
            nominal: Visibility::Public,
            owner: None,
            children: Vec::new(),
            params: Vec::new(),
        },
        None,
    );
    collector.module(0, root, 0);
    collector
}

impl<'t> Collector<'t, '_> {
    fn scope(&mut self, parent: Option<usize>, space: Space, def: usize) -> usize {
        self.model.scopes.push(Scope {
            parent,
            space,
            macro_use: false,
            no_prelude: parent.is_some_and(|s| self.model.scopes[s].no_prelude),
            def,
            names: BTreeMap::new(),
            shadowed: BTreeMap::new(),
            items: Vec::new(),
            open: None,
        });
        self.model.scopes.len() - 1
    }

    // A template can emit the item keyword and capture the name. Only the name determines the mark.
    fn name_mark(&self, file: usize, node: SyntaxNode<'_>, name: &str) -> Option<usize> {
        let view = self.view?;
        let at = node.children().find_map(|element| match element {
            Element::Token(kind, range) if word(kind) && text(node, range.clone()) == name => Some(range.start),
            _ => None,
        })?;
        view.mark(view.id(self.files, file), at)
    }

    /// Add a definition and bind its name in its scope. Two items of one name in one namespace and one scope exist
    /// only when a macro rewrites one of them, such as `#[wasm_bindgen]` or `#[rustversion::since]`. The other one keeps
    /// the name.
    fn add(&mut self, def: Def<'t>, binding: Option<(&'t str, Ns)>) -> usize {
        let d = self.model.defs.len();
        if let Some((name, ns)) = binding.filter(|(name, _)| *name != "_") {
            if let Some(mark) = self.name_mark(def.file, def.node, name) {
                self.model.marked.insert((def.scope, mark, ns, name), d);
            } else {
                let (names, key) = (&mut self.model.scopes[def.scope].names, Key { name, ns, anon: 0 });
                let unknown = |def: &Def<'_>| (self.model.rewritten).contains_key(&(def.file, def.node.range().start));
                match names.insert(key, Decl::Def(d)) {
                    Some(Decl::Def(other)) if unknown(&def) && !unknown(&self.model.defs[other]) => {
                        names.insert(key, Decl::Def(other));
                        self.model.lost.push(d);
                    }
                    Some(Decl::Def(lost)) => {
                        self.model.lost.push(lost);
                        if unknown(&def) || !unknown(&self.model.defs[lost]) {
                            // An attribute macro that is not known keeps one of the two.
                            self.model.undecided.push((def.scope, name));
                        }
                    }
                    _ => {}
                }
            }
        }
        if let Some(owner) = def.owner {
            self.model.defs[owner].children.push(d);
        }
        self.model.defs.push(def);
        d
    }

    fn partial(&mut self, reason: &'static str) {
        self.model.partial.get_or_insert(reason);
    }

    /// Keep each name of an item whose `cfg` the host cannot decide. The item can hide a name of the prelude.
    fn undecided(&mut self, node: SyntaxNode<'t>, scope: usize) {
        self.partial("cfg");
        let names = &mut self.model.undecided;
        match header(&direct(node)) {
            ("impl", _) => {}
            ("use", _) => names.extend(
                leaves(node)
                    .iter()
                    .map(|leaf| (scope, leaf.name.map_or("", |_| leaf.binding))),
            ),
            ("extern" | "", _) => names.push((scope, "")),
            (_, name) => names.push((scope, name)),
        }
    }

    /// An attribute or a derive that is not known can repeat each name of its item.
    fn rewrite(&mut self, file: usize, node: SyntaxNode<'t>, derive: bool) {
        self.seed(node);
        self.model.open |= !derive;
        let range = node.range();
        self.model.rewritten.insert((file, range.start), (range.end, derive));
    }

    /// Add each name in the tokens of a node to the seeds. A glob path in macro tokens can re-export any name.
    /// A module declaration in macro tokens can load a file whose names no token shows.
    fn seed(&mut self, node: SyntaxNode<'t>) {
        let all = tokens(node);
        if all.windows(3).any(|w| matches!(w, [(":", _), (":", _), ("*", _)])) {
            self.partial("macro glob");
        }
        if all
            .windows(4)
            .any(|w| w[0].0 == "mod" && w.iter().skip(2).any(|t| t.0 == ";"))
        {
            self.partial("macro module");
        }
        self.model
            .seeds
            .extend(all.iter().filter(|(_, kind)| word(*kind)).map(|t| t.0));
    }

    // A textual binding lives from the declaration to the end of its block or module.
    // Resolve path bindings only after the import tables settle.
    fn site(&mut self, file: usize, node: SyntaxNode<'t>, scope: usize, form: Form) {
        self.statement(file, node, node, scope, form, false);
    }

    /// A call with the statement that its output replaces. With `ended`, another statement follows without a semicolon.
    fn statement(
        &mut self,
        file: usize,
        whole: SyntaxNode<'t>,
        node: SyntaxNode<'t>,
        scope: usize,
        form: Form,
        ended: bool,
    ) {
        let (Some(path), Some(group)) = (child(node, N::Path), child(node, N::TokenTree)) else {
            return;
        };
        let parts: Vec<_> = tokens(path)
            .into_iter()
            .filter(|(_, k)| word(*k))
            .map(|t| t.0)
            .collect();
        let global = path.text().starts_with(b"::");
        let textual = self.textual;
        // Only an item or a statement can define a macro for the code after it.
        let binds = matches!(form, Form::Item | Form::Statement).then_some(self.model.textual.len());
        if binds.is_some() {
            self.textual = binds;
            self.model.textual.push(Textual {
                rules: None,
                previous: textual,
            });
        }
        self.model.sites.push(Site {
            file,
            node,
            group,
            scope,
            form,
            path: path.range(),
            range: node.range(),
            replaced: whole.range().start..node.range().end,
            ended,
            textual,
            binds,
            member: None,
            parts,
            global,
            owners: self.owners.clone(),
        });
    }

    /// Read the output of a call in the place of the call. Its macros come before the code after the call.
    pub(crate) fn output(&mut self, call: &Site<'t>, file: usize, output: SyntaxNode<'t>) {
        self.textual = call.textual;
        self.owners.clone_from(&call.owners);
        let mut scope = call.scope;
        // A block without an item has no scope yet. The items of this output stay in the block.
        if call.form == Form::Statement {
            scope = self.scope(Some(scope), Space::Block, self.model.scopes[scope].def);
        }
        match call.member {
            Some((owner, space)) => self.members(file, output, owner, space),
            None => self.body(file, output, scope, &[]),
        }
        if let Some(binding) = call.binds {
            self.model.textual[binding].previous = self.textual;
        }
    }

    /// Read an item-level macro call: a path, `!` and a token tree. A selected `cfg_if!` or `cfg_select!` branch adds
    /// its items to the scope. The output of another call can name each word in its tokens. `include!` is partial.
    fn call(
        &mut self,
        file: usize,
        node: SyntaxNode<'t>,
        words: &[Token<'t>],
        scope: usize,
        member: Option<(usize, Option<usize>)>,
    ) -> bool {
        if words.first().is_none_or(|t| t.0 != "!") {
            return false;
        }
        let key = (file, node.range().start);
        match self.links.get(&key) {
            Some(&linked) => {
                let files = self.files;
                self.module(linked, files[linked].1.root(), scope);
            }
            None if self.removed.contains(&key) => {}
            // The loader selects this branch in the next round.
            None if file >= self.files.len()
                && member.is_none()
                && self.model.scopes[scope].space == Space::Module
                && self.view.is_some_and(crate::expand::Expanded::structural)
                && select(node, self.cfg).is_some() => {}
            _ => {
                if let (Some(path), Some(tokens)) = (child(node, N::Path), child(node, N::TokenTree)) {
                    if last(path) == "include" {
                        self.partial("include");
                    }
                    if self.expanding {
                        self.site(file, node, scope, Form::Item);
                        if let Some(site) = self.model.sites.last_mut() {
                            site.member = member;
                        }
                    }
                    self.calls.push((last(path), tokens));
                }
            }
        }
        true
    }

    /// Seed the tokens of each call and the body of each local macro that a call reaches, also through other bodies.
    pub(crate) fn finish(mut self) -> Model<'t> {
        let mut pending = Vec::new();
        for (called, tokens) in std::mem::take(&mut self.calls) {
            self.seed(tokens);
            self.model.open |= called != "thread_local";
            pending.push(called);
        }
        let mut seen = BTreeSet::new();
        // Each local macro name enters the list once.
        while let Some(called) = pending.pop() {
            if !seen.insert(called) {
                continue;
            }
            for body in self.bodies.get(called).cloned().unwrap_or_default() {
                self.seed(body);
                let all = tokens(body);
                pending.extend(all.windows(2).filter(|w| name(w[0].1) && w[1].0 == "!").map(|w| w[0].0));
            }
        }
        self.model
    }

    /// The written visibility of a node, or its module.
    fn visibility(&mut self, node: SyntaxNode<'t>, module: usize) -> Visibility {
        let Some(vis) = child(node, N::Visibility) else {
            return Visibility::Restricted(module);
        };
        let words: Vec<&str> = tokens(vis).into_iter().filter(|(_, k)| word(*k)).map(|t| t.0).collect();
        let found = match words.as_slice() {
            ["pub"] => return Visibility::Public,
            ["pub", "crate"] => Some(0),
            ["pub", "self"] => Some(module),
            ["pub", "super"] => self.model.parent_module(module),
            ["pub", "in", path @ ..] => self.ancestor(module, path),
            _ => None,
        };
        found.map_or_else(
            || {
                self.partial("visibility path");
                Visibility::Restricted(module)
            },
            Visibility::Restricted,
        )
    }

    /// The module that a `pub(in path)` names.
    fn ancestor(&self, module: usize, path: &[&'t str]) -> Option<usize> {
        let (first, rest) = path.split_first()?;
        let mut at = match *first {
            "crate" => 0,
            "self" => module,
            "super" => self.model.parent_module(module)?,
            name if !self.model.modern => self.model.child_module(0, name)?,
            _ => return None,
        };
        for name in rest {
            at = match *name {
                "super" => self.model.parent_module(at)?,
                "self" => at,
                _ => self.model.child_module(at, name)?,
            };
        }
        Some(at)
    }

    /// The type and const parameter names of a declaration.
    fn params(node: SyntaxNode<'t>) -> Vec<&'t str> {
        let Some(generics) = child(node, N::Generics) else {
            return Vec::new();
        };
        let mut names: Vec<&'t str> = generics
            .child_nodes()
            .filter(|c| c.kind() == N::TypeParameter)
            .map(|c| text(c, c.range()))
            .collect();
        let words = direct(generics);
        names.extend(words.windows(2).filter(|w| w[0].0 == "const").map(|w| w[1].0));
        names
    }

    fn module(&mut self, file: usize, body: SyntaxNode<'t>, scope: usize) {
        let attrs = Attrs::read(body, self.cfg, true);
        if scope == 0 && file == 0 {
            self.model.features = attrs.features;
            self.model.library = (!attrs.no_core).then_some(if attrs.no_std { "core" } else { "std" });
            self.tools = attrs.tools;
        }
        self.model.scopes[scope].no_prelude |= attrs.no_prelude;
        match attrs.active {
            Some(true) => {}
            Some(false) => return,
            None => return self.partial("cfg"),
        }
        for item in body.child_nodes().filter(|c| c.kind() == N::Item) {
            self.item(file, item, scope);
        }
    }

    /// Walk a body for blocks that hold items. Such a block is a scope. The walk skips the inactive parts of the body.
    fn body(&mut self, file: usize, node: SyntaxNode<'t>, scope: usize, skipped: &[Condition]) {
        let mark = self.textual;
        let mut children = node.child_nodes().peekable();
        while let Some(c) = children.next() {
            // Most nodes are of these kinds. None of them holds a call for this walk or an item.
            if matches!(c.kind(), N::Attribute | N::Operator | N::Literal | N::Visibility) {
                continue;
            }
            if skipped.iter().any(|(part, _)| part.contains(&c.range().start)) {
                continue;
            }
            let mut parts = Vec::new();
            if self.expanding && c.kind() != N::Item && attributed(c) {
                parts = inactive(c, self.cfg);
                if parts.iter().any(|(_, active)| active.is_none()) {
                    self.partial("cfg");
                }
                if parts.first().is_some_and(|(part, _)| *part == c.range()) {
                    continue;
                }
            }
            match c.kind() {
                // A trait or an implementation walks its own members.
                N::Item if node.kind() == N::Item => {}
                N::Item => self.item(file, c, scope),
                N::Statement
                    if self.expanding
                        && let Some(call) = c.child_nodes().find(|n| n.kind() != N::Attribute)
                        && call.kind() == N::Expression
                        && child(call, N::TokenTree).is_some() =>
                {
                    let ended = c.range().end == call.range().end && children.peek().is_some();
                    self.statement(file, c, call, scope, Form::Statement, ended);
                }
                N::Expression | N::Type | N::Pattern if self.expanding && child(c, N::TokenTree).is_some() => {
                    let form = match c.kind() {
                        N::Type => Form::Type,
                        N::Pattern => Form::Pattern,
                        _ => Form::Expression,
                    };
                    self.site(file, c, scope, form);
                }
                N::Block if c.child_nodes().any(|i| i.kind() == N::Item) => {
                    let def = self.model.scopes[scope].def;
                    let inner = self.scope(Some(scope), Space::Block, def);
                    self.body(file, c, inner, &parts);
                }
                _ => self.body(file, c, scope, &parts),
            }
        }
        if node.kind() == N::Block {
            self.textual = mark;
        }
    }

    /// Walk the calls in the types and constants of an item, without its members. Most items have no `!` there.
    fn header(&mut self, file: usize, node: SyntaxNode<'t>, scope: usize) {
        let members = node.child_nodes().find(|c| c.kind() == N::Item);
        let end = members.map_or_else(|| node.range().end, |c| c.range().start);
        if self.expanding && node.source()[node.range().start..end].contains(&b'!') {
            self.body(file, node, scope, &[]);
        }
    }

    fn item(&mut self, file: usize, node: SyntaxNode<'t>, scope: usize) {
        let mut attrs = Attrs::read(node, self.cfg, false);
        match attrs.active {
            Some(true) => {}
            Some(false) => return,
            None => return self.undecided(node, scope),
        }
        let words = direct(node);
        if self.call(file, node, &words, scope, None) {
            return;
        }
        if let Some((name, derive)) = attrs.adds(&self.tools) {
            if self.expanding {
                self.model.attributes.push((file, node, name));
                return;
            }
            self.rewrite(file, node, derive);
        }
        let (kind, name) = header(&words);
        let module = self.model.normal(scope);
        // An inner `cfg` of a module body removes the whole module item.
        if kind == "mod" && self.removed.contains(&(file, node.range().start)) {
            return;
        }
        if kind == "mod" {
            let files = self.files;
            let body = if words.iter().any(|t| t.0 == "{") {
                Some(node)
            } else {
                self.links.get(&(file, node.range().start)).map(|&f| files[f].1.root())
            };
            if let Some(own) = body.map(|b| Attrs::read(b, self.cfg, true)) {
                match own.active {
                    Some(true) => {}
                    Some(false) => return,
                    None => return self.undecided(node, scope),
                }
                // `#![macro_use]` in the body has the same effect as the attribute of the item.
                attrs.macro_use = attrs.macro_use.or(own.macro_use);
            }
        }
        let nominal = self.visibility(node, module);
        let def = Def {
            node,
            file,
            kind: DefKind::Fn,
            scope,
            at: scope,
            module,
            nominal,
            owner: None,
            children: Vec::new(),
            params: Self::params(node),
        };
        let keyword = kind;
        let (kind, binding) = match kind {
            "fn" => (DefKind::Fn, Some((name, Ns::Value))),
            "struct" => (DefKind::Struct, Some((name, Ns::Type))),
            "union" => (DefKind::Union, Some((name, Ns::Type))),
            "type" => (DefKind::Alias, Some((name, Ns::Type))),
            "const" => (DefKind::Const, Some((name, Ns::Value))),
            "static" => (DefKind::Static, Some((name, Ns::Value))),
            "mod" => {
                let inner = self.scope(Some(scope), Space::Module, self.model.defs.len());
                self.model.scopes[inner].macro_use = attrs.macro_use.is_some();
                self.model.scopes[inner].no_prelude |= attrs.no_prelude;
                (DefKind::Mod(inner), Some((name, Ns::Type)))
            }
            "enum" => {
                let inner = self.scope(Some(scope), Space::Enum, self.model.defs.len());
                (DefKind::Enum(inner), Some((name, Ns::Type)))
            }
            "trait" if words.iter().any(|t| t.0 == "{") => {
                let inner = self.scope(Some(scope), Space::Trait, self.model.defs.len());
                (DefKind::Trait(inner), Some((name, Ns::Type)))
            }
            "impl" => (DefKind::Impl(words.iter().any(|t| t.0 == "for")), None),
            "use" => (DefKind::Use, None),
            "extern" if words.get(1).is_some_and(|t| t.0 == "crate") => {
                let named = words.iter().rev().map(|t| t.0).find(|t| *t != ";").unwrap_or("_");
                (DefKind::ExternCrate, Some((named, Ns::Type)))
            }
            "extern" => return self.foreign(file, node, scope, module),
            "macro_rules" | "macro" => {
                let legacy = kind == "macro_rules";
                let export = legacy && attrs.export;
                if attrs.builtin.is_none()
                    && let Some(tokens) = node.child_nodes().filter(|n| n.kind() == N::TokenTree).last()
                {
                    self.bodies.entry(name).or_default().push(tokens);
                }
                let rules = Macro {
                    legacy,
                    features: Features {
                        decl_macro: self.model.features.contains("decl_macro"),
                        macro_metavar_expr: self.model.features.contains("macro_metavar_expr"),
                        macro_metavar_expr_concat: self.model.features.contains("macro_metavar_expr_concat"),
                    },
                    transparency: attrs.transparency.unwrap_or(if legacy {
                        Transparency::SemiOpaque
                    } else {
                        Transparency::Opaque
                    }),
                    edition_panic: attrs.edition_panic,
                };
                let d = self.add(
                    Def {
                        kind: DefKind::Macro(rules),
                        scope: if export { 0 } else { scope },
                        nominal: if export {
                            Visibility::Public
                        } else if !legacy {
                            nominal
                        } else {
                            Visibility::Restricted(0)
                        },
                        ..def
                    },
                    (export || !legacy).then_some((name, Ns::Macro)),
                );
                if let Some(registration) = attrs.builtin {
                    let operation = match registration {
                        Registration::ByName => name,
                        Registration::Named(op) => op,
                    };
                    self.model.builtins.insert(d, operation);
                }
                if legacy {
                    let previous = self.textual.replace(self.model.textual.len());
                    let rules = Some((name, d, self.name_mark(file, node, name)));
                    self.model.textual.push(Textual { rules, previous });
                }
                return;
            }
            _ => return,
        };
        let d = self.add(Def { kind, ..def }, binding);
        self.model.scopes[scope].items.push(d);
        let mark = self.textual;
        if self.expanding {
            self.owners.extend([keyword, name]);
        }
        match kind {
            DefKind::Mod(_) | DefKind::Use | DefKind::ExternCrate => {}
            DefKind::Fn | DefKind::Const | DefKind::Static => self.body(file, node, scope, &[]),
            _ => self.header(file, node, scope),
        }
        match kind {
            DefKind::Mod(inner) if words.iter().any(|t| t.0 == "{") => self.module(file, node, inner),
            DefKind::Mod(inner) => match self.links.get(&(file, node.range().start)) {
                Some(&linked) => {
                    let files = self.files;
                    self.module(linked, files[linked].1.root(), inner);
                }
                None => {
                    self.partial("module file");
                    self.unread |= file >= self.files.len() && attrs.macro_use.is_some();
                }
            },
            DefKind::Struct | DefKind::Union => self.fields(file, node, d, None),
            DefKind::Enum(inner) => self.variants(file, node, d, inner),
            DefKind::Trait(inner) => self.members(file, node, d, Some(inner)),
            DefKind::Impl(_) => self.members(file, node, d, None),
            DefKind::Use => {
                let first = self.model.imports.len();
                self.imports(node, scope, d, nominal);
                if attrs.prelude && matches!(&self.model.imports[first..], [Import { name: None, .. }]) {
                    self.model.preludes.insert(first);
                }
            }
            DefKind::ExternCrate => self
                .model
                .macro_crates
                .extend(attrs.macro_use.clone().map(|names| (d, names))),
            _ => {}
        }
        if self.expanding {
            self.owners.truncate(self.owners.len() - 2);
        }
        if attrs.macro_use.is_none() {
            self.textual = mark;
        }
    }

    fn fields(&mut self, file: usize, node: SyntaxNode<'t>, owner: usize, inherited: Option<Visibility>) {
        let (at, module) = (self.model.defs[owner].at, self.model.defs[owner].module);
        for field in node.child_nodes().filter(|c| c.kind() == N::Field) {
            match Attrs::read(field, self.cfg, false).active {
                Some(true) => {}
                Some(false) => continue,
                None => {
                    self.partial("cfg");
                    continue;
                }
            }
            let nominal = match inherited {
                Some(vis) => vis,
                None => self.visibility(field, module),
            };
            self.add(
                Def {
                    node: field,
                    file,
                    kind: DefKind::Field,
                    scope: at,
                    at,
                    module,
                    nominal,
                    owner: Some(owner),
                    children: Vec::new(),
                    params: Vec::new(),
                },
                None,
            );
        }
    }

    fn variants(&mut self, file: usize, node: SyntaxNode<'t>, owner: usize, scope: usize) {
        let (at, module, nominal) = {
            let def = &self.model.defs[owner];
            (def.at, def.module, def.nominal)
        };
        for variant in node.child_nodes().filter(|c| c.kind() == N::Field) {
            match Attrs::read(variant, self.cfg, false).active {
                Some(true) => {}
                Some(false) => continue,
                None => {
                    self.partial("cfg");
                    continue;
                }
            }
            let name = direct_tokens(variant).find(|(_, k)| word(*k)).map_or("_", |t| t.0);
            // A unit or tuple variant is also a value: its constructor.
            if !direct_tokens(variant).any(|t| t.0 == "{") && name != "_" {
                let key = Key {
                    name,
                    ns: Ns::Value,
                    anon: 0,
                };
                self.model.scopes[scope]
                    .names
                    .insert(key, Decl::Def(self.model.defs.len()));
            }
            let v = self.add(
                Def {
                    node: variant,
                    file,
                    kind: DefKind::Variant,
                    scope,
                    at,
                    module,
                    nominal,
                    owner: Some(owner),
                    children: Vec::new(),
                    params: Vec::new(),
                },
                Some((name, Ns::Type)),
            );
            self.fields(file, variant, v, Some(nominal));
        }
    }

    /// The associated items of a trait or an implementation. A trait binds them in its own scope.
    fn members(&mut self, file: usize, node: SyntaxNode<'t>, owner: usize, space: Option<usize>) {
        let (at, module, inherited) = {
            let def = &self.model.defs[owner];
            (def.at, def.module, def.nominal)
        };
        for member in node.child_nodes().filter(|c| c.kind() == N::Item) {
            let attrs = Attrs::read(member, self.cfg, false);
            match attrs.active {
                Some(true) => {}
                Some(false) => continue,
                None => {
                    self.partial("cfg");
                    continue;
                }
            }
            let words = direct(member);
            if self.call(file, member, &words, at, Some((owner, space))) {
                continue;
            }
            if let Some((name, derive)) = attrs.adds(&self.tools) {
                if self.expanding {
                    self.model.attributes.push((file, member, name));
                    continue;
                }
                self.rewrite(file, member, derive);
            }
            let (kind, ns, keyword) = if words.iter().any(|t| t.0 == "fn") {
                (DefKind::AssocFn, Ns::Value, "fn")
            } else if words.iter().any(|t| t.0 == "type") {
                (DefKind::AssocTy, Ns::Type, "type")
            } else if words.iter().any(|t| t.0 == "const") {
                (DefKind::AssocConst, Ns::Value, "const")
            } else {
                continue;
            };
            let name = words
                .iter()
                .skip_while(|t| t.0 != keyword)
                .skip(1)
                .find(|(_, k)| name(*k))
                .map_or("_", |t| t.0);
            let nominal = match space {
                Some(_) => inherited,
                None => self.visibility(member, module),
            };
            self.add(
                Def {
                    node: member,
                    file,
                    kind,
                    scope: space.unwrap_or(at),
                    at,
                    module,
                    nominal,
                    owner: Some(owner),
                    children: Vec::new(),
                    params: Self::params(member),
                },
                space.map(|_| (name, ns)),
            );
            if self.expanding {
                self.owners.push(name);
            }
            self.body(file, member, at, &[]);
            if self.expanding {
                self.owners.pop();
            }
        }
    }

    /// The items of an `extern` block. Each one is bound in the scope that holds the block.
    fn foreign(&mut self, file: usize, node: SyntaxNode<'t>, scope: usize, module: usize) {
        for member in node.child_nodes().filter(|c| c.kind() == N::Item) {
            match Attrs::read(member, self.cfg, false).active {
                Some(true) => {}
                Some(false) => continue,
                None => {
                    self.partial("cfg");
                    continue;
                }
            }
            let words = direct(member);
            if self.call(file, member, &words, scope, None) {
                continue;
            }
            let (kind, ns, keyword) = match words
                .iter()
                .map(|t| t.0)
                .find(|w| matches!(*w, "fn" | "static" | "type"))
            {
                Some("fn") => (DefKind::Fn, Ns::Value, "fn"),
                Some("static") => (DefKind::Static, Ns::Value, "static"),
                Some(_) => (DefKind::ForeignTy, Ns::Type, "type"),
                None => continue,
            };
            let name = words
                .iter()
                .skip_while(|t| t.0 != keyword)
                .skip(1)
                .find(|(_, k)| name(*k))
                .map_or("_", |t| t.0);
            let nominal = self.visibility(member, module);
            let d = self.add(
                Def {
                    node: member,
                    file,
                    kind,
                    scope,
                    at: scope,
                    module,
                    nominal,
                    owner: None,
                    children: Vec::new(),
                    params: Self::params(member),
                },
                Some((name, ns)),
            );
            self.model.scopes[scope].items.push(d);
            self.header(file, member, scope);
        }
    }

    /// Record each import of a `use` item.
    fn imports(&mut self, node: SyntaxNode<'t>, scope: usize, def: usize, nominal: Visibility) {
        for leaf in leaves(node) {
            let textual = if !leaf.global && leaf.path.is_empty() && self.model.modern {
                leaf.name
                    .filter(|&(_, types)| !types)
                    .and_then(|(name, _)| self.model.textual(self.textual, name).next())
            } else {
                None
            };
            let i = self.model.imports.len();
            let anon = if leaf.anonymous { i + 1 } else { 0 };
            // The next round resolves an import of an output. Until then the import hides its name.
            if self.model.defs[def].file >= self.files.len() {
                let (scope, name) = (&mut self.model.scopes[scope], leaf.binding);
                if leaf.name.is_none() {
                    scope.open = Some(i);
                } else {
                    for ns in [Ns::Type, Ns::Macro] {
                        let key = Key { name, ns, anon };
                        scope.names.entry(key).or_insert(Decl::Single(i, ns));
                    }
                }
            }
            self.model.imports.push(Import {
                root: None,
                textual,
                scope,
                def,
                path: leaf.path,
                global: leaf.global,
                name: leaf.name.map(|(n, _)| n),
                binding: leaf.binding,
                anon,
                types: leaf.name.is_some_and(|(_, types)| types),
                nominal,
                target: Target::Unknown,
                resolved: false,
            });
        }
    }
}

/// One import of a `use` item, as its tree writes it.
pub(crate) struct Leaf<'t> {
    pub(crate) path: Vec<&'t str>,
    /// The path starts with `::`.
    pub(crate) global: bool,
    /// The imported name, and whether `self` names it. A glob has none.
    pub(crate) name: Option<(&'t str, bool)>,
    /// The name that the import binds. A glob and `as _` have `_`.
    pub(crate) binding: &'t str,
    /// `as _` binds no name.
    pub(crate) anonymous: bool,
}

/// Each import of the `use` item `node`, in source order.
pub(crate) fn leaves(node: SyntaxNode<'_>) -> Vec<Leaf<'_>> {
    let mut words = Vec::new();
    let all = direct(node);
    let mut i = all.iter().position(|t| t.0 == "use").map_or(all.len(), |p| p + 1);
    while let Some((t, _)) = all.get(i) {
        if *t == ":" && all.get(i + 1).is_some_and(|n| n.0 == ":") {
            words.push("::");
            i += 2;
        } else {
            words.push(*t);
            i += 1;
        }
    }
    let mut found = Vec::new();
    tree(&words, &mut 0, Vec::new(), false, &mut found);
    found
}

fn tree<'t>(words: &[&'t str], at: &mut usize, mut prefix: Vec<&'t str>, mut global: bool, found: &mut Vec<Leaf<'t>>) {
    if words.get(*at) == Some(&"::") {
        global |= prefix.is_empty();
        *at += 1;
    }
    let mut leaf = |path, name, binding, anonymous| {
        found.push(Leaf {
            path,
            global,
            name,
            binding,
            anonymous,
        });
    };
    // Each step consumes at least one word.
    while let Some(&w) = words.get(*at) {
        *at += 1;
        match w {
            "{" => {
                while words.get(*at).is_some_and(|w| *w != "}") {
                    let before = *at;
                    tree(words, at, prefix.clone(), global, found);
                    if words.get(*at) == Some(&",") {
                        *at += 1;
                    } else if *at == before {
                        return;
                    }
                }
                *at += 1;
                return;
            }
            "*" => return leaf(prefix, None, "_", false),
            _ if words.get(*at) == Some(&"::") => {
                prefix.push(w);
                *at += 1;
            }
            _ => {
                let renamed = if words.get(*at) == Some(&"as") {
                    words.get(*at + 1).copied()
                } else {
                    None
                };
                if renamed.is_some() {
                    *at += 2;
                }
                let anonymous = renamed == Some("_");
                if w == "self" {
                    let Some(module) = prefix.pop() else { return };
                    return leaf(prefix, Some((module, true)), renamed.unwrap_or(module), anonymous);
                }
                return leaf(prefix, Some((w, false)), renamed.unwrap_or(w), anonymous);
            }
        }
    }
}
