//! Compare attributes on one active owner. Keep the first occurrence of each lint in its own level.

use super::{
    AttributeChecks, DUPLICATE, Hits, IGNORE, IMPORT, INLINE, MIXED, Meta, PACKED, PANIC, RESTRICTION, SourceMatch,
    arguments::{Argument, arguments},
    deprecated, proposal,
};
use crate::attribute::trivia;
use rsc_syntax::{Element, NodeKind as N, SyntaxNode};
use std::collections::BTreeMap;

pub(super) fn level(name: &[u8]) -> bool {
    matches!(name, b"allow" | b"expect" | b"warn" | b"deny" | b"forbid")
}

pub(super) fn check<'a>(
    checks: &AttributeChecks,
    owner: SyntaxNode<'a>,
    attrs: &[Meta<'a>],
    rust: (u16, u16),
    hits: &mut Hits<'a>,
) {
    let src = owner.source();
    let mut seen = BTreeMap::new();
    let mut packed = None;
    let mut qualified = false;
    let mut inline = None;
    let mut words = owner.children().filter_map(|e| match e {
        Element::Token(kind, r) if !trivia(kind) => Some(&src[r]),
        _ => None,
    });
    let item = owner.kind() == N::Item;
    let separate = matches!(owner.kind(), N::Aggregate | N::Expression | N::Postfix | N::Binary);
    let keyword = if item && (checks.import || checks.packed) {
        words.next()
    } else {
        None
    };
    let macro_use = attrs.iter().any(|a| a.name == b"macro_use");
    let mut import =
        checks.import && (keyword == Some(b"use") || keyword == Some(b"extern") && words.next() == Some(b"crate"));
    for &meta in attrs {
        match meta.name {
            b"deprecated" => deprecated::check(checks, meta, src, &mut hits.early),
            b"ignore" if checks.ignore && meta.body.is_none() => {
                hits.early.push(
                    SourceMatch::new(IGNORE, meta.range(), "`#[ignore]` without reason")
                        .advice("add a reason with `= \"..\"`"),
                );
            }
            b"should_panic" if checks.panic && meta.body.is_none() => {
                let hit = SourceMatch::new(PANIC, meta.range(), "#[should_panic] attribute without a reason")
                    .advice("consider specifying the expected panic");
                hits.early.push(proposal(
                    hit,
                    "HasPlaceholders",
                    "#[should_panic(expected = /* panic message */)]",
                ));
            }
            b"inline" if checks.inline && item => {
                if let Some(list) = meta.body
                    && arguments(list).any(|arg| arg.name == b"always")
                {
                    inline = Some(meta.range());
                }
            }
            b"repr" if checks.packed && item && matches!(keyword, Some(b"struct" | b"union")) => {
                if let Some(list) = meta.body {
                    for arg in arguments(list) {
                        match arg.name {
                            b"packed" => packed = Some(arg.range),
                            b"C" | b"Rust" => qualified = true,
                            _ => {}
                        }
                    }
                }
            }
            name if level(name) && (checks.duplicate || checks.restriction || import) => {
                let Some(list) = meta.body else { continue };
                let mut useless = import && !meta.conditional && !meta.inner;
                let mut target = false;
                for arg in arguments(list) {
                    if !arg.bare() {
                        if arg.name != b"reason" {
                            useless = false
                        }
                        continue;
                    }
                    target = true;
                    if useless && !irrelevant(&arg, keyword == Some(b"use"), macro_use) {
                        useless = false
                    }
                    if checks.restriction
                        && name != b"allow"
                        && arg.tool == Some(b"clippy")
                        && arg.name == b"restriction"
                    {
                        hits.early.push(
                            SourceMatch::new(
                                RESTRICTION,
                                arg.range.clone(),
                                "`clippy::restriction` is not meant to be enabled as a group",
                            )
                            .advice("enable the restriction lints you need individually"),
                        );
                    }
                    // Clippy compares the attributes of one field, arm or item. An expression owner holds those of
                    // several fields (pyo3), and the condition of a `cfg_attr` is not evaluated here (memchr).
                    if checks.duplicate && !meta.conditional && !separate {
                        let first = seen
                            .entry((name, arg.tool, arg.name))
                            .or_insert_with(|| arg.range.clone());
                        if first.start != arg.range.start {
                            let mut hit = SourceMatch::new(DUPLICATE, arg.range, "duplicated attribute")
                                .advice("remove this attribute");
                            hit.related = Some((first.clone(), "first defined here".into()));
                            hit.site = owner.range().start;
                            hits.early.push(hit);
                        }
                    }
                }
                // A useful lint on this import stops the driver's search through later directives.
                if !useless && target {
                    import = false;
                }
                if useless
                    && target
                    && let Ok(text) = str::from_utf8(&src[meta.range()])
                    && let Some(body) = text.strip_prefix('#')
                {
                    let mut hit = SourceMatch::new(IMPORT, meta.range(), "useless lint attribute")
                        .advice("if you just forgot a `!`, use");
                    hit.site = owner.range().start;
                    hits.early.push(proposal(hit, "MaybeIncorrect", format!("#!{body}")));
                }
            }
            _ => {}
        }
    }
    if checks.mixed
        && item
        && let Some(last) = attrs.iter().rfind(|a| a.inner)
    {
        let outer: std::collections::BTreeSet<_> = attrs.iter().filter(|a| !a.inner).map(|a| a.name).collect();
        if attrs.iter().any(|a| a.inner && outer.contains(a.name)) {
            hits.early.push(SourceMatch::new(
                MIXED,
                owner.range().start..last.range().end,
                "item has both inner and outer attributes",
            ));
        }
    }
    // `#[repr(Rust)]` is stable since Rust 1.74. Before, the driver reports nothing (aho-corasick declares 1.60).
    if let Some(label) = packed
        && !qualified
        && rust >= (1, 74)
    {
        let start = owner.children().find_map(|e| match e {
            Element::Node(n) if n.kind() != N::Attribute => Some(n.range().start),
            Element::Token(k, r) if !trivia(k) => Some(r.start),
            _ => None,
        });
        if let Some(start) = start {
            let mut hit = SourceMatch::new(
                PACKED,
                start..owner.range().end,
                "item uses `packed` representation without ABI-qualification",
            )
            .advice("qualify the desired ABI explicitly via `#[repr(C, packed)]` or `#[repr(Rust, packed)]`");
            hit.related = Some((label, "`packed` representation set here".into()));
            hits.late.push(hit);
        }
    }
    if let Some(range) = inline
        && let Some(name) = function(owner)
    {
        hits.late.push(SourceMatch::new(
            INLINE,
            range,
            format!("you have declared `#[inline(always)]` on `{name}`. This is usually a bad idea"),
        ));
    }
}

