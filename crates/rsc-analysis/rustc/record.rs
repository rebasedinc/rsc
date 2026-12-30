//! The definitions and the types that rustc has, as rows of a store. No crate of rsc links the compiler, so a program
//! that does takes this text ([`rsc_analysis::WRITER`]). It compiles with rustc 1.100 and each later one. Two nightlies
//! of one release can have two forms of a name, so the text takes each form.

use std::collections::HashMap;

use crate::store::{
    AUTO, BadRecord, D, DEFAULT, Def, FREES, HIDDEN, K, Kind, L, LIFETIME, LOCAL, METHOD, NEGATIVE, NO, PRIMS, PUBLIC,
    RESTRICTED, Record, SKIP_ARRAY, SKIP_BOXED, Store, T, TUPLE, Terms, UNIT, UNSTABLE, constant_flag, packing,
};
use rustc_attr_ir::find_attr;
use rustc_hir::{
    def::{CtorKind, DefKind, MacroKinds, Res},
    def_id::DefId,
};
use rustc_middle::ty::{
    self, AssocContainer, GenericArgKind, GenericParamDefKind, Ty, TyCtxt, TypeVisitableExt as _,
    fast_reject::SimplifiedType,
};
use rustc_span::{Span, Symbol};

/// Writes definitions and types into a store.
pub(crate) struct Writer<'tcx> {
    tcx: TyCtxt<'tcx>,
    /// The first byte of a place in a file of the crate that rustc compiles.
    place: fn(TyCtxt<'_>, Span) -> Option<usize>,
    pub(crate) store: Store,
    ids: HashMap<DefId, D>,
    /// The definition of rustc for each one of the store.
    defs: Vec<DefId>,
    /// The definitions of other crates without facts.
    queue: Vec<DefId>,
    /// The index of each parameter without the lifetimes.
    indices: HashMap<DefId, Vec<u32>>,
}

/// The number of a row. A record holds less than 2^32 of them.
fn row(n: usize) -> u32 {
    u32::try_from(n).expect("a row has 32 bits")
}

