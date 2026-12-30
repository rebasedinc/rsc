//! The trait solver. One loop takes goals from a list, selects the one candidate that can hold, and adds its conditions.
//! A probe runs the same loop on a mark and then undoes it. So there is one algorithm for inference, method lookup and
//! the choice between impls.

use std::rc::Rc;

use crate::store::*;

/// What the solver knows about a goal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Ans {
    Yes,
    Maybe,
    No,
}

impl From<bool> for Ans {
    fn from(yes: bool) -> Self {
        if yes { Self::Yes } else { Self::No }
    }
}

/// What can replace a free variable. `Never` comes from an expression that does not return.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Free {
    Any,
    Never,
    Int,
    Float,
}

#[derive(Clone, Copy, Debug)]
struct Var {
    /// The term that replaces the variable, or `NO`.
    to: T,
    free: Free,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Goal {
    pub(crate) clause: T,
    /// The resolved form of the last attempt. An equal form gives the same answer.
    last: T,
    depth: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    vars: usize,
    log: usize,
    pub(crate) goals: usize,
}

#[derive(Clone, Copy, Debug)]
enum Cand {
    /// A where clause, or a bound of an alias or of a `dyn`.
    Clause(T),
    Impl(D),
    /// The compiler gives the impl. The conditions are clauses.
    Known(T),
    /// The signature of a function, a closure or an `async` block.
    Call(T),
}

enum Sel {
    One(Cand),
    Many,
    No,
}

/// What the language itself gives for a trait and a self type.
enum Given {
    One(Cand),
    /// The impls decide.
    Open,
    /// The language decides this trait alone, and it does not hold.
    No,
}

enum Proj {
    Value(T),
    /// No impl can give the value here, so the alias is a type of its own.
    Rigid,
    Stuck,
}

/// The signature of a closure. An `async` block has no input, and its output is the output of the future.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Closure {
    pub(crate) sig: T,
    /// The signature before inference, or `NO` for an async block. Its input types can still contain variables.
    pub(crate) declared: T,
}

macro_rules! known {
    ($($field:ident = $name:literal),* $(,)?) => {
        /// The definitions that the language itself names.
        #[derive(Clone, Copy, Debug)]
        pub(crate) struct Known { $(pub(crate) $field: D),* }
        impl Known {
            fn new(s: &Store) -> Self {
                Self { $($field: if $name.contains("::") { s.path($name, false) } else { s.known($name) }),* }
            }
        }
    };
}
known! {
    sized = "sized", meta_sized = "meta_sized", pointee_sized = "pointee_sized", copy = "copy", clone = "clone",
    destruct = "destruct", freeze = "freeze", tuple = "tuple_trait", pointee = "pointee_trait",
    fn_once = "fn_once", fn_mut = "fn_mut", fn_ = "fn", fn_output = "fn_once_output",
    async_fn_once = "async_fn_once", async_fn_mut = "async_fn_mut", async_fn = "async_fn",
    future = "future_trait", future_output = "future_output",
    into_future_output = "core::future::IntoFuture::Output",
    deref = "deref", deref_target = "deref_target",
    index = "index", index_output = "core::ops::Index::Output",
    iterator = "core::iter::Iterator", iterator_item = "core::iter::Iterator::Item",
    into_item = "core::iter::IntoIterator::Item",
    try_output = "core::ops::Try::Output", try_residual = "core::ops::Try::Residual",
    try_type = "core::ops::Residual::TryType", from_residual = "core::ops::FromResidual",
    coerce_unsized = "coerce_unsized", unsize = "unsize",
    string = "alloc::string::String", vec = "alloc::vec::Vec", boxed = "owned_box", pin = "pin", cstr = "core::ffi::CStr",
    global = "alloc::alloc::Global", arguments = "core::fmt::Arguments",
    range = "core::ops::Range", range_from = "core::ops::RangeFrom", range_to = "core::ops::RangeTo",
    range_full = "core::ops::RangeFull", range_inclusive = "core::ops::RangeInclusive",
    range_to_inclusive = "core::ops::RangeToInclusive",
    metadata = "core::ptr::Pointee::Metadata",
}

#[derive(Debug)]
pub(crate) struct Cx {
    pub(crate) s: Store,
    pub(crate) k: Known,
    vars: Vec<Var>,
    log: Vec<(u32, Var)>,
    pub(crate) goals: Vec<Goal>,
    /// The where clauses of the current item, with those of the supertraits.
    pub(crate) env: Rc<[T]>,
    /// Whether a parameter can have more traits than `env` says. See [`VAGUE`].
    vague: bool,
    env_id: u32,
    envs: Map<(Rc<[T]>, bool), u32>,
    pub(crate) closures: Vec<Closure>,
    /// The ground goals and aliases with a final answer, for each environment.
    held: Map<u64, Ans>,
    values: Map<u64, T>,
    bounds: Map<T, Rc<[T]>>,
    /// The ground goals in progress, and the lowest one that a cycle reached.
    stack: Vec<T>,
    low: usize,
    /// The goals and aliases with a free part in progress. Each free part is unknown here.
    shapes: Vec<T>,
    /// The bounds in progress.
    level: u32,
    /// The depth of the goal in progress.
    depth: u32,
    /// The function whose body is open, and the variables of its opaque types.
    inside: D,
    open: Vec<(D, T)>,
    /// The selections that the current body can still make.
    fuel: u32,
    /// An impl that is not known can decide a selection.
    pub(crate) unseen: bool,
}

/// The deepest chain of conditions, and the selections of one body. The largest body of 7,700 packages needs 60,000.
const DEPTH: u32 = 48;
const FUEL: u32 = 100_000;

impl Cx {
    pub(crate) fn new(s: Store) -> Self {
        let k = Known::new(&s);
        Self::with(s, k)
    }

    /// An empty solver over definitions that already have their language items.
    pub(crate) fn with(s: Store, k: Known) -> Self {
        let env: Rc<[T]> = Rc::new([]);
        Self {
            k,
            s,
            vars: Vec::new(),
            log: Vec::new(),
            goals: Vec::new(),
            envs: [((env.clone(), false), 0)].into_iter().collect(),
            env,
            vague: false,
            env_id: 0,
            closures: Vec::new(),
            held: Map::default(),
            values: Map::default(),
            bounds: Map::default(),
            stack: Vec::new(),
            low: usize::MAX,
            shapes: Vec::new(),
            level: 0,
            depth: 0,
            inside: NO,
            open: Vec::new(),
            fuel: FUEL,
            unseen: false,
        }
    }

