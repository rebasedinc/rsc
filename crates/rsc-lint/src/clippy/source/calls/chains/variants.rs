use super::{
    Kind, MACHINE, Method, N, PLACEHOLDERS, Position, REVIEW, ResultHit, SyntaxNode, argument, at, base, binary, body,
    closure, function, member, method_name, pair, parts, text, unary,
};

/// Resolved owner of the first operation. The option transformations require independent captures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Variant {
    /// Owned option. A moved or duplicated operand must be safe to reuse.
    Option,
    /// A shared reference to an option.
    Borrowed,
    /// An option of a shared string slice.
    Reference,
    /// A standard result.
    Result,
    /// A boolean expression.
    Bool,
}

pub(super) fn check(node: SyntaxNode<'_>, method: Option<&Method<'_>>, kind: Variant, position: Position) -> ResultHit {
    if kind == Variant::Option
        && let Some([map, op, right]) = binary(node)
        && op.text() == b"=="
        && method_name(map) == Some("map")
        && unary(right, "Some").is_some_and(|v| v.text() == b"true")
        && let Some(f) = argument(map)
    {
        return Ok(Some(
            at(
                "clippy::manual_is_variant_and",
                "called `.map() == Some()`",
                node.range(),
            )
            .replace(MACHINE, format!("{}.is_some_and({})", text(base(map)?)?, text(f)?)),
        ));
    }
    let Some(m) = method else { return Ok(None) };
    let recv = m.receiver;
    let input = text(recv)?;
    let inner = method_name(recv);
    let option = kind == Variant::Option;
    Ok(Some(match m.name {
        "and_then" if option => return and_then(m, position),
        "map" if option && inner == Some("as_ref") && m.arg()?.text() == b"std::ops::Deref::deref" => m
            .hit(
                "clippy::option_as_ref_deref",
                "called `.as_ref().map(std::ops::Deref::deref)` on an `Option` value",
            )
            .replace(MACHINE, format!("{}.as_deref()", text(base(recv)?)?)),
        "map" if option => return inspect(m),
        "flatten"
            if option
                && inner == Some("map")
                && let Some(f) = argument(recv) =>
        {
            at(
                "clippy::map_flatten",
                "called `map(..).flatten()` on `Option`",
                m.chain()?,
            )
            .replace(MACHINE, format!("and_then({})", text(f)?))
        }
        "map_or" if option => return map_or(m),
        "map_or_else"
            if matches!(kind, Variant::Option | Variant::Result)
                && let Some([fallback, f]) = pair(node)
                && closure(f).is_some_and(|(x, v)| x == v) =>
        {
            let hit = if option {
                m.hit(
                    "clippy::unnecessary_option_map_or_else",
                    "unused \"map closure\" when calling `Option::map_or_else` value",
                )
            } else {
                m.hit(
                    "clippy::unnecessary_result_map_or_else",
                    "unused \"map closure\" when calling `Result::map_or_else` value",
                )
            };
            hit.suggest(m.tail(), MACHINE, format!("unwrap_or_else({})", text(fallback)?))
        }
        "map_err" if kind == Variant::Result && m.arg()?.text().starts_with(b"|_|") => {
            let start = m.arg()?.range().start;
            at(
                "clippy::map_err_ignore",
                "`map_err(|_|...` wildcard pattern discards the original error",
                start..start + 3,
            )
        }
        "zip" if option && (m.arg()?.text() == b"None" || m.arg()?.text().starts_with(b"None::<")) =>
        // A tuple containing None changes both the payload type and the return value.
        {
            m.hit(
                "clippy::option_zip_none",
                "calling `.zip()` on an `Option` where one side is `None` always returns `None`",
            )
        }
        "unwrap_or" if option => return fallback(m),
        "unwrap_or"
            if kind == Variant::Bool
                && inner == Some("then_some")
                && let Some(yes) = argument(recv)
                && yes.kind() == N::Literal
                && m.arg()?.kind() == N::Literal =>
        {
            let test = text(base(recv)?)?;
            m.hit(
                "clippy::obfuscated_if_else",
                "this method chain can be written more clearly with `if .. else ..`",
            )
            .replace(
                MACHINE,
                format!("if {test} {{ {} }} else {{ {} }}", text(yes)?, text(m.arg()?)?),
            )
        }
        "unwrap_or_default"
            if option
                && inner == Some("map")
                && let Some(f) = argument(recv)
                && body(f)
                    .and_then(binary)
                    .is_some_and(|[_, op, _]| matches!(op.text(), b">" | b"<" | b"==")) =>
        {
            at(
                "clippy::manual_is_variant_and",
                "called `map(<f>).unwrap_or_default()` on an `Option` value",
                m.chain()?,
            )
            .replace(MACHINE, format!("is_some_and({})", text(f)?))
        }
        "unwrap_or_else"
            if option
                && m.arg()?.text().starts_with(b"||")
                && let Some(v) = body(m.arg()?)
                && v.kind() == N::Literal =>
        {
            m.hit(
                "clippy::unnecessary_lazy_evaluations",
                "unnecessary closure used to substitute value for `Option::None`",
            )
            .suggest(m.tail(), MACHINE, format!("unwrap_or({})", text(v)?))
        }
        "expect"
            if option
                && let Some(args) = text(m.arg()?)?.strip_prefix("&format!")
                && args.starts_with('(')
                && args.ends_with(')') =>
        {
            at("clippy::expect_fun_call", "function call inside of `expect`", m.tail())
                .replace(MACHINE, format!("unwrap_or_else(|| panic!{args})"))
        }
        "unwrap" if option && let Some(value) = unary(recv, "Some") => parts(
            m.hit("clippy::unnecessary_literal_unwrap", "used `unwrap()` on `Some` value"),
            MACHINE,
            vec![
                (node.range().start..value.range().start, String::new()),
                (value.range().end..node.range().end, String::new()),
            ],
        ),
        "filter"
            if option
                && let Some(value) = unary(recv, "Some")
                && m.arg()?.text().starts_with(b"|_|")
                && let Some(cond) = body(m.arg()?)
                && cond.kind() == N::Path =>
        {
            m.hit("clippy::some_filter", "use of `Some(x).filter(|_| predicate)`")
                .replace(REVIEW, format!("{}.then_some({})", text(cond)?, text(value)?))
        }
        "as_deref" if kind == Variant::Reference => m
            .hit("clippy::needless_option_as_deref", "derefed type is same as origin")
            .replace(MACHINE, input.to_owned()),
        "take" if option && inner == Some("clone") => m
            .hit(
                "clippy::needless_option_take",
                "called `Option::take()` on a temporary value",
            )
            .suggest(m.suffix(), MACHINE, ""),
        _ => return Ok(None),
    }))
}

