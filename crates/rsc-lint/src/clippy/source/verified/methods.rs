//! The pinned `methods` pass: the rules on a call of a method, by the name of the method and in the order of that pass.
//! A rule stays silent when the types of the function do not show a fact that it needs.

use super::options::{mentions, plain_binding};
use super::*;
use rsc_analysis::{Ty, Typed};

mod identity;
mod iterators;
mod options;
mod owned;

/// A call of a method.
struct Call<'a> {
    node: Node<'a>,
    name: &'a str,
    /// The name of the method in the source.
    member: Span,
    receiver: Node<'a>,
    args: Vec<Node<'a>>,
}

impl<'a> Call<'a> {
    fn any(n: Node<'a>) -> Option<Self> {
        let node = unwrapped(n);
        Some(Self {
            node,
            name: method_name(node)?,
            member: first(node).and_then(ident)?,
            receiver: node.method_receiver()?,
            args: node.child_nodes().skip(1).collect(),
        })
    }

    /// A call whose receiver and arguments no macro writes.
    fn of(n: Node<'a>) -> Option<Self> {
        Self::any(n).filter(Self::plain)
    }

    fn plain(&self) -> bool {
        let mut operands = std::iter::once(&self.receiver).chain(&self.args);
        !operands.any(|v| called(unwrapped(*v)).is_some())
    }

    /// The call from the name of the method.
    fn tail(&self) -> Span {
        self.member.start..self.node.range().end
    }
}

/// A closure that is no coroutine.
struct Closure<'a> {
    node: Node<'a>,
    parameters: Vec<Node<'a>>,
    /// The stated type of the result. The type `_` states none.
    result: Option<Node<'a>>,
    body: Node<'a>,
}

impl<'a> Closure<'a> {
    fn of(n: Node<'a>) -> Option<Self> {
        let node = unwrapped(n);
        if !closure(node) || word(node, "async") {
            return None;
        }
        Some(Self {
            node,
            parameters: params(node).map(|p| child(p, N::Pattern)).collect::<Option<_>>()?,
            result: child(node, N::Type).filter(|t| src(*t) != "_"),
            body: node.child_nodes().last()?,
        })
    }

    /// The closure before its body, as `move |x| -> u8`.
    fn header(&self) -> &'a str {
        let (start, body) = (self.node.range().start, self.body.range().start);
        let bar = self.node.children().filter_map(|c| match c {
            Element::Token(_, r) if r.end <= body && slice(self.node, r.clone()).ends_with('|') => Some(r.end),
            _ => None,
        });
        let end = child(self.node, N::Type).map(|t| t.range().end).or_else(|| bar.last());
        slice(self.node, start..end.unwrap_or(body))
    }

    /// Whether the body uses no parameter.
    fn constant(&self) -> bool {
        let mut names = self.parameters.iter().flat_map(|p| bound(*p));
        names.all(|(token, n)| !mentions(self.body, symbol(slice(n, token))))
    }

    /// Whether each parameter is a name or `_`, so that no pattern states a type.
    fn plain(&self) -> bool {
        self.parameters
            .iter()
            .all(|p| src(*p) == "_" || word(*p, "@") || named(*p).is_some())
    }

    /// The name of the only parameter.
    fn parameter(&self) -> Option<&'a str> {
        match self.parameters.as_slice() {
            [p] => named(*p),
            _ => None,
        }
    }
}

/// The name that a pattern of one name binds, as `x` or `mut x`.
fn named(pattern: Node<'_>) -> Option<&str> {
    plain_binding(src(pattern)).map(symbol)
}

/// Whether an expression names a local.
fn names(n: Node<'_>, name: &str) -> bool {
    let n = unwrapped(n);
    identifier(n) && symbol(src(n)) == name
}

/// A value that `Some`, `None`, `Ok` or `Err` constructs.
struct Constructed<'a> {
    variant: &'static str,
    value: Option<Node<'a>>,
    /// The path states the type of the value, as `Some::<u8>(1)`.
    stated: bool,
}

/// The function around the calls.
struct Body<'f, 't, 'a> {
    function: Node<'a>,
    typed: &'f Typed<'t, 'a>,
    exports: Exports<'f>,
    minor: u32,
}

impl<'a> Body<'_, '_, 'a> {
    fn check(&self, call: &Call<'a>, out: &mut Output) {
        if call.plain() {
            self.chain(call, out);
        }
        match (call.name, call.args.as_slice()) {
            (
                "cloned" | "copied" | "into_owned" | "to_os_string" | "to_owned" | "to_path_buf" | "to_string"
                | "to_vec",
                [],
            ) => {
                owned::copy(self, call, out);
            }
            ("map_or", [other, f]) => identity::default(self, call, [*other, *f], out),
            ("zip", [other]) if self.standard(call.receiver) == Some("Option") => {
                options::zip_none(self, call.node, [call.receiver, *other], Some(call.tail()), out);
            }
            (_, [argument]) => owned::key(self, call, *argument, out),
            _ => {}
        }
    }

