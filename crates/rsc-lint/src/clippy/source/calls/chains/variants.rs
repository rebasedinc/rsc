use super::{
    Kind, MACHINE, Method, N, PLACEHOLDERS, Position, ResultHit, SyntaxNode, argument, at, base, binary, body, closure,
    function, member, method_name, parts, text, unary,
};

/// Resolved owner of the first operation. The option transformations require independent captures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Variant {
    /// Owned option. A moved or duplicated operand must be safe to reuse.
    Option,
    /// A standard result.
    Result,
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
    let inner = method_name(recv);
    let option = kind == Variant::Option;
    Ok(Some(match m.name {
        "and_then" if option => return and_then(m, position),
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
        "map_err" if kind == Variant::Result && m.arg()?.text().starts_with(b"|_|") => {
            let start = m.arg()?.range().start;
            at(
                "clippy::map_err_ignore",
                "`map_err(|_|...` wildcard pattern discards the original error",
                start..start + 3,
            )
        }
        "unwrap_or" if option => return fallback(m),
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
        "expect"
            if option
                && let Some(args) = text(m.arg()?)?.strip_prefix("&format!")
                && args.starts_with('(')
                && args.ends_with(')') =>
        {
            at("clippy::expect_fun_call", "function call inside of `expect`", m.tail())
                .replace(MACHINE, format!("unwrap_or_else(|| panic!{args})"))
        }
        _ => return Ok(None),
    }))
}

fn and_then(m: &Method<'_>, position: Position) -> ResultHit {
    let arg = m.arg()?;
    let Some((expr, (x, output))) = body(arg).zip(closure(arg)) else {
        return Ok(None);
    };
    let tail = position == Position::Tail && method_name(expr) == Some("checked_add") && text(base(expr)?)? == x;
    Ok(tail.then_some(
        m.hit(
            "clippy::return_and_then",
            "use the `?` operator instead of an `and_then` call",
        )
        .replace(MACHINE, format!("let {x} = {}?;\n    {output}", text(m.receiver)?)),
    ))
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
    Ok(
        (value.child_nodes().next().and_then(|n| n.single_token()) == Some(Kind::Ident)).then(|| {
            at("clippy::or_fun_call", "function call inside of `unwrap_or`", m.tail())
                .replace(PLACEHOLDERS, format!("unwrap_or_else({path})"))
        }),
    )
}
