use super::*;
use std::collections::BTreeMap;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for item in items(root).filter(|i| word(*i, "fn")) {
        let Some(block) = child(item, N::Block) else { continue };
        let body: Vec<_> = block.child_nodes().collect();
        let mut locals: BTreeMap<_, _> = params(item)
            .filter_map(first)
            .map(|p| (src(p).trim_start_matches("mut "), p))
            .collect();
        let mut unused = Vec::new();
        for n in body
            .iter()
            .skip_while(|s| s.kind() != N::Statement)
            .filter(|s| s.kind() == N::Item)
        {
            out.add(
                "clippy::items_after_statements",
                "adding items after statements is confusing, since items exist from the start of the scope",
                n.range(),
            );
        }
        for (i, &s) in body.iter().enumerate().filter(|(_, s)| s.kind() == N::Statement) {
            let Some(head) = first(s) else { continue };
            if i + 1 == body.len() && !word(s, "let") {
                tail(block, s, head, body.iter().rev().nth(1).copied(), out);
            }
            if head.kind() == N::Pattern {
                let key = src(head);
                let Some(value) = s.child_nodes().skip(1).find(|n| n.kind() != N::Type) else {
                    if let Some(next) = body.get(i + 1).copied().and_then(one) {
                        late(s, key, next, out);
                    }
                    continue;
                };
                if key == "_" {
                    if call(root, value)
                        .is_some_and(|f| child(f, N::Attribute).is_some_and(|a| src(a).starts_with("#[must_use")))
                    {
                        out.add(
                            "clippy::let_underscore_must_use",
                            "non-binding `let` on a result of a `#[must_use]` function",
                            s.range(),
                        );
                    }
                    if child(s, N::Type).is_none() {
                        out.add(
                            "clippy::let_underscore_untyped",
                            "non-binding `let` without a type annotation",
                            s.range(),
                        )
                        .also(head.range().end..head.range().end + 1);
                    }
                } else {
                    if let Some(prior) = locals.insert(key, head) {
                        shadow(s, head, prior, value, out);
                    }
                    if key.starts_with('_') && value.kind() == N::Literal {
                        unused.push(head);
                    }
                    if unit(root, value) {
                        out.add("clippy::let_unit_value", "this let-binding has unit value", s.range())
                            .edit(s.range().start..value.range().start, MACHINE, "");
                    }
                }
                for v in value
                    .descendants()
                    .filter(|n| n.kind() == N::Path && src(*n).starts_with('_'))
                {
                    if let Some(old) = locals.get(src(v)) {
                        out.add(
                            "clippy::used_underscore_binding",
                            "used underscore-prefixed binding",
                            v.range(),
                        )
                        .also(old.range());
                    }
                }
                if let Some((a, b)) = op(value, "==")
                    && unit(root, a)
                    && unit(root, b)
                {
                    out.add(
                        "clippy::unit_cmp",
                        "==-comparison of unit values detected. This will always be true",
                        value.range(),
                    );
                }
            } else if src(s).ends_with(';') {
                discarded(root, s, head, out);
            }
        }
        for v in unused {
            out.add(
                "clippy::no_effect_underscore_binding",
                "binding to `_` prefixed variable with no side-effect",
                v.range(),
            );
        }
    }
}

fn call<'a>(root: Node<'a>, n: Node<'_>) -> Option<Node<'a>> {
    if n.kind() != N::Postfix {
        return None;
    }
    let callee = src(first(n)?);
    items(root).find(|i| word(*i, "fn") && name(*i) == Some(callee))
}
fn unit(root: Node<'_>, n: Node<'_>) -> bool {
    call(root, n).is_some_and(|f| child(f, N::Type).is_none_or(|t| src(t) == "()"))
}

