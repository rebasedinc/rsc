//! The pinned `empty_line_after` pass: the empty lines between an attribute and the next attribute or its item.

use super::*;
use crate::attribute::Meta;

/// The attributes that have no effect inside a module or a crate.
const OUTER: [&str; 24] = [
    "automatically_derived",
    "cold",
    "export_name",
    "ignore",
    "inline",
    "instruction_set",
    "link_name",
    "link_ordinal",
    "link_section",
    "macro_export",
    "must_use",
    "no_link",
    "no_mangle",
    "non_exhaustive",
    "panic_handler",
    "path",
    "proc_macro",
    "proc_macro_attribute",
    "proc_macro_derive",
    "repr",
    "should_panic",
    "target_feature",
    "track_caller",
    "used",
];

/// The empty lines after an attribute, with each attribute since the last such lines.
#[derive(Default)]
struct Gap<'a> {
    before: Vec<Node<'a>>,
    /// Each run of empty lines, from the end of the line above it.
    runs: Vec<Span>,
    lines: Vec<Span>,
    commented: bool,
    /// A `///` comment follows.
    documented: bool,
}

pub(super) const ROWS: &[Row] = &[Row(
    "empty_line_after_doc_comments empty_line_after_outer_attr",
    Check::Node(
        &[
            Form::Fn,
            Form::Const,
            Form::Static,
            Form::Struct,
            Form::Enum,
            Form::Union,
            Form::Trait,
            Form::Impl,
            Form::Mod,
            Form::Use,
            Form::Alias,
            Form::ExternCrate,
            Form::ExternBlock,
            Form::MacroRules,
        ],
        run,
    ),
)];

// The pass reads no item of an `extern` block. It runs after the expansion, which removes each macro call.
fn run<'a>(cx: &Cx<'a>, item: Node<'a>, out: &mut Output) {
    if !item.child_nodes().any(|n| n.kind() == N::Attribute) || cx.parents(item).any(|p| form(p) == Form::ExternBlock) {
        return;
    }
    // The first item of a module or a file that `cfg` keeps.
    let kept = |i: &Node<'_>| cx.krate.facts.active(cx.file, &i.range()) != Some(false);
    let leading = cx
        .parents(item)
        .find(|p| matches!(p.kind(), N::Item | N::File))
        .filter(|p| matches!(form(*p), Form::Mod | Form::File))
        .and_then(|p| items(p).find(kept));
    let leading = leading.is_some_and(|i| i.range() == item.range());
    let (mut gaps, mut gap) = (Vec::new(), Gap::default());
    // Whether only white space and comments follow the last attribute.
    let mut plain = true;
    let mut test = false;
    for part in item.children() {
        let next = match part {
            Element::Token(Kind::Whitespace, r) => {
                let end = |at: usize| at - usize::from(slice(item, r.start..at).ends_with('\r'));
                let breaks: Vec<_> = slice(item, r.clone())
                    .match_indices('\n')
                    .map(|(i, _)| r.start + i)
                    .collect();
                gap.lines.extend(breaks.windows(2).map(|w| w[0] + 1..end(w[1])));
                if let [first, .., last] = breaks[..] {
                    gap.runs.push(end(first)..end(last));
                }
                continue;
            }
            Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) => {
                gap.commented = true;
                continue;
            }
            Element::Node(n) if n.kind() == N::Attribute => Some(n),
            _ => None,
        };
        let path = next.and_then(path);
        if path.is_some_and(|p| test || taken(p, item, cx)) {
            plain = false;
            continue;
        }
        test |= path == Some("test");
        if plain && !gap.runs.is_empty() {
            gap.documented = next.is_some_and(|n| src(n).starts_with("//"));
            gaps.push(std::mem::take(&mut gap));
        }
        let Some(n) = next else { break };
        gap = Gap {
            before: gap.before,
            ..Gap::default()
        };
        gap.before.push(n);
        // An active `cfg_attr` stays, and its attributes follow it. Their ranges lie in it.
        plain = path != Some("cfg_attr") || cx.krate.facts.active(cx.file, &n.range()) == Some(false);
    }
    let end = gaps.last().and_then(|g| g.runs.last()).map(|r| r.end);
    let (Some(end), Some(owner)) = (end, gaps.first().and_then(|g| g.before.last())) else {
        return;
    };
    let doc = src(*owner).starts_with('/');
    let mut choices: Vec<Vec<_>> = vec![
        gaps.iter()
            .flat_map(|g| &g.runs)
            .map(|r| (r.clone(), String::new()))
            .collect(),
    ];
    let before = gaps.iter().flat_map(|g| &g.before).copied();
    if doc && gaps.iter().any(|g| g.commented) {
        // The comment can hold old code that the documentation describes.
        choices.push(before.flat_map(disabled).collect());
    } else if leading {
        choices.push(before.filter_map(inside).collect());
    }
    if src(*owner).starts_with("//") && gaps.iter().all(|g| !g.commented && g.documented) {
        let text = format!("{}///", indent(*owner));
        choices.push(
            gaps.iter()
                .flat_map(|g| &g.lines)
                .map(|r| (r.clone(), text.clone()))
                .collect(),
        );
    }
    choices.retain(|c| !c.is_empty());
    let several = gaps.iter().map(|g| g.lines.len()).sum::<usize>() > 1;
    let (rule, kind) = if doc {
        ("clippy::empty_line_after_doc_comments", "doc comment")
    } else {
        ("clippy::empty_line_after_outer_attr", "outer attribute")
    };
    let lines = if several { "lines" } else { "line" };
    out.add(rule, format!("empty {lines} after {kind}"), owner.range().start..end)
        .choices(REVIEW, choices);
}

