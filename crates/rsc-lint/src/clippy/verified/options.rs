use super::*;
use eager::eager;
use rsc_analysis::Ty;

pub(super) const ROWS: &[Row] = &[
    Row(
        "panicking_unwrap unnecessary_unwrap",
        Check::Body(&[Form::Method], unwraps::run),
    ),
    Row("unnecessary_wraps", Check::Node(&[Form::Fn], wraps)),
    Row(
        "panic_in_result_fn single_option_map unwrap_in_result",
        Check::Node(&[Form::Fn], fallible),
    ),
    Row("question_mark", Check::Node(&[Form::Match], try_match)),
    Row("question_mark", Check::Node(&[Form::If], early_return)),
    Row("match_result_ok", Check::Node(&[Form::If], matched)),
    Row("option_if_let_else", Check::Body(&[Form::If, Form::Match], if_let_else)),
    Row("assertions_on_result_states", Check::Node(&[Form::Macro], asserted)),
    Row(
        "needless_return_with_question_mark option_map_unit_fn result_map_unit_fn unused_result_ok",
        Check::Node(&[Form::Statement], statement),
    ),
    Row("needless_question_mark", Check::Body(&[Form::Call], rewrapped)),
    Row(
        "manual_option_as_slice unnecessary_map_on_constructor",
        Check::Node(&[Form::Method], mapped),
    ),
    Row(
        "option_env_unwrap",
        Check::Node(&[Form::Method], |_, n, out| {
            let compiled = n.method_receiver().and_then(called) == Some("option_env");
            if compiled && matches!(method_name(n), Some("expect" | "unwrap")) {
                let message = "this will panic at run-time if the environment variable doesn't exist at compile-time";
                out.add("clippy::option_env_unwrap", message, n.range());
            }
        }),
    ),
    Row(
        "question_mark_used",
        Check::Node(&[Form::Try], |cx, n, out| {
            // The rule does not read constants yet.
            if cx.outer.is_some() {
                out.add("clippy::question_mark_used", "the `?` operator was used", n.range());
            }
        }),
    ),
];

fn fallible<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    // The rules do not read a function in a function yet.
    if cx.outer.is_some() {
        return;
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
    // An alias such as `io::Result` names the same type.
    let result = |t: Node<'_>| {
        let path = src(t).split('<').next().unwrap_or_default();
        path == "Result" || path.ends_with("::Result")
    };
    let Some(body) = child(f, N::Block).filter(|_| child(f, N::Type).is_some_and(result)) else {
        return;
    };
    let panics = |x| matches!(called(x), Some("panic" | "assert" | "assert_eq" | "assert_ne"));
    if body.descendants().any(panics) {
        out.add(
            "clippy::panic_in_result_fn",
            "used `panic!()` or assertion in a function that returns `Result`",
            declared(f),
        );
    }
    for v in nodes(body, N::Postfix).filter(|n| method(*n, "unwrap").is_some_and(|v| src(v).contains(".parse"))) {
        out.add(
            "clippy::unwrap_in_result",
            "`unwrap` used in a function that returns a `Result`",
            v.range(),
        );
    }
}

fn asserted<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if called(n) == Some("assert")
        && let Some(v) = child(n, N::TokenTree).and_then(one).and_then(|v| method(v, "is_ok"))
        && cx
            .inner
            .and_then(|f| ty(f, src(v)))
            .is_some_and(|t| t.starts_with("Result<"))
    {
        out.add(
            "clippy::assertions_on_result_states",
            "called `assert!` with `Result::is_ok`",
            n.range(),
        )
        .replace(MACHINE, format!("{}.unwrap()", src(v)));
    }
}

fn matched<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((c, ..)) = branches(n)
        && c.kind() == N::Let
        && let Some(r) = arg(c).and_then(|v| method(v, "ok"))
        && let Some(pat) = child(c, N::Pattern).and_then(|p| src(p).strip_prefix("Some"))
    {
        out.add(
            "clippy::match_result_ok",
            "matching on `Some` with `ok()` is redundant",
            n.range().start..c.range().end,
        )
        .replace(MACHINE, format!("if let Ok{pat} = {}", src(r)));
    }
}

