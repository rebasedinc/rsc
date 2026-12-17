use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, enabled: &impl Fn(&'static str) -> bool) {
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
            if b.child_nodes()
                .last()
                .and_then(one)
                .and_then(|n| direct_call(n, "Ok"))
                .is_some()
                && !src(b).contains("return ")
                && !src(b).contains('?')
            {
                out.add(
                    "clippy::unnecessary_wraps",
                    "this function's return value is unnecessarily wrapped by `Result`",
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
                if let Some((c, body, other)) = branches(n) {
                    if c.kind() == N::Let
                        && let Some(p) = child(c, N::Pattern)
                        && let Some(pat) = src(p).strip_prefix("Some")
                        && let Some(v) = arg(c)
                    {
                        if let Some(r) = method(v, "ok") {
                            out.add(
                                "clippy::match_result_ok",
                                "matching on `Some` with `ok()` is redundant",
                                n.range().start..c.range().end,
                            )
                            .replace(MACHINE, format!("if let Ok{pat} = {}", src(r)));
                        } else if let (Some(other), Some(value)) = (other, inner(body)) {
                            let hit = out.add(
                                "clippy::option_if_let_else",
                                "use Option::map_or instead of an if let/else",
                                n.range(),
                            );
                            // A literal default has no effects. The closure must capture nothing.
                            if let Some(t) = ty(f, src(v))
                                .and_then(|s| s.strip_prefix("Option<"))
                                .and_then(|s| s.strip_suffix('>'))
                                && super::super::casts::integer(t).is_some()
                                && let Some(fallback) = inner(other)
                                && integer(fallback).is_some()
                                && let Some([a, op, b]) = binary(value)
                                && matches!(src(op), "+" | "-" | "*")
                                && a.single_token() == Some(Kind::Ident)
                                && pat == format!("({})", src(a))
                                && integer(b).is_some()
                                && token(body, ";").is_none()
                                && token(other, ";").is_none()
                            {
                                let x = src(a);
                                hit.replace(
                                    REVIEW,
                                    format!("{}.map_or({}, |{x}| {x} {} {})", src(v), src(fallback), src(op), src(b)),
                                );
                            }
                        }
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
