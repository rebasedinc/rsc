//! The pinned rule `unused_io_amount`: a `read` or a `write` whose number of bytes the code drops.

use super::*;
use rsc_analysis::{Ty, Typed, Types};
use rsc_resolve::Named;
use std::collections::BTreeSet;

/// The methods of a result that the pinned rule goes through.
const RESULTS: [&str; 9] = [
    "expect",
    "is_err",
    "is_ok",
    "ok",
    "or",
    "or_else",
    "unwrap",
    "unwrap_or",
    "unwrap_or_else",
];

pub(super) fn run(root: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    let Some(types) = exports.types else { return };
    // An implementation of these traits knows more about its calls.
    let own: BTreeSet<_> = nodes(root, N::Item)
        .filter(|i| word(*i, "impl"))
        .filter(|i| {
            ["io::Read", "io::Write"]
                .iter()
                .any(|t| types.of_trait(exports.file, *i, t))
        })
        .flat_map(|i| items(i).map(|m| m.range().start))
        .collect();
    for f in nodes(root, N::Item).filter(|f| function(*f) && !own.contains(&f.range().start)) {
        let calls = |b: &Node<'_>| src(*b).contains(".read") || src(*b).contains(".write");
        let Some(body) = child(f, N::Block).filter(calls) else {
            continue;
        };
        let Some(typed) = exports.typed(f) else { continue };
        let calls = Calls {
            root,
            types,
            typed: &typed,
        };
        for block in body
            .descendants_pruned(|k| k == N::Item)
            .filter(|n| n.kind() == N::Block)
        {
            let last = block.child_nodes().last().map(|s| s.range());
            for s in block
                .child_nodes()
                .filter(|s| s.kind() == N::Statement && !word(*s, "let"))
            {
                // The value of the block can go to its user. Only its branches drop the amount.
                let Some(e) = s.child_nodes().last().filter(|e| {
                    let e = unwrapped(*e);
                    word(s, ";") || Some(s.range()) == last && (word(e, "if") || word(e, "match"))
                }) else {
                    continue;
                };
                calls.check(e, out);
            }
        }
    }
}

struct Calls<'a, 'n> {
    root: Node<'n>,
    types: &'a Types<'a>,
    typed: &'a Typed<'a, 'a>,
}

