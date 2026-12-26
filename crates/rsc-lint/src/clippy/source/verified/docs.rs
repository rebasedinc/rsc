use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, include: Option<(&str, &str)>, exports: Exports<'_>) {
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
    // Clippy checks the first paragraph of a free item only.
    let owners: Vec<_> = root
        .descendants()
        .filter(|n| n.kind() == N::Item && (word(*n, "impl") || word(*n, "trait")))
        .map(|n| n.range())
        .collect();
    for item in root
        .descendants()
        .filter(|n| matches!(n.kind(), N::File | N::Item | N::Field))
    {
        // The docs of a function also hold the inner docs of its body.
        let body = child(item, N::Block).filter(|_| function(item));
        let inner = body.into_iter().flat_map(|b| b.child_nodes());
        // A `cfg_attr` whose condition is false gives no docs.
        let off = |a: Node<'_>| {
            token(a, "cfg_attr").is_some() && exports.krate.facts.active(exports.file, &a.range()) == Some(false)
        };
        let attrs: Vec<_> = item
            .child_nodes()
            .chain(inner)
            .filter(|a| a.kind() == N::Attribute && !off(*a))
            .collect();
        // The pinned docs pass skips `#[doc(hidden)]` and docs that a macro other than `include_str!` gives. A module
        // has the attributes of its `mod` item and of its file.
        // An included file that the host did not supply hides the sections of the docs (radium).
        let unread = |a: Node<'_>| {
            src(a).starts_with("#[doc = include_str!(")
                && include.is_none_or(|(path, _)| src(a) != format!("#[doc = include_str!({path:?})]"))
        };
        let skipped = attrs
            .iter()
            .any(|a| doc_hidden(*a) || macro_doc(*a, root) || unread(*a))
            || item.kind() == N::File && exports.hidden(false);
        let mut lines = Vec::new();
        for &a in &attrs {
            if let Some(text) = src(a).strip_prefix("///").or_else(|| src(a).strip_prefix("//!")) {
                lines.push(DocLine::new(a, text, a.range().end, true));
            } else if src(a).starts_with("/*") {
                block_lines(a, &mut lines);
            } else if let Some(fence) = doc_fence(a) {
                // `cfg_attr(feature = "x", doc = "```")` and its `not(..)` twin open one block. The first one counts.
                if lines.last().is_none_or(|l| l.sugared) {
                    lines.push(DocLine::new(a, fence, a.range().end, false));
                }
            } else if !skipped
                && let Some((path, text)) = include
                && src(a) == format!("#[doc = include_str!({path:?})]")
            {
                let first = out.0.len();
                let mut words = Words::new(text.lines(), true);
                let (mut offset, mut rows) = (0, text.split_inclusive('\n').peekable());
                while let Some(row) = rows.next() {
                    words.line(offset, row.trim_end(), rows.peek().copied().unwrap_or_default(), out);
                    offset += row.len();
                }
                words.line(offset, "", "", out);
                out.0.splice(first..first, words.early);
            }
        }
        if let Some(head) = lines.first().filter(|head| src(head.node).starts_with("///!")) {
            out.add(
                "clippy::suspicious_doc_comments",
                "this is an outer doc comment and does not apply to the parent module or crate",
                head.node.range(),
            );
            continue;
        }
        if skipped {
            continue;
        }
        if let Some(range) = blank(&attrs).filter(|_| !elsewhere(item, exports)) {
            out.add("clippy::empty_docs", "empty doc comment", range);
            signature(item, root, exports, out);
            continue;
        }
        // An item without docs still needs its sections, as the driver reads every item.
        let Some(head) = lines.first().copied() else {
            signature(item, root, exports, out);
            continue;
        };
        // rustdoc removes the smallest indentation of the lines, as `unindent_doc_fragments` does, so `//!text`
        // keeps four spaces of `//!    code` as a code block. A raw `doc` attribute counts one space more.
        let mixed = lines.iter().any(|l| !l.sugared);
        let indent = lines
            .iter()
            .filter_map(|l| {
                let rest = l.text.trim_start_matches([' ', '\t']);
                (!rest.trim().is_empty()).then_some(l.text.len() - rest.len() + usize::from(mixed && !l.sugared))
            })
            .min()
            .unwrap_or(0);
        // The first paragraph of `///` lines. A block comment is never one: its node ends with `*/`.
        let (head, lines_of) = (head.node, |i: usize| lines.get(i).map(|l| l.node));
        let paragraph = lines.iter().take_while(|l| src(l.node).trim() != "///").count();
        if let Some(last) = paragraph.checked_sub(1).and_then(lines_of)
            && paragraph > 1
            && last.range().end - head.range().start > 200
            && let Some(next) = lines_of(1)
            && let Some(third) = lines_of(2)
            && src(head).ends_with('.')
            && open(item, exports).is_some()
            && !owners
                .iter()
                .any(|r| r.start < item.range().start && item.range().end < r.end)
        {
            out.add(
                "clippy::too_long_first_doc_paragraph",
                "first doc comment paragraph is too long",
                head.range().start..third.range().start,
            )
            .edit(head.range().end..next.range().start, MACHINE, "\n///\n");
        }
        // An open fenced code block: its tags and the start and text of each line.
        let mut code: Option<(Tags, Vec<(usize, &str)>)> = None;
        // The open list items, each the width from the text column of its parent to its own, and whether a paragraph
        // is open.
        let (mut items, mut open_paragraph) = (Vec::<usize>::new(), false);
        // Whether the open paragraph stands in one blockquote outside a list. A line without `>` continues it lazily.
        let mut quote = false;
        // The backtick run of a code span that an earlier line opened. Its line breaks are no soft breaks.
        let mut ticks = 0;
        // The end text of an open HTML block. An empty text waits for a blank line.
        let mut html: Option<&str> = None;
        let mut words = Words::new(lines.iter().map(|a| content(Some(a), indent)), false);
        // Clippy reports paragraph ends first and hard line breaks last.
        let first = out.0.len();
        let mut late = Vec::new();
        for (i, a) in lines.iter().enumerate() {
            let line = content(Some(a), indent);
            let end = a.end;
            let start = end - line.len();
            words.line(start, line, content(lines.get(i + 1), indent), out);
            let fence = line.trim_start_matches(' ');
            if fence.starts_with("```") || fence.starts_with("~~~") {
                match code.take() {
                    Some((tags, block)) => doctest(&tags, &block, out),
                    None => code = Some((Tags::read(fence.trim_start_matches(['`', '~'])), Vec::new())),
                }
                open_paragraph = false;
                continue;
            }
            if let Some((_, block)) = &mut code {
                block.push((start, line));
                continue;
            }
            if let Some(close) = html {
                if !close.is_empty() || !line.trim().is_empty() {
                    if !close.is_empty() && line.to_ascii_lowercase().contains(close) {
                        html = None;
                    }
                    continue;
                }
                html = None;
            }
            let rest = line.trim_start_matches(' ');
            let spaces = line.len() - rest.len();
            let depth: usize = items.iter().sum();
            // A list item interrupts a paragraph only with text and, when ordered, the number 1 (h2: `0. If`).
            let interrupt = open_paragraph && spaces >= depth;
            let mark = list_marker(rest)
                .filter(|_| !open_paragraph || spaces < depth + 4)
                .filter(|_| !interrupt || interrupts(rest));
            let opened = (spaces < depth + 4).then(|| html_start(rest, open_paragraph)).flatten();
            if rest.is_empty() {
                open_paragraph = false;
            } else if open_paragraph && mark.is_none() && opened.is_none() && !rest.starts_with(['#', '>']) {
                // A soft break inside a quote or a list item. The pinned rule counts the `>` markers first, then
                // compares the spaces with the open indents.
                if quote {
                    if ticks == 0 && !rest.starts_with('\t') {
                        out.add(
                            "clippy::doc_lazy_continuation",
                            "doc quote line without `>` marker",
                            start..start + spaces,
                        )
                        .replace(MACHINE, "> ");
                    }
                } else if ticks == 0 && spaces < depth && !rest.starts_with('\t') {
                    out.add(
                        "clippy::doc_lazy_continuation",
                        "doc list item without indentation",
                        start..start + spaces,
                    )
                    .edit(start + spaces..start + spaces, REVIEW, " ".repeat(depth - spaces));
                } else if ticks == 0 && spaces > depth && !items.is_empty() {
                    out.add(
                        "clippy::doc_overindented_list_items",
                        "doc list item overindented",
                        start..start + spaces,
                    )
                    .replace(REVIEW, " ".repeat(depth));
                }
            } else {
                ticks = 0;
                // A new block closes each item whose text column the line does not reach.
                while items.iter().sum::<usize>() > spaces {
                    items.pop();
                }
                if let Some(close) = opened {
                    // The block holds no text. Its end can stand on the same line, after the opening tag.
                    let closed =
                        !close.is_empty() && rest.to_ascii_lowercase().get(2..).is_some_and(|t| t.contains(close));
                    (html, open_paragraph) = ((!closed).then_some(close), false);
                    continue;
                }
                open_paragraph = !rest.starts_with(['#', '>']) && spaces < items.iter().sum::<usize>() + 4;
                // Only a plain paragraph in the quote. A nested quote, list, heading or code needs more markers.
                let inner = rest.strip_prefix('>').map(|t| t.strip_prefix(' ').unwrap_or(t));
                quote = items.is_empty()
                    && spaces < 4
                    && inner.is_some_and(|t| {
                        !t.starts_with([' ', '>', '#', '<', '|'])
                            && !t.starts_with("```")
                            && !t.starts_with("~~~")
                            && !t.trim().is_empty()
                            && list_marker(t).is_none()
                    });
                open_paragraph |= quote;
                if let Some(width) = mark {
                    // The item starts at its line inside the parent item, so its spaces before the marker count too.
                    items.push(spaces + width - items.iter().sum::<usize>());
                    open_paragraph = rest.len() > width;
                    if let Some(pos) = rest.get(width..).and_then(refdef).map(|pos| pos + width) {
                        let at = start + spaces + width;
                        out.add(
                            "clippy::doc_nested_refdefs",
                            "link reference defined in list item",
                            at..start + spaces + pos + 1,
                        )
                        .edit(start + spaces + pos + 1..start + spaces + pos + 1, REVIEW, "[]");
                        continue;
                    }
                }
            }
            ticks = if rest.is_empty() { 0 } else { code_span(ticks, rest) };
            // An unmatched run is literal text. The code span must close in the same paragraph.
            if ticks > 0
                && !lines
                    .get(i + 1..)
                    .unwrap_or_default()
                    .iter()
                    .map(|a| content(Some(a), indent))
                    .take_while(|l| !l.trim().is_empty())
                    .any(|l| runs(l).any(|run| run == ticks))
            {
                ticks = 0;
            }
            // A hard break needs text on both lines. A blank line or the end of a paragraph gives none.
            if line.ends_with("  ") && !rest.is_empty() && !content(lines.get(i + 1), indent).trim().is_empty() {
                let mut hit = Report::new(
                    "clippy::doc_comment_double_space_linebreaks",
                    "doc comment uses two spaces for a hard line break",
                    end - 2..end,
                );
                hit.replace(MACHINE, "\\");
                late.push(hit);
            }
            let defined = |label: &str| {
                let definition = format!("[^{label}]:");
                lines.iter().any(|l| l.text.trim_start().starts_with(&definition))
            };
            links(line, start, a.node, defined, out);
        }
        if let Some((tags, block)) = code.take() {
            doctest(&tags, &block, out);
        }
        words.line(0, "", "", out);
        out.0.splice(first..first, words.early);
        out.0.append(&mut late);
        signature(item, root, exports, out);
    }
}