// Whether the pinned `question_mark` reads a place. It skips a const context, and an async function, whose body is a
// closure without a stated result type. It is off where `question_mark_used` is on.
fn tried(cx: &Cx<'_>, n: Node<'_>) -> bool {
    let Some(f) = cx.inner else { return false };
    // A return leaves the function. A question mark in a try block only leaves the block.
    !word(f, "async")
        && !word(f, "const")
        && !cx.on("clippy::question_mark_used", n.range().start)
        && !cx
            .between(f, n)
            .take_while(|p| !closure(*p))
            .any(|p| p.kind() == N::Expression && (word(p, "try") || word(p, "const")))
}

// The pinned `check_is_none_or_err_and_early_return`: `if x.is_none() { return None; }` without `else` and outside an
// `else if`. The edit borrows a place that is not `Copy`, and an unknown type gets no edit.
fn early_return<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((c, body, None)) = branches(n)
        && let Some(v) = method(c, "is_none")
        && one(body)
            .and_then(one)
            .is_some_and(|r| word(r, "return") && first(r).and_then(|v| variant(src(v))) == Some(("None", None)))
        && cx.chained(n).is_none()
        && tried(cx, n)
        && let Some(typed) = cx.inner.and_then(|f| cx.typed(f))
        && let Some(t @ Ty::Std("Option", _)) = typed.ty(v)
        && typed.method(&t, "is_none").is_some_and(|m| m.library)
    {
        let hit = out.add(
            "clippy::question_mark",
            "this block may be rewritten with the `?` operator",
            n.range(),
        );
        if let Some(copy) = typed.holds(&t, "marker::Copy") {
            let borrow = if copy || matches!(form(v), Form::Call | Form::Method) {
                ""
            } else {
                ".as_ref()"
            };
            hit.replace(MACHINE, format!("{}{borrow}?;", src(v)));
        }
    }
}

fn statement<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(v) = one(n).filter(|_| src(n).ends_with(';')) else {
        return;
    };
    if word(v, "return")
        && let Some(value) = one(v).filter(|q| src(*q).ends_with('?'))
        && first(value)
            .filter(|c| src(*c).ends_with(')'))
            .and_then(first)
            .is_some_and(|c| src(c) == "Err" || src(c).ends_with("Result::Err"))
        && unneeded(cx, n)
    {
        out.add(
            "clippy::needless_return_with_question_mark",
            "unneeded `return` statement with `?` operator",
            v.range().start..value.range().start,
        )
        .replace(MACHINE, "");
    }
    if let Some(r) = method(v, "ok") {
        out.add(
            "clippy::unused_result_ok",
            "ignoring a result with `.ok()` is misleading",
            v.range(),
        )
        .replace(REVIEW, format!("let _ = {}", src(r)));
    }
    if let Some(r) = method(v, "map")
        && let Some(f) = arg(v)
        && let Some((key, call)) = src(f).strip_prefix('|').and_then(|s| s.split_once('|'))
        && let Some((name_of, _)) = call.split_once('(')
        && items(cx.root).any(|m| name(m) == Some(name_of) && child(m, N::Type).is_none())
        && let Some(t) = cx.inner.and_then(|f| ty(f, src(r)))
    {
        let (rule, message, pat) = if t.starts_with("Option<") {
            (
                "clippy::option_map_unit_fn",
                "called `map(f)` on an `Option` value where `f` is a closure that returns the unit type `()`",
                "Some",
            )
        } else if t.starts_with("Result<") {
            (
                "clippy::result_map_unit_fn",
                "called `map(f)` on a `Result` value where `f` is a closure that returns the unit type `()`",
                "Ok",
            )
        } else {
            return;
        };
        out.add(rule, message, v.range()).edit(
            n.range(),
            MACHINE,
            format!("if let {pat}({key}) = {} {{ {call} }}", src(r)),
        );
    }
}

