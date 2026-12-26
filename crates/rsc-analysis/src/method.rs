//! Method lookup with the rules of the pinned compiler (`rustc_hir_typeck/src/method/probe.rs`).

use std::rc::Rc;

use rsc_syntax::Edition;

use crate::{
    draft::{Listing, Offer},
    lower::*,
    solve::*,
    store::*,
};

/// What gives the arguments of the holder of an item.
#[derive(Clone, Copy, Debug)]
enum Via {
    Impl(D),
    /// A where clause, or a bound of a `dyn`.
    Clause(T),
    Trait(D),
}

#[derive(Clone, Debug)]
pub(crate) struct Pick {
    pub(crate) item: D,
    /// The arguments of the impl or the trait.
    pub(crate) args: Vec<T>,
    /// The type of `self` after the adjustments.
    pub(crate) this: T,
    /// The types of [`World::steps`], up to the one that has the method.
    pub(crate) steps: Vec<T>,
}

/// No candidate, or an answer that needs an unknown part.
enum Not {
    Found,
    Known,
}

impl Cx {
    /// Use a candidate. `this` is the type of the `self` argument, or the self type of the path with `path`.
    fn take(&mut self, (item, from): (D, Via), this: T, path: bool) -> Option<Vec<T>> {
        let args = match from {
            Via::Impl(d) | Via::Trait(d) => self.fresh(d),
            Via::Clause(c) => c,
        };
        let own = match from {
            _ if !path => self.s.t.arg(self.s.def(item).ty, 1),
            Via::Impl(d) => self.s.def(d).ty,
            _ => NO,
        };
        let own = if own == NO {
            self.s.t.arg(args, 0)
        } else {
            self.s.t.subst(own, args)
        };
        let own = self.normal(own);
        if !self.unify(own, this) {
            return None;
        }
        let list = self.s.t.args(args).to_vec();
        match from {
            Via::Impl(d) => self.require(d, args),
            Via::Trait(d) => {
                let goal = self.is(d, &list);
                self.goal(goal);
            }
            Via::Clause(_) => {}
        }
        Some(list)
    }
}