    // Variables.

    pub(crate) fn var(&mut self) -> T {
        self.free(Free::Any)
    }

    pub(crate) fn free(&mut self, free: Free) -> T {
        let n = row(self.vars.len());
        self.vars.push(Var { to: NO, free });
        self.s.t.make(K::Var, &[n], &[])
    }

    /// The term behind a variable.
    pub(crate) fn at(&self, mut t: T) -> T {
        while self.s.t.kind(t) == K::Var {
            match self.vars[self.s.t.def(t) as usize].to {
                NO => break,
                to => t = to,
            }
        }
        t
    }

    pub(crate) fn kind(&self, t: T) -> K {
        self.s.t.kind(self.at(t))
    }

    /// The kind of a free variable.
    pub(crate) fn is_free(&self, t: T) -> Option<Free> {
        let t = self.at(t);
        (self.s.t.kind(t) == K::Var).then(|| self.vars[self.s.t.def(t) as usize].free)
    }

    /// A variable that any type can replace.
    pub(crate) fn unknown(&self, t: T) -> bool {
        matches!(self.is_free(t), Some(Free::Any | Free::Never))
    }

    /// The term behind a variable, after the goals that can decide it.
    pub(crate) fn resolved(&mut self, t: T) -> T {
        if self.unknown(t) {
            self.run(0);
        }
        self.at(t)
    }

    /// The term with each known variable replaced.
    pub(crate) fn deep(&mut self, t: T) -> T {
        self.replace(t, Self::deep, |_, var| var)
    }

    /// The final form: each variable that is still free is not known.
    pub(crate) fn settle(&mut self, t: T) -> T {
        self.replace(t, Self::settle, |_, _| Terms::ERROR)
    }

    fn replace(&mut self, t: T, again: fn(&mut Self, T) -> T, free: fn(&Self, T) -> T) -> T {
        if !self.s.t.has(t, VAR) {
            return t;
        }
        if self.s.t.kind(t) == K::Var {
            let to = self.at(t);
            return if self.s.t.kind(to) == K::Var {
                free(self, to)
            } else {
                again(self, to)
            };
        }
        self.rebuild(t, again)
    }

    fn rebuild(&mut self, t: T, f: fn(&mut Self, T) -> T) -> T {
        let (base, raw, kind) = (self.s.t.begin(), self.s.t.raw(t), self.s.t.kind(t));
        for i in 0..self.s.t.len(t) {
            let w = self.s.t.word(t, i);
            let w = if i < raw { w } else { f(self, w) };
            self.s.t.push(w);
        }
        self.s.t.finish(base, kind)
    }

    pub(crate) fn mark(&self) -> Mark {
        Mark {
            vars: self.vars.len(),
            log: self.log.len(),
            goals: self.goals.len(),
        }
    }

    /// Remove each variable, binding and goal since the mark.
    pub(crate) fn undo(&mut self, m: Mark) {
        while self.log.len() > m.log {
            if let Some((i, old)) = self.log.pop()
                && let Some(var) = self.vars.get_mut(i as usize)
            {
                *var = old;
            }
        }
        self.vars.truncate(m.vars);
        self.goals.truncate(m.goals);
    }

    /// Whether a term names a variable that is newer than the mark.
    pub(crate) fn since(&self, t: T, m: Mark) -> bool {
        self.s.t.has(t, VAR)
            && match self.s.t.kind(t) {
                K::Var => self.s.t.def(t) as usize >= m.vars,
                _ => self.s.t.args(t).iter().any(|a| self.since(*a, m)),
            }
    }

    /// Start a new body.
    pub(crate) fn clear(&mut self) {
        (self.fuel, self.depth, self.low) = (FUEL, 0, usize::MAX);
        self.vars.clear();
        self.log.clear();
        self.goals.clear();
        self.stack.clear();
        self.open.clear();
    }

    /// Drop each final answer, because a definition has changed.
    pub(crate) fn forget(&mut self) {
        self.held.clear();
        self.values.clear();
        self.bounds.clear();
    }

    fn occurs(&self, var: T, t: T) -> bool {
        let t = self.at(t);
        if let Some(closure) = self.closure(t) {
            return self.occurs(var, closure.sig);
        }
        let open = self.s.t.has(t, VAR | CLOSURE) && self.s.t.kind(t) != K::Var;
        t == var || open && self.s.t.args(t).iter().any(|a| self.occurs(var, *a))
    }

    fn set(&mut self, i: usize, new: Var) {
        self.log.push((row(i), self.vars[i]));
        self.vars[i] = new;
    }

    fn bind(&mut self, var: T, to: T) -> bool {
        let i = self.s.t.def(var) as usize;
        let free = self.vars[i].free;
        let ok = match (free, self.s.t.number(to)) {
            _ if self.s.t.kind(to) == K::Error => true,
            (Free::Int, Some(I8..=USIZE)) | (Free::Float, Some(F16..=F128)) => true,
            (Free::Int | Free::Float, _) => false,
            _ => !self.occurs(var, to),
        };
        if ok {
            self.set(i, Var { to, free });
        }
        ok
    }

    /// The rest of a type is not known, so each free variable in it stays unknown.
    pub(crate) fn spoil(&mut self, t: T) {
        let t = self.at(t);
        if self.s.t.kind(t) == K::Var {
            self.bind(t, Terms::ERROR);
        } else if self.s.t.has(t, VAR) {
            for i in 0..self.s.t.args(t).len() {
                self.spoil(self.s.t.arg(t, i));
            }
        }
    }

    /// An expression that does not return gave this variable.
    pub(crate) fn diverge(&mut self, t: T) {
        let i = self.s.t.def(t) as usize;
        if self.vars[i].free == Free::Any {
            let to = self.vars[i].to;
            self.set(i, Var { to, free: Free::Never });
        }
    }

    /// Give each variable that nothing decides its default type.
    pub(crate) fn fallback(&mut self) {
        for var in self.vars.iter_mut().filter(|v| v.to == NO) {
            match var.free {
                Free::Int => var.to = Terms::prim(I32),
                Free::Float => var.to = Terms::prim(F64),
                Free::Never => var.to = Terms::prim(NEVER),
                Free::Any => {}
            }
        }
    }