/// The path of an attribute, such as `rustfmt::skip`. A doc comment has none.
pub(super) fn path(attribute: Node<'_>) -> Option<&str> {
    str::from_utf8(Meta::cast(attribute, attribute.source())?.name).ok()
}

/// An attribute macro can change the signature, including whether the function is const.
pub(super) fn rewritten(item: Node<'_>) -> bool {
    nodes(item, N::Attribute).filter_map(path).any(external)
}

fn external(path: &str) -> bool {
    path.contains("::")
        && !["clippy::", "diagnostic::", "rustfmt::"]
            .iter()
            .any(|t| path.starts_with(t))
}

// Whether a macro takes the attribute away from the item. Its text then stands between the attributes that stay.
fn taken(path: &str, item: Node<'_>, cx: &Cx<'_>) -> bool {
    use rsc_resolve::Named;
    let named = || cx.krate.facts.named(cx.file, item.range().start, &[path], false);
    matches!(path, "derive" | "global_allocator")
        || external(path)
        || matches!(named(), Some(Named::Foreign(whole)) if whole.contains("::"))
}

// The edits that turn an attribute into a comment.
fn disabled(n: Node<'_>) -> Vec<(Span, String)> {
    let r = n.range();
    match src(n) {
        text if text.starts_with("/*") => vec![(r.start + 1..r.start + 2, String::new())],
        text if text.starts_with('#') && text.contains('\n') => {
            vec![(r.start..r.start, "/* ".into()), (r.end..r.end, " */".into())]
        }
        _ => vec![(r.start..r.start, "// ".into())],
    }
}

// The edit that turns an attribute into one of the module around the item.
fn inside(n: Node<'_>) -> Option<(Span, String)> {
    let start = n.range().start;
    if src(n).starts_with('/') {
        return Some((start + 2..start + 3, "!".into()));
    }
    let name = n
        .tokens()
        .find(|(k, _)| matches!(k, Kind::Ident | Kind::RawIdent))
        .map(|(_, r)| slice(n, r));
    (!name.is_some_and(|w| OUTER.contains(&w))).then(|| (start + 1..start + 1, "!".into()))
}
