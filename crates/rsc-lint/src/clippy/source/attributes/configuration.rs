//! These checks see predicates before the compiler removes inactive items.

use super::{
    AttributeChecks, FEATURE, MINIMAL, Meta, REDUNDANT, RUSTFMT, SourceMatch,
    arguments::{Argument, arguments, string},
    proposal,
};
use std::{borrow::Cow, ops::Range};

const UNNECESSARY: &str = "no need to put clippy lints behind a `clippy` cfg";

// Only an active predicate that must become false under `test` proves exclusion.
// Each call descends one parser-bounded group. Leave every other target or build flag unknown.
pub(super) fn excludes_tests(meta: Meta<'_>) -> bool {
    fn proves(arg: Argument<'_>, value: bool) -> bool {
        let name = arg.name.strip_prefix(b"r#").unwrap_or(arg.name);
        let Some(list) = arg.list else {
            // A raw identifier such as r#false names a build flag, not a Boolean literal.
            return arg.bare()
                && arg.tool.is_none()
                && match arg.name {
                    b"true" | b"test" | b"r#test" => value,
                    b"false" => !value,
                    _ => false,
                };
        };
        let mut terms = arguments(list);
        match name {
            b"not" => terms.next().is_some_and(|term| proves(term, !value)),
            b"all" | b"any" if (name == b"all") == value => terms.all(|term| proves(term, value)),
            b"all" | b"any" => terms.any(|term| proves(term, value)),
            _ => false,
        }
    }
    meta.body
        .and_then(|args| arguments(args).next())
        .is_some_and(|term| proves(term, false))
}

pub(super) fn check<'a>(checks: &AttributeChecks, meta: Meta<'a>, rust: (u16, u16), hits: &mut Vec<SourceMatch<'a>>) {
    if !matches!(meta.name, b"cfg" | b"cfg_attr") || meta.list().is_none() {
        return;
    }
    let Some(list) = meta.body else { return };
    let src = list.source();
    let mut fields = arguments(list);
    let Some(condition) = fields.next() else { return };
    if checks.feature || checks.minimal && meta.name == b"cfg" {
        predicate(checks, src, &condition, meta.name == b"cfg", hits);
    }
    if meta.name != b"cfg_attr" || !condition.bare() || condition.tool.is_some() {
        return;
    }
    let (Some(payload), None) = (fields.next(), fields.next()) else {
        return;
    };
    let range = meta.range();
    let prefix = if meta.inner { "#!" } else { "#" };
    if checks.rustfmt
        && !meta.inner
        && rust >= (1, 30)
        && condition.name == b"rustfmt"
        && payload.bare()
        && matches!(
            (payload.tool, payload.name),
            (None, b"rustfmt_skip") | (Some(b"rustfmt"), b"skip")
        )
    {
        let hit = SourceMatch::new(
            RUSTFMT,
            range.clone(),
            "`cfg_attr` is deprecated for rustfmt and got replaced by tool attributes",
        );
        hits.push(if src[range].contains(&b'/') {
            hit
        } else {
            proposal(
                hit.advice("use"),
                "MachineApplicable",
                "#[rustfmt::skip]",
            )
        });
        return;
    }
    if !checks.redundant || condition.name != b"clippy" || !super::items::level(payload.name) {
        return;
    }
    let Some(lints) = payload.list else { return };
    let mut mixed = false;
    let mut clippy = arguments(lints).filter(|a| {
        let selected = a.tool == Some(b"clippy") && a.bare();
        mixed |= !selected;
        selected
    });
    let Some(first) = clippy.next() else { return };
    let count = 1 + clippy.count();
    if mixed {
        // Multiple highlighted subranges need a separate representation. Do not offer a partial rewrite.
        if count == 1
            && let (Ok(name), Ok(target)) = (str::from_utf8(payload.name), str::from_utf8(&src[first.range.clone()]))
        {
            let mut hit = SourceMatch::new(REDUNDANT, first.range, UNNECESSARY);
            hit.advice = Some(("note", format!("write instead: `{prefix}[{name}({target})]`").into()));
            hits.push(hit);
        }
        return;
    }
    let mut hit = SourceMatch::new(REDUNDANT, range.clone(), UNNECESSARY);
    if !outside_comment(src, range, &payload.range)
        && let Ok(text) = str::from_utf8(&src[payload.range])
    {
        hit = proposal(
            hit.advice("replace with"),
            "MachineApplicable",
            format!("{prefix}[{text}]"),
        );
    }
    hits.push(hit);
}

fn outside_comment(src: &[u8], whole: Range<usize>, kept: &Range<usize>) -> bool {
    src[whole.start..kept.start].contains(&b'/') || src[kept.end..whole.end].contains(&b'/')
}

// Each call descends one token tree. The parser bounds nesting. Only direct children count.
fn predicate<'a>(
    checks: &AttributeChecks,
    src: &'a [u8],
    arg: &Argument<'a>,
    minimal: bool,
    hits: &mut Vec<SourceMatch<'a>>,
) {
    if arg.tool.is_some() {
        return;
    }
    if checks.feature && arg.name == b"feature" && arg.value.and_then(string) == Some(b"cargo-clippy") {
        let hit = SourceMatch::new(
            FEATURE,
            arg.range.clone(),
            "`feature = \"cargo-clippy\"` was replaced by `clippy`",
        );
        hits.push(if src[arg.range.clone()].contains(&b'/') {
            hit
        } else {
            proposal(hit.advice("replace with"), "MachineApplicable", "clippy")
        });
    }
    let Some(list) = arg.list else { return };
    let group = matches!(arg.name, b"all" | b"any");
    if !group && arg.name != b"not" {
        return;
    }
    let mut count = 0;
    let mut only = None;
    for nested in arguments(list) {
        predicate(checks, src, &nested, minimal && group, hits);
        count += 1;
        only = Some(nested.range);
    }
    if !checks.minimal || !minimal || !group {
        return;
    }
    if count == 0 && arg.name == b"all" {
        hits.push(SourceMatch::new(
            MINIMAL,
            arg.range.clone(),
            "unneeded sub `cfg` when there is no condition",
        ));
    } else if count == 1
        && let Some(range) = only
    {
        let mut hit = SourceMatch::new(
            MINIMAL,
            arg.range.clone(),
            "unneeded sub `cfg` when there is only one condition",
        );
        if !outside_comment(src, arg.range.clone(), &range)
            && let Ok(text) = str::from_utf8(&src[range])
        {
            hit = proposal(hit.advice("try"), "MaybeIncorrect", Cow::Borrowed(text));
        }
        hits.push(hit);
    }
}