/// The range of the docs of an item when they hold no text. The pinned `empty_docs` reads them as one text.
fn blank(attrs: &[Node<'_>]) -> Option<Span> {
    let mut range: Option<Span> = None;
    for &a in attrs {
        let mut lines = Vec::new();
        let part = if src(a).starts_with('#') {
            match (child(a, N::Path).map(src), child(a, N::Literal)) {
                (Some("doc"), Some(text)) => {
                    let text_of = src(text).trim_start_matches(['r', '#']).trim_end_matches('#');
                    lines.push(DocLine::new(a, text_of.trim_matches('"'), text.range().end, false));
                    text.range()
                }
                // A macro or a condition gives docs that this check does not read.
                (Some("doc"), None) if word(a, "=") => return None,
                (Some("cfg_attr"), _) if token(a, "doc").is_some() => return None,
                _ => continue,
            }
        } else {
            match src(a).strip_prefix("///").or_else(|| src(a).strip_prefix("//!")) {
                Some(text) => lines.push(DocLine::new(a, text, a.range().end, true)),
                None => block_lines(a, &mut lines),
            }
            a.range()
        };
        if lines.iter().any(|l| !l.text.trim().is_empty()) {
            return None;
        }
        range = Some(range.map_or(part.start, |r| r.start)..part.end);
    }
    range
}

/// Whether the other part of a module has docs: the file of a `mod m;` item, or the item of a file.
fn elsewhere(item: Node<'_>, exports: Exports<'_>) -> bool {
    let facts = exports.krate.facts;
    let documented = |n: Node<'_>| {
        n.child_nodes()
            .any(|a| a.kind() == N::Attribute && (!src(a).starts_with('#') || token(a, "doc").is_some()))
    };
    let root = |file: usize| facts.files().nth(file).map(|(_, t)| t.root());
    if item.kind() == N::File {
        return facts.declaration(exports.file).is_some_and(|(file, start)| {
            root(file).is_some_and(|r| nodes(r, N::Item).any(|m| m.range().start == start && documented(m)))
        });
    }
    word(item, "mod")
        && word(item, ";")
        && (0..facts.files().count())
            .filter(|f| facts.declaration(*f) == Some((exports.file, item.range().start)))
            .any(|f| root(f).is_some_and(documented))
}

