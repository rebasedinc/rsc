//! The pinned rules for a `match` or an `if let` that gives back its own value or rebuilds an `Option`:
//! `match_as_ref`, `needless_match`, `manual_map` and `manual_filter`.

use super::references::{prefix, spanned};
use super::*;
use rsc_analysis::{SelfKind, Ty, Typed};

const MAP: (&str, &str) = ("clippy::manual_map", "manual implementation of `Option::map`");
const FILTER: (&str, &str) = ("clippy::manual_filter", "manual implementation of `Option::filter`");

/// The function around an expression with its types.
#[derive(Clone, Copy)]
pub(super) struct View<'t, 'a> {
    /// The item of the module that holds the function.
    pub(super) item: Node<'a>,
    /// The function.
    pub(super) function: Node<'a>,
    /// The types of its expressions.
    pub(super) typed: &'t Typed<'t, 't>,
    /// The facts of the crate.
    pub(super) exports: Exports<'t>,
}

impl<'t, 'a> View<'t, 'a> {
    /// The view of the innermost function around an expression of the item. A constant has no function.
    pub(super) fn of(item: Node<'a>, function: Option<Node<'a>>, types: &'t mut Inferred<'_>) -> Option<Self> {
        let (function, exports) = (function?, types.exports);
        Some(Self {
            item,
            function,
            typed: types.of(function)?,
            exports,
        })
    }
}

/// An arm of a `match`, or a branch of an `if let`. The `else` branch has no pattern.
pub(super) struct Arm<'a> {
    pub(super) pattern: Option<Node<'a>>,
    pub(super) guard: Option<Node<'a>>,
    pub(super) body: Node<'a>,
    /// An attribute stands on the arm.
    pub(super) marked: bool,
}

/// A pattern for an `Option`.
enum Shape<'a> {
    Wild,
    None,
    /// The pattern in `Some(..)`, and the number of references around it.
    Some(Node<'a>, usize),
}

/// The arm with `Some(..)` of two arms that give `None` for `None`.
struct Choice<'a> {
    inside: Node<'a>,
    references: usize,
    body: Node<'a>,
    /// The other arm holds a wildcard, so the pattern can be refutable.
    wild: bool,
}

/// How the closure of the edit takes the value of the `Option`.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Value,
    Shared,
    Exclusive,
}

/// How an expression uses a local.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Use {
    Shared,
    Exclusive,
    Value,
    Unknown,
}

/// The condition of a filter.
struct Test<'a> {
    condition: Node<'a>,
    /// The body holds an `unsafe` block.
    guarded: bool,
    /// The condition removes the value.
    negated: bool,
    /// The binding, and the value in `Some(..)` that names it.
    name: Span,
    kept: Node<'a>,
}

/// Check a `match` expression.
pub(super) fn matched<'a>(view: View<'_, 'a>, n: Node<'a>, out: &mut Output) {
    let (Some(scrutinee), Some(arms)) = (first(n), arms(n)) else {
        return;
    };
    borrowed(view, n, scrutinee, &arms, out);
    if arms.len() > 1
        && arms.iter().all(|a| {
            a.guard.and_then(one).is_none_or(|g| !effects(g))
                && a.pattern.is_some_and(|p| {
                    if src(p) == "_" {
                        equal::value(scrutinee, plain(a.body))
                    } else {
                        repeats(p, plain(a.body))
                    }
                })
        })
        && unchanged(view, n, scrutinee, arms.iter().any(|a| a.pattern.is_some_and(whole)))
    {
        out.add(
            "clippy::needless_match",
            "this match expression is unnecessary",
            spanned(view.function, n),
        )
        .replace(MACHINE, src(scrutinee).to_owned());
    }
    rebuilt(view, n, scrutinee, &arms, out);
}

/// Check an `if let` with an `else` branch.
pub(super) fn tested<'a>(view: View<'_, 'a>, n: Node<'a>, out: &mut Output) {
    let Some((test, yes, Some(no))) = branches(n) else {
        return;
    };
    let (Some(pattern), Some(scrutinee), N::Let) = (first(test), arg(test), test.kind()) else {
        return;
    };
    let arm = |pattern, body| Arm {
        pattern,
        guard: None,
        body,
        marked: false,
    };
    rebuilt(view, n, scrutinee, &[arm(Some(pattern), yes), arm(None, no)], out);
    if !otherwise(view.function, n) && branched(view.typed, n) && unchanged(view, n, scrutinee, true) {
        out.add(
            "clippy::needless_match",
            "this if-let expression is unnecessary",
            spanned(view.function, n),
        )
        .replace(MACHINE, src(scrutinee).to_owned());
    }
}

