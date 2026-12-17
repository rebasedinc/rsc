use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, enabled: &impl Fn(&'static str) -> bool) {
    // A trait fixes the signature of each method that it declares.
    let fixed: Vec<_> = nodes(root, N::Item)
        .filter(|n| word(*n, "trait") || word(*n, "impl") && word(*n, "for"))
        .map(|n| n.range())
        .collect();
    for f in functions(root) {
        let Some(b) = child(f, N::Block) else { continue };
        // An alias such as `io::Result` names the same type.
        let result = child(f, N::Type).filter(|t| {
            let path = src(*t).split('<').next().unwrap_or_default();
            path == "Result" || path.ends_with("::Result")
        });
        let forbid =
            enabled("clippy::question_mark_used") && !src(f).starts_with("#[allow(clippy::question_mark_used)]");
        if let Some(ret) = result {
            // Clippy keeps the signature of an exported function and of a method that a trait declares.
            if exported(f).is_none()
                && !fixed
                    .iter()
                    .any(|r| r.start < f.range().start && f.range().end <= r.end)
                && b.child_nodes()
                    .last()
                    .and_then(one)
                    .and_then(|n| direct_call(n, "Ok"))
                    .is_some()
                && !src(b).contains("return ")
                && !src(b).contains('?')
            {
                let unit = src(ret)
                    .split_once('<')
                    .is_some_and(|(_, inner)| inner.starts_with("()"));
                out.add(
                    "clippy::unnecessary_wraps",
                    if unit {
                        "this function's return value is unnecessary"
                    } else {
                        "this function's return value is unnecessarily wrapped by `Result`"
                    },
                    signature(f),
                );
            }
            let panics = |x: &Node<'_>| {
                ["panic!", "assert!", "assert_eq!", "assert_ne!"]
                    .iter()
                    .any(|name| src(*x).starts_with(*name))
            };
            if let Some(p) = nodes(b, N::Expression).find(panics) {
                out.add(
                    "clippy::panic_in_result_fn",
                    "used `panic!()` or assertion in a function that returns `Result`",
                    declared(f),
                )
                .also(p.range());
            }
            for v in nodes(b, N::Postfix).filter(|n| method(*n, "unwrap").is_some_and(|v| src(v).contains(".parse"))) {
                out.add(
                    "clippy::unwrap_in_result",
                    "`unwrap` used in a function that returns a `Result`",
                    v.range(),
                )
                .also(ret.range());
            }
        }
        if let Some(v) = tail(f)
            && method(v, "map").is_some_and(|a| ty(f, src(a)).is_some_and(|s| s.starts_with("Option<")))
        {
            out.add(
                "clippy::single_option_map",
                "`fn` that only maps over argument",
                f.range(),
            );
        }
        for n in nodes(b, N::Expression) {
            if let Some((c, body, _)) = branches(n)
                && let Some(a) = method(c, "is_some").or_else(|| method(c, "is_none"))
                && let Some(u) =
                    nodes(body, N::Postfix).find(|x| method(*x, "unwrap").is_some_and(|v| src(v) == src(a)))
            {
                if method(c, "is_some").is_some() {
                    let hit = out.add(
                        "clippy::unnecessary_unwrap",
                        format!(
                            "called `unwrap` on `{}` after checking its variant with `is_some`",
                            src(a)
                        ),
                        u.range(),
                    );
                    if ty(f, src(a))
                        .and_then(|t| t.strip_prefix("Option<")?.strip_suffix('>'))
                        .is_some_and(integer_type)
                        && inner(body).is_some_and(|call| passes(call, u))
                    {
                        let key = src(a);
                        hit.parts(
                            REVIEW,
                            vec![
                                (n.range().start..c.range().end, format!("if let Some({key}) = {key}")),
                                (u.range(), key.into()),
                            ],
                        );
                    }
                } else {
                    out.add(
                        "clippy::panicking_unwrap",
                        "this call to `unwrap()` will always panic",
                        u.range(),
                    )
                    .also(c.range());
                }
            }
        }
        // The `if` after an `else` is a part of the first `if`.
        let chained: Vec<_> = nodes(b, N::Expression)
            .filter(|m| word(*m, "if") && !word(*m, "match"))
            .filter_map(|m| m.child_nodes().nth(2))
            .filter(|e| e.kind() == N::Expression)
            .map(|e| e.range().start)
            .collect();
        for n in b.descendants() {
            let s = src(n);
            if n.kind() == N::Expression {
                if let Some(k) = s.strip_prefix("assert!(").and_then(|v| v.strip_suffix(".is_ok())"))
                    && ty(f, k).is_some_and(|t| t.starts_with("Result<"))
                {
                    out.add(
                        "clippy::assertions_on_result_states",
                        "called `assert!` with `Result::is_ok`",
                        n.range(),
                    )
                    .replace(MACHINE, format!("{k}.unwrap()"));
                }
                if_let_else(f, n, &chained, out);
                if let Some((c, body, _)) = branches(n) {
                    if c.kind() == N::Let
                        && let Some(p) = child(c, N::Pattern)
                        && let Some(pat) = src(p).strip_prefix("Some")
                        && let Some(r) = arg(c).and_then(|v| method(v, "ok"))
                    {
                        out.add(
                            "clippy::match_result_ok",
                            "matching on `Some` with `ok()` is redundant",
                            n.range().start..c.range().end,
                        )
                        .replace(MACHINE, format!("if let Ok{pat} = {}", src(r)));
                    }
                    if !forbid
                        && src(body) == "{return None;}"
                        && let Some(v) = method(c, "is_none")
                    {
                        out.add(
                            "clippy::question_mark",
                            "this block may be rewritten with the `?` operator",
                            n.range(),
                        )
                        .replace(MACHINE, format!("{}?;", src(v)));
                    }
                }
                if s.starts_with("return ") && s.ends_with('?') && n.range().end < b.range().end.saturating_sub(2) {
                    out.add(
                        "clippy::needless_return_with_question_mark",
                        "unneeded `return` statement with `?` operator",
                        n.range().start..n.range().start + 7,
                    )
                    .replace(MACHINE, "");
                }
            }
            if n.kind() == N::Statement
                && let Some(v) = one(n)
                && s.ends_with(';')
            {
                if let Some(r) = method(v, "ok") {
                    out.add(
                        "clippy::unused_result_ok",
                        "ignoring a result with `.ok()` is misleading",
                        v.range(),
                    )
                    .replace(REVIEW, format!("let _ = {}", src(r)));
                }
                if let Some(r) = method(v, "map")
                    && let Some(fun) = arg(v)
                    && let Some((key, call)) = src(fun).strip_prefix('|').and_then(|s| s.split_once('|'))
                    && let Some((func, _)) = call.split_once('(')
                    && items(root).any(|m| name(m) == Some(func) && child(m, N::Type).is_none())
                {
                    let (hit,pat)=match ty(f,src(r)){
      Some(t)if t.starts_with("Option<")=>(out.add("clippy::option_map_unit_fn", "called `map(f)` on an `Option` value where `f` is a closure that returns the unit type `()`",v.range()),"Some"),
      Some(t)if t.starts_with("Result<")=>(out.add("clippy::result_map_unit_fn", "called `map(f)` on a `Result` value where `f` is a closure that returns the unit type `()`",v.range()),"Ok"),
      _=>continue
     };
                    hit.edit(
                        n.range(),
                        MACHINE,
                        format!("if let {pat}({key}) = {} {{ {call} }}", src(r)),
                    );
                }
            }
            if n.kind() != N::Postfix {
                continue;
            }
            if let Some(k) = s.strip_suffix(".as_ref().map_or(&[][..],std::slice::from_ref)") {
                out.add(
                    "clippy::manual_option_as_slice",
                    "manual implementation of `Option::as_slice`",
                    n.range(),
                )
                .replace(MACHINE, format!("{k}.as_slice()"));
            }
            if let Some(v) = direct_call(n, "Some")
                && src(v).ends_with('?')
            {
                out.add(
                    "clippy::needless_question_mark",
                    "enclosing `Some` and `?` operator are unneeded",
                    n.range(),
                )
                .parts(
                    MACHINE,
                    vec![
                        (n.range().start..v.range().start, String::new()),
                        (v.range().end - 1..n.range().end, String::new()),
                    ],
                );
            }
            if s.ends_with('?') {
                out.add("clippy::question_mark_used", "the `?` operator was used", n.range());
            }
            if let Some(x) = method(n, "map").and_then(|v| direct_call(v, "Some"))
                && let Some(func) = arg(n)
                && func.kind() == N::Path
            {
                out.add(
                    "clippy::unnecessary_map_on_constructor",
                    "unnecessary `map` on constructor `Some(_)`",
                    n.range(),
                )
                .replace(MACHINE, format!("Some({}({}))", src(func), src(x)));
            }
        }
    }
}