/// A doc attribute whose value a macro gives, such as `#![doc = document_features!()]`. The pinned docs pass skips the
/// whole item, as the expansion is unknown. It reads `include_str!` and a macro of the crate, here one of the file.
fn macro_doc(a: Node<'_>, root: Node<'_>) -> bool {
    let value = src(a)
        .strip_prefix('#')
        .map(|t| t.trim_start_matches('!'))
        .and_then(|t| t.strip_prefix('['))
        .and_then(|t| t.trim_start().strip_prefix("doc"))
        .and_then(|t| t.trim_start().strip_prefix('='));
    let Some((name, _)) = value.and_then(|v| v.split_once('!')) else {
        return false;
    };
    let name = name.trim();
    let last = name.rsplit("::").next().unwrap_or(name);
    !last.is_empty()
        && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == ':')
        && last != "include_str"
        && !src(root).contains(&format!("macro_rules! {last}"))
}

/// Whether a list marker can interrupt a paragraph: a bullet or the number 1, with text after it.
fn interrupts(rest: &str) -> bool {
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let number = rest.get(..digits).unwrap_or_default();
    (digits == 0 || number.trim_start_matches('0') == "1")
        && rest.get(digits + 1..).is_some_and(|t| !t.trim().is_empty())
}

// The block tags of CommonMark HTML blocks of type 6.
const BLOCK_TAGS: &[&str] = &[
    "address",
    "article",
    "aside",
    "base",
    "basefont",
    "blockquote",
    "body",
    "caption",
    "center",
    "col",
    "colgroup",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "frame",
    "frameset",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hr",
    "html",
    "iframe",
    "legend",
    "li",
    "link",
    "main",
    "menu",
    "menuitem",
    "nav",
    "noframes",
    "ol",
    "optgroup",
    "option",
    "p",
    "param",
    "search",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "track",
    "ul",
];

/// The end of the HTML block that a line starts, as CommonMark reads it: the closing text of types 1 to 5, or an empty
/// text for a block that a blank line ends. A lone tag of another name (type 7) cannot interrupt a paragraph.
/// pulldown-cmark gives the block as HTML, so the doc rules read none of its lines (libc: `<!-- .. -->` in a list).
fn html_start(rest: &str, paragraph: bool) -> Option<&'static str> {
    let lower = rest.to_ascii_lowercase();
    let tag = lower.strip_prefix('<')?;
    let ends = |t: &str| t.is_empty() || t.starts_with([' ', '\t', '>']);
    for (open, close) in [
        ("pre", "</pre>"),
        ("script", "</script>"),
        ("style", "</style>"),
        ("textarea", "</textarea>"),
    ] {
        if tag.strip_prefix(open).is_some_and(ends) {
            return Some(close);
        }
    }
    match tag.as_bytes() {
        [b'!', b'-', b'-', ..] => return Some("-->"),
        [b'?', ..] => return Some("?>"),
        [b'!', b'[', ..] if tag.starts_with("![cdata[") => return Some("]]>"),
        [b'!', c, ..] if c.is_ascii_alphabetic() => return Some(">"),
        _ => {}
    }
    let named = tag.strip_prefix('/').unwrap_or(tag);
    let (name, after) = named.split_at(
        named
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
            .unwrap_or(named.len()),
    );
    let closes = ends(after) || after.starts_with("/>");
    if BLOCK_TAGS.contains(&name) && closes {
        return Some("");
    }
    let lone = rest.trim_end().ends_with('>') && !tag.contains('<');
    (!paragraph && closes && lone && name.starts_with(|c: char| c.is_ascii_alphabetic())).then_some("")
}

/// The tags of a fenced code block, read as rustdoc reads them. A block with no Rust tag after another tag is no Rust.
#[derive(Default)]
struct Tags {
    rust: bool,
    no_run: bool,
    ignore: bool,
    compile_fail: bool,
    test_harness: bool,
}

