//! What a name of a draft names.

use std::ops::Range;

use rsc_syntax::ast::{Ast, Id, K as A, NONE};

use super::{Defined, Draft, Drafts, Spot, What, function, name_before, parent, word};
use crate::{
    LocalKind, Locals,
    body::*,
    lower::*,
    store::*,
    typed::ty::{Print, text},
};

/// What a name names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Named {
    /// A local: the bytes of its name where the function declares it, and its type when that is known.
    Local(Range<usize>, Option<String>),
    /// An item, a field, a variant, a macro or a generic parameter, with what it is.
    Item(Defined, What),
}

impl Drafts<'_> {
    /// What the name before the cursor names. With `own`, the name of an item in the impl of a trait names that item, and
    /// else the item of the trait. No answer for a name that needs an unknown type or a macro without an expansion.
    pub fn named(&mut self, draft: &Draft, own: bool) -> Option<Named> {
        let named = self.read(draft, |w, answers, at, tree| {
            let cursor = draft.cursor as usize;
            let name = draft.text.get(..cursor)?.rsplit(|c| !word(c)).next()?;
            let locals = function(tree, cursor).map(Locals::of).unwrap_or_default();
            match locals.at(cursor).and_then(|index| locals.get(index)) {
                Some(local) if local.kind == LocalKind::Generic => w.generic(at.d, name),
                Some(local) => {
                    let ty = answers.names.get(&(at.file, row(local.name.start)));
                    let [start, end] = [local.name.start, local.name.end].map(|at| draft.place(row(at)));
                    Some(Named::Local(
                        start..end,
                        ty.and_then(|t| text(w, *t, Print::Editor(at.d))),
                    ))
                }
                None => w.item_before(at, draft, name, answers, own),
            }
        });
        named.flatten()
    }
}

/// Whether a path stands for a value, in an expression or in a pattern.
fn is_value(ast: &Ast<'_>, path: Id) -> bool {
    let Some(up) = parent(ast, path) else {
        return ast.items.iter().any(|item| item.value == path);
    };
    match ast.get(up).kind {
        A::Struct | A::PatStruct | A::Seg | A::Bound | A::Pred | A::GenParam | A::FnParam | A::SelfParam => false,
        A::TyRef | A::TyPtr | A::TySlice | A::TyTup | A::TyParen | A::TyFn | A::TyUnsafe | A::TyBounds => false,
        A::BindEq | A::BindBound | A::ArgType => false,
        A::Cast | A::StLet | A::Param | A::Closure => ast.kid(up, 1) != path,
        A::TryAs => ast.kid(up, 0) != path,
        A::TyArray => ast.kid(up, 1) == path,
        A::FieldDef => ast.kid(up, 2) == path,
        _ => true,
    }
}

