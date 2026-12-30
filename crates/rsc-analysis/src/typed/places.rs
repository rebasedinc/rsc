//! What the place of an expression asks of its type, and what the compiler adjusts there.

use super::*;

/// The most locals that one value goes through.
const DEPTH: usize = 16;

/// The type that a definition states for an expression: the parameter that takes it, the field that a struct
/// expression sets, the type of its `let`, or the result of the function that returns it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expected {
    /// The stated type. A generic parameter that the call decides is `Unknown`.
    pub ty: Ty,
    /// The function returns the expression.
    pub returned: bool,
    /// The place takes its type by inference from the type around it, as the value of `Some(x)`. The pinned Clippy
    /// finds no stated type there.
    pub inferred: bool,
    /// The definition states a reference to a type that needs no inference.
    stable: bool,
}

impl Expected {
    /// Whether the pinned Clippy treats an automatic dereference to this type as stable.
    #[must_use]
    pub fn deref_stable(&self) -> bool {
        self.stable
    }
}

/// Whether a stated type is a reference to a type that needs no inference. `fixed` tells that nothing can replace the
/// generic parameters.
fn is_stable(terms: &Terms, stated: T, fixed: bool) -> bool {
    let mut t = stated;
    while terms.kind(t) == K::Ref {
        t = terms.arg(t, 0);
    }
    t != stated
        && !terms.has(t, VAR)
        && match terms.kind(t) {
            K::Param => fixed,
            K::Adt => !terms.has(t, if fixed { ERROR } else { ERROR | PARAM }),
            K::Alias | K::Dyn | K::Error => false,
            _ => true,
        }
}

impl Types<'_> {
    /// Whether the innermost body at this byte requires a constant expression. A closure or an async block starts a new body.
    /// An unknown attribute macro on the item or an enclosing item can change the answer.
    #[must_use]
    pub fn in_constant(&self, file: usize, offset: usize) -> Option<bool> {
        let step = |found, at: SyntaxNode<'_>, next: SyntaxNode<'_>| match at.kind() {
            N::Item if has(at, "fn") => next.kind() == N::Block && has(at, "const"),
            N::Item => has(at, "const") || has(at, "static"),
            N::Expression if closure(at) => false,
            N::Expression if has(at, "const") => true,
            N::Type | N::Aggregate if has(at, "[") && has(at, ";") => {
                found
                    || at
                        .child_nodes()
                        .nth(1)
                        .is_some_and(|length| length.range() == next.range())
            }
            _ => found,
        };
        let mut at = self.facts.files().nth(file)?.1.root();
        if !at.range().contains(&offset) || self.rewritten(file, offset) {
            return None;
        }
        let mut found = false;
        while let Some(next) = at.child_nodes().find(|c| c.range().contains(&offset)) {
            found = step(found, at, next);
            if next.kind() == N::Argument {
                // The rules of a macro can write the item around its argument.
                let around: Vec<_> = self.around(file, &next.range()).map(|(_, n)| n).collect();
                found = around
                    .windows(2)
                    .rev()
                    .fold(found, |found, pair| step(found, pair[1], pair[0]));
            }
            at = next;
        }
        Some(found)
    }
}

/// A closure or an async block has its own result.
fn closure(n: SyntaxNode<'_>) -> bool {
    n.kind() == N::Expression
        && matches!(
            n.tokens().next().and_then(|(_, r)| n.source().get(r)),
            Some(b"|" | b"move" | b"async")
        )
}

/// The answer for a value with these parts: `true` when one part says so.
fn any(mut parts: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let mut unknown = false;
    let found = parts.any(|part| {
        unknown |= part.is_none();
        part == Some(true)
    });
    (found || !unknown).then_some(found)
}

