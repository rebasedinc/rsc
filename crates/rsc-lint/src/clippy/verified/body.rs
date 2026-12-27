//! The function around an expression, with its types and the facts of the crate, as the ports of the passes on
//! expressions read them.

use super::*;
use rsc_analysis::{Ty, Typed};
use rsc_resolve::Named;

/// The function, the constant or the static around an expression.
#[derive(Clone, Copy)]
pub(super) struct Body<'a> {
    pub(super) cx: Cx<'a>,
    pub(super) function: Node<'a>,
    pub(super) typed: &'a Typed<'a>,
}

impl<'a> std::ops::Deref for Body<'a> {
    type Target = Cx<'a>;

    fn deref(&self) -> &Cx<'a> {
        &self.cx
    }
}

/// A value that `Some`, `None`, `Ok` or `Err` constructs.
pub(super) struct Constructed<'a> {
    pub(super) variant: &'static str,
    pub(super) value: Option<Node<'a>>,
    /// The path states the type of the value, as `Some::<u8>(1)`.
    pub(super) stated: bool,
}

impl<'a> Body<'a> {
    /// The body of an item. Code without facts has none.
    pub(super) fn of(cx: &Cx<'a>, function: Node<'a>) -> Option<Self> {
        let typed = cx.typed(function)?;
        Some(Self {
            cx: *cx,
            function,
            typed,
        })
    }

