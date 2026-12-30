//! The types of a body, in the order of the pinned compiler (`rustc_hir_typeck`): an expectation goes down, a type comes
//! up, and a coercion joins the two. An answer that needs an unknown part stays unknown.

use std::{borrow::Cow, mem, rc::Rc};

use rsc_resolve::Named;
use rsc_syntax::{
    Literal,
    ast::{self as a, Ast, Form, Id, K as N, NONE, Node, pos, word},
    format::Position,
};

use crate::{lower::*, solve::*, store::*};

/// What the context knows about the type of an expression.
#[derive(Clone, Copy, Debug)]
enum Want {
    Any,
    /// The type, after a coercion.
    Is(T),
    /// The target of a cast.
    Cast(T),
    /// A type without a size that a coercion can give.
    Near(T),
    /// The argument of an unknown function, so a coercion can decide the type.
    Lost,
}

impl Want {
    fn only(self) -> Option<T> {
        if let Self::Is(t) = self { Some(t) } else { None }
    }

    fn any(self) -> Option<T> {
        if let Self::Is(t) | Self::Cast(t) | Self::Near(t) = self {
            Some(t)
        } else {
            None
        }
    }

    /// What the context knows about a part of the type.
    fn part(self) -> Self {
        if let Self::Lost = self { self } else { Self::Any }
    }
}

/// The common type of some expressions.
#[derive(Clone, Copy, Debug)]
struct Merge {
    want: T,
    /// The type so far, or `NO` without an expression.
    got: T,
    /// The last expression in `Body::merged`, or `NO`.
    last: u32,
}

impl Merge {
    fn new(want: T) -> Self {
        Self {
            want,
            got: NO,
            last: NO,
        }
    }

    fn done(self) -> T {
        if self.got == NO { Terms::prim(NEVER) } else { self.got }
    }
}

/// A loop or a block with a label.
#[derive(Clone, Copy, Debug)]
struct Frame<'a> {
    /// The label with its quote. A block that `?` leaves has `try`, or `bikeshed` with a stated type.
    label: &'a str,
    /// The type of the values of `break`. A `while` or `for` loop has none.
    merge: Option<Merge>,
    breaks: bool,
    is_loop: bool,
}

/// How a pattern binds after the references that it looks through.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum By {
    Move,
    Ref,
    Mut,
    /// The type of the value is unknown, so a reference can be there.
    Lost,
}

/// The answers for the crate. Each key is a file and a node.
#[derive(Debug, Default)]
pub(crate) struct Answers {
    /// The type of each expression, by file, then by node. [`NO`] has no answer.
    pub(crate) ty: Vec<Vec<T>>,
    /// The type of each name in a pattern or a format string, by file and first byte.
    pub(crate) names: Map<(u32, u32), T>,
    /// The type of each value that the compiler adjusts, after that. A reference that it borrows again keeps its type.
    pub(crate) adjusted: Map<u64, T>,
    /// The definition that a path or a method call selects, with its arguments as a tuple. A constructor has those of
    /// its type.
    pub(crate) callee: Map<u64, (D, T)>,
}

struct Body<'w, 'a> {
    w: &'w mut World<'a>,
    out: &'w mut Answers,
    at: At,
    traits: Rc<[D]>,
    /// Each local in scope with the place of its name. `self` has no place, and an item of a block no type.
    locals: Vec<(&'a str, u32, T)>,
    /// The names of the current pattern.
    bound: Vec<(&'a str, u32, T)>,
    frames: Vec<Frame<'a>>,
    returns: Vec<Merge>,
    diverges: bool,
    /// A statement has no known type, so the end of the block can be unreachable.
    doubt: bool,
    /// The last macro call that nobody can expand.
    opaque: Id,
    /// The type of the current expression is `()` or `!`.
    hide: bool,
    casts: Vec<(Id, T, T)>,
    tys: Vec<(Id, T)>,
    names: Vec<(u32, T)>,
    callee: Vec<(Id, D, T)>,
    /// True for a reference that the compiler borrows again.
    adjusted: Vec<(Id, T, bool)>,
    /// The place in `adjusted` of each array or slice whose index had no known type, with the type of both.
    indexed: Vec<(usize, T, T)>,
    /// Each expression that shares its type with others, and the place of the one before it here, or `NO`.
    merged: Vec<(Id, u32)>,
    /// The number of the first closure of the body.
    closures: usize,
    /// The operators that can borrow: both sides with their types, and whether the operator assigns.
    borrows: Vec<([(Id, T); 2], bool)>,
}

/// Infer each body of the crate.
pub(crate) fn infer(w: &mut World<'_>) -> Answers {
    let src = w.src;
    let mut out = Answers {
        ty: src.files.iter().map(|ast| vec![NO; ast.nodes.len()]).collect(),
        ..Answers::default()
    };
    for (file, id, t) in mem::take(&mut w.types) {
        out.ty[file as usize][id as usize] = t;
    }
    for i in 0..w.sites.len() {
        if w.sites[i].id != NONE {
            infer_one(w, w.sites[i], &mut out);
        }
    }
    out
}

/// Infer the body of a definition, then each constant argument that the code names.
pub(crate) fn infer_one(w: &mut World<'_>, site: Site, out: &mut Answers) {
    let kind = w.cx.s.kind(site.d);
    if !matches!(kind, Kind::Struct | Kind::Union | Kind::Enum | Kind::Trait) {
        let Site { d, file, start, .. } = site;
        infer_body(w, At { file, start, d }, out, |body| body.read(site, kind));
    }
    while let Some((at, id, ty)) = w.consts.pop() {
        // The head of a changed item is in the file before the change, which has no answers.
        let answers = out.ty.get(at.file as usize);
        if answers.and_then(|answers| answers.get(id as usize)) == Some(&NO) {
            infer_body(w, at, out, |body| {
                body.expect(id, ty);
            });
        }
    }
}

fn infer_body<'a>(w: &mut World<'a>, at: At, out: &mut Answers, read: impl FnOnce(&mut Body<'_, 'a>)) {
    w.infer = true;
    w.cx.clear();
    w.enter(at.d);
    let mut body = Body {
        closures: w.cx.closures.len(),
        traits: w.in_scope(at).0,
        w,
        out,
        at,
        locals: Vec::new(),
        bound: Vec::new(),
        frames: Vec::new(),
        returns: Vec::new(),
        diverges: false,
        doubt: false,
        opaque: NONE,
        hide: false,
        casts: Vec::new(),
        tys: Vec::new(),
        names: Vec::new(),
        callee: Vec::new(),
        adjusted: Vec::new(),
        indexed: Vec::new(),
        merged: Vec::new(),
        borrows: Vec::new(),
    };
    read(&mut body);
    body.finish();
    w.infer = false;
}

impl<'a> Body<'_, 'a> {
    fn ast(&self) -> &'a Ast<'a> {
        self.w.src.ast(self.at.file)
    }