impl World<'_> {
    /// An ordinary impl cannot prove a const bound. A record omits the modifiers on bounds.
    fn ordinary_bounds(&self, d: D) -> bool {
        let Some(site) = self.site(d) else { return false };
        let ast = self.src.ast(site.file);
        let item = ast.item_of(site.id);
        let end = if item.body == NONE { u32::MAX } else { ast.lo(item.body) };
        let mut header = (item.first..site.id).map(|id| ast.get(id)).take_while(|n| n.lo < end);
        !header.any(|n| n.kind == A::Bound && self.src.text(site.file, (n.a, n.b)).contains("const"))
    }

    /// Whether a function with the arguments `args` also takes the type `ty` for the part `at` of its signature. The
    /// type of that part is a generic parameter with a bound, and no other part changes.
    fn takes(&mut self, d: D, args: T, at: usize, ty: T) -> bool {
        let cx = &mut self.cx;
        let (def, sig) = (*cx.s.def(d), cx.declared(d));
        if def.kind != Kind::Fn || sig == NO {
            return false;
        }
        let (sig, clauses) = (cx.s.t.args(sig).to_vec(), cx.scope(d));
        let Some(parameter) = sig.get(at).copied().filter(|t| cx.s.t.kind(*t) == K::Param) else {
            return false;
        };
        // Each type can have these bounds.
        let any = cx.s.path("std::any::Any", false);
        let free = [cx.k.sized, cx.k.meta_sized, cx.k.destruct, any];
        let is = |c: &&T| cx.s.t.kind(**c) == K::Is && cx.this_of(**c) == parameter;
        let traits = clauses.iter().filter(is).map(|c| cx.s.t.def(*c));
        let traits: Vec<D> = traits.filter(|of| !free.contains(of)).collect();
        // A method with `&mut self` would change a copy of the value.
        let exclusive = |t: T| cx.s.t.kind(t) == K::Ref && cx.s.t.def(t) == 1;
        let mut items = traits.iter().flat_map(|of| cx.s.items(*of)).map(|i| cx.s.def(*i));
        let changes = |i: &Def| i.flags & METHOD != 0 && i.ty != NO && exclusive(cx.s.t.arg(i.ty, 1));
        if traits.is_empty() || !exclusive(ty) && items.any(changes) {
            return false;
        }
        // The clauses `<A as Trait>::Type == B` with a parameter `B`: the clause, `A` and `B`.
        let gives = clauses
            .iter()
            .map(|c| (*c, cx.this_of(*c), cx.s.t.arg(*c, 0)))
            .filter(|(c, _, b)| cx.s.t.kind(*c) == K::Gives && cx.s.t.kind(*b) == K::Param);
        let gives: Vec<(T, T, T)> = gives.collect();
        let mixed = gives.iter().any(|(_, a, b)| {
            let mut a = *a;
            while cx.s.t.kind(a) == K::Alias {
                a = cx.s.t.arg(a, 0);
            }
            cx.s.t.kind(a) == K::Param && cx.s.t.def(a) >= def.before && cx.s.t.def(*b) < def.before
        });
        let old = cx.s.t.args(args).to_vec();
        if mixed || old.len() != cx.s.arity(d) {
            return false;
        }
        let place = |cx: &Cx, t: T| cx.s.t.def(t) as usize;
        let mut types = old.clone();
        types[place(cx, parameter)] = ty;
        // Each pass can change one more parameter.
        for _ in &gives {
            for (clause, a, b) in &gives {
                if cx.s.t.kind(*a) == K::Param && types[place(cx, *a)] != old[place(cx, *a)] {
                    let all = cx.s.t.make(K::Tuple, &[], &types);
                    let now = cx.s.t.subst(*clause, all);
                    let parts = cx.s.t.args(now)[1..].to_vec();
                    let given = cx.assoc(cx.s.t.def(*clause), &parts);
                    types[place(cx, *b)] = cx.normal(given);
                }
            }
        }
        let types = cx.s.t.make(K::Tuple, &[], &types);
        let same = |cx: &mut Cx, t: T| cx.s.t.subst(t, types) == cx.s.t.subst(t, args);
        let kept = sig.iter().enumerate().all(|(i, t)| i == at || same(cx, *t));
        kept && clauses.iter().all(|c| {
            same(cx, *c) || {
                let goal = cx.s.t.subst(*c, types);
                let goal = cx.normal(goal);
                !cx.s.t.has(goal, ERROR | VAR | CLOSURE) && cx.can(goal) == Ans::Yes
            }
        })
    }
}