/// Check `option.and_then(|x| if test { Some(x) } else { None })`.
pub(super) fn chained<'a>(view: View<'_, 'a>, n: Node<'a>, out: &mut Output) {
    let typed = view.typed;
    let (Some(receiver), Some(taken), None) = (method(n, "and_then"), arg(n), n.child_nodes().nth(2)) else {
        return;
    };
    let own = typed.ty(receiver);
    if !matches!(own, None | Some(Ty::Std("Option", _)))
        || [receiver, taken].iter().any(|v| called(bare(*v)).is_some())
        || !closure(taken)
        || word(taken, "async")
        || params(taken).nth(1).is_some()
    {
        return;
    }
    let test = params(taken)
        .next()
        .and_then(|p| child(p, N::Pattern))
        .zip(taken.child_nodes().last())
        .and_then(|(pattern, body)| filtered(view, pattern, body, receiver));
    let (Some(test), Some(name)) = (test, first(n).and_then(ident_of)) else {
        return;
    };
    let hit = out.add(FILTER.0, FILTER.1, name.start..n.range().end);
    let Some(parameter) = parameter(view, &test, receiver, Mode::Value) else {
        return;
    };
    let condition = match (test.guarded, test.negated) {
        (false, false) => written(test.condition).into_owned(),
        (false, true) => negation(typed, test.condition),
        (true, negated) => {
            let sign = if negated { "!" } else { "" };
            format!("{sign}unsafe {{ {} }}", written(test.condition))
        }
    };
    let moved = if word(taken, "move") { "move " } else { "" };
    hit.replace(MACHINE, format!("filter({moved}|{parameter}| {condition})"));
}

// The name of the method in `x.method` or `x.method::<T>`.
fn ident_of(callee: Node<'_>) -> Option<Span> {
    ident(callee).or_else(|| first(callee).filter(|c| c.kind() == N::Postfix).and_then(ident))
}

// The arms of a `match`. A `cfg` between them can hide another arm.
pub(super) fn arms(n: Node<'_>) -> Option<Vec<Arm<'_>>> {
    let (mut all, mut pattern, mut guard, mut marked) = (Vec::new(), None, None, false);
    for part in n.child_nodes().skip(1) {
        match part.kind() {
            N::Attribute => {
                let mut names = part.tokens().filter(|(k, _)| *k == Kind::Ident);
                if names.next().is_some_and(|(_, r)| slice(part, r) == "cfg") {
                    return None;
                }
                marked = true;
            }
            N::Pattern if pattern.is_none() => pattern = Some(part),
            N::Condition => guard = Some(part),
            _ => all.push(Arm {
                pattern: pattern.take(),
                guard: guard.take(),
                body: part,
                marked: std::mem::take(&mut marked),
            }),
        }
    }
    Some(all)
}

// The expression without the blocks and the parentheses around it.
fn plain(n: Node<'_>) -> Node<'_> {
    let mut n = n;
    loop {
        let next = bare(unblocked(n));
        if next.range() == n.range() {
            return n;
        }
        n = next;
    }
}

// Whether the expression is `None`.
fn empty(typed: &Typed<'_, '_>, n: Node<'_>) -> bool {
    n.kind() == N::Path && typed.variant(n) == Some("None")
}

// The value of `Some(value)`.
fn full<'a>(typed: &Typed<'_, '_>, n: Node<'a>) -> Option<Node<'a>> {
    let mut parts = n.child_nodes();
    let (path, value) = (parts.next()?, parts.next()?);
    (n.kind() == N::Postfix
        && src(n).ends_with(')')
        && parts.next().is_none()
        && path.kind() == N::Path
        && typed.variant(path) == Some("Some"))
    .then_some(value)
}

fn shape<'a>(typed: &Typed<'_, '_>, pattern: Node<'a>) -> Option<Shape<'a>> {
    let (mut at, mut references) = (pattern, 0);
    // `&` and parentheses hold one pattern. The depth of the tree bounds the loop.
    while src(at).starts_with(['&', '(']) && !word(at, ",") {
        references += at
            .children()
            .filter(|c| matches!(c, Element::Token(_, r) if slice(at, r.clone()) == "&"))
            .count();
        at = one(at).filter(|p| p.kind() == N::Pattern)?;
    }
    if src(at) == "_" {
        return Some(Shape::Wild);
    }
    let mut parts = at.child_nodes();
    let path = parts.next().filter(|p| p.kind() == N::Path)?;
    match (typed.variant(path)?, parts.next(), parts.next()) {
        ("None", None, None) => Some(Shape::None),
        ("Some", Some(inside), None) if word(at, "(") && inside.kind() == N::Pattern && src(inside) != ".." => {
            Some(Shape::Some(inside, references))
        }
        _ => None,
    }
}

fn choice<'a>(typed: &Typed<'_, '_>, arms: &[Arm<'a>]) -> Option<Choice<'a>> {
    let [a, b] = arms else { return None };
    if a.guard.is_some() || b.guard.is_some() {
        return None;
    }
    let read = |arm: &Arm<'a>| arm.pattern.map_or(Some(Shape::Wild), |p| shape(typed, p));
    let (none, wild, inside, references, body) = match (read(a)?, read(b)?) {
        (Shape::Some(p, references), other @ (Shape::Wild | Shape::None)) => {
            (b, matches!(other, Shape::Wild), p, references, a.body)
        }
        (other @ (Shape::Wild | Shape::None), Shape::Some(p, references)) => {
            (a, matches!(other, Shape::Wild), p, references, b.body)
        }
        _ => return None,
    };
    empty(typed, plain(none.body)).then_some(Choice {
        inside,
        references,
        body,
        wild,
    })
}

// The name that a pattern binds alone, and how: `x`, `mut x`, `ref x` or `ref mut x`, also before `@`.
fn named(pattern: Node<'_>) -> Option<(Span, Option<Mode>, bool)> {
    let (name, holder) = bound(pattern).into_iter().next()?;
    if holder.range() != pattern.range() {
        return None;
    }
    let (by, mutable) = (word(pattern, "ref"), word(pattern, "mut"));
    let mode = by.then_some(if mutable { Mode::Exclusive } else { Mode::Shared });
    Some((name, mode, mutable && !by))
}