impl World<'_> {
    /// The definition or the generic parameter with a name that ends at the cursor.
    fn item_before(&mut self, at: At, draft: &Draft, name: &str, answers: &Answers, own: bool) -> Option<Named> {
        let ast = self.src.ast(at.file);
        let id = name_before(ast, draft.cursor)?;
        let (n, at, up) = (ast.get(id), self.within(at, ast.get(id).lo), parent(ast, id));
        let called = |id: Id| answers.callee.get(&pair(at.file, id)).map(|called| called.0);
        let d = match n.kind {
            A::StItem => {
                let d = self.declared(at, id)?;
                let of = Some(self.cx.holder(d))
                    .filter(|up| !own && *up != NO)
                    .map_or(NO, |up| self.cx.s.def(up).of);
                if of == NO {
                    Some(d)
                } else {
                    self.child_of(self.cx.s.t.def(of), name)
                }
            }
            A::Variant | A::FieldDef => self.declared(at, id),
            A::GenParam => return self.generic(at.d, name),
            A::PatIdent => called(id),
            A::Field | A::TupleField => {
                let recv = answers.ty[at.file as usize][ast.kid(id, 0) as usize];
                Some(self.field(at, Some(recv).filter(|t| *t != NO)?, name)?.1)
            }
            A::FieldInit | A::PatField => self.field_of(called(ast.kid(up?, 0))?, name),
            A::Mac => {
                let path: Vec<&str> = draft
                    .text
                    .get(n.lo as usize..n.b as usize)?
                    .split("::")
                    .map(str::trim)
                    .collect();
                self.listed(at, &path, true)
            }
            A::UseTree => {
                let before = draft.before.iter().flatten().map(String::as_str);
                self.listed(at, &before.chain([name]).collect::<Vec<_>>(), false)
            }
            _ => match (up?, ast.get(up?).kind) {
                (up, A::MethodCall) => called(up),
                (up, A::Path) => {
                    let (count, value) = (ast.kids(up).iter().position(|seg| *seg == id)? + 1, is_value(ast, up));
                    let whole = count == ast.kids(up).len();
                    if count == 1
                        && ast.get(up).a == NONE
                        && let Some(generic) = self.generic(at.d, name)
                    {
                        return Some(generic);
                    }
                    let found = called(up)
                        .filter(|_| whole)
                        .or_else(|| self.path_item(at, up, count, value && whole));
                    // A generic argument can be a constant.
                    let argument = whole && parent(ast, up).is_some_and(|up| ast.get(up).kind == A::Seg);
                    found.or_else(|| self.path_item(at, up, count, true).filter(|_| argument))
                }
                _ => None,
            },
        };
        d.filter(|d| *d != NO)
            .map(|d| Named::Item(self.defined(d), What::Item(self.cx.s.kind(d))))
    }

    /// The item, the variant or the field that a node of the draft declares.
    fn declared(&self, at: At, id: Id) -> Option<D> {
        let ast = self.src.ast(at.file);
        let d = match ast.get(id).kind {
            A::StItem => {
                let place = self.src.draft.places.iter().find(|place| place.0 == ast.lo(id))?.1;
                self.local(place.0, place.1)
            }
            A::Variant => self.child_of(
                self.declared(at, parent(ast, id)?)?,
                self.src.text(at.file, ast.item_of(id).name),
            )?,
            _ => self.child_of(self.declared(at, parent(ast, id)?)?, self.src.name(at.file, id))?,
        };
        Some(d).filter(|d| *d != NO)
    }

    /// The field, the variant or the item of a trait with a name.
    fn child_of(&self, d: D, name: &str) -> Option<D> {
        let s = &self.cx.s;
        s.items(d).iter().copied().find(|item| s.text(*item) == name)
    }

    /// A generic parameter with a name of an item or of its holders.
    fn generic(&self, d: D, name: &str) -> Option<Named> {
        let (site, id) = self.parameter(d, name)?;
        let place = self.src.origin(site.file, self.src.ast(site.file).get(id).a);
        let defined = Defined {
            path: [&self.cx.s.names_to(site.d), "::", name].concat(),
            place: place.map(|(file, at)| Spot::Crate(file.to_owned(), at as usize)),
        };
        Some(Named::Item(defined, What::Generic))
    }

    /// The definition that the first `count` names of a path name. `value` tells the namespace of the last one.
    fn path_item(&mut self, at: At, path: Id, count: usize, value: bool) -> Option<D> {
        let (ast, all) = (self.src.ast(at.file), self.names(at.file, path));
        let (names, n) = (&all[..count], ast.get(path));
        if n.a == NONE || count <= n.b as usize {
            let module = self.src.names(at).and_then(|scope| self.src.krate.opens(scope, names));
            if let Some(module) = module.and_then(|module| self.modules.get(&module)).filter(|_| !value) {
                return Some(*module);
            }
            match self.resolve(at, names, value) {
                (Res::Def(d), used) if used == count => return Some(d),
                (Res::Type(t), used) if used == count => {
                    return (self.cx.s.t.kind(t) == K::Adt).then(|| self.cx.s.t.def(t));
                }
                _ => {}
            }
        }
        if let Some(of) = self.prefix_trait(at, path, count - 1) {
            return self
                .child_of(of, names[count - 1])
                .filter(|d| (self.cx.s.kind(*d) == Kind::Type) != value);
        }
        let of = self.prefix_ty(at, path, count - 1);
        if value {
            let of = Some(of).filter(|of| self.cx.s.t.kind(*of) == K::Adt)?;
            let variant = self.child_of(self.cx.s.t.def(of), names[count - 1])?;
            return Some(variant).filter(|d| self.cx.s.kind(*d) == Kind::Variant);
        }
        let item = self.assoc_ty(at, of, ast.kid(path, count - 1), count == 2 && names[0] == "Self");
        (self.cx.s.t.kind(item) == K::Alias).then(|| self.cx.s.t.def(item))
    }

    /// The definition of a path of names, by the names that the scope and the modules give. With `rules` it is a macro.
    fn listed(&mut self, at: At, path: &[&str], rules: bool) -> Option<D> {
        let (name, before) = path.split_last()?;
        let given = if before.is_empty() {
            self.in_reach(self.src.names(at))
                .into_iter()
                .map(|given| given.0)
                .collect()
        } else {
            self.given_after(at, before)?
        };
        let macros = What::Item(Kind::Macro);
        let named = given
            .into_iter()
            .find(|(given, what, d)| given == name && *d != NO && (!rules || *what == macros));
        Some(named?.2)
    }
}