impl<'a> Typed<'a> {
    /// The nodes from the function down to the parent of `expr`.
    fn above(&self, expr: SyntaxNode<'a>) -> Vec<SyntaxNode<'a>> {
        let (mut chain, mut at) = (Vec::new(), self.function);
        while (at.kind(), at.range()) != (expr.kind(), expr.range()) {
            chain.push(at);
            let holds = |c: &SyntaxNode<'_>| c.range().start <= expr.range().start && expr.range().end <= c.range().end;
            let Some(next) = at.child_nodes().find(holds) else {
                return Vec::new();
            };
            at = next;
        }
        chain
    }

    /// The outermost expression that gives the value of `expr` as its own, after the nodes from the function down to
    /// its parent.
    #[must_use]
    pub fn outlet(&self, expr: SyntaxNode<'a>) -> Option<(Vec<SyntaxNode<'a>>, SyntaxNode<'a>)> {
        let mut chain = self.above(expr);
        let removed = |s: &SyntaxNode<'_>| self.types.facts.active(self.file, &s.range()) == Some(false);
        // The value of the last expression of a block, of a branch of `if` and of an arm of `match` goes where the
        // value of that block, `if` or `match` goes.
        let (mut at, mut depth) = (expr, chain.len());
        while let Some(parent) = depth.checked_sub(1).and_then(|i| chain.get(i)).copied() {
            let around = depth.checked_sub(2).and_then(|i| chain.get(i)).copied();
            let through = match parent.kind() {
                N::Statement => {
                    !text(parent).ends_with(';')
                        && !has(parent, "let")
                        && around.filter(|b| b.kind() == N::Block).is_some_and(|b| {
                            let last = b.child_nodes().filter(|s| !removed(s)).last();
                            last.is_some_and(|l| l.range() == parent.range())
                        })
                }
                N::Block => at.kind() == N::Statement && around.is_some_and(|a| a.range() != self.function.range()),
                N::Expression if has(parent, "match") => {
                    !matches!(at.kind(), N::Pattern | N::Condition)
                        && parent.child_nodes().next().is_some_and(|s| s.range() != at.range())
                }
                N::Expression if has(parent, "if") => at.kind() != N::Condition,
                // An `unsafe` or `const` block and a bare block give the value of their last expression.
                N::Expression => {
                    at.kind() == N::Block && ["unsafe", "const", "{"].iter().any(|w| text(parent).starts_with(w))
                }
                _ => false,
            };
            if !through {
                break;
            }
            (at, depth) = (parent, depth - 1);
        }
        chain.truncate(depth);
        Some((chain, at))
    }

    /// The type that a definition states for an expression of the function: the parameter of the function that takes
    /// it, the field that a struct expression sets, the type of its `let`, or the result of the function for a `return`
    /// and for the last expression of the body.
    #[must_use]
    pub fn expected(&self, expr: SyntaxNode<'_>) -> Option<Expected> {
        let (chain, at) = self.outlet(self.own(expr)?)?;
        let parent = *chain.last()?;
        let same = |n: SyntaxNode<'a>| n.range() == at.range();
        let stated = |w: &mut World<'a>, declared: T, ty: T, returned| {
            let stable = is_stable(&w.cx.s.t, declared, returned);
            Some(Expected {
                ty: self.types.show(w, ty),
                returned,
                inferred: false,
                stable,
            })
        };
        // Without the arguments that the call decides, a parameter of the definition is unknown.
        let given = |w: &mut World<'a>, declared: T, args: T, known: usize| {
            let args = w.cx.s.t.args(args).to_vec();
            let args: Vec<T> = args
                .into_iter()
                .enumerate()
                .map(|(i, t)| if i < known { t } else { Terms::ERROR })
                .collect();
            let args = w.tuple(&args);
            let ty = w.cx.s.t.subst(declared, args);
            stated(w, declared, ty, false)
        };
        let result = |returned| {
            if self.function.kind() == N::Argument {
                return None;
            }
            let ty = match child(self.function, N::Type) {
                Some(ty) => self.term(ty).filter(|_| !has(self.function, "async")),
                None => Some(Terms::UNIT),
            };
            let mut w = self.world();
            let ty = ty.unwrap_or(Terms::ERROR);
            stated(&mut w, ty, ty, returned)
        };
        let closed = chain.iter().copied().any(closure);
        match parent.kind() {
            N::Postfix if text(parent).ends_with(')') => {
                let index = parent.child_nodes().position(same)?.checked_sub(1)?;
                let function = parent.child_nodes().next()?;
                let method = crate::method_name(parent).is_some();
                if !method && self.variant(function) == Some("Some") {
                    // `Some(x)` takes the type that the place of `Some(x)` states for its value.
                    let Ty::Std("Option", args) = self.expected(parent)?.ty else {
                        return None;
                    };
                    let ty = args.into_iter().next()?;
                    return Some(Expected {
                        ty,
                        returned: false,
                        inferred: true,
                        stable: false,
                    });
                }
                let (callee, of) = (self.callee(if method { parent } else { function }), self.term(function));
                let mut w = self.world();
                let input = 1 + usize::from(method) + index;
                match callee {
                    Some((d, args)) => {
                        let declared = w.cx.declared(d);
                        let declared = *w.cx.s.t.args(Some(declared).filter(|t| *t != NO)?).get(input)?;
                        // The receiver decides the parameters of the impl.
                        let known = if method { w.cx.s.def(d).before as usize } else { 0 };
                        given(&mut w, declared, args, known)
                    }
                    None => {
                        let of = w.cx.at(of?);
                        let sig = w.cx.signature(of)?;
                        let declared = w.cx.closure(of).map_or(sig, |c| c.declared);
                        let part = |s| w.cx.s.t.args(s).get(input).copied();
                        let (declared, ty) = (part(declared)?, part(sig)?);
                        stated(&mut w, declared, ty, false)
                    }
                }
            }
            N::Aggregate if has(parent, "{") => {
                // The name and the `:` before the value.
                let before = parent.children().filter_map(|c| match c {
                    Element::Token(Token::Whitespace | Token::LineComment(_) | Token::BlockComment(_), _) => None,
                    Element::Token(kind, r) if r.end <= at.range().start => Some((kind, r)),
                    _ => None,
                });
                let before: Vec<_> = before.collect();
                let [.., (Token::Ident | Token::RawIdent, name), (Token::Punct(b':'), _)] = before.as_slice() else {
                    return None;
                };
                let name = parent.slice(name.clone())?;
                let path = parent.child_nodes().next().filter(|p| p.kind() == N::Path)?;
                let (d, args) = self.callee(path)?;
                let mut w = self.world();
                let field = w.field_of(d, name.strip_prefix("r#").unwrap_or(name))?;
                let declared = Some(w.cx.s.def(field).ty).filter(|t| *t != NO)?;
                given(
                    &mut w,
                    declared,
                    args,
                    if text(path) == "Self" { usize::MAX } else { 0 },
                )
            }
            N::Statement if has(parent, "let") && parent.child_nodes().last().is_some_and(same) => {
                let ty = child(parent, N::Type)?;
                let t = self.term(ty);
                let open = ty.tokens().any(|(_, r)| ty.source().get(r) == Some(b"_"));
                let mut w = self.world();
                let t = t.unwrap_or(Terms::ERROR);
                let stable = !open && is_stable(&w.cx.s.t, t, true);
                Some(Expected {
                    ty: self.types.show(&mut w, t),
                    returned: false,
                    inferred: false,
                    stable,
                })
            }
            // The value of a constant or a static.
            N::Item => result(false),
            N::Expression if has(parent, "return") && !closed => result(true),
            // The last statement of the body of the function.
            N::Block if at.kind() == N::Statement && chain.len() == 2 => result(true),
            _ => None,
        }
    }

    /// Whether the callee also takes an argument of the type `ty` instead of this one, as the pinned
    /// `needless_borrows_for_generic_args` reads it: a generic parameter with a bound is the type of the parameter, `ty`
    /// meets each bound, and no other part of the signature changes. A const call needs a visible declaration
    /// without a const bound.
    #[must_use]
    pub fn takes(&self, argument: SyntaxNode<'_>, ty: &Ty) -> bool {
        let found = self.own(argument).and_then(|argument| {
            let mut chain = self.above(argument);
            let call = chain.pop()?;
            let index = call.child_nodes().position(|n| n.range() == argument.range())?;
            let method = crate::method_name(call).is_some();
            let (d, args) = self.callee(if method { call } else { call.child_nodes().next()? })?;
            // A closure has its own context. Only the count in `[value; count]` must be constant.
            let mut context = chain.iter().rev().copied().take_while(|n| !closure(*n));
            let constant = context.any(|n| match n.kind() {
                N::Item => words(n).any(|(_, word)| matches!(word, "const" | "static")),
                N::Expression => has(n, "const"),
                N::Aggregate if has(n, ";") => n
                    .child_nodes()
                    .last()
                    .is_some_and(|len| len.range().contains(&call.range().start)),
                N::Argument | N::Generics | N::Type => true,
                _ => false,
            });
            let mut w = self.world();
            if constant && !w.ordinary_bounds(d) {
                return None;
            }
            let ty = self.types.term(&mut w, ty, self.at.d);
            Some(index > 0 && w.takes(d, args, index + usize::from(method), ty))
        });
        found == Some(true)
    }

    /// The expression that gives an expression its value: itself, or the value of the local without a stated type that
    /// it names.
    #[must_use]
    pub fn origin(&self, expr: SyntaxNode<'_>) -> Option<SyntaxNode<'a>> {
        let mut at = self.own(expr)?;
        for _ in 0..DEPTH {
            at = match at.kind() {
                N::Aggregate if text(at).starts_with('(') && !has(at, ",") => at.child_nodes().next()?,
                N::Path if let Some(local) = self.locals.at(at.range().start).and_then(|i| self.locals.get(i)) => {
                    let Some(value) = local.value.as_ref().filter(|_| local.ty.is_none()) else {
                        break;
                    };
                    self.node(value, None)?
                }
                _ => break,
            };
        }
        Some(at)
    }

    /// Whether the function of a call can stand for the closure `|x| f(x)` that calls it with one argument: the
    /// compiler adjusts no argument, and the function is not `unsafe`. `None` when a fact that decides is unknown.
    #[must_use]
    pub fn reducible(&self, call: SyntaxNode<'_>) -> Option<bool> {
        let (file, id) = self.read(&call.range())?;
        let [function, argument] = *self.types.source.ast(file).kids(id) else {
            return None;
        };
        let types = &self.types.answers.ty[file as usize];
        let mut w = self.world();
        let mut of = types[function as usize];
        while w.cx.s.t.kind(Some(of).filter(|t| *t != NO)?) == K::Ref {
            of = w.cx.s.t.arg(of, 0);
        }
        let sig = w.cx.signature(of)?;
        let adjusted = self.adjusted(&w, file, argument)?;
        Some(!adjusted && w.cx.s.t.def(sig) == 0)
    }

    /// Whether the compiler adjusts a value. The adjustment of `!` does not count.
    fn adjusted(&self, w: &World<'a>, file: u32, id: Id) -> Option<bool> {
        let (own, known) = (self.types.answers.ty[file as usize][id as usize], |t| {
            t != NO && !w.cx.s.t.has(t, ERROR)
        });
        match self.types.answers.adjusted.get(&pair(file, id)) {
            _ if own == Terms::prim(NEVER) => Some(false),
            Some(to) => (known(own) && known(*to)).then_some(true),
            None => known(own).then_some(false),
        }
    }

    /// The type of a value at its place, after the adjustments of the compiler.
    #[must_use]
    pub fn placed(&self, expr: SyntaxNode<'_>) -> Option<Ty> {
        let (file, id) = self.read(&expr.range())?;
        let answers = &self.types.answers;
        let own = answers.ty[file as usize][id as usize];
        let to = answers.adjusted.get(&pair(file, id)).copied().unwrap_or(own);
        Some(self.show(to)).filter(|t| *t != Ty::Unknown)
    }

    /// The number of references that the compiler removes from a value at its place, and whether it borrows the rest as
    /// `&mut` again. `None` for a value that it does not adjust, and when an unknown type can decide the number.
    #[must_use]
    pub fn dereferences(&self, expr: SyntaxNode<'_>) -> Option<(usize, bool)> {
        let (file, id) = self.read(&expr.range())?;
        let (w, answers) = (self.world(), &self.types.answers);
        let own = answers.ty[file as usize][id as usize];
        let to = *answers.adjusted.get(&pair(file, id))?;
        if [NO, Terms::prim(NEVER)].contains(&own) {
            return None;
        }
        let t = &w.cx.s.t;
        let below = |of: T| (t.kind(of) == K::Ref).then(|| t.arg(of, 0));
        let layers = |of: T| std::iter::successors(Some(of), |of| below(*of)).collect::<Vec<T>>();
        let place = if t.kind(to) == K::Ptr {
            Some(t.arg(to, 0))
        } else {
            below(to)
        }
        .unwrap_or(to);
        let mutable = t.kind(to) == K::Ref && t.def(to) == 1;
        let (layers, rest) = (layers(own), layers(place));
        let last = layers.len() - 1;
        let unknown = |of: T| t.kind(of) == K::Error;
        if unknown(rest[rest.len() - 1]) || unknown(layers[last]) && (mutable || rest.len() > 1) {
            return None;
        }
        Some(match layers.iter().position(|of| *of == place) {
            Some(count) => (count, mutable),
            // A value that loses its size keeps its borrow. Another place is behind a `Deref`.
            None if t.kind(place) == K::Dyn => (last.min(1), mutable),
            None => (
                last,
                mutable && (t.kind(layers[last]), t.kind(place)) == (K::Array, K::Slice),
            ),
        })
    }

    /// Whether the compiler adjusts an expression at its place, or a value in the expression that a generic parameter
    /// takes, as the pinned `expr_requires_coercion`. Code that moves the expression into a closure loses such an
    /// adjustment. `None` when a type that decides is unknown.
    #[must_use]
    pub fn coerces(&self, expr: SyntaxNode<'_>) -> Option<bool> {
        let (file, id) = self.read(&expr.range())?;
        self.coerced(&mut self.world(), file, id)
    }

    /// The depth of the tree bounds the recursion.
    fn coerced(&self, w: &mut World<'a>, file: u32, id: Id) -> Option<bool> {
        let adjusted = self.adjusted(w, file, id);
        if adjusted != Some(false) {
            return adjusted;
        }
        let ast = w.src.ast(file);
        let (n, kids, types) = (ast.get(id), ast.kids(id), &self.types.answers.ty[file as usize]);
        let own = types[id as usize];
        let all = |w: &mut World<'a>, list: &[Id]| any(list.iter().map(|id| self.coerced(w, file, *id)));
        // Values that share one type take the type that all of them can have.
        let joined = |w: &mut World<'a>, list: &[Id], to: T| {
            any(list.iter().map(|id| match types[*id as usize] {
                t if t == to || t == Terms::prim(NEVER) => self.coerced(w, file, *id),
                t => (t != NO && !w.cx.s.t.has(t, ERROR)).then_some(true),
            }))
        };
        // The arguments that a generic parameter takes, in a call whose result has a generic parameter.
        let taken = |w: &mut World<'a>, call: Id, args: &[Id]| {
            let Some(&(d, _)) = self.types.answers.callee.get(&pair(file, call)) else {
                return Some(false);
            };
            let sig = w.cx.declared(d);
            let parts = w.cx.s.t.args(Some(sig).filter(|t| *t != NO)?).to_vec();
            let generic = |t: &T| w.cx.s.t.has(*t, PARAM);
            let inputs = parts[1..].iter().skip(usize::from(call == id)).zip(args);
            let open: Vec<Id> = inputs
                .filter(|(t, _)| generic(&parts[0]) && generic(t))
                .map(|(_, x)| *x)
                .collect();
            all(w, &open)
        };
        match (n.kind, kids) {
            (A::Paren | A::Tup, _) => all(w, kids),
            (A::Ret, [value]) if *value != NONE => all(w, kids),
            (A::Block, [.., last]) if n.flags & ASYNC == 0 => match (ast.get(*last), ast.kids(*last)) {
                (s, [value]) if matches!(s.kind, A::StExpr | A::StMac) && !w.src.ended(file, s.hi) => all(w, &[*value]),
                _ => Some(false),
            },
            (A::Array, _) => joined(w, kids, w.cx.s.t.arg(own, 0)),
            (A::Repeat, [element, _]) => joined(w, &[*element], w.cx.s.t.arg(own, 0)),
            (A::If, [_, branches @ ..]) => {
                let branches: Vec<Id> = branches.iter().copied().filter(|b| *b != NONE).collect();
                joined(w, &branches, own)
            }
            (A::Match, [_, arms @ ..]) => {
                let bodies: Vec<Id> = arms.iter().map(|arm| ast.kid(*arm, 2)).collect();
                joined(w, &bodies, own)
            }
            (A::Call, [function, args @ ..]) => taken(w, *function, args),
            (A::MethodCall, [_, _, args @ ..]) => taken(w, id, args),
            // `a..=b` is a call, and each other range is a struct expression.
            (A::Range, [a, b]) if ast.text(n.a, n.b) == b"..=" && *a != NONE => {
                if w.cx.s.t.has(own, PARAM) {
                    all(w, &[*a, *b])
                } else {
                    Some(false)
                }
            }
            (A::Range, _) => Some(w.cx.s.t.has(own, PARAM)),
            (A::Struct, [path, ..]) => {
                let (d, _) = *self.types.answers.callee.get(&pair(file, *path))?;
                let fields = w.cx.s.items(d).to_vec();
                any(fields.into_iter().map(|f| {
                    let t = w.field_ty(own, f);
                    if w.cx.s.t.has(t, ERROR) {
                        None
                    } else {
                        Some(w.cx.s.t.has(t, PARAM))
                    }
                }))
            }
            // Each other standard macro gives a value without a generic parameter.
            (A::Mac, _) => match w
                .src
                .text(file, (n.lo, n.b))
                .rsplit("::")
                .next()
                .unwrap_or("")
                .trim_end_matches('!')
            {
                "vec" if n.flags & PARSED != 0 => {
                    let elements = if n.flags & REST == 0 { kids } else { &kids[..1] };
                    joined(w, elements, w.cx.s.t.arg(own, 0))
                }
                "dbg" | "try" => None,
                _ => Some(false),
            },
            _ => Some(false),
        }
    }
}
