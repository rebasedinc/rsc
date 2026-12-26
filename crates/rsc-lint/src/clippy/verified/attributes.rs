//! The pinned `attributes` pass. The configuration rules read the attributes before `cfg` removes code.

use super::*;
use crate::attribute::Meta;

pub(super) const ROWS: &[Row] = &[
    Row(
        "deprecated_cfg_attr deprecated_clippy_cfg_attr non_minimal_cfg unnecessary_clippy_cfg",
        Check::Node(&[Form::Attribute], configured),
    ),
    Row("cfg_not_test", Check::Node(&[Form::Attribute], excluded)),
    Row(
        "allow_attributes allow_attributes_without_reason",
        Check::Node(&[Form::Attribute], reasons),
    ),
    Row(
        "blanket_clippy_restriction_lints deprecated_attributes_without_note deprecated_attributes_without_since \
         deprecated_semver ignore_without_reason inline_always should_panic_without_expect",
        Check::Node(&[Form::Attribute], single),
    ),
    Row("duplicated_attributes", Check::Node(&[Form::Attribute], repeated)),
    Row("mixed_attributes_style", Check::Node(&[Form::Attribute], mixed)),
    Row(
        "useless_attribute",
        Check::Node(&[Form::Use, Form::ExternCrate], useless),
    ),
    Row(
        "repr_packed_without_abi",
        Check::Node(&[Form::Struct, Form::Union], packed),
    ),
];

/// An argument of a list. A nested list or a string can have commas of its own.
struct Argument<'a> {
    range: Span,
    tool: Option<&'a str>,
    // Empty for an argument of another shape.
    name: &'a str,
    value: Option<&'a str>,
    list: Option<Node<'a>>,
}

impl Argument<'_> {
    fn bare(&self) -> bool {
        !self.name.is_empty() && self.list.is_none() && self.value.is_none()
    }
}

fn arguments(list: Node<'_>) -> Vec<Argument<'_>> {
    let parts = parts(list);
    let inner = parts.get(1..parts.len() - 1).unwrap_or_default();
    let nested = |r: &Span| list.child_nodes().find(|n| n.kind() == N::TokenTree && n.range() == *r);
    let mut all = Vec::new();
    for part in inner.split(|p| p.0 == ",") {
        let ([(_, first), ..], [.., (_, last)]) = (part, part) else {
            continue;
        };
        let (tool, name, value, list) = match part {
            [(name, _)] => (None, *name, None, None),
            [(name, _), (_, r)] if let Some(list) = nested(r) => (None, *name, None, Some(list)),
            [(name, _), ("=", _), (value, _)] => (None, *name, Some(*value), None),
            [(tool, _), (":", _), (":", _), (name, _)] => (Some(*tool), *name, None, None),
            _ => (None, "", None, None),
        };
        all.push(Argument {
            range: first.start..last.end,
            tool,
            name,
            value,
            list,
        });
    }
    all
}

// The attribute of a node, with each attribute that its `cfg_attr` gives.
fn metas(n: Node<'_>) -> Vec<Meta<'_>> {
    let mut all: Vec<_> = Meta::cast(n, n.source()).into_iter().collect();
    if let Some(list) = all.first().and_then(|m| m.list()) {
        list.payloads(n.source(), &mut |payload| all.push(payload.into()));
    }
    all
}

fn attributes(n: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    n.child_nodes().filter(|a| a.kind() == N::Attribute)
}

// The attributes of an owner up to `n`. The body of a function holds the inner attributes of the function.
fn before<'a>(cx: &Cx<'a>, n: Node<'a>) -> (Option<Node<'a>>, Vec<Node<'a>>) {
    let mut around = cx.parents(n);
    let own = around.next();
    let body = own.filter(|b| b.kind() == N::Block);
    let outer = body.and_then(|_| around.next()).filter(|f| function(*f));
    let all = outer.into_iter().chain(own).flat_map(attributes);
    let all = all.filter(|a| a.range().start <= n.range().start).collect();
    (outer.or(own), all)
}

fn level(name: &[u8]) -> bool {
    matches!(name, b"allow" | b"expect" | b"warn" | b"deny" | b"forbid")
}

fn configured<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let meta = Meta::cast(n, n.source()).filter(|m| matches!(m.name, b"cfg" | b"cfg_attr") && m.list().is_some());
    let Some((meta, list)) = meta.and_then(|m| Some((m, m.body?))) else {
        return;
    };
    let list = arguments(list);
    if let Some(condition) = list.first() {
        predicate(n, condition, meta.name == b"cfg", out);
    }
    let [condition, payload] = &list[..] else { return };
    if meta.name != b"cfg_attr" || !condition.bare() || condition.tool.is_some() {
        return;
    }
    let skip = matches!(
        (payload.tool, payload.name),
        (None, "rustfmt_skip") | (Some("rustfmt"), "skip")
    );
    if condition.name == "rustfmt" && skip && payload.bare() && !meta.inner && cx.minor >= 30 {
        out.add(
            "clippy::deprecated_cfg_attr",
            "`cfg_attr` is deprecated for rustfmt and got replaced by tool attributes",
            n.range(),
        )
        .replace(MACHINE, "#[rustfmt::skip]");
    }
    let Some(lints) = payload
        .list
        .filter(|_| condition.name == "clippy" && level(payload.name.as_bytes()))
    else {
        return;
    };
    let (rule, message) = (
        "clippy::unnecessary_clippy_cfg",
        "no need to put clippy lints behind a `clippy` cfg",
    );
    let lints = arguments(lints);
    let own: Vec<_> = lints.iter().filter(|a| a.tool == Some("clippy") && a.bare()).collect();
    if !own.is_empty() && own.len() == lints.len() {
        let mark = if meta.inner { "#!" } else { "#" };
        out.add(rule, message, n.range())
            .replace(MACHINE, format!("{mark}[{}]", slice(n, payload.range.clone())));
    } else if let [only] = own[..] {
        // The driver marks each name. A finding has one range.
        out.add(rule, message, only.range.clone());
    }
}

