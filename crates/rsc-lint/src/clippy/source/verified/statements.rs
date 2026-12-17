use super::*;
use std::collections::BTreeMap;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    // These rules read the statements of one body. A function inside another function needs its own visit.
    for item in root.descendants().filter(|n| function(*n)) {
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
            .filter(|s| s.kind() == N::Item && !slice(**s, declared(**s)).starts_with("macro_rules!"))
        {
            out.add(
                "clippy::items_after_statements",
                "adding items after statements is confusing, since items exist from the start of the scope",
                declared(*n),
            );
        }
        for (i, &s) in body.iter().enumerate().filter(|(_, s)| s.kind() == N::Statement) {
            let Some(head) = s.child_nodes().find(|n| n.kind() != N::Attribute) else {
                continue;
            };
            if i + 1 == body.len() && !word(s, "let") {
                // A function without a result type returns no value.
                let returns = child(item, N::Type).is_some_and(|t| !matches!(src(t), "()" | "!"));
                tail(block, s, head, body.iter().rev().nth(1).copied(), returns, out);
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
    } else if value.tokens().any(|(kind, r)| {
        // A macro argument and an inline format argument also read the earlier binding.
        let text = slice(value, r.clone());
        match kind {
            // A name after a dot is a field or a method.
            Kind::Ident | Kind::RawIdent => symbol(text) == key && !slice(value, 0..r.start).trim_end().ends_with('.'),
            Kind::Literal(_) => text.contains(&format!("{{{key}}}")) || text.contains(&format!("{{{key}:")),
            _ => false,
        }
    }) {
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

// Clippy follows a block, each branch of `if` and each arm of `match` to the values that a function returns.
// The result type of a closure is not in the syntax, so a closure gets no finding.
fn implicit(n: Node<'_>, out: &mut Output) {
    const RULE: &str = "clippy::implicit_return";
    let block = match n.kind() {
        N::Block => Some(n),
        N::Expression if word(n, "unsafe") => child(n, N::Block),
        _ => None,
    };
    if let Some(block) = block {
        let last = block.child_nodes().last();
        if let Some(value) = last
            .filter(|s| s.kind() == N::Statement && !src(*s).ends_with(';') && !word(*s, "let"))
            .and_then(|s| s.child_nodes().find(|n| n.kind() != N::Attribute))
        {
            implicit(value, out);
        }
        return;
    }
    if let Some((_, yes, no)) = branches(n) {
        if let Some(no) = no {
            implicit(yes, out);
            implicit(no, out);
        }
        return;
    }
    if n.kind() == N::Expression {
        if word(n, "match") {
            // The value of an arm follows its arrow. A pattern can have several alternatives.
            let (mut equals, mut arrow) = (None, false);
            for part in n.children() {
                match part {
                    Element::Token(_, r) if slice(n, r.clone()) == "=>" => arrow = true,
                    Element::Token(_, r) if slice(n, r.clone()) == ">" && equals == Some(r.start) => arrow = true,
                    Element::Token(_, r) => equals = (slice(n, r.clone()) == "=").then_some(r.end),
                    Element::Node(value) if arrow => {
                        arrow = false;
                        implicit(value, out);
                    }
                    Element::Node(_) => {}
                }
            }
            return;
        }
        if word(n, "loop") {
            // A `break` with a value leaves the nearest loop.
            let inner: Vec<_> = n
                .descendants()
                .skip(1)
                .filter(|l| l.kind() == N::Expression && (word(*l, "loop") || word(*l, "|")))
                .map(|l| l.range())
                .collect();
            // A `break` with a label leaves the loop of that label. The label stands before the loop.
            let label = slice(n, 0..n.range().start)
                .trim_end()
                .strip_suffix(':')
                .and_then(|before| {
                    before
                        .trim_end()
                        .rsplit(|c: char| !(c.is_alphanumeric() || "_'".contains(c)))
                        .next()
                })
                .filter(|l| l.starts_with('\''));
            for exit in n
                .descendants()
                .filter(|b| b.kind() == N::Expression && word(*b, "break"))
            {
                let at = exit.range();
                let target = src(exit)
                    .strip_prefix("break")
                    .map(str::trim_start)
                    .filter(|l| l.starts_with('\''))
                    .and_then(|l| l.split_whitespace().next());
                let leaves = match target {
                    Some(target) => label == Some(target),
                    None => !inner.iter().any(|r| r.start <= at.start && at.end <= r.end),
                };
                if let Some(value) = one(exit).filter(|_| leaves) {
                    out.add(RULE, "missing `return` statement", at)
                        .replace(MACHINE, format!("return {}", src(value)));
                }
            }
            return;
        }
        // These macros never give a value.
        let never = src(n).split_once('!').is_some_and(|(path, _)| {
            matches!(
                path.rsplit("::").next().map(str::trim),
                Some("panic" | "todo" | "unreachable" | "unimplemented")
            )
        });
        if never || ["return", "while", "for"].iter().any(|k| word(n, k)) {
            return;
        }
    }
    out.add(RULE, "missing `return` statement", n.range())
        .replace(MACHINE, format!("return {}", src(n)));
}

fn tail(block: Node<'_>, s: Node<'_>, n: Node<'_>, prev: Option<Node<'_>>, returns: bool, out: &mut Output) {
    if word(n, "return")
        && let Some(v) = one(n)
    {
        let end = block.range().end - 1;
        out.add("clippy::needless_return", "unneeded `return` statement", n.range())
            .parts(
                MACHINE,
                vec![(n.range(), src(v).into()), (n.range().end..end, String::new())],
            );
    } else if !src(s).ends_with(';') {
        if returns {
            implicit(n, out);
        }
        if let Some(p) = prev.filter(|_| !word(n, "if"))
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