fn mapped<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some(v) = method(n, "map_or").and_then(|v| method(v, "as_ref"))
        && arg(n).is_some_and(|v| src(v) == "&[][..]")
        && n.child_nodes().nth(2).is_some_and(|f| src(f) == "std::slice::from_ref")
    {
        out.add(
            "clippy::manual_option_as_slice",
            "manual implementation of `Option::as_slice`",
            n.range(),
        )
        .replace(MACHINE, format!("{}.as_slice()", src(v)));
    }
    if let Some(x) = method(n, "map").and_then(|v| direct_call(v, "Some"))
        && let Some(f) = arg(n).filter(|f| f.kind() == N::Path)
    {
        out.add(
            "clippy::unnecessary_map_on_constructor",
            "unnecessary `map` on constructor `Some(_)`",
            n.range(),
        )
        .replace(MACHINE, format!("Some({}({}))", src(f), src(x)));
    }
}

// Whether an expression is the operand of `return`, or the last value of a function or a closure through each block.
// Statements can stand before it.
fn returned(cx: &Cx<'_>, n: Node<'_>) -> bool {
    let mut at = n;
    for p in cx.parents(n).filter(|p| p.kind() != N::Statement) {
        if p.kind() == N::Block && result(p).is_some_and(|v| v.range() == at.range())
            || bare(p).range() == at.range()
            || p.kind() == N::Expression && word(p, "unsafe") && one(p).is_some_and(|v| v.range() == at.range())
        {
            at = p;
            continue;
        }
        return match form(p) {
            Form::Jump => word(p, "return") && unwrapped(at).range() == n.range(),
            Form::Closure | Form::Async => p.child_nodes().last().is_some_and(|v| v.range() == at.range()),
            form => form == Form::Fn && at.kind() == N::Block,
        };
    }
    false
}

// The pinned `needless_question_mark`: `Some(x?)` or `Ok(x?)` where `x` has the type of the whole value.
fn rewrapped<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let (Some(path), Some(tried), None) = (first(n), arg(n), n.child_nodes().nth(2)) else {
        return;
    };
    // The `?` must close the whole argument: `Some(a? - b?)` and `Some(x..y?)` keep it (ttf-parser, object).
    let tried = unwrapped(tried);
    if path.kind() != N::Path || tried.kind() != N::Postfix || !src(tried).ends_with('?') {
        return;
    }
    // The driver gives no finding when a macro gives the value.
    let Some(value) = first(tried).filter(|v| !word(*v, "!")) else {
        return;
    };
    let name = match body.typed.variant(path) {
        Some(name @ ("Some" | "Ok")) if returned(body, n) => name,
        _ => return,
    };
    let whole = body.typed.ty(n).filter(certain);
    if whole.is_some() && whole == body.typed.ty(value) {
        let span = body.span(n);
        out.add(
            "clippy::needless_question_mark",
            format!("enclosing `{name}` and `?` operator are unneeded"),
            span.clone(),
        )
        .parts(
            MACHINE,
            vec![
                (span.start..value.range().start, String::new()),
                (value.range().end..span.end, String::new()),
            ],
        );
    }
}

// A pattern or a value `Some`, `None`, `Ok` or `Err`, also with the path of `Option` or `Result`: its variant and the
// text between its parentheses.
fn variant(text: &str) -> Option<(&str, Option<&str>)> {
    let (path, inner) = match text.split_once('(') {
        Some((p, rest)) => (p.trim(), Some(rest.strip_suffix(')')?.trim())),
        None => (text.trim(), None),
    };
    let (prefix, last) = path.rsplit_once("::").unwrap_or(("", path));
    let owner = match last {
        "Some" | "None" => "Option",
        "Ok" | "Err" => "Result",
        _ => return None,
    };
    (prefix.is_empty() || prefix.rsplit("::").next() == Some(owner)).then_some((last, inner))
}