    // The checks of a call whose operands no macro writes.
    fn chain(&self, call: &Call<'a>, out: &mut Output) {
        let args = call.args.as_slice();
        let before = Call::of(call.receiver);
        let after = |names: &[&str]| before.as_ref().filter(|b| names.contains(&b.name));
        match (call.name, args) {
            ("and_then", [f]) => {
                options::zipped(self, call, *f, out);
                let bound = ["Some", "Ok"].iter().any(|v| options::bind(self, call, *f, v, out));
                if !bound {
                    options::lazy(self, call, *f, "and", true, out);
                }
            }
            ("or_else", [f]) => {
                if !options::bind(self, call, *f, "Err", out) {
                    options::lazy(self, call, *f, "or", false, out);
                }
            }
            ("ok_or_else", [f]) => _ = options::lazy(self, call, *f, "ok_or", true, out),
            ("get_or_insert_with", [f]) => _ = options::lazy(self, call, *f, "get_or_insert", false, out),
            ("then", [f]) if self.minor >= 62 => _ = options::lazy(self, call, *f, "then_some", true, out),
            ("take" | "as_deref" | "as_deref_mut", []) => options::unchanged(self, call, out),
            ("unwrap_or" | "unwrap_or_default" | "unwrap_or_else", _) => {
                // The pinned `map_unwrap_or` takes a call after the `map` of an `Option`, and of a `Result` since Rust
                // 1.41, also when it is off.
                let own = |map: &Call<'a>| match self.typed.ty(map.receiver).as_ref().map(Ty::peeled) {
                    Some(Ty::Local(..)) => true,
                    Some(Ty::Std("Result", _)) => self.minor < 41,
                    _ => false,
                };
                match (after(&["then", "then_some"]), args) {
                    (Some(chained), _) => options::obfuscated(self, call, chained, out),
                    (None, [f]) if call.name == "unwrap_or_else" && after(&["map"]).is_none_or(own) => {
                        options::lazy(self, call, *f, "unwrap_or", false, out);
                    }
                    _ => {}
                }
                options::literal(self, call, out);
            }
            ("filter", [f]) => options::some(self, call, *f, out),
            ("flat_map" | "filter_map", [f]) => {
                iterators::entries(self, call, *f, out);
                identity::adapter(self, call, *f, out);
            }
            ("fold", [init, f]) => iterators::fold(self, call, [*init, *f], out),
            ("is_some" | "is_none", []) => {
                if let Some(before) = after(&["get", "first"]) {
                    options::checked(self, call, before, out);
                }
            }
            ("map" | "map_err", [f]) => {
                iterators::entries(self, call, *f, out);
                match after(&["filter", "find", "as_ref", "as_mut"]).filter(|_| call.name == "map") {
                    Some(before) if let [test] = before.args[..] => {
                        iterators::filtered(self, call, before, [test, *f], out);
                    }
                    Some(before) if before.args.is_empty() => options::dereferenced(self, call, before, *f, out),
                    _ => {}
                }
                identity::adapter(self, call, *f, out);
            }
            ("map_or" | "map_or_else", [other, f]) => {
                options::mapped(self, call, [*other, *f], out);
                if call.name == "map_or_else" {
                    identity::default(self, call, [*other, *f], out);
                    options::lazy(self, call, *other, "map_or", false, out);
                }
            }
            ("unwrap" | "unwrap_err" | "unwrap_unchecked" | "unwrap_err_unchecked", [])
            | ("expect" | "expect_err", [_]) => {
                if let Some(before) = after(&["ok", "err", "or"]) {
                    options::pair(self, call, before, out);
                }
                options::literal(self, call, out);
            }
            _ => {}
        }
    }

    // The checks of a call of a path.
    fn path_call(&self, n: Node<'a>, out: &mut Output) {
        let Some((path, args)) = first(n)
            .filter(|p| p.kind() == N::Path)
            .map(|p| (p, n.child_nodes().skip(1)))
        else {
            return;
        };
        if leaf(path) == Some("zip")
            && let [a, b] = args.collect::<Vec<_>>()[..]
            && matches!(self.typed.qualifier(path), Ty::Std("Option", _))
        {
            options::zip_none(self, n, [a, b], None, out);
        }
    }

    /// The name of the standard type of an expression.
    fn standard(&self, n: Node<'a>) -> Option<&'static str> {
        match self.typed.ty(n)? {
            Ty::Std(name, _) => Some(name),
            _ => None,
        }
    }

    /// Whether a path names this item of the standard library, by its path without the name of the crate.
    fn foreign(&self, path: Node<'a>, whole: &str) -> bool {
        let names = defaults::words(path);
        path.kind() == N::Path
            && matches!(
                self.typed.named(path.range().start, &names, true),
                Some(rsc_resolve::Named::Foreign(found))
                    if ["std::", "core::", "alloc::"].iter().any(|c| found.strip_prefix(c) == Some(whole))
            )
    }

    /// The range of an expression as the driver reports it, with the parentheses around it.
    fn span(&self, n: Node<'a>) -> Span {
        let around = ancestors(self.function, n);
        let last = around
            .iter()
            .rev()
            .take_while(|p| bare(**p).range() != p.range())
            .last();
        last.map_or_else(|| n.range(), |p| p.range())
    }

    /// The type of the elements of a slice, an array or a `Vec`, also behind references.
    fn sliced(&self, n: Node<'a>) -> Option<Ty> {
        match self.typed.ty(n)?.peeled() {
            Ty::Slice(item) | Ty::Array(item, _) => Some((**item).clone()),
            Ty::Std("Vec", args) => args.first().cloned(),
            _ => None,
        }
    }

    /// Whether the method around an expression takes it by `&mut`.
    fn exclusive(&self, n: Node<'a>) -> bool {
        let around = ancestors(self.function, n);
        // The member around the receiver, and the call around the member.
        let parent = around
            .iter()
            .rev()
            .filter(|p| bare(**p).range() == p.range())
            .nth(1)
            .copied();
        let Some(call) = parent
            .and_then(Call::any)
            .filter(|c| unwrapped(c.receiver).range() == n.range())
        else {
            return false;
        };
        let own = self.typed.ty(n);
        own.and_then(|ty| self.typed.receives(&ty, call.name)) == Some(rsc_analysis::SelfKind::Exclusive)
    }

    /// The name in the declaration of the local that a path or its fields name.
    fn declaration(&self, n: Node<'a>) -> Option<Span> {
        let mut at = unwrapped(n);
        // Each step enters a child, so the depth of the tree bounds the loop.
        while at.kind() == N::Postfix && !src(at).ends_with([')', ']', '?']) {
            at = unwrapped(first(at)?);
        }
        let locals = self.typed.locals();
        Some(locals.get(locals.at(at.range().start)?)?.name.clone())
    }

    /// Whether the function can use the local of a path after it. Another place counts as used.
    fn used_after(&self, n: Node<'a>) -> bool {
        let locals = self.typed.locals();
        let Some(index) = locals.at(n.range().start).filter(|_| identifier(n)) else {
            return true;
        };
        let declared = locals.get(index).map_or(0, |l| l.name.start);
        // A loop and a closure can run the use again.
        let again = ancestors(self.function, n).into_iter().any(|p| {
            let repeats = closure(p) || ["loop", "while", "for"].iter().any(|w| word(p, w));
            p.kind() == N::Expression && repeats && !p.range().contains(&declared)
        });
        again || locals.names(index).any(|r| r.start > n.range().start)
    }

    /// The value of an expression: itself, or the value of the immutable local that it names.
    fn initial(&self, n: Node<'a>) -> Node<'a> {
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
    fn constructed(&self, n: Node<'a>) -> Option<Constructed<'a>> {
        let n = unwrapped(n);
        let path = if n.kind() == N::Path { n } else { first(n)? };
        let variant = self.typed.variant(path)?;
        let value = arg(n).filter(|_| n.kind() == N::Postfix && src(n).ends_with(')') && n.child_nodes().count() == 2);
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
fn spanning<'a>(root: Node<'a>, range: &Span) -> Option<Node<'a>> {
    let mut at = root;
    // Each step enters a child, so the depth of the tree bounds the loop.
    while at.range() != *range {
        at = at
            .child_nodes()
            .find(|c| c.range().start <= range.start && range.end <= c.range().end)?;
    }
    Some(at)
}

pub(super) fn run(root: Node<'_>, exports: Exports<'_>, minor: u32, out: &mut Output) {
    for function in nodes(root, N::Item).filter(|f| function(*f)) {
        let Some(block) = child(function, N::Block) else {
            continue;
        };
        let calls: Vec<_> = block
            .descendants_pruned(|k| k == N::Item)
            .filter(|n| n.kind() == N::Postfix && src(*n).ends_with(')'))
            .collect();
        let Some(typed) = exports.typed(function).filter(|_| !calls.is_empty()) else {
            continue;
        };
        let body = Body {
            function,
            typed: &typed,
            exports,
            minor,
        };
        for n in calls {
            match Call::any(n) {
                Some(call) => body.check(&call, out),
                None => body.path_call(n, out),
            }
        }
    }
}
