//! The names that can complete the one at the cursor of a draft.

use std::{cell::OnceCell, collections::BTreeSet};

use rsc_resolve::{Named, Visibility};
use rsc_syntax::ast::Id;

use super::{CURSOR, Place};
use crate::{
    body::*,
    lower::*,
    solve::*,
    store::*,
    typed::ty::{Print, text},
};

/// The most names of a list that need an import.
pub const IMPORTS: usize = 100;

/// What a name names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum What {
    /// A definition.
    Item(Kind),
    /// A parameter or a binding of the function at the cursor.
    Local,
    /// A generic parameter.
    Generic,
    /// A crate.
    Crate,
    /// A primitive type.
    Primitive,
    /// A keyword, such as `Self`. The host can add more of them to a list.
    Keyword,
}

/// A name that can complete the one at the cursor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Offer {
    /// The name.
    pub name: String,
    /// What it names.
    pub what: What,
    /// Whether it is a function with a `self` parameter.
    pub method: bool,
    /// The kind of the definition that holds it, such as a trait. [`Kind::Other`] for a name without a definition.
    pub holder: Kind,
    /// The path of its definition from the root of its crate, or the type of a local. A field of a tuple has none, and so
    /// does a name whose definition or type is not known.
    pub path: String,
    /// The number of `Deref` steps from the receiver to the type that has it. For a name without a path, its distance
    /// from the cursor: each local and each scope counts.
    pub steps: usize,
    /// The path that the code must import first: that of the name, or that of the trait of a method.
    pub import: Option<String>,
    /// The code around the cursor takes what it names, such as a macro before a `!`.
    pub suits: bool,
    /// The place takes its value, or the value that it returns.
    pub fits: bool,
    /// The place has the same name: a field, a `let` or a parameter of a function of the crate.
    pub named: bool,
}

/// What a list of names needs.
pub(super) struct Listing<'l> {
    /// Whether the list takes a name.
    pub(super) wanted: &'l dyn Fn(&str) -> bool,
    /// The order of a name that needs an import, or none for a name that the list leaves out.
    pub(super) far: &'l dyn Fn(&str) -> Option<usize>,
    /// The type of the place.
    pub(super) want: T,
    /// The name of the place.
    pub(super) name: Option<&'l str>,
    /// The name after that of the list in its path.
    pub(super) next: Option<&'l str>,
    pub(super) place: Place,
    pub(super) paths: &'l OnceCell<Paths>,
}

/// A name that a scope gives, and its definition or [`NO`].
pub(super) type Given<'n> = (&'n str, What, D);

/// The namespace of a name: a type, a value or a macro.
const fn space(what: What) -> u8 {
    match what {
        What::Item(Kind::Macro) => 2,
        What::Item(Kind::Fn | Kind::Const | Kind::Static | Kind::Variant) | What::Local => 1,
        _ => 0,
    }
}

/// The last step of a usable import. External paths win an exact tie.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Route<'a> {
    External(D, S),
    Local(usize, &'a str),
}

impl<'a> World<'a> {
    /// The paths of the public items of the crates that the code can name.
    pub(crate) fn paths(&self) -> Paths {
        let s = &self.cx.s;
        // The shorter path comes first, and `std` before the other crates. It has each item of `core`. A prelude gives only
        // what no other path does.
        let mut crates: Vec<&str> = self.crates().collect();
        crates.sort_by_key(|name| (*name != "std", *name != "core"));
        if crates.first() == Some(&"std") {
            crates.retain(|name| *name != "core");
        }
        let roots = crates.iter().map(|name| s.path(name, false)).filter(|d| *d != NO);
        let roots: Vec<D> = roots.collect();
        s.public_paths(&roots, || {
            let mut out = Vec::new();
            let unnamed = s.names.find("_");
            let (mut queues, mut last_name) = ([roots.clone(), Vec::new()], vec![NO; s.count() as usize]);
            for last in 0..queues.len() {
                let mut next = 0;
                while let Some(&module) = queues[last].get(next) {
                    next += 1;
                    for [name, d] in s.items(module).as_chunks().0 {
                        // The code can name each of these crates, so it needs no path through another one.
                        let root = s.def(*d).parent == NO && roots.contains(d);
                        let named = Some(*name) != unnamed && last_name[*d as usize] != *name;
                        if root || s.flag(*d, HIDDEN | UNSTABLE) || !named {
                            continue;
                        }
                        let new = std::mem::replace(&mut last_name[*d as usize], *name) == NO;
                        let prelude = last > 0 || s.names.text(*name) == "prelude";
                        out.push((*d, module, *name));
                        if new && s.kind(*d) == Kind::Mod {
                            queues[usize::from(prelude)].push(*d);
                        }
                    }
                }
            }
            drop((queues, last_name));
            out.sort_by_key(|path| path.0);
            Paths(out.into())
        })
    }

