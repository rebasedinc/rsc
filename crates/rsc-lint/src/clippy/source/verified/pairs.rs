//! Rules for two traits of one type that must agree. Each rule reads the implementations of the whole crate.
use super::*;
use rsc_analysis::{Ty, Types};

/// The rule that decides whether an edit writes `return`.
pub(super) const RETURN: &str = "clippy::implicit_return";

pub(super) fn run(root: Node<'_>, exports: Exports<'_>, returns: bool, out: &mut Output) {
    let Some(types) = exports.types else { return };
    for i in nodes(root, N::Item) {
        if !word(i, "impl") {
            derives(i, exports, types, out);
        } else if let Some(own) = types.implementor(exports.file, i.range().start)
            && let Some(definition) = types.declaration(&own)
        {
            let pair = Pair {
                i,
                own,
                definition,
                types,
            };
            if !word(i, "for") {
                pair.to_string(exports, out);
            } else if !automatic(i) {
                pair.explicit(exports, returns, out);
            }
        }
    }
}

/// The type parameters and the constants of an implementation or a type, with the bounds of each one.
#[derive(Default)]
struct Parameters<'a> {
    lifetimes: Vec<&'a str>,
    all: Vec<(&'a str, Vec<&'a str>)>,
    constants: Vec<&'a str>,
    /// The other predicates of the `where` clause, as a type and a bound.
    others: Vec<(&'a str, &'a str)>,
}

impl<'a> Parameters<'a> {
    fn of(item: Node<'a>) -> Self {
        let mut found = Self::default();
        let mut constant = false;
        for c in child(item, N::Generics).into_iter().flat_map(|g| g.children()) {
            match c {
                Element::Token(Kind::Keyword, r) => constant = slice(item, r) == "const",
                Element::Token(Kind::Ident, r) if constant => {
                    found.constants.push(slice(item, r.clone()));
                    found.all.push((slice(item, r), Vec::new()));
                    constant = false;
                }
                Element::Node(n) if n.kind() == N::LifetimeParameter => found.lifetimes.push(src(n)),
                Element::Node(n) if n.kind() == N::TypeParameter => found.all.push((src(n), Vec::new())),
                Element::Node(n) if n.kind() == N::Path => {
                    if let Some((_, bounds)) = found.all.last_mut() {
                        bounds.push(src(n));
                    }
                }
                _ => {}
            }
        }
        let mut subject = "";
        for n in child(item, N::Where).into_iter().flat_map(|w| w.child_nodes()) {
            match n.kind() {
                N::Type => subject = src(n),
                N::Path => match found.all.iter_mut().find(|(name, _)| *name == subject) {
                    Some((_, bounds)) => bounds.push(src(n)),
                    None => found.others.push((subject, src(n))),
                },
                _ => {}
            }
        }
        found
    }

    fn bounds(&self, name: &str) -> Option<&[&'a str]> {
        self.all.iter().find(|(n, _)| *n == name).map(|(_, b)| b.as_slice())
    }
}

// Whether these bounds state or imply a bound. A bound with arguments must have the same text.
fn implied(bounds: &[&str], bound: &str) -> bool {
    let last = |b: &str| b.rsplit("::").next().unwrap_or(b).to_owned();
    if bound.contains(['<', '(']) {
        return bounds.contains(&bound);
    }
    bounds.iter().any(|b| {
        let above: &[&str] = match last(b).as_str() {
            "Ord" => &["Ord", "PartialOrd", "Eq", "PartialEq"],
            "PartialOrd" | "Eq" => &["PartialEq"],
            "Copy" => &["Clone"],
            _ => &[],
        };
        last(b) == last(bound) || above.contains(&last(bound).as_str())
    })
}

// The arguments of the type that an implementation is for, without its lifetimes.
fn arguments(i: Node<'_>) -> Vec<&str> {
    subject(i)
        .and_then(|t| child(t, N::Path))
        .and_then(|p| child(p, N::Generics))
        .into_iter()
        .flat_map(|g| g.child_nodes().map(src))
        .collect()
}