impl<'tcx> Writer<'tcx> {
    pub(crate) fn new(tcx: TyCtxt<'tcx>, place: fn(TyCtxt<'_>, Span) -> Option<usize>) -> Self {
        Self {
            tcx,
            place,
            store: Store::default(),
            ids: HashMap::new(),
            defs: Vec::new(),
            queue: Vec::new(),
            indices: HashMap::new(),
        }
    }

    fn name(&mut self, name: Symbol) -> u32 {
        self.store.names.add(name.as_str())
    }

    /// The row of a definition.
    pub(crate) fn def(&mut self, id: DefId) -> D {
        let tcx = self.tcx;
        let kind = tcx.def_kind(id);
        if matches!(kind, DefKind::Ctor(..) | DefKind::ForeignMod) {
            return self.def(tcx.parent(id));
        }
        if let Some(d) = self.ids.get(&id) {
            return *d;
        }
        let root = id.is_crate_root();
        let parent = if root { NO } else { self.def(tcx.parent(id)) };
        let of = match kind {
            DefKind::Mod => Kind::Mod,
            DefKind::Struct | DefKind::ForeignTy => Kind::Struct,
            DefKind::Union => Kind::Union,
            DefKind::Enum => Kind::Enum,
            DefKind::Variant => Kind::Variant,
            DefKind::Field => Kind::Field,
            DefKind::Trait | DefKind::TraitAlias => Kind::Trait,
            DefKind::TyAlias | DefKind::AssocTy => Kind::Type,
            DefKind::Fn | DefKind::AssocFn => Kind::Fn,
            DefKind::Const { .. } | DefKind::AssocConst { .. } => Kind::Const,
            DefKind::Static { .. } => Kind::Static,
            DefKind::Impl { .. } => Kind::Impl,
            DefKind::OpaqueTy => Kind::Opaque,
            DefKind::Macro(_) => Kind::Macro,
            _ => Kind::Other,
        };
        let name = if root {
            Some(tcx.crate_name(id.krate))
        } else {
            tcx.opt_item_name(id)
        };
        let mut def = Def::new(of, name.map_or(NO, |name| self.name(name)), parent);
        if let Some(local) = id.as_local() {
            def.flags |= LOCAL;
            let span = tcx.def_ident_span(local);
            def.place = span.and_then(|s| (self.place)(tcx, s)).map_or(NO, row);
        } else if name.is_some() && !root && !matches!(of, Kind::Impl | Kind::Opaque | Kind::Other) {
            def.flags |= if tcx.visibility(id).is_public() { PUBLIC } else { 0 };
            def.flags |= if tcx.lookup_stability(id).is_some_and(|s| s.is_unstable()) {
                UNSTABLE
            } else {
                0
            };
            def.flags |= if tcx.is_doc_hidden(id) { HIDDEN } else { 0 };
        }
        if kind == DefKind::AssocFn && tcx.associated_item(id).is_method() {
            def.flags |= METHOD;
        }
        let d = self.store.define(def);
        self.ids.insert(id, d);
        self.defs.push(id);
        if of == Kind::Impl {
            self.store.change(d).ty = self.ty(tcx.type_of(id).skip_binder(), id);
        }
        if !id.is_local() {
            self.queue.push(id);
        }
        d
    }

    /// The index of each parameter of a definition without the lifetimes.
    fn indices(&mut self, id: DefId) -> Vec<u32> {
        if let Some(indices) = self.indices.get(&id) {
            return indices.clone();
        }
        let generics = self.tcx.generics_of(id);
        let mut indices = generics.parent.map_or_else(Vec::new, |p| self.indices(p));
        let mut next = row(indices.iter().filter(|i| **i != NO).count());
        for p in &generics.own_params {
            let lifetime = matches!(p.kind, GenericParamDefKind::Lifetime);
            indices.push(if lifetime { NO } else { next });
            next += u32::from(!lifetime);
        }
        self.indices.insert(id, indices.clone());
        indices
    }

    /// The terms of some arguments without the lifetimes.
    pub(crate) fn args(&mut self, args: impl Iterator<Item = ty::GenericArg<'tcx>>, owner: DefId) -> Vec<T> {
        let term = |a: ty::GenericArg<'tcx>| match a.kind() {
            GenericArgKind::Type(t) => Some(self.ty(t, owner)),
            GenericArgKind::Const(c) => Some(self.constant(c, owner)),
            GenericArgKind::Lifetime(_) => None,
        };
        args.filter_map(term).collect()
    }

    fn term(&mut self, t: ty::Term<'tcx>, owner: DefId) -> T {
        match t.kind() {
            ty::TermKind::Ty(t) => self.ty(t, owner),
            ty::TermKind::Const(c) => self.constant(c, owner),
        }
    }

    fn param(&mut self, index: u32, name: Symbol, owner: DefId) -> T {
        let index = self.indices(owner).get(index as usize).copied().unwrap_or(NO);
        let name = self.name(name);
        if index == NO {
            return Terms::ERROR;
        }
        self.store.t.make(K::Param, &[index, name], &[])
    }

    fn constant(&mut self, c: ty::Const<'tcx>, owner: DefId) -> T {
        match c.kind() {
            ty::ConstKind::Param(p) => self.param(p.index, p.name, owner),
            ty::ConstKind::Value(v) => match v.try_to_leaf() {
                Some(leaf) => self.store.t.value(leaf.to_bits_unchecked()),
                None => Terms::ERROR,
            },
            ty::ConstKind::Alias(..)
                if !c.has_param()
                    && let env = ty::TypingEnv::fully_monomorphized()
                    && let Ok(v) = self.tcx.try_normalize_erasing_regions(env, ty::Unnormalized::new(c))
                    && matches!(v.kind(), ty::ConstKind::Value(_)) =>
            {
                self.constant(v, owner)
            }
            ty::ConstKind::Alias(_, alias) => {
                let id: DefId = match alias.kind {
                    ty::AliasConstKind::Projection { def_id } => def_id.into(),
                    ty::AliasConstKind::Free { def_id } => def_id.into(),
                    _ => return Terms::ERROR,
                };
                self.applied(K::Alias, id, alias.args.iter(), owner)
            }
            _ => Terms::ERROR,
        }
    }

    /// A term of a definition and its arguments.
    fn applied(&mut self, kind: K, id: DefId, args: impl Iterator<Item = ty::GenericArg<'tcx>>, owner: DefId) -> T {
        let args = self.args(args, owner);
        let d = self.def(id);
        self.store.t.make(kind, &[d], &args)
    }

    /// The term of a type in the generics of `owner`.
    pub(crate) fn ty(&mut self, t: Ty<'tcx>, owner: DefId) -> T {
        match t.kind().clone() {
            ty::Bool | ty::Char | ty::Int(_) | ty::Uint(_) | ty::Float(_) | ty::Never | ty::Str => {
                let name = t.to_string();
                let number = PRIMS.iter().position(|p| *p == name);
                number.map_or(Terms::ERROR, |p| Terms::prim(row(p)))
            }
            ty::Adt(adt, args) => self.applied(K::Adt, adt.did(), args.iter(), owner),
            ty::Foreign(id) => {
                let d = self.def(id);
                self.store.t.make(K::Adt, &[d], &[])
            }
            ty::Array(t, n) => {
                let parts = [self.ty(t, owner), self.constant(n, owner)];
                self.store.t.make(K::Array, &[], &parts)
            }
            ty::Slice(t) => {
                let t = self.ty(t, owner);
                self.store.t.make(K::Slice, &[], &[t])
            }
            ty::RawPtr(inner, m) | ty::Ref(_, inner, m) => {
                let inner = self.ty(inner, owner);
                let kind = if t.is_ref() { K::Ref } else { K::Ptr };
                self.store.t.make(kind, &[m.is_mut().into()], &[inner])
            }
            ty::FnDef(id, args) => self.applied(K::FnDef, id, args.skip_binder().iter(), owner),
            ty::FnPtr(sig, header) => self.sig(sig.with(header).skip_binder(), owner),
            ty::Tuple(parts) => {
                let parts: Vec<T> = parts.iter().map(|t| self.ty(t, owner)).collect();
                self.store.t.make(K::Tuple, &[], &parts)
            }
            ty::Closure(id, _) | ty::Coroutine(id, _) | ty::CoroutineClosure(id, _) => {
                let at = (self.place)(self.tcx, self.tcx.def_span(id)).map_or(NO, row);
                self.store.t.make(K::Closure, &[at, 0], &[])
            }
            ty::Dynamic(clauses, _) => {
                let mut parts: Vec<(u32, D, T)> = Vec::new();
                for clause in clauses.iter() {
                    parts.push(self.existential(clause.skip_binder(), owner));
                }
                parts.sort_unstable();
                let parts: Vec<T> = parts.into_iter().map(|p| p.2).collect();
                self.store.t.make(K::Dyn, &[], &parts)
            }
            ty::Alias(_, alias) => {
                let id: DefId = match alias.kind {
                    ty::AliasTyKind::Projection { def_id } => match self.tcx.opt_rpitit_info(def_id.into()) {
                        Some(ty::ImplTraitInTraitData::Trait { opaque_def_id, .. }) => opaque_def_id,
                        _ => def_id.into(),
                    },
                    ty::AliasTyKind::Inherent { def_id } => def_id.into(),
                    ty::AliasTyKind::Opaque { def_id } => def_id.into(),
                    ty::AliasTyKind::Free { def_id } => def_id.into(),
                };
                self.applied(K::Alias, id, alias.args.iter(), owner)
            }
            ty::Param(p) => self.param(p.index, p.name, owner),
            ty::Pat(t, _) => self.ty(t, owner),
            _ => Terms::ERROR,
        }
    }

    /// A clause of a `dyn` type: its rank, its definition and its term.
    fn existential(&mut self, clause: ty::ExistentialPredicate<'tcx>, owner: DefId) -> (u32, D, T) {
        let (rank, kind, id, mut parts) = match clause {
            ty::ExistentialPredicate::Trait(t) => (0, K::Is, t.def_id, Vec::new()),
            ty::ExistentialPredicate::Projection(p) => (1, K::Gives, p.def_id, vec![self.term(p.term, owner)]),
            ty::ExistentialPredicate::AutoTrait(id) => (2, K::Is, id, Vec::new()),
        };
        parts.push(Terms::THIS);
        match clause {
            ty::ExistentialPredicate::Trait(t) => parts.extend(self.args(t.args.iter(), owner)),
            ty::ExistentialPredicate::Projection(p) => parts.extend(self.args(p.args.iter(), owner)),
            ty::ExistentialPredicate::AutoTrait(_) => {}
        }
        let d = self.def(id);
        (rank, d, self.store.t.make(kind, &[d], &parts))
    }

    fn sig(&mut self, sig: ty::FnSig<'tcx>, owner: DefId) -> T {
        let mut parts = vec![self.ty(sig.output(), owner)];
        for t in sig.inputs() {
            parts.push(self.ty(*t, owner));
        }
        self.store.t.make(K::FnPtr, &[sig.safety().is_unsafe().into()], &parts)
    }

    fn clauses(&mut self, list: &[(ty::Clause<'tcx>, Span)], owner: DefId) -> L {
        let mut out = Vec::new();
        for (clause, _) in list {
            match clause.kind().skip_binder() {
                ty::ClauseKind::Trait(t) if t.polarity == ty::ClausePolarity::Positive => {
                    out.push(self.applied(K::Is, t.trait_ref.def_id, t.trait_ref.args.iter(), owner));
                }
                ty::ClauseKind::Projection(p) => {
                    let mut args = vec![self.term(p.term, owner)];
                    args.extend(self.args(p.projection_term.args.iter(), owner));
                    let d = self.def(p.def_id().into());
                    out.push(self.store.t.make(K::Gives, &[d], &args));
                }
                _ => {}
            }
        }
        self.store.add_list(&out)
    }

    /// The items of a trait or an impl. rustc adds a type without a name for each `impl Trait` in a result.
    fn members(&mut self, id: DefId) -> Vec<D> {
        let tcx = self.tcx;
        let all = tcx.associated_item_def_ids(id).iter();
        let named = all.filter(|item| tcx.opt_rpitit_info(**item).is_none());
        named.map(|item| self.def(*item)).collect()
    }

    /// The parameters of a definition: the number of those of the parents, and the list of its own.
    fn generics(&mut self, id: DefId) -> (u32, L) {
        let generics = self.tcx.generics_of(id);
        let above = generics.parent.map_or_else(Vec::new, |p| self.indices(p));
        let mut list = Vec::new();
        for p in &generics.own_params {
            let (flag, default) = match p.kind {
                GenericParamDefKind::Lifetime => continue,
                GenericParamDefKind::Type { has_default, synthetic } => {
                    let default = has_default.then(|| self.ty(self.tcx.type_of(p.def_id).skip_binder(), id));
                    (if synthetic { 2 } else { 0 }, default)
                }
                GenericParamDefKind::Const { has_default, .. } => {
                    let default = has_default.then(|| self.tcx.const_param_default(p.def_id).skip_binder());
                    let ty = self.ty(self.tcx.type_of(p.def_id).skip_binder(), id);
                    let ty = (self.store.t.kind(ty) == K::Prim).then(|| self.store.t.def(ty));
                    (constant_flag(ty), default.map(|c| self.constant(c, id)))
                }
            };
            list.extend([self.name(p.name), flag, default.unwrap_or(NO)]);
        }
        let before = above.iter().filter(|i| **i != NO).count();
        (row(before), self.store.add_list(&list))
    }

    /// Write each fact of a definition of another crate.
    fn fill(&mut self, id: DefId) {
        let (tcx, d) = (self.tcx, self.ids[&id]);
        let kind = tcx.def_kind(id);
        let mut def = *self.store.def(d);
        let mut items = Vec::new();
        if !matches!(
            kind,
            DefKind::Mod | DefKind::ForeignTy | DefKind::Field | DefKind::Static { .. } | DefKind::Macro(_)
        ) && def.kind != Kind::Other
        {
            (def.before, def.generics) = self.generics(id);
            let own = tcx.generics_of(id).own_params.iter();
            let lifetimes = own.filter(|p| matches!(p.kind, GenericParamDefKind::Lifetime)).count();
            def.flags |= row(lifetimes.min(3)) * LIFETIME;
            if kind != DefKind::Variant {
                def.clauses = self.clauses(tcx.explicit_clauses_of(id).clauses, id);
            }
        }
        match kind {
            DefKind::Mod => {
                let mut names = Vec::new();
                for child in tcx.module_children(id) {
                    if let Res::Def(kind, target) = child.res
                        && child.vis.is_public()
                        && !matches!(kind, DefKind::Use | DefKind::ExternCrate)
                        && !matches!(kind, DefKind::Macro(kinds) if !kinds.contains(MacroKinds::BANG))
                    {
                        names.push([self.name(child.ident.name), self.def(target)]);
                    }
                }
                // A tuple struct is a type and a value.
                names.sort_unstable();
                names.dedup();
                items.extend(names.as_flattened());
            }
            DefKind::Struct | DefKind::Union => {
                let adt = tcx.adt_def(id);
                if adt.is_struct()
                    && let Some(pack) = adt.repr().pack
                {
                    def.flags |= packing(pack.bytes());
                }
                let fields = adt.non_enum_variant();
                def.flags |= constructor(fields);
                items.extend(fields.fields.iter().map(|f| self.def(f.did)));
            }
            DefKind::Enum => items.extend(tcx.adt_def(id).variants().iter().map(|v| self.def(v.def_id))),
            DefKind::Variant => {
                let variant = tcx.adt_def(tcx.parent(id)).variant_with_id(id);
                def.flags |= constructor(variant);
                items.extend(variant.fields.iter().map(|f| self.def(f.did)));
            }
            DefKind::Field => {
                let owner = tcx.parent(id);
                let owner = if tcx.def_kind(owner) == DefKind::Variant {
                    tcx.parent(owner)
                } else {
                    owner
                };
                let ty = tcx.type_of(id).skip_binder();
                if ty
                    .walk()
                    .any(|part| part.as_type().is_some_and(|t| matches!(t.kind(), ty::Pat(..))))
                {
                    def.flags |= RESTRICTED;
                }
                def.ty = self.ty(ty, owner);
            }
            DefKind::TraitAlias => def.bounds = self.clauses(tcx.explicit_implied_clauses_of(id).skip_binder(), id),
            DefKind::Trait => {
                let of = tcx.trait_def(id);
                def.flags |= if of.has_auto_impl { AUTO } else { 0 };
                def.flags |= if of.skip_array_during_method_dispatch {
                    SKIP_ARRAY
                } else {
                    0
                };
                def.flags |= if of.skip_boxed_slice_during_method_dispatch {
                    SKIP_BOXED
                } else {
                    0
                };
                def.bounds = self.clauses(tcx.explicit_implied_clauses_of(id).skip_binder(), id);
                items.extend(self.members(id));
            }
            DefKind::AssocTy | DefKind::AssocConst { .. } | DefKind::AssocFn => {
                let item = tcx.associated_item(id);
                let in_trait = item.container == AssocContainer::Trait;
                if let AssocContainer::TraitImpl(Ok(of)) = item.container {
                    def.of = self.def(of);
                }
                let has = !in_trait || tcx.defaultness(id).has_value();
                def.flags |= if has { DEFAULT } else { 0 };
                if kind == DefKind::AssocTy && in_trait {
                    def.bounds = self.clauses(tcx.explicit_item_bounds(id).skip_binder(), id);
                }
                if kind == DefKind::AssocFn {
                    def.ty = self.sig(tcx.fn_sig(id).skip_binder().skip_binder(), id);
                } else if kind != DefKind::AssocTy || has {
                    def.ty = self.ty(tcx.type_of(id).skip_binder(), id);
                }
            }
            DefKind::Fn => def.ty = self.sig(tcx.fn_sig(id).skip_binder().skip_binder(), id),
            DefKind::TyAlias | DefKind::Const { .. } | DefKind::Static { .. } => {
                def.ty = self.ty(tcx.type_of(id).skip_binder(), id);
            }
            DefKind::OpaqueTy => def.bounds = self.clauses(tcx.explicit_item_bounds(id).skip_binder(), id),
            DefKind::Impl { of_trait } => {
                if of_trait {
                    let of = tcx.impl_trait_ref(id).skip_binder();
                    def.of = self.applied(K::Is, of.def_id, of.args.iter(), id);
                    let negative = tcx.impl_polarity(id) == ty::ImplPolarity::Negative;
                    def.flags |= if negative { NEGATIVE } else { 0 };
                }
                items.extend(self.members(id));
            }
            _ => {}
        }
        if matches!(def.kind, Kind::Struct | Kind::Union | Kind::Enum) && kind != DefKind::ForeignTy {
            def.flags |= if find_attr!(tcx, id, RustcInsignificantDtor) {
                FREES
            } else {
                0
            };
        }
        if matches!(def.kind, Kind::Struct | Kind::Union | Kind::Enum | Kind::Trait) {
            self.inherent(id, SimplifiedType::Adt(id));
        }
        def.items = self.store.add_list(&items);
        *self.store.change(d) = def;
    }

    /// The inherent impls of a type of another crate.
    fn inherent(&mut self, id: DefId, key: SimplifiedType) {
        let other = self.tcx.incoherent_impls(key).iter().filter(|i| !i.is_local());
        self.tcx
            .inherent_impls(id)
            .iter()
            .chain(other)
            .for_each(|i| _ = self.def(*i));
    }

    /// The name of a definition, or the start of the file of a crate.
    pub(crate) fn span(&self, d: D) -> Option<Span> {
        let id = *self.defs.get(d as usize)?;
        if id.is_crate_root() {
            let span = self.tcx.def_span(id);
            let file = self.tcx.sess.source_map().lookup_source_file(span.lo());
            return Some(span.with_lo(file.start_pos));
        }
        self.tcx.def_ident_span(id)
    }

    /// The record of these definitions. `spot` gives the path of the file and the first byte of a span there.
    pub(crate) fn export(&self, spot: impl Fn(Span) -> Option<(String, u32)>) -> Result<Record, BadRecord> {
        let (types, own) = self.store.export(0)?;
        Ok(Record::new(types, own.into_iter().map(|d| spot(self.span(d)?))))
    }

    /// Write each crate that this one uses: the public names, each impl, and what these name.
    pub(crate) fn record(&mut self) {
        let tcx = self.tcx;
        for (item, id) in tcx.lang_items().iter() {
            let d = self.def(id);
            self.store.know(item.name().as_str(), d);
        }
        for &krate in tcx.crates(()) {
            let (d, name) = (self.def(krate.as_def_id()), tcx.crate_name(krate));
            // No other crate can name the crates that the standard library uses.
            if ["alloc", "core", "proc_macro", "std", "test"].contains(&name.as_str()) {
                self.store.know(&format!("crate {name}"), d);
            }
            tcx.trait_impls_in_crate(krate).iter().for_each(|i| _ = self.def(*i));
        }
        for key in primitives() {
            tcx.incoherent_impls(key).iter().for_each(|i| _ = self.def(*i));
        }
        while let Some(id) = self.queue.pop() {
            self.fill(id);
        }
    }
}

/// The types with inherent impls that no definition holds.
pub(crate) fn primitives() -> impl Iterator<Item = SimplifiedType> {
    let ints = [
        ty::IntTy::Isize,
        ty::IntTy::I8,
        ty::IntTy::I16,
        ty::IntTy::I32,
        ty::IntTy::I64,
        ty::IntTy::I128,
    ];
    let uints = ints.map(ty::IntTy::to_unsigned);
    let floats = [ty::FloatTy::F16, ty::FloatTy::F32, ty::FloatTy::F64, ty::FloatTy::F128];
    let both = [ty::Mutability::Not, ty::Mutability::Mut];
    let others = [
        SimplifiedType::Bool,
        SimplifiedType::Char,
        SimplifiedType::Str,
        SimplifiedType::Slice,
        SimplifiedType::Array,
        SimplifiedType::Never,
    ];
    others
        .into_iter()
        .chain(ints.map(SimplifiedType::Int))
        .chain(uints.map(SimplifiedType::Uint))
        .chain(floats.map(SimplifiedType::Float))
        .chain(both.map(SimplifiedType::Ptr))
        .chain(both.map(SimplifiedType::Ref))
}

/// How the constructor of a struct or a variant is written.
fn constructor(of: &ty::VariantDef) -> u32 {
    match of.ctor_kind() {
        Some(CtorKind::Fn) => TUPLE,
        Some(CtorKind::Const) => UNIT,
        None => 0,
    }
}
