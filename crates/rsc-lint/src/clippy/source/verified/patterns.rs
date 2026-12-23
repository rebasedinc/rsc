use super::*;
use maps::View;
use rsc_analysis::Ty;
use rsc_syntax::Literal;

/// The rule that reports a test for `Some(_)`.
pub(super) const REDUNDANT: &str = "clippy::redundant_pattern_matching";

// `defaults` tells that `manual_unwrap_or_default` is on, and `redundant` that `redundant_pattern_matching` is.
pub(super) fn run(
    root: Node<'_>,
    out: &mut Output,
    [defaults, redundant]: [bool; 2],
    minor: u32,
    exports: Exports<'_>,
) {
    let mut types = Inferred::new(exports);
    let on = |p: Node<'_>| exports.on(REDUNDANT, p.range().start).unwrap_or(redundant);
    for item in items(root) {
        let mut statement = None;
        let mut consts = Vec::new();
        // The functions around the node, the innermost last.
        let mut around: Vec<Node<'_>> = Vec::new();
        for n in item.descendants() {
            if const_context(n) {
                consts.push(n.range());
            }
            while around.last().is_some_and(|f| f.range().end <= n.range().start) {
                around.pop();
            }
            if function(n) {
                around.push(n);
            }
            let function = around.last().copied();
            match n.kind() {
                N::Statement => statement = Some(n),
                N::Expression if word(n, "match") => {
                    let view = View::of(item, function, &mut types);
                    // The pinned pass reads the equal arms only when `matches!` cannot replace the match.
                    let macros = matched(item, n, view, &on, out) && minor >= 42;
                    arms(root, n, statement, (view, defaults, macros), out);
                    if let Some(view) = view {
                        maps::matched(view, n, out);
                    }
                }
                N::Expression if word(n, "if") => {
                    if word(n, "else") && src(n).starts_with("if let") {
                        let view = View::of(item, function, &mut types);
                        tested(item, n, view, &on, out);
                        if let Some(view) = view {
                            maps::tested(view, n, out);
                        }
                    }
                    if_let(n, out);
                }
                N::Postfix if method(n, "and_then").is_some() => {
                    if let Some(view) = View::of(item, function, &mut types) {
                        maps::chained(view, n, out);
                    }
                }
                N::Pattern => {
                    if let Some(dots) = n.child_nodes().find(|v| v.kind() == N::PatternField && src(*v) == "..")
                        && let Some(t) = first(n)
                        && let Some(def) = items(root).find(|s| word(*s, "struct") && name(*s) == Some(src(t)))
                        && def
                            .child_nodes()
                            .filter(|f| f.kind() == N::Field)
                            .all(|f| n.child_nodes().any(|v| name(f) == Some(src(v))))
                    {
                        out.add(
                            "clippy::rest_pat_in_fully_bound_structs",
                            "unnecessary use of `..` pattern in struct binding. All fields were already bound",
                            n.range(),
                        )
                        .edit(dots.range(), MACHINE, "");
                    }
                }
                N::Postfix if src(n).ends_with('?') => {
                    if let Some(v) = first(n)
                        && first(v).is_some_and(|c| src(c) == "Err")
                    {
                        out.add(
                            "clippy::try_err",
                            "returning an `Err(_)` with the `?` operator",
                            n.range(),
                        )
                        .replace(MACHINE, format!("return {}", src(v)));
                    }
                }
                _ => {}
            }
        }
        // The pinned `matches` pass checks these rules outside a const context only (const-oid, encode_unicode,
        // schemars).
        if !consts.is_empty() {
            out.0.retain(|r| {
                !matches!(
                    r.finding.rule,
                    "clippy::manual_map"
                        | "clippy::manual_unwrap_or"
                        | "clippy::manual_unwrap_or_default"
                        | "clippy::manual_filter"
                        | "clippy::manual_ok_err"
                        | "clippy::match_wild_err_arm"
                ) || !consts.iter().any(|c| c.contains(&r.finding.range.start))
            });
        }
    }
    // `matches!` is stable since Rust 1.42 (unicode-normalization declares 1.36).
    if minor < 42 {
        out.0.retain(|r| r.finding.rule != MACRO);
    }
}

