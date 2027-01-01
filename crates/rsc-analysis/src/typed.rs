//! The types of one crate by their places in the source, and what the rules ask about them.

use std::{
    cell::{Cell, OnceCell, Ref, RefCell, RefMut},
    collections::{BTreeMap, BTreeSet},
    iter,
    ops::Range,
};

use rsc_resolve::{Crate, Named};
use rsc_syntax::{
    Element, Kind as Token, NodeKind as N, SyntaxNode,
    ast::{ASYNC, Id, K as A, NONE, PARSED, REST, TRY},
};

pub use crate::lower::Source;
use crate::{LocalKind, Locals, body::*, lower::*, solve::*, store::*};

mod certain;
mod consts;
mod drops;
mod places;
pub(crate) mod syntax;
pub(crate) mod ty;

pub use consts::{Value, unescape};
pub use drops::Size;
pub use places::Expected;
use syntax::*;
pub use syntax::{bounds, operation};
pub use ty::{INTEGERS, Selection, SelfKind, Ty};

/// The input and result types of a function item or a function pointer after substitution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Signature {
    /// A call needs neither an unsafe context nor further proof of target features.
    pub safe_call: bool,
    /// The arguments in declaration order.
    pub inputs: Vec<Ty>,
    /// The value of a call.
    pub output: Ty,
}

/// The record of a crate for the crates that use it, from its source. `store` holds the crates that it uses.
///
/// # Errors
/// A type has too many levels.
pub fn record(name: &str, source: &Source<'_>, store: Store) -> Result<Record, BadRecord> {
    World::new(store, source).record(name)
}

impl World<'_> {
    /// Whether types implement a trait here: the self type, then the arguments of the trait. A trait without its
    /// argument, as `Add`, takes the self type. None when an unknown part can decide.
    fn holds(&mut self, of: D, mut args: Vec<T>) -> Option<bool> {
        if of == NO {
            return None;
        }
        args.resize(self.cx.s.arity(of), *args.first()?);
        let goal = self.cx.is(of, &args);
        // The solver takes each closure as `Copy` and `Clone`.
        let copies = of == self.cx.k.copy || of == self.cx.k.clone || self.cx.s.flag(of, AUTO);
        let guess = ERROR | if copies { CLOSURE } else { 0 };
        match self.cx.can(goal) {
            Ans::No => Some(false),
            Ans::Yes if !self.cx.s.t.has(goal, guess) => Some(true),
            _ => None,
        }
    }
}

/// The types of one crate. rustc gives the same type, or the crate has none here.
#[derive(Debug)]
pub struct Types<'a> {
    facts: &'a Crate<'a>,
    source: &'a Source<'a>,
    world: RefCell<World<'a>>,
    /// The definition whose where clauses are in use.
    entered: Cell<D>,
    answers: Answers,
    /// The node of each expression and type that the source writes: its file and its index in the tree that the engine
    /// reads. Copies of a macro argument with different types have none.
    nodes: Map<(u32, u32, u32), (u32, Id)>,
    /// The type of each name that a pattern binds or that a format string reads, by its file and its first byte.
    names: Map<(u32, u32), T>,
    /// The number of the source of each file of `facts`.
    numbers: Vec<u32>,
    /// Each item by the index of its file and its start.
    items: BTreeMap<(usize, usize), SyntaxNode<'a>>,
    /// The definition of each item and variant, by the number of its file and its first byte.
    defs: Map<(u32, u32), D>,
    /// The key in `items` of each definition.
    places: Map<D, (usize, usize)>,
    /// The definitions of the standard types and variants that the rules name.
    standard: Map<D, &'static str>,
    /// The parent of each node of each file that the engine reads.
    parents: Vec<OnceCell<Vec<u32>>>,
    /// How many paths in the code after the expansion name each definition.
    uses: OnceCell<Map<D, u32>>,
    /// The paths of the public items of the other crates.
    paths: OnceCell<Paths>,
}

impl<'a> Types<'a> {
    /// The types of a crate over the store of the other crates. The rules read `facts`. The engine reads `source`: the
    /// same crate, or the crate after the expansion of its macros.
    #[must_use]
    pub fn new(facts: &'a Crate<'a>, source: &'a Source<'a>, store: Store) -> Self {
        let mut world = World::new(store, source);
        let mut answers = infer(&mut world);
        world.cx.clear();
        world.enter(NO);
        // The places in expanded code are the ones of the rules when they read that code.
        let expanded = facts.expansion().is_some();
        let mut near = 0;
        let mut place = |file, lo, hi| {
            if expanded {
                Some((file, lo, hi))
            } else {
                source.written(file, lo, hi, &mut near)
            }
        };
        let (mut nodes, mut several) = (Map::default(), 0);
        for (file, ast) in (0..).zip(&*source.files) {
            for (id, n) in (0..).zip(&ast.nodes) {
                let ty = answers.ty[file as usize][id as usize];
                if ty == NO {
                    continue;
                }
                // The rules also ask for the block in `unsafe { .. }`.
                let inner = n.kind == A::Block && n.a > n.lo && n.flags & (ASYNC | TRY) == 0;
                for lo in [Some(n.lo), inner.then_some(n.a)].into_iter().flatten() {
                    let Some(place) = place(file, lo, n.hi) else {
                        continue;
                    };
                    let node = nodes.entry(place).or_insert((file, id));
                    let &mut (f, i) = node;
                    // `x.0.0` has one token for both fields, so the outer node replaces the inner one.
                    if f == file && ast.kids(id).contains(&i) {
                        *node = (file, id);
                        continue;
                    }
                    // Each copy of a macro argument has its own type and adjustment, and it can select another function.
                    let [mut old, new] = [pair(f, i), pair(file, id)];
                    let [a, b] = [old, new].map(|copy| answers.callee.get(&copy).copied());
                    if f != NO && answers.ty[f as usize][i as usize] != ty {
                        *node = (NO, several);
                        old = pair(NO, several);
                        several += 1;
                    } else if answers.adjusted.get(&old) != answers.adjusted.get(&new) {
                        answers.adjusted.insert(old, Terms::ERROR);
                    }
                    answers.callee.remove(&old);
                    let same = a.zip(b).filter(|(a, b)| a.0 == b.0);
                    let same = same.map(|(a, b)| (a.0, if a.1 == b.1 { a.1 } else { Terms::ERROR }));
                    answers.callee.extend(same.map(|same| (old, same)));
                }
            }
        }
        let mut names = Map::default();
        for (&(file, at), &ty) in &answers.names {
            if let Some((file, at, _)) = place(file, at, at + 1) {
                let old = *names.entry((file, at)).or_insert(ty);
                if old != ty {
                    names.insert((file, at), Terms::ERROR);
                }
            }
        }
        let mut defs = Map::default();
        for site in world
            .sites
            .iter()
            .filter(|s| s.id != NONE && world.cx.s.kind(s.d) != Kind::Field)
        {
            let lo = source.ast(site.file).lo(site.id);
            if let Some((file, lo, _)) = place(site.file, lo, lo + 1) {
                defs.entry((file, lo)).and_modify(|d| *d = NO).or_insert(site.d);
            }
        }
        let numbers = (0..).zip(facts.files()).map(
            |(i, (path, _))| {
                if expanded { i } else { source.number(path).unwrap_or(NO) }
            },
        );
        let mut types = Self {
            standard: Self::standard(&world.cx.s),
            numbers: numbers.collect(),
            facts,
            source,
            world: RefCell::new(world),
            entered: Cell::new(NO),
            answers,
            nodes,
            names,
            items: BTreeMap::new(),
            defs,
            places: Map::default(),
            parents: vec![OnceCell::new(); source.files.len()],
            uses: OnceCell::new(),
            paths: OnceCell::new(),
        };
        for (file, (_, tree)) in facts.files().enumerate() {
            for item in tree.root().descendants().filter(|n| n.kind() == N::Item) {
                let start = item.range().start;
                types.items.insert((file, start), item);
                let d = types.definition(file, start);
                if d != NO {
                    types.places.entry(d).or_insert((file, start));
                }
            }
        }
        types
    }

