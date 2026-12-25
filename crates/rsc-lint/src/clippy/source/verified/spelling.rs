use super::*;
use rsc_syntax::Literal;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn run(
    root: Node<'_>,
    out: &mut Output,
    [minimum, nesting]: [usize; 2],
    module: Option<(&str, &str)>,
    allowed: &[&str],
    enabled: &impl Fn(&'static str) -> bool,
) {
    for (k, r) in root.tokens() {
        if k == Kind::Ident
            && slice(root, r.clone())
                .chars()
                .any(|c| matches!(c, '\u{0400}'..='\u{04ff}'))
        {
            out.add(
                "clippy::disallowed_script_idents",
                format!(
                    "identifier `{}` has a Unicode script that is not allowed by configuration: Cyrillic",
                    slice(root, r.clone())
                ),
                r,
            );
        }
    }
    for f in items(root).filter(|f| function(*f)) {
        let mut stack = Vec::<usize>::new();
        for b in nodes(f, N::Block) {
            while stack.last().is_some_and(|end| *end <= b.range().start) {
                stack.pop();
            }
            if nesting != 0 && stack.len() == nesting {
                out.add("clippy::excessive_nesting", "this block is too nested", b.range());
            }
            stack.push(b.range().end);
        }
    }
    if let Some((key, source)) = module
        && items(root).any(|m| word(m, "mod") && name(m) == Some(key))
    {
        let tree = rsc_syntax::parse(source.as_bytes(), root.edition());
        for i in items(tree.root()).filter(|i| word(*i, "struct") || word(*i, "enum")) {
            out.add(
                "clippy::definition_in_module_root",
                "definition in module root file",
                i.range(),
            )
            .included = true;
        }
    }
    for (k, r) in root.tokens() {
        if matches!(k, Kind::LineComment(_)) && slice(root, r.clone()).starts_with("//// ") {
            let after = slice(root, r.end..root.range().end);
            if let Some(rest) = after.strip_prefix('\n')
                && rest.starts_with("/// ")
                && let Some(end) = rest.find('\n')
            {
                out.add(
                    "clippy::four_forward_slashes",
                    "this item has comments with 4 forward slashes (`////`). These look like doc comments, but they aren't",
                    r.start..r.end + end + 2,
                );
            }
        }
    }
    // A trait fixes the names of the items of its implementation. Clippy compares their parameters with the names
    // of the trait, which another file can hold. An `extern` block declares the names of another library.
    let fixed: BTreeSet<_> = nodes(root, N::Item)
        .filter(|n| word(*n, "impl") && word(*n, "for") || word(*n, "extern") && !word(*n, "fn"))
        .flat_map(items)
        .flat_map(|m| {
            let simple = params(m).filter_map(|p| child(p, N::Pattern));
            std::iter::once(m.range()).chain(simple.map(|p| p.range()))
        })
        .map(|r| (r.start, r.end))
        .collect();
    let bindings: BTreeMap<_, _> = bound(root)
        .into_iter()
        .map(|(token, binding)| ((binding.range().start, binding.range().end), token))
        .collect();
    for i in items(root) {
        let ascii = enabled("clippy::non_ascii_literal")
            && !i
                .child_nodes()
                .any(|a| a.kind() == N::Attribute && src(a) == "#[allow(clippy::non_ascii_literal)]");
        for n in i.descendants() {
            let text = src(n);
            if n.kind() == N::Literal
                && !text.is_ascii()
                && let Some(Kind::Literal(kind @ (Literal::Str | Literal::Char | Literal::RawStr))) = n.single_token()
            {
                // Escape only authored scalars. Escapes in raw strings would change the value.
                let cooked = kind != Literal::RawStr;
                if text.contains(['\u{200b}', '\u{ad}', '\u{2060}']) {
                    let hit = out.add(
                        "clippy::invisible_characters",
                        "invisible character detected",
                        n.range(),
                    );
                    if cooked {
                        hit.replace(
                            MACHINE,
                            text.replace('\u{200b}', r"\u{200B}")
                                .replace('\u{ad}', r"\u{AD}")
                                .replace('\u{2060}', r"\u{2060}"),
                        );
                    }
                }
                if ascii {
                    let hit = out.add(
                        "clippy::non_ascii_literal",
                        "literal non-ASCII character detected",
                        n.range(),
                    );
                    if cooked {
                        // Normalizing first can change the value even when both suggestions compile.
                        let mut escaped = String::with_capacity(text.len());
                        for c in text.chars() {
                            if c.is_ascii() {
                                escaped.push(c);
                            } else {
                                escaped.extend(c.escape_unicode());
                            }
                        }
                        hit.replace(MACHINE, escaped);
                    }
                } else if text.contains("e\u{301}") {
                    out.add(
                        "clippy::unicode_not_nfc",
                        "non-NFC Unicode sequence detected",
                        n.range(),
                    );
                }
            }
            // Clippy checks the name of each item, field and variant, and each name that a pattern binds.
            // It omits an import and a function that keeps its name for a linker.
            let at = (n.range().start, n.range().end);
            let linked = || {
                n.child_nodes()
                    .any(|a| a.kind() == N::Attribute && src(a).contains("no_mangle"))
            };
            let named = match n.kind() {
                _ if fixed.contains(&at) => None,
                N::Pattern | N::PatternField => bindings.get(&at).cloned(),
                N::Field => title(n),
                N::Item if !word(n, "use") && !word(n, "crate") && !linked() => title(n),
                _ => None,
            };
            if let Some((key, r)) = named.map(|r| (slice(n, r.clone()), r))
                && !key.starts_with('_')
                && !allowed.contains(&key)
                && let Some(shortfall) = minimum.checked_sub(key.chars().count())
            {
                out.add(
                    "clippy::min_ident_chars",
                    if minimum == 1 {
                        "this identifier consists of only a single character".to_owned()
                    } else {
                        let count = shortfall + 1;
                        let plural = if count == 1 { "" } else { "s" };
                        format!("this identifier is {count} character{plural} too short")
                    },
                    r,
                );
            }
        }
    }
}