    /// Replace the opaque types of a function by variables, because its body gives their values.
    pub(crate) fn reveal(&mut self, t: T, of: D) -> T {
        self.inside = of;
        self.open.clear();
        self.reveal_all(t)
    }

    fn reveal_all(&mut self, t: T) -> T {
        if !self.s.t.has(t, ALIAS) {
            return t;
        }
        let d = self.s.t.def(t);
        if self.s.t.kind(t) != K::Alias || self.s.kind(d) != Kind::Opaque || self.s.def(d).parent != self.inside {
            return self.rebuild(t, Self::reveal_all);
        }
        if let Some((_, v)) = self.open.iter().find(|(d2, _)| *d2 == d) {
            return *v;
        }
        let v = self.var();
        self.open.push((d, v));
        let bounds = self.s.def(d).bounds;
        for i in 0..self.s.list(bounds).len() {
            let c = self.s.t.subst(self.s.list(bounds)[i], t);
            let c = self.reveal_all(c);
            let c = self.normal(c);
            self.goal(c);
        }
        v
    }

    /// Make two terms equal. After a `false`, a part can be bound, so the caller holds a mark.
    pub(crate) fn unify(&mut self, a: T, b: T) -> bool {
        let (a, b) = (self.at(a), self.at(b));
        if a == b {
            return true;
        }
        match (self.s.t.kind(a), self.s.t.kind(b)) {
            (K::Error, _) => {
                self.spoil(b);
                true
            }
            (_, K::Error) => {
                self.spoil(a);
                true
            }
            (K::Var, K::Var) => {
                let [i, j] = [a, b].map(|v| self.s.t.def(v) as usize);
                let (x, y) = (self.vars[i].free, self.vars[j].free);
                let (from, to, term, free) = match (x, y) {
                    (Free::Int, Free::Float) | (Free::Float, Free::Int) => return false,
                    (Free::Int | Free::Float, _) => (j, i, a, x),
                    (_, Free::Int | Free::Float) => (i, j, b, y),
                    _ => (i, j, b, if x == Free::Never { x } else { y }),
                };
                self.set(
                    from,
                    Var {
                        to: term,
                        free: self.vars[from].free,
                    },
                );
                if self.vars[to].free != free {
                    self.set(to, Var { to: NO, free });
                }
                true
            }
            (K::Var, _) => self.bind(a, b),
            (_, K::Var) => self.bind(b, a),
            _ => {
                self.same_head(a, b)
                    && (0..self.s.t.args(a).len()).all(|i| self.unify(self.s.t.arg(a, i), self.s.t.arg(b, i)))
            }
        }
    }

    /// Whether two terms differ at most in their terms.
    fn same_head(&self, a: T, b: T) -> bool {
        let t = &self.s.t;
        t.kind(a) == t.kind(b) && t.len(a) == t.len(b) && (0..t.raw(a)).all(|i| t.word(a, i) == t.word(b, i))
    }

    /// As `unify`, but a failure binds nothing.
    pub(crate) fn equate(&mut self, a: T, b: T) -> bool {
        self.attempt(|cx| cx.unify(a, b))
    }

    /// Whether two terms can be equal, without a trace.
    fn matches(&mut self, a: T, b: T) -> bool {
        let m = self.mark();
        let ok = self.unify(a, b);
        self.undo(m);
        ok
    }

    /// Keep a change that holds, and undo another one.
    pub(crate) fn attempt(&mut self, f: impl FnOnce(&mut Self) -> bool) -> bool {
        let m = self.mark();
        let ok = f(self);
        if !ok {
            self.undo(m);
        }
        ok
    }

    // Definitions.

    /// New variables for the generic parameters of a definition and its parents, as a tuple.
    pub(crate) fn fresh(&mut self, d: D) -> T {
        self.tuple(self.s.arity(d), |cx, _| cx.var())
    }

    fn tuple(&mut self, count: usize, mut part: impl FnMut(&mut Self, usize) -> T) -> T {
        let base = self.s.t.begin();
        for i in 0..count {
            let t = part(self, i);
            self.s.t.push(t);
        }
        self.s.t.finish(base, K::Tuple)
    }

    /// The parameters of a definition as its own arguments.
    pub(crate) fn own_args(&mut self, d: D) -> Vec<T> {
        let mut chain = vec![d];
        while let Some(up) = chain.last().map(|d| self.s.def(*d)).filter(|def| def.before > 0) {
            chain.push(up.parent);
        }
        let mut out = Vec::new();
        for d in chain.into_iter().rev() {
            let l = self.s.def(d).generics;
            for i in (0..self.s.list(l).len()).step_by(3) {
                let raw = [row(out.len()), self.s.list(l)[i]];
                out.push(self.s.t.make(K::Param, &raw, &[]));
            }
        }
        out
    }

    /// The holder of an item whose generic parameters the item also has. [`NO`] has none.
    pub(crate) fn holder(&self, d: D) -> D {
        let up = if d == NO { NO } else { self.s.def(d).parent };
        let own = up != NO && matches!(self.s.kind(up), Kind::Trait | Kind::Impl | Kind::Enum);
        if own { up } else { NO }
    }

    /// Each where clause of a definition and its holder.
    fn conditions(&mut self, d: D, own: bool) -> Vec<T> {
        let (mut out, mut at) = (Vec::new(), d);
        while at != NO {
            out.extend(self.s.list(self.s.def(at).clauses));
            if self.s.kind(at) == Kind::Trait && (own || at != d) {
                let args = self.own_args(at);
                out.push(self.is(at, &args));
            }
            at = self.holder(at);
        }
        out
    }

    /// Add the clauses of the supertraits.
    pub(crate) fn elaborate(&mut self, mut out: Vec<T>) -> Vec<T> {
        let (first, mut i) = (out.len(), 0);
        while let Some(&c) = out.get(i) {
            i += 1;
            if self.s.t.kind(c) == K::Is {
                let l = self.s.def(self.s.t.def(c)).bounds;
                for j in 0..self.s.list(l).len() {
                    let up = self.s.t.subst(self.s.list(l)[j], c);
                    let same = self.this_of(up) == self.s.t.arg(c, 0);
                    // `trait A { type X: A }` gives a longer type in each step, so only the first clauses do it.
                    if (same || i <= first) && !out.contains(&up) {
                        out.push(up);
                    }
                }
            }
        }
        out
    }

