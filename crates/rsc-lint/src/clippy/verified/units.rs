use super::*;
use rsc_analysis::Ty;

pub(super) const ROWS: &[Row] = &[
    Row("let_unit_value", Check::Body(&[Form::Binary, Form::Statement], check)),
    Row(
        "unused_unit",
        Check::Node(&[Form::Statement, Form::Jump, Form::Fn, Form::Path], unused),
    ),
];

// `()`, also with a comment inside.
fn empty(n: Node<'_>) -> bool {
    src(n).starts_with('(') && tokens(n).map(|(w, _)| w).eq(["(", ")"])
}

/// The pinned `unused_unit`: a last expression `()`, the `()` of a `return` or a `break`, and the return type `()`.
fn unused<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    const RULE: &str = "clippy::unused_unit";
    let (message, span) = match form(n) {
        Form::Statement if empty(n) => ("unneeded unit expression", n.range()),
        Form::Jump => match n.child_nodes().last().filter(|v| empty(*v)) {
            Some(value) => ("unneeded `()`", value.range()),
            None => return,
        },
        Form::Fn | Form::Path => {
            let result = n.child_nodes().filter(|c| c.kind() == N::Type).last();
            let arrow = n.children().find_map(|c| match c {
                Element::Token(Kind::Punct(b'-'), r) => Some(r.start),
                _ => None,
            });
            let Some((result, arrow)) = result.filter(|t| empty(*t)).zip(arrow) else {
                return;
            };
            if form(n) == Form::Fn {
                let Some(body) = child(n, N::Block) else { return };
                // The result of an `async fn` is a future. From the 2024 edition, a body that never ends needs the type.
                let never = || super::result(body).is_some_and(super::lets::diverges);
                if word(n, "async") || n.edition() >= rsc_syntax::Edition::E2024 && never() {
                    return;
                }
            }
            let start = n.range().start;
            let head = slice(n, start..arrow).trim_end();
            let (start, end) = (start + head.len(), result.range().end);
            // The line break in front of the arrow can end a comment.
            let comment = head.lines().last().is_some_and(|line| line.contains("//"));
            out.add(RULE, "unneeded unit return type", start..end).edit(
                if comment { arrow } else { start }..end,
                MACHINE,
                "",
            );
            return;
        }
        _ => return,
    };
    out.add(RULE, message, span).replace(MACHINE, "");
}

/// The pinned `let_unit_value`: a `let` of a value of the unit type, or an assignment of one to `_`. The type of the
/// value must be known. A `cfg` in the statement can change that type in another build, so the rule skips it.
fn check<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some(block) = child(body.function, N::Block) else {
        return;
    };
    let (name, value) = if n.kind() == N::Statement {
        let declared = binding(n).filter(|_| !word(n, "else") && child(n, N::Type).is_none_or(|t| src(t) == "_"));
        let Some((pattern, value)) = declared.filter(|(p, _)| !src(*p).starts_with('(')) else {
            return;
        };
        let name = body.typed.locals().within(pattern.range()).next();
        (name.map(|(_, index)| (index, pattern.range())), value)
    } else {
        let Some((_, value)) = op(n, "=").filter(|(place, _)| src(*place) == "_") else {
            return;
        };
        (None, value)
    };
    let plain = bare(value);
    if src(plain) == "()"
        || plain.kind() == N::Postfix && word(plain, "await")
        || body.typed.ty(value) != Some(Ty::Tuple(Vec::new()))
        || conditional(n)
    {
        return;
    }
    let whole = declared(n);
    let head = whole.start..value.range().start;
    let hit = out.add(
        "clippy::let_unit_value",
        "this let-binding has unit value",
        whole.clone(),
    );
    let Some((index, pattern)) = name else {
        hit.edit(head, MACHINE, "");
        return;
    };
    // Each use of the binding becomes `()`. A name in a format string needs the binding, so its `let` stays.
    let mut parts = Vec::new();
    let mut captured = false;
    let mut known = true;
    for name in body.typed.locals().names(index).filter(|r| !pattern.contains(&r.start)) {
        match usage(block, whole.start, &name) {
            Some(Usage::Plain) => parts.push((name, "()".to_owned())),
            Some(Usage::Shorthand) => parts.push((name.end..name.end, ": ()".to_owned())),
            Some(Usage::Captured) => captured = true,
            None => known = false,
        }
    }
    if !known {
        return;
    }
    let first = if captured {
        (value.range().start..value.range().start, format!("();\n{}", indent(n)))
    } else {
        (head, String::new())
    };
    parts.insert(0, first);
    hit.parts(MACHINE, parts);
}

// Whether a node holds a `cfg` or a `cfg_attr` attribute, also in the tokens of a macro.
fn conditional(n: Node<'_>) -> bool {
    let words: Vec<&str> = n
        .tokens()
        .filter(|(kind, _)| !matches!(kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
        .map(|(_, r)| slice(n, r))
        .collect();
    words
        .windows(3)
        .any(|w| matches!(w, ["#" | "!", "[", "cfg" | "cfg_attr"]))
}

/// How a function uses a local with the unit type.
enum Usage {
    /// The name alone.
    Plain,
    /// The name of a field of a struct expression that takes the local of that name.
    Shorthand,
    /// An argument in the string of a format macro.
    Captured,
}

// How the body uses a local at `name`, from the tokens around the name. A macro whose arguments the expansion can read
// in another way gives none, and so does a closure without the `let` at `from`: the pinned edit does not see that use.
fn usage(body: Node<'_>, from: usize, name: &Span) -> Option<Usage> {
    let mut at = body;
    loop {
        if closure(at) && !at.range().contains(&from) {
            return None;
        }
        if at.kind() == N::TokenTree && opaque(at) {
            return None;
        }
        if child(at, N::TokenTree).is_some_and(|t| t.range().contains(&name.start)) {
            called(at).filter(|m| super::equal::MACROS.contains(m) && *m != "stringify")?;
        }
        let holds = |r: &Span| r.start <= name.start && name.end <= r.end;
        match at.children().find(|c| match c {
            Element::Node(n) => holds(&n.range()),
            Element::Token(_, r) => holds(r),
        })? {
            Element::Node(n) => at = n,
            Element::Token(Kind::Literal(_), _) => return Some(Usage::Captured),
            Element::Token(..) => break,
        }
    }
    // A field of a struct expression without a value.
    let before = slice(body, body.range().start..name.start).trim_end();
    let after = slice(body, name.end..body.range().end).trim_start();
    let alone = before.ends_with(['{', ',']) && after.starts_with(['}', ',']);
    match at.kind() {
        N::Aggregate if alone => Some(Usage::Shorthand),
        _ => Some(Usage::Plain),
    }
}
