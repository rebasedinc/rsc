//! Whether the type of an expression follows from its own parts, as the pinned `expr_type_is_certain` reads it. The
//! engine knows the type in each case, but some rules stay silent when the code does not show it.

use super::*;

/// How many locals the question follows. Each operator can ask two times.
const HOPS: u32 = 8;

fn contains(terms: &Terms, t: T, part: T) -> bool {
    t == part || terms.has(t, PARAM) && terms.args(t).iter().any(|a| contains(terms, *a, part))
}

/// Whether a definition has no generic parameter of its own.
fn free(s: &Store, d: D) -> bool {
    s.arity(d) == s.def(d).before as usize && s.lifetimes(d) == 0
}

impl<'a> Typed<'a> {
    /// Whether the type of an expression follows from its own parts.
    #[must_use]
    pub fn certain(&self, expr: SyntaxNode<'_>) -> bool {
        self.own(expr).is_some_and(|n| self.follows(n, false, HOPS))
    }

    /// `argument` tells an argument of a call, where a number needs no suffix.
    fn follows(&self, n: SyntaxNode<'a>, argument: bool, hops: u32) -> bool {
        let part = |n| self.follows(n, argument, hops);
        let mut kids = n.child_nodes();
        match n.kind() {
            N::Literal => {
                let named = ["f32", "f64"].iter().chain(&INTEGERS).any(|ty| text(n).ends_with(ty));
                argument || named || !text(n).starts_with(|c: char| c.is_ascii_digit())
            }
            N::Prefix => kids.last().is_some_and(part),
            N::Binary => match kids.collect::<Vec<_>>()[..] {
                [_, sign, ty] if text(sign) == "as" => self.complete(ty),
                [a, _, b] => part(a) || part(b),
                _ => false,
            },
            N::Aggregate if text(n).starts_with('(') => kids.all(part),
            N::Aggregate if text(n).starts_with('[') => !has(n, ";") && kids.any(part),
            N::Aggregate => kids.next().is_some_and(|path| self.decides(path)),
            N::Path if text(n) == "self" => true,
            N::Path if let Some(local) = self.locals.at(n.range().start).and_then(|i| self.locals.get(i)) => {
                let node = |range: &Option<Range<usize>>| self.node(range.as_ref()?, None);
                node(&local.ty).is_some_and(|ty| self.complete(ty))
                    || hops > 0 && node(&local.value).is_some_and(|v| self.follows(v, false, hops - 1))
            }
            N::Path => self.decides(n),
            N::Postfix if text(n).ends_with(')') => {
                let Some(function) = kids.next() else { return false };
                let method = crate::method_name(n).is_some();
                let callee = self.callee(if method { n } else { function }).map(|(d, _)| d);
                let receiver = if method { function.child_nodes().next() } else { None };
                let (named, known) = match receiver {
                    Some(receiver) => (
                        callee.is_some_and(|d| self.unique(d)),
                        self.follows(receiver, false, hops),
                    ),
                    None => (self.follows(function, false, hops), true),
                };
                let mut given =
                    || callee.is_some_and(|d| self.inferable(d)) && kids.all(|a| self.follows(a, true, hops));
                known && (named || given())
            }
            // A field and an index.
            N::Postfix => !text(n).ends_with('?') && !has(n, "await") && kids.next().is_some_and(part),
            _ => false,
        }
    }

    /// Whether a type or a list of arguments leaves no part open: no `_`, and no path without its arguments.
    fn complete(&self, node: SyntaxNode<'a>) -> bool {
        let closed = |ty: SyntaxNode<'a>| {
            let path = child(ty, N::Path).filter(|_| !has(ty, "dyn") && !has(ty, "impl"));
            let Some(path) = path.filter(|p| text(*p) != "Self" && child(*p, N::Generics).is_none()) else {
                return text(ty) != "_";
            };
            let s = self.types.store();
            let named = spelled(path).and_then(|(names, _)| self.named(path.range().start, &names, false));
            // An alias has its own parameters, and its type has the ones of the definition behind it.
            let alias = named.map(|named| self.types.target(&named));
            let alias = alias.filter(|d| *d != NO && s.kind(*d) == Kind::Type);
            let held = || self.term(path).filter(|t| matches!(s.t.kind(*t), K::Adt | K::Alias));
            // The path of a type can leave out a lifetime.
            let d = alias.or_else(|| held().map(|t| s.t.def(t)));
            d.is_none_or(|d| s.arity(d) == s.def(d).before as usize)
        };
        node.descendants().filter(|n| n.kind() == N::Type).all(closed)
    }

    /// Whether a path states each generic parameter of its definition, or has none to state.
    fn decides(&self, path: SyntaxNode<'a>) -> bool {
        let Some((d, _)) = self.callee(path) else {
            return self.parameter(path);
        };
        let Some((names, list)) = spelled(path) else {
            return false;
        };
        let s = self.types.store();
        let def = s.def(d);
        let up = Some(def.parent).filter(|up| *up != NO);
        // The arguments after the last name, or after a name before it.
        let stated = |last: bool| list.is_some_and(|(list, k)| (k == names.len()) == last && self.complete(list));
        match (def.kind, up.map(|up| s.kind(up))) {
            _ if names == ["Self"] => true,
            _ if names.iter().rev().nth(1) == Some(&"Self") => false,
            (Kind::Fn | Kind::Const, Some(Kind::Impl)) => {
                self.unique(d) && (up.is_some_and(|up| free(&s, s.t.def(s.def(up).ty))) || stated(false))
            }
            (Kind::Fn, Some(Kind::Trait)) => stated(true),
            (Kind::Fn | Kind::Struct | Kind::Union, _) => free(&s, d) || stated(true),
            (Kind::Variant, _) => up.is_some_and(|up| free(&s, up)) || stated(true) || stated(false),
            (Kind::Const | Kind::Static, up) => up != Some(Kind::Trait),
            _ => false,
        }
    }

    /// Whether an item is the only one with its name in the inherent impls of a struct, a union or an enum, so that the
    /// path of the type finds it.
    fn unique(&self, d: D) -> bool {
        let s = self.types.store();
        let def = s.def(d);
        let up = Some(def.parent).filter(|up| *up != NO).map(|up| s.def(up));
        let own = up.filter(|up| up.kind == Kind::Impl && up.of == NO && s.t.kind(up.ty) == K::Adt);
        own.is_some_and(|up| s.inherent(s.key(up.ty), def.name).count() == 1)
    }

    /// Whether the types of the arguments decide each generic parameter of a function or a constructor.
    fn inferable(&self, d: D) -> bool {
        let mut w = self.world();
        let (sig, params, holder) = (w.cx.declared(d), w.cx.own_args(d), w.cx.holder(d));
        let s = &w.cx.s;
        let typed = |d: D| {
            s.lifetimes(d) == 0
                && s.list(s.def(d).generics)
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .all(|p| p[1] & 3 != 1)
        };
        let given = |p: &T| s.t.args(sig)[1..].iter().any(|t| contains(&s.t, *t, *p));
        sig != NO && typed(d) && (holder == NO || typed(holder)) && params.iter().all(given)
    }
}