    /// The self type of a clause.
    pub(crate) fn this_of(&self, clause: T) -> T {
        let gives = self.s.t.kind(clause) == K::Gives;
        self.s.t.arg(clause, gives.into())
    }

    /// The where clauses of an item, as they are written.
    pub(crate) fn scope(&mut self, d: D) -> Rc<[T]> {
        let list = self.conditions(d, true);
        self.elaborate(list).into()
    }

    /// Use the where clauses of an item.
    pub(crate) fn enter(&mut self, d: D) {
        let list = self.scope(d);
        let mut holders = std::iter::successors(Some(d), |d| Some(self.holder(*d))).take_while(|d| *d != NO);
        let bound = |c: &T| self.s.t.kind(*c) == K::Is && self.s.flag(self.s.t.def(*c), VAGUE);
        self.vague = holders.any(|d| self.s.flag(d, VAGUE)) || list.iter().any(bound);
        self.set_env(list.clone());
        let all: Vec<T> = list.iter().map(|c| self.normal(*c)).collect();
        // A clause without a parameter says nothing that the impls do not say, and it hides their values.
        let all = all.into_iter().filter(|c| self.s.t.has(*c, PARAM)).collect();
        self.set_env(all);
    }

    fn set_env(&mut self, list: Rc<[T]>) {
        let next = row(self.envs.len());
        self.env_id = *self.envs.entry((list.clone(), self.vague)).or_insert(next);
        self.env = list;
    }

    /// The clauses that hold for an alias, a `dyn` or a parameter, with those of the supertraits.
    pub(crate) fn bounds_of(&mut self, t: T) -> Rc<[T]> {
        match self.s.t.kind(t) {
            K::Param => return self.env.clone(),
            K::Alias | K::Dyn => {}
            _ => return Rc::new([]),
        }
        let ground = !self.s.t.has(t, PARAM | VAR);
        if ground && let Some(list) = self.bounds.get(&t) {
            return list.clone();
        }
        let list = if self.s.t.kind(t) == K::Dyn {
            (0..self.s.t.args(t).len())
                .map(|i| self.s.t.this_is(self.s.t.arg(t, i), t))
                .collect()
        } else {
            let bounds = self.s.def(self.s.t.def(t)).bounds;
            (0..self.s.list(bounds).len())
                .map(|i| self.s.t.subst(self.s.list(bounds)[i], t))
                .collect()
        };
        let list = self.elaborate(list);
        // The bounds of a type can name larger types that have the same bounds.
        if self.level > 3 {
            return list.into();
        }
        self.level += 1;
        let list: Rc<[T]> = list.into_iter().map(|c| self.normal(c)).collect();
        self.level -= 1;
        if ground && self.level == 0 {
            self.bounds.insert(t, list.clone());
        }
        list
    }

    // Goals.

    pub(crate) fn goal(&mut self, clause: T) {
        let k = &self.k;
        let always = [k.meta_sized, k.pointee_sized, k.destruct, k.freeze];
        if !always.contains(&self.s.t.def(clause)) {
            self.goals.push(Goal {
                clause,
                last: NO,
                depth: self.depth + 1,
            });
        }
    }

    pub(crate) fn is(&mut self, of: D, args: &[T]) -> T {
        self.s.t.make(K::Is, &[of], args)
    }

    /// The where clauses of a definition with these arguments become goals.
    pub(crate) fn require(&mut self, d: D, args: T) {
        for c in self.conditions(d, false) {
            let c = self.s.t.subst(c, args);
            let c = self.normal(c);
            self.goal(c);
        }
    }

    /// Solve the goals from `base` as far as possible. A failure in a probe ends it.
    pub(crate) fn run(&mut self, base: usize) -> Ans {
        let (mut failed, probe) = (false, base > 0 || !self.stack.is_empty());
        loop {
            // The goals below `kept` stay open. The goals from there to `next` are done.
            let (mut kept, mut next) = (base, base);
            while let Some(&goal) = self.goals.get(next) {
                next += 1;
                let now = self.deep(goal.clause);
                if now != goal.last {
                    let up = std::mem::replace(&mut self.depth, goal.depth);
                    let ans = self.step(now);
                    self.depth = up;
                    match ans {
                        Ans::Maybe => {}
                        Ans::No if probe => return Ans::No,
                        ans => {
                            failed |= ans == Ans::No;
                            continue;
                        }
                    }
                }
                self.goals[kept] = Goal { last: now, ..goal };
                kept += 1;
            }
            self.goals.truncate(kept);
            if kept == next {
                break;
            }
        }
        match self.goals.len() > base {
            _ if failed => Ans::No,
            true => Ans::Maybe,
            false => Ans::Yes,
        }
    }

    /// Whether a change can hold, without a trace.
    pub(crate) fn probe(&mut self, f: impl FnOnce(&mut Self) -> bool) -> Ans {
        let m = self.mark();
        // A mark of the stack tells `run` that this is a probe.
        let ans = if f(self) {
            self.stack.push(NO);
            let ans = self.run(m.goals);
            self.stack.pop();
            ans
        } else {
            Ans::No
        };
        self.undo(m);
        ans
    }

    /// Whether a clause can hold.
    pub(crate) fn can(&mut self, clause: T) -> Ans {
        self.probe(|cx| {
            cx.goal(clause);
            true
        })
    }

    fn step(&mut self, goal: T) -> Ans {
        if !self.goes_on() {
            return Ans::Maybe;
        }
        let gives = self.s.t.kind(goal) == K::Gives;
        if self.s.t.has(goal, ERROR) {
            // An unknown part can be each type, but the other parts still have to fit.
            let this = self.at(self.this_of(goal));
            if self.unknown(this) {
                return Ans::Maybe;
            }
            if !gives {
                if self.s.t.kind(this) == K::Error {
                    self.spoil(goal);
                    return Ans::Yes;
                }
                return match self.select_open(goal) {
                    Sel::No => Ans::No,
                    Sel::Many if self.s.t.has(goal, VAR) => Ans::Maybe,
                    Sel::Many => Ans::Yes,
                    Sel::One(c) => self.apply(goal, c).is_some().into(),
                };
            }
        }
        if gives {
            let alias = self.s.t.with_args(K::Alias, &[self.s.t.def(goal)], goal, 1..);
            let value = match self.project(alias) {
                Proj::Stuck => return Ans::Maybe,
                Proj::Value(v) => v,
                Proj::Rigid => alias,
            };
            return self.unify(self.s.t.arg(goal, 0), value).into();
        }
        if !self.is_open(goal) {
            return self.holds(goal);
        }
        match self.select_open(goal) {
            Sel::No => Ans::No,
            Sel::Many => Ans::Maybe,
            Sel::One(c) => self.apply(goal, c).is_some().into(),
        }
    }

