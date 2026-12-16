use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output) {
    for i in items(root) {
        for call in nodes(i, N::Postfix) {
            let Some(lit) = direct_call(call, "Regex::new") else {
                continue;
            };
            let Some(pattern) = src(lit).strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
                continue;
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
            if let Some(e) =
                nodes(i, N::Expression).find(|e| word(*e, "for") && e.range().contains(&call.range().start))
                && let Some(path) = first(call)
            {
                out.add(
                    "clippy::regex_creation_in_loops",
                    "compiling a regex in a loop",
                    path.range(),
                )
                .also(signature(e));
            }
        }
        if word(i, "impl")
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
        if word(i, "struct")
            && let Some(a) = child(i, N::Attribute)
            && let Some(r) = sub(a, "serde_derive::Deserialize")
            && items(root).any(|m| {
                word(m, "impl") && child(m, N::Type).map(src) == name(i) && items(m).any(|f| word(f, "unsafe"))
            })
        {
            out.add(
                "clippy::unsafe_derive_deserialize",
                "you are deriving `serde::Deserialize` on a type that has methods using `unsafe`",
                r,
            );
        }
    }
}
