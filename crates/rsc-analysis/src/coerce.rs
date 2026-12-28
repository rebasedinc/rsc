//! The coercions of the pinned compiler (`rustc_hir_typeck/src/coercion.rs`).

use crate::{solve::*, store::*};

impl Cx {
    /// Whether a value of the type `from` can stand where `to` is necessary. After a `false`, a part can be bound.
    pub(crate) fn fits(&mut self, from: T, to: T) -> bool {
        let (from, to) = (self.at(from), self.at(to));
        if self.s.t.number(from) == Some(NEVER) {
            if self.unknown(to) {
                self.diverge(to);
            }
            return true;
        }
        if self.unknown(from) {
            return self.unify(from, to);
        }
        if self.attempt(|cx| cx.unsize(from, to)) {
            return true;
        }
        let t = &self.s.t;
        let mutable = |x: T| t.def(x) == 1;
        match (t.kind(from), t.kind(to)) {
            (K::Ref | K::Ptr, K::Ptr) if mutable(from) || !mutable(to) => self.unify(t.arg(from, 0), t.arg(to, 0)),
            (K::Ref, K::Ref) if mutable(from) || !mutable(to) => {
                let (mut step, y) = (Some(t.arg(from, 0)), t.arg(to, 0));
                while let Some(x) = step {
                    if self.equate(x, y) {
                        return true;
                    }
                    step = self.deref(x, false);
                }
                false
            }
            (K::FnDef | K::Closure | K::FnPtr, K::FnPtr) => {
                let Some(sig) = self.signature(from) else { return false };
                let t = &self.s.t;
                let [x, y] = [sig, to].map(|s| t.args(s).to_vec());
                t.def(sig) <= t.def(to) && x.len() == y.len() && x.iter().zip(&y).all(|(x, y)| self.unify(*x, *y))
            }
            _ => self.unify(from, to),
        }
    }

    /// Whether a coercion can change this type.
    pub(crate) fn flexible(&self, t: T) -> bool {
        match self.kind(t) {
            K::Ref | K::Ptr | K::FnDef | K::Closure => true,
            K::Adt => {
                let key = self.s.key(self.at(t));
                self.s.impls(self.k.coerce_unsized, key).next().is_some()
            }
            _ => false,
        }
    }

    /// A pointer to a type with a size becomes a pointer to a slice or a `dyn`.
    pub(crate) fn unsize(&mut self, from: T, to: T) -> bool {
        let t = &self.s.t;
        match (t.kind(from), t.kind(to)) {
            (K::Ref, K::Ref | K::Ptr) | (K::Ptr, K::Ptr) if t.def(from) >= t.def(to) => {
                self.unsize_inner(t.arg(from, 0), t.arg(to, 0))
            }
            (K::Adt, K::Adt) if t.def(from) == t.def(to) => {
                let impls: Vec<D> = self.s.impls(self.k.coerce_unsized, self.s.key(from)).collect();
                impls.into_iter().any(|d| self.attempt(|cx| cx.unsize_by(d, from, to)))
            }
            _ => false,
        }
    }

    /// Use an impl of `CoerceUnsized`.
    fn unsize_by(&mut self, d: D, from: T, to: T) -> bool {
        let (def, args, k) = (*self.s.def(d), self.fresh(d), self.k);
        let of = self.s.t.subst(def.of, args);
        let of = self.normal(of);
        self.unify(self.s.t.arg(of, 0), from)
            && self.unify(self.s.t.arg(of, 1), to)
            && self.s.list(def.clauses).to_vec().into_iter().all(|c| {
                let c = self.s.t.subst(c, args);
                let of = if self.s.t.kind(c) == K::Is { self.s.t.def(c) } else { NO };
                let [x, y] = [0, 1].map(|i| self.at(self.s.t.arg(c, i)));
                if of == k.unsize {
                    self.unsize_inner(x, y)
                } else if of == k.coerce_unsized {
                    self.unsize(x, y)
                } else {
                    self.goal(c);
                    true
                }
            })
    }

    /// Whether a goal says that a variable stands for a type with a size.
    fn is_sized(&self, var: T) -> bool {
        let sized = |c: T| self.s.t.def(c) == self.k.sized && self.at(self.s.t.arg(c, 0)) == var;
        self.goals.iter().any(|g| sized(g.clause))
    }

    fn unsize_inner(&mut self, x: T, y: T) -> bool {
        let (x, y) = (self.at(x), self.at(y));
        let t = &self.s.t;
        match (t.kind(x), t.kind(y)) {
            (K::Array, K::Slice) => self.unify(t.arg(x, 0), t.arg(y, 0)),
            (K::Dyn, K::Dyn) => {
                let (has, need) = (self.bounds_of(x), self.s.t.args(y).to_vec());
                need.into_iter().all(|c| {
                    let c = self.s.t.this_is(c, x);
                    has.iter().any(|h| self.equate(*h, c))
                })
            }
            // Only a type with a size becomes a trait object.
            (K::Var, K::Dyn) if self.is_sized(x) => {
                for c in self.s.t.args(y).to_vec() {
                    let c = self.s.t.this_is(c, x);
                    self.goal(c);
                }
                true
            }
            (K::Var | K::Error | K::Slice, _) => false,
            (_, K::Dyn) if t.number(x) != Some(STR) => {
                for c in t.args(y).to_vec() {
                    let c = self.s.t.this_is(c, x);
                    self.goal(c);
                }
                true
            }
            (K::Adt, K::Adt) if t.def(x) == t.def(y) && self.s.kind(t.def(x)) == Kind::Struct => {
                let [a, b] = [x, y].map(|r| t.args(r).to_vec());
                let [from, to] = [x, y].map(|t| self.tail(t).unwrap_or(Terms::ERROR));
                let fits = self.unsize_inner(from, to);
                // The parameters that the last field does not hold stay.
                for (x, y) in a.into_iter().zip(b).filter(|_| fits) {
                    self.attempt(|cx| cx.unify(x, y));
                }
                fits
            }
            _ => false,
        }
    }
}