impl Tags {
    fn read(info: &str) -> Self {
        let mut tags = Self {
            rust: true,
            ..Self::default()
        };
        let (mut rust, mut other) = (false, false);
        for item in info.split([',', ' ', '\t']).map(str::trim) {
            match item {
                "" => {}
                "rust" => rust = true,
                "ignore" => (tags.ignore, rust) = (true, !other),
                "no_run" => (tags.no_run, rust) = (true, !other),
                "should_panic" => rust = !other,
                "compile_fail" => (tags.compile_fail, rust) = (true, !other || rust),
                "test_harness" => (tags.test_harness, rust) = (true, !other || rust),
                "standalone_crate" => rust = !other || rust,
                _ if item.starts_with("ignore-") => rust = true,
                _ if item.starts_with("edition") => {}
                _ => other = true,
            }
        }
        tags.rust &= rust || !other;
        tags
    }
}

/// The doctest rules of the pinned docs pass on one fenced block. A `fn main` that is the whole doctest is needless.
/// A `#[test]` never runs, and the first one stands for the block.
fn doctest(tags: &Tags, block: &[(usize, &str)], out: &mut Output) {
    if !tags.rust || tags.compile_fail || tags.ignore {
        return;
    }
    let text = block.iter().map(|(_, line)| *line).collect::<Vec<_>>().join("\n");
    // A text offset maps to the file through the start of its line.
    let file = |offset: usize| {
        let mut base = 0;
        for &(start, line) in block {
            if offset <= base + line.len() {
                return start + offset - base;
            }
            base += line.len() + 1;
        }
        0
    };
    let tokens: Vec<_> = rsc_syntax::lex(text.as_bytes(), rsc_syntax::Edition::E2021)
        .filter(|t| t.kind != Kind::Whitespace)
        .map(|t| (text.get(t.range.clone()).unwrap_or_default(), t.range, t.kind))
        .collect();
    let code: Vec<_> = tokens
        .iter()
        .filter(|t| !matches!(t.2, Kind::LineComment(_) | Kind::BlockComment(_)))
        .collect();
    let words: Vec<&str> = code.iter().map(|t| t.0).collect();
    if let ["fn", "main", "(", ")", rest @ ..] = words.as_slice() {
        let open = match rest {
            ["{", ..] => Some(5),
            ["-", ">", "(", ")", "{", ..] => Some(9),
            _ => None,
        };
        if let Some(open) = open {
            let mut depth = 1usize;
            let mut end = words.len();
            for (i, word) in words.iter().enumerate().skip(open) {
                match *word {
                    "{" => depth += 1,
                    "}" => depth -= 1,
                    _ => {}
                }
                if depth == 0 {
                    end = i + 1;
                    break;
                }
            }
            if end >= words.len() {
                out.add(
                    "clippy::needless_doctest_main",
                    "needless `fn main` in doctest",
                    file(code[0].1.start)..file(code[1].1.end),
                );
            }
        }
    }
    if tags.no_run || tags.test_harness {
        return;
    }
    // The pinned scan consumes each token that it compares, also on a mismatch, so a hidden `#` line right before
    // `#[test]` takes its `#` (config).
    if !text.contains("#[test]") {
        return;
    }
    let mut i = 0;
    while let Some(t) = tokens.get(i) {
        i += 1;
        if t.0 != "#" {
            continue;
        }
        let Some(n) = ["[", "test", "]"]
            .iter()
            .zip(i..)
            .position(|(w, k)| tokens.get(k).is_none_or(|x| x.0 != *w))
        else {
            out.add(
                "clippy::test_attr_in_doctest",
                "unit tests in doctest are not executed",
                file(t.1.start)..file(tokens.get(i + 2).map_or(t.1.end, |x| x.1.end)),
            );
            return;
        };
        i += n + 1;
    }
}

/// The position of `]` when an item starts with a link reference definition: `[label]: destination`, then at most a
/// quoted title. Markdown parses no other text as one, so the pinned rule sees no other text.
fn refdef(text: &str) -> Option<usize> {
    let close = text.strip_prefix('[')?.find("]:")? + 1;
    let label = text.get(1..close)?;
    let rest = text.get(close + 2..)?.trim();
    let (destination, title) = rest.split_once([' ', '\t']).unwrap_or((rest, ""));
    let title = title.trim();
    let quoted = title.len() >= 2
        && matches!(
            (title.chars().next(), title.chars().last()),
            (Some('"'), Some('"')) | (Some('\''), Some('\'')) | (Some('('), Some(')'))
        );
    (!label.trim().is_empty() && !label.contains('[') && !destination.is_empty() && (title.is_empty() || quoted))
        .then_some(close)
}

/// The width from a list marker to the text of its item: `*`, `-` or `+`, or one to nine digits with `.` or `)`,
/// then one to four spaces. An empty item and five spaces or more count as one space.
fn list_marker(rest: &str) -> Option<usize> {
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let mark = match rest.as_bytes().get(digits)? {
        b'*' | b'-' | b'+' if digits == 0 => 1,
        b'.' | b')' if (1..=9).contains(&digits) => digits + 1,
        _ => return None,
    };
    let text = rest.get(mark..)?.trim_start_matches(' ');
    match rest.len() - mark - text.len() {
        _ if text.is_empty() => Some(mark + 1),
        0 => None,
        spaces @ 1..=4 => Some(mark + spaces),
        _ => Some(mark + 1),
    }
}

/// The Markdown text of a doc line without the common indentation. A blank line keeps its spaces.
fn content<'a>(line: Option<&DocLine<'a>>, indent: usize) -> &'a str {
    line.and_then(|l| {
        if !l.sugared || l.text.trim().is_empty() {
            Some(l.text)
        } else {
            l.text.get(indent..)
        }
    })
    .unwrap_or_default()
}

/// One line of an item's docs: its attribute, its text without the comment marker, and the file offset where the text
/// ends. The text of a sugared line is a suffix of its source line, so it starts at `end - text.len()`. A raw `doc`
/// attribute is only a code fence here.
#[derive(Clone, Copy)]
struct DocLine<'a> {
    node: Node<'a>,
    text: &'a str,
    end: usize,
    sugared: bool,
}

impl<'a> DocLine<'a> {
    const fn new(node: Node<'a>, text: &'a str, end: usize, sugared: bool) -> Self {
        Self {
            node,
            text,
            end,
            sugared,
        }
    }
}

