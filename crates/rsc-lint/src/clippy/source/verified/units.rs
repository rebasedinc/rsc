use super::*;
use rsc_analysis::{Ty, Typed};

/// The pinned `let_unit_value`: a `let` of a value of the unit type, or an assignment of one to `_`. The type of the
/// value must be known. A `cfg` in the statement can change that type in another build, so the rule skips it.
pub(super) fn check(f: Node<'_>, typed: &Typed<'_, '_>, out: &mut Output) {
    let Some(body) = child(f, N::Block) else { return };
    for n in body.descendants_pruned(|k| k == N::Item) {
        let (name, value) = match n.kind() {
            N::Statement if !word(n, "else") && child(n, N::Type).is_none_or(|t| src(t) == "_") => {
                let Some((pattern, value)) = binding(n) else { continue };
                if src(pattern).starts_with('(') {
                    continue;
                }
                let name = typed.locals().within(pattern.range()).next();
                (name.map(|(_, index)| (index, pattern.range())), value)
            }
            N::Binary => match op(n, "=") {
                Some((place, value)) if src(place) == "_" => (None, value),
                _ => continue,
            },
            _ => continue,
        };
        if src(bare(value)) == "()" || conditional(n) || typed.ty(value) != Some(Ty::Tuple(Vec::new())) {
            continue;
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
            continue;
        };
        // Each use of the binding becomes `()`. A name in a format string needs the binding, so its `let` stays.
        let mut parts = Vec::new();
        let mut captured = false;
        let mut known = true;
        for name in typed.locals().names(index).filter(|r| !pattern.contains(&r.start)) {
            match usage(body, whole.start, &name) {
                Some(Usage::Plain) => parts.push((name, "()".to_owned())),
                Some(Usage::Shorthand) => parts.push((name.end..name.end, ": ()".to_owned())),
                Some(Usage::Captured) => captured = true,
                None => known = false,
            }
        }
        if !known {
            continue;
        }
        let first = if captured {
            (value.range().start..value.range().start, format!("();\n{}", indent(n)))
        } else {
            (head, String::new())
        };
        parts.insert(0, first);
        hit.parts(MACHINE, parts);
    }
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
    let mut group = false;
    loop {
        if closure(at) && !at.range().contains(&from) {
            return None;
        }
        if at.kind() == N::TokenTree {
            group = true;
        } else if child(at, N::TokenTree).is_some_and(|t| t.range().contains(&name.start)) {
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
    // A field of a struct expression without a value. In the tokens of a macro the braces can also be a block.
    let before = slice(body, body.range().start..name.start).trim_end();
    let after = slice(body, name.end..body.range().end).trim_start();
    let alone = before.ends_with(['{', ',']) && after.starts_with(['}', ',']);
    match at.kind() {
        N::Aggregate if alone => Some(Usage::Shorthand),
        N::TokenTree if group && src(at).starts_with('{') && alone => None,
        _ => Some(Usage::Plain),
    }
}