// The type that an implementation is for.
fn subject(i: Node<'_>) -> Option<Node<'_>> {
    i.child_nodes().filter(|c| c.kind() == N::Type).last()
}

fn automatic(i: Node<'_>) -> bool {
    i.child_nodes()
        .any(|a| a.kind() == N::Attribute && token(a, "automatically_derived").is_some())
}

// Whether the trait of an implementation compares the type with itself.
fn itself(i: Node<'_>) -> bool {
    let list = child(i, N::Type)
        .and_then(|t| child(t, N::Path))
        .and_then(|p| child(p, N::Generics));
    let Some(list) = list else { return true };
    let mut all = list.child_nodes();
    let (Some(other), None) = (all.next(), all.next()) else {
        return false;
    };
    src(other) == "Self" || subject(i).is_some_and(|own| equal::code(other, own))
}

// Whether an implementation gives the parameters of the type the names and the order of its definition. The pinned rules
// compare the type of a derived implementation with the type of this one, and a parameter is equal only to itself.
fn alike(i: Node<'_>, item: Node<'_>) -> bool {
    let list = subject(i)
        .and_then(|t| child(t, N::Path))
        .and_then(|p| child(p, N::Generics));
    let stated: Vec<&str> = list
        .into_iter()
        .flat_map(|g| g.children())
        .filter_map(|c| match c {
            Element::Token(Kind::Lifetime, r) => Some(slice(i, r)),
            Element::Token(..) => None,
            Element::Node(n) => Some(src(n)),
        })
        .collect();
    let names = |p: &Parameters<'_>| -> Vec<String> {
        let types = p.all.iter().map(|(name, _)| *name);
        p.lifetimes.iter().copied().chain(types).map(str::to_owned).collect()
    };
    let (own, other) = (names(&Parameters::of(item)), names(&Parameters::of(i)));
    own == stated && other.starts_with(&own)
}

// Whether an implementation for the same type holds under the bounds of another one.
fn holds(need: Node<'_>, have: Node<'_>) -> bool {
    let (own, other) = (arguments(need), arguments(have));
    let (need, have) = (Parameters::of(need), Parameters::of(have));
    own.len() == other.len()
        && need.others.iter().all(|p| have.others.contains(p))
        && own
            .iter()
            .zip(&other)
            .all(|(a, b)| match (need.bounds(a), have.bounds(b)) {
                (Some(bounds), Some(known)) => bounds.iter().all(|b| implied(known, b)),
                (Some(bounds), None) => bounds.is_empty(),
                (None, Some(_)) => false,
                (None, None) => a == b,
            })
}

// The pinned `derive_ord_xor_partial_ord` and `derived_hash_with_manual_eq` for a derived trait and an implementation of
// its counterpart.
fn derives(item: Node<'_>, exports: Exports<'_>, types: &Types<'_>, out: &mut Output) {
    let ty = Ty::Local(exports.file, item.range().start, Vec::new());
    let rules = [
        (
            "cmp::Ord",
            "cmp::PartialOrd",
            "clippy::derive_ord_xor_partial_ord",
            "you are deriving `Ord` but have implemented `PartialOrd` explicitly",
        ),
        (
            "hash::Hash",
            "cmp::PartialEq",
            "clippy::derived_hash_with_manual_eq",
            "you are deriving `Hash` but have implemented `PartialEq` explicitly",
        ),
    ];
    for (own, other, rule, message) in rules {
        let Some(range) = types.derived(&ty, own) else { continue };
        for (file, i) in types.implementations(&ty, other) {
            if !automatic(i) && itself(i) && alike(i, item) {
                let hit = out.add(rule, message, range.clone());
                if file == exports.file {
                    hit.also(signature(i));
                }
            }
        }
    }
}

/// An implementation for a type of the crate.
struct Pair<'t, 'a> {
    i: Node<'t>,
    own: Ty,
    /// The type with the index of its file.
    definition: (usize, Node<'a>),
    types: &'t Types<'a>,
}

impl Pair<'_, '_> {
    // Whether the type has a trait of the standard library under the bounds of this implementation. A derived trait
    // needs the same trait for each type parameter.
    fn has(&self, path: &str) -> bool {
        let derived = || {
            let (_, item) = self.definition;
            let (needs, have, given) = (Parameters::of(item), Parameters::of(self.i), arguments(self.i));
            let name = path.rsplit("::").next().unwrap_or(path);
            needs.all.len() == given.len()
                && needs.all.iter().zip(given).all(|((own, _), arg)| {
                    needs.constants.contains(own) || have.bounds(arg).is_some_and(|b| implied(b, name))
                })
        };
        self.types.derived(&self.own, path).is_some() && derived()
            || self
                .types
                .implementations(&self.own, path)
                .iter()
                .any(|(_, other)| holds(*other, self.i))
    }