/// The lines of a block doc comment, as the pinned `beautify_doc_string` gives them to rustdoc. A comment with a line
/// break loses a first line of stars, a last line of stars, and the column of `*` that starts each other line, when
/// every line with text has it at the same place. A line break is `\n` or `\r\n`, as rustc reads both.
fn block_lines<'a>(a: Node<'a>, lines: &mut Vec<DocLine<'a>>) {
    let comment = src(a);
    let Some(body) = comment.get(3..comment.len().saturating_sub(2)) else {
        return;
    };
    let mut rows = Vec::new();
    let mut at = a.range().start + 3;
    for piece in body.split_inclusive('\n') {
        let row = piece
            .strip_suffix('\n')
            .map_or(piece, |r| r.strip_suffix('\r').unwrap_or(r));
        rows.push(DocLine::new(a, row, at + row.len(), true));
        at += piece.len();
    }
    if body.contains('\n') {
        let stars = |l: &DocLine<'_>| l.text.bytes().all(|b| b == b'*');
        if rows.first().is_some_and(stars) {
            rows.remove(0);
        }
        if rows.last().is_some_and(|l| !l.text.is_empty() && stars(l)) {
            rows.pop();
        }
        if let Some(prefix) = star_column(&rows) {
            for row in &mut rows {
                if let Some(rest) = row.text.strip_prefix(prefix) {
                    let star = rest == "*" || rest.starts_with("* ") || rest.starts_with("**");
                    row.text = if star { rest.get(1..).unwrap_or_default() } else { rest };
                }
            }
        }
    }
    lines.append(&mut rows);
}

/// The text before the column of `*` that starts each line of a block doc comment, as `get_horizontal_trim` finds it.
/// It skips a first line without a star and blank lines at both ends. Each other line holds only spaces and tabs
/// before its star, and a blank line must reach past the column.
fn star_column<'a>(rows: &[DocLine<'a>]) -> Option<&'a str> {
    let skip = rows.first().is_some_and(|l| !l.text.trim_start().starts_with('*'));
    let rows = rows.get(usize::from(skip)..)?;
    let first = rows.iter().position(|l| !l.text.trim().is_empty())?;
    let last = rows.iter().rposition(|l| !l.text.trim().is_empty())?;
    let rows = rows.get(first..=last)?;
    let mut column = None;
    for l in rows {
        for (j, c) in l.text.chars().enumerate() {
            if column.is_some_and(|i| j > i) || !matches!(c, '*' | ' ' | '\t') {
                return None;
            }
            if c == '*' {
                if *column.get_or_insert(j) != j {
                    return None;
                }
                break;
            }
        }
        if column.is_none_or(|i| i >= l.text.len()) {
            return None;
        }
    }
    rows.first()?.text.get(..column?)
}

/// The fence of a doc attribute that opens or closes a code block, such as `#![cfg_attr(feature = "x", doc = "```")]`.
/// The docs pass reads no other doc attribute.
fn doc_fence(a: Node<'_>) -> Option<&str> {
    let value = src(a)
        .strip_prefix('#')?
        .split_once("doc")?
        .1
        .trim_start()
        .strip_prefix('=')?;
    let value = value.trim_start().strip_prefix('"')?.split('"').next()?.trim_start();
    value.starts_with("```").then_some(value)
}

