//! The pinned `matches` pass: the rules on a `match`, an `if let`, a `while let` and `matches!`, in the order of that
//! pass. A rule stays silent when the types of the function do not show a fact that it needs.

use super::body::Body;
use super::maps::{self, Arm, Mode};
use super::options::reindent;
use super::references::{self, prefix};
use super::text::Text;
use super::*;
use rsc_analysis::Ty;

mod bindings;
mod collapse;
mod coverage;
mod guards;
mod like;
mod outcomes;
mod redundant;
mod same;
mod single;

/// The rule for a pattern that only asks which variant a value has.
pub(super) const REDUNDANT: &str = "clippy::redundant_pattern_matching";

/// Whether a rule is on at a node.
type On<'x> = &'x dyn Fn(&'static str, Node<'_>) -> bool;

/// A `match` with its arms.
struct Match<'a> {
    node: Node<'a>,
    scrutinee: Node<'a>,
    arms: Vec<Arm<'a>>,
    /// A comment stands between the arms.
    commented: bool,
}

impl<'a> Match<'a> {
    /// The pinned pass reads no arms with a `cfg` between them, or with a comment before the `{`.
    fn of(n: Node<'a>) -> Option<Self> {
        let (scrutinee, arms) = (first(n)?, maps::arms(n)?);
        let open = n.children().find_map(|c| match c {
            Element::Token(_, r) if r.start >= scrutinee.range().end && slice(n, r.clone()) == "{" => Some(r.start),
            _ => None,
        })?;
        // The arm that holds an offset: from its pattern to the end of its body.
        let held = |at: usize| {
            let mut arms = arms
                .iter()
                .filter_map(|a| Some(a.pattern?.range().start..a.body.range().end));
            arms.any(|r| r.contains(&at))
        };
        let comments: Vec<_> = n.children().filter_map(comment).filter(|r| !held(r.start)).collect();
        let early = |r: &Span| (scrutinee.range().end..open).contains(&r.start);
        (!comments.iter().any(early)).then(|| Self {
            node: n,
            scrutinee,
            commented: comments.iter().any(|r| r.start > open),
            arms,
        })
    }
}

impl<'a> Match<'a> {
    /// Whether the `match` is a statement without a semicolon, and not the value of its block. `around` gives the nodes
    /// around it, without parentheses.
    fn stands(&self, around: &[Node<'a>]) -> bool {
        let [statement, block, ..] = around else { return false };
        statement.kind() == N::Statement
            && !word(*statement, ";")
            && !word(*statement, "let")
            && result(*block).is_none_or(|v| v.range().start != statement.range().start)
    }

    /// The body of an arm as the block of an `if`, as the pinned `expr_block` writes it. `empty` tells that a body that
    /// gives a value gives `()`.
    fn block(&self, body: &Body<'_, '_, 'a>, n: Node<'a>, empty: bool) -> String {
        // The label of a block or a loop stands before its node.
        let (span, label) = looped(body.function, n);
        let text = slice(n, span);
        let own = unwrapped(n);
        let words = ["const", "for", "if", "loop", "match", "unsafe", "while"];
        let closed = own.kind() == N::Block
            || own.kind() == N::Expression
                && !closure(own)
                && (called(own).is_some() || words.iter().any(|w| word(own, w)));
        if empty && !closed && !never(body, own) {
            return format!("{{ {text}; }}");
        }
        let text = reindent(text, indent(self.node).len());
        if n.kind() == N::Block && label.is_none() {
            text
        } else {
            format!("{{ {text} }}")
        }
    }
}

/// Whether an expression is a jump or a call that never gives a value.
fn never<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>) -> bool {
    const FUNCTIONS: [&str; 5] = [
        "hint::unreachable_unchecked",
        "panic::panic_any",
        "panic::resume_unwind",
        "process::abort",
        "process::exit",
    ];
    if n.kind() == N::Expression {
        return ["break", "continue", "return"].iter().any(|w| word(n, w));
    }
    let Some(path) = first(n).filter(|p| n.kind() == N::Postfix && p.kind() == N::Path) else {
        return false;
    };
    let own = body
        .typed
        .function(path)
        .and_then(|(file, start)| body.exports.definition(file, start));
    own.and_then(|f| child(f, N::Type)).is_some_and(|ty| src(ty) == "!")
        || FUNCTIONS.iter().any(|whole| body.foreign(path, whole))
}

/// Whether an expression is `()` or an empty block, also in blocks.
fn unit(n: Node<'_>) -> bool {
    let value = unwrapped(unblocked(n));
    let value = child(value, N::Block)
        .filter(|_| word(value, "unsafe"))
        .unwrap_or(value);
    let list = value.kind() == N::Aggregate && src(value).starts_with('(');
    (list || value.kind() == N::Block) && value.child_nodes().all(|s| src(s) == ";")
}