    /// The solver with the where clauses of a definition.
    fn world(&self, d: D) -> RefMut<'_, World<'a>> {
        let mut w = self.world.borrow_mut();
        w.cx.clear();
        if self.entered.replace(d) != d {
            w.enter(d);
        }
        w
    }

    /// The type of the expression or the name at a range of a source file, and the type that the compiler makes of it at
    /// its place, for example when it borrows a receiver. The path is the one of the loader.
    #[must_use]
    pub fn at(&self, path: &str, lo: u32, hi: u32) -> Option<[T; 2]> {
        let file = self.source.number(path)?;
        let Some(&(file, id)) = self.nodes.get(&(file, lo, hi)) else {
            return self.names.get(&(file, lo)).map(|t| [*t; 2]);
        };
        let t = self.answers.ty.get(file as usize)?[id as usize];
        let adjusted = self.answers.adjusted.get(&pair(file, id));
        Some([t, adjusted.copied().unwrap_or(t)])
    }

    /// The type of the name that a pattern binds at a byte of a source file.
    #[must_use]
    pub fn binding(&self, path: &str, at: u32) -> Option<T> {
        self.names.get(&(self.source.number(path)?, at)).copied()
    }

    /// The method that the call at a range of a source file selects, with its arguments as a tuple.
    #[must_use]
    pub fn selection(&self, path: &str, lo: u32, hi: u32) -> Option<(D, T)> {
        let (file, id) = self.nodes.get(&(self.source.number(path)?, lo, hi))?;
        self.answers.callee.get(&pair(*file, *id)).copied()
    }