impl World<'_> {
    fn is_unknown(&self, t: T) -> bool {
        self.cx.unknown(t) || self.cx.kind(t) == K::Error
    }

    /// The types that a receiver gives, each one behind one more `Deref`, up to one that is not known. True for the
    /// slice of an array.
    pub(crate) fn steps(&mut self, t: T) -> Vec<(T, bool)> {
        let (mut out, mut t) = (Vec::new(), self.cx.at(t));
        while out.len() < 32 && !self.is_unknown(t) {
            out.push((t, false));
            match self.cx.deref(t, true) {
                Some(next) => t = self.cx.at(next),
                None => break,
            }
        }
        if self.cx.s.t.kind(t) == K::Array {
            let of = self.cx.s.t.arg(t, 0);
            out.push((self.make(K::Slice, &[], &[of]), true));
        }
        out
    }

    /// The items with a name that a type has without a trait in scope.
    fn inherent(&mut self, at: At, t: T, name: S, out: &mut Vec<(D, Via)>) {
        let key = self.cx.s.key(t);
        if key != NO {
            let items = self.cx.s.inherent(key, name).filter(|item| self.sees(at, *item));
            out.extend(items.map(|item| (item, Via::Impl(self.cx.s.def(item).parent))));
        }
        if matches!(self.cx.s.t.kind(t), K::Param | K::Dyn) {
            for &c in self.cx.bounds_of(t).iter() {
                if self.cx.s.t.kind(c) == K::Is && self.cx.s.t.arg(c, 0) == t {
                    let found = self.cx.s.children(self.cx.s.t.def(c), name);
                    out.extend(found.map(|[item, _]| (item, Via::Clause(c))));
                }
            }
        }
    }

    /// Whether code at a place can name an item of an impl or a field.
    pub(crate) fn sees(&self, at: At, d: D) -> bool {
        self.cx.s.flag(d, PUBLIC) || self.site(d).is_some_and(|site| self.src.sees(at, site))
    }

    fn in_traits(&self, traits: &[D], name: S) -> Vec<(D, Via)> {
        let items = self.cx.s.of_traits(name).map(|item| (item, self.cx.s.def(item).parent));
        let in_scope = items.filter(|(_, of)| traits.binary_search(of).is_ok());
        in_scope.map(|(item, of)| (item, Via::Trait(of))).collect()
    }

    /// The one candidate that can hold.
    fn choose(&mut self, list: &[(D, Via)], this: T, path: bool, unstable: bool) -> Result<(D, Via), Not> {
        let (kind, k, edition) = (self.cx.s.t.kind(this), self.cx.k, self.src.edition);
        let boxed = kind == K::Adt && self.cx.s.t.def(this) == k.boxed;
        // The traits whose methods an old edition does not find by value.
        let skip = match kind {
            K::Array if edition < Edition::E2021 => SKIP_ARRAY,
            K::Adt if boxed && edition < Edition::E2024 && self.cx.kind(self.cx.s.t.arg(this, 0)) == K::Slice => {
                SKIP_BOXED
            }
            _ => 0,
        };
        let mut found: Option<(D, Via)> = None;
        for &(item, from) in list {
            let def = *self.cx.s.def(item);
            if def.ty == NO {
                return Err(Not::Known);
            }
            let skipped = !path && matches!(from, Via::Trait(d) if self.cx.s.flag(d, skip));
            if skipped || (def.flags & UNSTABLE != 0) != unstable {
                continue;
            }
            self.cx.unseen = false;
            match self.cx.probe(|cx| cx.take((item, from), this, path).is_some()) {
                Ans::No => continue,
                _ if self.cx.unseen => return Err(Not::Known),
                _ => {}
            }
            found = match (found, from) {
                (None, _) => Some((item, from)),
                // More than one clause of a trait leaves the arguments of the trait open.
                (Some((old, Via::Clause(c))), Via::Clause(new)) if old == item && c != new => {
                    Some((item, Via::Trait(def.parent)))
                }
                (Some(old), _) if old.0 == item => Some(old),
                _ => return Err(Not::Known),
            };
        }
        found.ok_or(Not::Found)
    }

    /// The method that a call selects.
    pub(crate) fn method(&mut self, at: At, recv: T, name: S, traits: &[D]) -> Option<Pick> {
        let steps = self.steps(recv);
        self.method_of(at, &steps, name, traits)
    }

    /// The method that a call selects for a receiver with these [`World::steps`].
    fn method_of(&mut self, at: At, steps: &[(T, bool)], name: S, traits: &[D]) -> Option<Pick> {
        let mut inherent = Vec::new();
        for &(t, _) in steps {
            self.inherent(at, t, name, &mut inherent);
        }
        let mut lists = [inherent, self.in_traits(traits, name)];
        for list in &mut lists {
            list.retain(|(item, _)| self.cx.s.flag(*item, METHOD));
        }
        for unstable in [false, true] {
            for (i, &(t, slice)) in steps.iter().enumerate() {
                // An unknown type can have an own method that wins over the one of a trait.
                if self.cx.s.t.kind(t) == K::Ref && self.is_unknown(self.cx.s.t.arg(t, 0)) {
                    return None;
                }
                let by_value = (!slice).then_some(t);
                let shared = self.cx.s.t.reference(false, t);
                let mutable = self.cx.s.t.reference(true, t);
                let raw = self.cx.s.t.kind(t) == K::Ptr && self.cx.s.t.def(t) == 1;
                let constant = raw.then(|| self.make(K::Ptr, &[0], &[self.cx.s.t.arg(t, 0)]));
                for this in [by_value, Some(shared), Some(mutable), constant].into_iter().flatten() {
                    for list in &lists {
                        match self.choose(list, this, false, unstable) {
                            Ok(c) => {
                                let steps = steps[..=i].iter().map(|s| s.0).collect();
                                let pick = |args| Pick {
                                    item: c.0,
                                    args,
                                    this,
                                    steps,
                                };
                                return self.cx.take(c, this, false).map(pick);
                            }
                            Err(Not::Known) => return None,
                            Err(Not::Found) => {}
                        }
                    }
                }
            }
        }
        None
    }

    /// The item that `T::name` selects, with the arguments of its holder.
    pub(crate) fn associated(&mut self, at: At, t: T, name: S, traits: &[D]) -> Option<(D, Vec<T>)> {
        let t = self.cx.at(t);
        if self.is_unknown(t) {
            return None;
        }
        if self.cx.s.t.kind(t) == K::Adt
            && self.cx.s.kind(self.cx.s.t.def(t)) == Kind::Enum
            && let Some([variant, _]) = self.cx.s.children(self.cx.s.t.def(t), name)
        {
            return Some((variant, self.cx.s.t.args(t).to_vec()));
        }
        let mut inherent = Vec::new();
        self.inherent(at, t, name, &mut inherent);
        let lists = [inherent, self.in_traits(traits, name)];
        for unstable in [false, true] {
            for list in &lists {
                match self.choose(list, t, true, unstable) {
                    Ok(c) => return self.cx.take(c, t, true).map(|args| (c.0, args)),
                    Err(Not::Known) => return None,
                    Err(Not::Found) => {}
                }
            }
        }
        None
    }

    /// The field that `t.name` selects: the type that has it, after each `Deref`, and its type.
    pub(crate) fn field(&mut self, at: At, t: T, name: &str) -> Option<(T, T)> {
        let mut step = Some(t);
        for _ in 0..32 {
            let t = self.cx.resolved(step?);
            let found = match self.cx.s.t.kind(t) {
                K::Tuple => name
                    .parse()
                    .ok()
                    .and_then(|i: usize| self.cx.s.t.args(t).get(i).copied()),
                K::Adt => {
                    let field = self.field_of(self.cx.s.t.def(t), name).filter(|f| self.sees(at, *f));
                    field.map(|f| self.field_ty(t, f))
                }
                _ => None,
            };
            if let Some(field) = found {
                return Some((t, field));
            }
            step = self.cx.deref(t, false);
        }
        None
    }

    /// The field of a struct or a variant.
    pub(crate) fn field_of(&self, d: D, name: &str) -> Option<D> {
        let s = &self.cx.s;
        let mut fields = s.items(d).iter().copied().filter(|_| s.kind(d) != Kind::Enum);
        fields.find(|f| s.text(*f) == name && s.flag(*f, LOCAL | PUBLIC))
    }

    /// The type of a field with the arguments of `adt`.
    pub(crate) fn field_ty(&mut self, adt: T, field: D) -> T {
        match self.cx.s.def(field).ty {
            NO => Terms::ERROR,
            ty => {
                let ty = self.cx.s.t.subst(ty, adt);
                self.cx.normal(ty)
            }
        }
    }

    /// The traits in scope, for each scope one time, and whether another trait or impl can exist. An impl of a trait has
    /// that trait in scope.
    pub(crate) fn in_scope(&mut self, at: At) -> (Rc<[D]>, bool) {
        let (file, start) = self.src.definition(at);
        let scope = self.src.krate.scope(file, start).map_or(NO, row);
        let own = match self.cx.holder(at.d) {
            NO => NO,
            up if self.cx.s.kind(up) == Kind::Trait => up,
            up => match self.cx.s.def(up).of {
                NO => NO,
                of => self.cx.s.t.def(of),
            },
        };
        let key = pair(scope, own);
        if let Some(list) = self.scopes.get(&key) {
            return list.clone();
        }
        let mut list = self.traits(at);
        if let Err(i) = list.binary_search(&own)
            && own != NO
        {
            list.insert(i, own);
        }
        let known = (list.into(), self.open(at));
        self.scopes.entry(key).or_insert(known).clone()
    }

    /// Whether a trait of a crate that can have more impls than its record has a method with this name.
    pub(crate) fn doubted(&self, traits: &[D], name: S) -> bool {
        let methods = self.in_traits(traits, name);
        methods
            .iter()
            .any(|(item, _)| self.cx.s.flag(self.cx.s.krate(*item).0, OPEN))
    }

    // The names of an editor.

    /// The definitions that hold methods and other items.
    pub(crate) fn holders(&self) -> Holders {
        let (s, mut out) = (&self.cx.s, Holders::default());
        for d in 0..s.count() {
            let def = s.def(d);
            match def.kind {
                Kind::Impl if def.of == NO && def.ty != NO => out.inherent.entry(s.key(def.ty)).or_default().push(d),
                Kind::Trait => out.traits.push(d),
                _ => {}
            }
        }
        out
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
        let mut out: Vec<S> = holders.iter().flat_map(|d| self.items_of(*d, list, method)).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// The names of the items of a definition that the list takes. No code can call `Drop::drop`.
    fn items_of(&self, holder: D, list: &Listing<'_>, method: bool) -> Vec<S> {
        let s = &self.cx.s;
        if holder == s.known("drop") {
            return Vec::new();
        }
        let offered = s.items(holder).iter().filter(|d| self.offered(**d, list, method));
        offered.map(|d| s.def(*d).name).collect()
    }

    fn offered(&self, d: D, list: &Listing<'_>, method: bool) -> bool {
        let s = &self.cx.s;
        !s.flag(d, UNSTABLE) && (!method || s.flag(d, METHOD)) && (list.wanted)(s.text(d))
    }

    /// The fields and the methods that a name after the `.` of a value can select, when the type of the value is known.
    pub(crate) fn after_dot(&mut self, at: At, recv: T, list: &Listing<'_>) -> Option<Vec<Offer>> {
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
                    out.push(self.offer(name, d, ty, count, None, list));
                }
            }
            (step, count) = (self.cx.deref(t, false), count + 1);
        }
        let (steps, traits) = (self.steps(recv), self.in_scope(at).0);
        let borrowed = |w: &mut Self, t| [t, w.cx.s.t.reference(false, t), w.cx.s.t.reference(true, t)];
        let types: Vec<T> = steps.iter().flat_map(|(t, _)| borrowed(self, *t)).collect();
        let near = self.names_of(&types, &traits, list, true);
        for &name in &near {
            out.extend(self.offer_method(at, &steps, name, &traits, None, list));
        }
        for &of in list.names.traits.iter().filter(|_| list.far) {
            let mut far = self.items_of(of, list, true);
            far.retain(|name| near.binary_search(name).is_err());
            if !far.is_empty() && traits.binary_search(&of).is_err() && self.sees(at, of) && self.applies(of, &types) {
                for name in far {
                    out.extend(self.offer_method(at, &steps, name, &[of], Some(of), list));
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
        import: Option<D>,
        list: &Listing<'_>,
    ) -> Option<Offer> {
        let m = self.cx.mark();
        let offer = self.method_of(at, steps, name, traits).map(|pick| {
            let ty = self.gives(pick.item, pick.args, Some(pick.this));
            let name = self.cx.s.names.text(name).to_owned();
            self.offer(name, pick.item, ty, pick.steps.len() - 1, import, list)
        });
        self.cx.undo(m);
        offer
    }

    /// The items that a name after the `::` of a type can select.
    pub(crate) fn after_type(&mut self, at: At, t: T, list: &Listing<'_>) -> Option<Vec<Offer>> {
        let t = self.cx.normal(t);
        if self.is_unknown(t) {
            return None;
        }
        let (mut out, traits) = (Vec::new(), self.in_scope(at).0);
        for name in self.names_of(&[t], &traits, list, false) {
            let m = self.cx.mark();
            if let Some((item, args)) = self.associated(at, t, name, &traits) {
                let ty = match self.cx.s.kind(item) {
                    Kind::Variant => t,
                    _ => self.gives(item, args, None),
                };
                let name = self.cx.s.names.text(name).to_owned();
                out.push(self.offer(name, item, ty, 0, None, list));
            }
            self.cx.undo(m);
        }
        Some(out)
    }

    /// The functions and the constants of a trait.
    pub(crate) fn after_trait(&mut self, of: D, list: &Listing<'_>) -> Vec<Offer> {
        let mut items = self.cx.s.items(of).to_vec();
        items.retain(|d| self.offered(*d, list, false));
        let offers = items.into_iter().map(|d| {
            let m = self.cx.mark();
            let (name, ty) = (self.cx.s.text(d).to_owned(), self.gives(d, Vec::new(), None));
            let offer = self.offer(name, d, ty, 0, None, list);
            self.cx.undo(m);
            offer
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

    /// A name with the type of its value or of the value that it returns.
    fn offer(&mut self, name: String, d: D, ty: T, steps: usize, import: Option<D>, list: &Listing<'_>) -> Offer {
        let m = self.cx.mark();
        let known = !self.is_unknown(list.want) && !self.is_unknown(ty);
        let fits = known && self.cx.attempt(|cx| cx.fits(ty, list.want));
        self.cx.undo(m);
        Offer {
            named: list.name == Some(&name),
            name,
            kind: if d == NO { Kind::Field } else { self.cx.s.kind(d) },
            method: d != NO && self.cx.s.flag(d, METHOD),
            of_trait: d != NO && self.cx.s.kind(self.cx.s.def(d).parent) == Kind::Trait,
            path: if d == NO { String::new() } else { self.cx.s.names_to(d) },
            steps,
            import: import.map(|of| self.cx.s.names_to(of)),
            fits,
        }
    }
}

/// The definitions of a store that hold items by name.
#[derive(Debug, Default)]
pub(crate) struct Holders {
    /// The inherent impls by the key of the self type.
    inherent: Map<u32, Vec<D>>,
    traits: Vec<D>,
}