// `all(x)` and `any(x)` are `x`. `minimal` is off for `cfg_attr` and below `not`.
fn predicate(n: Node<'_>, arg: &Argument<'_>, minimal: bool, out: &mut Output) {
    if arg.tool.is_some() {
        return;
    }
    if arg.name == "feature" && arg.value == Some("\"cargo-clippy\"") {
        out.add(
            "clippy::deprecated_clippy_cfg_attr",
            "`feature = \"cargo-clippy\"` was replaced by `clippy`",
            arg.range.clone(),
        )
        .replace(MACHINE, "clippy");
    }
    let Some(list) = arg.list.filter(|_| matches!(arg.name, "all" | "any" | "not")) else {
        return;
    };
    let minimal = minimal && arg.name != "not";
    let terms = arguments(list);
    for term in &terms {
        predicate(n, term, minimal, out);
    }
    let rule = "clippy::non_minimal_cfg";
    match &terms[..] {
        [] if minimal && arg.name == "all" => {
            let message = "unneeded sub `cfg` when there is no condition";
            out.add(rule, message, arg.range.clone());
        }
        [only] if minimal => {
            let message = "unneeded sub `cfg` when there is only one condition";
            out.add(rule, message, arg.range.clone())
                .replace(REVIEW, slice(n, only.range.clone()).to_owned());
        }
        _ => {}
    }
}

fn excluded<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    for meta in metas(n).into_iter().filter(|m| m.name == b"cfg") {
        let condition = meta.body.and_then(|list| arguments(list).into_iter().next());
        if condition.is_some_and(|c| holds(&c, false)) {
            out.add(
                "clippy::cfg_not_test",
                "code is excluded from test builds",
                meta.range(),
            );
        }
    }
}

// Whether a predicate has this value in each test build.
fn holds(arg: &Argument<'_>, value: bool) -> bool {
    let name = symbol(arg.name);
    let Some(list) = arg.list else {
        // `r#false` is a flag of the build and no literal.
        let known = match arg.name {
            "true" | "test" | "r#test" => value,
            "false" => !value,
            _ => false,
        };
        return known && arg.bare() && arg.tool.is_none();
    };
    let terms = arguments(list);
    match name {
        "not" => terms.first().is_some_and(|t| holds(t, !value)),
        "all" | "any" if (name == "all") == value => terms.iter().all(|t| holds(t, value)),
        "all" | "any" => terms.iter().any(|t| holds(t, value)),
        _ => false,
    }
}

