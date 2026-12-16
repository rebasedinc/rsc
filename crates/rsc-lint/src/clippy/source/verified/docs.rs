use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, include: Option<(&str, &str)>) {
    for attr in root
        .descendants()
        .filter(|a| a.kind() == N::Attribute && src(*a).starts_with("#[doc = include_str!("))
    {
        if let Some(inner) = src(attr).strip_prefix("#[").and_then(|s| s.strip_suffix(']')) {
            out.add(
                "clippy::doc_include_without_cfg",
                "included a file in documentation unconditionally",
                attr.range(),
            )
            .replace(MACHINE, format!("#[cfg_attr(doc, {inner})]"));
        }
    }
    for item in items(root) {
        let mut lines = Vec::new();
        for a in item.child_nodes().filter(|a| a.kind() == N::Attribute) {
            if src(a).starts_with("///") {
                lines.push(a);
            } else if let Some((path, text)) = include
                && src(a) == format!("#[doc = include_str!({path:?})]")
            {
                // Blank lines also separate paragraphs inside included text.
                let mut offset = 0;
                let mut end = None;
                for line in text.split_inclusive('\n').chain(std::iter::once("")) {
                    let content = line.trim_end();
                    if content.is_empty() {
                        if let Some(pos) = end.take() {
                            out.add(
                                "clippy::doc_paragraphs_missing_punctuation",
                                "doc paragraphs should end with a terminal punctuation mark",
                                pos..pos,
                            )
                            .included = true;
                        }
                    } else {
                        end = (!content.ends_with(['.', '!', '?'])).then_some(offset + content.len());
                    }
                    offset += line.len();
                }
                markdown(text, 0, true, out);
            }
        }
        let Some(head) = lines.first().copied() else { continue };
        if lines.len() == 1 && src(head).trim() == "///" {
            out.add("clippy::empty_docs", "empty doc comment", head.range());
            continue;
        }
        if src(head).starts_with("///!") {
            out.add(
                "clippy::suspicious_doc_comments",
                "this is an outer doc comment and does not apply to the parent module or crate",
                head.range(),
            );
            continue;
        }
        let paragraph = lines.iter().take_while(|a| src(**a).trim() != "///").count();
        if let Some(last) = paragraph.checked_sub(1).and_then(|i| lines.get(i))
            && paragraph > 1
            && last.range().end - head.range().start > 200
            && let Some(next) = lines.get(1)
            && let Some(third) = lines.get(2)
            && src(head).ends_with('.')
        {
            out.add(
                "clippy::too_long_first_doc_paragraph",
                "first doc comment paragraph is too long",
                head.range().start..third.range().start,
            )
            .edit(head.range().end..next.range().start, MACHINE, "\n///\n");
        }
        let mut code = false;
        let mut list = false;
        for (i, &a) in lines.iter().enumerate() {
            let line = src(a).strip_prefix("/// ").unwrap_or_default();
            let end = a.range().end;
            let start = end - line.len();
            if line.starts_with("```") {
                code = !code;
                continue;
            }
            if code {
                if line.starts_with("fn main() {") {
                    out.add(
                        "clippy::needless_doctest_main",
                        "needless `fn main` in doctest",
                        start..start + 7,
                    );
                }
                if line == "#[test]" {
                    out.add(
                        "clippy::test_attr_in_doctest",
                        "unit tests in doctest are not executed",
                        start..end,
                    );
                }
                continue;
            }
            if line.starts_with("* ") {
                list = true;
                if let Some(pos) = line.find("]:")
                    && line.starts_with("* [")
                {
                    out.add(
                        "clippy::doc_nested_refdefs",
                        "link reference defined in list item",
                        start + 2..start + pos + 1,
                    )
                    .edit(start + pos + 1..start + pos + 1, REVIEW, "[]");
                    continue;
                }
            } else if list && !line.is_empty() {
                let spaces = line.len() - line.trim_start().len();
                if spaces == 0 {
                    out.add(
                        "clippy::doc_lazy_continuation",
                        "doc list item without indentation",
                        start..start,
                    )
                    .replace(REVIEW, "  ");
                }
                if spaces > 2 {
                    out.add(
                        "clippy::doc_overindented_list_items",
                        "doc list item overindented",
                        start..start + spaces,
                    )
                    .replace(REVIEW, "  ");
                }
            } else {
                list = false;
            }
            if line.ends_with("  ") {
                out.add(
                    "clippy::doc_comment_double_space_linebreaks",
                    "doc comment uses two spaces for a hard line break",
                    end - 2..end,
                )
                .replace(MACHINE, "\\");
            }
            if !line.is_empty()
                && !line.starts_with('#')
                && lines.get(i + 1).is_some_and(|n| src(*n) == "///")
                && !line.ends_with(['.', ':', '?', '!'])
            {
                out.add(
                    "clippy::doc_paragraphs_missing_punctuation",
                    "doc paragraphs should end with a terminal punctuation mark",
                    end..end,
                )
                .replace(REVIEW, ".");
            }
            links(line, start, item, out);
        }
        signature(item, out);
    }
}