// The pinned rule reports `if let Some(x) = v { a } else { b }` and the `match` with the same two cases.
// Each value must move into a closure. The check stays silent where the syntax does not show a fact:
// how a branch captures a local, whether a field access moves a part of it, and how Clippy evaluates the default.
fn if_let_else<'a>(f: Node<'a>, n: Node<'a>, chained: &[usize], out: &mut Output) {
    let kids: Vec<_> = n.child_nodes().collect();
    let absent = |p: Node<'_>| p.kind() == N::Pattern && matches!(src(p), "None" | "_" | "Err(_)");
    let (pattern, value, some, none) = if word(n, "match") {
        match *kids.as_slice() {
            [value, p, some, q, none] if absent(q) => (p, value, some, none),
            [value, q, none, p, some] if absent(q) => (p, value, some, none),
            _ => return,
        }
    } else if let Some((c, some, Some(none))) = branches(n).filter(|_| !chained.contains(&n.range().start))
        && c.kind() == N::Let
        && let (Some(p), Some(value)) = (first(c), arg(c))
    {
        (p, value, some, none)
    } else {
        return;
    };
    // The pattern binds the whole value: `Some(x)`, `Some(mut x)` or `Some(ref x)`.
    let (Some(ctor), Some(inner)) = (first(pattern), arg(pattern)) else {
        return;
    };
    let binds = bound(inner);
    let [(token, binding)] = binds.as_slice() else { return };
    if pattern.kind() != N::Pattern
        || !matches!(src(ctor), "Some" | "Ok")
        || pattern.child_nodes().nth(2).is_some()
        || binding.range() != inner.range()
        || word(inner, "@")
    {
        return;
    }
    let name = symbol(slice(inner, token.clone()));
    let chain = ancestors(f, n);
    let owner = chain.iter().rev().copied().find(|a| function(*a)).unwrap_or(f);
    let (Some(yes), Some(no)) = (result(some), result(none)) else {
        return;
    };
    // A literal, a name or a constructor call is a value. A call can give the unit type.
    let plain = |v: Node<'_>| matches!(v.kind(), N::Literal | N::Path | N::Prefix) || built(v);
    if word(owner, "const")
        || !used(&chain, n).unwrap_or_else(|| plain(yes) || plain(no))
        || !stays(some, false)
        || !stays(none, false)
    {
        return;
    }
    let (all, inside) = (names(owner), [names(some), names(none)]);
    // A local with a shared reference type or a primitive type is captured by shared reference.
    let reference = |t: &str| {
        t.strip_prefix('&')
            .is_some_and(|r| !r.split_whitespace().take(2).any(|w| w == "mut"))
    };
    let declared = |key: &str| {
        params(owner)
            .find(|p| first(*p).is_some_and(|v| src(v) == key))
            .and_then(|p| child(p, N::Type))
            .map(src)
            .filter(|_| all.iter().filter(|k| **k == key).count() == 1)
    };
    let shared = |key: &str| {
        if key == "self" {
            return params(owner)
                .next()
                .is_some_and(|p| src(p).starts_with('&') && src(p).ends_with("self") && !src(p).contains("mut"));
        }
        declared(key).is_some_and(|t| reference(t) || integer_type(t) || matches!(t, "bool" | "char" | "f32" | "f64"))
    };
    // Clippy compares the locals of the tested place with each branch. A call result is no place.
    let place = match value.kind() {
        N::Prefix => value.child_nodes().last().unwrap_or(value),
        _ => value,
    };
    let placed = place.kind() == N::Path || place.kind() == N::Postfix && !src(place).ends_with([')', '?']);
    for key in all.iter().copied().chain(["self"]) {
        let tested = placed && mentions(place, key);
        // A name that a branch binds is no capture of that branch.
        let [left, right] =
            [(some, &inside[0]), (none, &inside[1])].map(|(body, own)| !own.contains(&key) && mentions(body, key));
        let left = left && key != name;
        if (left && right || tested && (left || right)) && !shared(key) {
            return;
        }
    }
    // `x.f` moves a part of `x` into the closure unless `x` is a shared reference.
    let borrowed = word(inner, "ref") && !word(inner, "mut")
        || src(value).starts_with('&') && !src(value).starts_with("&mut")
        || declared(src(value)).is_some_and(|t| reference(t) || t.strip_prefix("Option<").is_some_and(reference));
    for (body, own) in [some, none].into_iter().zip(&inside) {
        let callees: Vec<_> = nodes(body, N::Postfix)
            .filter(|q| method_name(*q).is_some())
            .filter_map(first)
            .map(|c| c.range())
            .collect();
        for field in nodes(body, N::Postfix).filter(|p| {
            arg(*p).is_some_and(|o| o.kind() == N::Operator)
                && p.child_nodes().nth(2).is_none()
                && !src(*p).ends_with(".await")
                && !callees.contains(&p.range())
        }) {
            let Some(key) = first(field).filter(|r| r.kind() == N::Path).map(src) else {
                continue;
            };
            let moves = if key == name && body.range() == some.range() {
                !borrowed
            } else {
                (key == "self" || all.contains(&key)) && !own.contains(&key) && !shared(key)
            };
            if moves {
                return;
            }
        }
    }
    let Some(now) = eager(none) else { return };
    // The range of the driver holds the parentheses around the expression.
    let range = chain
        .last()
        .filter(|p| p.kind() == N::Aggregate && src(**p).starts_with('(') && !src(**p).ends_with(",)"))
        .filter(|p| one(**p).is_some())
        .map_or_else(|| n.range(), |p| p.range());
    let hit = out.add(
        "clippy::option_if_let_else",
        if now {
            "use Option::map_or instead of an if let/else"
        } else {
            "use Option::map_or_else instead of an if let/else"
        },
        range,
    );
    // A literal default has no effects. The closure must capture nothing.
    if now
        && src(ctor) == "Some"
        && src(inner) == name
        && ty(owner, src(value))
            .and_then(|s| s.strip_prefix("Option<"))
            .and_then(|s| s.strip_suffix('>'))
            .is_some_and(|t| super::super::casts::integer(t).is_some())
        && integer(no).is_some()
        && let Some([a, op, b]) = binary(yes)
        && matches!(src(op), "+" | "-" | "*")
        && src(a) == name
        && integer(b).is_some()
        && [(some, yes), (none, no)]
            .iter()
            .all(|(body, v)| body.range() == v.range() || one(*body).is_some())
    {
        hit.replace(
            REVIEW,
            format!(
                "{}.map_or({}, |{name}| {name} {} {})",
                src(value),
                src(no),
                src(op),
                src(b)
            ),
        );
    }
}