    /// The nodes around an expression up to the item of the body, the innermost first.
    pub(super) fn parents<'n>(&self, n: Node<'n>) -> impl Iterator<Item = Node<'n>> + use<'n, 'a> {
        self.between(self.function, n)
    }

    /// The same nodes without parentheses.
    pub(super) fn around<'n>(&self, n: Node<'n>) -> impl Iterator<Item = Node<'n>> + use<'n, 'a> {
        self.parents(n).filter(|p| bare(*p).range() == p.range())
    }

    /// An expression and the nodes around it up to the item that holds it, the innermost first. For an argument of a
    /// macro, these are the nodes after the expansion.
    pub(super) fn context<'b>(&'b self, n: Node<'a>) -> impl Iterator<Item = Node<'a>> + use<'a, 'b> {
        let argument = self.parents(n).any(|p| p.kind() == N::Argument);
        let expanded = argument.then(|| self.krate.types.around(self.file, &n.range()));
        let mut open = true;
        let expanded = expanded.into_iter().flatten().map(|(_, p)| p);
        let mut expanded = expanded
            .take_while(move |p| std::mem::replace(&mut open, p.kind() != N::Item))
            .peekable();
        let written = expanded
            .peek()
            .is_none()
            .then(|| std::iter::once(n).chain(self.parents(n)));
        expanded.chain(written.into_iter().flatten())
    }

    /// The constant, the static, the `const` block or the constant function around an expression, when no closure there
    /// holds it.
    pub(super) fn constant(&self, n: Node<'a>) -> Option<Node<'a>> {
        let place = self.context(n).skip(1).find(|p| closure(*p) || const_context(*p));
        place.filter(|p| !closure(*p))
    }

    /// Whether an expression stands in the length of an array.
    pub(super) fn in_length(&self, n: Node<'a>) -> bool {
        let mut around = self.context(n).zip(self.context(n).skip(1));
        around.any(|(inner, p)| {
            let repeats = || p.kind() == N::Aggregate && word(p, ";");
            p.kind() == N::Type || repeats() && arg(p).is_some_and(|l| l.range().start <= inner.range().start)
        })
    }

    /// Whether an expression stands in a constant, a static, a `const` block or the length of an array, and not in a
    /// closure there.
    pub(super) fn compiled(&self, n: Node<'a>) -> bool {
        self.constant(n).is_some_and(|p| !function(p)) || self.in_length(n)
    }

    /// The type of an expression, or the type that its place states.
    pub(super) fn value(&self, n: Node<'a>) -> Option<Ty> {
        self.typed
            .ty(n)
            .filter(certain)
            .or_else(|| self.typed.expected(n).map(|e| e.ty))
    }

    /// The value of a number that no constant of the crate and no size of the target decides, as the pinned `eval_local`
    /// reads it.
    pub(super) fn counted(&self, n: Node<'a>) -> Option<i128> {
        self.typed.integer(n).filter(|_| self.typed.fixed(n))
    }

    /// The name of the standard type of an expression.
    pub(super) fn standard(&self, n: Node<'a>) -> Option<&'static str> {
        match self.typed.ty(n)? {
            Ty::Std(name, _) => Some(name),
            _ => None,
        }
    }

    /// Whether a path names this item of the standard library, by its path without the name of the crate.
    pub(super) fn foreign(&self, path: Node<'a>, whole: &str) -> bool {
        let names = defaults::words(path);
        path.kind() == N::Path
            && match self.typed.named(path.range().start, &names, true) {
                Some(Named::Foreign(found)) => ["std::", "core::", "alloc::"]
                    .iter()
                    .any(|c| found.strip_prefix(c) == Some(whole)),
                // The prelude holds these functions of `mem`.
                Some(Named::Free) => {
                    let [name] = names[..] else { return false };
                    matches!(name, "align_of" | "align_of_val" | "drop" | "size_of" | "size_of_val")
                        && whole.strip_prefix("mem::") == Some(name)
                }
                _ => false,
            }
    }

    /// Whether the definition of the type that a path names stands below a `cfg`. An item of a macro and one of another
    /// crate do not show their attributes.
    pub(super) fn gated(&self, path: Node<'a>) -> Option<bool> {
        if rsc_analysis::INTEGERS.contains(&src(path)) || matches!(src(path), "f32" | "f64" | "Self") {
            return Some(false);
        }
        let gate = |a: Node<'_>| a.kind() == N::Attribute && src(a).starts_with("#[cfg");
        let library = |name: String| ["std::", "core::", "alloc::"].iter().any(|c| name.starts_with(c));
        match self.typed.named(path.range().start, &defaults::words(path), false)? {
            Named::Local(file, start) => self.definition(file, start).map(|d| d.child_nodes().any(gate)),
            Named::Foreign(name) => library(name).then_some(false),
            Named::Free | Named::Glob(_) => None,
        }
    }

    /// The type of the elements of a slice, an array or a `Vec`, also behind references.
    pub(super) fn sliced(&self, n: Node<'a>) -> Option<Ty> {
        match self.typed.ty(n)?.peeled() {
            Ty::Slice(item) | Ty::Array(item, _) => Some((**item).clone()),
            Ty::Std("Vec", args) => args.first().cloned(),
            _ => None,
        }
    }

    /// Whether a pattern is `_`, or a name that starts with `_` and has no use.
    pub(super) fn ignores(&self, p: Node<'a>) -> bool {
        let locals = self.typed.locals();
        let unused = |i| locals.names(i).count() == 1;
        src(p) == "_" || identifier(p) && src(p).starts_with('_') && locals.at(p.range().start).is_some_and(unused)
    }

    /// The name in the declaration of the local that a path or its fields name.
    pub(super) fn declaration(&self, n: Node<'a>) -> Option<Span> {
        let mut at = unwrapped(n);
        // Each step enters a child, so the depth of the tree bounds the loop.
        while at.kind() == N::Postfix && !src(at).ends_with([')', ']', '?']) {
            at = unwrapped(first(at)?);
        }
        let locals = self.typed.locals();
        let index = locals.at(at.range().start).filter(|_| identifier(at))?;
        Some(locals.get(index)?.name.clone())
    }

    /// The name in the declaration without `mut` of the local that a path or its fields name.
    pub(super) fn immutable(&self, n: Node<'a>) -> Option<Span> {
        self.declaration(n)
            .filter(|name| !slice(n, 0..name.start).trim_end().ends_with("mut"))
    }

    /// Whether the function can use the local of a path after it. Another place counts as used.
    pub(super) fn used_after(&self, n: Node<'a>) -> bool {
        let locals = self.typed.locals();
        let Some(index) = locals.at(n.range().start).filter(|_| identifier(n)) else {
            return true;
        };
        let declared = locals.get(index).map_or(0, |l| l.name.start);
        // A loop and a closure can run the use again.
        let again = self.parents(n).any(|p| {
            let repeats = closure(p) || ["loop", "while", "for"].iter().any(|w| word(p, w));
            p.kind() == N::Expression && repeats && !p.range().contains(&declared)
        });
        again || locals.names(index).any(|r| r.start > n.range().start)
    }

    /// The value of an expression: itself, or the value of the immutable local that it names.
    pub(super) fn initial(&self, n: Node<'a>) -> Node<'a> {
        let mut at = unwrapped(n);
        // A chain of locals ends at the first one that the function declares.
        for _ in 0..16 {
            let locals = self.typed.locals();
            let Some(local) = locals
                .at(at.range().start)
                .and_then(|i| locals.get(i))
                .filter(|_| identifier(at))
            else {
                break;
            };
            let before = slice(at, self.function.range().start..local.name.start).trim_end();
            let value = local.value.clone().filter(|_| before.ends_with("let"));
            let Some(value) = value.and_then(|r| spanning(self.function, &r)) else {
                break;
            };
            at = unwrapped(value);
        }
        at
    }

    /// The variant of `Option` or `Result` that an expression constructs.
    pub(super) fn constructed(&self, n: Node<'a>) -> Option<Constructed<'a>> {
        let n = unwrapped(n);
        let value = arg(n).filter(|_| n.kind() == N::Postfix && src(n).ends_with(')') && n.child_nodes().count() == 2);
        let path = if value.is_some() { first(n)? } else { n };
        let variant = self.typed.variant(path).filter(|_| path.kind() == N::Path)?;
        if value.is_some() == (variant == "None") {
            return None;
        }
        let index = usize::from(variant == "Err");
        let stated = child(path, N::Generics)
            .and_then(|g| g.child_nodes().filter(|t| t.kind() == N::Type).nth(index))
            .is_some_and(|t| src(t) != "_");
        Some(Constructed { variant, value, stated })
    }
}

/// The outermost expression of a function with this range.
pub(super) fn spanning<'a>(root: Node<'a>, range: &Span) -> Option<Node<'a>> {
    let mut at = root;
    // Each step enters a child, so the depth of the tree bounds the loop.
    while at.range() != *range {
        at = at
            .child_nodes()
            .find(|c| c.range().start <= range.start && range.end <= c.range().end)?;
    }
    Some(at)
}