fn signature(item: Node<'_>, out: &mut Output) {
    let (Some(vis), Some(body)) = (child(item, N::Visibility), child(item, N::Block)) else {
        return;
    };
    let start = vis.range().start;
    let span = start..start + slice(item, start..body.range().start).trim_end().len();
    let docs = slice(item, item.range().start..start);
    if child(item, N::Type).is_some_and(|t| src(t).starts_with("Result<")) && !docs.contains("# Errors") {
        out.add(
            "clippy::missing_errors_doc",
            "docs for function returning `Result` missing `# Errors` section",
            span.clone(),
        );
    }
    if !docs.contains("# Panics")
        && let Some(expr) = body
            .descendants()
            .find(|v| v.kind() == N::Expression && (src(*v).starts_with("assert!(") || src(*v).starts_with("panic!(")))
    {
        out.add(
            "clippy::missing_panics_doc",
            "docs for function which may panic missing `# Panics` section",
            span.clone(),
        )
        .also(expr.range());
    }
    match (word(item, "unsafe"), docs.contains("# Safety")) {
        (true, false) => {
            out.add(
                "clippy::missing_safety_doc",
                "unsafe function's docs are missing a `# Safety` section",
                span,
            );
        }
        (false, true) => {
            out.add(
                "clippy::unnecessary_safety_doc",
                "safe function's docs have unnecessary `# Safety` section",
                span,
            );
        }
        _ => {}
    }
}

fn links(line: &str, base: usize, item: Node<'_>, out: &mut Output) {
    if let Some(i) = line.find("['")
        && let Some(j) = line.find("']")
        && j > i
    {
        out.add(
            "clippy::doc_link_with_quotes",
            "possible intra-doc link using quotes instead of backticks",
            base + i + 1..base + j + 1,
        );
    }
    if let Some(i) = line.find("[^")
        && let Some(tail) = line.get(i..)
        && let Some((marker, _)) = tail.split_once(']')
        && !src(item).contains(&format!("{marker}]:"))
    {
        out.add(
            "clippy::doc_suspicious_footnotes",
            "looks like a footnote ref, but has no matching footnote",
            base + i..base + i + marker.len() + 1,
        );
    }
    if let Some(i) = line.find('[')
        && let Some((_, target)) = line.split_once("](")
    {
        if !target.contains(')') {
            out.add(
                "clippy::doc_broken_link",
                "possible broken doc link: broken across multiple lines",
                base + i..base + line.len(),
            );
            markdown(target, base + line.len() - target.len(), false, out);
            return;
        } else {
            if target.contains(")`")
                && let Some(j) = line.rfind('`')
                && j > i
                && let Some(text) = line.get(i..=j)
            {
                out.add(
                    "clippy::doc_link_code",
                    "code link adjacent to code text",
                    base + i..base + j + 1,
                )
                .replace(REVIEW, format!("<code>{}</code>", text.replace('`', "")));
            }
            return;
        }
    }
    markdown(line, base, false, out);
}

fn markdown(line: &str, base: usize, included: bool, out: &mut Output) {
    let mut offset = 0;
    for token in line.split_inclusive(char::is_whitespace) {
        let part = token.trim_end();
        let word = part.trim_matches(|c: char| matches!(c, '.' | ',' | ':' | '(' | ')' | ';' | '!'));
        let pos = base + offset + part.len() - part.trim_start_matches('(').len();
        offset += token.len();
        let span = pos..pos + word.len();
        let (hit, proposal) = if word.starts_with("https://") {
            (
                out.add(
                    "clippy::doc_markdown",
                    "you should put bare URLs between `<`/`>` or make a proper Markdown link",
                    span,
                ),
                format!("<{word}>"),
            )
        } else if !word.contains('`')
            && (word.contains('_') && !word.starts_with('_')
                || word.chars().filter(|c| c.is_uppercase()).count() > 1 && word.chars().any(char::is_lowercase))
        {
            (
                out.add(
                    "clippy::doc_markdown",
                    "item in documentation is missing backticks",
                    span,
                ),
                format!("`{word}`"),
            )
        } else {
            continue;
        };
        if included {
            hit.included = true;
        } else {
            hit.replace(MACHINE, proposal);
        }
    }
}