// Each name that the patterns in `root` bind.
fn names(root: Node<'_>) -> Vec<&str> {
    bound(root).into_iter().map(|(t, p)| symbol(slice(p, t))).collect()
}

// The value of a branch: the last expression of its block.
fn result(body: Node<'_>) -> Option<Node<'_>> {
    if body.kind() != N::Block {
        return Some(body);
    }
    body.child_nodes()
        .last()
        .filter(|s| s.kind() == N::Statement && !src(*s).ends_with(';') && !word(*s, "let"))
        .and_then(|s| s.child_nodes().find(|v| v.kind() != N::Attribute))
}

// Whether `n` names the local `key`: a name that follows no dot, or an inline format argument.
fn mentions(n: Node<'_>, key: &str) -> bool {
    n.tokens().any(|(kind, r)| {
        let text = slice(n, r.clone());
        match kind {
            Kind::Ident | Kind::RawIdent | Kind::Keyword => {
                let before = slice(n, n.range().start..r.start).trim_end();
                symbol(text) == key && (!before.ends_with('.') || before.ends_with(".."))
            }
            Kind::Literal(_) => {
                text.contains('{') && (text.contains(&format!("{{{key}}}")) || text.contains(&format!("{{{key}:")))
            }
            _ => false,
        }
    })
}

// A closure or an async block. Its exits stay inside it.
fn closure(n: Node<'_>) -> bool {
    n.kind() == N::Expression
        && n.tokens()
            .next()
            .is_some_and(|(_, r)| matches!(slice(n, r), "|" | "move" | "async"))
}

// A path whose last name has the form of a type or a constructor, such as `None` or `Kind::Empty`.
fn camel(path: Node<'_>) -> bool {
    path.children()
        .filter_map(|c| match c {
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, r) => Some(slice(path, r)),
            _ => None,
        })
        .last()
        .is_some_and(|t| t.starts_with(char::is_uppercase) && t.contains(char::is_lowercase))
}

