//! The values that an expression makes and keeps until its end, as the pinned `for_each_unconsumed_temporary` finds
//! them. The drop of such a value can have an effect, such as the unlock of a mutex.

use super::*;
use rsc_analysis::{SelfKind, Ty, Typed};

/// The methods without arguments that give a guard, in the standard library and in the common lock crates.
const GUARDS: [&str; 15] = [
    "blocking_lock",
    "blocking_read",
    "blocking_write",
    "borrow",
    "borrow_mut",
    "lock",
    "peek_mut",
    "read",
    "try_borrow",
    "try_borrow_mut",
    "try_lock",
    "try_read",
    "try_write",
    "upgradable_read",
    "write",
];

/// The methods with an argument that give an iterator with work in its drop.
const DRAINS: [&str; 3] = ["drain", "extract_if", "splice"];

/// Methods of the standard library that take their receiver by value. A method with the prefix `into` does it too.
const TAKES: [&str; 40] = [
    "all_equal",
    "and",
    "and_then",
    "chain",
    "cloned",
    "collect",
    "copied",
    "count",
    "cycle",
    "enumerate",
    "err",
    "expect",
    "expect_err",
    "filter",
    "filter_map",
    "flat_map",
    "flatten",
    "fold",
    "for_each",
    "fuse",
    "inspect",
    "last",
    "map",
    "map_err",
    "map_or",
    "map_or_else",
    "max",
    "min",
    "ok",
    "ok_or",
    "ok_or_else",
    "or",
    "or_else",
    "peekable",
    "rev",
    "sum",
    "unwrap",
    "unwrap_or",
    "unwrap_or_default",
    "unwrap_or_else",
];

/// The values that count.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kept {
    /// A value whose drop can have an effect, as in the pinned `leaks_droppable_temporary`.
    Droppable,
    /// Such a value that borrows from another value, as in the pinned
    /// `leaks_droppable_temporary_with_limited_lifetime`.
    Borrowed,
    /// A value whose drop does more than free memory, as in the pinned `any_temporaries_need_ordered_drop`.
    Ordered,
}

/// Whether an expression keeps such a value until its end. `None` when a type is unknown.
pub(super) fn kept(typed: &Typed<'_, '_>, e: Node<'_>, kind: Kept) -> Option<bool> {
    let mut walk = Walk {
        typed,
        kind,
        found: false,
        known: true,
    };
    walk.visit(e, true);
    if walk.found {
        Some(true)
    } else {
        walk.known.then_some(false)
    }
}

/// Whether a value holds only numbers. The function does not have to state their type.
pub(super) fn numeric(typed: &Typed<'_, '_>, n: Node<'_>) -> bool {
    let Some(n) = typed.origin(n) else { return false };
    // The parser limits the depth of a tree, so the recursion has a bound.
    typed.digits(n).is_some()
        || match n.kind() {
            N::Postfix if src(n).ends_with('?') => first(n).is_some_and(|v| numeric(typed, v)),
            N::Postfix if n.method_receiver().is_some() => n.method_receiver().is_some_and(|list| typed.literals(list)),
            N::Postfix if src(n).ends_with(')') => {
                first(n).is_some_and(|path| typed.variant(path).is_some()) && arg(n).is_some_and(|v| numeric(typed, v))
            }
            _ => false,
        }
}

struct Walk<'t, 'a, 'x> {
    typed: &'x Typed<'t, 'a>,
    kind: Kept,
    found: bool,
    known: bool,
}

