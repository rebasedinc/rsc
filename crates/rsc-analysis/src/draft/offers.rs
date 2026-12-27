//! The names that can complete the one at the cursor of a draft.

use std::collections::BTreeSet;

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
    pub(super) names: &'l Holders,
}

/// The definitions of a store that hold items by name.
#[derive(Debug, Default)]
pub(super) struct Holders {
    /// The inherent impls by the key of the self type.
    inherent: Map<u32, Vec<D>>,
    traits: Vec<D>,
    /// Each name of a public item of another crate, with the module that gives it the shortest path. The shortest path of
    /// an item comes first.
    paths: Vec<(D, D, S)>,
}

/// A name that a scope gives, and its definition or [`NO`].
type Given<'n> = (&'n str, What, D);

/// The namespace of a name: a type, a value or a macro.
const fn space(what: What) -> u8 {
    match what {
        What::Item(Kind::Macro) => 2,
        What::Item(Kind::Fn | Kind::Const | Kind::Static | Kind::Variant) | What::Local => 1,
        _ => 0,
    }
}

impl World<'_> {
    /// The definitions that hold methods and other items.
    pub(super) fn holders(&self) -> Holders {
        let (s, mut out) = (&self.cx.s, Holders::default());
        for d in 0..s.count() {
            let def = s.def(d);
            match def.kind {
                Kind::Impl if def.of == NO && def.ty != NO => out.inherent.entry(s.key(def.ty)).or_default().push(d),
                Kind::Trait => out.traits.push(d),
                _ => {}
            }
        }
        // The shorter path comes first, and `std` before the other crates. It has each item of `core`. A prelude gives only
        // what no other path does.
        let mut crates: Vec<&str> = self.crates().collect();
        crates.sort_by_key(|name| (*name != "std", *name != "core"));
        if crates.first() == Some(&"std") {
            crates.retain(|name| *name != "core");
        }
        let roots = crates.iter().map(|name| s.path(name, false)).filter(|d| *d != NO);
        let roots: Vec<D> = roots.collect();
        let (mut queues, mut last_name) = ([roots.clone(), Vec::new()], vec![NO; s.count() as usize]);
        for last in 0..queues.len() {
            let mut next = 0;
            while let Some(&module) = queues[last].get(next) {
                next += 1;
                for [name, d] in s.items(module).as_chunks().0 {
                    // The code can name each of these crates, so it needs no path through another one.
                    let root = s.def(*d).parent == NO && roots.contains(d);
                    if root || s.flag(*d, HIDDEN | UNSTABLE) || last_name[*d as usize] == *name {
                        continue;
                    }
                    let new = std::mem::replace(&mut last_name[*d as usize], *name) == NO;
                    let prelude = last > 0 || s.names.text(*name) == "prelude";
                    out.paths.push((*d, module, *name));
                    if new && s.kind(*d) == Kind::Mod {
                        queues[usize::from(prelude)].push(*d);
                    }
                }
            }
        }
        out.paths.sort_by_key(|path| path.0);
        out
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

    /// The names that a module of another crate gives, or the variants of an enum.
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
        all.filter(|(_, d)| !s.flag(*d, HIDDEN | UNSTABLE))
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
    fn in_reach(&self, scope: Option<usize>) -> Vec<(Given<'_>, usize)> {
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
    pub(super) fn without_path(&mut self, at: At, locals: Vec<(String, What, T)>, list: &Listing<'_>) -> Vec<Offer> {
        let scope = self.src.names(at);
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        let first = locals.len();
        for (steps, (name, what, t)) in locals.into_iter().enumerate() {
            if (list.wanted)(&name) && seen.insert((name.clone(), space(what))) {
                let path = text(self, t, Print::Editor).unwrap_or_default();
                let offer = self.offer(name, (what, NO), steps, list, |_| t);
                out.push(Offer { path, ..offer });
            }
        }
        let reach = self.in_reach(scope);
        let near = reach
            .iter()
            .filter(|((name, ..), _)| !["_", CURSOR].contains(name) && (list.wanted)(name));
        let near = near.filter(|((name, what, _), _)| seen.insert(((*name).to_owned(), space(*what))));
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
            let names = match own {
                Some((module, _)) => self.given_in(*module, from),
                None => self.given_by(module).collect(),
            };
            names.iter().any(|given| given.0 == next)
        };
        let helps = |d: &D| {
            let whole = || s.kind(*d) != Kind::Mod || list.next.is_none_or(|next| holds(*d, next));
            !near.contains(d) && list.place.takes(What::Item(s.kind(*d))) && whole()
        };
        let mut found = Vec::new();
        for (module, name, named) in self.importable(from) {
            if let Some(order) = (list.far)(name) {
                let length = std::iter::successors(Some(module), |module| krate.parent(*module)).count();
                let all = self.named(named).into_iter().filter(helps);
                found.extend(all.map(|d| (order, length, name, d, Err(module))));
            }
        }
        for (d, module, name) in &list.names.paths {
            let name = s.names.text(*name);
            if let Some(order) = (list.far)(name).filter(|_| helps(d)) {
                found.push((order, self.route(*module, list).len(), name, *d, Ok(*module)));
            }
        }
        found.sort_unstable();
        let mut seen = BTreeSet::new();
        let paths = found.into_iter().filter_map(|(_, _, name, d, module)| {
            let way = match module {
                Err(module) => self.way(from, module)?,
                Ok(module) => self.route(module, list).join("::"),
            };
            seen.insert(d).then(|| (name.to_owned(), d, format!("{way}::{name}")))
        });
        paths.take(IMPORTS).collect()
    }

    /// Each name of the crate that the code of the module `from` can import, with the module that gives it. A private
    /// import gives none.
    fn importable(&self, from: usize) -> impl Iterator<Item = (usize, &str, &Named)> {
        let krate = self.src.krate;
        let modules = std::iter::once(0).chain(krate.modules().map(|module| module.0));
        modules.flat_map(move |module| {
            let own = move |named: &Named| match named {
                Named::Local(file, start) => krate.item_at(*file, *start).is_none_or(|item| item.module == module),
                _ => false,
            };
            krate.bound(module).filter_map(move |(name, (named, vis))| {
                let named = named.as_ref()?;
                let shown = *vis != Visibility::Restricted(module) || own(named);
                (shown && name != "_" && krate.accessible(from, *vis)).then_some((module, name, named))
            })
        })
    }

    /// The path to a module of the crate, when the code of the module `from` can use it.
    fn way(&self, from: usize, module: usize) -> Option<String> {
        let krate = self.src.krate;
        let Some(up) = krate.parent(module) else {
            return Some("crate".to_owned());
        };
        let name = self.cx.s.text(*self.modules.get(&module)?);
        let seen = krate
            .module(module)
            .is_some_and(|item| krate.accessible(from, item.nominal));
        // No path leads to a module in a function.
        let opens = krate.opens(up, &["self", name]) == Some(module);
        Some(self.way(from, up).filter(|_| seen && opens)? + "::" + name)
    }

    /// The names of the shortest path to a module of another crate.
    fn route(&self, mut module: D, list: &Listing<'_>) -> Vec<&str> {
        let (s, mut out) = (&self.cx.s, Vec::new());
        while let Some((_, up, name)) = list.names.path(module) {
            out.push(s.names.text(*name));
            module = *up;
        }
        out.push(s.text(module));
        out.reverse();
        out
    }

    /// The path that imports an item for the code of a scope.
    fn import(&self, scope: Option<usize>, d: D, list: &Listing<'_>) -> Option<String> {
        if let Some((_, module, name)) = list.names.path(d) {
            return Some(self.route(*module, list).join("::") + "::" + self.cx.s.names.text(*name));
        }
        let from = self.src.krate.normal(scope?)?;
        let all = self
            .importable(from)
            .filter(|(_, _, named)| self.definition(named) == d);
        let paths = all.filter_map(|(module, name, _)| Some(self.way(from, module)? + "::" + name));
        paths.min_by_key(|path| path.matches("::").count())
    }

    /// The names after a path that has only names: those of a module, or the variants of an enum.
    pub(super) fn after_path(&mut self, at: At, path: &[&str], list: &Listing<'_>) -> Option<Vec<Offer>> {
        let (krate, scope) = (self.src.krate, self.src.names(at)?);
        let found = match krate.opens(scope, path) {
            _ if path == [""] => self.given_crates().collect(),
            Some(inner) => self.given_in(inner, krate.normal(scope)?),
            None => match self.resolve(at, path, false) {
                (Res::Def(d), used) if used == path.len() => self.given_by(d).collect(),
                _ => return None,
            },
        };
        let mut seen = BTreeSet::new();
        let found = found.into_iter().filter(|(name, what, _)| {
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
                let args = self.cx.s.t.args(args).to_vec();
                self.make(K::Adt, &[of], &args)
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
                let list = cx.s.t.args(args).to_vec();
                let goal = cx.is(of, &list);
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
            holders.extend(list.names.inherent.get(&self.cx.s.key(t)).into_iter().flatten());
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
        let mut out: Vec<S> = holders
            .iter()
            .flat_map(|d| self.items_of(*d, list.wanted, method))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The names of the items of a definition that the list takes. No code can call `Drop::drop`.
    fn items_of(&self, holder: D, wanted: &dyn Fn(&str) -> bool, method: bool) -> Vec<S> {
        let s = &self.cx.s;
        if holder == s.known("drop") {
            return Vec::new();
        }
        let offered = s.items(holder).iter().filter(|d| self.offered(**d, wanted, method));
        offered.map(|d| s.def(*d).name).collect()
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
        let mut far: Vec<(usize, S, D)> = Vec::new();
        for &of in list.names.traits.iter().filter(|of| traits.binary_search(of).is_err()) {
            let names = self.items_of(of, &|name| (list.far)(name).is_some(), true);
            let names = names.into_iter().filter(|name| near.binary_search(name).is_err());
            far.extend(names.filter_map(|name| Some(((list.far)(self.cx.s.names.text(name))?, name, of))));
        }
        far.sort_unstable();
        let (scope, mut imports) = (self.src.names(at), Map::default());
        for (_, name, of) in far {
            // A trait without a path or without an impl gives no method.
            let import = imports.entry(of).or_insert_with(|| {
                let import = Some(of)
                    .filter(|of| self.sees(at, *of))
                    .and_then(|of| self.import(scope, of, list));
                import.filter(|_| self.applies(of, &types))
            });
            if let Some(import) = import
                .clone()
                .filter(|_| out.iter().filter(|o| o.import.is_some()).count() < IMPORTS)
            {
                let offer = self.offer_method(at, &steps, name, &[of], list);
                let import = Some(import);
                out.extend(offer.map(|offer| Offer { import, ..offer }));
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

impl Holders {
    /// The path to an item of another crate: its module and its name there.
    fn path(&self, d: D) -> Option<&(D, D, S)> {
        let first = self.paths.partition_point(|path| path.0 < d);
        self.paths.get(first).filter(|path| path.0 == d)
    }
}