/// The type of the struct of the crate that a path names.
fn structure<'a>(body: &Body<'_, '_, 'a>, path: Node<'a>) -> Option<Ty> {
    let (own, variant) = body.typed.constructor(path)?;
    let (_, item) = body.typed.types().declaration(&own)?;
    (variant.is_none() && word(item, "struct")).then_some(own)
}

/// Whether a pattern certainly matches each value.
fn irrefutable<'a>(body: &Body<'_, '_, 'a>, pattern: Node<'a>) -> bool {
    let all = |parts: Vec<Node<'a>>| parts.into_iter().all(|p| irrefutable(body, p));
    match shape(pattern) {
        Shape::Wild | Shape::Rest => true,
        Shape::Name(_, _, inner) => inner.is_none_or(|p| irrefutable(body, p)),
        Shape::Reference(inner) => irrefutable(body, inner),
        Shape::Or(parts) | Shape::Tuple(parts) => all(parts),
        Shape::Path(path) => structure(body, path).is_some(),
        Shape::Variant(path, parts) => structure(body, path).is_some() && all(parts),
        Shape::Struct(path, fields) => {
            structure(body, path).is_some() && all(fields.into_iter().filter_map(|f| child(f, N::Pattern)).collect())
        }
        // Only `[..]` matches each slice.
        Shape::Slice(parts) => matches!(parts[..], [p] if matches!(shape(p), Shape::Rest)),
        Shape::Literal(_) | Shape::Range | Shape::Other => false,
    }
}

/// Whether the arm catches each value that no other arm takes: a name, `_` or `None`, without a guard.
fn catches<'a>(body: &Body<'_, '_, 'a>, arm: &Arm<'a>) -> bool {
    arm.guard.is_none()
        && arm.pattern.is_some_and(|p| match shape(p) {
            Shape::Wild | Shape::Name(..) => true,
            Shape::Path(path) => body.typed.variant(path) == Some("None"),
            _ => false,
        })
}

/// Whether the minimum version of Rust can have the alternatives of a pattern below another pattern.
fn nestable(minor: u32, pattern: Node<'_>) -> bool {
    minor >= 53 || !nodes(pattern, N::Pattern).any(|p| word(p, "|"))
}

/// The expression that gives the value which a part of the pattern takes from the constructors of the value.
fn given<'a>(body: &Body<'_, '_, 'a>, pattern: Node<'a>, part: Node<'a>, value: Node<'a>) -> Option<Node<'a>> {
    let (mut p, mut value) = (held(pattern), body.typed.origin(value)?);
    // Each step enters a child, so the depth of the tree bounds the loop.
    while p.range() != part.range() {
        let Shape::Variant(path, parts) = shape(p) else {
            return None;
        };
        let at = parts.iter().position(|p| p.range().contains(&part.range().start))?;
        let same = first(value).is_some_and(|f| equal::code(f, path)) && src(value).ends_with(')');
        if !same || parts.iter().take(at).any(|p| matches!(shape(*p), Shape::Rest)) {
            return None;
        }
        (p, value) = (held(parts[at]), body.typed.origin(value.child_nodes().nth(at + 1)?)?);
    }
    Some(value)
}

/// The only expression of a block, also with a `;` after it, through nested blocks.
fn sole(n: Node<'_>) -> Node<'_> {
    let mut n = n;
    // Each step enters a child, so the depth of the tree bounds the loop.
    while unwrapped(n).kind() == N::Block
        && let Some(statement) = one(unwrapped(n)).filter(|s| s.kind() == N::Statement && !word(*s, "let"))
        && let Some(value) = statement.child_nodes().find(|v| v.kind() != N::Attribute)
    {
        n = value;
    }
    n
}

/// The pattern behind its references, with their number.
fn behind(pattern: Node<'_>) -> (Node<'_>, usize) {
    let (mut p, mut count) = (held(pattern), 0);
    // Each step enters a child, so the depth of the tree bounds the loop.
    while let Shape::Reference(inner) = shape(p) {
        (p, count) = (held(inner), count + 1);
    }
    (p, count)
}

/// Each name of a local in an expression, with the number of its declaration there, or else with its index.
fn uses<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>) -> Vec<(Span, Result<usize, usize>)> {
    let locals = body.typed.locals();
    let mut own = Vec::new();
    let mut declaration = |index| {
        if !locals.get(index).is_some_and(|l| n.range().contains(&l.name.start)) {
            return Err(index);
        }
        Ok(own.iter().position(|i| *i == index).unwrap_or_else(|| {
            own.push(index);
            own.len() - 1
        }))
    };
    locals
        .within(n.range())
        .map(|(r, index)| (r, declaration(index)))
        .collect()
}

