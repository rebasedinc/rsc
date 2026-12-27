//! The names that can complete the one at the cursor of a draft.

use crate::{lower::*, solve::*, store::*};

/// A name that can complete the one at the cursor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Offer {
    /// The name.
    pub name: String,
    /// The kind of its definition.
    pub kind: Kind,
    /// Whether it is a function with a `self` parameter.
    pub method: bool,
    /// Whether a trait declares it.
    pub of_trait: bool,
    /// The path of its definition from the root of its crate. A field of a tuple has none.
    pub path: String,
    /// The number of `Deref` steps from the receiver to the type that has it.
    pub steps: usize,
    /// The path of the trait that the code must import first.
    pub import: Option<String>,
    /// The place takes its value, or the value that it returns.
    pub fits: bool,
    /// The place has the same name: a field, a `let` or a parameter of a function of the crate.
    pub named: bool,
}

/// What a list of names needs.
pub(super) struct Listing<'l> {
    pub(super) wanted: &'l dyn Fn(&str) -> bool,
    pub(super) far: bool,
    pub(super) want: T,
    pub(super) name: Option<&'l str>,
    pub(super) names: &'l Holders,
}

/// The definitions of a store that hold items by name.
#[derive(Debug, Default)]
pub(super) struct Holders {
    /// The inherent impls by the key of the self type.
    inherent: Map<u32, Vec<D>>,
    traits: Vec<D>,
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
    pub(super) fn after_type(&mut self, at: At, t: T, list: &Listing<'_>) -> Option<Vec<Offer>> {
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
    pub(super) fn after_trait(&mut self, of: D, list: &Listing<'_>) -> Vec<Offer> {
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