// The type in an `Option` type.
fn option(ty: Option<&Ty>) -> Option<&Ty> {
    match ty {
        Some(Ty::Std("Option", args)) => args.first().filter(|a| **a != Ty::Unknown),
        _ => None,
    }
}

// `None => None` with `Some(ref x) => Some(x)`.
fn borrowed<'a>(view: View<'_, 'a>, n: Node<'a>, scrutinee: Node<'a>, arms: &[Arm<'a>], out: &mut Output) {
    let typed = view.typed;
    let Some(choice) = choice(typed, arms).filter(|c| !c.wild && c.references == 0) else {
        return;
    };
    let Some((name, Some(mode), _)) = named(choice.inside) else {
        return;
    };
    let Some(value) = full(typed, plain(choice.body)).filter(|v| src(*v) == slice(n, name.clone())) else {
        return;
    };
    // The scrutinee is no reference to an `Option`, and the value is an `Option` of a reference.
    let own = typed.ty(scrutinee);
    if !matches!(own, None | Some(Ty::Std("Option", _))) {
        return;
    }
    let (rule, exclusive) = ("clippy::match_as_ref", mode == Mode::Exclusive);
    let call = |exclusive: bool| if exclusive { "as_mut" } else { "as_ref" };
    let message = format!("manual implementation of `Option::{}`", call(exclusive));
    let text = |exclusive, cast| format!("{}.{}(){cast}", receiver(scrutinee), call(exclusive));
    let edit = match typed.expected(n).map(|e| e.ty) {
        Some(Ty::Std("Option", args)) => match (args.first(), option(own.as_ref())) {
            (Some(Ty::Ref(mutable, target)), held) => held.filter(|h| certain(h) && certain(target)).map(|h| {
                text(
                    exclusive && *mutable,
                    if **target == *h { "" } else { ".map(|x| x as _)" },
                )
            }),
            // The target can be a pointer.
            _ => return,
        },
        Some(_) => return,
        None => (typed.coerces(value) == Some(false)).then(|| text(exclusive, "")),
    };
    let hit = out.add(rule, message, spanned(view.function, n));
    if let Some(edit) = edit {
        hit.replace(MACHINE, edit);
    }
}

// The segments of a path without its generic arguments.
fn names(path: Node<'_>) -> Vec<&str> {
    path.children()
        .filter_map(|c| match c {
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, r) => Some(slice(path, r)),
            _ => None,
        })
        .collect()
}

// Whether a pattern binds the whole value, or takes it without a name.
fn whole(pattern: Node<'_>) -> bool {
    src(pattern) == "_" || named(pattern).is_some()
}

// Whether an expression gives back the value that the pattern matches, as the pinned `pat_same_as_expr` compares them.
fn repeats(pattern: Node<'_>, value: Node<'_>) -> bool {
    if let Some((name, mode, _)) = named(pattern) {
        return mode.is_none()
            && value.kind() == N::Path
            && names(value)
                .first()
                .is_some_and(|v| symbol(v) == symbol(slice(pattern, name)));
    }
    let Some(head) = first(pattern) else { return false };
    let same = |path: Node<'_>| {
        path.kind() == N::Path && names(path).first().is_some_and(|n| *n != "Self") && names(path) == names(head)
    };
    match head.kind() {
        N::Literal => one(pattern).is_some() && !word(pattern, "-") && src(head) == src(value),
        N::Path if word(pattern, "(") => {
            let (parts, given): (Vec<_>, Vec<_>) = (
                pattern.child_nodes().skip(1).collect(),
                value.child_nodes().skip(1).collect(),
            );
            value.kind() == N::Postfix
                && src(value).ends_with(')')
                && first(value).is_some_and(same)
                && parts.len() == given.len()
                && parts.iter().zip(given).all(|(p, v)| repeats(*p, bare(v)))
        }
        N::Path => one(pattern).is_some() && same(value),
        _ => false,
    }
}

// Whether each branch of an `if let` chain gives back the scrutinee.
fn branched(typed: &Typed<'_, '_>, n: Node<'_>) -> bool {
    let mut at = n;
    // Each step enters the `else` branch, so the length of the chain bounds the loop.
    loop {
        let Some((test, yes, Some(no))) = branches(at) else {
            return false;
        };
        let (Some(pattern), Some(scrutinee), N::Let) = (first(test), arg(test), test.kind()) else {
            return false;
        };
        if !repeats(pattern, plain(yes)) {
            return false;
        }
        let next = branches(no)
            .filter(|(t, _, _)| t.kind() == N::Let)
            .and_then(|(t, _, _)| arg(t));
        if next.is_some_and(|s| equal::code(s, scrutinee)) {
            at = no;
            continue;
        }
        let last = plain(no);
        return no.kind() == N::Block
            && last.kind() != N::Block
            && (matches!(shape(typed, pattern), Some(Shape::Some(..) | Shape::None)) && empty(typed, last)
                || equal::value(scrutinee, last));
    }
}

