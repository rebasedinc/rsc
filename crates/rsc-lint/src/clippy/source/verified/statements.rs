use std::collections::BTreeMap;

use rsc_analysis::{Locals, Ty, Typed};
use rsc_syntax::{Base, Literal};

use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, exports: Exports<'_>, grouped: bool) {
    let mut types = Inferred::new(exports);
    // These rules read the statements of one body. A function inside another function needs its own visit.
    for item in root.descendants().filter(|n| function(*n)) {
        let Some(block) = child(item, N::Block) else { continue };
        let typed = types.of(item);
        if let Some(typed) = typed {
            super::units::check(item, typed, out);
            lets::check(item, typed, grouped, out);
        }
        returns::function_end(block, typed, out);
        returns::bound_values(item, typed, exports, out);
        // Clippy reports the value of a closure that has a type other than the unit type. A declared result type
        // or the form of the value shows that type. Clippy gives no finding when the body is a macro call or a range.
        for c in block.descendants_pruned(|k| k == N::Item).filter(|c| closure(*c)) {
            let Some(value) = c.child_nodes().last() else { continue };
            let returns =
                child(c, N::Type).map_or_else(|| valued(value) == Some(true), |t| !matches!(src(t), "()" | "!"));
            if returns && value.kind() != N::Range && called(value).is_none() {
                implicit(value, out);
            }
            // The pinned `needless_return` reads the body of a closure as a function body (yasna, corpus run 99). An
            // async block is no closure body here.
            if !word(c, "async") {
                returns::closure_end(value, typed, out);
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
                if returns && !word(head, "return") && !src(s).ends_with(';') {
                    implicit(head, out);
                }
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
                    // No annotation can name the type of a closure, of an `async` block or of an `impl Trait` result.
                    let nameless = closure(value)
                        || word(value, "async")
                        || call(root, value)
                            .and_then(|f| child(f, N::Type))
                            .is_some_and(|t| nodes(t, N::Type).any(|t| word(t, "impl")));
                    if child(s, N::Type).is_none() && !nameless {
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
                if op(value, "==").is_some_and(|(a, _)| typed.is_some_and(|t| unit(t, a))) {
                    out.add(
                        "clippy::unit_cmp",
                        "==-comparison of unit values detected. This will always be true",
                        value.range(),
                    );
                }
            } else if src(s).ends_with(';') {
                discarded(root, s, head, typed, out);
            }
        }
        for v in unused {
            // A binding with a use has an effect.
            let once = |l: &Locals| l.at(v.range().start).is_some_and(|i| l.names(i).count() == 1);
            if !typed.is_some_and(|t| once(t.locals())) {
                continue;
            }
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
fn unit(typed: &Typed<'_>, n: Node<'_>) -> bool {
    typed.ty(n) == Some(Ty::Tuple(Vec::new()))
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

fn discarded(root: Node<'_>, s: Node<'_>, n: Node<'_>, typed: Option<&Typed<'_>>, out: &mut Output) {
    // The compiler rejects a decimal number with an unknown suffix.
    let decimal = matches!(n.single_token(), Some(Kind::Literal(Literal::Integer(Base::Decimal))));
    let invalid = decimal && numbers::unsuffixed(n) && src(n).contains(|c: char| c.is_ascii_alphabetic());
    if n.kind() == N::Literal && !invalid {
        out.add("clippy::no_effect", "statement with no effect", s.range());
    }
    if let Some((a, b)) = op(n, "+")
        && a.kind() == N::Literal
        && call(root, b).is_some()
    {
        out.add("clippy::unnecessary_operation", "unnecessary operation", s.range())
            .replace(MACHINE, format!("{}; {};", src(a), src(b)));
    }
    // A call that takes the value of another call.
    let passed = |v: &Node<'_>| v.kind() == N::Postfix && src(*v).ends_with(')') && typed.is_some_and(|t| unit(t, *v));
    let mut units = n
        .child_nodes()
        .skip(1)
        .filter(|_| n.kind() == N::Postfix && src(n).ends_with(')'))
        .filter(passed);
    if let (Some(v), None) = (units.next(), units.next()) {
        let stated = typed.is_some_and(|t| t.certain(v));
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