// A call of a constructor, such as `Some(x)`.
fn built(v: Node<'_>) -> bool {
    v.kind() == N::Postfix && src(v).ends_with(')') && first(v).is_some_and(|c| c.kind() == N::Path && camel(c))
}

// Whether control stays in `n`: no `return`, `?`, `.await` or `yield`, and no `break` or `continue` of an outer loop.
// A closure and an item keep their own exits. A macro argument is read as tokens.
fn stays(n: Node<'_>, looped: bool) -> bool {
    let text = src(n);
    let leaves = (word(n, "break") || word(n, "continue")) && (!looped || text.contains('\''));
    match n.kind() {
        N::Item => return true,
        N::Expression if closure(n) => return true,
        N::Expression if word(n, "return") || word(n, "yield") || leaves => return false,
        N::Postfix if text.ends_with('?') || text.ends_with(".await") => return false,
        N::TokenTree => {
            return !n
                .tokens()
                .any(|(_, r)| matches!(slice(n, r), "?" | "return" | "break" | "continue" | "await" | "yield"));
        }
        _ => {}
    }
    let looped = looped || n.kind() == N::Expression && ["loop", "while", "for"].iter().any(|w| word(n, w));
    n.child_nodes().all(|c| stays(c, looped))
}

// Whether the code uses the value of `n`, from its ancestors. `None` when the syntax does not show it:
// in a statement that discards the value, and in a closure without a result type.
fn used<'a>(chain: &[Node<'a>], n: Node<'a>) -> Option<bool> {
    let mut inner = n;
    for outer in chain.iter().rev().copied() {
        let last = outer.child_nodes().last().is_some_and(|c| c.range() == inner.range());
        match outer.kind() {
            N::Statement if word(outer, "let") => return Some(true),
            N::Statement if src(outer).ends_with(';') => return None,
            N::Statement => {}
            N::Block if !last => return Some(false),
            N::Block => {}
            // A function without a result type returns no value.
            N::Item => {
                return Some(function(outer) && child(outer, N::Type).is_some_and(|t| !matches!(src(t), "()" | "!")));
            }
            N::Expression if closure(outer) => return child(outer, N::Type).map(|t| src(t) != "()"),
            N::Expression if ["loop", "while", "for"].iter().any(|w| word(outer, w)) => return Some(!last),
            N::Expression if word(outer, "match") || word(outer, "if") => {
                if inner.kind() == N::Condition || first(outer).is_some_and(|c| c.range() == inner.range()) {
                    return Some(true);
                }
                // An `if` without `else` has the unit type.
                if !word(outer, "match") && outer.child_nodes().nth(2).is_none() {
                    return Some(false);
                }
            }
            N::Expression if word(outer, "unsafe") => {}
            _ => return Some(true),
        }
        inner = outer;
    }
    Some(true)
}