// Whether the value of `n` reaches a `let` or the result of a free function with the type of the scrutinee. `whole` tells
// that an arm gives back the scrutinee itself.
fn unchanged<'a>(view: View<'_, 'a>, n: Node<'a>, scrutinee: Node<'a>, whole: bool) -> bool {
    let typed = view.typed;
    // No coercion changes a type without a reference and without an owner of an unsized value.
    fn fixed(ty: &Ty) -> bool {
        match ty {
            Ty::Unknown | Ty::Ref(..) | Ty::Std("Box" | "Rc" | "Arc", _) => false,
            Ty::Slice(inner) | Ty::Array(inner, _) => fixed(inner),
            Ty::Tuple(parts) | Ty::Std(_, parts) | Ty::Local(_, _, parts) => parts.iter().all(fixed),
            Ty::Param(_) => true,
        }
    }
    // The value reaches a `direct` place without a change of its type. Another place has the type of an expression around it.
    let own = typed.ty(scrutinee);
    let same = |place: &Ty, direct: bool| match &own {
        Some(own) => certain(place) && (own == place || direct && !own.is_ref() && fixed(place)),
        None => direct && whole && fixed(place),
    };
    let (mut at, mut direct) = (n, true);
    for parent in ancestors(view.function, n).into_iter().rev() {
        match parent.kind() {
            N::Statement if word(parent, "let") => {
                if child(parent, N::Type).is_some() {
                    return typed.expected(at).is_some_and(|e| same(&e.ty, direct));
                }
                return if direct {
                    own.as_ref().is_some_and(|o| !o.is_ref())
                } else {
                    typed.ty(at).is_some_and(|t| same(&t, false))
                };
            }
            N::Statement if src(parent).ends_with(';') => return false,
            N::Block => {
                if parent.child_nodes().last().is_none_or(|l| l.range() != at.range()) {
                    return false;
                }
            }
            N::Item => {
                let free = ancestors(view.item, parent)
                    .last()
                    .is_none_or(|p| !word(*p, "impl") && !word(*p, "trait"));
                return free && !word(parent, "async") && same(&typed.result(), direct);
            }
            N::Expression if word(parent, "match") => {
                // The body of an arm has no type of its own in the pinned rule.
                if first(parent).is_none_or(|s| s.range() != at.range()) {
                    return false;
                }
                direct = false;
            }
            N::Expression => {
                direct &= word(parent, "if") && at.kind() != N::Condition || src(parent).starts_with("unsafe");
            }
            N::Aggregate if word(parent, "{") => return false,
            N::Aggregate => direct &= bare(parent).range() != parent.range(),
            N::Statement => {}
            N::Postfix | N::Prefix | N::Binary | N::Range | N::Let | N::LetChain | N::Condition => direct = false,
            _ => return false,
        }
        at = parent;
    }
    false
}

/// Whether `n` is the `else` part of an `if`.
pub(super) fn otherwise(function: Node<'_>, n: Node<'_>) -> bool {
    ancestors(function, n)
        .last()
        .and_then(|p| branches(*p))
        .is_some_and(|(_, _, no)| no.is_some_and(|no| no.range() == n.range()))
}

// Report `manual_map` or `manual_filter`.
fn rebuilt<'a>(view: View<'_, 'a>, n: Node<'a>, scrutinee: Node<'a>, arms: &[Arm<'a>], out: &mut Output) {
    let typed = view.typed;
    let Some(choice) = choice(typed, arms) else { return };
    let mut pattern = choice.inside;
    while src(pattern).starts_with('(') && !word(pattern, ",") {
        let Some(next) = one(pattern) else { return };
        pattern = next;
    }
    // A closure takes no or-pattern.
    if word(pattern, "|") {
        return;
    }
    let explicit = bound(pattern)
        .into_iter()
        .filter(|(_, p)| word(*p, "ref"))
        .fold(None, |mode, (_, p)| {
            let exclusive = word(p, "mut") || mode == Some(Mode::Exclusive);
            Some(if exclusive { Mode::Exclusive } else { Mode::Shared })
        });
    // The number of references around the scrutinee can be unknown.
    let mode = explicit.or_else(|| typed.ty(scrutinee).map(|ty| binding_mode(&ty, choice.references)));
    let (rule, value, body) = if let Some((value, guarded)) = mapped(typed, choice.body) {
        if unit(typed, value) || typed.coerces(value) != Some(false) {
            return;
        }
        let alone = named(pattern).filter(|_| !word(pattern, "@"));
        let itself = alone
            .as_ref()
            .is_some_and(|(name, _, _)| slice(n, name.clone()) == src(bare(value)));
        if itself && mode != Some(Mode::Value) {
            return;
        }
        let body = match alone {
            Some((name, _, _)) if !guarded && passes_to(typed, value, slice(n, name.clone())) => {
                first(bare(value)).map_or("", src).to_owned()
            }
            Some((name, _, mutable)) => {
                let mutable = if mutable { "mut " } else { "" };
                format!(
                    "|{mutable}{}| {}",
                    slice(n, name),
                    wrapped(written(value).into_owned(), guarded)
                )
            }
            None if !choice.wild && explicit.is_none() => {
                format!("|{}| {}", src(pattern), wrapped(written(value).into_owned(), guarded))
            }
            None => return,
        };
        (MAP, value, Some(format!("map({body})")))
    } else if let Some(test) = filtered(view, pattern, choice.body, scrutinee) {
        if typed.coerces(test.kept) != Some(false) || word(pattern, "@") && choice.wild {
            return;
        }
        let body = mode
            .and_then(|mode| parameter(view, &test, scrutinee, mode))
            .map(|parameter| {
                let condition = if test.negated {
                    negation(typed, test.condition)
                } else {
                    written(test.condition).into_owned()
                };
                format!("filter(|{parameter}| {})", wrapped(condition, test.guarded))
            });
        (FILTER, test.condition, body)
    } else {
        return;
    };
    if adjusted(view, n) || !movable(view, value) || conflict(typed, scrutinee, value, mode) {
        return;
    }
    let hit = out.add(rule.0, rule.1, spanned(view.function, n));
    if let (Some(mode), Some(body)) = (mode, body) {
        let edit = format!("{}.{body}", source(scrutinee, mode));
        let nested = otherwise(view.function, n);
        hit.replace(MACHINE, if nested { format!("{{ {edit} }}") } else { edit });
    }
}