// The name that a plain binding pattern such as `x`, `ref x` or `mut x` binds.
pub(super) fn plain_binding(text: &str) -> Option<&str> {
    let name = ["ref mut ", "ref ", "mut "]
        .iter()
        .find_map(|k| text.strip_prefix(k))
        .unwrap_or(text)
        .trim();
    (name != "_"
        && name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
    .then_some(name)
}

// The arms of a `match` that `?` can replace: the pattern and the body of the arm that keeps the value, when the
// other arm returns `None` for `None`, or `Err(e)` (also `e.into()`) for `Err(e)`.
fn try_arms<'a>(keep: Node<'a>, value: Node<'a>, exit: Node<'a>, body: Node<'a>) -> Option<(Node<'a>, Node<'a>)> {
    let ret = peeled(body);
    let returned = first(ret).filter(|_| ret.kind() == N::Expression && word(ret, "return"))?;
    let (kept, inner) = variant(src(keep))?;
    plain_binding(inner?)?;
    match (kept, variant(src(exit))?, variant(src(returned))?) {
        ("Some", ("None", None), ("None", None)) => {}
        ("Ok", ("Err", Some(e)), ("Err", Some(v))) => {
            let e = plain_binding(e)?;
            let into = format!("{e}.into()");
            let call = format!("Into::into({e})");
            if !(v == e || v == into || v == call) {
                return None;
            }
        }
        _ => return None,
    }
    Some((keep, value))
}