// Whether Clippy evaluates the default value before the test, as `map_or` does. `None` when that needs a type:
// the destructor of a constructed value, the receiver of `len` or `as_ref`, and the operands of an operator.
fn eager(n: Node<'_>) -> Option<bool> {
    let each = |n: Node<'_>| {
        let parts: Vec<_> = n.child_nodes().map(eager).collect();
        if parts.contains(&Some(false)) {
            Some(false)
        } else if parts.contains(&None) {
            None
        } else {
            Some(true)
        }
    };
    let text = src(n);
    match n.kind() {
        N::Literal | N::Pattern | N::Type | N::Operator | N::Generics => Some(true),
        N::Path => (!camel(n)).then_some(true),
        // Clippy keeps a block with statements in a closure.
        N::Block => match one(n).filter(|s| !src(*s).ends_with(';') && !word(*s, "let")) {
            Some(s) => one(s).and_then(eager),
            None => Some(false),
        },
        N::Postfix if text.ends_with(')') => {
            if method_name(n).is_some_and(|m| matches!(m, "len" | "is_empty") || m.starts_with("as_")) {
                None
            } else if built(n) {
                each(n)
            } else {
                Some(false)
            }
        }
        N::Postfix if text.ends_with([']', '?']) || text.ends_with(".await") => Some(false),
        N::Postfix => first(n).and_then(eager),
        N::Prefix if text.starts_with('&') => n.child_nodes().last().and_then(eager),
        N::Binary => match binary(n) {
            Some([a, op, _]) if src(op) == "as" => eager(a),
            Some([a, op, b]) if a.kind() == N::Literal && b.kind() == N::Literal && !src(op).ends_with('=') => {
                Some(true)
            }
            Some([_, op, _]) if src(op).ends_with('=') && !matches!(src(op), "==" | "!=" | "<=" | ">=") => Some(false),
            _ => each(n).filter(|now| !now),
        },
        N::Prefix if n.child_nodes().last().is_some_and(|v| v.kind() == N::Literal) => Some(true),
        N::Prefix | N::Range => each(n).filter(|now| !now),
        N::Expression if closure(n) => Some(true),
        // A macro expands to calls. A loop stays in a closure.
        N::Expression if child(n, N::TokenTree).is_some() => Some(false),
        N::Expression if ["loop", "while", "for"].iter().any(|w| word(n, w)) => Some(false),
        N::Expression | N::Condition | N::Let | N::LetChain | N::Aggregate => each(n),
        _ => None,
    }
}