    /// Whether the body can still make a selection. A chain of conditions that is too deep has no end, and the compiler
    /// rejects it.
    fn goes_on(&mut self) -> bool {
        if self.depth > DEPTH {
            self.fuel = 0;
        }
        self.fuel > 0
    }

    /// Select a candidate for a goal with a free part. The same goal below itself stays open, as in the compiler.
    fn select_open(&mut self, goal: T) -> Sel {
        let shape = self.settle(goal);
        if self.shapes.contains(&shape) {
            return Sel::Many;
        }
        self.shapes.push(shape);
        let found = self.select(goal);
        self.shapes.pop();
        found
    }

    /// Whether a term has a free variable, also in the signature of a closure.
    fn is_open(&mut self, t: T) -> bool {
        if !self.s.t.has(t, CLOSURE) {
            return self.s.t.has(t, VAR);
        }
        if let Some(closure) = self.closure(t) {
            let sig = self.deep(closure.sig);
            return self.is_open(sig);
        }
        (0..self.s.t.args(t).len()).any(|i| self.is_open(self.s.t.arg(t, i)))
    }

    /// The answer for a goal without variables.
    fn holds(&mut self, goal: T) -> Ans {
        let key = pair(self.env_id, goal);
        if let Some(ans) = self.held.get(&key) {
            return *ans;
        }
        if let Some(i) = self.stack.iter().position(|g| *g == goal) {
            self.low = self.low.min(i);
            let of = self.s.t.def(goal);
            return (self.s.flag(of, AUTO) || of == self.k.sized).into();
        }
        let place = self.stack.len();
        self.stack.push(goal);
        let m = self.mark();
        let ans = match self.select(goal) {
            Sel::No => Ans::No,
            Sel::Many => Ans::Maybe,
            Sel::One(c) => match self.apply(goal, c) {
                None => Ans::No,
                Some(_) => self.run(m.goals),
            },
        };
        self.undo(m);
        self.stack.pop();
        if self.low >= place {
            self.low = usize::MAX;
            // A limit is not an answer.
            if ans != Ans::Maybe {
                self.held.insert(key, ans);
            }
        }
        ans
    }

    /// Whether the head of an impl can match. Parameters and aliases of the impl match each term. An unknown part of the
    /// head stands for no definition from `end` on.
    fn can_match(&self, head: T, t: T, end: D) -> bool {
        let (t, terms) = (self.at(t), &self.s.t);
        match (terms.kind(head), terms.kind(t)) {
            _ if head == t => true,
            (K::Error, K::Adt) => terms.def(t) < end,
            (K::Param | K::Alias | K::Error, _) | (_, K::Error) => true,
            (_, K::Var) => match self.vars[terms.def(t) as usize].free {
                Free::Int => matches!(terms.number(head), Some(I8..=USIZE)),
                Free::Float => matches!(terms.number(head), Some(F16..=F128)),
                _ => true,
            },
            _ => self.same_head(head, t) && self.all_fit(head, t, end),
        }
    }

    fn all_fit(&self, head: T, t: T, end: D) -> bool {
        let mut parts = self.s.t.args(head).iter().zip(self.s.t.args(t));
        parts.all(|(a, b)| self.can_match(*a, *b, end))
    }

    /// The impls whose head can match a goal, and whether part of the head is unknown.
    fn impls(&self, goal: T) -> impl Iterator<Item = (D, bool)> {
        let (of, this) = (self.s.t.def(goal), self.at(self.s.t.arg(goal, 0)));
        let keys = match self.is_free(this) {
            Some(Free::Int) => I8..USIZE + 1,
            Some(_) => F16..F128 + 1,
            None => match self.s.key(this) {
                NO => 0..0,
                key => key..key + 1,
            },
        };
        let all = keys.chain([NO]).flat_map(move |key| self.s.impls(of, key));
        all.filter_map(move |d| {
            let head = self.s.def(d).of;
            if !self.s.t.has(head, ERROR) {
                return self.all_fit(head, goal, NO).then_some((d, false));
            }
            // The orphan rule: an impl of a foreign trait names a type of its own crate.
            let (first, end) = self.s.krate(d);
            let mut parts = self.s.t.args(head).iter().zip(self.s.t.args(goal));
            let own = |(a, b): (&T, &T)| self.is_from(if *a == Terms::ERROR { *b } else { *a }, first, end);
            ((of >= first || parts.any(own)) && self.all_fit(head, goal, end)).then_some((d, true))
        })
    }

    /// Whether a type can belong to the crate with these definitions, also behind a pointer that the orphan rule ignores.
    fn is_from(&self, t: T, first: D, end: D) -> bool {
        let (t, terms) = (self.at(t), &self.s.t);
        match terms.kind(t) {
            K::Var | K::Error => true,
            K::Adt if ![self.k.boxed, self.k.pin].contains(&terms.def(t)) => (first..end).contains(&terms.def(t)),
            K::Ref | K::Adt => self.is_from(terms.arg(t, 0), first, end),
            K::Dyn => terms.args(t).iter().any(|c| (first..end).contains(&terms.def(*c))),
            _ => false,
        }
    }

    /// Whether an impl that is not known, or one with an unknown part, can decide a goal.
    pub(crate) fn unsure(&mut self, mut goal: T) -> bool {
        if self.s.t.kind(goal) == K::Gives {
            let parent = self.s.def(self.s.t.def(goal)).parent;
            goal = self.s.t.with_args(K::Is, &[parent], goal, 1..);
        }
        self.is_more(goal) || self.impls(goal).any(|(_, dark)| dark)
    }

    /// Whether a macro or the crate of an unknown type can give the trait or the self type of a goal more impls, or an
    /// unknown bound says that the goal holds.
    fn is_more(&self, goal: T) -> bool {
        let has = |t: T, flag: u32| self.s.flag(self.s.t.def(t), flag);
        let mut this = self.at(self.s.t.arg(goal, 0));
        while self.s.t.kind(this) == K::Ref {
            this = self.at(self.s.t.arg(this, 0));
        }
        has(goal, OPEN)
            || match self.s.t.kind(this) {
                K::Adt => has(this, OPEN),
                K::Param => self.vague,
                K::Alias => self.vague || has(this, VAGUE),
                K::Dyn => self
                    .s
                    .t
                    .args(this)
                    .iter()
                    .any(|c| self.s.t.kind(*c) == K::Is && has(*c, VAGUE)),
                kind => kind == K::Error,
            }
    }

