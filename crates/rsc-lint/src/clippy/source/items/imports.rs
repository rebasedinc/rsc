//! A private single-component import can supply another import in the same module, in either order.

use super::{Change, Items, N, Passes, Range, SourceMatch, SyntaxNode, header, trivia};
use rsc_syntax::{Edition, SyntaxTree};
use std::collections::BTreeSet;

/// The rule for an unnecessary import of a single path component.
pub const SINGLE_COMPONENT_PATH_IMPORTS: &str = "clippy::single_component_path_imports";

/// Return candidate deletions for one complete, compiler-validated crate without external module inputs.
/// The host must match the action, source digest, rule, primary span and exact empty replacement before use.
/// Exclude ambiguous directives, references through other modules and deletions that can discard comments.
/// Each entry gives the shared start, primary end and edit end in original file bytes.
pub fn import_deletions(tree: &SyntaxTree<'_>) -> BTreeSet<(usize, usize, usize)> {
    let mut items = Items::default();
    if tree.diagnostics().is_empty() {
        items.index_imports(tree.root(), true);
    }
    items
        .singles
        .into_iter()
        .filter_map(|(start, ranges)| {
            let [(range, false)] = ranges.as_slice() else {
                return None;
            };
            (range.start == start && !tree.source()[range.clone()].contains(&b'/'))
                .then(|| (start, range.end, removal_end(tree.source(), range)))
        })
        .collect()
}

// Only an import that fills a line takes its line ending. The diagnostic ends at the semicolon.
fn removal_end(bytes: &[u8], range: &Range<usize>) -> usize {
    if range.start != 0 && bytes[range.start - 1] != b'\n' {
        return range.end;
    }
    range.end
        + match &bytes[range.end..] {
            [b'\r', b'\n', ..] => 2,
            [b'\n', ..] => 1,
            _ => 0,
        }
}

fn words(item: SyntaxNode<'_>, after: usize) -> Vec<Range<usize>> {
    item.tokens()
        .filter_map(|(kind, r)| (r.start >= after && !trivia(kind) && &item.source()[r.clone()] != b";").then_some(r))
        .collect()
}

fn name(text: &[u8]) -> &[u8] {
    text.strip_prefix(b"r#").unwrap_or(text)
}

// Check only module imports. The driver collects private self imports before it visits individual declarations.
fn module<'a>(owner: SyntaxNode<'a>, mut save_candidate: impl FnMut(&'a [u8], usize, Range<usize>, bool)) {
    let bytes = owner.source();
    let mut needed = BTreeSet::new();
    let mut candidates = Vec::new();
    let mut macros = BTreeSet::new();
    for item in owner.child_nodes().filter(|n| n.kind() == N::Item) {
        let (vis, keyword) = header(item);
        if &bytes[keyword.clone()] == b"macro_rules"
            && let Some((_, id)) = item
                .tokens()
                .filter(|(k, r)| r.start >= keyword.end && !trivia(*k))
                .nth(1)
        {
            macros.insert(name(&bytes[id]));
        }
        if &bytes[keyword.clone()] != b"use" || vis.is_some_and(|v| v.text() == b"pub") {
            continue;
        }
        let tokens = words(item, keyword.end);
        let start = vis.map_or(keyword.start, |v| v.range().start);
        // The driver excludes outer attributes from its deletion. They can become attached to the next item.
        let attributed = item.range().start != start;
        let mut save = |id: &Range<usize>, span| {
            let id = name(&bytes[id.clone()]);
            if !macros.contains(id) {
                candidates.push((id, start, span, attributed));
            }
        };
        match tokens.as_slice() {
            [id] => save(id, start..item.range().end),
            [a, _, _, id, ..] if &bytes[a.clone()] == b"self" => {
                needed.insert(name(&bytes[id.clone()]));
            }
            [a, inner @ .., b] if &bytes[a.clone()] == b"{" && &bytes[b.clone()] == b"}" => {
                let mut depth = 0usize;
                let mut segment = 0;
                for (i, r) in inner.iter().enumerate() {
                    match &bytes[r.clone()] {
                        b"{" => depth += 1,
                        b"}" => depth = depth.saturating_sub(1),
                        b"," if depth == 0 => {
                            if i == segment + 1 {
                                let id = &inner[segment];
                                save(id, id.clone());
                            }
                            segment = i + 1;
                        }
                        _ => {}
                    }
                }
                if let [id] = &inner[segment..] {
                    save(id, id.clone());
                }
            }
            _ => {}
        }
    }
    for (id, start, span, attributed) in candidates {
        if !needed.contains(id) {
            save_candidate(id, start, span, attributed);
        }
    }
}