impl Calls<'_, '_> {
    fn check(&self, e: Node<'_>, out: &mut Output) {
        const RULE: &str = "clippy::unused_io_amount";
        let inner = unwrapped(e);
        if let Some((condition, _, _)) = branches(inner) {
            if let Some(pattern) =
                child(condition, N::Pattern).filter(|p| condition.kind() == N::Let && self.ignores(*p))
                && let Some(message) = condition.child_nodes().last().and_then(|v| self.amount(v))
            {
                out.add(RULE, message, condition.range()).also(pattern.range());
            }
        } else if inner.kind() == N::Expression && word(inner, "match") {
            let Some(value) = first(inner) else { return };
            let Some([a, b]) = maps::arms(inner).and_then(|all| <[_; 2]>::try_from(all).ok()) else {
                return;
            };
            // An arm that panics or that has a guard handles the result.
            let used = |arm: &maps::Arm<'_>| {
                arm.guard.is_some() || matches!(called(unblocked(arm.body)), Some("panic" | "unreachable"))
            };
            if used(&a) || used(&b) {
                return;
            }
            for (ok, error) in [(a.pattern, b.pattern), (b.pattern, a.pattern)] {
                if let Some(ok) = ok.filter(|p| self.ignores(*p))
                    && error.and_then(|p| self.part(p, "Err")).is_some_and(|e| src(e) != "..")
                    && let Some(message) = self.amount(value)
                {
                    out.add(RULE, message, value.range()).also(ok.range());
                }
            }
        } else if let Some(message) = self.amount(inner) {
            out.add(RULE, message, e.range());
        }
    }

    // `Ok(_)` or `Ok(..)`.
    fn ignores(&self, p: Node<'_>) -> bool {
        self.part(p, "Ok").is_some_and(|v| matches!(src(v), "_" | ".."))
    }

    // The only part of a pattern of this variant.
    fn part<'p>(&self, p: Node<'p>, variant: &str) -> Option<Node<'p>> {
        let mut parts = p.child_nodes();
        let (Some(path), Some(part), None) = (parts.next(), parts.next(), parts.next()) else {
            return None;
        };
        (part.kind() == N::Pattern && self.typed.variant(path) == Some(variant)).then_some(part)
    }

    // The message for an expression that gives only the result of a `read` or a `write`.
    fn amount(&self, e: Node<'_>) -> Option<&'static str> {
        let mut e = unwrapped(e);
        while e.kind() == N::Expression && word(e, "match") {
            e = unwrapped(first(e)?);
        }
        if e.kind() == N::Postfix && src(e).ends_with('?') {
            e = unwrapped(first(e)?);
        } else if word(e, "await") {
            // The pinned rule reads the call of a future only below another call or `?`.
            return None;
        }
        while method_name(e).is_some_and(|m| RESULTS.contains(&m)) {
            e = unwrapped(e.method_receiver()?);
        }
        if e.kind() == N::Postfix && word(e, "await") {
            e = unwrapped(first(e)?);
        }
        let method = method_name(e)?;
        let (reads, message) = match method {
            "read" | "read_vectored" => (true, "read amount is not handled"),
            "write" | "write_vectored" => (false, "written amount is not handled"),
            _ => return None,
        };
        let receiver = e.method_receiver()?;
        let traits = self.typed.traits(receiver);
        let known = if traits.is_empty() {
            self.implemented(receiver, method, reads)
        } else {
            traits.iter().any(|t| self.bounded(t, reads))
        };
        known.then_some(message)
    }

    // Whether a trait gives the method of `std::io`, or the one of an extension trait of `futures` or `tokio` that the
    // file imports.
    fn bounded(&self, path: &str, reads: bool) -> bool {
        let (module, name) = path.rsplit_once("::").unwrap_or(("std::io", path));
        if module == "std::io" {
            return if reads {
                matches!(name, "Read" | "BufRead")
            } else {
                name == "Write"
            };
        }
        let extension = match name {
            "AsyncRead" | "AsyncBufRead" | "AsyncReadExt" if reads => "AsyncReadExt",
            "AsyncWrite" | "AsyncWriteExt" if !reads => "AsyncWriteExt",
            _ => return false,
        };
        let from: &[&str] = match path.split("::").next() {
            Some("tokio") => &["tokio"],
            Some("futures" | "futures_util" | "futures_io") => &["futures", "futures_util"],
            _ => return false,
        };
        nodes(self.root, N::Item).filter(|i| word(*i, "use")).any(|i| {
            let mut names = i.tokens().filter(|(k, _)| *k == Kind::Ident).map(|(_, r)| slice(i, r));
            names.next().is_some_and(|n| from.contains(&n)) && (word(i, "*") || names.any(|n| n == extension))
        })
    }

    // Whether a type implements the trait of `std::io` that the scope names, without a method of its own.
    fn implemented(&self, receiver: Node<'_>, method: &str, reads: bool) -> bool {
        let name = if reads { "Read" } else { "Write" };
        let scoped = match self.typed.named(receiver.range().start, &[name], false) {
            Some(Named::Foreign(path)) => path.strip_prefix("std::io::") == Some(name),
            Some(Named::Glob(true)) => true,
            _ => false,
        };
        let Some(ty) = self.typed.ty(receiver).filter(|_| scoped) else {
            return false;
        };
        let byte = |t: &Ty| matches!(t, Ty::Std("u8", _));
        match ty.peeled() {
            Ty::Std("File", _) => true,
            Ty::Slice(element) => byte(element),
            Ty::Std("Vec", arguments) => !reads && arguments.first().is_some_and(byte),
            own @ Ty::Local(..) => {
                self.types.associated(own, method).is_empty() && self.types.implements(own, &format!("io::{name}"))
            }
            _ => false,
        }
    }
}