    /// The signature behind a type that a call can use directly.
    pub(crate) fn signature(&mut self, t: T) -> Option<T> {
        let t = self.at(t);
        match self.s.t.kind(t) {
            K::FnPtr => Some(t),
            K::Closure => self.closure(t).filter(|c| c.declared != NO).map(|c| c.sig),
            K::FnDef => {
                let sig = self.declared(self.s.t.def(t));
                let sig = if sig == NO { return None } else { self.s.t.subst(sig, t) };
                Some(self.normal(sig))
            }
            _ => None,
        }
    }

    /// The signature of a closure or an `async` block.
    pub(crate) fn closure(&self, t: T) -> Option<Closure> {
        let is = self.s.t.kind(t) == K::Closure;
        is.then(|| self.closures.get(self.s.t.word(t, 1) as usize).copied())?
    }

    /// The type of a struct or of the enum of a variant, with its own parameters.
    pub(crate) fn adt_of(&mut self, d: D) -> T {
        let of = if self.s.kind(d) == Kind::Variant {
            self.s.def(d).parent
        } else {
            d
        };
        let args = self.own_args(of);
        self.s.t.make(K::Adt, &[of], &args)
    }

    /// The signature of a function or a constructor with its own parameters, or [`NO`].
    pub(crate) fn declared(&mut self, d: D) -> T {
        if self.s.kind(d) == Kind::Fn {
            return self.s.def(d).ty;
        }
        let mut parts = vec![self.adt_of(d)];
        parts.extend(self.s.items(d).iter().map(|f| self.s.def(*f).ty));
        if parts.contains(&NO) {
            NO
        } else {
            self.s.t.make(K::FnPtr, &[0], &parts)
        }
    }

    /// The last field of a struct decides whether the struct has a size. The result is its type for a struct whose last
    /// field can have no size.
    pub(crate) fn tail(&mut self, t: T) -> Option<T> {
        if self.s.t.kind(t) != K::Adt || self.s.kind(self.s.t.def(t)) != Kind::Struct {
            return None;
        }
        let last = self.s.def(*self.s.items(self.s.t.def(t)).last()?).ty;
        let open = [K::Param, K::Slice, K::Dyn, K::Adt, K::Prim, K::Alias];
        if last == NO || !open.contains(&self.s.t.kind(last)) {
            return None;
        }
        let last = self.s.t.subst(last, t);
        Some(self.normal(last))
    }

    fn given(&mut self, of: D, this: T) -> Given {
        let k = self.k;
        let kind = self.s.t.kind(this);
        let known = Given::One(Cand::Known(Terms::UNIT));
        let call = |sig: Option<T>| sig.map_or(Given::Open, |sig| Given::One(Cand::Call(sig)));
        if of == k.sized {
            let part = match kind {
                K::Slice | K::Dyn => return Given::No,
                K::Prim if self.s.t.number(this) == Some(STR) => return Given::No,
                K::Param | K::Alias => return Given::Open,
                K::Tuple => self.s.t.args(this).last().copied(),
                _ => self.tail(this),
            };
            return part.map_or(known, |part| {
                Given::One(Cand::Known(self.tuple(1, |cx, _| cx.is(of, &[part]))))
            });
        }
        if of == k.copy || of == k.clone {
            return match kind {
                K::Tuple => {
                    let parts = self.tuple(self.s.t.args(this).len(), |cx, i| cx.is(of, &[cx.s.t.arg(this, i)]));
                    Given::One(Cand::Known(parts))
                }
                K::Closure | K::FnDef | K::FnPtr => known,
                K::Ref if self.s.t.def(this) == 1 => Given::No,
                _ => Given::Open,
            };
        }
        if self.calls(of) {
            return call(self.signature(this));
        }
        if of == k.future {
            return call(self.closure(this).filter(|c| c.declared == NO).map(|c| c.sig));
        }
        if of == k.tuple {
            return if kind == K::Tuple { known } else { Given::No };
        }
        if of == k.pointee || self.s.flag(of, AUTO) && kind != K::Param {
            return known;
        }
        Given::Open
    }

    /// Whether a trait is one of `Fn`, `FnMut`, `FnOnce` and their `async` forms.
    fn calls(&self, of: D) -> bool {
        let k = &self.k;
        [k.fn_, k.fn_mut, k.fn_once].contains(&of) || self.calls_async(of)
    }

    pub(crate) fn calls_async(&self, of: D) -> bool {
        let k = &self.k;
        [k.async_fn, k.async_fn_mut, k.async_fn_once].contains(&of)
    }

    /// A where clause takes precedence over the bounds of the type.
    fn clauses(&mut self, this: T, environment: bool) -> [Option<Rc<[T]>>; 2] {
        let env = environment.then(|| self.env.clone());
        let bounds = match self.s.t.kind(this) {
            K::Alias | K::Dyn => Some(self.bounds_of(this)),
            _ => None,
        };
        [env, bounds]
    }