const MACRO: &str = "clippy::match_like_matches_macro";

/// The pinned `match_like_matches_macro` for a `match`: the last arm is `_`, and each other arm gives the opposite `bool`.
/// Only the first of two arms can have a guard. `on` tells whether `redundant_pattern_matching` is on at a pattern: it
/// reports a test for `Some(_)`. The answer tells whether the match has this form.
fn matched(
    item: Node<'_>,
    n: Node<'_>,
    view: Option<View<'_, '_>>,
    on: &impl Fn(Node<'_>) -> bool,
    out: &mut Output,
) -> bool {
    let (Some(value), Some(all)) = (first(n), maps::arms(n)) else {
        return false;
    };
    let [front, middle @ .., last] = all.as_slice() else {
        return false;
    };
    let Some(yes) = constant(front.body).filter(|yes| constant(last.body) == Some(!yes)) else {
        return false;
    };
    let binds = |g: Node<'_>| one(g).is_none_or(|v| matches!(v.kind(), N::Let | N::LetChain));
    let two = middle.is_empty() && !front.guard.is_some_and(binds);
    let tests = || std::iter::once(front).chain(middle);
    if !two && !tests().all(|a| !a.marked && a.guard.is_none() && constant(a.body) == Some(yes)) {
        return false;
    }
    let patterns: Vec<_> = tests().filter_map(|a| a.pattern).collect();
    if last.pattern.map(src) != Some("_") || patterns.iter().any(|p| full(*p) && on(*p)) || comment(n) {
        return false;
    }
    let mut pattern = patterns.into_iter().map(src).collect::<Vec<_>>().join(" | ");
    if let Some(guard) = front.guard {
        pattern.push_str(" if ");
        pattern.push_str(src(guard));
    }
    let text = matches(yes, value, &pattern, view);
    out.add(
        MACRO,
        "match expression looks like `matches!` macro",
        references::spanned(item, n),
    )
    .replace(REVIEW, text);
    true
}

/// The pinned `match_like_matches_macro` for `if let P = v { true } else { false }`.
fn tested(item: Node<'_>, n: Node<'_>, view: Option<View<'_, '_>>, on: &impl Fn(Node<'_>) -> bool, out: &mut Output) {
    let Some((test, yes, Some(no))) = branches(n).filter(|(test, ..)| test.kind() == N::Let) else {
        return;
    };
    let (Some(pattern), Some(value), Some(yes), Some(no)) = (first(test), arg(test), constant(yes), constant(no))
    else {
        return;
    };
    if yes == no || full(pattern) && on(pattern) || comment(n) {
        return;
    }
    let text = matches(yes, value, src(pattern), view);
    // The `else` part of another `if` needs its block.
    let text = if maps::otherwise(item, n) {
        format!("{{ {text} }}")
    } else {
        text
    };
    out.add(
        MACRO,
        "`if let .. else` expression looks like `matches!` macro",
        references::spanned(item, n),
    )
    .replace(REVIEW, text);
}

// `matches!(value, pattern)`, or its negation. A borrow of a reference goes.
fn matches(yes: bool, value: Node<'_>, pattern: &str, view: Option<View<'_, '_>>) -> String {
    let borrowed = references::prefix(bare(value))
        .filter(|(operator, _)| matches!(*operator, "&" | "&mut"))
        .map(|(_, v)| v)
        .filter(|v| view.and_then(|w| w.typed.ty(*v)).is_some_and(|ty| ty.is_ref()));
    let not = if yes { "" } else { "!" };
    format!("{not}matches!({}, {pattern})", src(borrowed.unwrap_or(value)))
}

// The value of `true` or `false`, also as the only content of a block.
fn constant(n: Node<'_>) -> Option<bool> {
    let value = if n.kind() == N::Block { inner(n)? } else { n };
    match src(bare(value)) {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

// The pattern `Some(_)`.
fn full(p: Node<'_>) -> bool {
    first(p).is_some_and(|path| src(path) == "Some") && arg(p).is_some_and(|x| src(x) == "_")
}

fn comment(n: Node<'_>) -> bool {
    n.tokens()
        .any(|(kind, _)| matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)))
}

fn if_let(n: Node<'_>, out: &mut Output) {
    let Some((test, yes, None)) = branches(n) else { return };
    if test.kind() != N::Let {
        return;
    }
    let (Some(p), Some(v)) = (first(test), arg(test)) else {
        return;
    };
    if src(p) == "Some(_)" {
        out.add(
            "clippy::redundant_pattern_matching",
            "redundant pattern matching",
            p.range(),
        )
        .edit(
            n.range().start..v.range().end,
            MACHINE,
            format!("if {}.is_some()", src(v)),
        );
    // The inner body must not use the binding, which the collapsed pattern moves (aws-smithy-xml, slab).
    } else if let Some(nested) = inner(yes)
        && let Some((next, body, None)) = branches(nested)
        && next.kind() == N::Let
        && let (Some(binding), Some(sub), Some(value)) = (arg(p), first(next), arg(next))
        && binding.text() == value.text()
        && occurrences(body, src(binding)).next().is_none()
    {
        out.add(
            "clippy::collapsible_match",
            "this `if let` can be collapsed into the outer `if let`",
            nested.range(),
        )
        .also(binding.range())
        .also(sub.range());
    }
}

// The rules for a `match` with two or three arms. `defaults` tells that `manual_unwrap_or_default` is on, and `macros` that
// `matches!` can replace the match.
fn arms(
    root: Node<'_>,
    n: Node<'_>,
    statement: Option<Node<'_>>,
    (view, defaults, macros): (Option<View<'_, '_>>, bool, bool),
    out: &mut Output,
) {
    let nodes: Vec<_> = n.child_nodes().collect();
    // The pinned `wildcard_in_or_patterns` reads the or-pattern of each arm. `GenericDecimal(f, _)` holds `_` as a
    // field (fraction: 11 findings). It skips a scrutinee of a `#[non_exhaustive]` type, so the other alternative
    // must show an exhaustive type.
    for p in nodes
        .iter()
        .skip(1)
        .filter(|p| p.kind() == N::Pattern && word(**p, "|"))
    {
        let alternatives: Vec<_> = p.child_nodes().filter(|q| q.kind() == N::Pattern).collect();
        if alternatives.iter().any(|q| src(*q) == "_")
            && alternatives
                .iter()
                .find(|q| src(**q) != "_")
                .is_some_and(|q| exhaustive(root, *q))
        {
            out.add(
                "clippy::wildcard_in_or_patterns",
                "wildcard pattern covers any other pattern as it will match anyway",
                p.range(),
            );
        }
    }
    match *nodes.as_slice() {
        [v, p, b] => {
            if src(p) == "_" {
                out.add(
                    "clippy::match_single_binding",
                    "this match could be replaced by its body itself",
                    n.range(),
                )
                .replace(MACHINE, src(b).to_owned());
            } else if let Some(s) = statement
                && let (Some(x), Some(t), Some(y)) = (first(s), first(p), arg(p))
                && y.text() == b.text()
                && x.kind() == N::Pattern
                && items(root).any(|i| word(i, "struct") && name(i) == Some(src(t)))
            {
                out.add(
                    "clippy::infallible_destructuring_match",
                    "you seem to be trying to use `match` to destructure a single infallible pattern",
                    s.range(),
                )
                .replace(MACHINE, format!("let {}({}) = {};", src(t), src(x), src(v)));
            }
        }
        [_, p, guard, body, _, _] if guard.kind() == N::Condition => {
            if let Some((lhs, rhs)) = one(guard).and_then(|v| op(v, "=="))
                && let Some(key) = arg(p)
                && lhs.text() == key.text()
                // The arm must not read the binding, which the literal replaces.
                && !options::mentions(body, src(key))
                // The pinned rule needs one type on both sides. Another type can compare with a literal through
                // `PartialEq` (thiserror, zvariant).
                && let Some(Ty::Std(own, _)) = view.and_then(|w| w.typed.ty(lhs))
                && match rhs.single_token() {
                    Some(Kind::Literal(Literal::Integer(_))) => rsc_analysis::INTEGERS.contains(&own),
                    Some(Kind::Literal(Literal::Char)) => own == "char",
                    _ => matches!(src(rhs), "true" | "false") && own == "bool",
                }
            {
                out.add("clippy::redundant_guards", "redundant guard", guard.range())
                    .parts(
                        REVIEW,
                        vec![
                            (key.range(), src(rhs).into()),
                            (p.range().end..guard.range().end, String::new()),
                        ],
                    );
            }
        }
        [v, p, a, q, b] => {
            if src(q) == "_" {
                wildcard(root, &[p], q, out);
            }
            pair(root, n, [v, p, a, q, b], view, defaults, out);
        }
        [_, p, a, q, b, r, _] => {
            if let (Some((_, h)), Some((l, _))) = (range(p), range(q))
                && l <= h
            {
                out.add("clippy::match_overlapping_arm", "some ranges overlap", p.range())
                    .also(q.range());
            }
            if a.text() == b.text() && a.kind() == N::Literal && !macros {
                out.add(
                    "clippy::match_same_arms",
                    "these match arms have identical bodies",
                    p.range().start..a.range().end,
                )
                .also(q.range().start..b.range().end)
                .parts(
                    REVIEW,
                    vec![
                        (p.range().start..q.range().start, String::new()),
                        (q.range(), format!("{} | {}", src(p), src(q))),
                    ],
                );
            }
            if src(r) == "_" {
                wildcard(root, &[p, q], r, out);
            }
        }
        _ => {}
    }
}

/// Whether a pattern shows an exhaustive type: a literal, a tuple, `Some`, `None`, `Ok`, `Err`, or a struct or enum of
/// the file without `#[non_exhaustive]`. `ErrorKind::NotFound` names a type of another crate, which can be one.
fn exhaustive(root: Node<'_>, q: Node<'_>) -> bool {
    let text = src(q).trim_start_matches(['&', ' ']).trim_start_matches("mut ");
    if text.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '"' | '\'' | '-' | '(' | '['))
        || matches!(text, "true" | "false")
    {
        return true;
    }
    let head = text.split(['(', '{', ' ']).next().unwrap_or_default();
    let ty = head
        .rsplit("::")
        .nth(usize::from(head.contains("::")))
        .unwrap_or_default();
    matches!(head, "Some" | "None" | "Ok" | "Err")
        || root.descendants().any(|i| {
            i.kind() == N::Item
                && (word(i, "enum") || word(i, "struct"))
                && name(i) == Some(ty)
                && !i
                    .child_nodes()
                    .any(|a| a.kind() == N::Attribute && src(a).contains("non_exhaustive"))
        })
}