/// The pinned `missing_headers` checks an exported function with a body and an exported `unsafe trait`. It omits each
/// item inside a `#[doc(hidden)]` item or module. A heading names a section, such as `# Safety` or `# SAFETY`.
fn signature(item: Node<'_>, root: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    let trait_item = word(item, "trait");
    if !trait_item && !function(item) {
        return;
    }
    // A method of an exported trait is exported without a visibility of its own (git2, rawpointer).
    let member = || {
        function(item)
            && nodes(root, N::Item).any(|t| {
                word(t, "trait")
                    && t.range().start < item.range().start
                    && item.range().end <= t.range().end
                    && open(t, exports).is_some()
            })
    };
    let Some(start) = open(item, exports)
        .map(|vis| vis.range().start)
        .or_else(|| (trait_item || member()).then(|| declared(item).start))
    else {
        return;
    };
    let docs = slice(item, item.range().start..start);
    let inner: Vec<&str> = child(item, N::Block)
        .into_iter()
        .flat_map(|b| b.child_nodes().filter(|a| a.kind() == N::Attribute).map(src))
        .collect();
    let section = |names: &[&str]| {
        docs.lines().chain(inner.iter().flat_map(|a| a.lines())).any(|l| {
            let l = l.trim_start().trim_start_matches(['/', '!']).trim();
            l.starts_with('#') && names.contains(&l.trim_start_matches('#').trim())
        })
    };
    let safety = section(&["Safety", "SAFETY", "Implementation safety", "Implementation Safety"]);
    if trait_item {
        // The driver reports the trait up to its body, with its generics and bounds.
        let header = slice(item, start..item.range().end);
        if let Some(end) = header
            .find('{')
            .map(|at| header.get(..at).unwrap_or_default().trim_end().len())
            && word(item, "unsafe") != safety
        {
            let (rule, message) = if safety {
                (
                    "clippy::unnecessary_safety_doc",
                    "docs for safe trait have unnecessary `# Safety` section",
                )
            } else {
                (
                    "clippy::missing_safety_doc",
                    "docs for unsafe trait missing `# Safety` section",
                )
            };
            out.add(rule, message, start..start + end);
        }
        return;
    }
    // The span ends before the body, with a `where` clause. A declaration without a body is reported whole.
    let body = child(item, N::Block);
    let span = body.map_or_else(
        || start..item.range().end,
        |b| start..start + slice(item, start..b.range().start).trim_end().len(),
    );
    // A trait method gives the pinned rule no body to search for a panic. An `async fn` without a body returns a future,
    // not a `Result` (cipher, signature).
    let member = member();
    let errors = child(item, N::Type).is_some_and(|t| src(t).starts_with("Result<"))
        && !section(&["Errors"])
        && (body.is_some() || !word(item, "async"));
    let panics = if section(&["Panics"]) || member {
        None
    } else {
        body.and_then(|b| {
            b.descendants().find(|v| {
                v.kind() == N::Expression && (src(*v).starts_with("assert!(") || src(*v).starts_with("panic!("))
            })
        })
    };
    // The search for a hidden parent reads the whole file, so it runs only before a finding.
    if (!errors && panics.is_none() && word(item, "unsafe") == safety)
        || hidden_at(root, item.range().start)
        || exports.hidden(true)
    {
        return;
    }
    if errors {
        out.add(
            "clippy::missing_errors_doc",
            "docs for function returning `Result` missing `# Errors` section",
            span.clone(),
        );
    }
    if let Some(expr) = panics {
        out.add(
            "clippy::missing_panics_doc",
            "docs for function which may panic missing `# Panics` section",
            span.clone(),
        )
        .also(expr.range());
    }
    match (word(item, "unsafe"), safety) {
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

fn links(line: &str, base: usize, comment: Node<'_>, defined: impl Fn(&str) -> bool, out: &mut Output) {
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
    // The pinned rule reads a number in `[^..]` without a definition. A backslash or a code span makes it plain text.
    for (i, _) in line.match_indices("[^") {
        if let Some((label, after)) = line.get(i + 2..).and_then(|t| t.split_once(']'))
            && (1..64).contains(&label.len())
            && label.bytes().all(|b| b.is_ascii_digit())
            && !after.starts_with(':')
            && let Some(before) = line.get(..i)
            && !before.ends_with('\\')
            && before.matches('`').count() % 2 == 0
            && !defined(label)
        {
            let (open, close) = match (src(comment).starts_with("/*"), src(comment).get(2..3) == Some("!")) {
                (false, false) => ("\n///\n/// ", ""),
                (false, true) => ("\n//!\n//! ", ""),
                (true, false) => ("\n/** ", " */"),
                (true, true) => ("\n/*! ", " */"),
            };
            out.add(
                "clippy::doc_suspicious_footnotes",
                "looks like a footnote ref, but has no matching footnote",
                base + i..base + i + label.len() + 3,
            )
            .edit(
                end_of(comment),
                PLACEHOLDERS,
                format!("{open}[^{label}]: <!-- description -->{close}"),
            );
        }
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
        }
    }
}

// The default `doc-valid-idents` of the pinned Clippy.
const VALID: &[&str] = crate::clippy::config::DOC_VALID_IDENTS;

// The range of an item name or a bare URL in one word, as Clippy trims and classifies it.
fn term(token: &str) -> Option<(Span, bool)> {
    let trim = |c: char| !c.is_alphanumeric() && c != ':';
    let part = |r: Span| token.get(r).unwrap_or_default();
    let mut end = token.trim_end_matches(trim).len();
    if part(end..token.len()).starts_with("()") {
        end += 2;
    }
    let mut start = end - part(0..end).trim_start_matches(trim).len();
    // A single colon belongs to the sentence.
    if !part(start..end).starts_with("::") {
        start = end - part(start..end).trim_start_matches(':').len();
    }
    if !part(start..end).ends_with("::") {
        end = start + part(start..end).trim_end_matches(':').len();
    }
    while part(start..end).matches('(').count() > part(start..end).matches(')').count()
        && part(end..token.len()).starts_with(')')
    {
        end += 1;
    }
    let word = part(start..end);
    if word.chars().all(|c| c == ':') || VALID.contains(&word) {
        return None;
    }
    let url = word.split_once("://").is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    let upper = |s: &str| s.chars().all(|c| c.is_ascii_uppercase());
    // `IDs`, `DNSes` and `YAMLified` are forms of an acronym.
    let stem = word
        .strip_suffix("es")
        .filter(|p| upper(p) && p.ends_with(['S', 'X']))
        .or_else(|| word.strip_suffix("ified").filter(|p| upper(p)))
        .unwrap_or_else(|| word.strip_suffix('s').unwrap_or(word));
    let camel = !word.starts_with(|c: char| c.is_ascii_digit() || c.is_ascii_lowercase())
        && stem.chars().all(char::is_alphanumeric)
        && stem.chars().filter(|c| c.is_uppercase()).nth(1).is_some()
        && stem.chars().any(char::is_lowercase);
    let underscore = word.contains('_') && !word.contains("\\_");
    let item =
        !(underscore && word.contains('-')) && (underscore || camel || word.contains("::") || word.ends_with("()"));
    (url || item).then_some((start..end, url))
}

// Clippy checks each word outside code and link targets. A quote keeps only its bare URLs.
// It reports the whole block for an unpaired backtick.
struct Words<'a> {
    // Labels of link definitions with an external target.
    external: Vec<&'a str>,
    included: bool,
    fenced: bool,
    indented: bool,
    table: bool,
    list: bool,
    blank: bool,
    // The length of the open code span, and the state inside `<code>`.
    span: usize,
    html: bool,
    // The end text of an open HTML block, and whether a link destination continues on the next line.
    html_end: Option<&'static str>,
    dest: bool,
    block: Option<Span>,
    pending: Vec<Report>,
    // The state of a paragraph outside a list, and its end without punctuation.
    heading: bool,
    prose: bool,
    missing: Option<Report>,
    early: Vec<Report>,
    // The visible text of the earlier lines of the open block. An emphasis can open there (hyper).
    before: String,
}

fn marker(text: &str) -> bool {
    text.strip_prefix(['-', '*', '+'])
        .or_else(|| {
            let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
            rest.strip_prefix(['.', ')']).filter(|_| rest.len() < text.len())
        })
        .is_some_and(|rest| rest.starts_with(' '))
}

// A link definition can stand in a list item.
fn definition(line: &str) -> Option<(&str, &str)> {
    let text = line.trim_start();
    let text = text.strip_prefix(['-', '*', '+']).map_or(text, str::trim_start);
    text.strip_prefix('[')?.split_once("]:")
}

fn http(target: &str) -> bool {
    let target = target.trim_start().trim_start_matches('<');
    target.starts_with("http://") || target.starts_with("https://")
}

