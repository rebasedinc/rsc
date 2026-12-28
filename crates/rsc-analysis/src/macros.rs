//! The rules of the macros that other crates can call. The record of a crate holds the text of each one, and the
//! expansion of a crate reads the text for each call of a macro of another crate.

use std::borrow::Cow;

use rsc_resolve::expand::{Foreign, Outside};
use rsc_syntax::{Edition, Kind as Token, NodeKind as N, is_identifier_continue};

use crate::{
    lower::{Site, Source},
    store::*,
    typed::syntax::{child, words},
};

/// The items of a `thread_local!` call. The rules of the library also give the storage, which depends on the platform and
/// which no code can name.
const THREAD_LOCAL: &str = "{
    () => {};
    ($(#[$($a:tt)*])* $v:vis static $n:ident: $t:ty = const $i:block $(; $($rest:tt)*)?) => {
        $(#[$($a)*])* $v const $n: ::std::thread::LocalKey<$t> = loop { const _: $t = $i; };
        $(::std::thread_local! { $($rest)* })?
    };
    ($(#[$($a:tt)*])* $v:vis static $n:ident: $t:ty = $i:expr $(; $($rest:tt)*)?) => {
        $(#[$($a)*])* $v const $n: ::std::thread::LocalKey<$t> = loop { fn _init() -> $t { $i } };
        $(::std::thread_local! { $($rest)* })?
    };
}";
/// The value of a `pin!` call. The library keeps its value in a `super let`.
const PIN: &str = "{ ($e:expr $(,)?) => { unsafe { ::core::pin::Pin::new_unchecked(&mut { $e }) } }; }";
/// The value of a `ready!` call.
const READY: &str = "{ ($e:expr) => { match $e {
    ::core::task::Poll::Ready(t) => t,
    ::core::task::Poll::Pending => return ::core::task::Poll::Pending,
} }; }";

impl Source<'_> {
    /// The rules of a macro of the crate: its group without comments, with one space where the source has a gap. `None` for
    /// a `macro` item, and for rules that have the `$crate` of a macro of another crate.
    pub(crate) fn rules(&self, site: Site) -> Option<String> {
        let start = self.ast(site.file).lo(site.id) as usize;
        let mut item = self.krate.files().nth(site.file as usize)?.1.root();
        while item.kind() != N::Item || item.range().start != start {
            item = item.child_nodes().find(|n| n.range().contains(&start))?;
        }
        let ("macro_rules", Some(group)) = (words(item).next()?.1, child(item, N::TokenTree)) else {
            return None;
        };
        let mut attributes = item.child_nodes().filter(|n| n.kind() == N::Attribute);
        let local = attributes.any(|n| {
            n.slice(n.range())
                .is_some_and(|text| text.contains("local_inner_macros"))
        });
        let (mut tokens, mut gap) = (Vec::new(), false);
        for (kind, range) in group.tokens() {
            let blank = matches!(kind, Token::Whitespace | Token::LineComment(_) | Token::BlockComment(_));
            if !blank {
                tokens.push((kind, group.slice(range.clone())?, gap, range.start));
            }
            gap = blank;
        }
        let (mut out, mut last) = (String::new(), "");
        for (i, &(kind, text, gap, start)) in tokens.iter().enumerate() {
            if text.starts_with('$') && text != "$" {
                return None;
            }
            let ends = [last.chars().last(), text.chars().next()];
            if gap || ends.iter().all(|end| end.is_some_and(is_identifier_continue)) {
                out.push(' ');
            }
            let next = |n: usize| tokens.get(i + n).map_or("", |token| token.1);
            if matches!(last, "$" | ":") {
                // The path or the variable already says what the name means.
            } else if text == "crate" && self.place(site.file, row(start)) == NO {
                // Another macro of the crate wrote these rules, and its own `$crate` is here.
                out.push('$');
            } else if local && kind == Token::Ident && next(1) == "!" && matches!(next(2), "(" | "[" | "{") {
                out.push_str("$crate::");
            }
            out.push_str(text);
            last = text;
        }
        Some(out)
    }
}

impl Outside for Store {
    /// The engine knows most macros of the standard library by their name, so another path to one gives a call with that
    /// name.
    fn macro_at(&self, path: &str) -> Option<Foreign<'_>> {
        let (path, own) = match path {
            "std::thread_local" | "std::prelude::v1::thread_local" => ("std::thread_local", Some(THREAD_LOCAL)),
            "std::pin::pin" | "core::pin::pin" => (path, Some(PIN)),
            "std::task::ready" | "core::task::ready" => (path, Some(READY)),
            _ if matches!(path.split("::").next(), Some("std" | "core" | "alloc")) => return None,
            _ => (path, None),
        };
        let d = self.paths(path).into_iter().find(|d| self.kind(*d) == Kind::Macro)?;
        let ((root, _), std) = (self.krate(d), self.known("crate std"));
        let editions = [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024];
        let (rules, edition) = match self.def(d).of {
            _ if let Some(own) = own => (Cow::Borrowed(own), Edition::E2024),
            NO if std != NO && self.krate(std).0 == root => {
                let rules = format!("{{($($t:tt)*)=>{{::std::{}!($($t)*)}}}}", self.text(d));
                (Cow::Owned(rules), Edition::E2024)
            }
            NO => return None,
            rules => (
                Cow::Borrowed(self.names.text(rules)),
                editions[self.lifetimes(root) as usize],
            ),
        };
        Some(Foreign {
            definition: d as usize,
            rules,
            edition,
            root: format!("${root}").into(),
        })
    }

    fn only_macro(&self, path: &str) -> bool {
        !self.lacks(path) && self.paths(path).iter().all(|d| self.kind(*d) == Kind::Macro)
    }
}