    /// The definitions and the types of the crate.
    pub fn store(&self) -> Ref<'_, Store> {
        Ref::map(self.world.borrow(), |world| &world.cx.s)
    }

    /// The record of the crate, as [`record`] gives it. The types in the bodies change nothing in it.
    ///
    /// # Errors
    /// A type has too many levels.
    pub fn record(&self, name: &str) -> Result<Record, BadRecord> {
        self.world.borrow_mut().record(name)
    }

    /// The source that the rules read.
    #[must_use]
    pub fn facts(&self) -> &'a Crate<'a> {
        self.facts
    }

    // A derive can add items. Only an attribute macro can replace the enclosing definition.
    fn rewritten(&self, file: usize, offset: usize) -> bool {
        self.facts
            .rewritten()
            .range((file, 0)..=(file, offset))
            .rev()
            .any(|(_, &(end, derive))| !derive && offset < end)
    }

    /// The node of the engine at a range of a file of [`Self::facts`].
    fn find(&self, file: usize, range: &Range<usize>) -> Option<(u32, Id)> {
        self.nodes
            .get(&(*self.numbers.get(file)?, row(range.start), row(range.end)))
            .copied()
    }

    /// The node of an expression after the expansion of the macros and the nodes around it, the innermost first, with the
    /// index of their file there. Copies of a macro argument with different types have none.
    pub fn around<'s>(
        &'s self,
        file: usize,
        range: &Range<usize>,
    ) -> impl Iterator<Item = (usize, SyntaxNode<'a>)> + use<'a, 's> {
        let place = self.find(file, range).filter(|(file, _)| *file != NO);
        let place = place.and_then(|(file, id)| {
            let (_, tree) = self.source.krate.files().nth(file as usize)?;
            let parents = self.parents[file as usize].get_or_init(|| tree.parents());
            let own = self.source.ast(file).get(id);
            let own = tree.holding(&(own.lo as usize..own.hi as usize), parents)?;
            Some((file as usize, own, parents))
        });
        place.into_iter().flat_map(|(file, own, parents)| {
            let around = std::iter::successors(own.parent(parents), |n| n.parent(parents));
            let around = around.skip_while(move |n| n.range() == own.range());
            std::iter::once(own).chain(around).map(move |n| (file, n))
        })
    }

    /// Whether the source writes the operator and each other token of a node that [`Self::around`] gives, outside the
    /// nodes in it.
    #[must_use]
    pub fn authored(&self, file: usize, node: SyntaxNode<'_>) -> bool {
        node.children().all(|c| match c {
            Element::Token(Token::Whitespace | Token::LineComment(_) | Token::BlockComment(_), _) => true,
            Element::Token(_, r) => self.source.place(row(file), row(r.start)) != NO,
            Element::Node(n) => n.kind() != N::Operator || self.authored(file, n),
        })
    }

    /// The expression that gives a block that [`Self::around`] gives its value: the one of its last active statement
    /// without a `;`.
    #[must_use]
    pub fn result(&self, file: usize, block: SyntaxNode<'a>) -> Option<SyntaxNode<'a>> {
        let active = |s: &SyntaxNode<'_>| self.source.krate.active(file, &s.range()) != Some(false);
        let last = block.child_nodes().filter(active).last()?;
        let ended = has(last, "let") || self.source.ended(row(file), row(last.range().end));
        let value = last.child_nodes().find(|v| v.kind() != N::Attribute);
        value.filter(|_| last.kind() == N::Statement && !ended)
    }

    /// The function, the constant or the static whose body holds a node: the item itself, or the one around an argument
    /// of a macro after the expansion.
    fn holder(&self, file: usize, node: SyntaxNode<'_>) -> Option<D> {
        let d = if node.kind() == N::Item {
            self.definition(file, node.range().start)
        } else {
            let valued = |n: SyntaxNode<'_>| n.kind() == N::Item && (has(n, "fn") || initial(n).is_some());
            let (file, item) = self.around(file, &node.range()).find(|(_, n)| valued(*n))?;
            self.world.borrow().local(file, item.range().start)
        };
        Some(d).filter(|d| *d != NO)
    }

    /// How many expressions name the function at a byte of a file after the expansion of the macros.
    #[must_use]
    pub fn uses(&self, file: usize, start: usize) -> u32 {
        let all = self.uses.get_or_init(|| {
            let mut all = Map::default();
            for (file, ast) in (0..).zip(self.source.files.iter()) {
                let paths = (0..).zip(&ast.nodes).filter(|(_, n)| n.kind == A::Path);
                for (d, _) in paths.filter_map(|(id, _)| self.answers.callee.get(&pair(file, id))) {
                    *all.entry(*d).or_default() += 1;
                }
            }
            all
        });
        all.get(&self.definition(file, start)).copied().unwrap_or(0)
    }

    /// The first byte of the name that declares the local of a path in an argument of a macro, after the expansion. None
    /// for a name that a macro writes.
    #[must_use]
    pub fn declared(&self, file: usize, path: SyntaxNode<'_>) -> Option<usize> {
        let mut around = self.around(file, &path.range());
        let (file, own) = around.next()?;
        let (_, item) = around.find(|(_, n)| n.kind() == N::Item)?;
        let locals = Locals::in_crate(item, self.source.krate, file);
        let local = locals.get(locals.at(own.range().start)?)?;
        let place = self.source.place(row(file), row(local.name.start));
        (place != NO).then_some(place as usize)
    }

    /// Whether a pattern binds the name at a byte of a file after the expansion.
    #[must_use]
    pub fn binds(&self, file: usize, at: usize) -> bool {
        self.names.contains_key(&(self.numbers[file], row(at)))
    }

    /// Whether the expansion puts an argument of a macro into another body than that of `owner`, the item or the
    /// argument around it.
    #[must_use]
    pub fn moved(&self, file: usize, argument: SyntaxNode<'_>, owner: Option<SyntaxNode<'_>>) -> bool {
        let holder = self.holder(file, argument);
        holder.is_some() && holder != owner.and_then(|owner| self.holder(file, owner))
    }

    /// The definition that a path or a method call selects, with its arguments as a tuple.
    fn callee(&self, file: usize, range: &Range<usize>) -> Option<(D, T)> {
        let (file, id) = self.find(file, range)?;
        self.answers.callee.get(&pair(file, id)).copied()
    }

    /// The definition of the item or the variant at a byte of a file of [`Self::facts`].
    fn definition(&self, file: usize, start: usize) -> D {
        let number = self.numbers.get(file).copied().unwrap_or(NO);
        self.defs.get(&(number, row(start))).copied().unwrap_or(NO)
    }

    /// The definition that a name of [`Self::facts`] stands for.
    fn target(&self, named: &Named) -> D {
        match named {
            Named::Local(file, start) => self.definition(*file, *start),
            Named::Foreign(path) => self.store().path(path, false),
            _ => NO,
        }
    }

    /// The written item of a definition, with the index of its file.
    fn item(&self, d: D) -> Option<(usize, SyntaxNode<'a>)> {
        let key = self.places.get(&d)?;
        Some((key.0, *self.items.get(key)?))
    }

    /// The written item of a definition of this kind that is no item of a trait. An impl can have another one.
    fn own_item(&self, d: D, kind: Kind) -> Option<(usize, SyntaxNode<'a>)> {
        let s = self.store();
        let up = s.def(d).parent;
        self.item(d)
            .filter(|_| s.kind(d) == kind && (up == NO || s.kind(up) != Kind::Trait))
    }

    /// The written items of these definitions, in the order of the source.
    fn written(&self, all: impl Iterator<Item = D>) -> Vec<(usize, SyntaxNode<'a>)> {
        let mut keys: Vec<_> = all.filter_map(|d| self.places.get(&d)).collect();
        keys.sort_unstable();
        keys.into_iter()
            .filter_map(|key| Some((key.0, *self.items.get(key)?)))
            .collect()
    }

    /// How many names of a path in the scope of an item rustc resolves as one path, how many of them stand before a
    /// variant or an item of a trait, and whether the last one is a type or a trait with lifetimes. The names after a
    /// type select an associated item. With `global`, a `::` before the path starts it at a crate.
    #[must_use]
    pub fn resolved(&self, file: usize, item: usize, names: &[&str], global: bool) -> Option<(usize, usize, bool)> {
        let s = self.store();
        // The crate can also have a name for itself.
        let global = global && s.path(names.first()?, false) != NO;
        let kind = |count: usize| {
            let names = names.get(..count)?;
            let foreign = global.then(|| Named::Foreign(names.join("::")));
            match foreign.or_else(|| self.facts.named(file, item, names, false))? {
                Named::Local(file, start) if self.facts.module_at(file, start).is_some() => Some((NO, Kind::Mod)),
                named => Some(self.target(&named)).filter(|d| *d != NO).map(|d| (d, s.kind(d))),
            }
        };
        let (last, before) = (names.last()?, names.len() - 1);
        let owner = kind(before)?;
        let (count, counted) = match owner {
            (_, Kind::Mod) => (names.len(), names.len()),
            (_, Kind::Trait) => (names.len(), before),
            (d, Kind::Enum) if s.children(d, s.names.find(last)?).is_some() => (names.len(), before),
            (_, Kind::Struct | Kind::Enum | Kind::Union | Kind::Type) => (before, before),
            _ => return None,
        };
        let end = if count == before { Some(owner) } else { kind(count) };
        let lifetimes = end.is_some_and(|(d, kind)| {
            let named = matches!(kind, Kind::Struct | Kind::Enum | Kind::Union | Kind::Type | Kind::Trait);
            named && s.lifetimes(d) > 0
        });
        Some((count, counted, lifetimes))
    }

    /// Whether the active code of the crate defines a macro with this name.
    #[must_use]
    pub fn defines_macro(&self, name: &str) -> bool {
        self.source.krate.defines_macro(name.as_bytes())
    }

    /// Whether a path and the outer type name the same struct, enum or union. This does not check arguments.
    #[must_use]
    pub fn names_adt(&self, named: &Named, ty: &Ty) -> bool {
        let d = self.target(named);
        d != NO
            && match ty {
                Ty::Local(file, start, _) => self.definition(*file, *start) == d,
                Ty::Std(name, _) => self.standard.get(&d) == Some(name),
                Ty::Other(t) => {
                    let s = self.store();
                    s.t.kind(*t) == K::Adt && s.t.def(*t) == d
                }
                _ => false,
            }
    }

    /// The item of a type of the crate, with the index of its file.
    #[must_use]
    pub fn declaration(&self, ty: &Ty) -> Option<(usize, SyntaxNode<'a>)> {
        let Ty::Local(file, start, _) = ty else { return None };
        Some((*file, *self.items.get(&(*file, *start))?))
    }

    /// The impls of a trait of the standard library for the head of a type.
    fn impls(&self, ty: &Ty, path: &str) -> Vec<D> {
        let mut w = self.world(NO);
        let (of, t) = (w.cx.s.path(&format!("std::{path}"), false), self.term(&mut w, ty, NO));
        let s = &w.cx.s;
        match s.key(t) {
            NO => Vec::new(),
            key => s.impls(of, key).filter(|d| !s.flag(*d, NEGATIVE)).collect(),
        }
    }

    /// Whether an impl of a trait of the standard library names a type, also one of a derive. The trait stands after the
    /// name of its crate, as in `default::Default`.
    #[must_use]
    pub fn implements(&self, ty: &Ty, path: &str) -> bool {
        !self.impls(ty, path).is_empty()
    }

    /// Each impl of a trait of the standard library for a type that the crate writes, with the index of its file.
    #[must_use]
    pub fn implementations(&self, ty: &Ty, path: &str) -> Vec<(usize, SyntaxNode<'a>)> {
        self.written(self.impls(ty, path).into_iter())
    }

    /// The range of a trait of the standard library in the `derive` lists of a type of the crate.
    #[must_use]
    pub fn derived(&self, ty: &Ty, path: &str) -> Option<Range<usize>> {
        let (file, item) = self.declaration(ty)?;
        let (_, name) = path.rsplit_once("::")?;
        let mut lists = item
            .child_nodes()
            .filter(|a| a.kind() == N::Attribute && text(*a).starts_with("#[derive("));
        lists.find_map(|a| {
            let list = child(a, N::TokenTree)?;
            let word = |r: &Range<usize>| list.slice(r.clone());
            let tokens: Vec<_> = list
                .tokens()
                .filter(|(kind, _)| !matches!(kind, Token::Whitespace))
                .collect();
            // Each entry is a path between the parentheses and the commas.
            tokens.split(|(kind, _)| *kind == Token::Punct(b',')).find_map(|entry| {
                let names: Vec<_> = entry
                    .iter()
                    .filter(|(kind, _)| *kind == Token::Ident)
                    .map(|(_, r)| r)
                    .collect();
                let whole: Vec<_> = names.iter().filter_map(|r| word(r)).collect();
                let is = match whole.as_slice() {
                    // Only an import can give another macro this name. A trait of the crate cannot.
                    [only] if *only == name => !matches!(
                        self.facts.named(file, item.range().start, &whole, false),
                        Some(Named::Foreign(found)) if !library(&found, path)
                    ),
                    _ => library(&whole.join("::"), path),
                };
                is.then_some(names.first()?.start..names.last()?.end)
            })
        })
    }

    /// Whether an impl of the crate has this trait of the standard library.
    #[must_use]
    pub fn of_trait(&self, file: usize, implementation: SyntaxNode<'_>, path: &str) -> bool {
        let d = self.definition(file, implementation.range().start);
        let s = self.store();
        d != NO && s.def(d).of != NO && s.t.def(s.def(d).of) == s.path(&format!("std::{path}"), false)
    }

    /// The type of an impl and the argument of its trait, which is the type itself when the trait has none.
    #[must_use]
    pub fn header(&self, file: usize, implementation: SyntaxNode<'_>) -> Option<(Ty, Ty)> {
        let d = self.definition(file, implementation.range().start);
        let mut w = self.world(d);
        let def = *w.cx.s.def(Some(d).filter(|d| *d != NO)?);
        let args = w.cx.s.t.args(Some(def.of).filter(|of| *of != NO)?);
        let argument = args.get(1).copied().unwrap_or(def.ty);
        Some((self.show(&mut w, def.ty), self.show(&mut w, argument)))
    }

    /// The type of the crate whose impl starts at byte `start` of file `file`.
    #[must_use]
    pub fn implementor(&self, file: usize, start: usize) -> Option<Ty> {
        let d = Some(self.definition(file, start)).filter(|d| *d != NO)?;
        let mut w = self.world(d);
        let own = Some(w.cx.s.def(d).ty).filter(|t| *t != NO)?;
        Some(self.show(&mut w, own)).filter(|ty| matches!(ty, Ty::Local(..)))
    }

    /// Each function with this name in the inherent impls that the crate writes for a type, with the index of its file.
    #[must_use]
    pub fn associated(&self, ty: &Ty, name: &str) -> Vec<(usize, SyntaxNode<'a>)> {
        let mut w = self.world(NO);
        let t = self.term(&mut w, ty, NO);
        let s = &w.cx.s;
        let Some(name) = s.names.find(name).filter(|_| s.key(t) != NO) else {
            return Vec::new();
        };
        self.written(s.inherent(s.key(t), name).filter(|d| s.kind(*d) == Kind::Fn))
    }

    /// The type of each field of a struct or a union of the crate, in the order of the source. Each variant of an enum
    /// gives one unknown type.
    #[must_use]
    pub fn fields(&self, ty: &Ty) -> Vec<Ty> {
        let mut w = self.world(NO);
        let t = self.term(&mut w, ty, NO);
        if !matches!(ty, Ty::Local(..)) || w.cx.s.t.kind(t) != K::Adt {
            return Vec::new();
        }
        let all = w.cx.s.items(w.cx.s.t.def(t)).to_vec();
        let field = |d: D| {
            let t = if w.cx.s.kind(d) == Kind::Variant {
                Terms::ERROR
            } else {
                w.field_ty(t, d)
            };
            self.show(&mut w, t)
        };
        all.into_iter().map(field).collect()
    }
}

