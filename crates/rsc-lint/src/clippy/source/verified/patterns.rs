use super::*;
use rsc_syntax::Literal;

pub(super) fn run(root: Node<'_>, out: &mut Output, defaults: bool, minor: u32, exports: Exports<'_>) {
    for item in items(root) {
        let mut statement = None;
        let mut consts = Vec::new();
        for n in item.descendants() {
            if const_context(n) {
                consts.push(n.range());
            }
            match n.kind() {
                N::Statement => statement = Some(n),
                N::Expression if word(n, "match") => arms(root, n, statement, defaults, out, exports),
                N::Expression if word(n, "if") => if_let(root, n, out, exports),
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
        out.0.retain(|r| r.finding.rule != "clippy::match_like_matches_macro");
    }
}

fn if_let(root: Node<'_>, n: Node<'_>, out: &mut Output, exports: Exports<'_>) {
    let Some((test, yes, no)) = branches(n) else { return };
    if test.kind() != N::Let {
        return;
    }
    let (Some(p), Some(v)) = (first(test), arg(test)) else {
        return;
    };
    // `if let Some(b) = x { Some(value) } else { None }`. The `else` is a wildcard arm, so the pinned rule needs a
    // plain binding `b`. The edit of an `else if` is a block.
    if let Some(no) = no {
        if first(p).map(src) == Some("Some")
            && let (Some(binding), Some(then)) = (arg(p), inner(yes))
            && src(binding)
                .trim_start_matches("ref ")
                .trim_start_matches("mut ")
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
            && then.kind() == N::Postfix
            && first(then).map(src) == Some("Some")
            && then.child_nodes().nth(2).is_none()
            && let Some(value) = arg(then)
            && no.kind() == N::Block
            && inner(no).map(src) == Some("None")
            && !reference(root, exports, value)
            && let Some(edit) = map_edit(v, binding, value)
        {
            let nested = src(root)
                .get(..n.range().start)
                .is_some_and(|t| t.trim_end().ends_with("else"));
            out.add(
                "clippy::manual_map",
                "manual implementation of `Option::map`",
                n.range(),
            )
            .replace(MACHINE, if nested { format!("{{ {edit} }}") } else { edit });
        }
        return;
    }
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

fn arms(
    root: Node<'_>,
    n: Node<'_>,
    statement: Option<Node<'_>>,
    defaults: bool,
    out: &mut Output,
    exports: Exports<'_>,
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
        [_, p, guard, _, _, _] if guard.kind() == N::Condition => {
            if let Some((lhs, rhs)) = one(guard).and_then(|v| op(v, "=="))
                && let Some(key) = arg(p)
                && lhs.text() == key.text()
                && rhs.kind() == N::Literal
                // The pinned rule needs one type on both sides. A string also compares with `String`, `Ident` and
                // other types through `PartialEq<str>`, so it needs the type of the binding (thiserror, zvariant).
                && !matches!(
                    rhs.single_token(),
                    Some(Kind::Literal(
                        Literal::Str | Literal::RawStr | Literal::ByteStr | Literal::RawByteStr | Literal::CStr | Literal::RawCStr
                    ))
                )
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
            pair(root, n, [v, p, a, q, b], defaults, out, exports);
        }
        [_, p, a, q, b, r, _] => {
            if let (Some((_, h)), Some((l, _))) = (range(p), range(q))
                && l <= h
            {
                out.add("clippy::match_overlapping_arm", "some ranges overlap", p.range())
                    .also(q.range());
            }
            if a.text() == b.text() && a.kind() == N::Literal {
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
    defaults: bool,
    out: &mut Output,
    exports: Exports<'_>,
) {
    let (x, pat, y, alt, z) = (src(v), src(p), src(a), src(q), src(b));
    if pat == "true" && alt == "false" {
        out.add("clippy::match_bool", "`match` on a boolean expression", n.range())
            .replace(MACHINE, format!("if {x} {{ {y} }} else {{ {z} }}"));
    } else if [x, pat, alt].iter().all(|s| s.starts_with('&')) {
        out.add(
            "clippy::match_ref_pats",
            "you don't need to add `&` to both the expression and the patterns",
            n.range(),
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
            out.add("clippy::manual_ok_err", "manual implementation of `ok`", n.range())
                .replace(MACHINE, format!("{x}.ok()"));
        }
    } else if alt == "None"
        && first(p).map(src) == Some("Some")
        && let Some(binding) = arg(p)
    {
        let key = src(binding);
        if z == "None"
            && first(a).map(src) == Some("Some")
            && let Some(value) = arg(a)
        {
            if key.strip_prefix("ref ") == Some(src(value)) {
                out.add(
                    "clippy::match_as_ref",
                    "manual implementation of `Option::as_ref`",
                    n.range(),
                )
                .replace(MACHINE, format!("({x}).as_ref()"));
            } else {
                // A rebuilt reference needs a coercion: a borrowed scrutinee binds `&T` for another expected type
                // (aws-smithy-types), and `&mut T` gets a reborrow (sqlx). The pinned rules then stay silent.
                let coerced = src(value) == key && (x.starts_with('&') || x.contains("&mut") || x.contains("_mut("));
                // A tuple pattern binds references through a reference scrutinee, so the rebuilt value can have
                // another type (hashbrown). The pinned rule compares types.
                if src(value) == key && identifier(binding) && !coerced {
                    out.add(
                        "clippy::needless_match",
                        "this match expression is unnecessary",
                        n.range(),
                    )
                    .replace(MACHINE, x.to_owned());
                }
                if !reference(root, exports, value)
                    && let Some(edit) = map_edit(v, binding, value)
                {
                    out.add(
                        "clippy::manual_map",
                        "manual implementation of `Option::map`",
                        n.range(),
                    )
                    .replace(MACHINE, edit);
                }
            }
        // A borrowed scrutinee binds `&T`, and the pinned rule needs one type in both arms (cc).
        } else if y == key && b.kind() == N::Literal && !x.starts_with('&') {
            if defaults && z == "0" {
                out.add(
                    "clippy::manual_unwrap_or_default",
                    "match can be simplified with `.unwrap_or_default()`",
                    n.range(),
                )
                .replace(MACHINE, format!("{x}.unwrap_or_default()"));
            } else {
                out.add(
                    "clippy::manual_unwrap_or",
                    "this pattern reimplements `Option::unwrap_or`",
                    n.range(),
                )
                .replace(MACHINE, format!("{x}.unwrap_or({z})"));
            }
        } else if z == "None"
            && let Some((test, yes, Some(no))) = branches(a)
            && inner(no).map(src) == Some("None")
            && let Some(some) = inner(yes)
            && first(some).map(src) == Some("Some")
            && arg(some).map(src) == Some(key)
        {
            out.add(
                "clippy::manual_filter",
                "manual implementation of `Option::filter`",
                n.range(),
            )
            .replace(MACHINE, format!("{x}.filter(|&{key}| {})", expression(test)));
        } else if z == "()" {
            out.add(
                "clippy::single_match",
                "you seem to be trying to use `match` for destructuring a single pattern. Consider using `if let`",
                n.range(),
            )
            .replace(MACHINE, format!("if let {pat} = {x} {{ {y} }}"));
        } else if b.kind() == N::Block && b.child_nodes().count() > 1 {
            out.add(
                "clippy::single_match_else",
                "you seem to be trying to use `match` for destructuring a single pattern. Consider using `if let`",
                n.range(),
            )
            .replace(MACHINE, format!("if let {pat} = {x} {{ {y} }} else {z}"));
        }
    } else if alt == "_" {
        if y == "true" && z == "false" {
            out.add(
                "clippy::match_like_matches_macro",
                "match expression looks like `matches!` macro",
                n.range(),
            )
            .replace(REVIEW, format!("matches!({x}, {pat})"));
        }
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
            out.add(
                "clippy::single_match",
                "you seem to be trying to use `match` for an equality check. Consider using `if`",
                n.range(),
            )
            .replace(MACHINE, format!("if {x} == {pat} {{ {y} }}"));
        }
    }
}

// Whether the types of the crate give `value` a reference type. The expected type then makes rustc reborrow the value
// inside `Some`, and the pinned `manual_map` skips each coercion (`expr_requires_coercion`).
fn reference(root: Node<'_>, exports: Exports<'_>, value: Node<'_>) -> bool {
    functions(root)
        .filter(|f| f.range().start <= value.range().start && value.range().end <= f.range().end)
        .last()
        .and_then(|f| exports.typed(f))
        .and_then(|t| t.ty(value))
        .is_some_and(|t| t.is_ref())
}

// The pinned `manual_map` edit for `x` with `Some(binding)` and the value `Some(value)`. The pinned rule stays silent
// for a value that leaves the closure, for a borrow that can need a coercion such as a reborrow, and for a moved field
// of `self` (cookie, signal-hook-registry). A borrowed scrutinee needs `as_ref`, which the edit does not give.
fn map_edit(v: Node<'_>, binding: Node<'_>, value: Node<'_>) -> Option<String> {
    // A `ref` binding takes the value through `as_ref` or `as_mut`.
    let (x, key) = (src(v), src(binding));
    let (key, by) = match key.strip_prefix("ref mut ") {
        Some(k) => (k, ".as_mut()"),
        None => key.strip_prefix("ref ").map_or((key, ""), |k| (k, ".as_ref()")),
    };
    let coerced = src(value) == key && (x.contains("&mut") || x.contains("_mut("));
    // A method call such as `self.make(g)` holds `self.make`, which is no field.
    let moved = nodes(value, N::Postfix).any(|e| {
        src(e)
            .strip_prefix("self.")
            .is_some_and(|f| !f.is_empty() && f.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
            && !slice(value, e.range().end..value.range().end).starts_with('(')
    });
    if ["?", "return", "break", "continue", "await"]
        .iter()
        .any(|k| token(value, k).is_some())
        || src(value).starts_with('&')
        || x.starts_with('&')
        || coerced
        || moved
    {
        return None;
    }
    let x = if binary(v).is_some() || v.kind() == N::Prefix {
        format!("({x})")
    } else {
        x.to_owned()
    };
    // A call that passes the binding alone takes the function itself.
    let body = match (first(value), arg(value)) {
        (Some(f), Some(a))
            if value.kind() == N::Postfix
                && f.kind() == N::Path
                && key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                && src(a) == key
                && value.child_nodes().nth(2).is_none()
                && slice(value, f.range().end..value.range().end).starts_with('(') =>
        {
            src(f).to_owned()
        }
        _ => format!("|{key}| {}", expression(value)),
    };
    Some(format!("{x}{by}.map({body})"))
}

fn expression(n: Node<'_>) -> String {
    binary(n).map_or_else(
        || src(n).to_owned(),
        |[a, o, b]| format!("{} {} {}", src(a), src(o), src(b)),
    )
}