fn range(p: Node<'_>) -> Option<(u64, u64)> {
    let (a, b) = src(p).split_once("..=")?;
    Some((a.parse().ok()?, b.parse().ok()?))
}

fn wildcard(root: Node<'_>, patterns: &[Node<'_>], q: Node<'_>, out: &mut Output) {
    let Some((t, _)) = patterns.first().and_then(|p| src(*p).split_once("::")) else {
        return;
    };
    let Some(def) = items(root).find(|e| word(*e, "enum") && name(*e) == Some(t)) else {
        return;
    };
    let missing = def
        .child_nodes()
        .filter(|f| f.kind() == N::Field)
        .filter_map(name)
        .map(|v| format!("{t}::{v}"))
        .filter(|v| !patterns.iter().any(|p| src(*p) == v))
        .collect::<Vec<_>>();
    match missing.len() {
        0 => {}
        1 => out
            .add(
                "clippy::match_wildcard_for_single_variants",
                "wildcard matches only a single variant and will also match any future added variants",
                q.range(),
            )
            .replace(REVIEW, missing.join("")),
        _ => out
            .add(
                "clippy::wildcard_enum_match_arm",
                "wildcard match will also match any future added variants",
                q.range(),
            )
            .replace(REVIEW, missing.join(" | ")),
    }
}