    // The rules for an implementation of a trait that the crate writes.
    fn explicit(&self, exports: Exports<'_>, returns: bool, out: &mut Output) {
        let i = self.i;
        let of = |path| self.types.of_trait(exports.file, i, path);
        // A comparison has at most five methods.
        let few = (1..=5).contains(&items(i).count());
        if of("cmp::Ord") {
            let (file, item) = self.definition;
            if let Some(range) = self.types.derived(&self.own, "cmp::PartialOrd")
                && alike(i, item)
            {
                let hit = out.add(
                    "clippy::derive_ord_xor_partial_ord",
                    "you are implementing `Ord` explicitly but have derived `PartialOrd`",
                    declared(i),
                );
                // The rule is also silent when it is off at the type.
                hit.definition = Some((file, declared(item).start));
                if file == exports.file {
                    hit.also(range);
                }
            }
        } else if few && of("cmp::PartialOrd") {
            if itself(i) && self.has("cmp::Ord") {
                self.partial_cmp(exports, out);
            }
        } else if few && of("clone::Clone") && self.has("marker::Copy") {
            clone(i, exports, returns, out);
        }
    }

    /// The pinned `non_canonical_partial_ord_impl`: a `partial_cmp` that does not only give the result of `Ord::cmp`.
    fn partial_cmp(&self, exports: Exports<'_>, out: &mut Output) {
        let method = items(self.i).find(|m| function(*m) && name(*m) == Some("partial_cmp"));
        let Some((method, body)) = method.and_then(|m| Some((m, child(m, N::Block)?))) else {
            return;
        };
        let mut qualified = false;
        let all: Vec<_> = body.child_nodes().filter(|s| s.kind() == N::Statement).collect();
        let canonical = match all.as_slice() {
            [only] if !word(*only, ";") => only.child_nodes().last().is_some_and(|e| self.wraps(e, &mut qualified)),
            // A `return` statement counts when the block has no value.
            [first, .., end] | [first @ end] if word(*first, ";") && word(*end, ";") => first
                .child_nodes()
                .last()
                .filter(|e| word(*e, "return"))
                .and_then(|e| e.child_nodes().last())
                .is_some_and(|v| self.wraps(v, &mut qualified)),
            _ => false,
        };
        if canonical {
            return;
        }
        let hit = out.add(
            "clippy::non_canonical_partial_ord_impl",
            "non-canonical implementation of `partial_cmp` on an `Ord` type",
            declared(self.i),
        );
        let (Some(pattern), Some(library)) = (
            params(method).nth(1).and_then(|p| child(p, N::Pattern)),
            exports.facts.library(),
        ) else {
            return;
        };
        let other = simple(pattern);
        let key = other.unwrap_or("other");
        let mut parts = vec![(
            body.range(),
            if qualified {
                format!("{{ Some({library}::cmp::Ord::cmp(self, {key})) }}")
            } else {
                format!("{{ Some(self.cmp({key})) }}")
            },
        )];
        if other.is_none() {
            parts.push((pattern.range(), key.to_owned()));
        }
        hit.parts(UNSPECIFIED, parts);
    }

    // Whether a value is `Some(cmp)` or `cmp.into()` for a call of `Ord::cmp`.
    fn wraps(&self, value: Node<'_>, qualified: &mut bool) -> bool {
        let value = bare(value);
        let parts: Vec<_> = value.child_nodes().collect();
        if let (Some("into"), Some(receiver)) = (method_name(value), value.method_receiver()) {
            return parts.len() == 1 && self.compares(receiver, qualified);
        }
        value.kind() == N::Postfix
            && word(value, "(")
            && matches!(parts.as_slice(), [f, only]
                if f.kind() == N::Path
                    && src(*f).rsplit("::").next() == Some("Some")
                    && self.compares(*only, qualified))
    }