fn and_then(m: &Method<'_>, position: Position) -> ResultHit {
    let arg = m.arg()?;
    let Some(expr) = body(arg) else { return Ok(None) };
    let input = text(m.receiver)?;
    if arg.text().starts_with(b"|_|") && expr.kind() == N::Path {
        return Ok(Some(
            m.hit(
                "clippy::unnecessary_lazy_evaluations",
                "unnecessary closure used to substitute value for `Option::None`",
            )
            .suggest(m.tail(), MACHINE, format!("and({})", text(expr)?)),
        ));
    }
    let Some((x, output)) = closure(arg) else {
        return Ok(None);
    };
    if let Some(value) = unary(expr, "Some") {
        return Ok(Some(
            m.hit(
                "clippy::bind_instead_of_map",
                "using `Option.and_then(|x| Some(y))`, which is more succinctly expressed as `map(|x| y)`",
            )
            .replace(MACHINE, format!("{input}.map(|{x}| {})", text(value)?)),
        ));
    }
    if method_name(expr) == Some("map")
        && let Some(f) = argument(expr)
        && let Some((y, _)) = closure(f)
        && let Some(tuple) = body(f)
        && tuple.kind() == N::Aggregate
        && tuple.text().starts_with(b"(")
        && x != y
        && tuple.child_nodes().map(|v| v.text()).eq([x.as_bytes(), y.as_bytes()])
        && base(expr)?.kind() == N::Path
        && text(base(expr)?)? != x
    {
        return Ok(Some(
            m.hit("clippy::manual_option_zip", "manual implementation of `Option::zip`")
                .replace(MACHINE, format!("{input}.zip({})", text(base(expr)?)?)),
        ));
    }
    Ok(
        (position == Position::Tail && method_name(expr) == Some("checked_add") && text(base(expr)?)? == x).then(
            || {
                m.hit(
                    "clippy::return_and_then",
                    "use the `?` operator instead of an `and_then` call",
                )
                .replace(MACHINE, format!("let {x} = {input}?;\n    {output}"))
            },
        ),
    )
}