// How a pattern with this number of references binds the value of an `Option` behind the references of the type.
fn binding_mode(ty: &Ty, references: usize) -> Mode {
    let (mut count, mut exclusive, mut at) = (0, true, ty);
    while let Ty::Ref(mutable, inner) = at {
        (count, exclusive, at) = (count + 1, exclusive && *mutable, inner);
    }
    match (count == references, exclusive) {
        (true, _) => Mode::Value,
        (false, true) => Mode::Exclusive,
        (false, false) => Mode::Shared,
    }
}

// The text in an `unsafe` block when the source holds one. A block keeps its own braces.
fn wrapped(text: String, guarded: bool) -> String {
    match (guarded, text.starts_with('{')) {
        (false, _) => text,
        (true, true) => format!("unsafe {text}"),
        (true, false) => format!("unsafe {{ {text} }}"),
    }
}

// The scrutinee as the receiver of `map` or `filter`.
fn source(scrutinee: Node<'_>, mode: Mode) -> String {
    let mut n = scrutinee;
    while let Some((_, value)) = prefix(bare(n)).filter(|(o, _)| o.starts_with('&')) {
        n = value;
    }
    let open = bare(n).range() == n.range() && (matches!(n.kind(), N::Prefix | N::Binary | N::Range) || closure(n));
    let by = match mode {
        Mode::Value => "",
        Mode::Shared => ".as_ref()",
        Mode::Exclusive => ".as_mut()",
    };
    if open {
        format!("({}){by}", src(n))
    } else {
        format!("{}{by}", src(n))
    }
}

// The value of `Some(value)` in the body of an arm, and whether an `unsafe` block stands around it.
fn mapped<'a>(typed: &Typed<'_, '_>, body: Node<'a>) -> Option<(Node<'a>, bool)> {
    let (mut at, mut guarded) = (bare(body), false);
    // Each step enters a block, so the depth of the tree bounds the loop.
    while let Some(value) = layer(at) {
        guarded |= at.kind() == N::Expression;
        at = bare(value);
    }
    full(typed, at).map(|value| (value, guarded))
}

// The value of a block or an `unsafe` block without statements.
fn layer(n: Node<'_>) -> Option<Node<'_>> {
    let block = match n.kind() {
        N::Block => n,
        N::Expression if word(n, "unsafe") => child(n, N::Block)?,
        _ => return None,
    };
    one(block).filter(|s| !src(*s).ends_with(';')).and_then(one)
}

// Whether a value is a call that passes the binding alone to a function that can stand for the closure.
fn passes_to(typed: &Typed<'_, '_>, value: Node<'_>, name: &str) -> bool {
    let call = bare(value);
    call.kind() == N::Postfix
        && src(call).ends_with(')')
        && method_name(call).is_none()
        && call.child_nodes().nth(2).is_none()
        && arg(call).is_some_and(|a| src(bare(a)) == name)
        && typed.reducible(call) == Some(true)
}

// Whether the value of `Some(value)` can have the unit type. An unknown function counts as one with a value, because
// `Option<()>` is rare, unless its name is the name of a standard function without a value.
fn unit(typed: &Typed<'_, '_>, value: Node<'_>) -> bool {
    const EMPTY: [&str; 40] = [
        "append",
        "clear",
        "clone_from",
        "clone_from_slice",
        "copy_from_slice",
        "copy_within",
        "drop",
        "extend",
        "extend_from_slice",
        "fill",
        "fill_with",
        "for_each",
        "forget",
        "make_ascii_lowercase",
        "make_ascii_uppercase",
        "notify_all",
        "notify_one",
        "push",
        "push_back",
        "push_front",
        "push_str",
        "reserve",
        "reserve_exact",
        "resize",
        "resize_with",
        "retain",
        "retain_mut",
        "reverse",
        "rotate_left",
        "rotate_right",
        "set",
        "shrink_to_fit",
        "sort",
        "sort_by",
        "sort_by_key",
        "sort_unstable",
        "sort_unstable_by",
        "store",
        "swap",
        "truncate",
    ];
    if let Some(ty) = typed.ty(value) {
        return ty == Ty::Tuple(Vec::new());
    }
    let value = bare(value);
    let last = |path: Node<'_>| names(path).last().is_some_and(|n| EMPTY.contains(n));
    src(value) == "()"
        || method_name(value).is_some_and(|name| EMPTY.contains(&name))
        || value.kind() == N::Postfix && first(value).is_some_and(|f| f.kind() == N::Path && last(f))
}

// The condition of `if test { Some(x) } else { None }` or of its reverse for the binding `x` of the pattern. A condition
// that can change the value gives none, because `Option::filter` lends it.
fn filtered<'a>(view: View<'_, '_>, pattern: Node<'a>, body: Node<'a>, scrutinee: Node<'_>) -> Option<Test<'a>> {
    let typed = view.typed;
    let (name, mode, _) = named(pattern)?;
    let (condition, yes, no) = branches(bare(layer(body).unwrap_or(body)))?;
    let (yes, no) = (bare(layer(yes)?), bare(layer(no?)?));
    let (kept, negated) = match (empty(typed, yes), empty(typed, no)) {
        (true, false) => (no, true),
        (false, true) => (yes, false),
        _ => return None,
    };
    let local = typed.locals().at(name.start)?;
    let kept = full(typed, kept).filter(|v| identifier(*v) && typed.locals().at(v.range().start) == Some(local))?;
    let condition = bare(layer(condition).unwrap_or(condition));
    // Only a `mut` binding and a `&mut` value can change.
    let fixed = !word(pattern, "mut")
        && (mode == Some(Mode::Shared)
            || typed.ty(kept).map_or_else(
                || copies(view, scrutinee) == Some(true),
                |ty| !matches!(ty, Ty::Ref(true, _)) && certain(&ty),
            ));
    let changes = || {
        typed
            .locals()
            .within(condition.range())
            .filter(|(_, index)| *index == local)
            .any(|(at, _)| matches!(usage(typed, condition, &at), Use::Exclusive | Use::Unknown))
    };
    (fixed || !changes()).then(|| Test {
        condition,
        guarded: nodes(body, N::Expression).any(|e| word(e, "unsafe")),
        negated,
        name,
        kept,
    })
}

