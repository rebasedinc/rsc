use std::collections::BTreeMap;

use rsc_analysis::{Ty, Typed};
use rsc_syntax::{Base, Literal};

use super::*;

pub(super) const ROWS: &[Row] = &[
    Row("items_after_statements", Check::Node(&[Form::Fn], items_after)),
    Row(
        "implicit_return",
        Check::Node(&[Form::Fn, Form::Closure, Form::Async], returned),
    ),
    Row(
        "shadow_reuse shadow_same shadow_unrelated",
        Check::Node(&[Form::Fn], shadows),
    ),
    Row(
        "no_effect_underscore_binding used_underscore_binding",
        Check::Node(&[Form::Fn], underscores),
    ),
    Row(
        "let_underscore_must_use let_underscore_untyped",
        Check::Node(&[Form::Statement], dropped),
    ),
    Row(
        "no_effect short_circuit_statement unit_arg unit_cmp unnecessary_operation",
        Check::Node(&[Form::Statement], discarded),
    ),
];

// The parts of a `let` statement: its pattern and its value.
fn parts(s: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    // An attribute stands before the pattern (sdd: `#[allow(deprecated)] let _result = ..`).
    let mut parts = s.child_nodes().filter(|n| !matches!(n.kind(), N::Attribute | N::Type));
    let pattern = parts.next().filter(|p| p.kind() == N::Pattern)?;
    Some((pattern, parts.next()?))
}

fn items_after<'a>(_: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let body = child(f, N::Block).into_iter().flat_map(|b| b.child_nodes());
    for n in body
        .skip_while(|s| s.kind() != N::Statement)
        .filter(|s| s.kind() == N::Item && form(*s) != Form::MacroRules)
    {
        out.add(
            "clippy::items_after_statements",
            "adding items after statements is confusing, since items exist from the start of the scope",
            declared(n),
        );
    }
}

fn returned<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let typed = |none: bool| child(n, N::Type).map_or(none, |t| !matches!(src(t), "()" | "!"));
    if function(n) {
        // A function without a result type returns no value.
        let last = child(n, N::Block).and_then(|b| b.child_nodes().last());
        if let Some(last) = last.filter(|s| s.kind() == N::Statement && !word(*s, "let") && !word(*s, ";"))
            && let Some(value) = last.child_nodes().find(|n| n.kind() != N::Attribute)
            && typed(false)
            && !word(value, "return")
        {
            implicit(value, out);
        }
        return;
    }
    // Clippy reports the value of a closure that has a type other than the unit type. A declared result type or the form
    // of the value shows that type. Clippy gives no finding when the body is a macro call or a range.
    if let Some(value) = n
        .child_nodes()
        .last()
        .filter(|_| cx.item.is_some_and(function) && closure(n))
        && typed(valued(value) == Some(true))
        && value.kind() != N::Range
        && called(value).is_none()
    {
        implicit(value, out);
    }
}

fn shadows<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let mut scope = Scope {
        cx: *cx,
        function: f,
        names: Vec::new(),
        reads: Vec::new(),
    };
    for p in params(f).filter_map(|p| child(p, N::Pattern)) {
        scope.bind(p, None, 0..0, out);
    }
    let body = child(f, N::Block).into_iter().flat_map(|b| b.child_nodes());
    for s in body.filter(|s| s.kind() == N::Statement) {
        scope.walk(s, out);
    }
}

fn underscores<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let mut names: BTreeMap<_, _> = params(f)
        .filter_map(first)
        .map(|p| (src(p).trim_start_matches("mut "), p))
        .collect();
    let body = child(f, N::Block).into_iter().flat_map(|b| b.child_nodes());
    for (pattern, value) in body.filter(|s| s.kind() == N::Statement).filter_map(parts) {
        let key = src(pattern);
        if key != "_" {
            names.insert(key, pattern);
            // A binding with a use has an effect.
            let once = |t: &Typed<'_>| {
                let index = t.locals().at(pattern.range().start);
                index.is_some_and(|i| t.locals().names(i).count() == 1)
            };
            if key.starts_with('_') && value.kind() == N::Literal && cx.typed(f).is_some_and(once) {
                out.add(
                    "clippy::no_effect_underscore_binding",
                    "binding to `_` prefixed variable with no side-effect",
                    pattern.range(),
                );
            }
        }
        // The pinned rule skips a name with two leading underscores, such as `__all__` (pyo3).
        for v in nodes(value, N::Path).filter(|n| src(*n).strip_prefix('_').is_some_and(|x| !x.starts_with('_'))) {
            if names.contains_key(src(v)) {
                out.add(
                    "clippy::used_underscore_binding",
                    "used underscore-prefixed binding",
                    v.range(),
                );
            }
        }
    }
}

fn dropped<'a>(cx: &Cx<'a>, s: Node<'a>, out: &mut Output) {
    let Some((_, value)) = parts(s).filter(|(p, _)| src(*p) == "_" && cx.owner(s).is_some()) else {
        return;
    };
    let callee = call(cx.root, value);
    if callee.is_some_and(|f| child(f, N::Attribute).is_some_and(|a| src(a).starts_with("#[must_use"))) {
        out.add(
            "clippy::let_underscore_must_use",
            "non-binding `let` on a result of a `#[must_use]` function",
            s.range(),
        );
    }
    // No annotation can name the type of a closure, of an `async` block or of an `impl Trait` result.
    let nameless = closure(value)
        || word(value, "async")
        || callee
            .and_then(|f| child(f, N::Type))
            .is_some_and(|t| nodes(t, N::Type).any(|t| word(t, "impl")));
    if child(s, N::Type).is_none() && !nameless {
        out.add(
            "clippy::let_underscore_untyped",
            "non-binding `let` without a type annotation",
            s.range(),
        );
    }
}