    fn name(&self, id: Id) -> &'a str {
        self.w.src.name(self.at.file, id)
    }

    /// The source of a node.
    fn source(&self, n: Node) -> &'a str {
        self.w.src.text(self.at.file, (n.lo, n.hi))
    }

    /// Whether the attributes of a node keep it.
    fn on(&self, id: Id) -> bool {
        !self.ast().has_outer_attr(id) || self.w.src.on(self.at.file, id)
    }

    /// The nodes that their attributes keep.
    fn live<'b>(&self, list: &'b [Id]) -> Cow<'b, [Id]> {
        if list.iter().all(|id| self.on(*id)) {
            return Cow::Borrowed(list);
        }
        Cow::Owned(list.iter().copied().filter(|id| self.on(*id)).collect())
    }

    fn var(&mut self) -> T {
        self.w.cx.var()
    }

    fn make(&mut self, kind: K, raw: &[u32], args: &[T]) -> T {
        self.w.cx.s.t.make(kind, raw, args)
    }

    fn reference(&mut self, mutable: bool, t: T) -> T {
        self.w.cx.s.t.reference(mutable, t)
    }

    /// The definition of a term, or its first number.
    fn def(&self, t: T) -> u32 {
        self.w.cx.s.t.def(t)
    }

    /// The term `i` of a term, behind its variable.
    fn arg(&self, t: T, i: usize) -> T {
        self.now(self.w.cx.s.t.arg(t, i))
    }

    fn args(&self, t: T) -> Vec<T> {
        self.w.cx.s.t.args(t).to_vec()
    }

    /// The type of an item with these arguments.
    fn with(&mut self, ty: T, args: T) -> T {
        let ty = self.w.cx.s.t.subst(ty, args);
        self.w.cx.normal(ty)
    }

    /// The term behind a variable.
    fn now(&self, t: T) -> T {
        self.w.cx.at(t)
    }

    fn kind(&self, t: T) -> K {
        self.w.cx.kind(t)
    }

    /// The number of a primitive type.
    fn number(&self, t: T) -> Option<u32> {
        self.w.cx.s.t.number(self.now(t))
    }

    /// The term behind a variable, after the goals that can decide it.
    fn resolved(&mut self, t: T) -> T {
        self.w.cx.resolved(t)
    }

    fn read(&mut self, site: Site, kind: Kind) {
        let ast = self.ast();
        // A field has no item.
        let it = (ast.get(site.id).kind != N::FieldDef).then(|| ast.item_of(site.id));
        let (body, value) = it.map_or((NONE, NONE), |it| (it.body, it.value));
        let ty = self.w.cx.s.def(site.d).ty;
        match kind {
            Kind::Fn if body != NONE && ty != NO => {
                self.function(site, body, ty, it.is_some_and(|it| it.has(word::ASYNC)));
            }
            Kind::Const | Kind::Static if ty != NO && value != NONE => {
                let ty = self.w.cx.normal(ty);
                self.expect(value, ty);
            }
            Kind::Variant if value != NONE => {
                let up = self.w.site(self.w.cx.s.def(site.d).parent);
                let repr = up.and_then(|up| self.w.src.repr(up.file, up.id));
                self.expect(value, repr.unwrap_or(Terms::prim(ISIZE)));
            }
            _ => {}
        }
    }

    fn function(&mut self, site: Site, body: Id, sig: T, is_async: bool) {
        let (ast, sig) = (self.ast(), self.w.cx.normal(sig));
        let is_param =
            |p: &&Id| matches!(ast.get(**p).kind, N::SelfParam | N::FnParam) && self.w.src.on(site.file, **p);
        let params: Vec<Id> = ast.kids(site.id).iter().filter(is_param).copied().collect();
        // The parameter of `...` has no type in the signature.
        let types = self.args(sig).into_iter().skip(1).chain([Terms::ERROR]);
        for (p, t) in params.into_iter().zip(types) {
            let n = ast.get(p);
            if n.kind == N::SelfParam {
                let at = ast.text(n.lo, n.hi).windows(4).position(|w| w == b"self").unwrap_or(0);
                self.names.push((n.lo + pos(at), t));
                self.locals.push(("self", NO, t));
            } else {
                self.top_pattern(ast.kid(p, 0), t);
            }
        }
        let given = self.w.cx.s.t.arg(sig, 0);
        let out = if is_async {
            self.w.cx.assoc(self.w.cx.k.future_output, &[given])
        } else {
            given
        };
        let out = self.w.cx.reveal(out, site.d);
        self.returns.push(Merge::new(out));
        self.expect(body, out);
        if is_async && self.kind(given) == K::Alias {
            // The block that the compiler puts around the body changes the type. `async_trait` writes a `let` with it.
            self.adjusted.retain(|(id, ..)| *id != body);
        }
    }

    /// Decide what is still open and write the answers.
    fn finish(&mut self) {
        self.w.cx.run(0);
        for (id, from, to) in mem::take(&mut self.casts) {
            let t = self.w.cx.deep(to);
            if self.w.cx.s.t.has(t, VAR) {
                self.coerce(id, from, to);
            } else if matches!(self.kind(from), K::Ref | K::Ptr | K::FnDef | K::Closure | K::Adt)
                && self.w.cx.attempt(|cx| cx.fits(from, to))
            {
                // An unknown part decides whether this is a coercion.
                let from = self.w.cx.deep(from);
                let by = if self.w.cx.s.t.has(from, ERROR) {
                    Terms::ERROR
                } else {
                    to
                };
                self.adjusted.push((id, by, false));
            } else {
                let from = self.resolved(from);
                let by = match (self.kind(from), self.kind(t)) {
                    // A function item becomes a function pointer before the cast.
                    (K::FnDef, K::Ptr | K::Prim) => self.w.cx.signature(from).unwrap_or(Terms::ERROR),
                    // `&[T; N]` becomes a pointer to the array, and the cast makes it a `*const T`.
                    (K::Ref, K::Ptr) => self.make(K::Ptr, &[self.def(from)], &[self.arg(from, 0)]),
                    _ => continue,
                };
                self.adjusted.push((id, by, false));
            }
        }
        // A goal that waits for an unknown type can still decide a number, so a fallback would guess.
        let goals: Vec<T> = self.w.cx.goals.iter().map(|g| g.clause).collect();
        let goals: Vec<T> = goals.into_iter().map(|c| self.w.cx.deep(c)).collect();
        let gives = |c: &&T| self.w.cx.s.t.kind(**c) == K::Gives;
        let outputs: Vec<T> = goals.iter().filter(gives).map(|c| self.w.cx.s.t.arg(*c, 0)).collect();
        for c in goals {
            let this = self.w.cx.this_of(c);
            let waits = self.w.cx.is_free(this) == Some(Free::Any) && !outputs.contains(&this);
            if waits || self.w.cx.s.t.has(c, ERROR) || self.w.cx.unsure(c) {
                self.w.cx.spoil(c);
            }
        }
        self.w.cx.fallback();
        self.w.cx.run(0);
        let file = self.at.file;
        // The head of a changed item is in the file before the change.
        let types = mem::take(&mut self.w.types).into_iter().filter(|(of, ..)| *of == file);
        for (id, t) in types.map(|(_, id, t)| (id, t)).chain(mem::take(&mut self.tys)) {
            self.out.ty[file as usize][id as usize] = self.w.cx.settle(t);
        }
        for i in self.closures..self.w.cx.closures.len() {
            self.w.cx.closures[i].sig = self.w.cx.settle(self.w.cx.closures[i].sig);
        }
        for (id, d, args) in mem::take(&mut self.callee) {
            let args = self.w.cx.settle(args);
            self.out.callee.insert(pair(file, id), (d, args));
        }
        for (at, t) in mem::take(&mut self.names) {
            let t = self.w.cx.settle(t);
            self.out.names.insert((file, at), t);
        }
        // A comparison borrows both sides. An assignment borrows the left one. Numbers need no borrow, unless a side
        // becomes a number only at its place.
        for (sides, assign) in mem::take(&mut self.borrows) {
            let own = sides.iter().map(|(id, _)| self.out.ty[file as usize][*id as usize]);
            let kinds: Vec<K> = own.filter(|t| !self.scalar(*t)).map(|t| self.kind(t)).collect();
            for &(id, t) in &sides[..if assign { 1 } else { 2 }] {
                if kinds.iter().any(|k| *k != K::Error) {
                    let by = self.reference(assign, t);
                    self.adjusted.push((id, by, false));
                } else if !kinds.is_empty() {
                    self.adjusted.push((id, Terms::ERROR, false));
                }
            }
        }
        // An index that becomes a `usize` later uses no trait.
        for (at, t, i) in mem::take(&mut self.indexed) {
            let by = match self.kind(i) {
                K::Prim => t,
                K::Error | K::Var => Terms::ERROR,
                _ => continue,
            };
            self.adjusted[at] = (self.adjusted[at].0, by, false);
        }
        // The end of a block without a value has no node.
        for (mut id, t, again) in mem::take(&mut self.adjusted) {
            let t = self.w.cx.settle(t);
            while id != NONE {
                if again || self.out.ty[file as usize][id as usize] != t {
                    self.out.adjusted.insert(pair(file, id), t);
                }
                // The compiler does not see the parentheses. The expansion of a macro can add them.
                let inner = self.ast().get(id).kind == N::Paren;
                id = if inner { self.ast().kid(id, 0) } else { NONE };
            }
        }
    }

    fn scalar(&self, t: T) -> bool {
        self.number(t).is_some_and(|n| n <= F128)
            || matches!(self.w.cx.is_free(t), Some(Free::Int | Free::Float))
            || matches!(self.kind(t), K::Ptr | K::FnPtr | K::FnDef)
    }

    /// The place is written or borrowed as mutable, so each overloaded `Deref` and `Index` in it is too. An unknown
    /// method can borrow it both ways, so it is not `sure`.
    fn mutable(&mut self, mut id: Id, sure: bool) {
        let ast = self.ast();
        // The part of a tuple that an assignment takes apart has no expression.
        while id != NONE {
            let n = ast.get(id);
            let kid = ast.kids(id).first().copied().unwrap_or(NONE);
            let overloads = n.kind == N::Index || n.kind == N::Unary && ast.text(n.a, n.b) == b"*";
            if kid == NONE || !(overloads || matches!(n.kind, N::Field | N::TupleField | N::Paren)) {
                return;
            }
            if overloads && let Some(i) = self.adjusted.iter().rposition(|x| x.0 == kid) {
                let t = self.adjusted[i].1;
                if self.w.cx.s.t.kind(t) == K::Ref {
                    let by = sure.then(|| self.reference(true, self.w.cx.s.t.arg(t, 0)));
                    self.adjusted[i].1 = by.unwrap_or(Terms::ERROR);
                }
            }
            id = kid;
        }
    }

    // Coercions.

    /// `from` can stand where `to` is necessary. When it cannot, a type was wrong, so both are unknown.
    fn coerce(&mut self, id: Id, from: T, to: T) {
        let [x, y] = [from, to].map(|t| self.now(t));
        let same = x == y;
        // rustc borrows a reference again, and it makes a new `dyn` value of a smart pointer to one.
        let again = match (self.kind(x), self.kind(y)) {
            (K::Ref, K::Ref) => true,
            (K::Adt | K::Ptr, _) => same && self.w.cx.attempt(|cx| cx.unsize(x, y)),
            _ => false,
        };
        if same || self.w.cx.attempt(|cx| cx.fits(from, to)) {
            if again || !same {
                self.adjusted.push((id, to, again));
            }
            // A mutable borrow makes each overloaded `Deref` of the place mutable.
            if self.kind(x) == K::Ref && matches!(self.kind(y), K::Ref | K::Ptr) && self.def(y) == 1 {
                self.mutable(id, true);
            }
        } else {
            self.w.cx.spoil(from);
            self.w.cx.spoil(to);
            self.adjusted.push((id, Terms::ERROR, false));
        }
    }

    /// The expressions so far become the type of the last one.
    fn widen(&mut self, m: &mut Merge, to: T) {
        m.got = to;
        let mut at = m.last;
        while let Some(&(id, before)) = self.merged.get(at as usize) {
            self.adjusted.push((id, to, false));
            at = before;
        }
    }

    fn merge(&mut self, m: &mut Merge, id: Id, t: T) {
        self.merged.push((id, m.last));
        m.last = row(self.merged.len() - 1);
        if m.got == NO {
            self.coerce(id, t, m.want);
            m.got = m.want;
            return;
        }
        let (old, new) = (self.now(m.got), self.now(t));
        let unknown = |b: &mut Self, t| {
            let t = b.w.cx.deep(t);
            b.w.cx.s.t.has(t, ERROR)
        };
        if old != new && (unknown(self, old) || unknown(self, new)) {
            // The unknown part can ask for a coercion.
            self.w.cx.spoil(old);
            self.w.cx.spoil(new);
            if self.w.cx.flexible(old) || self.w.cx.flexible(new) {
                self.widen(m, Terms::ERROR);
                return;
            }
            if self.kind(old) == K::Error && self.number(new) != Some(NEVER) {
                m.got = new;
                return;
            }
        }
        let function = |k| matches!(k, K::FnDef | K::Closure);
        if old != new
            && function(self.kind(old))
            && function(self.kind(new))
            && let (Some(x), Some(y)) = (self.w.cx.signature(old), self.w.cx.signature(new))
        {
            self.w.cx.equate(x, y);
            self.widen(m, x);
        } else if self.w.cx.attempt(|cx| cx.fits(new, old)) {
            let again = [old, new].iter().all(|t| self.kind(*t) == K::Ref && self.def(*t) == 1);
            self.adjusted.push((id, old, again));
            if again {
                self.mutable(id, true);
            }
        } else if self.w.cx.attempt(|cx| cx.fits(old, new)) {
            self.widen(m, new);
        } else {
            self.w.cx.spoil(old);
            self.w.cx.spoil(new);
        }
    }

    fn target(&mut self, want: Want) -> T {
        match want {
            Want::Lost => Terms::ERROR,
            Want::Is(t) => t,
            _ => self.var(),
        }
    }

    /// The expectation for each branch.
    fn branch(&mut self, want: Want) -> Want {
        match want {
            Want::Is(t) if self.w.cx.unknown(t) => Want::Any,
            Want::Is(_) | Want::Near(_) | Want::Lost => want,
            _ => Want::Any,
        }
    }

    /// The expectation for a value of a type that can have no size.
    fn hint(&mut self, t: T) -> Want {
        let t = self.now(t);
        let mut tail = t;
        for _ in 0..64 {
            let Some(next) = self.w.cx.tail(tail) else { break };
            tail = self.now(next);
        }
        let open = matches!(self.kind(tail), K::Slice | K::Dyn) || self.number(tail) == Some(STR);
        if open { Want::Near(t) } else { Want::Is(t) }
    }

    // Expressions.

    /// Check an expression and coerce it.
    fn expect(&mut self, id: Id, to: T) -> T {
        if id != NONE {
            let t = self.check(id, Want::Is(to));
            self.coerce(id, t, to);
        }
        to
    }

    fn check(&mut self, id: Id, want: Want) -> T {
        if id == NONE || !self.on(id) {
            return Terms::UNIT;
        }
        let before = mem::replace(&mut self.diverges, false);
        let t = self.expression(id, want);
        let hide = mem::replace(&mut self.hide, false);
        self.tys.push((id, if hide { Terms::ERROR } else { t }));
        self.doubt |= self.kind(t) == K::Error && !self.diverges;
        self.diverges |= before | (self.number(t) == Some(NEVER));
        t
    }

    /// An unknown context can decide the free parts of this type. The goals decide their parts first.
    fn give(&mut self, t: T) {
        let t = self.w.cx.deep(t);
        if self.w.cx.s.t.has(t, VAR) {
            self.w.cx.run(0);
            self.w.cx.spoil(t);
        }
    }

    /// Check some expressions of an unknown context. The compiler can adjust each one.
    fn lose(&mut self, list: &[Id]) {
        for &id in list.iter().filter(|id| **id != NONE) {
            let t = self.check(id, Want::Lost);
            self.give(t);
            let unknown = Terms::ERROR;
            self.adjusted.push((id, unknown, true));
        }
    }

    fn expression(&mut self, id: Id, want: Want) -> T {
        let ast = self.ast();
        let (n, kids) = (ast.get(id), ast.kids(id));
        match n.kind {
            N::Lit => self.literal(ast.text(n.lo, n.hi), want),
            N::Path => {
                let (t, item) = self.value(id);
                self.callee.extend(item.map(|(d, args)| (id, d, args)));
                t
            }
            N::Paren => self.check(kids[0], want),
            N::Unary => self.unary(ast.text(n.a, n.b), kids[0], want),
            N::Ref => self.borrow(ast.text(n.a, n.b), kids[0], want),
            N::Binary => self.binary(ast.text(n.a, n.b), kids[0], kids[1]),
            // `a = let b = c` comes from broken code.
            N::Assign if want.only() == Some(Terms::prim(BOOL)) && ast.get(kids[0]).kind == N::Let => Terms::prim(BOOL),
            N::Assign => {
                if matches!(ast.get(kids[0]).kind, N::Underscore | N::Tup) {
                    let got = self.check(kids[1], Want::Any);
                    self.assign(kids[0], kids[1], got);
                } else {
                    let t = self.check(kids[0], Want::Any);
                    self.mutable(kids[0], true);
                    self.expect(kids[1], t);
                }
                Terms::UNIT
            }
            N::AssignOp => {
                let t = self.check(kids[0], Want::Any);
                self.operator(ast.text(n.a, n.b - 1), kids[0], t, (kids[1], None), true);
                self.mutable(kids[0], true);
                Terms::UNIT
            }
            N::Cast => {
                let to = self.w.ty(self.at, kids[1]);
                let hint = if self.w.cx.unknown(to) {
                    Want::Any
                } else {
                    Want::Cast(to)
                };
                let from = self.check(kids[0], hint);
                self.casts.push((kids[0], from, to));
                to
            }
            N::Range => self.range(ast.text(n.a, n.b) == b"..=", kids, want),
            N::Let => {
                self.declare(kids[0], NONE, kids[1], false);
                Terms::prim(BOOL)
            }
            N::Field | N::TupleField => {
                let t = self.check(kids[0], Want::Any);
                let found = self.w.field(self.at, t, self.name(id));
                let (on, _, ty) = found.unwrap_or((Terms::ERROR, NO, Terms::ERROR));
                self.adjusted.push((kids[0], on, false));
                ty
            }
            N::Await | N::Try => {
                let t = self.check(kids[0], Want::Any);
                let out = if n.kind == N::Await {
                    self.resolved(t);
                    self.w.cx.assoc(self.w.cx.k.into_future_output, &[t])
                } else {
                    self.question(t)
                };
                // The compiler makes a `match` with an arm for the value, so a coercion can change it. The one of `?` has
                // an arm that never gives a value, and the one of `.await` has a `loop`.
                let stops = self.number(out) == Some(NEVER);
                let to = match self.branch(want) {
                    Want::Is(to) if n.kind == N::Await || to != Terms::UNIT => to,
                    _ if stops => self.var(),
                    _ => out,
                };
                self.coerce(id, out, to);
                if n.kind == N::Try && self.w.cx.unknown(to) {
                    self.w.cx.diverge(self.now(to));
                }
                self.diverges |= stops;
                to
            }
            N::MethodCall => self.method_call(id, want),
            N::Call => self.call(kids, want),
            N::Index => self.index(kids[0], kids[1]),
            N::Tup => {
                let hints = want.only().map(|t| self.now(t)).filter(|t| self.kind(*t) == K::Tuple);
                let hints = hints.map_or(Vec::new(), |t| self.args(t));
                let kids = self.live(kids);
                let part = |(i, x): (usize, &Id)| match hints.get(i) {
                    Some(h) => self.expect(*x, *h),
                    None => self.check(*x, Want::Any),
                };
                let parts: Vec<T> = kids.iter().enumerate().map(part).collect();
                self.w.tuple(&parts)
            }
            N::Array => {
                let kids = self.live(kids);
                let of = self.elements(&kids, want);
                let len = self.w.cx.s.t.value(kids.len() as u128);
                self.make(K::Array, &[], &[of, len])
            }
            N::Repeat => {
                let t = match self.element(want) {
                    Some(t) => self.expect(kids[0], t),
                    None => self.check(kids[0], Want::Any),
                };
                self.expect(kids[1], Terms::prim(USIZE));
                let len = self.w.constant(self.at, kids[1], Terms::prim(USIZE));
                self.make(K::Array, &[], &[t, len])
            }
            N::Struct => self.structure(kids, want),
            N::If => self.condition(kids, want),
            N::While | N::For => {
                let base = self.locals.len();
                if n.kind == N::While {
                    self.frame(n, None, true);
                    self.expect(kids[0], Terms::prim(BOOL));
                } else {
                    let t = self.check(kids[1], Want::Any);
                    self.resolved(t);
                    let item = self.w.cx.assoc(self.w.cx.k.into_item, &[t]);
                    self.top_pattern(kids[0], item);
                    self.frame(n, None, true);
                }
                let stops = self.diverges && n.kind == N::For;
                self.expect(kids[kids.len() - 1], Terms::UNIT);
                self.frames.pop();
                self.locals.truncate(base);
                self.diverges = stops;
                Terms::UNIT
            }
            N::Loop => {
                let want = self.target(want);
                self.frame(n, Some(Merge::new(want)), true);
                self.expect(kids[0], Terms::UNIT);
                let frame = self.frames.pop();
                self.diverges = !frame.is_some_and(|f| f.breaks);
                frame.and_then(|f| f.merge).map_or(Terms::UNIT, Merge::done)
            }
            N::Match => self.matching(kids, want),
            // An arm of this `match` has no body.
            N::Raw if !kids.is_empty() => {
                self.matching(kids, Want::Any);
                Terms::ERROR
            }
            N::Block => self.block(id, want),
            N::TryAs => {
                let to = self.w.ty(self.at, kids[0]);
                self.tys.push((kids[1], to));
                self.attempt(kids[1], "bikeshed", to)
            }
            N::Closure => self.closure(id, want),
            N::Ret | N::Become => {
                if let Some(mut m) = self.returns.last().copied() {
                    self.leave(&mut m, kids[0]);
                    self.returns.pop();
                    self.returns.push(m);
                }
                Terms::prim(NEVER)
            }
            N::Break => {
                let label = self.w.src.text(self.at.file, (n.a, n.b));
                let target = |f: &Frame<'_>| if label.is_empty() { f.is_loop } else { f.label == label };
                if let Some(i) = self.frames.iter().rposition(target) {
                    if let Some(mut m) = self.frames[i].merge {
                        self.leave(&mut m, kids[0]);
                        self.frames[i].merge = Some(m);
                    }
                    self.frames[i].breaks |= !self.diverges;
                }
                Terms::prim(NEVER)
            }
            N::Continue => Terms::prim(NEVER),
            N::Mac => self.macro_call(id, want),
            N::ArgWord => self.local(self.source(n), n.lo).unwrap_or(Terms::ERROR),
            _ => Terms::ERROR,
        }
    }

    /// The value of a `return` or a `break`.
    fn leave(&mut self, m: &mut Merge, value: Id) {
        let t = self.check(value, Want::Is(m.want));
        self.merge(m, value, t);
    }

    fn frame(&mut self, n: Node, merge: Option<Merge>, is_loop: bool) {
        let label = if n.b > n.lo {
            self.w.src.text(self.at.file, (n.lo, n.b))
        } else {
            ""
        };
        let label = label.trim_end_matches(':').trim_end();
        self.frames.push(Frame {
            label,
            merge,
            breaks: false,
            is_loop,
        });
    }

    fn borrow(&mut self, op: &[u8], x: Id, want: Want) -> T {
        let ast = self.ast();
        let (raw, mutable) = (op.windows(3).any(|w| w == b"raw"), op.ends_with(b"mut"));
        let inner = want
            .only()
            .map(|t| self.now(t))
            .filter(|t| matches!(self.kind(*t), K::Ref | K::Ptr));
        let mut place = x;
        while ast.get(place).kind == N::Paren {
            place = ast.kid(place, 0);
        }
        let n = ast.get(place);
        let place = matches!(n.kind, N::Path | N::Field | N::TupleField | N::Index)
            || n.kind == N::Unary && ast.text(n.a, n.b) == b"*";
        let hint = match inner.map(|t| self.arg(t, 0)) {
            Some(t) if place => Want::Is(t),
            Some(t) => self.hint(t),
            None => Want::Any,
        };
        let t = self.check(x, hint);
        if mutable {
            self.mutable(x, true);
        }
        self.make(if raw { K::Ptr } else { K::Ref }, &[mutable.into()], &[t])
    }

    fn range(&mut self, closed: bool, kids: &[Id], want: Want) -> T {
        let k = self.w.cx.k;
        let d = match (kids[0] != NONE, kids[1] != NONE) {
            (true, true) if closed => k.range_inclusive,
            (true, true) => k.range,
            (true, false) => k.range_from,
            (false, true) if closed => k.range_to_inclusive,
            (false, true) => k.range_to,
            _ => k.range_full,
        };
        if d == NO {
            self.lose(kids);
            return Terms::ERROR;
        }
        if d == k.range_full {
            return self.make(K::Adt, &[d], &[]);
        }
        let of = self.var();
        let t = self.make(K::Adt, &[d], &[of]);
        let hint = self.known_part(t, want);
        for &x in kids.iter().filter(|x| **x != NONE) {
            let got = self.check(x, Want::Is(self.w.cx.s.t.arg(hint, 0)));
            self.coerce(x, got, of);
        }
        t
    }

    fn condition(&mut self, kids: &[Id], want: Want) -> T {
        let base = self.locals.len();
        self.expect(kids[0], Terms::prim(BOOL));
        let stops = mem::replace(&mut self.diverges, false);
        let want = self.branch(want);
        let mut m = Merge::new(self.target(want));
        let t = self.check(kids[1], want);
        self.locals.truncate(base);
        self.merge(&mut m, kids[1], t);
        let first = mem::replace(&mut self.diverges, false);
        // Without an `else`, the other branch has the type `()`.
        let t = self.check(kids[2], want);
        self.merge(&mut m, if kids[2] == NONE { kids[1] } else { kids[2] }, t);
        self.diverges = stops || first && self.diverges;
        m.done()
    }

    /// `t` with the parts that the expected type gives, without an effect on the variables.
    fn known_part(&mut self, t: T, want: Want) -> T {
        let Some(w) = want.only() else { return t };
        let m = self.w.cx.mark();
        let found = if self.w.cx.unify(t, w) { self.w.cx.deep(t) } else { t };
        self.w.cx.undo(m);
        found
    }

    /// The element of an expected array or slice.
    fn element(&self, want: Want) -> Option<T> {
        let t = self.now(want.any()?);
        matches!(self.kind(t), K::Array | K::Slice).then(|| self.w.cx.s.t.arg(t, 0))
    }

    fn elements(&mut self, kids: &[Id], want: Want) -> T {
        let of = self.element(want).unwrap_or_else(|| self.var());
        self.joined(kids, of)
    }

    /// The common type of some elements.
    fn joined(&mut self, kids: &[Id], of: T) -> T {
        let mut m = Merge::new(of);
        for &x in kids {
            let t = self.check(x, Want::Is(of));
            self.merge(&mut m, x, t);
        }
        if m.got == NO { of } else { m.got }
    }

    fn literal(&mut self, text: &[u8], want: Want) -> T {
        match text {
            [b'"', ..] | [b'r', b'"' | b'#', ..] => self.reference(false, Terms::prim(STR)),
            [b'b', b'\'', ..] => Terms::prim(U8),
            [b'b', ..] => {
                let len = self.w.cx.s.t.value(byte_length(text));
                let bytes = self.make(K::Array, &[], &[Terms::prim(U8), len]);
                self.reference(false, bytes)
            }
            [b'c', ..] => {
                let d = self.w.cx.k.cstr;
                let t = if d == NO {
                    Terms::ERROR
                } else {
                    self.make(K::Adt, &[d], &[])
                };
                self.reference(false, t)
            }
            [b'\'', ..] => Terms::prim(CHAR),
            b"true" | b"false" => Terms::prim(BOOL),
            _ => {
                let text = str::from_utf8(text).unwrap_or("");
                let plain = integer(text).map(|(_, suffix)| suffix);
                if let Some(p) = plain.and_then(primitive) {
                    return Terms::prim(p);
                }
                let hint = want.any().map(|t| self.now(t));
                if plain == Some("") {
                    let hint = hint.and_then(|t| match (self.number(t), self.kind(t)) {
                        (Some(I8..=USIZE), _) => Some(t),
                        (Some(CHAR), _) => Some(Terms::prim(U8)),
                        (_, K::Ptr | K::FnDef | K::FnPtr) => Some(Terms::prim(USIZE)),
                        _ => None,
                    });
                    return hint.unwrap_or_else(|| self.w.cx.free(Free::Int));
                }
                let suffix = (F16..=F128)
                    .find(|p| text.ends_with(PRIMS[*p as usize]))
                    .map(Terms::prim);
                let hint = hint.filter(|t| matches!(self.number(*t), Some(F16..=F128)));
                suffix.or(hint).unwrap_or_else(|| self.w.cx.free(Free::Float))
            }
        }
    }

    fn unary(&mut self, op: &[u8], x: Id, want: Want) -> T {
        let t = self.check(x, if op == b"*" { Want::Any } else { want });
        let t = self.resolved(t);
        if op == b"*" {
            let boxed = self.kind(t) == K::Adt && self.def(t) == self.w.cx.k.boxed;
            if !boxed && !matches!(self.kind(t), K::Ref | K::Ptr | K::Error) {
                let by = self.reference(false, t);
                self.adjusted.push((x, by, false));
            }
            return self.w.cx.deref(t, true).unwrap_or(Terms::ERROR);
        }
        let plain = match (self.number(t), self.w.cx.is_free(t)) {
            (Some(BOOL), _) => op == b"!",
            (Some(F16..=F128), _) | (_, Some(Free::Float)) => op == b"-",
            (Some(I8..=USIZE | NEVER), _) | (_, Some(Free::Int)) => true,
            _ => false,
        };
        if plain {
            return t;
        }
        let of = self.w.cx.s.known(if op == b"!" { "not" } else { "neg" });
        self.w.cx.assoc(self.w.cx.s.child(of, "Output", false), &[t])
    }

    fn binary(&mut self, op: &[u8], l: Id, r: Id) -> T {
        if matches!(op, b"&&" | b"||") {
            self.expect(l, Terms::prim(BOOL));
            let stops = self.diverges;
            self.expect(r, Terms::prim(BOOL));
            self.diverges = stops;
            return Terms::prim(BOOL);
        }
        let t = self.check(l, Want::Any);
        let lt = self.var();
        self.coerce(l, t, lt);
        self.operator(op, l, lt, (r, None), false)
    }

    /// `(a, b) = c` gives each place its part of the type of `c`.
    fn assign(&mut self, to: Id, value: Id, got: T) {
        let ast = self.ast();
        let kids = ast.kids(to);
        match ast.get(to).kind {
            N::Underscore => {}
            N::Tup if !kids.iter().any(|k| ast.get(*k).kind == N::Range) => {
                let got = self.resolved(got);
                for (i, &k) in kids.iter().enumerate() {
                    self.assign(k, NONE, self.arg(got, i));
                }
            }
            _ => {
                let t = self.check(to, Want::Any);
                self.mutable(to, true);
                self.coerce(value, got, t);
            }
        }
    }

    /// The result of an operator whose left side has the type `lt`. An assertion compares references that it makes, so it
    /// gives the type of the right side, and nothing changes the sides.
    fn operator(&mut self, op: &[u8], l: Id, lt: T, (r, by): (Id, Option<T>), assign: bool) -> T {
        let lt = self.resolved(lt);
        let name = match op {
            b"+" => "add",
            b"-" => "sub",
            b"*" => "mul",
            b"/" => "div",
            b"%" => "rem",
            b"^" => "bitxor",
            b"&" => "bitand",
            b"|" => "bitor",
            b"<<" => "shl",
            b">>" => "shr",
            b"==" | b"!=" => "partial_eq",
            _ => "partial_ord",
        };
        let compares = name.starts_with("partial");
        let of = if assign {
            self.w.cx.s.known(&format!("{name}_assign"))
        } else {
            self.w.cx.s.known(name)
        };
        let rv = self.var();
        let goal = self.w.cx.is(of, &[lt, rv]);
        let known = self.kind(lt) != K::Error;
        let holds = known && self.w.cx.can(goal) != Ans::No;
        let mut out = if compares && known {
            Terms::prim(BOOL)
        } else {
            Terms::ERROR
        };
        if holds {
            self.w.cx.goal(goal);
            if assign {
                out = Terms::UNIT;
            } else if !compares {
                out = self.w.cx.assoc(self.w.cx.s.child(of, "Output", false), &[lt, rv]);
            }
            self.w.cx.run(0);
        }
        match by {
            Some(t) if known => _ = self.w.cx.attempt(|cx| cx.fits(t, rv)),
            Some(t) => self.give(t),
            None if known => _ = self.expect(r, rv),
            None => self.lose(&[r]),
        }
        self.w.cx.run(0);
        let [x, y] = [lt, rv].map(|t| {
            let t = self.now(t);
            if self.kind(t) == K::Ref && !assign {
                self.arg(t, 0)
            } else {
                t
            }
        });
        let class = |t: T| match (self.number(t), self.w.cx.is_free(t), self.kind(t)) {
            (Some(I8..=USIZE), ..) | (_, Some(Free::Int), _) => 1,
            (Some(F16..=F128), ..) | (_, Some(Free::Float), _) => 2,
            (Some(BOOL), ..) => 3,
            (Some(CHAR), ..) => 4,
            (.., K::Ptr | K::FnPtr | K::FnDef) => 5,
            _ => 0,
        };
        let (cx, cy) = (class(x), class(y));
        if holds && (compares || assign) && by.is_none() {
            self.borrows.push(([(l, lt), (r, rv)], assign));
        }
        let shifts = matches!(name, "shl" | "shr");
        let builtin = match name {
            "shl" | "shr" => cx == 1 && cy == 1,
            "bitxor" | "bitand" | "bitor" => cx == cy && matches!(cx, 1 | 3),
            _ => cx == cy && (matches!(cx, 1 | 2) || compares && cx > 0),
        };
        if !builtin {
            if !holds {
                self.w.cx.spoil(rv);
            }
            return out;
        }
        if !shifts {
            self.w.cx.equate(x, y);
        }
        let t = if compares { Terms::prim(BOOL) } else { x };
        if !assign && holds {
            self.w.cx.equate(t, out);
        }
        t
    }

    fn question(&mut self, t: T) -> T {
        let (t, k) = (self.resolved(t), self.w.cx.k);
        if self.kind(t) == K::Error {
            return t;
        }
        let residual = self.w.cx.assoc(k.try_residual, &[t]);
        let block = self.frames.iter_mut().rfind(|f| matches!(f.label, "try" | "bikeshed"));
        let to = block.map(|f| {
            f.breaks = true;
            (f.label == "try", f.merge)
        });
        let (same, m) = to.unwrap_or_else(|| (false, self.returns.last().copied()));
        if let Some(m) = m.filter(|_| same) {
            let output = self.var();
            let by = self.w.cx.assoc(k.try_type, &[residual, output]);
            self.w.cx.unify(m.want, by);
        } else if let Some(m) = m.filter(|_| k.from_residual != NO) {
            let goal = self.w.cx.is(k.from_residual, &[m.want, residual]);
            self.w.cx.goal(goal);
        }
        self.w.cx.assoc(k.try_output, &[t])
    }

    /// `try { x }` gives `Try::from_output(x)`, and each `?` in it leaves only the block.
    fn attempt(&mut self, block: Id, label: &'a str, to: T) -> T {
        let output = self.w.cx.assoc(self.w.cx.k.try_output, &[to]);
        self.frames.push(Frame {
            label,
            merge: Some(Merge::new(to)),
            breaks: false,
            is_loop: false,
        });
        let got = self.statements(self.ast().kids(block), Want::Is(output));
        self.w.cx.fits(got, output);
        self.diverges &= !self.frames.pop().is_some_and(|f| f.breaks);
        to
    }

    fn index(&mut self, base: Id, index: Id) -> T {
        let b = self.check(base, Want::Any);
        let i = self.check(index, Want::Any);
        self.w.cx.run(0);
        let (mut step, i) = (Some(b), self.now(i));
        while let Some(t) = step {
            let t = self.resolved(t);
            let of = if self.kind(t) == K::Ref {
                self.now(self.arg(t, 0))
            } else {
                t
            };
            if self.w.cx.unknown(t) || self.kind(of) == K::Error {
                break;
            }
            let element = matches!(self.kind(t), K::Array | K::Slice).then(|| self.w.cx.s.t.arg(t, 0));
            if let Some(e) = element
                && (i == Terms::prim(USIZE) || self.w.cx.is_free(i) == Some(Free::Int))
            {
                self.w.cx.equate(i, Terms::prim(USIZE));
                self.adjusted.push((base, t, false));
                return e;
            }
            let slice = element
                .filter(|_| self.kind(t) == K::Array)
                .map(|e| self.make(K::Slice, &[], &[e]));
            for this in [Some(t), slice].into_iter().flatten() {
                let v = self.var();
                let goal = self.w.cx.is(self.w.cx.k.index, &[this, v]);
                if self.w.cx.can(goal) != Ans::No {
                    self.w.cx.goal(goal);
                    let by = self.reference(false, this);
                    if element.is_some() {
                        self.indexed.push((self.adjusted.len(), t, i));
                    }
                    self.adjusted.push((base, by, true));
                    self.coerce(index, i, v);
                    let out = self.w.cx.assoc(self.w.cx.k.index_output, &[this, v]);
                    self.w.cx.run(0);
                    return out;
                }
            }
            step = self.w.cx.deref(t, false);
        }
        self.w.cx.spoil(i);
        self.adjusted.push((base, Terms::ERROR, false));
        Terms::ERROR
    }

    // Paths.

    /// The type of the local that `name` at byte `at` means.
    fn local(&self, name: &str, at: u32) -> Option<T> {
        let means = |(n, lo, _): &&(&str, u32, T)| *n == name && self.w.src.means(self.at.file, *lo, at);
        self.locals.iter().rev().find(means).map(|l| l.2).filter(|t| *t != NO)
    }

    /// The type of a path, and its definition with the arguments.
    fn value(&mut self, id: Id) -> (T, Option<(D, T)>) {
        let ast = self.ast();
        let (n, segs) = (ast.get(id), ast.kids(id));
        let names = self.w.names(self.at.file, id);
        let none = (Terms::ERROR, None);
        if n.a != NONE {
            let i = n.b as usize;
            let Some((seg, before)) = segs.split_last().filter(|(_, before)| before.len() >= i) else {
                return none;
            };
            if i == 0 || before.len() > i {
                let t = self.w.prefix_ty(self.at, id, before.len());
                // Only a trait can have the item of `<_>::name`.
                let open = before.is_empty() && ast.get(n.a).kind == N::TyInfer;
                return self.relative(t, *seg, open);
            }
            let (Res::Def(of), used) = self.w.resolve(self.at, &names[..i], false) else {
                return none;
            };
            if used < i || self.w.cx.s.kind(of) != Kind::Trait {
                return none;
            }
            let this = self.w.ty(self.at, n.a);
            let args = self.w.args(self.at, of, segs[i - 1], vec![this], false);
            return self.trait_value(of, args, *seg);
        }
        if let [name] = names[..]
            && let Some(t) = self.local(name, n.lo)
        {
            return (t, None);
        }
        match self.w.resolve(self.at, &names, true) {
            (Res::Type(t), used) => match (segs, self.kind(t)) {
                ([_], K::Param) => (self.constant_param(names[0]), None),
                ([_], K::Adt) => self.item(self.def(t), &self.args(t)),
                ([before @ .., seg], _) if used <= before.len() => {
                    let t = self.w.prefix_ty(self.at, id, before.len());
                    self.relative(t, *seg, false)
                }
                _ => none,
            },
            (Res::Def(d), used) => self.definition(d, segs, used),
            _ => none,
        }
    }

    /// The type of a path whose first `used` segments name `d`.
    fn definition(&mut self, d: D, segs: &[Id], used: usize) -> (T, Option<(D, T)>) {
        let (kind, up) = (self.w.cx.s.kind(d), self.w.cx.s.def(d).parent);
        match (kind, &segs[used..]) {
            (Kind::Variant, []) => {
                let args = self.enum_args(up, segs, used);
                self.item(d, &args)
            }
            (Kind::Fn | Kind::Const, []) if up != NO && self.w.cx.s.kind(up) == Kind::Trait && used > 1 => {
                let this = self.var();
                let args = self.w.args(self.at, up, segs[used - 2], vec![this], true);
                self.trait_value(up, args, segs[used - 1])
            }
            (Kind::Fn | Kind::Const | Kind::Static | Kind::Struct, []) => {
                let args = self.w.args(self.at, d, segs[used - 1], Vec::new(), true);
                self.item(d, &args)
            }
            (Kind::Trait, [seg]) => {
                let this = self.var();
                let args = self.w.args(self.at, d, segs[used - 1], vec![this], true);
                self.trait_value(d, args, *seg)
            }
            (Kind::Struct | Kind::Enum | Kind::Union | Kind::Type, [item @ .., seg]) if item.len() < 2 => {
                let args = self.w.args(self.at, d, segs[used - 1], Vec::new(), true);
                let mut t = self.make(if kind == Kind::Type { K::Alias } else { K::Adt }, &[d], &args);
                t = self.w.cx.normal(t);
                if let [item] = item {
                    t = self.w.member(self.at, t, *item, false);
                }
                self.relative(t, *seg, false)
            }
            _ => (Terms::ERROR, None),
        }
    }

    /// The arguments of the enum of a variant. They stand on the variant or on the enum.
    fn enum_args(&mut self, of: D, segs: &[Id], used: usize) -> Vec<T> {
        let on = used
            - if used > 1 && self.ast().get(segs[used - 1]).flags & a::ANGLE == 0 {
                2
            } else {
                1
            };
        self.w.args(self.at, of, segs[on], Vec::new(), true)
    }

    fn trait_value(&mut self, of: D, args: Vec<T>, seg: Id) -> (T, Option<(D, T)>) {
        let clause = self.w.cx.is(of, &args);
        let Some((item, args)) = self.w.item(&[clause], NO, self.name(seg)) else {
            return (Terms::ERROR, None);
        };
        let args = self.w.args(self.at, item, seg, args, true);
        self.item(item, &args)
    }

    /// `T::name`. The type can be unknown with `open`.
    fn relative(&mut self, t: T, seg: Id, open: bool) -> (T, Option<(D, T)>) {
        let (t, traits) = (self.resolved(t), self.traits.clone());
        let name = self.w.cx.s.names.find(self.name(seg));
        let name = name.filter(|_| open || !self.w.is_unknown(t));
        let Some((item, mut args)) = name.and_then(|name| self.w.associated(self.at, t, name, &traits)) else {
            return (Terms::ERROR, None);
        };
        if self.w.cx.s.kind(item) != Kind::Variant {
            args = self.w.args(self.at, item, seg, args, true);
        }
        self.item(item, &args)
    }

    /// The type of an item as a value, and the item with its arguments.
    fn item(&mut self, d: D, args: &[T]) -> (T, Option<(D, T)>) {
        let def = *self.w.cx.s.def(d);
        let of = if def.kind == Kind::Variant { def.parent } else { d };
        let all = self.w.tuple(args);
        let t = match def.kind {
            Kind::Fn => self.make(K::FnDef, &[d], args),
            Kind::Struct | Kind::Variant if def.flags & TUPLE != 0 => self.make(K::FnDef, &[d], args),
            Kind::Struct | Kind::Variant if def.flags & UNIT != 0 => {
                return (self.make(K::Adt, &[of], args), Some((d, all)));
            }
            Kind::Const | Kind::Static if def.ty != NO => self.with(def.ty, all),
            _ => return (Terms::ERROR, None),
        };
        self.w.cx.require(of, all);
        (t, Some((d, all)))
    }

    fn constant_param(&mut self, name: &str) -> T {
        let Some((Site { file, start, d, .. }, p)) = self.w.parameter(self.at.d, name) else {
            return Terms::ERROR;
        };
        self.w.ty(At { file, start, d }, self.w.src.ast(file).kid(p, 1))
    }

    /// The path of a pattern or of a struct expression names a definition.
    fn select_path(&mut self, id: Id, t: T, item: Option<(D, T)>) {
        self.tys.push((id, t));
        self.callee.extend(item.map(|(d, args)| (id, d, args)));
    }

    /// The type that a struct expression or a pattern names, with the struct or the variant that has the fields.
    fn shape(&mut self, path: Id, value: bool) -> Option<(T, D)> {
        let (t, d) = self.shape_of(path, value)?;
        let args = self.w.tuple(&self.args(self.now(t)));
        self.select_path(path, t, Some((d, args)));
        Some((t, d))
    }

    fn shape_of(&mut self, path: Id, value: bool) -> Option<(T, D)> {
        let ast = self.ast();
        let (n, segs) = (ast.get(path), ast.kids(path));
        if n.kind != N::Path {
            return None;
        }
        let names = self.w.names(self.at.file, path);
        let (mut t, mut rest);
        if n.a != NONE {
            (t, rest) = if n.b > 0 {
                (self.w.path_ty(self.at, path), &[][..])
            } else {
                (self.w.ty(self.at, n.a), segs)
            };
        } else {
            let mut found = self.w.resolve(self.at, &names, value);
            if value && !matches!(found, (Res::Def(d), n) if n == names.len() && self.w.cx.s.kind(d) != Kind::Mod) {
                found = self.w.resolve(self.at, &names, false);
            }
            (t, rest) = match found {
                (Res::Type(this), used) => (this, &segs[used..]),
                (Res::Def(d), used) => {
                    let kind = self.w.cx.s.kind(d);
                    if kind == Kind::Variant {
                        let up = self.w.cx.s.def(d).parent;
                        let args = self.enum_args(up, segs, used);
                        return Some((self.make(K::Adt, &[up], &args), d));
                    }
                    let args = self.w.args(self.at, d, segs[used - 1], Vec::new(), true);
                    let t = match kind {
                        Kind::Struct | Kind::Union | Kind::Enum => self.make(K::Adt, &[d], &args),
                        Kind::Type => self.make(K::Alias, &[d], &args),
                        _ => return None,
                    };
                    (self.w.cx.normal(t), &segs[used..])
                }
                _ => return None,
            };
        }
        t = self.resolved(t);
        while let Some((&seg, tail)) = rest.split_first() {
            if self.kind(t) == K::Adt && tail.is_empty() && self.w.cx.s.kind(self.def(t)) == Kind::Enum {
                let v = self.w.cx.s.child(self.def(t), self.name(seg), false);
                return (v != NO).then_some((t, v));
            }
            t = self.w.member(self.at, t, seg, names[0] == "Self");
            rest = tail;
        }
        (self.kind(t) == K::Adt).then(|| (t, self.def(t)))
    }

    fn structure(&mut self, kids: &[Id], want: Want) -> T {
        let ast = self.ast();
        let shape = self.shape(kids[0], false);
        let t = shape.map_or(Terms::ERROR, |(t, _)| t);
        let known = self.known_part(t, want);
        self.w.cx.equate(known, t);
        for &f in &*self.live(&kids[1..]) {
            let x = ast.kids(f).first().copied().unwrap_or(NONE);
            match ast.get(f).kind {
                N::FieldInit => {
                    let field = shape.and_then(|(_, d)| self.w.field_of(d, self.name(f)));
                    let ty = field.map(|field| self.w.field_ty(t, field));
                    match (ty, x) {
                        (Some(ty), NONE) => {
                            let got = self.shorthand(self.name(f), ast.get(f).lo);
                            self.tys.push((f, got));
                            self.coerce(f, got, ty);
                        }
                        (Some(ty), _) => _ = self.expect(x, ty),
                        (None, NONE) => {
                            let got = self.shorthand(self.name(f), ast.get(f).lo);
                            self.tys.push((f, got));
                            self.adjusted.push((f, Terms::ERROR, false));
                            self.give(got);
                        }
                        (None, _) => self.lose(&[x]),
                    }
                }
                N::FieldBase if shape.is_some() => _ = self.expect(x, t),
                N::FieldBase => self.lose(&[x]),
                _ => {}
            }
        }
        if shape.is_some() {
            self.w.cx.require(self.def(t), t);
        }
        t
    }

    /// The value of `x` in `S { x }`.
    fn shorthand(&mut self, name: &'a str, at: u32) -> T {
        if let Some(t) = self.local(name, at) {
            return t;
        }
        match self.w.resolve(self.at, &[name], true) {
            (Res::Def(d), 1) if self.w.cx.s.arity(d) == 0 => self.item(d, &[]).0,
            (Res::Type(t), 1) if self.kind(t) == K::Param => self.constant_param(name),
            _ => Terms::ERROR,
        }
    }

    // Calls.

    /// The input terms stay at the same indices while inference appends terms.
    fn arguments(&mut self, sig: T, start: usize, output: T, args: &[Id], want: Want) -> T {
        let ast = self.ast();
        let mut hints = None;
        if let Some(w) = want.only() {
            let m = self.w.cx.mark();
            if self.w.cx.unify(output, w) {
                // Only the inferred hints must survive rollback.
                let found: Vec<T> = (start..self.w.cx.s.t.args(sig).len())
                    .map(|i| self.w.cx.deep(self.w.cx.s.t.arg(sig, i)))
                    .collect();
                if !found.iter().any(|t| self.w.cx.since(*t, m)) {
                    hints = Some(found);
                }
            }
            self.w.cx.undo(m);
        }
        for closures in [false, true] {
            if closures {
                self.w.cx.run(0);
            }
            for (i, &x) in args
                .iter()
                .enumerate()
                .filter(|(_, x)| (ast.get(**x).kind == N::Closure) == closures)
            {
                let Some(&formal) = self.w.cx.s.t.args(sig).get(start + i) else {
                    self.check(x, Want::Any);
                    continue;
                };
                let hint = self.hint(hints.as_ref().map_or(formal, |types| types[i]));
                let t = self.check(x, hint);
                // The unknown context can ask for a coercion here.
                if matches!(want, Want::Lost) && self.w.cx.unknown(formal) && self.w.cx.flexible(t) {
                    self.w.cx.spoil(formal);
                    self.adjusted.push((x, Terms::ERROR, false));
                    continue;
                }
                let to = self.w.cx.deep(hint.only().unwrap_or(formal));
                if self.w.cx.s.t.has(to, VAR) {
                    self.w.cx.run(0);
                }
                self.coerce(x, t, to);
                self.w.cx.equate(formal, to);
            }
        }
        output
    }

    fn call(&mut self, kids: &[Id], want: Want) -> T {
        let kids = self.live(kids);
        let (f, k) = (self.check(kids[0], Want::Any), self.w.cx.k);
        let mut step = Some(f);
        while let Some(t) = step {
            let t = self.resolved(t);
            if self.w.cx.unknown(t) || self.kind(t) == K::Error {
                break;
            }
            // A call goes through a reference, although `&F` has the traits of `F`.
            if t == self.now(f) && self.kind(t) == K::Ref {
                step = Some(self.arg(t, 0));
                continue;
            }
            if let Some(sig) = self.w.cx.signature(t) {
                // The captures decide how a call borrows a closure. This engine does not compute them.
                let by = if self.kind(t) == K::Closure { Terms::ERROR } else { t };
                self.adjusted.push((kids[0], by, false));
                return self.arguments(sig, 1, self.w.cx.s.t.arg(sig, 0), &kids[1..], want);
            }
            let inputs: Vec<T> = kids[1..].iter().map(|_| self.w.cx.var()).collect();
            let all = self.w.tuple(&inputs);
            let goal = self.w.cx.is(k.fn_once, &[t, all]);
            if self.w.cx.can(goal) != Ans::No {
                let by = [k.fn_, k.fn_mut].into_iter().find_map(|of| {
                    let goal = self.w.cx.is(of, &[t, all]);
                    match self.w.cx.can(goal) {
                        Ans::No => None,
                        Ans::Maybe if self.w.cx.unsure(goal) => Some(Terms::ERROR),
                        _ => Some(self.reference(of == k.fn_mut, t)),
                    }
                });
                self.adjust(kids[0], by.unwrap_or(t));
                self.w.cx.goal(goal);
                let output = self.w.cx.assoc(k.fn_output, &[t, all]);
                self.w.cx.run(0);
                return self.arguments(all, 0, output, &kids[1..], want);
            }
            step = self.w.cx.deref(t, false);
        }
        self.lose(&kids[1..]);
        Terms::ERROR
    }

    /// The receiver has this type after its adjustments.
    fn adjust(&mut self, id: Id, by: T) {
        let is_ref = self.w.cx.s.t.kind(by) == K::Ref;
        self.adjusted.push((id, by, is_ref));
        if is_ref && self.def(by) == 1 {
            self.mutable(id, true);
        }
    }

    /// The signature of the method that a call selects.
    fn select(&mut self, on: Id, recv: T, name: &str) -> Option<(D, Vec<T>, T)> {
        self.w.cx.run(0);
        let (name, traits) = (self.w.cx.s.names.find(name)?, self.traits.clone());
        let pick = self.w.method(self.at, recv, name, &traits)?;
        self.adjust(on, pick.this);
        Some((pick.item, pick.args, pick.this))
    }

    fn method_call(&mut self, id: Id, want: Want) -> T {
        let kids = self.live(self.ast().kids(id));
        let recv = self.check(kids[0], Want::Any);
        let Some((item, args, this)) = self.select(kids[0], recv, self.name(kids[1])) else {
            self.w.cx.spoil(recv);
            self.adjusted.push((kids[0], Terms::ERROR, false));
            self.mutable(kids[0], false);
            self.lose(&kids[2..]);
            return Terms::ERROR;
        };
        let all = self.w.args(self.at, item, kids[1], args, true);
        let all = self.w.tuple(&all);
        self.callee.push((id, item, all));
        let sig = self.with(self.w.cx.s.def(item).ty, all);
        self.w.cx.equate(self.w.cx.s.t.arg(sig, 1), this);
        self.w.cx.require(item, all);
        self.arguments(sig, 2, self.w.cx.s.t.arg(sig, 0), &kids[2..], want)
    }

    /// The inputs and the output that some clauses give to a function type.
    fn callable(&mut self, clauses: Vec<T>, this: T) -> Option<(Vec<T>, T)> {
        let k = self.w.cx.k;
        let (mut inputs, mut output) = (None, NO);
        for c in self.w.cx.elaborate(clauses) {
            let c = self.w.cx.deep(c);
            let t = &self.w.cx.s.t;
            let (d, args) = (t.def(c), t.args(c));
            if t.kind(c) == K::Is && [k.fn_, k.fn_mut, k.fn_once].contains(&d) && args[0] == this {
                inputs = inputs.or(Some(args[1]));
            } else if t.kind(c) == K::Gives && d == k.fn_output && args[1] == this {
                (output, inputs) = (args[0], Some(args[2]));
            }
        }
        let inputs = inputs.filter(|i| self.kind(*i) == K::Tuple)?;
        Some((self.args(inputs), output))
    }

    fn closure(&mut self, id: Id, want: Want) -> T {
        let ast = self.ast();
        let (n, kids) = (ast.get(id), ast.kids(id));
        let expected = want.any().map(|t| self.now(t)).and_then(|w| match self.kind(w) {
            K::Var => {
                let goals: Vec<T> = self.w.cx.goals.iter().map(|g| g.clause).collect();
                let goals = goals.into_iter().map(|g| self.w.cx.deep(g)).collect();
                self.callable(goals, w)
            }
            K::Dyn | K::Alias => {
                let bounds = self.w.cx.bounds_of(w).to_vec();
                self.callable(bounds, w)
            }
            K::FnPtr => Some((self.w.cx.s.t.args(w)[1..].to_vec(), self.w.cx.s.t.arg(w, 0))),
            _ => None,
        });
        let params: Vec<Id> = kids[2..]
            .iter()
            .filter(|p| ast.get(**p).kind == N::Param)
            .copied()
            .collect();
        let expected = expected.filter(|(inputs, _)| inputs.len() == params.len());
        let mut parts = vec![NO];
        for (i, &p) in params.iter().enumerate() {
            let own = ast.kid(p, 1);
            let t = if own == NONE {
                self.target(want.part())
            } else {
                self.w.ty(self.at, own)
            };
            if let Some((inputs, _)) = &expected {
                self.w.cx.equate(t, inputs[i]);
            }
            parts.push(t);
        }
        let is_async = n.flags & a::ASYNC != 0;
        let out = if kids[1] == NONE {
            self.target(want.part())
        } else {
            self.w.ty(self.at, kids[1])
        };
        if let Some((_, output)) = expected.filter(|e| e.1 != NO && !is_async) {
            self.w.cx.equate(out, output);
        }
        parts[0] = if is_async {
            self.new_closure(n.lo + 1, true, &[out])
        } else {
            out
        };
        let t = self.new_closure(n.lo, false, &parts);
        let (base, stops) = (self.locals.len(), self.diverges);
        for (&p, t) in params.iter().zip(&parts[1..]) {
            self.top_pattern(ast.kid(p, 0), *t);
        }
        self.inner(out, |b| _ = b.expect(kids[0], out));
        self.locals.truncate(base);
        self.diverges = stops;
        t
    }

    fn new_closure(&mut self, lo: u32, future: bool, parts: &[T]) -> T {
        let sig = self.make(K::FnPtr, &[0], parts);
        let lo = self.w.src.place(self.at.file, lo);
        let number = row(self.w.cx.closures.len());
        let declared = if future { NO } else { sig };
        self.w.cx.closures.push(Closure { sig, declared });
        self.make(K::Closure, &[lo, number], &[])
    }

    /// The body of a closure or an `async` block has its own `return` and loops.
    fn inner(&mut self, out: T, read: impl FnOnce(&mut Self)) {
        let (frames, stops) = (mem::take(&mut self.frames), mem::replace(&mut self.diverges, false));
        self.returns.push(Merge::new(out));
        read(self);
        self.returns.pop();
        (self.frames, self.diverges) = (frames, stops);
    }

    // Statements and patterns.

    fn block(&mut self, id: Id, want: Want) -> T {
        let ast = self.ast();
        let (n, kids) = (ast.get(id), ast.kids(id));
        if n.flags & a::TRY != 0 {
            let to = self.target(want);
            return self.attempt(id, "try", to);
        }
        if n.flags & a::ASYNC != 0 {
            let out = self.var();
            let t = self.new_closure(n.lo, true, &[out]);
            self.inner(out, |b| {
                let got = b.statements(kids, Want::Is(out));
                b.coerce(id, got, out);
            });
            return t;
        }
        if n.b == 0 {
            return self.statements(kids, want);
        }
        let to = self.target(want);
        self.frame(n, Some(Merge::new(to)), false);
        let got = self.statements(kids, want);
        let Some(Frame {
            merge: Some(mut m),
            breaks,
            ..
        }) = self.frames.pop()
        else {
            return got;
        };
        if !(self.diverges && self.number(got) == Some(NEVER)) {
            self.merge(&mut m, id, got);
        }
        self.diverges &= !breaks;
        m.done()
    }

    fn statements(&mut self, kids: &[Id], want: Want) -> T {
        let ast = self.ast();
        let (base, at, traits) = (self.locals.len(), self.at, self.traits.clone());
        if let Some(start) = self.w.src.scope(at, kids) {
            self.at.start = start;
            self.traits = self.w.in_scope(self.at).0;
            // A function or a constant of the block hides an outer local in the whole block.
            for k in self.w.src.items(at.file, kids) {
                let it = ast.item_of(k);
                if matches!(it.form, Form::Fn | Form::Const) {
                    self.locals.push((self.w.src.text(at.file, it.name), NO, NO));
                }
            }
        }
        let mut m = Merge::new(self.target(want));
        let (mut done, doubt) = (false, mem::replace(&mut self.doubt, false));
        let holds = |k: Id| {
            if matches!(ast.get(k).kind, N::StExpr | N::StMac) {
                ast.kid(k, 0)
            } else {
                NONE
            }
        };
        let live = |k: &&Id| self.on(**k) && (holds(**k) == NONE || self.on(holds(**k)));
        let kids: Vec<Id> = kids.iter().filter(live).copied().collect();
        let last = kids.last().copied().unwrap_or(NONE);
        for &k in &kids {
            let (n, x) = (ast.get(k), holds(k));
            if n.kind == N::StLet {
                self.let_statement(ast.kids(k));
            } else if x == NONE {
            } else if self.w.src.ended(at.file, n.hi) || k != last && ast.get(x).kind == N::Mac {
                self.check(x, Want::Any);
            } else if k == last {
                let t = self.check(x, want);
                // An unknown macro with braces can give statements.
                done = n.kind == N::StExpr || x != self.opaque;
                if done {
                    self.merge(&mut m, x, t);
                }
            } else {
                self.expect(x, Terms::UNIT);
            }
        }
        if !done && !self.diverges {
            // `bail!(..);` can leave the function, so the type of the block is not known.
            if last != NONE && holds(last) != NONE && holds(last) == self.opaque {
                m.got = Terms::ERROR;
            } else {
                self.merge(&mut m, last, Terms::UNIT);
                self.hide = self.doubt;
            }
        }
        self.doubt |= doubt;
        self.locals.truncate(base);
        (self.at, self.traits) = (at, traits);
        m.done()
    }

    fn let_statement(&mut self, kids: &[Id]) {
        let before = self.locals.len();
        self.declare(kids[0], kids[1], kids[2], kids[3] == NONE);
        if kids[3] != NONE {
            // The new names are not in scope there.
            let (new, stops) = (self.locals.split_off(before), self.diverges);
            self.expect(kids[3], Terms::prim(NEVER));
            self.diverges = stops;
            self.locals.extend(new);
        }
    }

    /// Whether a pattern has a `ref` binding, and whether one of them is `ref mut`.
    fn refs(ast: &Ast<'_>, id: Id) -> Option<bool> {
        let n = if id == NONE { return None } else { ast.get(id) };
        let own = matches!(n.kind, N::PatIdent | N::PatField) && n.flags & a::REF != 0;
        let below = ast.kids(id).iter().map(|k| Self::refs(ast, *k));
        below.fold(own.then_some(n.flags & a::MUT != 0), Option::max)
    }

    /// Check the value of a pattern. A `ref` binding takes the place itself, so nothing coerces the value.
    fn taken(&mut self, value: Id, refs: Option<bool>, t: T) {
        let Some(mutable) = refs.filter(|_| value != NONE) else {
            self.expect(value, t);
            return;
        };
        let got = self.check(value, Want::Is(t));
        self.w.cx.equate(got, t);
        if mutable {
            self.mutable(value, true);
        }
    }

    /// Bind the names of a pattern. A pattern that takes each value can give the type of an array.
    fn declare(&mut self, pat: Id, ty: Id, value: Id, total: bool) {
        let t = if ty == NONE { self.var() } else { self.w.ty(self.at, ty) };
        self.taken(value, Self::refs(self.ast(), pat), t);
        if total && let Some(len) = self.whole(pat) {
            let open = self.resolved(t);
            if self.kind(open) == K::Var {
                let element = self.var();
                let array = self.make(K::Array, &[], &[element, len]);
                self.w.cx.equate(open, array);
            }
        }
        self.top_pattern(pat, t);
    }

    fn matching(&mut self, kids: &[Id], want: Want) -> T {
        let ast = self.ast();
        let (on, arms) = (self.var(), self.live(&kids[1..]));
        let refs = arms.iter().filter_map(|arm| Self::refs(ast, ast.kid(*arm, 0))).max();
        self.taken(kids[0], refs, on);
        let stops = mem::replace(&mut self.diverges, false);
        let base = self.locals.len();
        let mut names = Vec::new();
        for &arm in &*arms {
            self.top_pattern(ast.kid(arm, 0), on);
            names.push(self.locals.split_off(base));
        }
        let want = self.branch(want);
        let to = if want.only() == Some(Terms::UNIT) {
            self.var()
        } else {
            self.target(want)
        };
        let (mut m, mut all) = (Merge::new(to), true);
        for (&arm, names) in arms.iter().zip(names) {
            let [_, guard, body] = [0, 1, 2].map(|i| ast.kid(arm, i));
            self.locals.extend(names);
            self.expect(guard, Terms::prim(BOOL));
            self.diverges = false;
            let t = self.check(body, want);
            self.merge(&mut m, body, t);
            all &= self.diverges;
            self.locals.truncate(base);
        }
        self.diverges = stops || all;
        m.done()
    }

    fn top_pattern(&mut self, id: Id, t: T) {
        // A nested pattern must not see the bindings of the outer pattern.
        let outer = (!self.bound.is_empty()).then(|| mem::take(&mut self.bound));
        self.pattern(id, t, By::Move);
        self.locals.append(&mut self.bound);
        if let Some(outer) = outer {
            self.bound = outer;
        }
    }

    /// Look through the references of the value.
    fn peel(&mut self, t: T, mut by: By) -> (T, By) {
        let mut t = self.resolved(t);
        while self.kind(t) == K::Ref {
            by = match by {
                _ if self.def(t) == 0 => By::Ref,
                By::Move => By::Mut,
                _ => by,
            };
            t = self.resolved(self.w.cx.s.t.arg(t, 0));
        }
        (
            t,
            if self.kind(t) == K::Error && by != By::Ref {
                By::Lost
            } else {
                by
            },
        )
    }

    fn bind(&mut self, name: &'a str, lo: u32, t: T, by: By, flags: u16) {
        let by = match flags & (a::REF | a::MUT | a::MOVE) {
            0 => by,
            a::REF => By::Ref,
            // `mut` alone moves the value, also behind a reference.
            a::MOVE => By::Move,
            _ => By::Mut,
        };
        let t = match by {
            By::Move => t,
            By::Lost => Terms::ERROR,
            _ => self.reference(by == By::Mut, t),
        };
        self.names.push((lo, t));
        let same = |(n, first, _): &&(&str, u32, T)| *n == name && self.w.src.means(self.at.file, *first, lo);
        match self.bound.iter().find(same).copied() {
            Some((.., old)) => _ = self.w.cx.equate(t, old),
            None => self.bound.push((name, lo, t)),
        }
    }

    fn pattern(&mut self, id: Id, t: T, by: By) {
        if id == NONE {
            return;
        }
        let ast = self.ast();
        let (n, kids) = (ast.get(id), ast.kids(id));
        match n.kind {
            N::PatParen => self.pattern(kids[0], t, by),
            N::PatIdent => {
                if kids[0] == NONE && n.flags & (a::REF | a::MUT | a::MOVE) == 0 && self.unit_pattern(id, t, by) {
                    return;
                }
                self.bind(self.name(id), n.a, t, by, n.flags);
                self.pattern(kids[0], t, by);
            }
            N::PatRef => {
                let t = self.resolved(t);
                let inner = if self.kind(t) == K::Ref {
                    self.w.cx.s.t.arg(t, 0)
                } else if self.w.cx.unknown(t) {
                    let inner = self.var();
                    let r = self.reference(n.flags & a::MUT != 0, inner);
                    self.w.cx.equate(t, r);
                    inner
                } else if by == By::Move {
                    Terms::ERROR
                } else {
                    t
                };
                self.pattern(kids[0], inner, By::Move);
            }
            N::PatTup => {
                let (t, by) = self.peel(t, by);
                if self.w.cx.unknown(t) && !kids.iter().any(|k| ast.get(*k).kind == N::PatRest) {
                    let parts: Vec<T> = kids.iter().map(|_| self.w.cx.var()).collect();
                    let tuple = self.w.tuple(&parts);
                    self.w.cx.equate(t, tuple);
                }
                let t = self.now(t);
                let parts = if self.kind(t) == K::Tuple {
                    self.args(t)
                } else {
                    Vec::new()
                };
                self.spread(kids, &parts, by);
            }
            N::PatTupStruct => {
                let (t, by) = self.peel(t, by);
                let shape = self.shape(kids[0], true).filter(|(adt, _)| self.w.cx.equate(*adt, t));
                let fields = shape.map(|(adt, d)| (adt, self.w.cx.s.items(d).to_vec()));
                let fields = fields
                    .into_iter()
                    .flat_map(|(adt, list)| list.into_iter().map(move |f| (adt, f)));
                let parts: Vec<T> = fields.map(|(adt, f)| self.w.field_ty(adt, f)).collect();
                self.spread(&kids[1..], &parts, by);
            }
            N::PatStruct => {
                let (t, by) = self.peel(t, by);
                let shape = self.shape(kids[0], false).filter(|(adt, _)| self.w.cx.equate(*adt, t));
                for f in self
                    .live(&kids[1..])
                    .iter()
                    .copied()
                    .filter(|f| ast.get(*f).kind == N::PatField)
                {
                    let (field, sub, name) = (ast.get(f), ast.kid(f, 0), self.name(f));
                    let ty = shape.and_then(|(adt, d)| Some(self.w.field_ty(adt, self.w.field_of(d, name)?)));
                    let ty = ty.unwrap_or(Terms::ERROR);
                    if sub == NONE {
                        self.bind(name, field.a, ty, by, field.flags);
                    } else {
                        self.pattern(sub, ty, by);
                    }
                }
            }
            N::PatPath => {
                let (own, item) = self.value(kids[0]);
                self.select_path(id, own, item);
                let constant = item.is_some_and(|(d, _)| matches!(self.w.cx.s.kind(d), Kind::Const | Kind::Static));
                let t = if constant { t } else { self.peel(t, by).0 };
                self.w.cx.equate(own, t);
            }
            N::PatExpr => self.literal_pattern(kids[0], t, by),
            N::PatRange => {
                let (t, _) = self.peel(t, by);
                for &x in kids.iter().filter(|x| **x != NONE) {
                    let own = self.check(x, Want::Is(t));
                    self.w.cx.equate(own, t);
                }
            }
            N::PatSlice => self.slice_pattern(id, t, by),
            N::PatOr => kids.iter().for_each(|k| self.pattern(*k, t, by)),
            _ => {}
        }
    }

    /// Whether a name in a pattern is a constant or a value without fields.
    fn unit_pattern(&mut self, id: Id, t: T, by: By) -> bool {
        let name = self.name(id);
        let (Res::Def(d), 1) = self.w.resolve(self.at, &[name], true) else {
            // A glob import can give a constant or a variant that is not known. Its case tells it from a variable.
            let (src, value) = (self.w.src, true);
            let named = src
                .names(self.at)
                .and_then(|scope| src.krate.named_in(scope, &[name], value));
            return named != Some(Named::Free) && name.starts_with(char::is_uppercase);
        };
        let def = *self.w.cx.s.def(d);
        let unit = matches!(def.kind, Kind::Struct | Kind::Variant) && def.flags & UNIT != 0;
        if !unit && !matches!(def.kind, Kind::Const | Kind::Static) {
            return false;
        }
        let args = self.w.cx.fresh(if def.kind == Kind::Variant { def.parent } else { d });
        let (own, item) = self.item(d, &self.args(args));
        self.select_path(id, own, item);
        let t = if unit { self.peel(t, by).0 } else { t };
        self.w.cx.equate(own, t);
        true
    }

    fn literal_pattern(&mut self, x: Id, t: T, by: By) {
        let ast = self.ast();
        let mut inner = x;
        while ast.get(inner).kind == N::Paren {
            inner = ast.kid(inner, 0);
        }
        let text = ast.text(ast.get(inner).lo, ast.get(inner).hi);
        let is_text = matches!(
            text,
            [b'"', ..] | [b'r', b'"' | b'#', ..] | [b'b' | b'c', b'"' | b'r', ..]
        );
        let mut to = self.resolved(t);
        if is_text {
            // The literal is a reference, so one reference stays.
            while self.kind(to) == K::Ref && self.kind(self.arg(to, 0)) == K::Ref {
                to = self.arg(to, 0);
            }
        } else {
            to = self.peel(t, by).0;
        }
        let own = self.check(x, Want::Is(to));
        if !is_text || text[0] != b'b' {
            self.w.cx.equate(own, to);
        }
    }

    /// The length of the array that a pattern in brackets without `..` takes.
    fn whole(&mut self, id: Id) -> Option<T> {
        let ast = self.ast();
        let rest = |id: Id| id != NONE && ast.get(id).kind == N::PatRest;
        let open = |id: &Id| rest(*id) || ast.get(*id).kind == N::PatIdent && rest(ast.kid(*id, 0));
        let whole = id != NONE && ast.get(id).kind == N::PatSlice && !ast.kids(id).iter().any(open);
        whole.then(|| self.w.cx.s.t.value(ast.kids(id).len() as u128))
    }

    fn slice_pattern(&mut self, id: Id, t: T, by: By) {
        let ast = self.ast();
        let kids = ast.kids(id);
        let (t, by) = self.peel(t, by);
        let kind = self.kind(t);
        let element = if matches!(kind, K::Array | K::Slice) {
            self.w.cx.s.t.arg(t, 0)
        } else {
            Terms::ERROR
        };
        let rest = |id: Id| id != NONE && ast.get(id).kind == N::PatRest;
        if kind == K::Array
            && let Some(len) = self.whole(id)
        {
            self.w.cx.equate(self.arg(t, 1), len);
        }
        for &p in kids.iter().filter(|p| !rest(**p)) {
            let n = ast.get(p);
            if n.kind != N::PatIdent || !rest(ast.kid(p, 0)) {
                self.pattern(p, element, by);
                continue;
            }
            let part = match kind {
                K::Array => {
                    let len = self.w.cx.s.t.number_of(self.arg(t, 1));
                    let len = len.and_then(|len| len.checked_sub(kids.len() as u128 - 1));
                    let len = len.map_or(Terms::ERROR, |len| self.w.cx.s.t.value(len));
                    self.make(K::Array, &[], &[element, len])
                }
                K::Slice => t,
                _ => Terms::ERROR,
            };
            self.bind(self.name(p), n.a, part, by, n.flags);
        }
    }

    /// The patterns of a list with their types. A `..` stands for the types that the others leave.
    fn spread(&mut self, kids: &[Id], parts: &[T], by: By) {
        let rest = kids.iter().position(|k| self.ast().get(*k).kind == N::PatRest);
        for (i, &k) in kids.iter().enumerate().filter(|(i, _)| rest != Some(*i)) {
            let at = if rest.is_some_and(|r| i > r) {
                (parts.len() + i).checked_sub(kids.len())
            } else {
                Some(i)
            };
            let t = at.and_then(|i| parts.get(i)).copied().unwrap_or(Terms::ERROR);
            self.pattern(k, t, by);
        }
    }

    // Macros.

    fn macro_call(&mut self, id: Id, want: Want) -> T {
        let (ast, k) = (self.ast(), self.w.cx.k);
        let n = ast.get(id);
        let path = self.w.src.text(self.at.file, (n.lo, n.b));
        let name = path
            .rsplit("::")
            .next()
            .unwrap_or("")
            .trim()
            .trim_end_matches('!')
            .trim();
        // An expansion writes the operation of the compiler.
        let name = if name.starts_with("k#format_args") {
            "format_args"
        } else {
            name
        };
        let args: &[Id] = if n.flags & a::PARSED != 0 { ast.kids(id) } else { &[] };
        match (name, args) {
            _ if self.w.src.krate.defines_macro(name.as_bytes()) => {
                self.given(args);
                self.unknown_macro(id)
            }
            ("println" | "print" | "eprintln" | "eprint", _) => self.format(args, Terms::UNIT),
            ("panic" | "unreachable" | "todo" | "unimplemented", _) => self.format(args, Terms::prim(NEVER)),
            ("format" | "format_args", _) => {
                let t = self.make(K::Adt, &[if name == "format" { k.string } else { k.arguments }], &[]);
                self.format(args, t)
            }
            ("assert" | "debug_assert", [x, rest @ ..]) => {
                self.expect(*x, Terms::prim(BOOL));
                self.format(rest, Terms::UNIT)
            }
            ("assert_eq" | "assert_ne" | "debug_assert_eq" | "debug_assert_ne", [x, y, rest @ ..]) => {
                let [t, by] = [*x, *y].map(|x| self.check(x, Want::Any));
                self.operator(b"==", *x, t, (*y, Some(by)), false);
                self.format(rest, Terms::UNIT)
            }
            ("write" | "writeln", [x, rest @ ..]) => {
                let t = self.check(*x, Want::Any);
                self.format(rest, t);
                let Some((item, args, _)) = self.select(*x, t, "write_fmt") else {
                    return Terms::ERROR;
                };
                let all = self.w.tuple(&args);
                let sig = self.with(self.w.cx.s.def(item).ty, all);
                self.w.cx.s.t.arg(sig, 0)
            }
            ("vec", _) if !args.is_empty() || ast.text(n.a + 1, n.hi - 1).trim_ascii().is_empty() => {
                let hint = want.only().map(|t| self.now(t)).filter(|t| self.kind(*t) == K::Adt);
                let hint = hint.filter(|t| self.def(*t) == k.vec).map(|t| self.w.cx.s.t.arg(t, 0));
                let mut of = hint.unwrap_or_else(|| self.var());
                if n.flags & a::REST != 0 {
                    self.expect(args[0], of);
                    self.expect(args[1], Terms::prim(USIZE));
                } else {
                    of = self.joined(args, of);
                }
                let global = self.make(K::Adt, &[k.global], &[]);
                self.make(K::Adt, &[k.vec], &[of, global])
            }
            ("matches", [on, pattern, guard @ ..]) => {
                let (t, base) = (self.check(*on, Want::Any), self.locals.len());
                if ast.get(*pattern).kind == N::ArgPat {
                    self.top_pattern(ast.kid(*pattern, 0), t);
                } else {
                    self.lose(&[*pattern]);
                }
                if let [_, guard] = guard {
                    self.expect(*guard, Terms::prim(BOOL));
                }
                self.locals.truncate(base);
                Terms::prim(BOOL)
            }
            ("cfg" | "matches", _) => {
                self.given(args);
                Terms::prim(BOOL)
            }
            ("concat" | "stringify" | "env" | "include_str" | "file" | "module_path", _) => {
                self.reference(false, Terms::prim(STR))
            }
            ("line" | "column", _) => Terms::prim(U32),
            ("dbg", _) if n.flags & a::PARSED != 0 => {
                let parts: Vec<T> = args.iter().map(|x| self.check(*x, Want::Any)).collect();
                if let [t] = parts[..] { t } else { self.w.tuple(&parts) }
            }
            ("try" | "r#try", [x]) => {
                let t = self.check(*x, Want::Any);
                self.question(t)
            }
            ("addr_of" | "addr_of_mut", [x]) => {
                let (t, mutable) = (self.check(*x, Want::Any), name == "addr_of_mut");
                if mutable {
                    self.mutable(*x, true);
                }
                self.make(K::Ptr, &[mutable.into()], &[t])
            }
            _ => {
                self.given(args);
                self.unknown_macro(id)
            }
        }
    }

    /// Check the arguments of a macro with an unknown input. Only a draft needs their types.
    fn given(&mut self, args: &[Id]) {
        if self.at.file as usize == self.w.src.files.len() {
            for x in args {
                self.check(*x, Want::Any);
            }
        }
    }

    /// Check the arguments of a format macro. Its string can name locals. A width or a precision is a `usize`.
    fn format(&mut self, args: &[Id], t: T) -> T {
        let ast = self.ast();
        let named = |x: Id| {
            let n = ast.get(x);
            match (n.kind, ast.kids(x)) {
                (N::Assign, [name, value]) => Some((ast.get(*name).lo, ast.get(*name).hi, *value)),
                (N::FieldInit, [value]) => Some((n.a, n.b, *value)),
                _ => None,
            }
        };
        let mut counts = Vec::new();
        if let [x, rest @ ..] = args
            && let n = ast.get(*x)
            && n.kind == N::Lit
        {
            let form = if n.a == 2 { Literal::RawStr } else { Literal::Str };
            let text = str::from_utf8(ast.text(n.lo, n.hi)).unwrap_or("");
            for p in form.placeholders(text).into_iter().flatten().flatten() {
                for (count, argument) in [(false, Some(p.value)), (true, p.width), (true, p.precision)] {
                    let Some(argument) = argument else { continue };
                    let r = (n.lo + pos(argument.range.start), n.lo + pos(argument.range.end));
                    let name = self.w.src.text(self.at.file, r);
                    let is_it = |x: &Id| named(*x).is_some_and(|(a, b, _)| ast.text(a, b) == name.as_bytes());
                    let at = match argument.position {
                        Position::Next(i) | Position::Index(i) => Some(i),
                        Position::Name(_) => rest.iter().position(is_it),
                    };
                    if let Some(at) = at {
                        counts.extend(count.then_some(at + 1));
                    } else {
                        let t = self.shorthand(name, n.lo);
                        if count {
                            self.w.cx.unify(t, Terms::prim(USIZE));
                        }
                        self.names.push((r.0, t));
                    }
                }
            }
        }
        for (i, &x) in args.iter().enumerate() {
            let x = named(x).map_or(x, |(_, _, value)| value);
            let want = if counts.contains(&i) {
                Want::Is(Terms::prim(USIZE))
            } else {
                Want::Any
            };
            let t = self.check(x, want);
            if let Want::Is(to) = want {
                self.coerce(x, t, to);
            }
        }
        t
    }

    /// The macro can decide the type of each variable that it names, so these types stay unknown.
    fn unknown_macro(&mut self, id: Id) -> T {
        let (n, error) = (self.ast().get(id), Terms::ERROR);
        let text = self.w.src.text(self.at.file, (n.b, n.hi));
        for word in text.split(|c: char| !c.is_alphanumeric() && c != '_') {
            // The caller of a macro can write the argument, so this takes each local of the name.
            for i in 0..self.locals.len() {
                if self.locals[i].0 == word && self.locals[i].2 != NO {
                    self.give(self.locals[i].2);
                }
            }
            if word == "break" {
                for f in &mut self.frames {
                    f.breaks = true;
                    f.merge = f.merge.map(|m| Merge { got: error, ..m });
                }
            }
        }
        // `munge!(let A { b } = c)` can bind each name of the pattern.
        for pattern in text.split("let ").skip(1).filter_map(|rest| rest.split('=').next()) {
            let words = pattern.split(|c: char| !c.is_alphanumeric() && c != '_');
            self.locals.extend(words.map(|word| (word, NO, NO)));
        }
        self.opaque = id;
        error
    }
}

/// The number of bytes of a byte string literal.
fn byte_length(text: &[u8]) -> u128 {
    let quote = |b: &u8| *b == b'"';
    let (first, last) = (text.iter().position(quote), text.iter().rposition(quote));
    let Some(mut rest) = first.zip(last).and_then(|(lo, hi)| text.get(lo + 1..hi)) else {
        return 0;
    };
    if text.get(1) == Some(&b'r') {
        return rest.len() as u128;
    }
    let mut n = 0;
    while let [b, tail @ ..] = rest {
        rest = match (b, tail) {
            // A `\` at the end of a line removes the white space behind it.
            (b'\\', [b'\n' | b'\r', ..]) => {
                rest = tail.trim_ascii_start();
                continue;
            }
            (b'\\', [b'x', _, _, tail @ ..] | [_, tail @ ..]) => tail,
            _ => tail,
        };
        n += 1;
    }
    n
}