// The parameter of the closure for `Option::filter`, which gets a reference to the value. `None` when the condition can
// need another text for that reference.
fn parameter(view: View<'_, '_>, test: &Test<'_>, scrutinee: Node<'_>, mode: Mode) -> Option<String> {
    let typed = view.typed;
    if matches!(test.condition.kind(), N::Let | N::LetChain) {
        return None;
    }
    let name = slice(test.kept, test.name.clone());
    let copied = copies(view, scrutinee);
    // A method call and a field access look through a reference, and so does `&x` for a parameter with a stated type.
    let through = || {
        typed
            .locals()
            .within(test.condition.range())
            .filter(|(_, index)| typed.locals().at(test.name.start) == Some(*index))
            .all(|(at, _)| {
                let named = |v: Node<'_>| v.kind() == N::Path && v.range() == at;
                nodes(test.condition, N::Postfix).any(|p| accessed(p).is_some_and(named))
                    || nodes(test.condition, N::Prefix).any(|p| {
                        prefix(p).is_some_and(|(o, v)| o == "&" && named(v))
                            && typed.expected(p).is_some_and(|e| e.ty.is_ref() && certain(&e.ty))
                    })
            })
    };
    match (mode, copied) {
        (Mode::Value | Mode::Shared, Some(true)) => Some(format!("&{name}")),
        (Mode::Value | Mode::Shared, Some(false)) if through() => Some(name.to_owned()),
        (Mode::Shared, _) => Some(format!("&{name}")),
        (Mode::Exclusive, _) if through() => Some(name.to_owned()),
        _ => None,
    }
}

// Whether the value in the `Option` that the scrutinee gives is `Copy`.
fn copies(view: View<'_, '_>, scrutinee: Node<'_>) -> Option<bool> {
    let typed = view.typed;
    match option(typed.ty(scrutinee).as_ref().map(Ty::peeled)) {
        Some(Ty::Std(name, _)) if variants::OWNERS.contains(name) => return Some(false),
        Some(ty) if certain(ty) => return Some(typed.copy(ty)),
        _ => {}
    }
    // A number without a suffix has no known type.
    let mut value = bare(scrutinee);
    while let Some((_, inner)) = prefix(value).filter(|(o, _)| o.starts_with('&')) {
        value = bare(inner);
    }
    if value.kind() == N::Path {
        let local = typed
            .locals()
            .at(value.range().start)
            .and_then(|i| typed.locals().get(i))?;
        let range = local.value.clone()?;
        value = view.function.descendants().find(|n| n.range() == range)?;
    }
    full(typed, bare(value))
        .filter(|v| numbers::unsuffixed(*v))
        .map(|_| true)
}

// The opposite condition.
fn negation(typed: &Typed<'_, '_>, condition: Node<'_>) -> String {
    text::Text::of(condition, Some(typed)).not().to_string()
}

