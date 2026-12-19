use super::*;
use std::collections::BTreeMap;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    // These rules read the statements of one body. A function inside another function needs its own visit.
    for item in root.descendants().filter(|n| function(*n)) {
        let Some(block) = child(item, N::Block) else { continue };
        // Clippy reports the value of a closure that has a type other than the unit type. A declared result type
        // or the form of the value shows that type. Clippy gives no finding when the body is a macro call or a range.
        for c in block.descendants_pruned(|k| k == N::Item).filter(|c| closure(*c)) {
            let Some(value) = c.child_nodes().last() else { continue };
            let returns =
                child(c, N::Type).map_or_else(|| valued(value) == Some(true), |t| !matches!(src(t), "()" | "!"));
            if returns && value.kind() != N::Range && called(value).is_none() {
                implicit(value, out);
            }
            // The pinned `needless_return` reads the body of a closure as a function body (yasna, corpus run 99). It
            // replaces a bare `return` that is the whole body with `{}` (probe returns100). An async block is no
            // closure body here.
            if !word(c, "async") {
                if word(value, "return") && one(value).is_none() {
                    out.add("clippy::needless_return", "unneeded `return` statement", value.range())
                        .replace(MACHINE, "{}");
                } else {
                    tail_value(value, Vec::new(), false, out);
                }
            }
        }
        let body: Vec<_> = block.child_nodes().collect();
        let mut locals: BTreeMap<_, _> = params(item)
            .filter_map(first)
            .map(|p| (src(p).trim_start_matches("mut "), p))
            .collect();
        let mut unused = Vec::new();
        let mut scope = Scope::default();
        for p in params(item).filter_map(|p| child(p, N::Pattern)) {
            scope.bind(p, None, 0..0, out);
        }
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
            // `let x = x;` repeats a binding of the same form.
            if head.kind() == N::Pattern
                && child(s, N::Type).is_none()
                && let Some(prior) = locals.get(src(head)).filter(|prior| src(**prior) == src(head))
                && s.child_nodes()
                    .last()
                    .is_some_and(|v| v.kind() == N::Path && src(v) == src(head))
            {
                out.add(
                    "clippy::redundant_locals",
                    format!("redundant redefinition of a binding `{}`", src(head)),
                    s.range(),
                )
                .also(prior.range());
            }
            scope.walk(s, out);
            if head.kind() == N::Pattern {
                let key = src(head);
                // An attribute stands before the pattern (sdd: `#[allow(deprecated)] let _result = ..`).
                let Some(value) = s
                    .child_nodes()
                    .filter(|n| n.kind() != N::Attribute)
                    .skip(1)
                    .find(|n| n.kind() != N::Type)
                else {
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
                    locals.insert(key, head);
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
                    // The pinned rule skips a name with two leading underscores, such as `__all__` (pyo3).
                    .filter(|n| n.kind() == N::Path && src(*n).strip_prefix('_').is_some_and(|x| !x.starts_with('_')))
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

// The bindings in scope, innermost last: the name, the binding and the offset of its name.
// Each read holds the offset of the binding that it names and its own offset.
#[derive(Default)]
struct Scope<'a> {
    names: Vec<(&'a str, Node<'a>, usize)>,
    reads: Vec<(usize, usize)>,
}

impl<'a> Scope<'a> {
    fn read(&mut self, name: &str, at: usize) {
        if let Some(found) = self.names.iter().rev().find(|b| b.0 == symbol(name)) {
            self.reads.push((found.2, at));
        }
    }

    // Clippy compares a binding with the nearest earlier binding of its name that is in scope.
    // `value` is the initializer, the `match` value, the call that takes the closure or the `for` loop.
    // `skip` is that closure or the body of that loop.
    fn bind(&mut self, pattern: Node<'a>, value: Option<Node<'a>>, skip: Span, out: &mut Output) {
        let start = self.names.len();
        let mut top = pattern;
        while src(top).starts_with('&')
            && let Some(inner) = one(top)
        {
            top = inner;
        }
        for (token, binding) in bound(pattern) {
            let name = symbol(slice(pattern, token.clone()));
            // Each alternative of an or-pattern binds the same name.
            if self.names.iter().skip(start).any(|b| b.0 == name) {
                continue;
            }
            if let Some(&(_, prior, id)) = self.names.iter().take(start).rev().find(|b| b.0 == name) {
                let text = src(binding);
                let read = |v: Node<'_>| {
                    self.reads
                        .iter()
                        .any(|&(b, at)| b == id && v.range().contains(&at) && !skip.contains(&at))
                };
                let (rule, message) = match value {
                    Some(v) if top.range() == binding.range() && itself(v, name) => (
                        "clippy::shadow_same",
                        format!("`{text}` is shadowed by itself in `{}`", src(v)),
                    ),
                    Some(v) if read(v) => ("clippy::shadow_reuse", format!("`{text}` is shadowed")),
                    _ => (
                        "clippy::shadow_unrelated",
                        format!("`{text}` shadows a previous, unrelated binding"),
                    ),
                };
                out.add(rule, message, token.clone()).also(prior.range());
            }
            self.names.push((name, binding, token.start));
        }
    }

    // A closure parameter lives in the closure. Clippy reads the call that takes the closure for the earlier binding.
    fn closure(&mut self, n: Node<'a>, call: Option<Node<'a>>, out: &mut Output) {
        let base = self.names.len();
        for c in n.child_nodes() {
            match child(c, N::Pattern).filter(|_| c.kind() == N::Parameter) {
                Some(p) => self.bind(p, call, n.range(), out),
                None => self.walk(c, out),
            }
        }
        self.names.truncate(base);
    }

    // Visit each binding of one body in scope order. A `let` statement keeps its bindings for the rest of its block.
    fn walk(&mut self, n: Node<'a>, out: &mut Output) {
        let base = self.names.len();
        let kids: Vec<_> = n.child_nodes().filter(|c| c.kind() != N::Attribute).collect();
        let takes = |c: &Node<'_>| c.kind() == N::Expression && child(*c, N::Parameter).is_some();
        match n.kind() {
            // An item has its own bodies. A pattern and a type read no binding.
            N::Item | N::Pattern | N::Type | N::Attribute => {}
            N::Statement if word(n, "let") => {
                // The initializer and the `else` block do not see the new bindings.
                let rest: Vec<_> = kids.iter().skip(1).filter(|c| c.kind() != N::Type).collect();
                for c in &rest {
                    self.walk(**c, out);
                }
                if let Some(p) = kids.first() {
                    self.bind(*p, rest.first().map(|c| **c), 0..0, out);
                }
                return;
            }
            N::Let => {
                if let Some(v) = kids.get(1) {
                    self.walk(*v, out);
                }
                if let Some(p) = kids.first() {
                    self.bind(*p, kids.get(1).copied(), 0..0, out);
                }
                return;
            }
            N::Condition | N::LetChain => {
                for c in kids {
                    self.walk(c, out);
                }
                return;
            }
            // A guard puts `if` in a `match`. Read the `match` first.
            N::Expression if word(n, "match") => {
                let value = kids.first().copied();
                for (i, c) in kids.into_iter().enumerate() {
                    if i > 0 && c.kind() == N::Pattern {
                        self.names.truncate(base);
                        self.bind(c, value, 0..0, out);
                    } else {
                        self.walk(c, out);
                    }
                }
            }
            N::Expression if word(n, "if") || word(n, "while") => {
                // A binding of the condition lives in the first block only.
                let mut parts = kids.into_iter();
                for c in parts.by_ref().take(2) {
                    self.walk(c, out);
                }
                self.names.truncate(base);
                for c in parts {
                    self.walk(c, out);
                }
            }
            N::Expression if word(n, "for") => {
                // The loop reads its iterator before it binds the pattern. An item of the earlier value reuses it.
                // Clippy reads the hidden `next` call instead and reports an unrelated binding.
                if let Some(v) = kids.get(1) {
                    self.walk(*v, out);
                }
                if let Some(p) = kids.first() {
                    let body = kids.get(2).map_or(0..0, |b| b.range());
                    self.bind(*p, Some(n), body, out);
                }
                for c in kids.into_iter().skip(2) {
                    self.walk(c, out);
                }
            }
            N::Expression if takes(&n) => self.closure(n, None, out),
            N::Postfix => {
                for c in kids.iter().filter(|c| !takes(c)) {
                    self.walk(*c, out);
                }
                for c in kids.iter().filter(|c| takes(c)) {
                    self.closure(*c, Some(n), out);
                }
            }
            _ => {
                for c in n.children() {
                    match c {
                        Element::Node(c) => self.walk(c, out),
                        Element::Token(Kind::Ident | Kind::RawIdent, r) => {
                            // A path of one name, a field shorthand and a macro argument can read a binding.
                            let reads = match n.kind() {
                                N::Path => identifier(n),
                                N::Aggregate => !slice(n, r.end..n.range().end).trim_start().starts_with(':'),
                                N::TokenTree => !slice(n, n.range().start..r.start).trim_end().ends_with('.'),
                                _ => false,
                            };
                            if reads {
                                self.read(slice(n, r.clone()), r.start);
                            }
                        }
                        Element::Token(Kind::Literal(_), r) if n.kind() == N::TokenTree => {
                            // An inline format argument reads a binding.
                            let text = slice(n, r.clone());
                            if !text.contains('{') {
                                continue;
                            }
                            let inline: Vec<_> = self
                                .names
                                .iter()
                                .map(|b| b.0)
                                .filter(|k| text.contains(&format!("{{{k}}}")) || text.contains(&format!("{{{k}:")))
                                .collect();
                            for name in inline {
                                self.read(name, r.start);
                            }
                        }
                        Element::Token(..) => {}
                    }
                }
            }
        }
        self.names.truncate(base);
    }
}

// `&x`, `*x`, `(x)` and `{ x }` still name the binding `x`.
fn itself(mut v: Node<'_>, name: &str) -> bool {
    loop {
        let inner = match v.kind() {
            N::Prefix if src(v).starts_with(['&', '*']) => v.child_nodes().last(),
            N::Aggregate if src(v).starts_with('(') && !src(v).contains(',') => one(v),
            N::Block => one(v).filter(|s| !src(*s).ends_with(';')).and_then(one),
            _ => return identifier(v) && symbol(src(v)) == name,
        };
        match inner {
            Some(inner) => v = inner,
            None => return false,
        }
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

// Whether the value of `n` certainly has a type other than the unit type: `Some(true)`.
// `Some(false)` when `n` gives the unit type or no value. `None` when only a type shows it:
// a name, a field, a call, or an operator that a type can define.
fn valued(n: Node<'_>) -> Option<bool> {
    let n = bare(n);
    // The branches of one value have one type. A branch that leaves gives no type.
    let each = |parts: Vec<Option<bool>>| {
        if parts.contains(&Some(true)) {
            Some(true)
        } else if parts.iter().all(|p| *p == Some(false)) {
            Some(false)
        } else {
            None
        }
    };
    match n.kind() {
        N::Literal => Some(true),
        N::Aggregate => Some(src(n) != "()"),
        N::Prefix if src(n).starts_with('&') => Some(true),
        N::Prefix => n.child_nodes().last().filter(|v| v.kind() == N::Literal).map(|_| true),
        N::Binary => match binary(n) {
            Some([_, op, _]) if matches!(src(op), "==" | "!=" | "<" | "<=" | ">" | ">=" | "&&" | "||") => Some(true),
            Some([_, op, t]) if src(op) == "as" => Some(src(t) != "()"),
            Some([_, op, _]) if src(op).ends_with('=') => Some(false),
            _ => None,
        },
        N::Path => (src(n) == "None" || src(n).starts_with("None::")).then_some(true),
        N::Postfix => ["Some", "Ok", "Err"]
            .iter()
            .find_map(|c| direct_call(n, c))
            .map(|_| true),
        N::Block => {
            let last = n.child_nodes().last();
            match last.filter(|s| s.kind() == N::Statement && !src(*s).ends_with(';') && !word(*s, "let")) {
                Some(s) => s.child_nodes().find(|v| v.kind() != N::Attribute).and_then(valued),
                None => Some(false),
            }
        }
        N::Expression if closure(n) => Some(true),
        N::Expression if word(n, "match") => {
            let arms = n
                .child_nodes()
                .skip(1)
                .filter(|c| !matches!(c.kind(), N::Pattern | N::Condition));
            each(arms.map(valued).collect())
        }
        N::Expression if word(n, "if") => match branches(n) {
            Some((_, yes, Some(no))) => each(vec![valued(yes), valued(no)]),
            _ => Some(false),
        },
        N::Expression if word(n, "unsafe") => first(n).and_then(valued),
        N::Expression if word(n, "while") || word(n, "for") => Some(false),
        N::Expression => match called(n) {
            Some("format" | "matches" | "vec") => Some(true),
            Some("eprint" | "eprintln" | "print" | "println") => Some(false),
            _ => None,
        },
        _ => None,
    }
}

// Clippy follows a block, each branch of `if` and each arm of `match` to the values that a function returns.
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
    tail_block(block, &[], out);
    if !word(n, "return") && !src(s).ends_with(';') {
        if returns {
            implicit(n, out);
        }
        if let Some(p) = prev.filter(|_| !word(n, "if"))
            && word(p, "let")
            // The pinned rule needs one binding and only whitespace between, not a comment (hashbrown, servo_arc).
            && first(p).is_some_and(|k| identifier(k) && k.text() == n.text())
            && slice(n, p.range().end..n.range().start).trim().is_empty()
            && let Some(v) = arg(p)
            && v.kind() != N::Type
            // Before Rust 2024 Clippy omits a value with a call whose result holds a borrow.
            // The signature of the call shows that. The syntax does not, so each call counts.
            && (n.edition() >= rsc_syntax::Edition::E2024
                || !v
                    .descendants()
                    .any(|c| c.kind() == N::Postfix && src(c).ends_with(')') || called(c).is_some()))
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

// The pinned `needless_return` checks the tail of the function body: the last statement of a block, both branches
// of an `if` and each arm of a `match`. Its edit removes `return` and each semicolon on the way with the spaces
// around it on its line. A statement with an attribute keeps its `return`, such as one under `#[cfg(..)]`.
fn tail_block(b: Node<'_>, semis: &[Span], out: &mut Output) {
    let Some(s) = b.child_nodes().filter(|c| c.kind() != N::Attribute).last() else {
        return;
    };
    if s.kind() != N::Statement || word(s, "let") || child(s, N::Attribute).is_some() {
        return;
    }
    let Some(e) = s.child_nodes().next() else { return };
    let mut semis = semis.to_vec();
    if src(s).ends_with(';') {
        let rest = slice(s, e.range().end..b.range().end);
        semis.push(e.range().end..e.range().end + rest.len() - rest.trim_start_matches([' ', ';']).len());
    }
    tail_value(e, semis, false, out);
}

fn tail_value(e: Node<'_>, semis: Vec<Span>, arm: bool, out: &mut Output) {
    if let Some((_, then, other)) = branches(e) {
        tail_block(then, &semis, out);
        if let Some(other) = other {
            tail_value(other, semis, false, out);
        }
    } else if word(e, "match") {
        for body in e
            .child_nodes()
            .skip(1)
            .filter(|c| !matches!(c.kind(), N::Pattern | N::Condition | N::Attribute))
        {
            tail_value(body, semis.clone(), true, out);
        }
    } else if e.kind() == N::Block {
        tail_block(e, &semis, out);
    } else if word(e, "unsafe")
        && let Some(b) = child(e, N::Block)
    {
        tail_block(b, &semis, out);
    } else if word(e, "return") {
        // A bare `return` removes the spaces before it. In a `match` arm it needs the type of the `match`.
        let (span, value) = match one(e) {
            // A block-like left operand needs parentheses without `return`.
            Some(v) if block_like_left(v) => (e.range(), format!("({})", src(v))),
            Some(v) => (e.range(), src(v).to_owned()),
            None if arm => return,
            None => {
                let before = slice(e, 0..e.range().start);
                (
                    before.trim_end_matches([' ', '\t', '\n']).len()..e.range().end,
                    String::new(),
                )
            }
        };
        let parts = std::iter::once((span, value))
            .chain(semis.into_iter().map(|s| (s, String::new())))
            .collect();
        out.add("clippy::needless_return", "unneeded `return` statement", e.range())
            .parts(MACHINE, parts);
    }
}

fn block_like_left(v: Node<'_>) -> bool {
    let mut left = v;
    while left.kind() == N::Binary
        && let Some(a) = left.child_nodes().next()
    {
        left = a;
    }
    left.range() != v.range()
        && (left.kind() == N::Block
            || ["if", "match", "unsafe", "loop", "while", "for"]
                .iter()
                .any(|k| word(left, k)))
}