fn inspect(m: &Method<'_>) -> ResultHit {
    let f = m.arg()?;
    let (Some((name, _)), Some(block)) = (closure(f), body(f)) else {
        return Ok(None);
    };
    if block.kind() != N::Block {
        return Ok(None);
    }
    let mut statements = block.child_nodes();
    let (Some(effect), Some(last), None) = (statements.next(), statements.next(), statements.next()) else {
        return Ok(None);
    };
    if text(last)? != name || !effect.text().ends_with(b";") {
        return Ok(None);
    }
    let start = f.child_nodes().next().ok_or_else(|| f.range())?.range().start;
    Ok(Some(parts(
        at("clippy::manual_inspect", "using `map` over `inspect`", m.member.clone()),
        MACHINE,
        vec![
            (start..start, "&".into()),
            (m.member.clone(), "inspect".into()),
            (effect.range().end..last.range().end, String::new()),
        ],
    )))
}

fn map_or(m: &Method<'_>) -> ResultHit {
    let Some([fallback, f]) = pair(m.node) else {
        return Ok(None);
    };
    if fallback.text() == b"false" {
        return Ok(Some(parts(
            m.hit("clippy::unnecessary_map_or", "this `map_or` can be simplified"),
            MACHINE,
            vec![
                (m.member.clone(), "is_some_and".into()),
                (fallback.range().start..f.range().start, String::new()),
            ],
        )));
    }
    if let Some(err) = unary(fallback, "Err")
        && let Some((x, _)) = closure(f)
        && let Some(v) = body(f).and_then(|b| unary(b, "Ok"))
        && text(v)? == x
    {
        return Ok(Some(
            m.hit("clippy::manual_ok_or", "this pattern reimplements `Option::ok_or`")
                .replace(MACHINE, format!("{}.ok_or({})", text(m.receiver)?, text(err)?)),
        ));
    }
    Ok(None)
}

fn fallback(m: &Method<'_>) -> ResultHit {
    let value = m.arg()?;
    if method_name(m.receiver) == Some("map")
        && let Some(f) = argument(m.receiver)
        && value.kind() == N::Literal
    {
        let map = member(m.receiver).ok_or_else(|| m.receiver.range())?;
        let is_false = value.text() == b"false";
        let (name, message) = if is_false {
            ("is_some_and", "called `map(<f>).unwrap_or(false)` on an `Option` value")
        } else {
            ("map_or", "called `map(<f>).unwrap_or(<a>)` on an `Option` value")
        };
        let mut edits = vec![(map, name.into()), (m.suffix(), String::new())];
        if !is_false {
            let start = f.range().start;
            edits.push((start..start, format!("{}, ", text(value)?)));
        }
        return Ok(Some(parts(m.hit("clippy::map_unwrap_or", message), MACHINE, edits)));
    }
    let Some(path) = function(value) else { return Ok(None) };
    if value.child_nodes().count() != 1 {
        return Ok(None);
    }
    if path == "String::new" {
        return Ok(Some(
            at(
                "clippy::unwrap_or_default",
                "use of `unwrap_or` to construct default value",
                m.tail(),
            )
            .replace(MACHINE, "unwrap_or_default()"),
        ));
    }
    Ok(
        (value.child_nodes().next().and_then(|n| n.single_token()) == Some(Kind::Ident)).then(|| {
            at("clippy::or_fun_call", "function call inside of `unwrap_or`", m.tail())
                .replace(PLACEHOLDERS, format!("unwrap_or_else({path})"))
        }),
    )
}