/// Whether the value of an expression comes only from literals and operators.
fn constant(n: Node<'_>) -> bool {
    let n = maps::plain(n);
    match n.kind() {
        N::Literal => true,
        N::Prefix => prefix(n).is_some_and(|(o, v)| matches!(o, "-" | "!" | "&") && constant(v)),
        N::Binary => {
            binary(n).is_some_and(|[a, o, b]| src(o) != "as" && !equal::assigns(o) && constant(a) && constant(b))
        }
        N::Aggregate => !word(n, "{") && n.child_nodes().all(constant),
        _ => false,
    }
}

/// The value of a character or a byte literal.
fn character(n: Node<'_>) -> Option<char> {
    let text = src(n).strip_suffix('\'').map(|_| src(n))?;
    let value = text::unescape(text.strip_prefix('b').unwrap_or(text))?;
    let mut chars = value.chars();
    chars.next().filter(|_| chars.next().is_none())
}

/// The range of a comment.
fn comment(c: Element<'_>) -> Option<Span> {
    match c {
        Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), r) => Some(r),
        _ => None,
    }
}

/// The form of a pattern without the parentheses around it.
enum Shape<'a> {
    Wild,
    Rest,
    /// The name, how it borrows the value, and the pattern after `@`.
    Name(Span, Option<Mode>, Option<Node<'a>>),
    /// The path and the patterns in `Path(..)`.
    Variant(Node<'a>, Vec<Node<'a>>),
    /// The path and the fields in `Path { .. }`.
    Struct(Node<'a>, Vec<Node<'a>>),
    Tuple(Vec<Node<'a>>),
    Slice(Vec<Node<'a>>),
    Or(Vec<Node<'a>>),
    Path(Node<'a>),
    /// A literal, also with a `-`.
    Literal(Node<'a>),
    Reference(Node<'a>),
    Range,
    /// A macro or a `const` block.
    Other,
}

/// The pattern in its parentheses.
fn held(pattern: Node<'_>) -> Node<'_> {
    let mut p = pattern;
    // Each step enters a child, so the depth of the tree bounds the loop.
    while p.kind() == N::Pattern
        && src(p).starts_with('(')
        && !word(p, ",")
        && let Some(inner) = one(p).filter(|c| src(*c) != "..")
    {
        p = inner;
    }
    p
}

fn shape(pattern: Node<'_>) -> Shape<'_> {
    let p = held(pattern);
    let parts = || p.child_nodes().filter(|c| c.kind() == N::Pattern).collect();
    match src(p) {
        "_" => return Shape::Wild,
        ".." => return Shape::Rest,
        _ if word(p, "|") => return Shape::Or(parts()),
        text if text.starts_with('(') => return Shape::Tuple(parts()),
        text if text.starts_with('[') => return Shape::Slice(parts()),
        _ => {}
    }
    if let Some((name, by, _)) = maps::named(p) {
        let inner = word(p, "@").then(|| p.child_nodes().last()).flatten();
        return Shape::Name(name, by, inner);
    }
    let head = first(p);
    match head.map(|c| (c.kind(), c)) {
        _ if word(p, ".") => Shape::Range,
        Some((_, inner)) if src(p).starts_with('&') => Shape::Reference(inner),
        Some((N::Path, path)) if word(p, "(") => Shape::Variant(path, parts()),
        Some((N::Path, path)) if word(p, "{") => {
            Shape::Struct(path, p.child_nodes().filter(|c| c.kind() == N::PatternField).collect())
        }
        Some((N::Path, path)) if one(p).is_some() && !word(p, "!") => Shape::Path(path),
        Some((N::Literal, _)) => Shape::Literal(p),
        _ => Shape::Other,
    }
}

/// Whether a range takes its last value: `..=` and the old `...`.
fn closed(range: Node<'_>) -> bool {
    word(range, "=") || src(range).contains("...")
}

/// The value of `true` or `false`.
fn boolean(text: &str) -> Option<bool> {
    match text {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Whether a node holds a comment.
fn commented(n: Node<'_>) -> bool {
    n.descendants()
        .any(|c| c.children().filter_map(comment).next().is_some())
}

pub(super) fn run(
    root: Node<'_>,
    exports: Exports<'_>,
    config: &ClippyConfig,
    minor: u32,
    enabled: &dyn Fn(&'static str) -> bool,
    out: &mut Output,
) {
    let on: On<'_> = &|rule, n| exports.on(rule, n.range().start).unwrap_or_else(|| enabled(rule));
    let open = |n: Node<'_>| {
        n.child_nodes()
            .last()
            .is_some_and(|f| f.kind() == N::PatternField && src(f) == "..")
    };
    for (function, block) in bodies(root) {
        let parameters = function.child_nodes().filter(|c| c.kind() == N::Parameter);
        let found: Vec<_> = parameters
            .chain([block])
            .flat_map(|part| part.descendants_pruned(|k| k == N::Item))
            .filter(|n| match n.kind() {
                N::Expression => ["match", "if", "while"].iter().any(|w| word(*n, w)) || called(*n) == Some("matches"),
                N::Postfix => src(*n).ends_with('?') || method(*n, "and_then").is_some(),
                N::Pattern => open(*n),
                _ => false,
            })
            .collect();
        if found.is_empty() {
            continue;
        }
        let typed = exports.typed(function);
        let body = typed.as_ref().map(|typed| Body {
            root,
            function,
            typed,
            exports,
            config,
            minor,
        });
        for n in found {
            check(function, body.as_ref(), n, (minor, on), out);
        }
    }
}

fn check<'a>(
    function: Node<'a>,
    body: Option<&Body<'_, '_, 'a>>,
    n: Node<'a>,
    (minor, on): (u32, On<'_>),
    out: &mut Output,
) {
    if called(n) == Some("matches") {
        let group = child(n, N::TokenTree).map(|g| g.child_nodes().collect::<Vec<_>>());
        if let Some([value, pattern, guard @ ..]) = group.as_deref()
            && pattern.kind() == N::Pattern
        {
            let side = redundant::Side {
                pattern: *pattern,
                guard: guard.first().copied(),
                value: true,
            };
            if let Some(body) = body {
                redundant::matched(body, n, *value, (&side, None), out);
            }
            redundant::constant(n, *value, *pattern, out);
        }
    } else if word(n, "match") {
        if let (Some(body), Some(arms)) = (body, maps::arms(n)) {
            collapse::matched(body, n, out);
            outcomes::panics(body, &arms, out);
            coverage::alternatives(body, &arms, out);
        }
        let Some(m) = Match::of(n) else { return };
        coverage::locked(&m, out);
        // The pinned pass reads the equal arms only when `matches!` cannot replace the match.
        let like = minor >= 42 && like::matched(function, body, &m, on, out);
        let Some(body) = body else { return };
        if !like {
            same::check(body, &m, on, out);
        }
        all(body, &m, on, out);
    } else if let Some((test, yes, no)) = branches(n)
        && test.kind() == N::Let
        && let (Some(pattern), Some(value)) = (first(test), arg(test))
    {
        if let Some(body) = body {
            collapse::tested(body, [pattern, value, yes], no, out);
        }
        if let Some(no) = no
            && minor >= 42
        {
            like::tested(function, body, n, [pattern, value, yes, no], on, out);
        }
        let Some(body) = body else { return };
        if let Some(no) = no {
            let arms = [(Some(pattern), yes), (None, no)].map(|(pattern, body)| Arm {
                pattern,
                guard: None,
                body,
                marked: false,
            });
            outcomes::check(body, n, value, &arms, on, out);
            maps::tested(body, n, out);
        }
        redundant::tested(body, n, test, out);
    } else if let Some(body) = body {
        if method(n, "and_then").is_some() {
            maps::chained(body, n, out);
        } else if n.kind() == N::Postfix {
            coverage::returned(body, n, out);
        } else if n.kind() == N::Pattern {
            coverage::rest(body, n, out);
        } else if word(n, "while")
            && let Some(test) = first(n).and_then(one).filter(|t| t.kind() == N::Let)
        {
            redundant::tested(body, n, test, out);
        }
    }
}

/// The rules on all arms of a `match`.
fn all<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, on: On<'_>, out: &mut Output) {
    if let [a, b] = m.arms.as_slice() {
        let side = |a: &Arm<'a>| {
            let value = if a.body.kind() == N::Block {
                inner(a.body)?
            } else {
                a.body
            };
            Some(redundant::Side {
                pattern: a.pattern?,
                guard: a.guard.and_then(one),
                value: boolean(src(unwrapped(value)))?,
            })
        };
        if let (Some(first), Some(second)) = (side(a), side(b).filter(|s| s.guard.is_none()))
            && first.value != second.value
        {
            redundant::matched(body, m.node, m.scrutinee, (&first, Some(&second)), out);
        }
    }
    single::check(body, m, on, out);
    coverage::overlap(body, m, out);
    coverage::variants(body, m, out);
    coverage::cases(body, m, out);
    guards::check(body, m, out);
    outcomes::check(body, m.node, m.scrutinee, &m.arms, on, out);
    maps::matched(body, m.node, out);
    bindings::check(body, m, out);
    coverage::references(body, m, out);
}