/// The types of the expressions of one body.
#[derive(Debug)]
pub struct Typed<'a> {
    types: &'a Types<'a>,
    /// The function, the constant, the static or the argument of a macro.
    function: SyntaxNode<'a>,
    file: usize,
    /// The place of the function for the solver.
    at: At,
    locals: Locals,
    /// The items in the body, and the arguments of macros that the expansion puts into another body. Their code has
    /// other locals and another `self`, so it has no types here.
    inner: Vec<Range<usize>>,
    /// Each block of the body that holds items, the innermost last, with the start of one of those items. The block is
    /// a scope of its own for names.
    blocks: Vec<(Range<usize>, usize)>,
}

impl<'a> Typed<'a> {
    /// The types of a function, a constant or a static in the file with index `file`, or of an argument that
    /// [`Types::moved`] finds. An item without module facts, without a body or with a partial walk of its locals has
    /// none.
    #[must_use]
    pub fn of(types: &'a Types<'a>, file: usize, function: SyntaxNode<'a>) -> Option<Self> {
        let locals = Locals::in_crate(function, types.facts, file);
        let body = if function.kind() == N::Argument {
            function
        } else if has(function, "fn") {
            child(function, N::Block)?
        } else {
            initial(function)?
        };
        if locals.partial() {
            return None;
        }
        let moved = |n: &SyntaxNode<'_>| n.kind() == N::Argument && types.moved(file, *n, Some(function));
        let mut inner: Vec<_> = body
            .descendants()
            .filter(|n| n.kind() == N::Item || moved(n))
            .map(|n| n.range())
            .collect();
        let holder = types.holder(file, function)?;
        let w = types.world.borrow();
        let site = w.site(holder)?;
        let (ast, mut at) = (
            w.src.ast(site.file),
            At {
                file: site.file,
                start: site.start,
                d: site.d,
            },
        );
        let id = ast.item_of(site.id).body;
        let scope = w.src.scope(at, if id == NONE { &[] } else { ast.kids(id) });
        at.start = scope.unwrap_or(at.start);
        let expanded = function.kind() == N::Argument && scope.is_some();
        let mut blocks = Vec::new();
        for block in body.descendants().filter(|n| n.kind() == N::Block) {
            // A definition of a macro adds no name of a type or a value.
            let is_item = |n: &SyntaxNode<'_>| n.kind() == N::Item && macro_name(*n).is_none();
            let held = block.child_nodes().filter(is_item).flat_map(|item| {
                let foreign = item.child_nodes().filter(move |n| is_item(n) && has(item, "extern"));
                iter::once(item).chain(foreign)
            });
            let mut held = held.peekable();
            let nested = |i: &Range<usize>| i.start < block.range().start && block.range().end <= i.end;
            if held.peek().is_some() && !inner.iter().any(nested) {
                // The module facts hold the scope of the block under each of its items, but a macro call has none, and
                // neither has an item in an argument of a macro.
                match held.find(|i| types.facts.item(file, *i).is_some()) {
                    Some(item) => blocks.push((block.range(), item.range().start)),
                    // The whole body of a function can come from an argument. Its scope is already in `at`.
                    None if expanded && types.find(file, &block.range()) == Some((at.file, id)) => {}
                    None => inner.push(block.range()),
                }
            }
        }
        Some(Self {
            types,
            function,
            file,
            at,
            locals,
            inner,
            blocks,
        })
    }

    /// The definitions of the crate that hold the function.
    #[must_use]
    pub fn types(&self) -> &'a Types<'a> {
        self.types
    }

    /// The locals of the function.
    #[must_use]
    pub fn locals(&self) -> &Locals {
        &self.locals
    }

    fn world(&self) -> RefMut<'a, World<'a>> {
        self.types.world(self.at.d)
    }

    fn show(&self, t: T) -> Ty {
        self.types.show(&mut self.world(), t)
    }