fn reasons<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    for meta in metas(n) {
        let name = match meta.name {
            b"allow" => "allow",
            b"expect" => "expect",
            _ => continue,
        };
        // A comment or `r#` in front of the name hides it from the driver.
        let text = slice(n, meta.range());
        let shown = text.trim_start_matches("#[").trim_start_matches("#![").trim_start();
        let Some(list) = meta.list().filter(|_| cx.minor >= 81 && shown.starts_with(name)) else {
            continue;
        };
        let start = meta.range().end - shown.len();
        if name == "allow" && !meta.inner {
            out.add(
                "clippy::allow_attributes",
                "#[allow] attribute found",
                start..start + name.len(),
            )
            .replace(MACHINE, "expect");
        }
        if !list.arguments(n.source()).reason {
            out.add(
                "clippy::allow_attributes_without_reason",
                format!("`{name}` attribute without specifying a reason"),
                meta.range(),
            );
        }
    }
}

fn single<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    for meta in metas(n) {
        match (meta.name, meta.body) {
            (b"deprecated", _) => deprecated(n, meta, out),
            (b"ignore", None) => {
                let message = "`#[ignore]` without reason";
                out.add("clippy::ignore_without_reason", message, meta.range());
            }
            (b"should_panic", None) => {
                let message = "#[should_panic] attribute without a reason";
                out.add("clippy::should_panic_without_expect", message, meta.range())
                    .replace(PLACEHOLDERS, "#[should_panic(expected = /* panic message */)]");
            }
            (b"inline", Some(list)) if arguments(list).iter().any(|a| a.name == "always") => {
                let owner = cx.parents(n).next().filter(|f| function(*f));
                let body = owner.and_then(|f| child(f, N::Block));
                // A body that only panics keeps the attribute.
                let panics = |b: Node<'_>| one(b).is_some_and(|s| src(s).starts_with("panic!"));
                if let Some(name) = owner.and_then(name)
                    && body.is_some_and(|b| first(b).is_some() && !panics(b))
                {
                    let message =
                        format!("you have declared `#[inline(always)]` on `{name}`. This is usually a bad idea");
                    out.add("clippy::inline_always", message, meta.range());
                }
            }
            (b"expect" | b"warn" | b"deny" | b"forbid", Some(list)) => {
                for lint in arguments(list) {
                    if lint.tool == Some("clippy") && lint.name == "restriction" {
                        out.add(
                            "clippy::blanket_clippy_restriction_lints",
                            "`clippy::restriction` is not meant to be enabled as a group",
                            lint.range,
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

fn deprecated(n: Node<'_>, meta: Meta<'_>, out: &mut Output) {
    let (mut since, mut note) = (None, None);
    match meta.body {
        Some(list) if meta.list().is_some() => {
            for field in arguments(list) {
                let slot = match field.name {
                    "since" => &mut since,
                    "note" => &mut note,
                    _ => return,
                };
                let Some(value) = field.value else { return };
                *slot = Some((format!("{}, ", slice(n, field.range.clone())), value, field.range));
            }
            if since.is_none() && note.is_none() {
                return;
            }
        }
        Some(value) => note = Some((format!("note = {}, ", src(value)), src(value), value.range())),
        None => {}
    }
    if let Some((_, value, span)) = &since
        && rsc_analysis::unescape(value).is_some_and(|v| !version(&v))
    {
        let message = "the since field must contain a semver-compliant version";
        out.add("clippy::deprecated_semver", message, span.clone());
    }
    let absent = [
        (
            &note,
            &since,
            "clippy::deprecated_attributes_without_note",
            "`deprecated` attribute without note could be confusing",
            "note = /* note */",
        ),
        (
            &since,
            &note,
            "clippy::deprecated_attributes_without_since",
            "`deprecated` attribute without specifying what version of the crate deprecated the item",
            "since = /* version */",
        ),
    ];
    for (field, other, rule, message, text) in absent {
        if field.is_none() {
            let other = other.as_ref().map_or("", |(text, ..)| text);
            out.add(rule, message, meta.range())
                .replace(PLACEHOLDERS, format!("#[deprecated({other}{text})]"));
        }
    }
}

// `TBD` or a complete semantic version. A number has no leading zero, and only the part behind `+` can have one.
fn version(text: &str) -> bool {
    let (rest, build) = text.split_once('+').map_or((text, None), |(v, b)| (v, Some(b)));
    let (core, before) = rest.split_once('-').map_or((rest, None), |(v, p)| (v, Some(p)));
    let number = |s: &str| s == "0" || !s.starts_with(['0', '+']) && s.parse::<u64>().is_ok();
    let word = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    text == "TBD"
        || core.split('.').count() == 3
            && core.split('.').all(number)
            && build.is_none_or(|b| b.split('.').all(word))
            && before.is_none_or(|p| p.split('.').all(|s| word(s) && (!digits(s) || number(s))))
}

// A lint with the same level in an attribute in front of this one, or two times in one attribute.
fn repeated<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let named = |a: Node<'a>| {
        let meta = Meta::cast(a, a.source()).filter(|m| level(m.name));
        let list = meta.and_then(|m| Some((m.name, arguments(m.body?))));
        let (level, list) = list.unwrap_or_default();
        let lints = list.into_iter().filter(Argument::bare);
        lints.map(move |a| ((level, a.tool, a.name), a.range))
    };
    if named(n).next().is_none() {
        return;
    }
    let (owner, attributes) = before(cx, n);
    // An expression holds the attributes of several fields or arms.
    let several = |o: Node<'_>| matches!(o.kind(), N::Aggregate | N::Expression | N::Postfix | N::Binary);
    if owner.is_none_or(several) {
        return;
    }
    let all: Vec<_> = attributes.into_iter().flat_map(named).collect();
    for (at, (lint, span)) in all.iter().enumerate() {
        if span.start > n.range().start && all.iter().take(at).any(|(first, _)| first == lint) {
            out.add("clippy::duplicated_attributes", "duplicated attribute", span.clone());
        }
    }
}

// An inner and an outer attribute with the same name on one item.
fn mixed<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let own = metas(n);
    let Some(last) = own.last().filter(|m| m.inner) else {
        return;
    };
    let (owner, attributes) = before(cx, n);
    let Some(owner) = owner.filter(|o| o.kind() == N::Item) else {
        return;
    };
    // The last inner attribute reports for the item.
    let behind = |a: Node<'_>| a.range().start > n.range().start && src(a).starts_with("#!");
    if cx.parents(n).next().into_iter().flat_map(self::attributes).any(behind) {
        return;
    }
    let all: Vec<_> = attributes.into_iter().flat_map(metas).collect();
    let mut inner = all.iter().filter(|m| m.inner);
    if inner.any(|m| all.iter().any(|o| !o.inner && o.name == m.name)) {
        out.add(
            "clippy::mixed_attributes_style",
            "item has both inner and outer attributes",
            owner.range().start..last.range().end,
        );
    }
}

fn useless<'a>(_: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let all: Vec<_> = attributes(i).flat_map(metas).collect();
    let macros = all.iter().any(|m| m.name == b"macro_use");
    let import = form(i) == Form::Use;
    // A lint that reports nothing about the item.
    let idle = |a: &Argument<'_>| match (a.tool, a.name) {
        (Some("clippy"), "all" | "expect_used" | "pedantic" | "unwrap_used")
        | (None, "non_snake_case" | "unused_mut" | "unused_variables") => true,
        (None, "dead_code" | "unused") => !import,
        (None, "unused_imports") => !import && !macros,
        _ => false,
    };
    for meta in all.iter().filter(|m| level(m.name)) {
        let list = meta.body.map(arguments).unwrap_or_default();
        let (lints, others): (Vec<_>, Vec<_>) = list.iter().partition(|a| a.bare());
        if lints.is_empty() {
            continue;
        }
        // The pass stops at the first attribute with an effect.
        let written = !meta.conditional && !meta.inner && others.iter().all(|a| a.name == "reason");
        if !written || !lints.into_iter().all(idle) {
            break;
        }
        let text = slice(i, meta.range()).replacen('#', "#!", 1);
        out.add("clippy::useless_attribute", "useless lint attribute", meta.range())
            .replace(REVIEW, text);
    }
}

fn packed<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let layouts = attributes(i).flat_map(metas).filter(|m| m.name == b"repr");
    let layouts: Vec<_> = layouts.filter_map(|m| m.body).flat_map(arguments).collect();
    let has = |name: &str| layouts.iter().any(|a| a.name == name);
    // `#[repr(Rust)]` is stable from this version.
    if cx.minor >= 74 && has("packed") && !has("C") && !has("Rust") {
        out.add(
            "clippy::repr_packed_without_abi",
            "item uses `packed` representation without ABI-qualification",
            declared(i),
        );
    }
}