    // Whether a value is `self.cmp(..)` or a call of `Ord::cmp` by its path. `qualified` tells that the first form can name
    // another method.
    fn compares(&self, value: Node<'_>, qualified: &mut bool) -> bool {
        let value = bare(value);
        let inherent = self.types.associated(&self.own, "cmp");
        let parts: Vec<_> = value.child_nodes().collect();
        if value.kind() != N::Postfix || !word(value, "(") {
            return false;
        }
        if let (Some(receiver), Some(name)) = (value.method_receiver(), method_name(value)) {
            if src(receiver) != "self" || parts.len() != 2 {
                return false;
            }
            *qualified = true;
            let method = |f: Node<'_>| params(f).next().is_some_and(|p| token(p, "self").is_some());
            return name == "cmp" && !inherent.iter().any(|(_, f)| method(*f));
        }
        let [path, _, _] = parts.as_slice() else { return false };
        path.kind() == N::Path
            && src(*path).rsplit("::").next().map(str::trim) == Some("cmp")
            && (token(*path, "Ord").is_some() || inherent.is_empty())
    }

    /// The pinned `inherent_to_string` and `inherent_to_string_shadow_display`: a method `to_string` that takes only
    /// `self` and gives a `String`.
    fn to_string(&self, exports: Exports<'_>, out: &mut Output) {
        let i = self.i;
        for m in items(i).filter(|m| function(*m) && name(*m) == Some("to_string")) {
            let mut all = params(m);
            let receiver = matches!((all.next(), all.next()), (Some(p), None)
                if token(p, "self").is_some() && !word(p, ":"));
            if !receiver
                || word(m, "unsafe")
                || word(m, "extern")
                || !Parameters::of(m).all.is_empty()
                || exports
                    .typed(m)
                    .is_none_or(|t| t.result() != Ty::Std("String", Vec::new()))
            {
                continue;
            }
            let (_, item) = self.definition;
            let list = subject(i)
                .and_then(|t| child(t, N::Path))
                .and_then(|p| child(p, N::Generics));
            let key = format!("{}{}", name(item).unwrap_or_default(), list.map_or("", src));
            let shown = self.types.implementations(&self.own, "fmt::Display");
            if shown.iter().any(|(_, other)| holds(*other, i)) {
                out.add(
                    "clippy::inherent_to_string_shadow_display",
                    format!(
                        "type `{key}` implements inherent method `to_string(&self) -> String` which shadows the implementation of `Display`"
                    ),
                    declared(m),
                );
            // A macro of another crate can derive `Display`.
            } else if shown.is_empty() && has_derive(item, "Display").is_none() {
                out.add(
                    "clippy::inherent_to_string",
                    format!("implementation of inherent method `to_string(&self) -> String` for type `{key}`"),
                    declared(m),
                );
            }
        }
    }
}

// The name of a binding by value.
fn simple(pattern: Node<'_>) -> Option<&str> {
    let text = src(pattern);
    let name = text.strip_prefix("mut ").unwrap_or(text).trim_start();
    let binds = bound(pattern).iter().any(|(r, _)| slice(pattern, r.clone()) == name);
    binds.then_some(name)
}

/// The pinned `non_canonical_clone_impl`: a `clone` that is not `*self`, and any `clone_from`, for a type with `Copy`.
fn clone(i: Node<'_>, exports: Exports<'_>, returns: bool, out: &mut Output) {
    const RULE: &str = "clippy::non_canonical_clone_impl";
    for m in items(i).filter(|m| function(*m)) {
        let Some(body) = child(m, N::Block) else { continue };
        match name(m) {
            Some("clone") => {
                let returns = exports.on(RETURN, body.range().start).unwrap_or(returns);
                let mut all = body.child_nodes();
                let only = all.next().filter(|_| all.next().is_none());
                let value = only
                    .filter(|s| s.kind() == N::Statement)
                    .and_then(|s| s.child_nodes().last());
                let itself = |e: Node<'_>| {
                    references::prefix(bare(e)).is_some_and(|(op, v)| op == "*" && src(bare(v)) == "self")
                };
                let canonical = value.is_some_and(|e| {
                    itself(e) || returns && word(e, "return") && e.child_nodes().next().is_some_and(itself)
                });
                if !canonical {
                    out.add(
                        RULE,
                        "non-canonical implementation of `clone` on a `Copy` type",
                        body.range(),
                    )
                    .replace(REVIEW, if returns { "{ return *self; }" } else { "{ *self }" });
                }
            }
            Some("clone_from") => {
                out.add(
                    RULE,
                    "unnecessary implementation of `clone_from` on a `Copy` type",
                    declared(m),
                )
                .replace(REVIEW, "");
            }
            _ => {}
        }
    }
}