fn call<'a>(root: Node<'a>, n: Node<'_>) -> Option<Node<'a>> {
    if n.kind() != N::Postfix {
        return None;
    }
    let callee = src(first(n)?);
    items(root).find(|i| name(*i) == Some(callee) && word(*i, "fn"))
}
fn unit(typed: &Typed<'_>, n: Node<'_>) -> bool {
    typed.ty(n) == Some(Ty::Tuple(Vec::new()))
}

// The bindings in scope, innermost last: the name, the binding and the offset of its name.
// Each read holds the name, the offset of its binding, or none for an unknown one, and its own offset.
struct Scope<'a> {
    cx: Cx<'a>,
    function: Node<'a>,
    names: Vec<(&'a str, Node<'a>, usize)>,
    reads: Vec<(&'a str, Option<usize>, usize)>,
}

impl<'a> Scope<'a> {
    fn read(&mut self, name: &'a str, at: usize) {
        if let Some(found) = self.names.iter().rev().find(|b| b.0 == symbol(name)) {
            self.reads.push((found.0, Some(found.2), at));
        }
    }

    // Whether the rules of a macro bind the name of a path around the argument that holds it.
    fn rebound(&self, path: Node<'a>) -> bool {
        let Cx { krate, file, .. } = self.cx;
        let named = |group: Node<'_>, c| match c {
            Element::Token(Kind::Ident, r) => slice(group, r.clone()) == src(path) && krate.types.binds(file, r.start),
            _ => false,
        };
        let mut groups = self.cx.parents(path).filter(|g| g.kind() == N::TokenTree);
        groups.any(|g| g.children().any(|c| named(g, c)))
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
            if let Some(&(.., id)) = self.names.iter().take(start).rev().find(|b| b.0 == name) {
                let text = src(binding);
                let read = |v: Node<'_>, id| {
                    self.reads
                        .iter()
                        .any(|&(n, b, at)| n == name && b == id && v.range().contains(&at) && !skip.contains(&at))
                };
                if value.is_some_and(|v| read(v, None)) {
                    self.names.push((name, binding, token.start));
                    continue;
                }
                let (rule, message) = match value {
                    Some(v) if top.range() == binding.range() && itself(v, name) => (
                        "clippy::shadow_same",
                        format!("`{text}` is shadowed by itself in `{}`", src(v)),
                    ),
                    Some(v) if read(v, Some(id)) => ("clippy::shadow_reuse", format!("`{text}` is shadowed")),
                    _ => (
                        "clippy::shadow_unrelated",
                        format!("`{text}` shadows a previous, unrelated binding"),
                    ),
                };
                out.add(rule, message, token.clone());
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
            N::Argument if self.cx.krate.types.moved(self.cx.file, n, Some(self.function)) => {
                let outer = std::mem::take(&mut self.names);
                for c in kids {
                    self.walk(c, out);
                }
                self.names = outer;
            }
            N::Path if identifier(n) && self.rebound(n) => {
                let declared = self.cx.krate.types.declared(self.cx.file, n);
                self.reads.push((symbol(src(n)), declared, n.range().start));
            }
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

fn discarded<'a>(cx: &Cx<'a>, s: Node<'a>, out: &mut Output) {
    let Some(n) = s.child_nodes().find(|n| n.kind() != N::Attribute) else {
        return;
    };
    let typed = || cx.item.and_then(|f| cx.typed(f));
    if n.kind() == N::Pattern {
        if let Some((_, value)) = parts(s)
            && let Some((a, _)) = op(value, "==")
            && cx.owner(s).is_some()
            && typed().is_some_and(|t| unit(t, a))
        {
            out.add(
                "clippy::unit_cmp",
                "==-comparison of unit values detected. This will always be true",
                value.range(),
            );
        }
        return;
    }
    if !src(s).ends_with(';') || cx.owner(s).is_none() {
        return;
    }
    // The compiler rejects a decimal number with an unknown suffix.
    let decimal = matches!(n.single_token(), Some(Kind::Literal(Literal::Integer(Base::Decimal))));
    let invalid = decimal && numbers::unsuffixed(n) && src(n).contains(|c: char| c.is_ascii_alphabetic());
    if n.kind() == N::Literal && !invalid {
        out.add("clippy::no_effect", "statement with no effect", s.range());
    }
    if let Some((a, b)) = op(n, "+")
        && a.kind() == N::Literal
        && call(cx.root, b).is_some()
    {
        out.add("clippy::unnecessary_operation", "unnecessary operation", s.range())
            .replace(MACHINE, format!("{}; {};", src(a), src(b)));
    }
    // A call that takes the value of another call.
    let called = |v: &Node<'_>| matches!(form(*v), Form::Call | Form::Method);
    let passed = |v: &Node<'_>| called(v) && typed().is_some_and(|t| unit(t, *v));
    let mut units = n.child_nodes().skip(1).filter(|_| called(&n)).filter(passed);
    if let (Some(v), None) = (units.next(), units.next()) {
        let stated = typed().is_some_and(|t| t.certain(v));
        let (own, whole) = (v.range(), n.range());
        let edit = format!(
            "{}{};\n{}{}(){}",
            if stated { "" } else { "let _: () = " },
            src(v),
            indent(n),
            slice(n, whole.start..own.start),
            slice(n, own.end..whole.end)
        );
        out.add("clippy::unit_arg", "passing a unit value to a function", whole)
            .replace(MACHINE, edit);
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