// The value whose field or method a node names, in `x.name`.
fn accessed(n: Node<'_>) -> Option<Node<'_>> {
    let dot = |c: Node<'_>| c.kind() == N::Operator && src(c) == ".";
    first(n).filter(|_| n.kind() == N::Postfix && n.child_nodes().any(dot) && !word(n, "await"))
}

// Whether the compiler adjusts the whole expression at its place: the receiver of a method that borrows it, or an
// operand of a comparison.
fn adjusted(view: View<'_, '_>, n: Node<'_>) -> bool {
    let chain = ancestors(view.function, n);
    let mut above = chain.iter().rev().skip_while(|p| bare(**p).range() != p.range());
    match above.next() {
        Some(p) if p.kind() == N::Binary => {
            binary(*p).is_some_and(|[_, o, _]| matches!(src(o), "==" | "!=" | "<" | ">" | "<=" | ">="))
        }
        Some(p) if accessed(*p).is_some_and(|v| v.range().contains(&n.range().start)) => {
            let own = Ty::Std("Option", vec![Ty::Unknown]);
            let name = ident_of(*p).map_or("", |r| slice(*p, r));
            view.typed.inherent(&own, name) != Some(SelfKind::Value)
        }
        _ => false,
    }
}

// Whether a closure can hold the expression, as the pinned `can_move_expr_to_closure` decides: no jump leaves it, and it
// moves no part out of a local. A macro with an unknown expansion can hold a jump.
fn movable(view: View<'_, '_>, value: Node<'_>) -> bool {
    let mut stack = vec![value];
    while let Some(n) = stack.pop() {
        match n.kind() {
            N::Item => continue,
            N::Expression if closure(n) => continue,
            N::Expression if word(n, "return") || word(n, "yield") => return false,
            N::Expression if word(n, "break") || word(n, "continue") => {
                if !stays(view.function, value, n) {
                    return false;
                }
            }
            N::Expression if word(n, "!") => {
                let known = |m| equal::MACROS.contains(&m) || matches!(m, "todo" | "unimplemented");
                let jumps = n
                    .tokens()
                    .any(|(_, r)| matches!(slice(n, r), "return" | "break" | "continue" | "yield" | "await" | "?"));
                if !called(n).is_some_and(known) || jumps || fields_in(view, n) {
                    return false;
                }
            }
            N::Postfix if src(n).ends_with('?') || word(n, "await") => return false,
            // The call of a method names no field.
            N::Postfix if method_name(n).is_some() => {
                stack.extend(n.method_receiver());
                stack.extend(n.child_nodes().skip(1));
                continue;
            }
            N::Postfix => {
                let local = accessed(n).filter(|v| v.kind() == N::Path);
                if local.is_some_and(|v| {
                    outside(view.typed, value, v.range().start) && parted(view, v.range().start, src(v))
                }) {
                    return false;
                }
            }
            _ => {}
        }
        stack.extend(n.child_nodes());
    }
    true
}

// Whether a `break` or a `continue` ends a loop inside the value.
fn stays(function: Node<'_>, value: Node<'_>, jump: Node<'_>) -> bool {
    let label = jump.children().find_map(|c| match c {
        Element::Token(Kind::Lifetime | Kind::RawLifetime, r) => Some(slice(jump, r)),
        _ => None,
    });
    ancestors(value, jump)
        .into_iter()
        .filter(|l| l.kind() == N::Expression && ["loop", "while", "for"].iter().any(|w| word(*l, w)))
        .any(|l| label.is_none_or(|label| looped(function, l).1.is_some_and(|r| slice(jump, r) == label)))
}

// Whether the name at the offset is a local that the value does not declare.
fn outside(typed: &Typed<'_, '_>, value: Node<'_>, at: usize) -> bool {
    let locals = typed.locals();
    locals
        .at(at)
        .and_then(|i| locals.get(i))
        .is_some_and(|l| !value.range().contains(&l.name.start))
}

// Whether a macro group reads a field of a local that the code can move in parts.
fn fields_in(view: View<'_, '_>, call: Node<'_>) -> bool {
    let tokens: Vec<_> = call
        .tokens()
        .filter(|(k, _)| *k != Kind::Whitespace)
        .map(|(_, r)| r)
        .collect();
    tokens.windows(4).any(|w| {
        let [name, dot, _, after] = w else { return false };
        slice(call, dot.clone()) == "."
            && slice(call, after.clone()) != "("
            && outside(view.typed, call, name.start)
            && parted(view, name.start, slice(call, name.clone()))
    })
}

// Whether the code can move a field out of the local at the offset, as the pinned `can_partially_move_ty` decides. A type
// that is not known can lose a part.
fn parted(view: View<'_, '_>, at: usize, name: &str) -> bool {
    let Some(ty) = view.typed.place(at, name, &[]) else {
        return true;
    };
    if view.typed.copy(&ty) {
        return false;
    }
    match &ty {
        // A type with a destructor keeps its parts.
        Ty::Param(_) | Ty::Std("Box" | "Rc" | "Arc" | "Vec", _) => false,
        Ty::Std(_, args) => !args.iter().all(|a| view.typed.copy(a)),
        Ty::Local(..) => view.exports.types.is_none_or(|types| {
            !types.implements(&ty, "ops::Drop") && types.fields(&ty).iter().any(|f| !view.typed.copy(f))
        }),
        _ => true,
    }
}

// Whether the closure would use the local that the scrutinee borrows, although the borrow excludes that use.
fn conflict(typed: &Typed<'_, '_>, scrutinee: Node<'_>, value: Node<'_>, mode: Option<Mode>) -> bool {
    if mode == Some(Mode::Value) {
        return false;
    }
    let mut base = bare(scrutinee);
    while let Some(next) = accessed(base).or_else(|| prefix(base).filter(|(o, _)| o.starts_with('&')).map(|(_, v)| v)) {
        base = bare(next);
    }
    let Some(local) = Some(base)
        .filter(|b| b.kind() == N::Path)
        .and_then(|b| typed.locals().at(b.range().start))
    else {
        return false;
    };
    typed
        .locals()
        .within(value.range())
        .filter(|(_, index)| *index == local)
        .any(|(at, _)| mode != Some(Mode::Shared) || usage(typed, value, &at) != Use::Shared)
}

// How an expression uses the local at a name in it, as the pinned `capture_local_usage`.
pub(super) fn usage(typed: &Typed<'_, '_>, value: Node<'_>, at: &Span) -> Use {
    let Some(path) = nodes(value, N::Path).find(|p| p.range() == *at) else {
        return hidden_use(typed, value, at);
    };
    let (mut ty, mut taken, mut child) = (typed.ty(path), true, path);
    let mut above = ancestors(value, path);
    while let Some(parent) = above.pop() {
        let borrowed = |ty: &Option<Ty>| match ty {
            Some(Ty::Ref(true, _)) => Use::Exclusive,
            None => Use::Unknown,
            _ => Use::Shared,
        };
        match parent.kind() {
            N::Aggregate if bare(parent).range() != parent.range() => {}
            N::Prefix => match prefix(parent) {
                Some(("&", _)) => return Use::Shared,
                Some(("*", _)) => (ty, taken) = (typed.ty(parent), false),
                Some((o, _)) if o.starts_with('&') => return Use::Exclusive,
                _ => break,
            },
            N::Binary => {
                let Some([a, o, _]) = binary(parent) else { break };
                if equal::assigns(o) && a.range() == child.range() {
                    return Use::Exclusive;
                }
                if matches!(src(o), "==" | "!=" | "<" | ">" | "<=" | ">=") {
                    return Use::Shared;
                }
                break;
            }
            N::Postfix if accessed(parent).is_some_and(|v| v.range() == child.range()) => {
                let call = above
                    .last()
                    .filter(|c| method_name(**c).is_some() && first(**c).is_some_and(|f| f.range() == parent.range()));
                if call.is_none() {
                    ty = typed.ty(parent);
                    child = parent;
                    continue;
                }
                let name = ident_of(parent).map_or("", |r| slice(parent, r));
                const LENT: [&str; 9] = [
                    "clone",
                    "to_string",
                    "to_owned",
                    "eq",
                    "ne",
                    "cmp",
                    "partial_cmp",
                    "as_ref",
                    "borrow",
                ];
                match ty.as_ref().and_then(|ty| typed.inherent(ty, name)) {
                    Some(SelfKind::Shared) => return Use::Shared,
                    Some(SelfKind::Exclusive) => return Use::Exclusive,
                    Some(SelfKind::Value) => break,
                    None if LENT.contains(&name) || matches!(ty, Some(Ty::Ref(false, _))) => return Use::Shared,
                    None => return Use::Unknown,
                }
            }
            N::Postfix if src(parent).ends_with(']') => (ty, taken) = (typed.ty(parent), false),
            N::TokenTree => return hidden_use(typed, value, at),
            N::Let => return pattern_use(parent, &ty),
            N::Expression if word(parent, "match") && first(parent).is_some_and(|s| s.range() == child.range()) => {
                return pattern_use(parent, &ty);
            }
            N::Expression if closure(parent) && word(parent, "move") => return Use::Unknown,
            // A call takes a reference by a new borrow.
            _ if matches!(ty, Some(Ty::Ref(..))) => return borrowed(&ty),
            _ => break,
        }
        child = parent;
    }
    match &ty {
        _ if !taken => Use::Shared,
        Some(ty) if typed.copy(ty) => Use::Shared,
        Some(Ty::Ref(true, _)) => Use::Exclusive,
        Some(_) => Use::Value,
        None => Use::Unknown,
    }
}

// How the patterns of a `match` or an `if let` take their scrutinee.
fn pattern_use(n: Node<'_>, ty: &Option<Ty>) -> Use {
    let exclusive = n
        .child_nodes()
        .filter(|p| p.kind() == N::Pattern)
        .flat_map(bound)
        .any(|(_, p)| word(p, "ref") && word(p, "mut"));
    match ty {
        _ if exclusive => Use::Exclusive,
        Some(Ty::Ref(true, _)) => Use::Exclusive,
        Some(_) => Use::Shared,
        None => Use::Unknown,
    }
}

// How a name without a node uses its local: a field `S { x }`, or a name in a macro group. A formatting macro borrows
// its arguments.
fn hidden_use(typed: &Typed<'_, '_>, value: Node<'_>, at: &Span) -> Use {
    const LENT: [&str; 12] = [
        "assert",
        "assert_eq",
        "assert_ne",
        "debug_assert",
        "eprint",
        "eprintln",
        "format",
        "format_args",
        "panic",
        "print",
        "println",
        "unreachable",
    ];
    let name = slice(value, at.clone());
    if typed.place(at.start, name, &[]).is_some_and(|ty| typed.copy(&ty)) {
        return Use::Shared;
    }
    let call = nodes(value, N::Expression)
        .filter(|e| e.range().contains(&at.start))
        .filter_map(|e| Some((e, called(e)?)))
        .last();
    let Some((call, _)) = call.filter(|(_, m)| LENT.contains(m)) else {
        return Use::Unknown;
    };
    let next = call.tokens().find(|(k, r)| r.start >= at.end && *k != Kind::Whitespace);
    match next {
        Some((_, r)) if matches!(slice(call, r.clone()), "," | ")" | "]" | "}") => Use::Shared,
        _ => Use::Unknown,
    }
}
