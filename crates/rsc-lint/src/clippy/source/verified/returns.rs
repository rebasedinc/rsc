//! The value at the end of a function and of a block: `needless_return` and `let_and_return`.

use super::*;
use rsc_analysis::{Ty, Typed};

pub(super) const ROWS: &[Row] = &[
    Row(&[NEEDLESS], Check::Node(&[Form::Fn, Form::Closure], end)),
    Row(&["clippy::let_and_return"], Check::Node(&[Form::Block], bound_value)),
];

const NEEDLESS: &str = "clippy::needless_return";

/// The pinned `needless_return` on the body of a function or a closure: the last statement of a block, both branches of
/// an `if` and each arm of a `match`. An async block is no closure body here (yasna, corpus run 99).
fn end<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some(body) = child(n, N::Block).filter(|_| function(n)) {
        End { typed: cx.typed(n) }.block(body, &[], out);
    } else if n.kind() == N::Expression
        && !word(n, "async")
        && let Some(f) = cx.item.filter(|f| function(*f))
        && let Some(value) = n.child_nodes().last()
    {
        if word(value, "return") && one(value).is_none() {
            // A bare `return` that is the whole body becomes an empty block.
            out.add(NEEDLESS, "unneeded `return` statement", value.range())
                .replace(MACHINE, "{}");
        } else {
            End { typed: cx.typed(f) }.value(value, Vec::new(), None, out);
        }
    }
}

struct End<'x, 't> {
    typed: Option<&'x Typed<'t>>,
}

impl End<'_, '_> {
    // The edit removes `return` and each semicolon on the way, with the spaces around it on its line.
    fn block(&self, b: Node<'_>, semis: &[Span], out: &mut Output) {
        let last = b
            .child_nodes()
            .filter(|c| c.kind() != N::Attribute && src(*c) != ";")
            .last();
        let Some(s) = last.filter(|s| s.kind() == N::Statement && !word(*s, "let")) else {
            return;
        };
        let mut attributes = s.child_nodes().filter(|a| a.kind() == N::Attribute).peekable();
        let marked = attributes.peek().is_some();
        // Another configuration can have another end.
        if attributes.any(|a| src(a).starts_with("#[cfg")) {
            return;
        }
        let Some(e) = s.child_nodes().find(|c| c.kind() != N::Attribute) else {
            return;
        };
        // An attribute stands on a statement, so its `return` stays.
        if marked && word(e, "return") {
            return;
        }
        let mut semis = semis.to_vec();
        if word(s, ";") {
            let rest = slice(s, e.range().end..b.range().end);
            semis.push(e.range().end..e.range().end + rest.len() - rest.trim_start_matches([' ', ';']).len());
        }
        self.value(e, semis, None, out);
    }

    // `arm` tells for an arm of a `match` whether the `match` gives the unit value or another tuple.
    fn value(&self, e: Node<'_>, semis: Vec<Span>, arm: Option<bool>, out: &mut Output) {
        if let Some((_, then, other)) = branches(e) {
            self.block(then, &semis, out);
            if let Some(other) = other {
                self.value(other, semis, None, out);
            }
        } else if word(e, "match") && first(e).is_some_and(|value| value.range().start > e.range().start) {
            let unit = self
                .typed
                .and_then(|t| t.ty(e))
                .is_some_and(|ty| matches!(ty, Ty::Tuple(_)));
            for body in e
                .child_nodes()
                .skip(1)
                .filter(|c| !matches!(c.kind(), N::Pattern | N::Condition | N::Attribute))
            {
                self.value(body, semis.clone(), Some(unit), out);
            }
        } else if e.kind() == N::Block {
            self.block(e, &semis, out);
        } else if word(e, "unsafe")
            && let Some(b) = child(e, N::Block)
        {
            self.block(b, &semis, out);
        } else if word(e, "return") {
            let (span, value) = match one(e) {
                // The value would keep a guard until the end of the block, after the drop of its locals.
                Some(v)
                    if self
                        .typed
                        .is_some_and(|t| temporaries::kept(t, v, temporaries::Kept::Borrowed) == Some(true)) =>
                {
                    return;
                }
                Some(v) if block_like_left(v) => (e.range(), format!("({})", src(v))),
                Some(v) => (e.range(), src(v).to_owned()),
                None => match arm {
                    Some(true) => (e.range(), "()".into()),
                    Some(false) => return,
                    // A bare `return` takes the spaces before it with it.
                    None => {
                        let before = slice(e, 0..e.range().start);
                        (
                            before.trim_end_matches([' ', '\t', '\n']).len()..e.range().end,
                            String::new(),
                        )
                    }
                },
            };
            let parts = std::iter::once((span, value))
                .chain(semis.into_iter().map(|s| (s, String::new())))
                .collect();
            out.add(NEEDLESS, "unneeded `return` statement", e.range())
                .parts(MACHINE, parts);
        }
    }
}