    fn select(&mut self, goal: T) -> Sel {
        self.fuel = self.fuel.saturating_sub(1);
        let of = self.s.t.def(goal);
        let this = self.at(self.s.t.arg(goal, 0));
        if self.unknown(this) {
            return Sel::Many;
        }
        let open = self.s.t.has(goal, VAR | ERROR);
        // For `Sized` the rule of the language wins: `i32: Default` says nothing about an open integer.
        let environment = of != self.k.sized || matches!(self.s.t.kind(this), K::Param | K::Alias);
        for list in self.clauses(this, environment).into_iter().flatten() {
            let mut found = Sel::No;
            for &c in list.iter() {
                if self.s.t.def(c) == of && self.s.t.kind(c) == K::Is && self.matches(c, goal) {
                    if !open {
                        return Sel::One(Cand::Clause(c));
                    }
                    found = match found {
                        Sel::No => Sel::One(Cand::Clause(c)),
                        _ => Sel::Many,
                    };
                }
            }
            if !matches!(found, Sel::No) {
                return found;
            }
        }
        match self.given(of, this) {
            Given::No => return Sel::No,
            Given::One(c) => return Sel::One(c),
            Given::Open => {}
        }
        let mut found = Vec::new();
        let mut dark = false;
        for (d, unknown) in self.impls(goal) {
            if unknown {
                dark = true;
            } else {
                found.push(Cand::Impl(d));
            }
        }
        if found.iter().all(|c| matches!(self.one(*c), Sel::No)) {
            found.clear();
        }
        if (found.is_empty() || open) && (dark || self.is_more(goal)) {
            self.unseen |= !found
                .iter()
                .any(|c| self.probe(|cx| cx.apply(goal, *c).is_some()) != Ans::No);
            return Sel::Many;
        }
        if found.len() > 1 {
            // Keep the impls whose conditions can hold.
            let mut left = 0;
            for i in 0..found.len() {
                let c = found[i];
                match self.probe(|cx| cx.apply(goal, c).is_some()) {
                    Ans::No => continue,
                    Ans::Yes if !open => return self.one(c),
                    _ => found[left] = c,
                }
                left += 1;
                if left > 1 && open {
                    return Sel::Many;
                }
            }
            found.truncate(left);
        }
        match found[..] {
            [] => Sel::No,
            [c] => self.one(c),
            _ => Sel::Many,
        }
    }

    fn one(&self, c: Cand) -> Sel {
        match c {
            Cand::Impl(d) if self.s.flag(d, NEGATIVE) => Sel::No,
            _ => Sel::One(c),
        }
    }

    /// Use a candidate: bind the variables of the goal and add the conditions. Returns the arguments of an impl.
    fn apply(&mut self, goal: T, c: Cand) -> Option<T> {
        match c {
            Cand::Clause(c) => self.unify(c, goal).then_some(c),
            Cand::Known(list) => {
                for i in 0..self.s.t.len(list) {
                    self.goal(self.s.t.arg(list, i));
                }
                Some(list)
            }
            Cand::Call(sig) => {
                let of = self.s.t.def(goal);
                if of == self.k.future {
                    return Some(sig);
                }
                let inputs = self.s.t.with_args(K::Tuple, &[], sig, 1..);
                if self.calls_async(of) {
                    let output = self.s.t.arg(sig, 0);
                    let c = self.is(self.k.future, &[output]);
                    self.goal(c);
                }
                self.unify(self.s.t.arg(goal, 1), inputs).then_some(sig)
            }
            Cand::Impl(d) => {
                let args = self.fresh(d);
                let head = self.s.t.subst(self.s.def(d).of, args);
                let head = self.normal(head);
                if !self.unify(head, goal) {
                    return None;
                }
                self.require(d, args);
                Some(args)
            }
        }
    }

    // Aliases.

    /// Replace each alias by its value. An alias that waits for a variable becomes a variable with a goal.
    pub(crate) fn normal(&mut self, t: T) -> T {
        if !self.s.t.has(t, ALIAS) {
            return t;
        }
        let t = self.rebuild(t, Self::normal);
        if self.s.t.kind(t) != K::Alias {
            return t;
        }
        let d = self.s.t.def(t);
        if let Some(&(_, v)) = self.open.iter().find(|(open, _)| *open == d) {
            // A function that calls itself gets the type that its body gives, for these arguments.
            let own = self.own_args(d);
            return if self.s.t.args(t) == own { v } else { Terms::ERROR };
        }
        match self.project(t) {
            Proj::Value(v) => v,
            Proj::Rigid => t,
            Proj::Stuck => {
                let v = self.var();
                let c = self.s.t.with_args(K::Gives, &[self.s.t.def(t), v], t, ..);
                self.goal(c);
                v
            }
        }
    }

    /// The value of an alias whose arguments are normal.
    fn project(&mut self, alias: T) -> Proj {
        let alias = self.deep(alias);
        let item = self.s.t.def(alias);
        let def = *self.s.def(item);
        let holder = if def.kind == Kind::Opaque {
            self.s.def(def.parent).parent
        } else {
            def.parent
        };
        let in_trait = holder != NO && self.s.kind(holder) == Kind::Trait;
        if def.kind != Kind::Type && !(def.kind == Kind::Opaque && in_trait) {
            return Proj::Rigid;
        }
        let error = self.s.t.has(alias, ERROR);
        if in_trait && error && self.kind(self.s.t.arg(alias, 0)) == K::Error {
            self.spoil(alias);
            return Proj::Value(Terms::ERROR);
        }
        let open = error || self.is_open(alias);
        let key = pair(self.env_id, alias);
        if !open && let Some(v) = self.values.get(&key) {
            return if *v == alias { Proj::Rigid } else { Proj::Value(*v) };
        }
        // Wrong code can have an alias without an end.
        let shape = if open { self.settle(alias) } else { alias };
        if !self.goes_on() || if open { &self.shapes } else { &self.stack }.contains(&shape) {
            return match (in_trait, open) {
                (true, true) => Proj::Stuck,
                (true, false) if self.stack.contains(&alias) => Proj::Rigid,
                _ => Proj::Value(Terms::ERROR),
            };
        }
        self.depth += 1;
        self.fuel -= 1;
        let found = if open {
            self.shapes.push(shape);
            let found = self.value(alias, item, in_trait);
            self.shapes.pop();
            if error && matches!(found, Proj::Stuck) {
                // The unknown part can decide the value.
                self.spoil(alias);
                Proj::Value(Terms::ERROR)
            } else {
                found
            }
        } else {
            self.stack.push(alias);
            let m = self.mark();
            let mut found = self.value(alias, item, in_trait);
            if let Proj::Value(v) = found {
                // A condition that does not hold means that an impl is missing here, so the value is not known.
                let lost = self.run(m.goals) == Ans::No;
                let v = self.deep(v);
                found = Proj::Value(if lost || self.since(v, m) { Terms::ERROR } else { v });
            }
            self.undo(m);
            self.stack.pop();
            let v = match found {
                Proj::Value(v) => Some(v),
                Proj::Rigid => Some(alias),
                Proj::Stuck => None,
            };
            self.values.extend(v.map(|v| (key, v)));
            if v.is_some() { found } else { Proj::Value(Terms::ERROR) }
        };
        self.depth -= 1;
        found
    }