fn pair(
    root: Node<'_>,
    n: Node<'_>,
    [v, p, a, q, b]: [Node<'_>; 5],
    view: Option<View<'_, '_>>,
    defaults: bool,
    out: &mut Output,
) {
    let span = || references::spanned(root, n);
    let (x, pat, y, alt, z) = (src(v), src(p), src(a), src(q), src(b));
    // Another enum can have the variants `Some` and `None`.
    let option = || {
        let path = first(p).filter(|c| c.kind() == N::Path);
        path.and_then(|c| view?.typed.variant(c)) == Some("Some")
    };
    let block = |n: Node<'_>| match n.kind() {
        N::Block => src(n).to_owned(),
        _ => format!("{{ {} }}", src(n)),
    };
    if pat == "true" && alt == "false" {
        out.add("clippy::match_bool", "`match` on a boolean expression", span())
            .replace(MACHINE, format!("if {x} {{ {y} }} else {{ {z} }}"));
    } else if [x, pat, alt].iter().all(|s| s.starts_with('&')) {
        out.add(
            "clippy::match_ref_pats",
            "you don't need to add `&` to both the expression and the patterns",
            span(),
        )
        .parts(
            MACHINE,
            [v, p, q]
                .map(|c| (c.range(), src(c).trim_start_matches('&').into()))
                .into(),
        );
    } else if alt == "Err(_)" {
        if z.starts_with("panic!") {
            out.add("clippy::match_wild_err_arm", "`Err(_)` matches all errors", q.range());
        } else if z == "None"
            && first(p).map(src) == Some("Ok")
            && first(a).map(src) == Some("Some")
            && arg(a).map(src) == arg(p).map(src)
        {
            out.add("clippy::manual_ok_err", "manual implementation of `ok`", span())
                .replace(MACHINE, format!("{x}.ok()"));
        }
    } else if alt == "None"
        && first(p).map(src) == Some("Some")
        && let Some(binding) = arg(p)
    {
        let key = src(binding);
        // A borrowed scrutinee binds `&T`, and the pinned rule needs one type in both arms (cc).
        if y == key && b.kind() == N::Literal && !x.starts_with('&') {
            if defaults && z == "0" {
                out.add(
                    "clippy::manual_unwrap_or_default",
                    "match can be simplified with `.unwrap_or_default()`",
                    span(),
                )
                .replace(MACHINE, format!("{x}.unwrap_or_default()"));
            } else {
                out.add(
                    "clippy::manual_unwrap_or",
                    "this pattern reimplements `Option::unwrap_or`",
                    span(),
                )
                .replace(MACHINE, format!("{x}.unwrap_or({z})"));
            }
        } else if z == "()" && option() {
            out.add(
                "clippy::single_match",
                "you seem to be trying to use `match` for destructuring a single pattern. Consider using `if let`",
                span(),
            )
            .replace(MACHINE, format!("if let {pat} = {x} {}", block(a)));
        } else if b.kind() == N::Block && b.child_nodes().count() > 1 && option() {
            out.add(
                "clippy::single_match_else",
                "you seem to be trying to use `match` for destructuring a single pattern. Consider using `if let`",
                span(),
            )
            .replace(MACHINE, format!("if let {pat} = {x} {} else {z}", block(a)));
        }
    } else if alt == "_" {
        if method(v, "as_str").and_then(|v| method(v, "to_lowercase")).is_some()
            && pat.starts_with('"')
            && pat.to_lowercase() != pat
        {
            out.add(
                "clippy::match_str_case_mismatch",
                "this `match` arm has a differing case than its expression",
                p.range(),
            )
            .replace(MACHINE, pat.to_lowercase());
        }
        if method(v, "len")
            .and_then(|v| method(v, "unwrap"))
            .and_then(|v| method(v, "lock"))
            .is_some()
        {
            let end = n.range().end;
            out.add("clippy::significant_drop_in_scrutinee", "temporary with significant `Drop` in `match` scrutinee will live until the end of the `match` expression",v.range()).also(end..end);
        }
        if z == "()" && integer(p).is_some() {
            let hit = out.add(
                "clippy::single_match",
                "you seem to be trying to use `match` for an equality check. Consider using `if`",
                span(),
            );
            // A pattern reads through a reference, and `==` does not.
            if view.and_then(|w| w.typed.ty(v)).is_some_and(|ty| !ty.is_ref()) {
                hit.replace(MACHINE, format!("if {x} == {pat} {}", block(a)));
            }
        }
    }
}