// Limit the comparison to known irrelevant selectors. Some groups can affect the import itself.
fn irrelevant(arg: &Argument<'_>, use_item: bool, macro_use: bool) -> bool {
    match arg.tool {
        Some(b"clippy") => matches!(arg.name, b"unwrap_used" | b"expect_used" | b"pedantic" | b"all"),
        None => {
            matches!(arg.name, b"unused_variables" | b"unused_mut" | b"non_snake_case")
                || !use_item && matches!(arg.name, b"dead_code" | b"unused")
                || !use_item && !macro_use && arg.name == b"unused_imports"
        }
        _ => false,
    }
}

fn function(item: SyntaxNode<'_>) -> Option<&str> {
    let src = item.source();
    let mut words = item.children().filter_map(|e| match e {
        Element::Token(k, r) if !trivia(k) => Some(&src[r]),
        _ => None,
    });
    words.find(|&word| word == b"fn")?;
    let name = words.next()?;
    let body = item.child_nodes().find(|n| n.kind() == N::Block)?;
    let mut statements = body.child_nodes().filter(|n| n.kind() != N::Attribute);
    let first = statements.next()?;
    if statements.next().is_none() && first.text().starts_with(b"panic!") {
        return None;
    }
    str::from_utf8(name.strip_prefix(b"r#").unwrap_or(name)).ok()
}
