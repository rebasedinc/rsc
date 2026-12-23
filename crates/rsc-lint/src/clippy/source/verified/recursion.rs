//! The pinned rules for a function that calls itself: `only_used_in_recursion`, `self_only_used_in_recursion` and
//! `main_recursion`.

use super::*;
use references::prefix;
use rsc_analysis::{INTEGERS, Ty, Typed, Types};
use rsc_resolve::Named;
use std::collections::BTreeMap;

/// The traits of the standard library whose parameter has a default. One type can implement such a trait again for
/// another argument.
const DEFAULTED: [&str; 22] = [
    "cmp::PartialEq",
    "cmp::PartialOrd",
    "ops::Add",
    "ops::AddAssign",
    "ops::BitAnd",
    "ops::BitAndAssign",
    "ops::BitOr",
    "ops::BitOrAssign",
    "ops::BitXor",
    "ops::BitXorAssign",
    "ops::Div",
    "ops::DivAssign",
    "ops::Mul",
    "ops::MulAssign",
    "ops::Rem",
    "ops::RemAssign",
    "ops::Shl",
    "ops::ShlAssign",
    "ops::Shr",
    "ops::ShrAssign",
    "ops::Sub",
    "ops::SubAssign",
];

pub(super) fn run(root: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    let Some(types) = exports.types else { return };
    let entry = entry(exports);
    // The implementation or the trait of each method, by the start of the method.
    let mut owners = BTreeMap::new();
    for f in nodes(root, N::Item) {
        if word(f, "impl") || word(f, "trait") {
            owners.extend(items(f).map(|m| (m.range().start, f)));
        }
        let (true, Some(own), Some(body)) = (word(f, "fn"), name(f), child(f, N::Block)) else {
            continue;
        };
        let again = src(body).contains(own);
        let main = entry.is_some() && src(body).contains("main");
        if !again && !main {
            continue;
        }
        let Some(typed) = exports.typed(f) else { continue };
        if main {
            for call in nodes(body, N::Postfix).filter(|n| word(*n, "(") && arg(*n).is_none()) {
                if let Some(path) = first(call).filter(|p| p.kind() == N::Path)
                    && typed.function(path) == entry
                {
                    let message = format!("recursing into entrypoint `{}`", src(path));
                    out.add("clippy::main_recursion", message, path.range());
                }
            }
        }
        let owner = match owners.get(&f.range().start) {
            Some(o) if word(*o, "trait") => child(*o, N::Generics).is_none().then_some(Owner::Trait),
            Some(o) if word(*o, "for") => types
                .implementor(exports.file, o.range().start)
                .filter(|_| single(*o, exports, types))
                .map(Owner::Implementation),
            _ => Some(Owner::Function),
        };
        if let Some(owner) = owner.filter(|_| again) {
            let function = Function {
                types,
                here: (exports.file, f.range().start),
                node: f,
                name: own,
                typed: &typed,
                owner,
            };
            function.parameters(root, body, out);
        }
    }
}

// Whether a type can have only one implementation of the trait that `implementation` names, because the trait has no
// parameter.
fn single(implementation: Node<'_>, exports: Exports<'_>, types: &Types<'_>) -> bool {
    let (file, start) = (exports.file, implementation.range().start);
    let path = child(implementation, N::Type).and_then(|t| child(t, N::Path));
    let Some(path) = path.filter(|p| !src(*p).contains('<')) else {
        return false;
    };
    let plain = match exports.facts.named(file, start, &defaults::words(path), false) {
        Some(Named::Local(file, start)) => exports
            .definition(file, start)
            .is_some_and(|t| child(t, N::Generics).is_none()),
        Some(Named::Foreign(whole)) => ["std::", "core::", "alloc::"].iter().any(|c| whole.starts_with(c)),
        Some(Named::Free | Named::Glob(true)) => true,
        _ => false,
    };
    plain && !DEFAULTED.iter().any(|t| types.of_trait(file, implementation, t))
}

// The `main` function of a program. A crate without the standard library can call it again.
fn entry(exports: Exports<'_>) -> Option<(usize, usize)> {
    let (_, tree) = exports
        .facts
        .files()
        .next()
        .filter(|_| exports.no_std() == Some(false))?;
    let root = Exports { file: 0, ..exports };
    let main = |i: &Node<'_>| function(*i) && name(*i) == Some("main") && root.active(*i);
    Some((0, items(tree.root()).find(main)?.range().start))
}

// Where a function stands. It decides which calls name the function again.
enum Owner {
    // A module, a block or an inherent implementation.
    Function,
    // A trait without generic parameters.
    Trait,
    // The implementation of a trait without arguments for this type of the crate.
    Implementation(Ty),
}

// What a function does with a use of its parameter.
enum Use {
    // Nothing reads the value, or it goes back to the parameter.
    Unread,
    // The function calls itself with the value at this position.
    Argument(usize),
    Other,
}