impl Items {
    pub(in super::super) fn index_imports(&mut self, file: SyntaxNode<'_>, checking_edit: bool) {
        if file.edition() == Edition::E2015 || self.public {
            return;
        }
        let bytes = file.source();
        let mut pending = Vec::new();
        let mut paths = BTreeSet::new();
        let mut qualified = BTreeSet::new();
        let mut modules = Vec::new();
        let mut public_end = 0;
        for node in file.descendants_pruned(|kind| kind == N::Attribute) {
            let bounds = node.range();
            while modules.last().is_some_and(|end| *end <= bounds.start) {
                modules.pop();
            }
            let scope = modules.last().copied().unwrap_or_default();
            let item = (node.kind() == N::Item).then(|| header(node));
            let word = item.as_ref().map(|(_, keyword)| &bytes[keyword.clone()]);
            if checking_edit {
                match node.kind() {
                    N::Attribute => {
                        let path = node.child_nodes().find(|n| n.kind() == N::Path).map(|n| n.text());
                        if !matches!(
                            path,
                            Some(b"allow" | b"warn" | b"deny" | b"forbid" | b"expect" | b"doc")
                        ) {
                            return;
                        }
                    }
                    N::TokenTree | N::Error => return,
                    N::Item if word == Some(b"mod") && node.text().ends_with(b";") => return,
                    _ => {}
                }
            }
            match node.kind() {
                N::File | N::Item if node.kind() == N::File || word == Some(b"mod") => {
                    modules.push(bounds.end);
                    // This rule skips public modules and all their descendants, including private children.
                    if bounds.start >= public_end {
                        if item.is_some_and(|(vis, _)| vis.is_some_and(|v| v.text() == b"pub")) {
                            public_end = bounds.end;
                        } else {
                            module(node, |id, start, span, attr| {
                                pending.push((id, start, span, node.range(), attr))
                            });
                        }
                    }
                }
                N::Path if node.text().starts_with(b"self") => {
                    let mut tokens = node.tokens().filter(|(k, _)| !trivia(*k)).map(|(_, r)| &bytes[r]);
                    if tokens.next() == Some(b"self")
                        && tokens.next() == Some(b":")
                        && tokens.next() == Some(b":")
                        && let Some(id) = tokens.next()
                    {
                        paths.insert((name(id), node.range().start));
                    }
                }
                N::Item | N::Path if word == Some(b"use") || node.kind() == N::Path => {
                    // Only direct tokens can name the path. Attributes and visibility have their own nodes.
                    let mut local = false;
                    for element in node.children() {
                        if let rsc_syntax::Element::Token(kind, r) = element
                            && !trivia(kind)
                        {
                            let part = &bytes[r];
                            if checking_edit && matches!(part, b"crate" | b"super" | b"*") {
                                return;
                            }
                            local |= matches!(part, b"self" | b"crate" | b"super");
                            if local {
                                qualified.insert((scope, name(part)));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for (id, start, span, scope, attributed) in pending {
            let within = (id, scope.start)..(id, scope.end);
            if paths.range(within).next().is_none() {
                let review = attributed || qualified.contains(&(scope.end, id));
                self.singles.entry(start).or_default().push((span, review));
            }
        }
    }

    pub(super) fn imports<'a>(
        &mut self,
        item: SyntaxNode<'a>,
        start: usize,
        after: usize,
        run: &Passes,
        emit: &mut impl FnMut(SourceMatch<'a>),
    ) {
        let bytes = item.source();
        let span = start..item.range().end;
        if run.self_imports || run.renames {
            let tokens = words(item, after);
            if run.self_imports {
                self_imports(bytes, &span, &tokens, emit);
            }
            if run.renames {
                for w in tokens.windows(3) {
                    if &bytes[w[1].clone()] != b"as" {
                        continue;
                    }
                    let Ok(old) = str::from_utf8(name(&bytes[w[0].clone()])) else {
                        continue;
                    };
                    let Ok(new) = str::from_utf8(name(&bytes[w[2].clone()])) else {
                        continue;
                    };
                    let marked = |s: &str| s.contains("unsafe") || s.contains("Unsafe");
                    if marked(old) && new != "_" && !marked(new) {
                        emit(SourceMatch::new(
                            "clippy::unsafe_removed_from_name",
                            span.clone(),
                            format!("removed `unsafe` from the name of `{old}` in use as `{new}`"),
                        ));
                    }
                }
            }
        }
        if run.singles
            && let Some(ranges) = self.singles.remove(&start)
        {
            for (range, review) in ranges {
                let mut hit = SourceMatch::new(SINGLE_COMPONENT_PATH_IMPORTS, range, "this import is redundant");
                if hit.range != span {
                    hit = hit.advice("remove this import");
                } else if !review && !bytes[span.clone()].contains(&b'/') {
                    hit = hit.advice("remove it entirely");
                    hit.change = Change::Remove(start..removal_end(bytes, &span));
                }
                emit(hit);
            }
        }
    }
}

fn self_imports<'a>(
    bytes: &[u8],
    span: &Range<usize>,
    tokens: &[Range<usize>],
    emit: &mut impl FnMut(SourceMatch<'a>),
) {
    let text = |r: &Range<usize>| &bytes[r.clone()];
    let mut segment = 0;
    for (i, token) in tokens.iter().enumerate() {
        if matches!(text(token), b"," | b"{") {
            segment = i + 1;
            continue;
        }
        if i != segment || i < 4 || text(token) != b"self" || text(&tokens[i - 1]) != b"{" {
            continue;
        }
        let parent = &tokens[i - 4];
        let rest = &tokens[i + 1..];
        let (alias, tail) = match rest {
            [a, id, tail @ ..] if text(a) == b"as" => (Some(id), tail),
            _ => (None, rest),
        };
        let tail = match tail {
            [comma, tail @ ..] if text(comma) == b"," => tail,
            _ => tail,
        };
        let Some(close) = tail.first().filter(|r| text(r) == b"}") else {
            continue;
        };
        let first = tokens[..i - 4].iter().rposition(|r| matches!(text(r), b"{" | b","));
        let primary = first.map_or_else(|| span.clone(), |j| tokens[j + 1].start..close.end);
        let mut hit = SourceMatch::new(
            "clippy::unnecessary_self_imports",
            primary,
            "import ending with `::{self}`",
        );
        hit.note =
            Some("this will slightly change semantics; any non-module items at the same path will also be imported");
        let (from, replacement) = if let Some(alias) = alias {
            let (Ok(path), Ok(id)) = (str::from_utf8(text(parent)), str::from_utf8(text(alias))) else {
                continue;
            };
            (parent.start, format!("{path} as {id}"))
        } else {
            (parent.end, String::new())
        };
        if !bytes[from..close.end].contains(&b'/') {
            hit = hit.advice("consider omitting `::{self}`");
            hit.change = Change::Suggest(from..close.end, "MaybeIncorrect", replacement);
        }
        emit(hit);
    }
}