    fn value(&mut self, alias: T, item: D, in_trait: bool) -> Proj {
        if !in_trait {
            // A type alias, or an associated type of an inherent impl.
            let ty = self.s.def(item).ty;
            let value = if ty == NO {
                Terms::ERROR
            } else {
                self.s.t.subst(ty, alias)
            };
            return Proj::Value(self.normal(value));
        }
        // The opaque type of a method belongs to the trait or the impl of that method.
        let opaque = self.s.kind(item) == Kind::Opaque;
        let member = if opaque { self.s.def(item).parent } else { item };
        let of = self.s.def(member).parent;
        let n = self.s.arity(of);
        let this = self.at(self.s.t.arg(alias, 0));
        if self.unknown(this) {
            return Proj::Stuck;
        }
        let goal = self.s.t.with_args(K::Is, &[of], alias, ..n);
        // A clause that gives the value, then a clause without a value.
        let lists = self.clauses(this, true);
        let clauses = || lists.iter().flatten().flat_map(|l| l.iter());
        let open = self.s.t.has(alias, VAR);
        if open {
            // Two clauses with other arguments leave the variable open.
            let mut fits: Vec<T> = Vec::new();
            for &c in clauses() {
                if self.s.t.def(c) == of && self.s.t.kind(c) == K::Is && !fits.contains(&c) && self.matches(c, goal) {
                    fits.push(c);
                }
            }
            if fits.len() > 1 {
                return Proj::Stuck;
            }
        }
        for list in lists.iter().flatten() {
            let mut found = Vec::new();
            for &c in list.iter() {
                if self.s.t.def(c) == item && self.s.t.kind(c) == K::Gives && !found.contains(&c) {
                    let m = self.mark();
                    let same = self.gives(c, alias);
                    self.undo(m);
                    found.extend(same.then_some(c));
                }
            }
            if let [c, rest @ ..] = &found[..] {
                if !rest.is_empty() && open {
                    return Proj::Stuck;
                }
                self.gives(*c, alias);
                return Proj::Value(self.s.t.arg(*c, 0));
            }
        }
        for c in clauses() {
            if self.s.t.def(*c) == of && self.s.t.kind(*c) == K::Is && self.equate(*c, goal) {
                return Proj::Rigid;
            }
        }
        let error = Proj::Value(Terms::ERROR);
        if item == self.k.metadata {
            return match self.s.t.kind(this) {
                K::Slice => Proj::Value(Terms::prim(USIZE)),
                K::Prim if self.s.t.number(this) == Some(STR) => Proj::Value(Terms::prim(USIZE)),
                K::Param | K::Alias => Proj::Rigid,
                K::Dyn => error,
                _ => Proj::Value(Terms::UNIT),
            };
        }
        let c = match self.select(goal) {
            Sel::Many => return Proj::Stuck,
            Sel::No if matches!(self.s.t.kind(this), K::Param | K::Alias) => return Proj::Rigid,
            Sel::No => return error,
            Sel::One(c) => c,
        };
        let Some(by) = self.apply(goal, c) else { return error };
        match c {
            // The output of a function, a closure or a future.
            Cand::Call(sig) => {
                let output = self.s.t.arg(sig, 0);
                if item == self.k.fn_output || item == self.k.future_output {
                    return Proj::Value(output);
                }
                let v = self.s.t.make(K::Alias, &[self.k.future_output], &[output]);
                Proj::Value(self.normal(v))
            }
            Cand::Impl(d) => {
                let own = self.s.items(d).iter().copied().find(|i| self.s.def(*i).of == member);
                let mut ty = self.s.def(own.unwrap_or(member)).ty;
                if ty == NO {
                    return error;
                }
                if opaque {
                    ty = match own.and_then(|_| self.part_of(self.s.def(member).ty, ty, item)) {
                        Some(ty) => ty,
                        None if own.is_some() => return error,
                        None => return Proj::Rigid,
                    };
                }
                // The impl gives its arguments, then the item has its own.
                let base = self.s.t.begin();
                self.s.t.push_args(if own.is_some() { by } else { goal }, ..);
                self.s.t.push_args(alias, n..);
                let all = self.s.t.finish(base, K::Tuple);
                let v = self.s.t.subst(ty, all);
                Proj::Value(self.normal(v))
            }
            _ => Proj::Rigid,
        }
    }

    /// The part of `other` at the place where `t` has the opaque type `item`.
    fn part_of(&self, t: T, other: T, item: D) -> Option<T> {
        if self.s.t.kind(t) == K::Alias && self.s.t.def(t) == item {
            return Some(other);
        }
        let mut parts = self
            .s
            .t
            .args(t)
            .iter()
            .zip(self.s.t.args(other))
            .filter(|_| self.same_head(t, other));
        parts.find_map(|(a, b)| self.part_of(*a, *b, item))
    }

    /// Whether a clause gives the value of an alias with these arguments.
    fn gives(&mut self, clause: T, alias: T) -> bool {
        (0..self.s.t.args(alias).len()).all(|i| self.unify(self.s.t.arg(clause, i + 1), self.s.t.arg(alias, i)))
    }

    /// The item that the impl of a clause has for an item of the trait, or the item itself when that impl has none.
    pub(crate) fn item_of(&mut self, clause: T, item: D) -> Option<D> {
        let m = self.mark();
        let found = self.select(clause);
        self.undo(m);
        let Sel::One(Cand::Impl(d)) = found else {
            return None;
        };
        let own = self.s.items(d).iter().copied().find(|i| self.s.def(*i).of == item);
        Some(own.unwrap_or(item))
    }

    /// `<this as Trait>::Item`, when the trait holds.
    pub(crate) fn assoc(&mut self, item: D, args: &[T]) -> T {
        if item == NO {
            return Terms::ERROR;
        }
        let alias = self.s.t.make(K::Alias, &[item], args);
        self.normal(alias)
    }

    /// The type behind a reference, a pointer or a type with `Deref`.
    pub(crate) fn deref(&mut self, t: T, pointers: bool) -> Option<T> {
        let t = self.at(t);
        match self.s.t.kind(t) {
            K::Ref => Some(self.s.t.arg(t, 0)),
            K::Ptr => pointers.then(|| self.s.t.arg(t, 0)),
            K::Adt if self.s.t.def(t) == self.k.boxed => Some(self.s.t.arg(t, 0)),
            K::Adt | K::Param | K::Alias => {
                let c = self.is(self.k.deref, &[t]);
                (self.can(c) != Ans::No).then(|| self.assoc(self.k.deref_target, &[t]))
            }
            _ => None,
        }
    }
}