// The pinned `reindent_multiline` with the first line kept.
pub(super) fn reindent(text: &str, indent: usize) -> String {
    let once = |s: &str, ch: char| {
        let x = s
            .lines()
            .skip(1)
            .filter(|l| !l.is_empty())
            .map(|l| l.len() - l.trim_start_matches(ch).len())
            .min()
            .unwrap_or(0);
        s.lines()
            .enumerate()
            .map(|(i, l)| {
                if i == 0 || l.is_empty() {
                    l.to_owned()
                } else if x > indent {
                    l.get(x - indent..).unwrap_or_default().to_owned()
                } else {
                    " ".repeat(indent - x) + l
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    once(once(once(text, ' ').as_str(), '\t').as_str(), ' ')
}

// The pinned `question_mark` on a `match` of two arms without guards (aho-corasick, ndarray, rust-ini). The edit is
// `scrutinee?` when the arm gives its binding back. Else a block binds the value with `?` before the body of the arm.
// A `#[cfg]` in the `match` stops the rule. So does a closure without a stated result type and an async block.
fn try_match<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let [v, p, a, q, b] = *n.child_nodes().collect::<Vec<_>>().as_slice() else {
        return;
    };
    if p.kind() != N::Pattern || q.kind() != N::Pattern || src(n).contains("#[cfg") {
        return;
    }
    let Some((keep, value)) = try_arms(p, a, q, b).or_else(|| try_arms(q, b, p, a)) else {
        return;
    };
    let Some(pattern) = variant(src(keep)).and_then(|(_, inner)| inner) else {
        return;
    };
    let open = |c| closure(c) && child(c, N::Type).is_none_or(|t| token(t, "_").is_some());
    let Some(f) = cx.inner.filter(|f| tried(cx, n) && !cx.between(*f, n).any(open)) else {
        return;
    };
    let Some(ty) = cx.typed(f).and_then(|typed| typed.placed(v)) else {
        return;
    };
    if !matches!(ty.peeled(), Ty::Std("Option" | "Result", _)) {
        return;
    }
    let hit = out.add(
        "clippy::question_mark",
        "this `match` expression can be replaced with `?`",
        n.range(),
    );
    let mut scrutinee = Cow::Borrowed(src(v));
    if let Ty::Ref(mutable, inner) = &ty {
        // `&mut place?` borrows a temporary. Even `&place?` can move the value or change its address.
        if !matches!(inner.as_ref(), Ty::Std("Option" | "Result", _)) || plain_binding(pattern) != Some(pattern) {
            return;
        }
        let place = references::prefix(v).and_then(|(op, p)| matches!(op, "&" | "&mut").then_some(p));
        if !place.is_some_and(|p| matches!(form(p), Form::Call | Form::Method)) {
            let method = if *mutable { "as_mut" } else { "as_ref" };
            scrutinee = format!("{}.{method}()", text::receiver(place.unwrap_or(v))).into();
        }
    }
    let edit = if plain_binding(pattern).is_some_and(|name| src(peeled(value)) == name) {
        format!("{scrutinee}?")
    } else {
        let start = n.range().start;
        let line = slice(n, 0..start).rfind('\n').map_or(0, |i| i + 1);
        let indent = slice(n, line..n.range().end)
            .find(|c: char| !c.is_whitespace())
            .unwrap_or_default();
        let inner = " ".repeat(indent + 4);
        let mut body = reindent(src(value), indent);
        if body.starts_with('{') {
            body.insert_str(1, &format!("\n{inner}let {pattern} = {scrutinee}?;"));
            body
        } else {
            let outer = " ".repeat(indent);
            format!("{{\n{inner}let {pattern} = {scrutinee}?;\n{inner}{body}\n{outer}}}")
        }
    };
    hit.replace(MACHINE, edit);
}

// The macros of the standard library whose expansion holds no `return` and no `?`.
const PLAIN: [&str; 20] = [
    "assert",
    "assert_eq",
    "assert_ne",
    "dbg",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "eprint",
    "eprintln",
    "format",
    "matches",
    "panic",
    "print",
    "println",
    "todo",
    "unimplemented",
    "unreachable",
    "vec",
    "write",
    "writeln",
];

// Clippy reports a function when each value that it returns is `Some(..)` or `Ok(..)`.
// The edit removes the wrapper from the result type and from each returned value.
fn wraps<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let (Some(ret), Some(body)) = (child(f, N::Type), child(f, N::Block)) else {
        return;
    };
    let path = src(ret).split('<').next().unwrap_or_default();
    // An alias such as `io::Result` names the same type.
    let (label, call) = if path == "Option" || path.ends_with("::Option") {
        ("Option", "Some")
    } else if path == "Result" || path.ends_with("::Result") {
        ("Result", "Ok")
    } else {
        return;
    };
    // Clippy keeps the signature of an exported function and of a method that a trait declares. The rule does not read a
    // function in a function yet.
    let fixed = |i| form(i) == Form::Trait || form(i) == Form::Impl && word(i, "for");
    let mut values = Vec::new();
    if cx.outer.is_some()
        || cx.item.is_some_and(fixed)
        || !cx.private(f)
        || !wrapped(body, call, true, &mut values)
        || values.is_empty()
    {
        return;
    }
    // The first type argument is the wrapped type. An alias without arguments shows it only in a returned `()`.
    let inner = nodes(ret, N::Generics).next().and_then(first);
    let unit = inner.map_or_else(|| values.iter().all(|(_, v)| src(*v) == "()"), |t| src(t) == "()");
    if inner.is_none() && !unit {
        return;
    }
    let hit = out.add(
        "clippy::unnecessary_wraps",
        if unit {
            "this function's return value is unnecessary".to_owned()
        } else {
            format!("this function's return value is unnecessarily wrapped by `{label}`")
        },
        signature(f),
    );
    // Another alias can put its arguments in another order. Its definition needs the module facts of the host.
    let named = matches!(
        path,
        "Option" | "Result" | "std::option::Option" | "std::result::Result" | "io::Result" | "std::io::Result"
    );
    let text = match inner {
        _ if unit => Some("()"),
        Some(t) if named => Some(src(t)),
        _ => None,
    };
    if let Some(text) = text {
        let mut parts = vec![(ret.range(), text.to_owned())];
        parts.extend(
            values
                .into_iter()
                .map(|(r, v)| (r, if unit { String::new() } else { src(v).to_owned() })),
        );
        hit.parts(REVIEW, parts);
    }
}

// Whether each value that `n` can return is a call of `wrapper` with one argument, as Clippy reads a body:
// the last value of a block, of each branch and of each arm, and the value of each `return`. A panic gives no value.
// `value` tells whether `n` stands at such a place. Each call goes to `found` with its range and its argument.
// A `?` gives `false`. So does a macro that the standard library does not define: only its expansion shows a `return`.
pub(super) fn wrapped<'a>(outer: Node<'a>, wrapper: &str, value: bool, found: &mut Vec<(Span, Node<'a>)>) -> bool {
    let n = if value { bare(outer) } else { outer };
    let is = |w: &str| n.kind() == N::Expression && word(n, w);
    if n.kind() == N::Item || closure(n) {
        // An item and a closure have their own returned values.
        return !value;
    }
    if n.kind() == N::Postfix && src(n).ends_with('?') {
        return false;
    }
    if let (Some(name), Some(tokens)) = (called(n), child(n, N::TokenTree)) {
        // A panic with a message expands to a block without a value.
        let ends =
            matches!(name, "panic" | "unreachable" | "todo" | "unimplemented") && tokens.tokens().nth(2).is_some();
        return (if value { ends } else { PLAIN.contains(&name) })
            && !tokens.tokens().any(|(_, r)| matches!(slice(tokens, r), "?" | "return"));
    }
    if is("return") {
        return first(n).is_some_and(|v| wrapped(v, wrapper, true, found));
    }
    if !value {
        return n.child_nodes().all(|c| wrapped(c, wrapper, false, found));
    }
    if n.kind() == N::Block {
        let last = result(n);
        let mut parts: Vec<_> = n.child_nodes().collect();
        if last.is_some() {
            parts.pop();
        }
        return parts.into_iter().all(|s| wrapped(s, wrapper, false, found))
            && last.is_none_or(|v| wrapped(v, wrapper, true, found));
    }
    if is("match") || is("if") {
        // The tested value and a guard are no returned values.
        return n
            .child_nodes()
            .enumerate()
            .all(|(i, c)| c.kind() == N::Pattern || wrapped(c, wrapper, i > 0 && c.kind() != N::Condition, found));
    }
    if is("unsafe") {
        return first(n).is_some_and(|b| wrapped(b, wrapper, true, found));
    }
    let Some(v) = direct_call(n, wrapper) else {
        return false;
    };
    let plain = n.child_nodes().nth(2).is_none()
        && occurrences(v, "return").next().is_none()
        && wrapped(v, wrapper, false, found);
    if plain {
        found.push((outer.range(), v));
    }
    plain
}

// The pinned rule reports `if let Some(x) = v { a } else { b }` and the `match` with the same two cases.
// Each value must move into a closure. The check stays silent where the syntax does not show a fact:
// how a branch captures a local, whether a field access moves a part of it, and how Clippy evaluates the default.
fn if_let_else<'a>(view: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let kids: Vec<_> = n.child_nodes().collect();
    let absent = |p: Node<'_>| p.kind() == N::Pattern && matches!(src(p), "None" | "_" | "Err(_)");
    let (pattern, value, some, none) = if word(n, "match") {
        match *kids.as_slice() {
            [value, p, some, q, none] if absent(q) => (p, value, some, none),
            [value, q, none, p, some] if absent(q) => (p, value, some, none),
            _ => return,
        }
    } else if let Some((c, some, Some(none))) = branches(n).filter(|_| view.chained(n).is_none())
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
    let owner = view.function;
    let given = |n: Node<'a>| if n.kind() == N::Block { result(n) } else { Some(n) };
    let (Some(yes), Some(no)) = (given(some), given(none)) else {
        return;
    };
    // A literal, a name or a constructor call is a value. A call can give the unit type.
    let plain = |v: Node<'_>| matches!(v.kind(), N::Literal | N::Path | N::Prefix) || built(v);
    // The rule does not read constants yet.
    if !function(owner)
        || word(owner, "const")
        || !used(view.parents(n), n).unwrap_or_else(|| plain(yes) || plain(no))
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
    // The result of a method call can borrow the receiver. A closure that changes the receiver then fails the
    // borrow check (E0500). Clippy reports that form, and its edit does not compile.
    // The signature of the method tells whether the result borrows. The syntax does not hold it.
    let mut receiver = place;
    while let Some(next) = receiver.method_receiver() {
        receiver = next;
    }
    let called = receiver.range() != place.range();
    // A branch that binds a name can also use the outer local of that name, as `let s = s;` does.
    let locals = view.typed.locals();
    let outer = |body: Node<'_>, key: &str| {
        locals.within(body.range()).any(|(name, index)| {
            let declared = locals.get(index).map(|l| l.name.start);
            symbol(slice(owner, name)) == key && declared.is_some_and(|at| !body.range().contains(&at))
        })
    };
    for key in all.iter().copied().chain(["self"]) {
        let tested = (placed || called) && mentions(receiver, key);
        let [left, right] = [(some, &inside[0]), (none, &inside[1])]
            .map(|(body, own)| mentions(body, key) && (!own.contains(&key) || outer(body, key)));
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
    let Some(now) = eager(none, None, Some(view.typed)) else {
        return;
    };
    let hit = out.add(
        "clippy::option_if_let_else",
        if now {
            "use Option::map_or instead of an if let/else"
        } else {
            "use Option::map_or_else instead of an if let/else"
        },
        view.span(n),
    );
    // Clippy adds `as_ref` or `as_mut` for a reference, so the edit needs the type of the tested value.
    // The file shows it for `&v`, for `&mut v`, and for a parameter or a field with an option, a result or a
    // reference type.
    let adapter = |exclusive: bool| if exclusive { ".as_mut()" } else { ".as_ref()" };
    let own = if word(inner, "ref") {
        adapter(word(inner, "mut"))
    } else {
        ""
    };
    let wrapper = |t: &str| t.starts_with("Option<") || t.starts_with("Result<");
    let (operator, operand) = (first(value).map_or("", src), value.child_nodes().last());
    let tested = match value.kind() {
        N::Prefix if operator.starts_with('&') => operand.map(|v| (v, adapter(operator.ends_with("mut")))),
        N::Prefix if operator == "*" => operand
            .filter(|v| declared(src(*v)).and_then(target).is_some_and(|(t, _)| wrapper(t)))
            .map(|v| (v, own)),
        N::Path | N::Postfix => place_type(view, value, &declared).and_then(|t| {
            if wrapper(t) {
                Some((value, own))
            } else {
                target(t).map(|(_, exclusive)| (value, adapter(exclusive)))
            }
        }),
        _ => None,
    };
    let Some((subject, suffix)) = tested.filter(|(v, _)| matches!(v.kind(), N::Path | N::Postfix)) else {
        return;
    };
    let (then, default) = (peeled(some), peeled(none));
    // Clippy passes a function without arguments by its name. The closure of a result takes the error.
    let named = default.kind() == N::Postfix
        && src(default).ends_with(')')
        && arg(default).is_none()
        && method_name(default).is_none()
        && src(ctor) == "Some";
    let fallback = match first(default).filter(|_| named && !now) {
        Some(callee) => src(callee).to_owned(),
        None if now => shown(default),
        None if src(ctor) == "Ok" => format!("|_| {}", shown(default)),
        None => format!("|| {}", shown(default)),
    };
    let binder = if word(inner, "mut") && !word(inner, "ref") {
        "mut "
    } else {
        ""
    };
    hit.replace(
        REVIEW,
        format!(
            "{}{suffix}.{}({fallback}, |{binder}{}| {})",
            src(subject),
            if now { "map_or" } else { "map_or_else" },
            slice(inner, token.clone()),
            shown(then)
        ),
    );
}

// The declared type of a place when the file shows it: a parameter, `self`, or a field of a struct of this file.
// `self` and a reference to a struct give the type of the struct, because a field access reads through both.
fn place_type<'a>(view: &Body<'a>, place: Node<'a>, declared: &dyn Fn(&str) -> Option<&'a str>) -> Option<&'a str> {
    if place.kind() == N::Path {
        if src(place) != "self" {
            return declared(src(place));
        }
        let owner = view.cx.parents(view.function).find(|i| form(*i) == Form::Impl)?;
        return owner.child_nodes().filter(|t| t.kind() == N::Type).last().map(src);
    }
    let member =
        place.kind() == N::Postfix && arg(place).is_some_and(|o| src(o) == ".") && place.child_nodes().nth(2).is_none();
    let holder = place_type(view, first(place).filter(|_| member)?, declared)?;
    let key = target(holder).map_or(holder, |(t, _)| t).split('<').next()?;
    let field = src(place).rsplit('.').next()?.trim();
    // Another module of the file can declare a struct with the same name.
    let mut found = nodes(view.root, N::Item).filter(|d| name(*d) == Some(key) && word(*d, "struct"));
    let def = found.next().filter(|_| found.next().is_none())?;
    fields(def)
        .find(|x| name(*x) == Some(field))
        .and_then(|x| child(x, N::Type))
        .map(src)
}

