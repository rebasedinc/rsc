use super::*;
use rsc_syntax::Literal;

pub(super) const ROWS: &[Row] = &[
    Row("disallowed_script_idents", Check::File(scripts)),
    Row("four_forward_slashes", Check::File(slashes)),
    Row("excessive_nesting", Check::Node(&[Form::Block], nesting)),
    Row(
        "just_underscores_and_digits",
        Check::Node(&[Form::Parameter, Form::Statement], numbered),
    ),
    Row(
        "invisible_characters non_ascii_literal unicode_not_nfc",
        Check::Node(&[Form::Literal], characters),
    ),
    Row(
        "min_ident_chars",
        Check::Node(
            &[
                Form::Pattern,
                Form::PatternField,
                Form::Field,
                Form::Fn,
                Form::Const,
                Form::Static,
                Form::Struct,
                Form::Enum,
                Form::Union,
                Form::Trait,
                Form::Impl,
                Form::Mod,
                Form::Alias,
                Form::MacroRules,
                Form::Item,
            ],
            short,
        ),
    ),
];

fn scripts<'a>(cx: &Cx<'a>, out: &mut Output) {
    if src(cx.root).is_ascii() {
        return;
    }
    let cyrillic = |c| matches!(c, '\u{0400}'..='\u{04ff}');
    for (_, r) in cx.root.tokens().filter(|(k, _)| *k == Kind::Ident) {
        let name = slice(cx.root, r.clone());
        if name.contains(cyrillic) {
            out.add(
                "clippy::disallowed_script_idents",
                format!("identifier `{name}` has a Unicode script that is not allowed by configuration: Cyrillic"),
                r,
            );
        }
    }
}

fn slashes<'a>(cx: &Cx<'a>, out: &mut Output) {
    let text = src(cx.root);
    if !text.contains("//// ") {
        return;
    }
    let comments = cx.root.tokens().filter(|(k, _)| matches!(k, Kind::LineComment(_)));
    for r in comments.map(|(_, r)| r) {
        if slice(cx.root, r.clone()).starts_with("//// ")
            && let Some(rest) = text.get(r.end..).and_then(|after| after.strip_prefix('\n'))
            && rest.starts_with("/// ")
            && let Some(end) = rest.find('\n')
        {
            out.add(
                "clippy::four_forward_slashes",
                "this item has comments with 4 forward slashes (`////`). These look like doc comments, but they aren't",
                r.start..r.end + end + 2,
            );
        }
    }
}

fn nesting<'a>(cx: &Cx<'a>, b: Node<'a>, out: &mut Output) {
    let limit = cx.limit("excessive-nesting-threshold");
    if limit != 0 && cx.top.is_some_and(function) && cx.parents(b).filter(|p| p.kind() == N::Block).count() == limit {
        out.add("clippy::excessive_nesting", "this block is too nested", b.range());
    }
}

fn characters<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let text = src(n);
    if text.is_ascii() || cx.item.is_none() {
        return;
    }
    let Some(Kind::Literal(kind @ (Literal::Str | Literal::Char | Literal::RawStr))) = n.single_token() else {
        return;
    };
    // Escape only authored scalars. Escapes in raw strings would change the value.
    let cooked = kind != Literal::RawStr;
    if text.contains(['\u{200b}', '\u{ad}', '\u{2060}']) {
        let hit = out.add(
            "clippy::invisible_characters",
            "invisible character detected",
            n.range(),
        );
        if cooked {
            hit.replace(
                MACHINE,
                text.replace('\u{200b}', r"\u{200B}")
                    .replace('\u{ad}', r"\u{AD}")
                    .replace('\u{2060}', r"\u{2060}"),
            );
        }
    }
    if cx.on("clippy::non_ascii_literal", n.range().start) {
        let hit = out.add(
            "clippy::non_ascii_literal",
            "literal non-ASCII character detected",
            n.range(),
        );
        if cooked {
            // Normalizing first can change the value even when both suggestions compile.
            let mut escaped = String::with_capacity(text.len());
            for c in text.chars() {
                if c.is_ascii() {
                    escaped.push(c);
                } else {
                    escaped.extend(c.escape_unicode());
                }
            }
            hit.replace(MACHINE, escaped);
        }
    } else if text.contains("e\u{301}") {
        out.add(
            "clippy::unicode_not_nfc",
            "non-NFC Unicode sequence detected",
            n.range(),
        );
    }
}

// Clippy checks the name of each item, field and variant, and each name that a pattern binds. It omits an import and a
// function that keeps its name for a linker.
fn short<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let linked = || {
        n.child_nodes()
            .any(|a| a.kind() == N::Attribute && src(a).contains("no_mangle"))
    };
    let named = match n.kind() {
        N::Pattern | N::PatternField => bound_name(n),
        N::Item if linked() => None,
        _ => title(n),
    };
    let Some((key, r)) = named
        .map(|r| (slice(n, r.clone()), r))
        .filter(|(key, _)| !key.starts_with('_'))
    else {
        return;
    };
    // A trait fixes the names of the items of its implementation. Clippy compares their parameters with the names of the
    // trait, which another file can hold. An `extern` block declares the names of another library.
    let mut above = cx.parents(n);
    let member = if n.kind() == N::Item {
        Some(n)
    } else {
        above
            .next()
            .filter(|p| n.kind() == N::Pattern && p.kind() == N::Parameter)
            .and_then(|_| above.next().filter(|f| f.kind() == N::Item))
    };
    let holder = member.and_then(|m| cx.parents(m).next());
    if holder.is_some_and(|h| match form(h) {
        Form::Impl => word(h, "for"),
        form => form == Form::ExternBlock,
    }) {
        return;
    }
    let minimum = cx.limit("min-ident-chars-threshold");
    if let Some(shortfall) = minimum.checked_sub(key.chars().count())
        && !cx.config.strings("allowed-idents-below-min-chars").contains(&key)
    {
        out.add(
            "clippy::min_ident_chars",
            if minimum == 1 {
                "this identifier consists of only a single character".to_owned()
            } else {
                let count = shortfall + 1;
                let plural = if count == 1 { "" } else { "s" };
                format!("this identifier is {count} character{plural} too short")
            },
            r,
        );
    }
}

// A name such as `_1` or `__` in a function.
fn numbered<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let own = |f: &Node<'_>| function(*f) && child(*f, N::Block).is_some();
    let Some(f) = cx.item.filter(own) else { return };
    let member = |i: Node<'_>| i.kind() == N::Item;
    let provided = cx
        .parents(f)
        .find(|i| member(*i))
        .is_some_and(|i| form(i) == Form::Trait);
    // A closure has parameters of its own.
    let direct = n.kind() == N::Statement || cx.parents(n).next().is_some_and(member);
    let Some(pattern) = child(n, N::Pattern).filter(|_| direct && !provided) else {
        return;
    };
    let mut end = 0;
    for p in nodes(pattern, N::Pattern) {
        let Some(name) = bound_name(p).filter(|r| r.start >= end) else {
            continue;
        };
        // The pass does not read the pattern behind `@`.
        if word(p, "@") {
            end = p.range().end;
        }
        let text = symbol(slice(p, name.clone()));
        if text.len() > 1 && text.bytes().all(|b| b == b'_' || b.is_ascii_digit()) {
            out.add(
                "clippy::just_underscores_and_digits",
                "consider choosing a more descriptive name",
                name,
            );
        }
    }
}