impl Walk<'_, '_, '_> {
    fn answer(&mut self, kept: Option<bool>) {
        self.found |= kept == Some(true);
        self.known &= kept.is_some();
    }

    // A value that the expression keeps.
    fn keep(&mut self, n: Node<'_>) {
        let known = self.typed.ty(n).and_then(|ty| {
            let drops = match ty {
                Ty::Std("Iterator", _) if lazy(n) => Some(false),
                _ if self.kind == Kept::Ordered => self.typed.ordered_drop(&ty),
                _ => self.typed.significant_drop(&ty),
            };
            if self.kind != Kept::Borrowed || drops == Some(false) {
                return drops;
            }
            match self.typed.borrows(&ty) {
                Some(true) => drops,
                other => other,
            }
        });
        let own = known.or_else(|| guard(n).then_some(true));
        self.answer(own.or_else(|| numeric(self.typed, n).then_some(false)));
    }

    // The parser limits the depth of a tree, so the recursion has a bound. `moved` tells that the value moves to a new
    // owner.
    fn visit(&mut self, e: Node<'_>, moved: bool) {
        let e = unwrapped(e);
        let parts: Vec<_> = e.child_nodes().filter(|c| c.kind() != N::Attribute).collect();
        match e.kind() {
            N::Path => {
                if !moved && self.unit(e) {
                    self.keep(e);
                }
            }
            N::Prefix => {
                if let Some((operator, value)) = references::prefix(e) {
                    let takes = matches!(operator, "-" | "!");
                    if takes && !moved {
                        self.keep(e);
                    }
                    self.visit(value, takes);
                }
            }
            N::Postfix => self.postfix(e, &parts, moved),
            N::Binary | N::LetChain | N::Range => {
                if !moved {
                    self.keep(e);
                }
                let operator = parts.iter().find(|p| p.kind() == N::Operator).map_or("", |o| src(*o));
                // An operator on other types than the primitive ones compares two references.
                let compares = matches!(operator, "==" | "!=" | "<" | "<=" | ">" | ">=");
                let assigns = operator.ends_with('=') && !compares && operator != "..=";
                for (i, part) in parts.iter().enumerate() {
                    if !matches!(part.kind(), N::Operator | N::Type) {
                        self.visit(*part, !(compares || assigns && i == 0));
                    }
                }
            }
            N::Aggregate => {
                if !moved {
                    self.keep(e);
                }
                // `[value; count]` makes its value in a place of its own.
                if !(src(e).starts_with('[') && word(e, ";")) {
                    let named = usize::from(src(e).ends_with('}'));
                    let base = src(e).contains("..").then(|| parts.len().saturating_sub(1));
                    for (i, part) in parts.iter().enumerate().skip(named) {
                        self.visit(*part, base != Some(i));
                    }
                }
            }
            N::Block => {
                if !moved {
                    self.keep(e);
                }
                if let Some(value) = result(e) {
                    self.visit(value, true);
                }
            }
            N::Let => {
                if let Some(value) = parts.last() {
                    self.visit(*value, false);
                }
            }
            N::Condition => {
                if let Some(test) = one(e) {
                    self.visit(test, true);
                }
            }
            N::Expression => self.expression(e, &parts, moved),
            _ => {}
        }
    }

    fn postfix(&mut self, e: Node<'_>, parts: &[Node<'_>], moved: bool) {
        let Some(&base) = parts.first() else { return };
        if let Some(receiver) = e.method_receiver() {
            if !moved {
                self.keep(e);
            }
            let name = method_name(e).unwrap_or_default();
            let own = self.typed.ty(receiver);
            let takes = own.as_ref().and_then(|ty| self.typed.inherent(ty, name)).map_or_else(
                || TAKES.contains(&name) || name.starts_with("into"),
                |kind| kind == SelfKind::Value,
            );
            self.visit(receiver, takes);
        } else if src(e).ends_with(')') {
            if !moved {
                self.keep(e);
            }
            self.visit(base, true);
        } else if word(e, "await") {
            if !moved {
                self.keep(e);
            }
            // The compiler matches on the future. A future with a borrow keeps it until the end.
            let future = self.future(base);
            self.answer(future);
            self.visit(base, true);
        } else if src(e).ends_with('?') {
            if !moved {
                self.keep(e);
            }
            // The compiler matches on the operand of `?`.
            self.keep(base);
            self.visit(base, true);
        } else {
            self.visit(base, false);
        }
        for value in parts.iter().skip(1).filter(|p| p.kind() != N::Operator) {
            self.visit(*value, true);
        }
    }

    // Whether an awaited value is a future with a lifetime. An `async` function takes the lifetime of each argument.
    fn future(&self, base: Node<'_>) -> Option<bool> {
        if self.kind != Kept::Borrowed || base.method_receiver().is_some() {
            return Some(true);
        }
        if base.kind() != N::Postfix || !src(base).ends_with(')') {
            return None;
        }
        let mut known = true;
        for value in base.child_nodes().skip(1) {
            match self.typed.ty(value).and_then(|ty| self.typed.borrows(&ty)) {
                Some(true) => return Some(true),
                Some(false) => {}
                None if src(value).starts_with('&') => return Some(true),
                None => known = known && value.kind() == N::Literal,
            }
        }
        known.then_some(false)
    }

    fn expression(&mut self, e: Node<'_>, parts: &[Node<'_>], moved: bool) {
        if closure(e) || word(e, "const") {
            return;
        }
        if let Some(name) = called(e) {
            if !equal::MACROS.contains(&name) {
                self.known = false;
            } else if !moved {
                self.keep(e);
            }
            // `matches!` is a `match` on its first argument.
            if name == "matches"
                && let Some(value) = child(e, N::TokenTree).and_then(first)
            {
                self.visit(value, false);
            }
            return;
        }
        if ["return", "break", "continue", "loop", "while", "for"]
            .iter()
            .any(|k| word(e, k))
        {
            return;
        }
        if !moved {
            self.keep(e);
        }
        let scrutinee = word(e, "match");
        for (i, part) in parts.iter().enumerate() {
            if !scrutinee || i == 0 {
                self.visit(*part, !scrutinee);
            }
        }
    }

    // Whether a path names a unit struct, so that its use makes a value.
    fn unit(&self, path: Node<'_>) -> bool {
        let at = path.range().start;
        self.typed.locals().at(at).is_none()
            && !self.typed.constant(path)
            && !self.typed.global(at, src(path))
            && matches!(self.typed.ty(path), Some(Ty::Local(..)))
    }
}

