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
    let hidden = hidden(root);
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
        let mut lines = Vec::new();
        for a in item.child_nodes().filter(|a| a.kind() == N::Attribute) {
            if src(a).starts_with("///") || src(a).starts_with("//!") {
                lines.push(a);
            } else if let Some((path, text)) = include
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
            && open(item, &hidden).is_some()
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
        let mut code = false;
        let mut list = false;
        let mut words = Words::new(lines.iter().map(|a| content(Some(a))), false);
        // Clippy reports paragraph ends first and hard line breaks last.
        let first = out.0.len();
        let mut late = Vec::new();
        for (i, &a) in lines.iter().enumerate() {
            let line = content(Some(&a));
            let end = a.range().end;
            let start = end - line.len();
            words.line(start, line, content(lines.get(i + 1)), out);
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
                let mut hit = Report::new(
                    "clippy::doc_comment_double_space_linebreaks",
                    "doc comment uses two spaces for a hard line break",
                    end - 2..end,
                );
                hit.replace(MACHINE, "\\");
                late.push(hit);
            }
            links(line, start, item, out);
        }
        words.line(0, "", "", out);
        out.0.splice(first..first, words.early);
        out.0.append(&mut late);
        signature(item, &hidden, out);
    }
}

fn content<'a>(line: Option<&Node<'a>>) -> &'a str {
    line.and_then(|a| src(*a).strip_prefix("/// ").or_else(|| src(*a).strip_prefix("//! ")))
        .unwrap_or_default()
}

fn signature(item: Node<'_>, hidden: &[Span], out: &mut Output) {
    let (Some(vis), Some(body)) = (open(item, hidden), child(item, N::Block)) else {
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
const VALID: &[&str] = &[
    "KiB",
    "MiB",
    "GiB",
    "TiB",
    "PiB",
    "EiB",
    "MHz",
    "GHz",
    "THz",
    "AccessKit",
    "CoAP",
    "CoreFoundation",
    "CoreGraphics",
    "CoreText",
    "DevOps",
    "Direct2D",
    "Direct3D",
    "DirectWrite",
    "DirectX",
    "ECMAScript",
    "GPLv2",
    "GPLv3",
    "GitHub",
    "GitLab",
    "IPv4",
    "IPv6",
    "InfiniBand",
    "RoCE",
    "ClojureScript",
    "CoffeeScript",
    "JavaScript",
    "PostScript",
    "PureScript",
    "TypeScript",
    "PowerPC",
    "PowerShell",
    "WebAssembly",
    "NaN",
    "NaNs",
    "OAuth",
    "GraphQL",
    "SQLite",
    "MySQL",
    "PostgreSQL",
    "MariaDB",
    "MongoDB",
    "OCaml",
    "OpenAL",
    "OpenDNS",
    "OpenGL",
    "OpenMP",
    "OpenSSH",
    "OpenSSL",
    "OpenStreetMap",
    "OpenTelemetry",
    "OpenType",
    "WebAuthn",
    "WebGL",
    "WebGL2",
    "WebGPU",
    "WebRTC",
    "WebSocket",
    "WebTransport",
    "WebP",
    "OpenExr",
    "YCbCr",
    "sRGB",
    "TensorFlow",
    "TrueType",
    "iOS",
    "macOS",
    "FreeBSD",
    "NetBSD",
    "OpenBSD",
    "NixOS",
    "TeX",
    "LaTeX",
    "BibTeX",
    "BibLaTeX",
    "MinGW",
    "CamelCase",
    "x86_64",
    "CommonMark",
    "IntelliJ",
];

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
    block: Option<Span>,
    pending: Vec<Report>,
    // The state of a paragraph outside a list, and its end without punctuation.
    heading: bool,
    prose: bool,
    missing: Option<Report>,
    early: Vec<Report>,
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
            block: None,
            pending: Vec::new(),
            heading: false,
            prose: false,
            missing: None,
            early: Vec::new(),
        }
    }

    // Supply each line in order with the line after it. A final empty line ends the last block.
    fn line(&mut self, base: usize, line: &str, next: &str, out: &mut Output) {
        const RULE: &str = "clippy::doc_markdown";
        let row =
            |l: &str| l.contains('|') && l.contains('-') && l.bytes().all(|b| matches!(b, b'|' | b'-' | b':' | b' '));
        let text = line.trim_start();
        let item = marker(text);
        let header = !self.table && row(next.trim());
        self.indented = line.starts_with("    ") && !self.list && (self.blank || self.indented);
        let fence = text.starts_with("```");
        if text.is_empty() || item || header || self.heading || fence || text.starts_with('#') || self.indented {
            let block = self.block.take();
            if self.span != 0 {
                self.pending.clear();
                if let Some(range) = block.clone() {
                    let mut hit = Report::new(RULE, "backticks are unbalanced", range);
                    hit.included = self.included;
                    self.pending.push(hit);
                }
            }
            // A table has no range of its own. Clippy reports its words only when a later paragraph ends.
            out.0.append(&mut self.pending);
            // Clippy accepts a paragraph that introduces a list or a code block.
            let follows = if text.is_empty() { next } else { line };
            let opens = follows.trim_start();
            if block.is_some() && !(marker(opens) || opens.starts_with("```") || follows.starts_with("    ")) {
                self.early.extend(self.missing.take());
            }
            (self.span, self.html, self.missing) = (0, false, None);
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
                    let close = match after.bytes().next() {
                        Some(b'(') => after.find(')'),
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
                .is_some_and(|(text, close)| text.contains(close));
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
        let mut offset = 0;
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