impl<'a> Words<'a> {
    fn new(lines: impl Iterator<Item = &'a str>, included: bool) -> Self {
        let external = lines
            .filter_map(|line| definition(line).filter(|(_, target)| http(target)))
            .map(|(label, _)| label)
            .collect();
        Self {
            external,
            included,
            fenced: false,
            indented: false,
            table: false,
            list: false,
            blank: true,
            span: 0,
            html: false,
            html_end: None,
            dest: false,
            block: None,
            pending: Vec::new(),
            heading: false,
            prose: false,
            missing: None,
            early: Vec::new(),
            before: String::new(),
        }
    }

    // Supply each line in order with the line after it. A final empty line ends the last block.
    fn line(&mut self, base: usize, line: &str, next: &str, out: &mut Output) {
        const RULE: &str = "clippy::doc_markdown";
        let row =
            |l: &str| l.contains('|') && l.contains('-') && l.bytes().all(|b| matches!(b, b'|' | b'-' | b':' | b' '));
        let text = line.trim_start();
        if let Some(end) = self.html_end {
            if !end.is_empty() || !text.is_empty() {
                if !end.is_empty() && line.to_ascii_lowercase().contains(end) {
                    self.html_end = None;
                }
                return;
            }
            self.html_end = None;
        }
        // Outside a list, a list item interrupts a paragraph only with text and, when ordered, the number 1.
        let item = marker(text) && (self.list || self.block.is_none() || self.table || interrupts(text));
        let header = !self.table && row(next.trim());
        self.indented = line.starts_with("    ") && !self.list && (self.blank || self.indented);
        let fence = text.starts_with("```");
        let opened = (!self.indented && !self.fenced)
            .then(|| html_start(text, self.block.is_some()))
            .flatten();
        if text.is_empty()
            || item
            || header
            || self.heading
            || fence
            || text.starts_with('#')
            || self.indented
            || opened.is_some()
        {
            let block = self.block.take();
            if self.span != 0 {
                self.pending.clear();
                if let Some(range) = block.clone() {
                    let mut hit = Report::new(RULE, "backticks are unbalanced", range);
                    hit.included = self.included;
                    self.pending.push(hit);
                }
            }
            // A table has no range of its own. Clippy reports its words only when a later paragraph, heading or item
            // ends, so the end of a table or of the comment keeps them back (bindgen).
            if block.is_some() {
                out.0.append(&mut self.pending);
            }
            // Clippy accepts a paragraph that introduces a list or a code block.
            let follows = if text.is_empty() { next } else { line };
            let opens = follows.trim_start();
            if block.is_some() && !(marker(opens) || opens.starts_with("```") || follows.starts_with("    ")) {
                self.early.extend(self.missing.take());
            }
            (self.span, self.html, self.missing, self.dest) = (0, false, None, false);
            self.before.clear();
        }
        if let Some(end) = opened {
            let closed = !end.is_empty() && text.to_ascii_lowercase().get(2..).is_some_and(|t| t.contains(end));
            (self.html_end, self.blank, self.heading) = ((!closed).then_some(end), false, false);
            return;
        }
        self.heading = text.starts_with('#');
        self.fenced ^= fence;
        self.table = !text.is_empty() && (self.table || header);
        self.list = item || self.list && (text.is_empty() || line.starts_with(' ') || !self.blank);
        self.blank = text.is_empty();
        if self.blank || self.fenced || fence || self.indented || definition(line).is_some() {
            return;
        }
        if !self.table {
            if self.block.is_none() {
                self.prose = !(item || self.heading || self.list);
            }
            let start = self.block.as_ref().map_or(base + line.len() - text.len(), |r| r.start);
            self.block = Some(start..base + line.trim_end().len());
        }
        let bytes = line.as_bytes();
        let mut mask = bytes.to_vec();
        let mut quoted = vec![text.starts_with('>'); bytes.len()];
        // The end of the last hidden range, and whether it is an HTML tag or an image.
        let mut hidden = (0, false);
        let mut at = 0;
        // A link destination that an earlier line opened ends at its closing parenthesis (heapless: `](` at a line end).
        if self.dest {
            let close = destination(line, 1);
            self.dest = close.is_none();
            let end = close.map_or(line.len(), |end| end + 1);
            if let Some(bytes) = mask.get_mut(..end) {
                bytes.fill(b' ');
            }
            at = end;
        }
        while let Some(&b) = bytes.get(at) {
            let rest = line.get(at..).unwrap_or_default();
            if let Some(q) = quoted.get_mut(at) {
                *q |= self.html;
            }
            let mut hide = at..at;
            let mut quiet = false;
            match b {
                b'`' => {
                    hide.end += rest.len() - rest.trim_start_matches('`').len();
                    self.span = match self.span {
                        0 => hide.len(),
                        open if open == hide.len() => 0,
                        open => open,
                    };
                }
                _ if self.span != 0 => hide.end += 1,
                b'\\' => at += 1,
                b'<' if rest
                    .get(1..)
                    .is_some_and(|t| t.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/')) =>
                {
                    if let Some(end) = rest.find('>') {
                        self.html = rest.starts_with("<code") || self.html && !rest.starts_with("</code");
                        hide.end += end + 1;
                        // `<https://example.com>` is a link.
                        quiet = !rest.get(..end).is_some_and(|tag| tag.contains("://"));
                    }
                }
                b']' => {
                    let name = line.get(..at).and_then(|s| s.rfind('[')).map(|open| open + 1..at);
                    let after = rest.get(1..).unwrap_or_default();
                    // A destination can hold balanced parentheses (criterion: `Bootstrapping_(statistics)`). It can
                    // also start on the next line, or end there with `)`, as one token (heapless). Else the text is
                    // no link, and its words count.
                    let close = match after.bytes().next() {
                        Some(b'(') => destination(after, 0).or_else(|| {
                            let open = after.get(1..).unwrap_or_default().trim();
                            let next = next.trim();
                            let token = |t: &str| !t.trim().contains(char::is_whitespace);
                            self.dest = if open.is_empty() {
                                token(next.split(')').next().unwrap_or_default())
                            } else {
                                token(open) && next.starts_with(')')
                            };
                            self.dest.then(|| after.len().saturating_sub(1))
                        }),
                        Some(b'[') => after.find(']'),
                        _ => None,
                    };
                    let target = close.and_then(|end| after.get(1..end)).filter(|t| !t.trim().is_empty());
                    let label = target.or_else(|| name.clone().and_then(|r| line.get(r)));
                    // The brackets end a word. Clippy leaves the text of a link to an external page.
                    let skip = label.is_some_and(|l| http(l) || self.external.contains(&l));
                    quiet = name
                        .as_ref()
                        .is_some_and(|r| line.get(..r.start - 1).is_some_and(|s| s.ends_with('!')));
                    if let Some(text) = name.and_then(|r| mask.get_mut(r.start - 1..if skip { r.end } else { r.start }))
                    {
                        text.fill(b' ');
                    }
                    hide = at..at + 1 + close.map_or(0, |end| end + 1);
                }
                _ => {}
            }
            if let Some(bytes) = mask.get_mut(hide.clone()).filter(|bytes| !bytes.is_empty()) {
                bytes.fill(b' ');
                hidden = (hide.end, quiet);
            }
            at = hide.end.max(at + 1);
        }
        let Ok(visible) = str::from_utf8(&mask) else { return };
        // A line of `-` or `=` makes the lines above it a heading.
        self.prose &= !(text.bytes().all(|b| b == b'-') || text.bytes().all(|b| b == b'='));
        self.missing = None;
        if self.prose && !self.table {
            // The mark belongs before the end of an emphasis. A delimiter without an opening one is text.
            let (full, open) = (
                line.trim_end().len(),
                line.trim_end().trim_end_matches(['*', '_', '~']).len(),
            );
            let paired = visible
                .get(..open)
                .zip(visible.get(open..full))
                .is_some_and(|(text, close)| text.contains(close) || self.before.contains(close));
            let end = if paired { open } else { full };
            let tail = line.get(..end).unwrap_or_default();
            let done = |s: &str| s.ends_with(['.', '?', '!', '…', ':']);
            // A code span or a link can take the mark. Clippy proposes no mark after a parenthesis or a quotation mark.
            let fixable = match hidden {
                (at, quiet) if at == end && self.span == 0 => (!quiet).then_some(true),
                _ if done(tail) || tail.strip_suffix([')', '"']).is_some_and(done) => None,
                _ => Some(!tail.ends_with([')', '"'])),
            };
            self.missing = fixable.map(|fixable| {
                let mut hit = Report::new(
                    "clippy::doc_paragraphs_missing_punctuation",
                    "doc paragraphs should end with a terminal punctuation mark",
                    base + end..base + end,
                );
                hit.included = self.included;
                if fixable && !self.included {
                    hit.replace(REVIEW, ".");
                }
                hit
            });
        }
        self.before.push_str(visible);
        self.before.push(' ');
        let mut offset = 0;
        let visible = delimiters(line, visible);
        for token in visible.split_inclusive(|c: char| c.is_whitespace() || c == '\'') {
            let start = offset;
            offset += token.len();
            let Some((range, url)) = term(token.trim_end_matches(|c: char| c.is_whitespace() || c == '\'')) else {
                continue;
            };
            let range = start + range.start..start + range.end;
            if !url && quoted.get(range.start).is_some_and(|q| *q) {
                continue;
            }
            let word = line.get(range.clone()).unwrap_or_default();
            let (message, proposal) = if url {
                (
                    "you should put bare URLs between `<`/`>` or make a proper Markdown link",
                    format!("<{word}>"),
                )
            } else {
                ("item in documentation is missing backticks", format!("`{word}`"))
            };
            let mut hit = Report::new(RULE, message, base + range.start..base + range.end);
            if self.included {
                hit.included = true;
            } else {
                hit.replace(MACHINE, proposal);
            }
            self.pending.push(hit);
        }
    }
}

/// The `)` that closes a link destination, after `depth` open parentheses, balanced pairs and escapes.
fn destination(text: &str, mut depth: usize) -> Option<usize> {
    let mut escaped = false;
    for (i, b) in text.bytes().enumerate() {
        match b {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// The visible text with each `_`, `*` or `~` run that can open or close emphasis replaced by spaces. pulldown-cmark
/// ends a text event at such a run, so the pinned rule reads `1_+` as `1` and `+`, but `foo_bar` as one word.
fn delimiters(line: &str, visible: &str) -> String {
    let mut out = visible.as_bytes().to_vec();
    let bytes = line.as_bytes();
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let run = bytes
            .get(i..)
            .unwrap_or_default()
            .iter()
            .take_while(|&&c| c == b)
            .count()
            .max(1);
        let prev = line.get(..i).and_then(|t| t.chars().next_back());
        if matches!(b, b'_' | b'*' | b'~') && prev != Some('\\') && (b != b'~' || run <= 2) {
            let next = line.get(i + run..).and_then(|t| t.chars().next());
            let space = |c: Option<char>| c.is_none_or(char::is_whitespace);
            let mark = |c: Option<char>| c.is_some_and(|c| !c.is_alphanumeric() && !c.is_whitespace());
            let left = !space(next) && (!mark(next) || space(prev) || mark(prev));
            let right = !space(prev) && (!mark(prev) || space(next) || mark(next));
            let (open, close) = if b == b'_' {
                (left && (!right || mark(prev)), right && (!left || mark(next)))
            } else {
                (left, right)
            };
            if (open || close)
                && let Some(span) = out.get_mut(i..i + run)
            {
                span.fill(b' ');
            }
        }
        i += run;
    }
    String::from_utf8(out).unwrap_or_else(|_| visible.to_owned())
}

// The open backtick run after a line: a run opens a code span, and a run of the same length closes it.
fn code_span(open: usize, line: &str) -> usize {
    runs(line).fold(open, |open, run| {
        if open == 0 {
            run
        } else if open == run {
            0
        } else {
            open
        }
    })
}

// The lengths of the backtick runs of a line.
fn runs(line: &str) -> impl Iterator<Item = usize> {
    line.split(|c| c != '`').map(str::len).filter(|n| *n > 0)
}