// Whether the methods of a value show that it is a guard: a method that gives one, then only methods that take it out
// of its `Result` or `Option`.
fn guard(n: Node<'_>) -> bool {
    let mut n = bare(n);
    // The parser limits the depth of a tree.
    loop {
        if let Some(receiver) = n.method_receiver() {
            let name = method_name(n).unwrap_or_default();
            if DRAINS.contains(&name) || GUARDS.contains(&name) && arg(n).is_none() {
                return true;
            }
            if !matches!(name, "expect" | "map_err" | "ok" | "unwrap" | "unwrap_or_else") {
                return false;
            }
            n = bare(receiver);
        } else if n.kind() == N::Postfix && (src(n).ends_with('?') || word(n, "await")) {
            let Some(base) = first(n) else { return false };
            n = bare(base);
        } else {
            return false;
        }
    }
}

// Whether an iterator reads a borrowed sequence, so that its drop has no effect.
fn lazy(n: Node<'_>) -> bool {
    const SOURCES: [&str; 14] = [
        "bytes",
        "char_indices",
        "chars",
        "chunks",
        "chunks_exact",
        "iter",
        "iter_mut",
        "keys",
        "lines",
        "split",
        "split_whitespace",
        "values",
        "values_mut",
        "windows",
    ];
    const ADAPTERS: [&str; 13] = [
        "cloned",
        "copied",
        "enumerate",
        "filter",
        "filter_map",
        "fuse",
        "map",
        "rev",
        "skip",
        "skip_while",
        "step_by",
        "take",
        "take_while",
    ];
    let mut n = bare(n);
    // The parser limits the depth of a tree.
    while let Some(receiver) = n.method_receiver() {
        let name = method_name(n).unwrap_or_default();
        if SOURCES.contains(&name) {
            return true;
        }
        if !ADAPTERS.contains(&name) {
            return false;
        }
        n = bare(receiver);
    }
    false
}
