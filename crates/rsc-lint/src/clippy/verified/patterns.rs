//! The pinned rules on the spelling of a pattern, and on a type parameter with the name of a built-in type.

use super::*;

pub(super) const ROWS: &[Row] = &[
    Row("builtin_type_shadow", Check::Node(&[Form::TypeParameter], shadow)),
    Row(
        "redundant_at_rest_pattern redundant_pattern unneeded_field_pattern unneeded_wildcard_pattern",
        Check::Node(&[Form::Pattern], pattern),
    ),
    Row("unnested_or_patterns", Check::Node(&[Form::Pattern], nested)),
];

fn shadow<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let name = symbol(src(n));
    if integer_type(name) || matches!(name, "bool" | "char" | "str" | "f16" | "f32" | "f64" | "f128") {
        out.add(
            "clippy::builtin_type_shadow",
            format!("this generic shadows the built-in type `{name}`"),
            n.range(),
        );
    }
}

fn pattern<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    match src(n).as_bytes() {
        [b'[', .., b']'] => {
            if one(n).is_some_and(|only| named(only, "..").is_some()) {
                out.add(
                    "clippy::redundant_at_rest_pattern",
                    "using a rest pattern to bind an entire slice to a local",
                    n.range(),
                );
            }
        }
        [.., b'_'] => {
            let Some((name, binding)) = named(n, "_") else { return };
            if parameter(cx, n) {
                out.add(
                    "clippy::redundant_pattern",
                    "removing `@ _` from a parameter requires a borrow check",
                    n.range(),
                );
            } else {
                out.add(
                    "clippy::redundant_pattern",
                    format!("the `{name} @ _` pattern can be written as just `{name}`"),
                    n.range(),
                )
                .replace(MACHINE, binding.to_owned());
            }
        }
        [.., b')'] => rests(cx, n, out),
        [.., b'}'] => fields(n, out),
        _ => {}
    }
}

// A pattern in a parameter. An edit there can change the lifetime of a borrow.
fn parameter(cx: &Cx<'_>, n: Node<'_>) -> bool {
    cx.parents(n).any(|p| p.kind() == N::Parameter)
}

// The name of a binding `ref mut name @ target`, and the text up to the end of that name.
fn named<'a>(n: Node<'a>, target: &str) -> Option<(&'a str, &'a str)> {
    child(n, N::Pattern).filter(|sub| src(*sub) == target)?;
    let mut words = n.tokens().filter(|(kind, _)| !trivia(*kind));
    let (_, name) = words.find(|(kind, _)| *kind != Kind::Keyword)?;
    // A reference can hold the same pattern, so the name must stand in front of `@`.
    let (Kind::Punct(b'@'), _) = words.next()? else {
        return None;
    };
    let start = n.range().start;
    Some((slice(n, name.clone()), slice(n, start..name.end)))
}

fn rests<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let parts: Vec<_> = n.child_nodes().filter(|p| p.kind() == N::Pattern).collect();
    let Some(rest) = parts.iter().position(|p| src(*p) == "..") else {
        return;
    };
    let (before, after) = parts.split_at(rest);
    let wild = |p: &&Node<'_>| src(**p) == "_";
    let runs = [
        (before.iter().rev().take_while(wild).count(), true),
        (after.iter().skip(1).take_while(wild).count(), false),
    ];
    for (count, left) in runs.into_iter().filter(|(count, _)| *count > 0) {
        let span = if left {
            before[rest - count].range().start..after[0].range().start
        } else {
            after[0].range().end..after[count].range().end
        };
        let message = if count == 1 {
            "this pattern is unneeded as the `..` pattern can match that element"
        } else {
            "these patterns are unneeded as the `..` pattern can match those elements"
        };
        let hit = out.add("clippy::unneeded_wildcard_pattern", message, span);
        if !parameter(cx, n) {
            hit.replace(MACHINE, "");
        }
    }
}

fn fields(n: Node<'_>, out: &mut Output) {
    let rule = "clippy::unneeded_field_pattern";
    let wild = |f: &Node<'_>| child(*f, N::Pattern).is_some_and(|p| src(p) == "_");
    let fields = || n.child_nodes().filter(|f| f.kind() == N::PatternField);
    if first(n).is_none_or(|path| path.kind() != N::Path) || !fields().any(|f| wild(&f)) {
        return;
    }
    if fields().all(|f| wild(&f) || src(f) == "..") {
        out.add(
            rule,
            "all the struct fields are matched to a wildcard pattern, consider using `..`",
            n.range(),
        );
        return;
    }
    for f in fields().filter(wild) {
        out.add(
            rule,
            "you matched a field with a wildcard pattern, consider using `..` instead",
            f.range(),
        );
    }
}

// `A(1) | A(2)` is `A(1 | 2)`. Two fields that differ would admit new values.
fn nested<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if cx.minor < 53 || !word(n, "|") {
        return;
    }
    let Some((text, complete)) = nest(n) else { return };
    let hit = out.add("clippy::unnested_or_patterns", "unnested or-patterns", n.range());
    if complete {
        hit.replace(MACHINE, text);
    }
}

// The first alternative with the values of each alternative in the one field that varies, and whether each alternative
// is in it. A guard can observe the order of the alternatives, so the text keeps it.
fn nest(n: Node<'_>) -> Option<(String, bool)> {
    let mut arms = n.child_nodes();
    let head = arms.next()?;
    let bind = word(head, "@");
    let shaped =
        |arm: Node<'_>, name: Node<'_>| name.range().start == arm.range().start && (bind || src(arm).ends_with(')'));
    let mut parts = head.child_nodes();
    let name = parts.next().filter(|p| p.kind() == N::Path && shaped(head, *p))?;
    let fields: Vec<_> = parts.collect();
    let mut varying: Option<Node<'_>> = None;
    let mut choices = String::new();
    let mut complete = true;
    for arm in arms {
        let mut parts = arm.child_nodes();
        let other = parts.next()?;
        if src(other) != src(name) || word(arm, "@") != bind {
            complete = false;
            continue;
        }
        let parts: Vec<_> = parts.collect();
        if !shaped(arm, other)
            || parts.len() != fields.len()
            || fields.iter().chain(&parts).any(|p| p.kind() != N::Pattern)
        {
            return None;
        }
        let mut differ = fields.iter().zip(&parts).filter(|(a, b)| src(**a) != src(**b));
        let (field, part) = differ.next().filter(|_| differ.next().is_none())?;
        if varying.get_or_insert(*field).range() != field.range() {
            return None;
        }
        choices.push_str(" | ");
        choices.push_str(src(*part));
    }
    let field = varying?;
    let mut choices = format!("{}{choices}", src(field));
    if bind {
        choices = format!("({choices})");
    }
    let (start, r) = (head.range().start, field.range());
    let mut text = src(head).to_owned();
    text.replace_range(r.start - start..r.end - start, &choices);
    Some((text, complete))
}