    /// The start of the definition whose scope names a path at this offset: an item of the innermost block with items
    /// around the offset, else the function.
    fn key(&self, at: usize) -> usize {
        let block = self.blocks.iter().rev().find(|(block, _)| block.contains(&at));
        block.map_or_else(|| self.function.range().start, |(_, item)| *item)
    }

    /// The first node of the function that spans `range` exactly, with this kind when one is given.
    fn node(&self, range: &Range<usize>, kind: Option<N>) -> Option<SyntaxNode<'a>> {
        let mut at = self.function;
        // Each step enters a child, so the depth of the tree bounds the loop.
        loop {
            if at.range() == *range && kind.is_none_or(|k| at.kind() == k) {
                return Some(at);
            }
            at = at
                .child_nodes()
                .find(|c| c.range().start <= range.start && range.end <= c.range().end)?;
        }
    }

    fn is_inner(&self, range: &Range<usize>) -> bool {
        self.inner.iter().any(|i| i.start <= range.start && range.end <= i.end)
    }

    /// The node of the function with the range and the kind of `node`, outside each item of the body.
    fn own(&self, node: SyntaxNode<'_>) -> Option<SyntaxNode<'a>> {
        self.node(&node.range(), Some(node.kind()))
            .filter(|n| !self.is_inner(&n.range()))
    }

    /// The node of the engine at a range of the function, outside each item of the body. Copies of a macro argument with
    /// different types have none.
    fn read(&self, range: &Range<usize>) -> Option<(u32, Id)> {
        let place = self.types.find(self.file, range).filter(|(file, _)| *file != NO);
        place.filter(|_| !self.is_inner(range))
    }

    /// The type of an expression, of a type or of a name that a pattern binds.
    fn term(&self, node: SyntaxNode<'_>) -> Option<T> {
        let range = node.range();
        match self.types.find(self.file, &range).filter(|_| !self.is_inner(&range)) {
            Some((NO, _)) => None,
            Some((file, id)) => Some(self.types.answers.ty[file as usize][id as usize]),
            None => self
                .bound(range.start)
                .filter(|_| node.kind() == N::Path && !self.is_inner(&range)),
        }
    }

    /// The type of the name that a pattern binds at a byte.
    fn bound(&self, at: usize) -> Option<T> {
        self.types.names.get(&(self.types.numbers[self.file], row(at))).copied()
    }

    /// The type of an expression of the function, or the type that a type in its body names. `None` when a part of the
    /// type at its top is unknown.
    #[must_use]
    pub fn ty(&self, expr: SyntaxNode<'_>) -> Option<Ty> {
        Some(self.show(self.term(expr)?)).filter(|t| *t != Ty::Unknown)
    }

    /// The range and type of a node from [`Types::around`] in a macro definition in this file.
    /// A capture can start at the dollar sign in the template. Both ends must belong to the same definition.
    #[must_use]
    pub fn template(&self, file: usize, node: SyntaxNode<'_>) -> Option<(Range<usize>, Ty)> {
        let source = self.types.source;
        let expansion = source.krate.expansion()?;
        let tokens = source.tokens.get(file).copied()??;
        let range = node.range();
        let (near, _, first) = tokens.at(range.start, 0)?;
        let (_, _, last) = tokens.at(range.end.checked_sub(1)?, near)?;
        let call = expansion.calls().get(last.context.checked_sub(1)?)?;
        let def = call.definition.as_ref()?;
        let local = |span: &rsc_resolve::expand::Span| span.unit == expansion.slot() && span.file == def.file;
        if !local(def)
            || !local(&first)
            || !local(&last)
            || self.types.numbers[self.file] != row(def.file)
            || !def.range.contains(&first.range.start)
            || !def.range.contains(&last.range.start)
            || first.range.start >= last.range.end
        {
            return None;
        }
        let key = source.written(row(file), row(range.start), row(range.end), &mut 0)?;
        let &(f, id) = self.types.nodes.get(&key)?;
        let ty = *self.types.answers.ty.get(f as usize)?.get(id as usize)?;
        Some((first.range.start..last.range.end, self.show(ty)))
    }

    /// The result type that the function states, or the unit type.
    #[must_use]
    pub fn result(&self) -> Ty {
        match child(self.function, N::Type) {
            Some(ty) => self.ty(ty).unwrap_or(Ty::Unknown),
            None if self.function.kind() == N::Argument => Ty::Unknown,
            None => Ty::Tuple(Vec::new()),
        }
    }

    /// A function item or a function pointer before coercion. A closure needs a cast to a pointer first.
    #[must_use]
    pub fn function_signature(&self, value: SyntaxNode<'_>) -> Option<Signature> {
        let term = self.term(value)?;
        let mut w = self.world();
        let term = w.cx.normal(term);
        // Function pointers carry the call safety in their type. A definition can also require CPU features.
        let checked = match w.cx.s.t.kind(term) {
            K::FnPtr => true,
            K::FnDef => self.types.item(w.cx.s.t.def(term)).is_some_and(|(file, item)| {
                !self.types.rewritten(file, item.range().start)
                    && !item
                        .child_nodes()
                        .filter(|n| n.kind() == N::Attribute)
                        .any(|attr| attr.tokens().any(|(_, r)| attr.slice(r) == Some("target_feature")))
            }),
            _ => return None,
        };
        let sig = w.cx.signature(term)?;
        if w.cx.s.t.kind(sig) != K::FnPtr {
            return None;
        }
        let safe_call = checked && w.cx.s.t.def(sig) == 0;
        let (&output, inputs) = w.cx.s.t.args(sig).split_first()?;
        let inputs = inputs.to_vec();
        Some(Signature {
            safe_call,
            inputs: inputs.into_iter().map(|t| self.types.show(&mut w, t)).collect(),
            output: self.types.show(&mut w, output),
        })
    }

    /// The type of the value that a function or a closure gives.
    #[must_use]
    pub fn output(&self, function: SyntaxNode<'_>) -> Ty {
        let Some(t) = self.term(function) else {
            return Ty::Unknown;
        };
        let mut w = self.world();
        let sig = w.cx.signature(t);
        let output = sig.map_or(Terms::ERROR, |sig| w.cx.s.t.arg(sig, 0));
        self.types.show(&mut w, output)
    }

    /// The definition that a path or a method call selects, with its arguments as a tuple.
    fn callee(&self, node: SyntaxNode<'_>) -> Option<(D, T)> {
        self.types
            .callee(self.file, &node.range())
            .filter(|_| !self.is_inner(&node.range()))
    }

    // Traits.

    fn solves(&self, of: impl FnOnce(&World<'a>) -> D, types: &[&Ty]) -> Option<bool> {
        let mut w = self.world();
        let args = types.iter().map(|t| self.types.term(&mut w, t, self.at.d)).collect();
        let of = of(&w);
        w.holds(of, args)
    }

    fn implemented(&self, path: &str, types: &[&Ty]) -> Option<bool> {
        self.solves(|w| w.cx.s.path(&format!("std::{path}"), false), types)
    }

    /// Whether a type implements a trait of the standard library here, such as `io::Read`. `None` when an unknown part
    /// can decide.
    #[must_use]
    pub fn holds(&self, ty: &Ty, path: &str) -> Option<bool> {
        self.implemented(path, &[ty])
    }

    /// Whether a value of this type is known to be `Copy`.
    #[must_use]
    pub fn copy(&self, ty: &Ty) -> bool {
        self.solves(|w| w.cx.k.copy, &[ty]) == Some(true)
    }

    /// Whether a value of this type is known to be `Clone`.
    #[must_use]
    pub fn cloneable(&self, ty: &Ty) -> bool {
        self.holds(ty, "clone::Clone") == Some(true)
    }

    /// Whether `From` gives a value of type `to` for a value of another type `from`.
    #[must_use]
    pub fn converts(&self, from: &Ty, to: &Ty) -> bool {
        from != to && self.implemented("convert::From", &[to, from]) == Some(true)
    }

    /// Whether a type implements an operator trait of the library, such as `ops::Add` or `cmp::PartialEq`, for an
    /// operand of the type `other`. `None` when the types do not show it.
    #[must_use]
    pub fn operates(&self, own: &Ty, path: &str, other: &Ty) -> Option<bool> {
        self.implemented(path, &[own, other])
    }

    // Methods.

    /// The method that `name` selects on a receiver of type `receiver`.
    #[must_use]
    pub fn method(&self, receiver: &Ty, name: &str) -> Option<Selection> {
        self.select(receiver, name).map(|(_, _, found)| found)
    }

    /// The method, how many times the call goes to the target of `Deref` before it borrows the receiver, and what the
    /// rules read.
    fn select(&self, receiver: &Ty, name: &str) -> Option<(D, usize, Selection)> {
        let mut w = self.world();
        let of = self.types.term(&mut w, receiver, self.at.d);
        let (name, (traits, open)) = (w.cx.s.names.find(name)?, w.in_scope(self.at));
        let pick = w.method(self.at, of, name, &traits)?;
        let def = *w.cx.s.def(pick.item);
        let up = *w.cx.s.def(def.parent);
        // The arguments of the holder, then new variables for the ones of the method.
        let fresh = w.cx.fresh(pick.item);
        let own = w.cx.s.t.args(fresh).get(pick.args.len()..)?.to_vec();
        let args = w.tuple(&[pick.args, own].concat());
        let sig = w.cx.s.t.subst(def.ty, args);
        let sig = w.cx.normal(sig);
        let [output, this, ..] = *w.cx.s.t.args(sig) else {
            return None;
        };
        w.cx.unify(this, pick.this);
        w.cx.require(pick.item, args);
        w.cx.run(0);
        let result = w.cx.settle(output);
        let terms = &w.cx.s.t;
        let first = terms.arg(def.ty, 1);
        let holder = if up.kind == Kind::Impl {
            up.ty
        } else {
            w.cx.own_args(def.parent)[0]
        };
        let terms = &w.cx.s.t;
        let kind = match terms.kind(first) {
            _ if first == holder => SelfKind::Value,
            K::Ref if terms.arg(first, 0) == holder && terms.def(first) == 1 => SelfKind::Exclusive,
            K::Ref if terms.arg(first, 0) == holder => SelfKind::Shared,
            _ => return None,
        };
        let steps = pick.steps;
        let at = steps.len() - 1;
        let derefs = at + usize::from(pick.this == steps[at]);
        // The container of a slice, a string or a path has their methods here.
        let shown = |w: &mut World<'a>, i: usize| self.types.show(w, steps[i]).peeled().clone();
        let mut own = shown(&mut w, at);
        if at > 0 && matches!(own, Ty::Slice(_) | Ty::Std("str" | "Path" | "OsStr" | "CStr", _)) {
            let container = shown(&mut w, at - 1);
            if matches!(
                container,
                Ty::Array(..) | Ty::Std("Vec" | "String" | "PathBuf" | "OsString" | "CString", _)
            ) {
                own = container;
            }
        }
        let inherent = up.kind == Kind::Impl && up.of == NO;
        // An own method of the receiver itself wins over each trait.
        let first = at == 0 && pick.this == steps[0];
        let certain = inherent && (first || !open && !w.doubted(&traits, name));
        let terms = &w.cx.s.t;
        // The first record is that of the standard library.
        let library = certain
            && w.cx.s.krate(pick.item).0 == 0
            && steps.iter().all(|t| match terms.kind(*t) {
                K::Adt => self.types.standard.contains_key(&terms.def(*t)),
                kind => matches!(kind, K::Ref | K::Slice | K::Array | K::Prim),
            });
        let result = self.types.show(&mut w, result);
        Some((
            pick.item,
            derefs,
            Selection {
                own,
                kind,
                inherent,
                library,
                result,
            },
        ))
    }

    /// How the inherent method `name` takes a receiver of type `receiver`. A trait method gives none.
    #[must_use]
    pub fn inherent(&self, receiver: &Ty, name: &str) -> Option<SelfKind> {
        self.method(receiver, name).filter(|m| m.inherent).map(|m| m.kind)
    }

    /// Whether the compiler borrows the receiver of a method call by itself. It does not for a trait that the reference
    /// implements, because the type behind the reference can have the method too.
    #[must_use]
    pub fn borrows_receiver(&self, call: SyntaxNode<'_>) -> Option<bool> {
        let (method, args) = self.callee(call)?;
        let s = self.types.store();
        if s.kind(s.def(method).parent) != Kind::Trait {
            return Some(true);
        }
        let own = s.t.kind(*s.t.args(args).first()?);
        (own != K::Error).then_some(own != K::Ref)
    }

    /// How a method takes its receiver, also a method of a trait.
    #[must_use]
    pub fn receives(&self, receiver: &Ty, name: &str) -> Option<SelfKind> {
        self.method(receiver, name).map(|m| m.kind)
    }

    /// The method that gives the first element, where `get(0)` on this type selects the `get` of a slice or of a
    /// `VecDeque`: `first` or `front`.
    #[must_use]
    pub fn first_element(&self, ty: &Ty) -> Option<&'static str> {
        let (item, ..) = self.select(ty, "get")?;
        let s = self.types.store();
        let own = s.def(s.def(item).parent).ty;
        match s.t.kind(Some(own).filter(|t| *t != NO)?) {
            K::Slice => Some("first"),
            K::Adt if self.types.standard.get(&s.t.def(own)) == Some(&"VecDeque") => Some("front"),
            _ => None,
        }
    }

    /// The `Copy` type that `clone` gives on a receiver of this type, with the number of dereferences that the receiver
    /// takes before its borrow, when the call selects `Clone::clone`. Behind two references, the call clones the inner
    /// reference, so there is none.
    #[must_use]
    pub fn copied_clone(&self, receiver: &Ty) -> Option<(Ty, usize)> {
        let (item, derefs, found) = self.select(receiver, "clone")?;
        let of_clone = self.types.store().def(item).parent == self.types.store().path("std::clone::Clone", false);
        (of_clone && !found.result.is_ref() && self.copy(&found.result)).then_some((found.result, derefs))
    }

    /// The type that `*value` gives for a value of this type, or `Unknown`.
    #[must_use]
    pub fn deref(&self, ty: &Ty) -> Ty {
        let mut w = self.world();
        let t = self.types.term(&mut w, ty, self.at.d);
        let target = w.cx.deref(t, false).unwrap_or(Terms::ERROR);
        self.types.show(&mut w, target)
    }

    /// Whether a type has the `is_empty` method that the pinned `len_zero` needs: a slice, an array, a `str`, or a type
    /// with a stable inherent `is_empty(self)`, also behind `Deref`.
    #[must_use]
    pub fn has_is_empty(&self, ty: &Ty) -> bool {
        let mut w = self.world();
        let Some(name) = w.cx.s.names.find("is_empty") else {
            return false;
        };
        let mut step = Some(self.types.term(&mut w, ty.peeled(), self.at.d));
        // A type can be its own target.
        for _ in 0..32 {
            let Some(t) = step else { return false };
            let s = &w.cx.s;
            let plain = |d: D| {
                let own = Some(s.def(d)).filter(|def| def.kind == Kind::Fn && def.ty != NO);
                own.is_some_and(|def| s.t.args(def.ty).len() == 2 && def.flags & UNSTABLE == 0)
            };
            match s.t.kind(t) {
                K::Slice | K::Array => return true,
                K::Prim => return s.t.def(t) == STR,
                K::Adt if s.inherent(s.key(t), name).any(plain) => return true,
                K::Adt => {}
                K::Dyn => {
                    let items = s.items(s.t.def(s.t.arg(t, 0)));
                    return items.iter().any(|d| s.def(*d).name == name && plain(*d));
                }
                _ => return false,
            }
            step = w.cx.deref(t, false);
        }
        false
    }

    // Paths.

    /// The declaration in the same crate as the written block scopes. A macro argument has none.
    fn written_item(&self) -> Option<(&'a Crate<'a>, usize, usize)> {
        (self.function.kind() == N::Item).then(|| (self.types.facts, self.file, self.function.range().start))
    }

    /// The item that a path names at byte `at`. With `value`, look up a function or a constant.
    /// A generic parameter hides an outer item in the same namespace. A macro argument with its own body
    /// cannot name an item of the crate here.
    #[must_use]
    pub fn named(&self, at: usize, names: &[&str], value: bool) -> Option<Named> {
        let (krate, file, item) = self.scope(at);
        let scope = krate.scope(file, item)?;
        let w = self.types.world.borrow();
        let parameter = w.path_param(self.at.d, Some(scope), self.written_item(), names, value);
        if parameter.is_some() {
            return None;
        }
        let named = krate.named_in(scope, names, value);
        named.filter(|named| std::ptr::eq(krate, self.types.facts) || !matches!(named, Named::Local(..)))
    }

    /// Whether every glob import at `at` has a complete record and exports no type called `name`.
    /// An unresolved import can hide a primitive type in an edit.
    #[must_use]
    pub fn globs_exclude_type(&self, at: usize, name: &str) -> bool {
        let (krate, file, item) = self.scope(at);
        let Some(scope) = krate.scope(file, item) else {
            return false;
        };
        let s = self.types.store();
        let name = s.names.find(name);
        !self.types.source.krate.open()
            && krate.globs_in(Some(scope)).all(|path| {
                if s.is_empty(path) {
                    return true;
                }
                let module = s.path(path, false);
                module != NO
                    && !s.lacks(path)
                    && matches!(s.kind(module), Kind::Mod | Kind::Enum)
                    && name
                        .and_then(|name| s.children(module, name))
                        .is_none_or(|[ty, _]| ty == NO)
            })
    }

    /// The definition whose scope has the names at byte `at` of the file: its crate, its file and its start. The scope of
    /// an argument of a macro with a body of its own is one after the expansion.
    fn scope(&self, at: usize) -> (&'a Crate<'a>, usize, usize) {
        if self.function.kind() == N::Argument {
            (self.types.source.krate, self.at.file as usize, self.at.start as usize)
        } else {
            (self.types.facts, self.file, self.key(at))
        }
    }

    /// The variant of `Option` or `Result` that a path names: `Some`, `None`, `Ok` or `Err`.
    #[must_use]
    pub fn variant(&self, path: SyntaxNode<'_>) -> Option<&'static str> {
        let (d, _) = self.callee(path)?;
        self.types
            .standard
            .get(&d)
            .copied()
            .filter(|n| matches!(*n, "Some" | "None" | "Ok" | "Err"))
    }

    /// The struct, the union or the variant that the path of a constructor names, and its type.
    fn constructed(&self, path: SyntaxNode<'_>) -> Option<(D, T)> {
        let (d, args) = self.callee(path)?;
        let mut w = self.world();
        let of = match w.cx.s.kind(d) {
            Kind::Struct | Kind::Union => d,
            Kind::Variant => w.cx.s.def(d).parent,
            _ => return None,
        };
        let args = w.cx.s.t.args(args).to_vec();
        Some((d, w.make(K::Adt, &[of], &args)))
    }

    /// The struct, the union or the enum of the crate that the path of a constructor names, and the variant of the enum.
    #[must_use]
    pub fn constructor(&self, path: SyntaxNode<'_>) -> Option<(Ty, Option<&'a str>)> {
        let (d, t) = self.constructed(path)?;
        let mut w = self.world();
        let variant = w.site(d).filter(|_| w.cx.s.kind(d) == Kind::Variant);
        let variant = variant.map(|s| w.src.text(s.file, w.src.ast(s.file).item_of(s.id).name));
        Some((self.types.show(&mut w, t), variant)).filter(|(ty, _)| matches!(ty, Ty::Local(..)))
    }

    /// Whether the pattern with the path of a constructor finds what `==` finds equal: the type derives `PartialEq`.
    #[must_use]
    pub fn structural(&self, path: SyntaxNode<'_>) -> bool {
        let Some((_, t)) = self.constructed(path) else {
            return false;
        };
        self.holds(&self.show(t), "marker::StructuralPartialEq") == Some(true)
    }

    /// Whether a type is the name of an alias or of a type that nobody knows. The scope is the one of an item.
    fn alias(&self, (krate, file, item): (&Crate<'_>, usize, usize), ty: Option<SyntaxNode<'_>>) -> bool {
        let names = ty.and_then(|ty| spelled(child(ty, N::Path)?));
        let d = match names.and_then(|(names, _)| krate.named(file, item, &names, false)) {
            Some(Named::Local(file, start)) if std::ptr::eq(krate, self.types.facts) => {
                self.types.definition(file, start)
            }
            Some(Named::Local(file, start)) => self.types.world.borrow().local(file, start),
            Some(Named::Foreign(path)) if primitive_path(&path).is_some() => return false,
            Some(Named::Foreign(path)) => self.types.store().path(&path, false),
            _ => return false,
        };
        d == NO || self.types.store().kind(d) == Kind::Type
    }

    /// Whether a type in the function is the name of an alias or of a type that nobody knows.
    #[must_use]
    pub fn is_alias(&self, ty: SyntaxNode<'_>) -> bool {
        self.alias(self.scope(ty.range().start), Some(ty))
    }

    /// Whether a type alias can give the type of a value, as the pinned `is_cast_from_ty_alias` reads it: a path names
    /// a function of another crate, a function with an alias as its result, or a `let` with such a type or value.
    #[must_use]
    pub fn aliased(&self, value: SyntaxNode<'_>) -> bool {
        let (mut open, mut seen) = (vec![value.range()], BTreeSet::new());
        while let Some(value) = open.pop().and_then(|range| self.node(&range, None)) {
            for path in value.descendants().filter(|n| n.kind() == N::Path) {
                let start = path.range().start;
                if let Some((index, local)) = self.locals.at(start).and_then(|i| Some((i, self.locals.get(i)?))) {
                    let bound = local.ty.as_ref().filter(|_| local.kind == LocalKind::Binding);
                    let stated = bound.and_then(|ty| self.node(ty, Some(N::Type)));
                    let value = local.value.as_ref().and_then(|value| self.node(value, None));
                    let cast = value
                        .and_then(|v| v.child_nodes().last())
                        .filter(|ty| ty.kind() == N::Type);
                    let scope = self.scope(start);
                    if self.alias(scope, stated) || self.alias(scope, cast) {
                        return true;
                    }
                    open.extend(local.value.clone().filter(|_| seen.insert(index)));
                } else if let Some((d, _)) = self.callee(path) {
                    let s = self.types.store();
                    let up = s.def(d).parent;
                    if s.kind(d) == Kind::Fn && (up == NO || !matches!(s.kind(up), Kind::Impl | Kind::Trait)) {
                        let Some((file, item)) = self.types.item(d) else {
                            return true;
                        };
                        if self.alias((self.types.facts, file, item.range().start), child(item, N::Type)) {
                            return true;
                        }
                    }
                } else if self.term(path).is_some_and(|t| self.show(t) == Ty::Unknown) {
                    // A function of a crate that nobody knows.
                    return true;
                }
            }
        }
        false
    }

    /// The type that a path names before its last name, as `String` in `String::as_str`.
    #[must_use]
    pub fn qualifier(&self, path: SyntaxNode<'_>) -> Ty {
        let Some((names, _)) = spelled(path).filter(|(names, _)| names.len() > 1) else {
            return Ty::Unknown;
        };
        let Some((d, args)) = self.callee(path) else {
            return Ty::Unknown;
        };
        let mut w = self.world();
        let up = w.cx.s.def(d).parent;
        let own = match (up != NO).then(|| *w.cx.s.def(up)) {
            Some(def) if def.kind == Kind::Impl => w.cx.s.t.subst(def.ty, args),
            Some(def) if def.kind == Kind::Enum => {
                let args = w.cx.s.t.args(args).to_vec();
                w.make(K::Adt, &[up], &args)
            }
            // `Clone::clone` names no type.
            Some(def) if def.kind == Kind::Trait && names[names.len() - 2] != w.cx.s.names.text(def.name) => {
                w.cx.s.t.arg(args, 0)
            }
            _ => Terms::ERROR,
        };
        self.types.show(&mut w, own)
    }

    /// Whether the function that a path names gives the default value of its type, as the pinned `unwrap_or_default`
    /// reads it: `Default::default`, or a `new` whose result implements `Default`.
    #[must_use]
    pub fn default_function(&self, path: SyntaxNode<'_>) -> bool {
        let Some((d, _)) = self.callee(path) else { return false };
        let is_new = {
            let s = self.types.store();
            if s.def(d).parent == s.path("std::default::Default", false) {
                return true;
            }
            s.kind(d) == Kind::Fn && s.text(d) == "new"
        };
        is_new && self.holds(&self.output(path), "default::Default") == Some(true)
    }

    /// Whether a method call or a path selects a function of the standard library, such as `iter::Iterator::next`. A
    /// method of a trait counts also when an impl gives its code.
    #[must_use]
    pub fn selects(&self, node: SyntaxNode<'_>, path: &str) -> bool {
        self.callee(node)
            .is_some_and(|(d, _)| d == self.types.store().path(&format!("std::{path}"), true))
    }

    /// The generic arguments of the function that [`Self::selects`] finds. A method of a trait has the self type first.
    #[must_use]
    pub fn selected(&self, node: SyntaxNode<'_>, path: &str) -> Option<Vec<Ty>> {
        let (_, args) = self.callee(node).filter(|_| self.selects(node, path))?;
        let mut w = self.world();
        let args = w.cx.s.t.args(args).to_vec();
        Some(args.into_iter().map(|t| self.types.show(&mut w, t)).collect())
    }

    /// The function of the crate that a path names, by the index of its file and its start: a function of a module or
    /// of a block, or an inherent function. A local and a function of a trait give none.
    #[must_use]
    pub fn function(&self, path: SyntaxNode<'_>) -> Option<(usize, usize)> {
        self.types
            .own_item(self.callee(path)?.0, Kind::Fn)
            .map(|(file, item)| (file, item.range().start))
    }

    /// Whether a path names a constant of the crate. A local, a static and a const parameter are none.
    #[must_use]
    pub fn constant(&self, path: SyntaxNode<'_>) -> bool {
        let named = self.callee(path);
        named.is_some_and(|(d, _)| self.types.own_item(d, Kind::Const).is_some())
    }

    /// The constant or the static of the crate that a name at byte `at` of the file names.
    fn global_at(&self, at: usize, name: &str) -> Option<D> {
        match self.named(at, &[name], true).filter(|_| self.locals.at(at).is_none())? {
            Named::Local(file, start) => {
                let d = self.types.definition(file, start);
                Some(d).filter(|d| *d != NO && matches!(self.types.store().kind(*d), Kind::Const | Kind::Static))
            }
            _ => None,
        }
    }

    /// Whether the single name `name` at byte `at` of the file names a constant or a static of the crate.
    #[must_use]
    pub fn global(&self, at: usize, name: &str) -> bool {
        self.global_at(at, name).is_some()
    }

    /// Whether a path names a `const` parameter of the function or of the impl or the trait around it.
    #[must_use]
    pub fn parameter(&self, path: SyntaxNode<'_>) -> bool {
        let (krate, file, item) = self.scope(path.range().start);
        let w = self.types.world.borrow();
        w.path_param(
            self.at.d,
            krate.scope(file, item),
            self.written_item(),
            &[text(path)],
            true,
        )
        .is_some()
    }

    /// The type of a place that the function writes, also in a macro group: `self`, the local or the constant or
    /// static of the crate named `name` at byte `at` of the file, then each field in `fields`. `None` when a part of the
    /// type at its top is unknown.
    #[must_use]
    pub fn place(&self, at: usize, name: &str, fields: &[&str]) -> Option<Ty> {
        let node = self.read(&(at..at + name.len()));
        let node = node.map(|(file, id)| self.types.answers.ty[file as usize][id as usize]);
        let local = || {
            let start = if name == "self" {
                let parameter = child(self.function, N::Parameter)?;
                let is_self = |r: &Range<usize>| parameter.source().get(r.clone()) == Some(b"self");
                parameter.tokens().map(|(_, r)| r).find(is_self)?.start
            } else {
                self.locals.get(self.locals.at(at)?)?.name.start
            };
            self.bound(start)
        };
        let stated = || Some(self.types.store().def(self.global_at(at, name)?).ty).filter(|t| *t != NO);
        let mut t = node.or_else(local).or_else(stated)?;
        let mut w = self.world();
        for field in fields {
            (.., t) = w.field(self.at, t, field)?;
        }
        Some(self.types.show(&mut w, t)).filter(|t| *t != Ty::Unknown)
    }

    // Text.

    /// The type as rustc prints it in a diagnostic with forced trimmed paths: each type by its name without its path,
    /// and each lifetime as `'_`. `None` when a part has no known text.
    #[must_use]
    pub fn display(&self, ty: &Ty) -> Option<String> {
        self.printed(ty, ty::Print::Names)
    }

    /// The diagnostic path includes the function that declares a local type.
    #[must_use]
    pub fn display_paths(&self, ty: &Ty) -> Option<String> {
        self.printed(ty, ty::Print::Paths(&self.types.paths, None))
    }

    /// Paths for a source edit. Use the short name in its own module. Check each path at the edit.
    #[must_use]
    pub fn source_paths(&self, ty: &Ty) -> Option<String> {
        self.printed(ty, ty::Print::Paths(&self.types.paths, Some(self.at)))
    }

    fn printed(&self, ty: &Ty, by: ty::Print<'_>) -> Option<String> {
        let mut w = self.world();
        let t = self.types.term(&mut w, ty, self.at.d);
        ty::text(&mut w, t, by)
    }
}
