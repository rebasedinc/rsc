use super::{
    MACHINE, Method, N, REVIEW, ResultHit, SyntaxNode, argument, at, base, binary, body, closure, extension, function,
    member, method_name, number, pair, quoted, text, unary,
};

/// Resolved text operations. Literal rewrites cover only direct, cooked source tokens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Text {
    /// A string slice with standard string and character operations.
    Slice,
    /// A string whose following method also exists on the owned type.
    Owned,
    /// A double reference to a string slice. Supply the minor version of the minimum Rust 1.x release.
    DoubleRef(u16),
    /// A C string constructor with C literal support.
    CStr,
    /// A borrowed argument to a function accepting a shared string slice with no lifetime change.
    Borrowed,
}

pub(super) fn check(node: SyntaxNode<'_>, method: Option<&Method<'_>>, kind: Text) -> ResultHit {
    if kind == Text::Borrowed
        && node.kind() == N::Prefix
        && node.text().starts_with(b"&")
        && let Some(call) = node.child_nodes().last()
        && method_name(call) == Some("to_owned")
    {
        return Ok(Some(
            at(
                "clippy::unnecessary_to_owned",
                "unnecessary use of `to_owned`",
                node.range(),
            )
            .replace(MACHINE, text(base(call)?)?.to_owned()),
        ));
    }
    if kind == Text::Slice
        && let Some(arg) = unary(node, "std::str::from_utf8")
        && arg.kind() == N::Prefix
        && arg.text().starts_with(b"&")
        && let Some(index) = arg.child_nodes().last()
        && index.kind() == N::Postfix
        && index.text().ends_with(b"]")
        && index.child_nodes().next().and_then(method_name) == Some("as_bytes")
        && index.child_nodes().last().is_some_and(|v| v.kind() == N::Range)
    {
        // String indexing can panic on a non-character boundary. It also changes the error type.
        return Ok(Some(at(
            "clippy::string_from_utf8_as_bytes",
            "calling a slice of `as_bytes()` with `from_utf8` should be not necessary",
            node.range(),
        )));
    }
    let Some(m) = method else { return Ok(None) };
    let recv = m.receiver;
    let input = text(recv)?;
    let inner = method_name(recv);
    Ok(Some(match (kind, m.name) {
        (Text::Slice, "ends_with") if let Some(ext) = extension(m.arg()?) => {
            let proposal = format!(
                "std::path::Path::new({input})\n        .extension()\n        \
                .is_some_and(|ext| ext.eq_ignore_ascii_case(\"{ext}\"))"
            );
            m.hit(
                "clippy::case_sensitive_file_extension_comparisons",
                "case-sensitive file extension comparison",
            )
            .replace(REVIEW, proposal)
        }
        (Text::Slice, "replace") if inner == Some("replace") => return replacements(m),
        (Text::DoubleRef(minor), "to_string") if minor < 82 => m
            .hit("clippy::inefficient_to_string", "calling `to_string` on `&&str`")
            .replace(MACHINE, format!("(*{input}).to_string()")),
        (Text::CStr, "unwrap")
            if function(recv) == Some("CStr::from_bytes_with_nul")
                && let Some(lit) = argument(recv)
                && lit.kind() == N::Literal
                && let Some(value) = text(lit)?.strip_prefix("b\"").and_then(|s| s.strip_suffix("\\0\""))
                && !value.contains(['\\', '"', '\0']) =>
        {
            m.hit(
                "clippy::manual_c_str_literals",
                "calling `CStr::new` with a byte string literal",
            )
            .replace(MACHINE, format!("c\"{value}\""))
        }
        (Text::Slice, "all")
            if inner == Some("chars")
                && let Some((x, _)) = closure(m.arg()?)
                && let Some(call) = body(m.arg()?)
                && method_name(call) == Some("is_ascii")
                && text(base(call)?)? == x =>
        {
            m.hit(
                "clippy::needless_character_iteration",
                "checking if a string is ascii using iterators",
            )
            .replace(MACHINE, format!("{}.is_ascii()", text(base(recv)?)?))
        }
        (Text::Slice, "any") if inner == Some("chars") => return character(m),
        (Text::Slice, "nth")
            if inner == Some("splitn")
                && let Some([count, delimiter]) = pair(recv)
                && let (Some(n), Some(i)) = (number(count), number(m.arg()?)) =>
        {
            let value = text(base(recv)?)?;
            let pattern = text(delimiter)?;
            if n == 2 && i == 1 {
                m.hit("clippy::manual_split_once", "manual implementation of `split_once`")
                    .replace(MACHINE, format!("{value}.split_once({pattern}).map(|x| x.1)"))
            } else if n > i.saturating_add(1) {
                at("clippy::needless_splitn", "unnecessary use of `splitn`", recv.range())
                    .replace(MACHINE, format!("{value}.split({pattern})"))
            } else {
                return Ok(None);
            }
        }
        (Text::Slice, "splitn") if number(m.arg()?) == Some(1) => {
            m.hit("clippy::suspicious_splitn", "`splitn` called with `1` split")
        }
        (Text::Owned, "as_bytes") if inner == Some("as_str") => {
            let start = member(recv).ok_or_else(|| recv.range())?.start;
            at(
                "clippy::redundant_as_str",
                concat!(
                    "this `as_str` is redundant and can be removed as the method immediately following ",
                    "exists on `String` too",
                ),
                start..m.member.end,
            )
            .replace(MACHINE, "as_bytes")
        }
        _ => return Ok(None),
    }))
}

fn replacements(m: &Method<'_>) -> ResultHit {
    let (Some([a, first]), Some([b, next])) = (pair(m.receiver), pair(m.node)) else {
        return Ok(None);
    };
    let Some(value) = quoted(first) else { return Ok(None) };
    if first.text() != next.text()
        || ![a, b]
            .iter()
            .all(|c| c.kind() == N::Literal && c.text().starts_with(b"'"))
    {
        return Ok(None);
    }
    let hit = at(
        "clippy::collapsible_str_replace",
        "used consecutive `str::replace` call",
        m.chain()?,
    );
    // A later replacement can consume characters introduced by the first call.
    let pattern = text(b)?.strip_prefix('\'').and_then(|s| s.strip_suffix('\''));
    if !pattern.is_some_and(|p| p.chars().count() == 1 && !value.contains(p)) {
        return Ok(Some(hit));
    }
    Ok(Some(hit.replace(
        MACHINE,
        format!("replace([{}, {}], {})", text(a)?, text(b)?, text(first)?),
    )))
}

fn character(m: &Method<'_>) -> ResultHit {
    let f = m.arg()?;
    let Some(value) = quoted(base(m.receiver)?) else {
        return Ok(None);
    };
    let Some((x, _)) = closure(f) else { return Ok(None) };
    let Some([a, op, b]) = body(f).and_then(binary) else {
        return Ok(None);
    };
    if value.is_empty()
        || value.len() > 4
        || !value.is_ascii()
        || text(a)? != x
        || op.text() != b"=="
        || b.kind() != N::Path
    {
        return Ok(None);
    }
    let pattern = value.chars().map(|c| format!("{c:?}")).collect::<Vec<_>>().join(" | ");
    Ok(Some(
        m.hit(
            "clippy::string_lit_chars_any",
            "usage of `.chars().any(...)` to check if a char matches any from a string literal",
        )
        .replace(MACHINE, format!("matches!({}, {pattern})", text(b)?)),
    ))
}