fn shadow(s: Node<'_>, head: Node<'_>, prior: Node<'_>, value: Node<'_>, out: &mut Output) {
    let key = src(head);
    if src(value) == key {
        if src(prior) == key {
            out.add(
                "clippy::redundant_locals",
                format!("redundant redefinition of a binding `{key}`"),
                s.range(),
            )
            .also(prior.range());
        }
        out.add(
            "clippy::shadow_same",
            format!("`{key}` is shadowed by itself in `{key}`"),
            head.range(),
        )
        .also(prior.range());
    } else if value.descendants().any(|v| v.kind() == N::Path && src(v) == key) {
        out.add("clippy::shadow_reuse", format!("`{key}` is shadowed"), head.range())
            .also(prior.range());
    } else {
        out.add(
            "clippy::shadow_unrelated",
            format!("`{key}` shadows a previous, unrelated binding"),
            head.range(),
        )
        .also(prior.range());
    }
}

fn discarded(root: Node<'_>, s: Node<'_>, n: Node<'_>, out: &mut Output) {
    if n.kind() == N::Literal {
        out.add("clippy::no_effect", "statement with no effect", s.range());
    }
    if let Some((a, b)) = op(n, "+")
        && a.kind() == N::Literal
        && call(root, b).is_some()
    {
        out.add("clippy::unnecessary_operation", "unnecessary operation", s.range())
            .replace(MACHINE, format!("{}; {};", src(a), src(b)));
    }
    if n.kind() == N::Postfix
        && let (Some(v), Some(f)) = (arg(n), first(n))
        && unit(root, v)
    {
        out.add("clippy::unit_arg", "passing a unit value to a function", n.range())
            .replace(MACHINE, format!("{};\n{}{}(())", src(v), indent(n), src(f)));
    }
    if let Some((a, b)) = op(n, "&&") {
        out.add(
            "clippy::short_circuit_statement",
            "boolean short circuit operator in statement may be clearer using an explicit test",
            s.range(),
        )
        .replace(MACHINE, format!("if {} {{ {}; }}", src(a), src(b)));
    }
}

fn tail(block: Node<'_>, s: Node<'_>, n: Node<'_>, prev: Option<Node<'_>>, out: &mut Output) {
    if word(n, "return")
        && let Some(v) = one(n)
    {
        let end = block.range().end - 1;
        out.add("clippy::needless_return", "unneeded `return` statement", n.range())
            .parts(
                MACHINE,
                vec![(n.range(), src(v).into()), (n.range().end..end, String::new())],
            );
    } else if !src(s).ends_with(';') && !word(n, "if") {
        out.add("clippy::implicit_return", "missing `return` statement", n.range())
            .replace(MACHINE, format!("return {}", src(n)));
        if let Some(p) = prev
            && word(p, "let")
            && first(p).is_some_and(|k| k.text() == n.text())
            && let Some(v) = arg(p)
            && v.kind() != N::Type
        {
            out.add(
                "clippy::let_and_return",
                "returning the result of a `let` binding from a block",
                n.range(),
            )
            .also(p.range())
            .parts(MACHINE, vec![(p.range(), String::new()), (n.range(), src(v).into())]);
        }
    }
}

fn late(s: Node<'_>, key: &str, n: Node<'_>, out: &mut Output) {
    let Some((_, yes, Some(no))) = branches(n) else { return };
    let mut parts = Vec::new();
    for block in [yes, no] {
        let Some(st) = one(block) else { return };
        let Some((dest, v)) = one(st).and_then(|x| op(x, "=")) else {
            return;
        };
        if src(dest) != key || !src(st).ends_with(';') {
            return;
        }
        parts.push((dest.range().start..v.range().start, String::new()));
        parts.push((v.range().end..st.range().end, String::new()));
    }
    let r = n.range();
    parts.extend([
        (s.range(), String::new()),
        (r.start..r.start, format!("let {key} = ")),
        (r.end..r.end, ";".into()),
    ]);
    out.add("clippy::needless_late_init", "unneeded late initialization", s.range())
        .parts(MACHINE, parts);
}