    /// The names of the crates that the code can name.
    fn crates(&self) -> impl Iterator<Item = &str> {
        let krate = self.src.krate;
        // Only an `extern crate` item gives these ones.
        let own = move |name: &str| krate.bound(0).any(|(bound, _)| bound == name);
        let given = move |name: &str| match name {
            "alloc" | "proc_macro" => own(name),
            "std" => krate.library() == Some("std") || own(name),
            _ => true,
        };
        krate.crates().map(|(name, _)| name).filter(move |name| given(name))
    }

    fn given_crates(&self) -> impl Iterator<Item = Given<'_>> {
        self.crates()
            .map(|name| (name, What::Crate, self.cx.s.path(name, false)))
    }

    /// The names that a module of another crate gives, or the variants of an enum. A crate can use its hidden ones.
    fn given_by(&self, d: D) -> impl Iterator<Item = Given<'_>> {
        let s = &self.cx.s;
        let items = if d == NO { &[][..] } else { s.items(d) };
        let (pairs, variants) = match (d != NO).then(|| s.kind(d)) {
            Some(Kind::Mod) => (items.as_chunks().0, &[][..]),
            Some(Kind::Enum) => (&[][..], items),
            _ => (&[][..], &[][..]),
        };
        let pairs = pairs.iter().map(|[name, d]| (*name, *d));
        let all = pairs.chain(variants.iter().map(|d| (s.def(*d).name, *d)));
        all.filter(|(_, d)| s.flag(*d, LOCAL) || !s.flag(*d, HIDDEN | UNSTABLE))
            .map(|(name, d)| (s.names.text(name), What::Item(s.kind(d)), d))
    }

    /// The names that a scope of the crate gives to the code of the module `from`.
    fn given_in(&self, scope: usize, from: usize) -> Vec<Given<'_>> {
        let (krate, mut out) = (self.src.krate, Vec::new());
        for (name, (named, _)) in krate
            .bound(scope)
            .filter(|(_, binding)| krate.accessible(from, binding.1))
        {
            let found = named.as_ref().map_or_else(Vec::new, |named| self.named(named));
            if found.is_empty() {
                out.push((name, What::Item(Kind::Other), NO));
            }
            out.extend(found.into_iter().map(|d| (name, What::Item(self.cx.s.kind(d)), d)));
        }
        for (path, _) in krate.opened(scope).filter(|(_, vis)| krate.accessible(from, *vis)) {
            out.extend(self.given_by(self.cx.s.path(path, false)));
        }
        out
    }

    /// The names that code in a scope can use without a path, but no local one. The nearest ones come first, each with
    /// its distance.
    pub(super) fn in_reach(&self, scope: Option<usize>) -> Vec<(Given<'_>, usize)> {
        let (krate, s) = (self.src.krate, &self.cx.s);
        let mut groups: Vec<Vec<Given<'_>>> = Vec::new();
        let from = scope.and_then(|scope| krate.normal(scope)).unwrap_or(0);
        groups.extend(krate.around(scope).map(|scope| self.given_in(scope, from)));
        let rules = scope.into_iter().flat_map(|scope| krate.rules(scope));
        let rules = rules.flat_map(|(name, named)| self.named(named).into_iter().map(move |d| (name, d)));
        groups.push(rules.map(|(name, d)| (name, What::Item(Kind::Macro), d)).collect());
        groups.push(self.given_crates().collect());
        let library = krate.library().map_or(NO, |name| s.path(name, false));
        let macros = self
            .given_by(library)
            .filter(|given| given.1 == What::Item(Kind::Macro));
        groups.push(self.given_by(self.prelude).chain(macros).collect());
        let stable = PRIMS.iter().filter(|name| !matches!(**name, "!" | "f16" | "f128"));
        groups.push(stable.map(|name| (*name, What::Primitive, NO)).collect());
        let all = groups.into_iter().enumerate();
        all.flat_map(|(i, group)| group.into_iter().map(move |given| (given, i)))
            .collect()
    }

    /// The names of a list without a path: the `locals` with their types, the names in scope, then those that need an
    /// import.
    pub(super) fn without_path(&mut self, at: At, locals: Vec<(&str, What, T)>, list: &Listing<'_>) -> Vec<Offer> {
        let scope = self.src.names(at);
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        let first = locals.len();
        for (steps, (name, what, t)) in locals.into_iter().enumerate() {
            if (list.wanted)(name) && seen.insert((name, space(what))) {
                let path = text(self, t, Print::Editor(at.d)).unwrap_or_default();
                let offer = self.offer(name.to_owned(), (what, NO), steps, list, |_| t);
                out.push(Offer { path, ..offer });
            }
        }
        let reach = self.in_reach(scope);
        let near = reach
            .iter()
            .filter(|((name, ..), _)| !["_", CURSOR].contains(name) && (list.wanted)(name));
        let near = near.filter(|((name, what, _), _)| seen.insert((*name, space(*what))));
        let near: Vec<_> = near
            .map(|((name, what, d), steps)| ((*name).to_owned(), *what, *d, first + steps, None))
            .collect();
        let far = match scope.filter(|_| list.place != Place::Any) {
            Some(scope) => self.imports(scope, &reach.iter().map(|given| given.0.2).collect(), list),
            None => Vec::new(),
        };
        let far = far.into_iter().map(|(name, d, path)| {
            let what = What::Item(self.cx.s.kind(d));
            (name, what, d, first + reach.len(), Some(path))
        });
        let all: Vec<_> = near.into_iter().chain(far).collect();
        for (name, what, d, steps, import) in all {
            let offer = self.offer(name, (what, d), steps, list, |w| w.value_of(d));
            out.push(Offer { import, ..offer });
        }
        out
    }

    /// The names that need an import in the code of a scope, when the place takes what they name: each with its definition
    /// and the shortest path to it. A module has the next name of the path. The definitions `near` need none.
    fn imports(&self, scope: usize, near: &BTreeSet<D>, list: &Listing<'_>) -> Vec<(String, D, String)> {
        let (krate, s) = (self.src.krate, &self.cx.s);
        let Some(from) = krate.normal(scope) else {
            return Vec::new();
        };
        let holds = |module: D, next: &str| {
            let own = self.modules.iter().find(|(_, own)| **own == module);
            match own {
                Some((module, _)) => self.given_in(*module, from).iter().any(|given| given.0 == next),
                None => self.given_by(module).any(|given| given.0 == next),
            }
        };
        let helps = |d: &D| {
            let whole = || s.kind(*d) != Kind::Mod || list.next.is_none_or(|next| holds(*d, next));
            !near.contains(d) && list.place.takes(What::Item(s.kind(*d))) && whole()
        };
        // Keep at most one route per definition. A better alias can replace an earlier choice.
        let (mut ranked, mut best) = (BTreeSet::new(), Map::default());
        let mut consider = |order, length, name, d, route| {
            let rank = (order, length, name, d, route);
            if ranked.len() == IMPORTS && ranked.last().is_some_and(|last| *last <= rank) {
                return;
            }
            if let Some(old) = best.get(&d) {
                if *old <= rank {
                    return;
                }
                ranked.remove(old);
            }
            best.insert(d, rank);
            ranked.insert(rank);
            if ranked.len() > IMPORTS {
                best.remove(&ranked.pop_last().expect("one excess import").3);
            }
        };
        let matched = |name: &str, named: &Named| Some(((list.far)(name)?, self.named(named)));
        for (length, module, name, (order, items)) in self.importable(from, matched) {
            for d in items.into_iter().filter(helps) {
                consider(order, length, name, d, Route::Local(module, name));
            }
        }
        let paths = list.paths.get_or_init(|| self.paths());
        for &(d, module, key) in paths.0.iter() {
            let name = s.names.text(key);
            if let Some(order) = (list.far)(name).filter(|_| helps(&d)) {
                let length = std::iter::successors(Some(module), |d| paths.step(*d).map(|step| step.0)).count();
                consider(order, length, name, d, Route::External(module, key));
            }
        }
        ranked
            .into_iter()
            .map(|(_, _, name, d, route)| (name.to_owned(), d, self.import(paths, route)))
            .collect()
    }

    /// Check the path to each module once, when its first matching binding needs it.
    fn importable<T>(
        &self,
        from: usize,
        select: impl Fn(&str, &Named) -> Option<T> + Copy,
    ) -> impl Iterator<Item = (usize, usize, &'a str, T)> {
        let krate = self.src.krate;
        let modules = std::iter::once(0).chain(krate.modules().map(|module| module.0));
        modules.flat_map(move |module| {
            let depth = OnceCell::new();
            let own = move |named: &Named| match named {
                Named::Local(file, start) => krate.item_at(*file, *start).is_none_or(|item| item.module == module),
                _ => false,
            };
            krate.bound(module).filter_map(move |(name, (named, vis))| {
                let named = named.as_ref()?;
                let shown = *vis != Visibility::Restricted(module) || own(named);
                if !shown || name == "_" || !krate.accessible(from, *vis) {
                    return None;
                }
                let selected = select(name, named)?;
                let length = (*depth.get_or_init(|| self.depth(from, module)))?;
                Some((length, module, name, selected))
            })
        })
    }

    /// A private module or a module in a function can make a public item unreachable.
    fn depth(&self, from: usize, mut module: usize) -> Option<usize> {
        let krate = self.src.krate;
        let mut depth = 1;
        while let Some(up) = krate.parent(module) {
            let name = self.cx.s.text(*self.modules.get(&module)?);
            if !krate.accessible(from, krate.module(module)?.nominal)
                || krate.opens(up, &["self", name]) != Some(module)
            {
                return None;
            }
            module = up;
            depth += 1;
        }
        Some(depth)
    }

    /// The shortest accessible local route to each trait. Keep the first binding on a tie.
    fn trait_imports(&self, from: usize) -> Map<D, (usize, Route<'a>)> {
        let mut imports = Map::default();
        let select = |_: &str, named: &Named| {
            let d = self.definition(named);
            (d != NO && self.cx.s.kind(d) == Kind::Trait).then_some(d)
        };
        for (length, module, name, d) in self.importable(from, select) {
            let route = (length, Route::Local(module, name));
            let best = imports.entry(d).or_insert(route);
            if length < best.0 {
                *best = route;
            }
        }
        imports
    }

    /// Write a complete path only for an accepted offer.
    fn import(&self, paths: &Paths, route: Route<'_>) -> String {
        let s = &self.cx.s;
        let names = match route {
            Route::External(module, name) => {
                let mut names = paths.to(s, module);
                names.push(s.names.text(name));
                names
            }
            Route::Local(mut module, name) => {
                let mut names = vec![name];
                while let Some(up) = self.src.krate.parent(module) {
                    names.push(s.text(self.modules[&module]));
                    module = up;
                }
                names.push("crate");
                names.reverse();
                names
            }
        };
        names.join("::")
    }

    /// The names after a path that has only names: those of a module, or the variants of an enum.
    pub(super) fn given_after(&mut self, at: At, path: &[&str]) -> Option<Vec<Given<'_>>> {
        let (krate, scope) = (self.src.krate, self.src.names(at)?);
        Some(match krate.opens(scope, path) {
            _ if path == [""] => self.given_crates().collect(),
            Some(inner) => self.given_in(inner, krate.normal(scope)?),
            None => match self.resolve(at, path, false) {
                (Res::Def(d), used) if used == path.len() => self.given_by(d).collect(),
                _ => return None,
            },
        })
    }

    pub(super) fn after_path(&mut self, at: At, path: &[&str], list: &Listing<'_>) -> Option<Vec<Offer>> {
        let mut seen = BTreeSet::new();
        let found = self.given_after(at, path)?.into_iter().filter(|(name, what, _)| {
            !["_", CURSOR].contains(name) && (list.wanted)(name) && seen.insert((*name, space(*what)))
        });
        let found: Vec<_> = found.map(|(name, what, d)| (name.to_owned(), what, d)).collect();
        let offers = found
            .into_iter()
            .map(|(name, what, d)| self.offer(name, (what, d), 0, list, |w| w.value_of(d)));
        Some(offers.collect())
    }

    /// The fields that a struct expression or a pattern has no name for yet, without the name `at_cursor`.
    pub(super) fn other_fields(
        &mut self,
        at: At,
        (of, at_cursor): (Id, Id),
        answers: &Answers,
        list: &Listing<'_>,
    ) -> Option<Vec<Offer>> {
        let (src, file) = (self.src, at.file);
        let path = src.ast(file).kid(of, 0);
        let (d, _) = *answers.callee.get(&pair(file, path))?;
        let t = answers.ty[file as usize][path as usize];
        let others = src.ast(file).kids(of)[1..].iter().filter(|other| **other != at_cursor);
        let others: Vec<&str> = others.map(|other| src.name(file, *other)).collect();
        let mut fields = self.cx.s.items(d).to_vec();
        fields.retain(|f| {
            let name = self.cx.s.text(*f);
            (list.wanted)(name) && !others.contains(&name) && self.sees(at, *f)
        });
        let offers = fields.into_iter().enumerate().map(|(i, f)| {
            let (name, field) = (self.cx.s.text(f).to_owned(), What::Item(Kind::Field));
            self.offer(name, (field, f), i, list, |w| w.field_ty(t, f))
        });
        Some(offers.collect())
    }

    /// The type of the value that the name of an item gives: a type gives a value of itself.
    fn value_of(&mut self, d: D) -> T {
        let kind = if d == NO { Kind::Other } else { self.cx.s.kind(d) };
        match kind {
            Kind::Struct | Kind::Union | Kind::Enum | Kind::Variant => {
                let of = if kind == Kind::Variant {
                    self.cx.s.def(d).parent
                } else {
                    d
                };
                let args = self.cx.fresh(of);
                self.cx.s.t.with_args(K::Adt, &[of], args, ..)
            }
            Kind::Fn | Kind::Const | Kind::Static | Kind::Type => self.gives(d, Vec::new(), None),
            _ => Terms::ERROR,
        }
    }

    /// Whether a trait can have an impl for one of these types.
    fn applies(&mut self, of: D, types: &[T]) -> bool {
        types.iter().any(|&this| {
            let ans = self.cx.probe(|cx| {
                let args = cx.fresh(of);
                let own = cx.s.t.arg(args, 0);
                let goal = cx.s.t.with_args(K::Is, &[of], args, ..);
                cx.goal(goal);
                cx.unify(own, this)
            });
            ans != Ans::No
        })
    }

    /// The names of the items that these types can have: those of the inherent impls, the bounds and `traits`.
    fn names_of(&mut self, types: &[T], traits: &[D], list: &Listing<'_>, method: bool) -> Vec<S> {
        let mut holders: Vec<D> = Vec::new();
        for &t in types {
            let key = self.cx.s.key(t);
            holders.extend(self.cx.s.holders().flat_map(|part| part.inherent(key)));
            match self.cx.s.t.kind(t) {
                K::Param | K::Dyn => {
                    let bounds = self.cx.bounds_of(t);
                    let traits = bounds.iter().filter(|c| self.cx.s.t.kind(**c) == K::Is);
                    holders.extend(traits.map(|c| self.cx.s.t.def(*c)));
                }
                K::Adt if !method && self.cx.s.kind(self.cx.s.t.def(t)) == Kind::Enum => {
                    holders.push(self.cx.s.t.def(t));
                }
                _ => {}
            }
        }
        holders.extend(traits.iter().copied().filter(|of| self.applies(*of, types)));
        // No code can call `Drop::drop`.
        let s = &self.cx.s;
        let drop_trait = s.known("drop");
        let items = holders
            .into_iter()
            .filter(|d| *d != drop_trait)
            .flat_map(|d| s.items(d));
        let offered = items.filter(|d| self.offered(**d, list.wanted, method));
        let mut out: Vec<S> = offered.map(|d| s.def(*d).name).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    fn offered(&self, d: D, wanted: &dyn Fn(&str) -> bool, method: bool) -> bool {
        let s = &self.cx.s;
        !s.flag(d, UNSTABLE) && (!method || s.flag(d, METHOD)) && wanted(s.text(d))
    }

    /// The fields and the methods that a name after the `.` of a value can select, when the type of the value is known.
    pub(super) fn after_dot(&mut self, at: At, recv: T, list: &Listing<'_>) -> Option<Vec<Offer>> {
        if recv == NO || self.is_unknown(recv) {
            return None;
        }
        let mut out: Vec<Offer> = Vec::new();
        let (mut step, mut count) = (Some(recv), 0);
        while let Some(t) = step.filter(|_| count < 32) {
            let t = self.cx.resolved(t);
            let fields: Vec<(String, D, T)> = match self.cx.s.t.kind(t) {
                K::Tuple => {
                    let parts = self.cx.s.t.args(t).iter().enumerate();
                    parts.map(|(i, t)| (i.to_string(), NO, *t)).collect()
                }
                K::Adt if self.cx.s.kind(self.cx.s.t.def(t)) != Kind::Enum => {
                    let mut fields = self.cx.s.items(self.cx.s.t.def(t)).to_vec();
                    fields.retain(|f| self.sees(at, *f));
                    let typed = |f: D| (self.cx.s.text(f).to_owned(), f, self.field_ty(t, f));
                    fields.into_iter().map(typed).collect()
                }
                _ => Vec::new(),
            };
            for (name, d, ty) in fields {
                if (list.wanted)(&name) && !out.iter().any(|o| o.name == name) {
                    out.push(self.offer(name, (What::Item(Kind::Field), d), count, list, |_| ty));
                }
            }
            (step, count) = (self.cx.deref(t, false), count + 1);
        }
        let (steps, traits) = (self.steps(recv), self.in_scope(at).0);
        let borrowed = |w: &mut Self, t| [t, w.cx.s.t.reference(false, t), w.cx.s.t.reference(true, t)];
        let types: Vec<T> = steps.iter().flat_map(|(t, _)| borrowed(self, *t)).collect();
        let near = self.names_of(&types, &traits, list, true);
        for &name in &near {
            out.extend(self.offer_method(at, &steps, name, &traits, list));
        }
        let s = &self.cx.s;
        let drop_trait = s.known("drop");
        let (mut far, mut repeated) = (Vec::new(), Map::default());
        // Each trait owns one consecutive group of methods. Check its scope once before ranking.
        let groups = s.holders().flat_map(|part| part.methods.chunk_by(|a, b| a.0 == b.0));
        for group in groups {
            let of = group[0].0;
            if of == drop_trait || traits.binary_search(&of).is_ok() {
                continue;
            }
            let start = far.len();
            for &(_, name) in group {
                if near.binary_search(&name).is_err()
                    && let Some(order) = (list.far)(s.names.text(name))
                {
                    far.push((order, name, of));
                }
            }
            if far.len() - start > 1 {
                repeated.insert(of, OnceCell::new());
            }
        }
        far.sort_unstable();
        let from = self.src.names(at).and_then(|scope| self.src.krate.normal(scope));
        let local = OnceCell::new();
        let first = out.len();
        for (_, name, of) in far {
            // A trait without a path or without an impl gives no method.
            let single = OnceCell::new();
            let cache = repeated.get(&of);
            let import = cache.unwrap_or(&single).get_or_init(|| {
                if !self.sees(at, of) {
                    return None;
                }
                let paths = list.paths.get_or_init(|| self.paths());
                let route = match paths.step(of) {
                    Some((module, name)) => Route::External(module, name),
                    None => {
                        let from = from?;
                        local.get_or_init(|| self.trait_imports(from)).get(&of)?.1
                    }
                };
                self.applies(of, &types).then(|| (paths, route, OnceCell::new()))
            });
            if let Some((paths, route, path)) = import
                && let Some(mut offer) = self.offer_method(at, &steps, name, &[of], list)
            {
                offer.import = Some(if cache.is_some() {
                    path.get_or_init(|| self.import(paths, *route)).clone()
                } else {
                    self.import(paths, *route)
                });
                out.push(offer);
                if out.len() - first == IMPORTS {
                    break;
                }
            }
        }
        Some(out)
    }

    fn offer_method(
        &mut self,
        at: At,
        steps: &[(T, bool)],
        name: S,
        traits: &[D],
        list: &Listing<'_>,
    ) -> Option<Offer> {
        let m = self.cx.mark();
        let offer = self.method_of(at, steps, name, traits).map(|pick| {
            let name = self.cx.s.names.text(name).to_owned();
            let (d, steps) = (pick.item, pick.steps.len() - 1);
            self.offer(name, (What::Item(self.cx.s.kind(d)), d), steps, list, |w| {
                w.gives(d, pick.args, Some(pick.this))
            })
        });
        self.cx.undo(m);
        offer
    }

    /// The items that a name after the `::` of a type can select.
    pub(super) fn after_type(&mut self, at: At, t: T, list: &Listing<'_>) -> Option<Vec<Offer>> {
        let t = self.cx.normal(t);
        if self.is_unknown(t) {
            return None;
        }
        let (mut out, traits) = (Vec::new(), self.in_scope(at).0);
        for name in self.names_of(&[t], &traits, list, false) {
            let m = self.cx.mark();
            if let Some((item, args)) = self.associated(at, t, name, &traits) {
                let (kind, name) = (self.cx.s.kind(item), self.cx.s.names.text(name).to_owned());
                out.push(self.offer(name, (What::Item(kind), item), 0, list, |w| match kind {
                    Kind::Variant => t,
                    _ => w.gives(item, args, None),
                }));
            }
            self.cx.undo(m);
        }
        Some(out)
    }

    /// The functions and the constants of a trait.
    pub(super) fn after_trait(&mut self, of: D, list: &Listing<'_>) -> Vec<Offer> {
        let mut items = self.cx.s.items(of).to_vec();
        items.retain(|d| self.offered(*d, list.wanted, false));
        let offers = items.into_iter().map(|d| {
            let (name, what) = (self.cx.s.text(d).to_owned(), What::Item(self.cx.s.kind(d)));
            self.offer(name, (what, d), 0, list, |w| w.gives(d, Vec::new(), None))
        });
        offers.collect()
    }

    /// The type of the value of an item, or of the value that a call of it returns.
    fn gives(&mut self, item: D, mut args: Vec<T>, this: Option<T>) -> T {
        let def = *self.cx.s.def(item);
        if def.ty == NO {
            return Terms::ERROR;
        }
        while args.len() < self.cx.s.arity(item) {
            args.push(self.cx.var());
        }
        let args = self.tuple(&args);
        let ty = self.cx.s.t.subst(def.ty, args);
        let ty = self.cx.normal(ty);
        if def.kind != Kind::Fn {
            return ty;
        }
        if let Some(this) = this {
            self.cx.unify(self.cx.s.t.arg(ty, 1), this);
        }
        self.cx.s.t.arg(ty, 0)
    }

    /// A name with its definition. `ty` gives the type of its value or of the value that it returns.
    fn offer(
        &mut self,
        name: String,
        (what, d): (What, D),
        steps: usize,
        list: &Listing<'_>,
        ty: impl FnOnce(&mut Self) -> T,
    ) -> Offer {
        let m = self.cx.mark();
        let fits = !self.is_unknown(list.want) && {
            let ty = ty(self);
            !self.is_unknown(ty) && self.cx.attempt(|cx| cx.fits(ty, list.want))
        };
        self.cx.undo(m);
        let s = &self.cx.s;
        Offer {
            named: list.name == Some(&name),
            suits: list.place.takes(what),
            name,
            what,
            method: d != NO && s.flag(d, METHOD),
            holder: if d == NO || s.def(d).parent == NO {
                Kind::Other
            } else {
                s.kind(s.def(d).parent)
            },
            path: if d == NO { String::new() } else { s.names_to(d) },
            steps,
            import: None,
            fits,
        }
    }
}
