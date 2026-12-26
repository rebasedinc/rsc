use super::*;

pub(super) const ROWS: &[Row] = &[
    Row(
        &[
            "clippy::invalid_regex",
            "clippy::regex_creation_in_loops",
            "clippy::trivial_regex",
        ],
        Check::Node(&[Form::Call], regex),
    ),
    Row(&["clippy::serde_api_misuse"], Check::Node(&[Form::Impl], visitor)),
    Row(
        &["clippy::unsafe_derive_deserialize"],
        Check::Node(&[Form::Struct], deserialized),
    ),
];

fn regex<'a>(cx: &Cx<'a>, call: Node<'a>, out: &mut Output) {
    let Some(lit) = direct_call(call, "Regex::new") else {
        return;
    };
    let Some(pattern) = src(lit).strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
        return;
    };
    if pattern.ends_with('[') && !pattern.contains('\\') {
        out.add(
            "clippy::invalid_regex",
            "regex syntax error: unclosed character class",
            lit.range().end - 2..lit.range().end - 1,
        );
    } else if !pattern.is_empty() && pattern.bytes().all(|b| b.is_ascii_alphanumeric()) {
        out.add("clippy::trivial_regex", "trivial regex", lit.range());
    }
    if cx.parents(call).any(|e| form(e) == Form::For)
        && let Some(path) = first(call)
    {
        out.add(
            "clippy::regex_creation_in_loops",
            "compiling a regex in a loop",
            path.range(),
        );
    }
}

fn visitor<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    if cx.item.is_none()
        && child(i, N::Type).is_some_and(|t| src(t).starts_with("serde::de::Visitor<"))
        && let Some(m) = items(i).find(|m| name(*m) == Some("visit_string"))
        && !items(i).any(|m| name(m) == Some("visit_str"))
    {
        out.add(
            "clippy::serde_api_misuse",
            "you should not implement `visit_string` without also implementing `visit_str`",
            signature(m),
        );
    }
}

fn deserialized<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    if cx.item.is_none()
        && let Some(a) = child(i, N::Attribute)
        && let Some(r) = sub(a, "serde_derive::Deserialize")
        && items(cx.root).any(|m| {
            form(m) == Form::Impl && child(m, N::Type).map(src) == name(i) && items(m).any(|f| word(f, "unsafe"))
        })
    {
        out.add(
            "clippy::unsafe_derive_deserialize",
            "you are deriving `serde::Deserialize` on a type that has methods using `unsafe`",
            r,
        );
    }
}