/// Whether an operation, a call or an index starts with a block-like operand. At the start of a statement it needs
/// parentheses.
pub(super) fn block_like_left(v: Node<'_>) -> bool {
    let mut left = v;
    while (left.kind() == N::Binary || left.kind() == N::Postfix && ["(", "["].iter().any(|t| word(left, t)))
        && left.method_receiver().is_none()
        && let Some(a) = first(left)
    {
        left = bare(a);
    }
    left.range() != v.range()
        && (left.kind() == N::Block
            || ["if", "match", "unsafe", "loop", "while", "for", "const"]
                .iter()
                .any(|k| word(left, k)))
}

/// The pinned `let_and_return` on a block of a function body: a `let` whose value the block returns at once.
fn bound_value<'a>(cx: &Cx<'a>, block: Node<'a>, out: &mut Output) {
    let Some(f) = cx.item.filter(|f| function(*f)) else {
        return;
    };
    let parts: Vec<_> = block.child_nodes().filter(|c| c.kind() != N::Attribute).collect();
    let [.., declaration, end] = *parts.as_slice() else {
        return;
    };
    if [declaration, end].iter().any(|s| s.kind() != N::Statement)
        || !word(declaration, "let")
        || word(declaration, "else")
        || word(end, "let")
        || word(end, ";")
        || child(declaration, N::Attribute).is_some()
        || child(declaration, N::Type).is_some()
    {
        return;
    }
    let Some((pattern, value)) = binding(declaration) else {
        return;
    };
    let (attributes, rest): (Vec<_>, Vec<_>) = end.child_nodes().partition(|c| c.kind() == N::Attribute);
    let [returned] = *rest.as_slice() else { return };
    let same = bound(pattern).first().is_some_and(|(name, at)| {
        at.range() == pattern.range()
            && identifier(bare(returned))
            && symbol(slice(pattern, name.clone())) == symbol(src(bare(returned)))
    });
    if !same || !adjacent(declaration, returned, &attributes) {
        return;
    }
    let typed = cx.typed(f);
    // The driver gives no finding for the value of a macro of another crate.
    if called(value).is_some_and(|name| !cx.krate.types.defines_macro(name)) {
        return;
    }
    // Before Rust 2024, a borrow in the value would live until the end of the block.
    if value.edition() < rsc_syntax::Edition::E2024 && may_borrow(value, typed) {
        return;
    }
    // The compiler converts a returned pointer to a trait object. The analysis has no type for such an object.
    let object = || child(f, N::Type).is_some_and(|t| token(t, "dyn").is_some());
    let coerced = typed
        .and_then(|t| t.coerces(returned))
        .unwrap_or_else(|| cx.parents(block).next().is_some_and(function) && object());
    let text = match (src(value), bare(value).range() != value.range()) {
        (text, true) if coerced => format!("{text} as _"),
        (text, false) if coerced => format!("({text}) as _"),
        (text, false) if block_like_left(value) => format!("({text})"),
        (text, _) => text.to_owned(),
    };
    out.add(
        "clippy::let_and_return",
        "returning the result of a `let` binding from a block",
        returned.range(),
    )
    .parts(
        MACHINE,
        vec![(declaration.range(), String::new()), (returned.range(), text)],
    );
}

// Whether only white space stands between the `let` and the returned name, or the name has an attribute of a lint level.
fn adjacent(declaration: Node<'_>, returned: Node<'_>, attributes: &[Node<'_>]) -> bool {
    let level = |a: &Node<'_>| {
        ["allow", "warn", "deny", "forbid", "expect"].iter().any(|l| {
            src(*a)
                .strip_prefix("#[")
                .is_some_and(|t| t.starts_with(&format!("{l}(")))
        })
    };
    slice(returned, declaration.range().end..returned.range().start)
        .trim()
        .is_empty()
        || !attributes.is_empty() && attributes.iter().all(level)
}

// Whether a call in the value can give a type with a lifetime. The pinned rule reads the signature of each call.
fn may_borrow(value: Node<'_>, typed: Option<&Typed<'_>>) -> bool {
    value.descendants().any(|n| match n.kind() {
        N::Expression => called(n).is_some(),
        N::Postfix if src(n).ends_with(')') => {
            let variant = |t: &Typed<'_>| {
                first(n).is_some_and(|f| f.kind() == N::Path && t.variant(f).is_some() && n.method_receiver().is_none())
            };
            let owned = |t: &Typed<'_>| t.ty(n).is_some_and(|ty| t.borrows(&ty) == Some(false));
            !typed.is_some_and(|t| variant(t) || owned(t))
        }
        _ => false,
    })
}