struct Function<'a, 'n> {
    types: &'a Types<'a>,
    // The file and the start of the function.
    here: (usize, usize),
    node: Node<'n>,
    name: &'n str,
    typed: &'n Typed<'a, 'a>,
    owner: Owner,
}

impl<'n> Function<'_, 'n> {
    fn parameters(&self, root: Node<'_>, body: Node<'n>, out: &mut Output) {
        let inherited = !matches!(self.owner, Owner::Function);
        // A method with generic parameters can call itself for other types.
        let generic = child(self.node, N::Generics).is_some() || params(self.node).any(|p| token(p, "impl").is_some());
        // The compiler moves each parameter of an `async` function to a new local. A macro of the body can name a
        // local.
        if word(self.node, "async")
            || word(self.node, "gen")
            || inherited && generic
            || nodes(body, N::Item).any(|i| word(i, "macro_rules"))
        {
            return;
        }
        let locals = self.typed.locals();
        let paths: BTreeMap<usize, Node<'n>> = body
            .descendants_pruned(|k| k == N::Item)
            .filter(|n| n.kind() == N::Path)
            .map(|n| (n.range().start, n))
            .collect();
        // The parameters that only the recursive calls read, by their positions.
        let mut kept = BTreeMap::new();
        for (position, p) in params(self.node).enumerate() {
            let Some(name) = whole(p).filter(|r| !symbol(slice(p, r.clone())).starts_with('_')) else {
                continue;
            };
            let Some(local) = locals
                .at(name.start)
                .filter(|_| !inherited || slice(p, name.clone()) != "self")
            else {
                continue;
            };
            let mut calls = Vec::new();
            let recursive = locals.names(local).skip(1).all(|r| {
                // A name in a macro or in a format string has no node.
                match paths.get(&r.start).map_or(Use::Other, |n| self.usage(*n, local)) {
                    Use::Unread => true,
                    Use::Argument(to) => {
                        calls.push((r, to));
                        true
                    }
                    Use::Other => false,
                }
            });
            if recursive && !calls.is_empty() {
                kept.insert(position, (name, local, calls));
            }
        }
        // A parameter has another use when a call gives it to a parameter with another use.
        let mut sources: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (position, (_, _, calls)) in &kept {
            for (_, to) in calls {
                sources.entry(*to).or_default().push(*position);
            }
        }
        let mut used: Vec<usize> = sources.keys().copied().filter(|to| !kept.contains_key(to)).collect();
        while let Some(to) = used.pop() {
            for position in sources.get(&to).into_iter().flatten() {
                if kept.remove(position).is_some() {
                    used.push(*position);
                }
            }
        }
        for (name, local, calls) in kept.into_values() {
            let key = slice(root, name.clone());
            let (rule, message) = if key == "self" {
                (
                    "clippy::self_only_used_in_recursion",
                    "`self` is only used in recursion",
                )
            } else {
                ("clippy::only_used_in_recursion", "parameter is only used in recursion")
            };
            // The new name must not hide or name another definition.
            let new = format!("_{}", symbol(key));
            let free = !self.typed.global(name.start, &new) && occurrences(self.node, &new).next().is_none();
            let hit = out.add(rule, message, name);
            for (r, _) in calls {
                hit.also(r);
            }
            if key != "self" && free {
                hit.parts(REVIEW, locals.names(local).map(|r| (r, new.clone())).collect());
            }
        }
    }

    // What the function does with a name of the parameter `local`. The value goes on through each expression that has
    // no other effect.
    fn usage(&self, path: Node<'n>, local: usize) -> Use {
        let above = ancestors(self.node, path);
        let mut value = path;
        for (i, &n) in above.iter().enumerate().rev() {
            let around = i.checked_sub(1).and_then(|i| above.get(i)).copied();
            let same = |other: Option<Node<'_>>| other.is_some_and(|o| o.range() == value.range());
            match n.kind() {
                N::Block => {}
                N::Aggregate if bare(n).range() == value.range() => {}
                N::Statement if word(n, "let") => return Use::Other,
                N::Statement => {
                    let last = around.and_then(|b| b.child_nodes().last());
                    if word(n, ";") || last.is_none_or(|l| l.range() != n.range()) {
                        return Use::Unread;
                    }
                }
                N::Expression if word(n, "unsafe") => {}
                N::Expression if word(n, "if") => {
                    let unread = same(child(n, N::Block)) && !word(n, "else");
                    return if unread { Use::Unread } else { Use::Other };
                }
                N::Expression if word(n, "match") => {
                    let scrutinee = n.child_nodes().find(|c| c.kind() != N::Attribute);
                    let arms = n.child_nodes().filter(|c| c.kind() == N::Pattern).count();
                    if arms != 1 || same(scrutinee) {
                        return Use::Other;
                    }
                }
                N::Prefix => {
                    if !prefix(n).is_some_and(|(o, v)| o.starts_with('&') || primitive(self.typed, v)) {
                        return Use::Other;
                    }
                }
                N::Binary => {
                    let Some([a, o, b]) = binary(n) else { return Use::Other };
                    if equal::assigns(o) {
                        let back = self.typed.locals().at(bare(a).range().start) == Some(local);
                        let unread = same(Some(a)) || bare(a).kind() == N::Path && back;
                        return if unread { Use::Unread } else { Use::Other };
                    }
                    if src(o) != "as" && !(primitive(self.typed, a) && primitive(self.typed, b)) {
                        return Use::Other;
                    }
                }
                N::Postfix if word(n, "(") => {
                    let receiver = usize::from(n.method_receiver().is_some());
                    let at = n.child_nodes().skip(1).position(|c| same(Some(c)));
                    return at
                        .filter(|_| self.recursive(n))
                        .map_or(Use::Other, |at| Use::Argument(at + receiver));
                }
                N::Postfix => {
                    let called = |c: &Node<'_>| {
                        c.kind() == N::Postfix && word(*c, "(") && first(*c).is_some_and(|f| f.range() == n.range())
                    };
                    if let Some(call) = around.filter(called) {
                        let again = same(call.method_receiver()) && self.recursive(call);
                        return if again { Use::Argument(0) } else { Use::Other };
                    }
                    if !same(first(n)) || !self.field(n, value) {
                        return Use::Other;
                    }
                }
                _ => return Use::Other,
            }
            value = n;
        }
        Use::Other
    }

    // Whether a call names the function again.
    fn recursive(&self, call: Node<'_>) -> bool {
        // The inherent functions with the name. They stand before the methods of a trait.
        let inherent = |ty: &Ty| -> Vec<(usize, usize)> {
            let all = self.types.associated(ty, self.name).into_iter();
            all.map(|(file, m)| (file, m.range().start)).collect()
        };
        if let Some(receiver) = call.method_receiver() {
            method_name(call) == Some(self.name)
                && match &self.owner {
                    Owner::Function => self.typed.ty(receiver).is_some_and(|ty| {
                        self.typed.inherent(&ty, self.name).is_some() && inherent(ty.peeled()) == [self.here]
                    }),
                    Owner::Trait => src(bare(receiver)) == "self",
                    Owner::Implementation(ty) => src(bare(receiver)) == "self" && inherent(ty).is_empty(),
                }
        } else if let Some(path) = first(call).filter(|p| p.kind() == N::Path) {
            let own = defaults::words(path) == ["Self", self.name];
            match &self.owner {
                Owner::Function => self.typed.function(path) == Some(self.here),
                Owner::Trait => own,
                Owner::Implementation(ty) => own && inherent(ty).is_empty(),
            }
        } else {
            false
        }
    }

    // Whether `n` reads a field of `value` itself, not of a value behind a reference or a smart pointer.
    fn field(&self, n: Node<'_>, value: Node<'_>) -> bool {
        let Some((kind, r)) = n.tokens().last() else {
            return false;
        };
        let key = slice(n, r);
        match self.typed.ty(value) {
            Some(Ty::Tuple(_)) => matches!(kind, Kind::Literal(rsc_syntax::Literal::Integer(_))),
            Some(ty @ Ty::Local(..)) => self.types.declaration(&ty).is_some_and(|(_, item)| {
                let position = key.parse::<usize>();
                fields(item)
                    .enumerate()
                    .any(|(i, f)| position == Ok(i) || name(f) == Some(key))
            }),
            _ => false,
        }
    }
}

// The name that a parameter gives to its whole value, as in `x`, `mut x` and `&self`.
fn whole(p: Node<'_>) -> Option<Span> {
    let Some(pattern) = child(p, N::Pattern) else {
        return token(p, "self");
    };
    match bound(pattern).as_slice() {
        [(name, binding)] if binding.range() == pattern.range() && !word(pattern, "@") => Some(name.clone()),
        _ => None,
    }
}

// Whether a value is a number, a `bool` or a `char`. An operator on such values has no other effect.
fn primitive(typed: &Typed<'_, '_>, n: Node<'_>) -> bool {
    let n = bare(n);
    match typed.ty(n) {
        Some(Ty::Std(name, _)) => INTEGERS.contains(&name) || matches!(name, "f32" | "f64" | "bool" | "char"),
        Some(_) => false,
        None => match n.kind() {
            N::Binary => {
                binary(n).is_some_and(|[a, o, b]| src(o) != "as" && primitive(typed, a) && primitive(typed, b))
            }
            N::Prefix => prefix(n).is_some_and(|(o, v)| matches!(o, "-" | "!") && primitive(typed, v)),
            _ => numbers::unsuffixed(n),
        },
    }
}