// The value of a block without statements, as Clippy shows a branch in an edit.
fn peeled(n: Node<'_>) -> Node<'_> {
    match one(n).filter(|_| n.kind() == N::Block).and_then(|_| result(n)) {
        Some(v) => peeled(v),
        None => n,
    }
}

// The text of a value in an edit of Clippy: the two operands of a binary value with single spaces around the
// operator and without parentheses around the value, else the source.
fn shown(n: Node<'_>) -> String {
    match binary(bare(n)).filter(|_| bare(n).kind() == N::Binary) {
        Some([a, op, b]) => format!("{} {} {}", src(a), src(op), src(b)),
        None => src(n).to_owned(),
    }
}

// Each name that the patterns in `root` bind.
fn names(root: Node<'_>) -> Vec<&str> {
    bound(root).into_iter().map(|(t, p)| symbol(slice(p, t))).collect()
}

// Whether `n` names the local `key`: a name that follows no dot, or an inline format argument.
pub(super) fn mentions(n: Node<'_>, key: &str) -> bool {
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

// A call of a constructor, such as `Some(x)`.
fn built(v: Node<'_>) -> bool {
    let camel = |name: &str| name.starts_with(char::is_uppercase) && name.contains(char::is_lowercase);
    v.kind() == N::Postfix && src(v).ends_with(')') && first(v).and_then(leaf).is_some_and(camel)
}

// Whether control stays in `n`: no `return`, `?`, `.await` or `yield`, and no `break` or `continue` of an outer loop.
// A closure and an item keep their own exits. An opaque macro argument is read as tokens.
fn stays(n: Node<'_>, looped: bool) -> bool {
    let text = src(n);
    let leaves = (word(n, "break") || word(n, "continue")) && (!looped || text.contains('\''));
    match n.kind() {
        N::Item => return true,
        N::Expression if closure(n) => return true,
        N::Expression if word(n, "return") || word(n, "yield") || leaves => return false,
        N::Postfix if text.ends_with('?') || text.ends_with(".await") => return false,
        N::TokenTree if opaque(n) => {
            return !n
                .tokens()
                .any(|(_, r)| matches!(slice(n, r), "?" | "return" | "break" | "continue" | "await" | "yield"));
        }
        _ => {}
    }
    let looped = looped || n.kind() == N::Expression && ["loop", "while", "for"].iter().any(|w| word(n, w));
    n.child_nodes().all(|c| stays(c, looped))
}

// Whether the code uses the value of `n`, from the nodes around it, the innermost first. `None` when the syntax does not show it:
// in a statement that discards the value, and in a closure without a result type.
fn used<'a>(around: impl Iterator<Item = Node<'a>>, n: Node<'a>) -> Option<bool> {
    let mut inner = n;
    for outer in around {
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

// Whether the pinned `needless_return_with_question_mark` reports the statement `return Err(..)?;`. Its block must have
// another value, or its place must have the type `()`. A `let` with `else` around it needs the `return`.
fn unneeded(cx: &Cx<'_>, statement: Node<'_>) -> bool {
    let chain: Vec<_> = cx.inner.into_iter().flat_map(|f| cx.between(f, statement)).collect();
    if chain.iter().any(|n| word(*n, "let") && word(*n, "else")) {
        return false;
    }
    let [block, around @ ..] = chain.as_slice() else {
        return false;
    };
    let ends = |b: Node<'_>, s: Node<'_>| b.child_nodes().last().is_some_and(|l| l.range() == s.range());
    if block
        .child_nodes()
        .last()
        .is_some_and(|l| l.kind() == N::Statement && !src(l).ends_with(';'))
    {
        return true;
    }
    let mut at = *block;
    for (i, n) in around.iter().enumerate() {
        match n.kind() {
            N::Statement if word(*n, "let") => return child(*n, N::Type).is_some_and(|t| src(t) == "()"),
            N::Statement if src(*n).ends_with(';') => return at.kind() == N::Block,
            N::Statement if around.get(i + 1).is_some_and(|b| !ends(*b, *n)) => return true,
            N::Expression if word(*n, "while") || word(*n, "for") => return true,
            N::Expression if word(*n, "if") && !word(*n, "else") => return true,
            N::Expression if closure(*n) => return false,
            N::Expression | N::Block | N::Statement => {}
            _ => return false,
        }
        at = *n;
    }
    false
}
