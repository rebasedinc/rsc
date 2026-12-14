//! Literal attribute expectations in driver order. A conditional rewrite can delete a comment.

use super::spelling::Finding;
use std::ops::Range;

pub(super) const SOURCE: &str = include_str!("stock/attributes.rs");

fn at(context: &str, part: &str) -> Range<usize> {
    let mut sites = SOURCE.match_indices(context);
    let start = sites.next().expect("attribute fixture").0 + context.find(part).expect("range in attribute");
    assert!(sites.next().is_none(), "ambiguous anchor {context}");
    start..start + part.len()
}

pub(super) fn expected(native: bool) -> Vec<Finding> {
    let automatic = "MachineApplicable";
    let placeholder = "HasPlaceholders";
    let maybe = "MaybeIncorrect";
    let mut rows = Vec::new();
    let mut push = |rule,
                    range: Range<usize>,
                    message: &str,
                    help: Option<&str>,
                    edit: Option<(&'static str, &str)>,
                    related: Option<(Range<usize>, &str)>| {
        let edits = edit
            .into_iter()
            .map(|(mode, text)| (range.clone(), mode, text.to_owned()))
            .collect();
        rows.push(Finding {
            rule,
            range,
            message: message.to_owned(),
            advice: help.map(|text| ("help", text.to_owned())),
            edits,
            related: related.map(|(r, t)| (r, t.to_owned())),
        });
    };
    let fmt = "#[cfg_attr(rustfmt, rustfmt_skip)]";
    push(
        "clippy::deprecated_cfg_attr",
        at(fmt, fmt),
        "`cfg_attr` is deprecated for rustfmt and got replaced by tool attributes",
        Some("use"),
        Some((automatic, "#[rustfmt::skip]")),
        None,
    );
    let feature = "feature = \"cargo-clippy\"";
    push(
        "clippy::deprecated_clippy_cfg_attr",
        at(feature, feature),
        "`feature = \"cargo-clippy\"` was replaced by `clippy`",
        Some("replace with"),
        Some((automatic, "clippy")),
        None,
    );
    for (text, replacement, has_comment) in [
        (
            "#[cfg_attr(clippy, warn(clippy::unwrap_used))]",
            "#[warn(clippy::unwrap_used)]",
            false,
        ),
        (
            "#[cfg_attr(clippy, /* retain */ warn(clippy::expect_used))]",
            "#[warn(clippy::expect_used)]",
            true,
        ),
    ] {
        let keep = !native || !has_comment;
        push(
            "clippy::unnecessary_clippy_cfg",
            at(text, text),
            "no need to put clippy lints behind a `clippy` cfg",
            keep.then_some("replace with"),
            keep.then_some((automatic, replacement)),
            None,
        );
    }
    push(
        "clippy::non_minimal_cfg",
        at("all(test)", "all(test)"),
        "unneeded sub `cfg` when there is only one condition",
        Some("try"),
        Some((maybe, "test")),
        None,
    );
    let allow = "clippy::allow_attributes";
    let suggest = Some((automatic, "expect"));
    let missing = "clippy::allow_attributes_without_reason";
    let reason = Some("try adding a reason at the end with `, reason = \"..\"`");
    let change = "#[allow] attribute found";
    let replace = Some("replace it with");
    let wording = "#[allow(dead_code)]";
    push(allow, at(wording, "allow"), change, replace, suggest, None);
    push(
        missing,
        at(wording, wording),
        "`allow` attribute without specifying a reason",
        reason,
        None,
        None,
    );
    let expect = "#[expect(dead_code)]";
    push(
        missing,
        at(expect, expect),
        "`expect` attribute without specifying a reason",
        reason,
        None,
        None,
    );
    push(
        "clippy::blanket_clippy_restriction_lints",
        at("warn(clippy::restriction)", "clippy::restriction"),
        "`clippy::restriction` is not meant to be enabled as a group",
        Some("enable the restriction lints you need individually"),
        None,
        None,
    );
    let note = "clippy::deprecated_attributes_without_note";
    let since = "clippy::deprecated_attributes_without_since";
    let explain = "`deprecated` attribute without note could be confusing";
    let when = "`deprecated` attribute without specifying what version of the crate deprecated the item";
    let bare = at("#[deprecated]", "#[deprecated]");
    push(
        note,
        bare.clone(),
        explain,
        Some("add a note"),
        Some((placeholder, "#[deprecated(note = /* note */)]")),
        None,
    );
    push(
        since,
        bare,
        when,
        Some("add a version"),
        Some((placeholder, "#[deprecated(since = /* version */)]")),
        None,
    );
    let previous = "#[deprecated = \"use current\"]";
    push(
        since,
        at(previous, previous),
        when,
        Some("add a version"),
        Some((
            placeholder,
            "#[deprecated(note = \"use current\", since = /* version */)]",
        )),
        None,
    );
    let bad = "#[deprecated(since = \"1.2\")]";
    push(
        "clippy::deprecated_semver",
        at(bad, "since = \"1.2\""),
        "the since field must contain a semver-compliant version",
        None,
        None,
        None,
    );
    push(
        note,
        at(bad, bad),
        explain,
        Some("add a note"),
        Some((placeholder, "#[deprecated(since = \"1.2\", note = /* note */)]")),
        None,
    );
    let target = "clippy::unwrap_used";
    push(
        "clippy::duplicated_attributes",
        at("#[warn(clippy::unwrap_used)]\npub fn duplicate", target),
        "duplicated attribute",
        Some("remove this attribute"),
        None,
        Some((at("#[warn(clippy::unwrap_used)]\n#[warn", target), "first defined here")),
    );
    let both = "#[doc = \"Outer\"]\npub mod both {\n    #![doc = \"Inner\"]";
    push(
        "clippy::mixed_attributes_style",
        at(both, both),
        "item has both inner and outer attributes",
        None,
        None,
        None,
    );
    let import = "#[warn(unused_variables)]";
    push(
        "clippy::useless_attribute",
        at(import, import),
        "useless lint attribute",
        Some("if you just forgot a `!`, use"),
        Some((maybe, "#![warn(unused_variables)]")),
        None,
    );
    push(
        allow,
        at("#[allow(unused_imports", "allow"),
        change,
        replace,
        suggest,
        None,
    );
    push(
        "clippy::ignore_without_reason",
        at("#[ignore]", "#[ignore]"),
        "`#[ignore]` without reason",
        Some("add a reason with `= \"..\"`"),
        None,
        None,
    );
    push(
        "clippy::should_panic_without_expect",
        at("#[should_panic]", "#[should_panic]"),
        "#[should_panic] attribute without a reason",
        Some("consider specifying the expected panic"),
        Some((placeholder, "#[should_panic(expected = /* panic message */)]")),
        None,
    );
    push(
        allow,
        at("#[allow(clippy::inline_always", "allow"),
        change,
        replace,
        suggest,
        None,
    );
    let item = "pub struct Packet(pub u32);";
    push(
        "clippy::repr_packed_without_abi",
        at(item, item),
        "item uses `packed` representation without ABI-qualification",
        Some("qualify the desired ABI explicitly via `#[repr(C, packed)]` or `#[repr(Rust, packed)]`"),
        None,
        Some((at("#[repr(packed)]", "packed"), "`packed` representation set here")),
    );
    push(
        "clippy::inline_always",
        at("#[inline(always)]\npub fn sum", "#[inline(always)]"),
        "you have declared `#[inline(always)]` on `sum`. This is usually a bad idea",
        None,
        None,
        None,
    );
    rows
}
