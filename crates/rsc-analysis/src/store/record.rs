//! The record of a crate: the names that another crate can use, the impls, and each definition that these name.
//!
//! A record is one file for one crate. A definition of another crate stands in it as the name of the record of that crate
//! and the row there, so each record stays valid beside any other ones.

use std::{collections::hash_map::Entry, fmt};

use super::*;

/// Why some bytes are no record.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BadRecord {
    /// The bytes have another format, or another version of it.
    Format,
    /// The table with this name is not complete, or it names a row that does not exist.
    Table(&'static str),
    /// The record of another crate that this one needs is missing or not complete.
    Missing,
}

impl fmt::Display for BadRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Format => write!(f, "the bytes are no record of this version"),
            Self::Table(name) => write!(f, "the {name} of the record are not complete"),
            Self::Missing => write!(f, "the record needs another one that is missing or not complete"),
        }
    }
}

impl std::error::Error for BadRecord {}

/// What a crate gives the crates that use it, as two notes. The digest of `types` names it for each of these crates. An
/// edit of a function body can move a definition, so the places are no part of it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    /// The names, the impls and the definitions. [`Store::load`] reads them.
    pub types: Vec<u8>,
    /// The place of the name of each definition in `types`. [`place`] reads it.
    pub places: Vec<u8>,
}

impl Record {
    /// `spots` gives the path of the file and the first byte of the name for each definition of `types`, in their order.
    pub fn new<P: AsRef<str>>(types: Vec<u8>, spots: impl Iterator<Item = Option<(P, u32)>>) -> Self {
        let (mut files, mut words) = (Names::new(Vec::new(), Vec::new()), vec![FORMAT, 0]);
        for spot in spots {
            words.extend(spot.map_or([NO; 2], |(path, at)| [files.add(path.as_ref()), at]));
            words[1] += 1;
        }
        let mut places: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let files: Vec<&str> = (0..row(files.spans.len())).map(|s| files.text(s)).collect();
        places.extend(files.join("\0").as_bytes());
        Self { types, places }
    }
}

/// The path of the file with the name of a definition, and the first byte of the name there. `row` is the number of the
/// definition in the record with these `places`. A definition that a macro of another crate gives has no place.
#[must_use]
pub fn place(places: &[u8], row: u32) -> Option<(&str, usize)> {
    let word = |at: usize| Some(u32::from_le_bytes(*places.get(at * 4..)?.first_chunk()?) as usize);
    let (row, rows) = (
        row as usize,
        word(1).filter(|_| places.starts_with(&FORMAT.to_le_bytes()))?,
    );
    let files = places.get(rows.checked_add(1)?.checked_mul(8)?..)?;
    let (file, at) = (word(2 + 2 * row).filter(|_| row < rows)?, word(3 + 2 * row)?);
    Some((str::from_utf8(files).ok()?.split('\0').nth(file)?, at))
}

/// The first word of a record: `rsc`, then the version of the format.
const FORMAT: u32 = 0x7273_6305;
/// The words of the header: the format, then the number of rows in each table.
const HEADER: usize = 7;
/// The words of a definition.
const WIDTH: usize = 14;
/// The most levels of a term in a record. The numbers of `typenum` have more than 64.
const LEVELS: u8 = 250;

impl Def {
    fn write(&self) -> [u32; WIDTH] {
        let [g, c, b, i] = [self.generics, self.clauses, self.bounds, self.items];
        let head = self.kind as u32 | self.flags << 8;
        [
            head,
            self.name,
            self.parent,
            self.of,
            self.ty,
            self.before,
            g.0,
            g.1,
            c.0,
            c.1,
            b.0,
            b.1,
            i.0,
            i.1,
        ]
    }

    fn read(w: &[u32; WIDTH]) -> Option<Self> {
        Some(Self {
            kind: *DEF_KINDS.get((w[0] & 255) as usize)?,
            flags: w[0] >> 8,
            name: w[1],
            parent: w[2],
            of: w[3],
            ty: w[4],
            place: NO,
            before: w[5],
            generics: L(w[6], w[7]),
            clauses: L(w[8], w[9]),
            bounds: L(w[10], w[11]),
            items: L(w[12], w[13]),
        })
    }
}

impl Store {
    /// The format and the number of rows of each table, then the tables, then the text of the names. Each number has 32
    /// bits, little-endian.
    fn write(&self) -> Result<Vec<u8>, BadRecord> {
        let mut known: Vec<_> = self.known.iter().map(|(s, d)| [*s, *d]).collect();
        known.sort_unstable();
        let words: Vec<u32> = self.t.words.all().collect();
        let defs: Vec<Def> = self.defs.all().collect();
        let lists: Vec<u32> = self.lists.all().collect();
        check(&words, self.names.spans.len(), &defs, &lists, &known)?;
        let sizes = [
            words.len(),
            self.names.spans.len(),
            defs.len(),
            lists.len(),
            known.len(),
            self.names.text.len(),
        ];
        let mut out = vec![FORMAT];
        out.extend(sizes.map(row));
        out.extend(words);
        out.extend(self.names.spans.all().flatten());
        out.extend(defs.iter().flat_map(Def::write));
        out.extend(lists);
        out.extend(known.as_flattened());
        let mut bytes: Vec<u8> = out.iter().flat_map(|w| w.to_le_bytes()).collect();
        bytes.extend(self.names.text.all());
        Ok(bytes)
    }

    /// The rows of a record, without the tables of a store.
    fn rows(bytes: &[u8]) -> Result<Self, BadRecord> {
        let words = |b: &[u8]| -> Vec<u32> { b.as_chunks().0.iter().map(|w| u32::from_le_bytes(*w)).collect() };
        let (head, mut rest) = bytes.split_at_checked(HEADER * 4).ok_or(BadRecord::Format)?;
        let head = words(head);
        if head[0] != FORMAT {
            return Err(BadRecord::Format);
        }
        let mut take = |i: usize, width: usize, name| {
            let size = (head[i] as usize).checked_mul(width * 4);
            let (part, tail) = size
                .and_then(|n| rest.split_at_checked(n))
                .ok_or(BadRecord::Table(name))?;
            rest = tail;
            Ok(words(part))
        };
        let terms = take(1, 1, "terms")?;
        let spans: Vec<[u32; 2]> = take(2, 2, "names")?.as_chunks().0.to_vec();
        let defs = take(3, WIDTH, "definitions")?;
        let lists = take(4, 1, "lists")?;
        let known: Vec<[u32; 2]> = take(5, 2, "known names")?.as_chunks().0.to_vec();
        let text = std::str::from_utf8(rest).ok().filter(|t| t.len() == head[6] as usize);
        let text = text.ok_or(BadRecord::Table("names"))?;
        if spans
            .iter()
            .any(|[lo, hi]| lo > hi || text.get(*lo as usize..*hi as usize).is_none())
        {
            return Err(BadRecord::Table("names"));
        }
        let defs: Option<Vec<Def>> = defs.as_chunks().0.iter().map(Def::read).collect();
        let defs = defs.ok_or(BadRecord::Table("definitions"))?;
        check(&terms, spans.len(), &defs, &lists, &known)?;
        let mut store = Self::new(Terms::new(terms), Names::new(rest.to_vec(), spans));
        (store.defs, store.lists) = (Rows::new(defs), Rows::new(lists));
        store.known = known.into_iter().map(|[s, d]| (s, d)).collect();
        Ok(store)
    }

    /// The store of the record of the standard library. Its copies share its rows.
    ///
    /// # Errors
    /// The bytes are no complete record of this version.
    pub fn read(bytes: &[u8]) -> Result<Self, BadRecord> {
        let mut store = Self::rows(bytes)?.indexed();
        store.records = vec![(store.names.add("std"), 0)];
        Ok(store)
    }

    /// Add the record with a name, after each record that it needs. `read` gives the bytes of a record by its name. The
    /// result is the root module of the crate.
    ///
    /// # Errors
    /// One of the records is missing or not complete.
    pub fn load(&mut self, name: &str, read: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> Result<D, BadRecord> {
        let s = self.names.add(name);
        if let Some((_, first)) = self.records.iter().find(|r| r.0 == s) {
            return Some(*first).filter(|d| *d != NO).ok_or(BadRecord::Missing);
        }
        // A record that needs itself finds this row.
        let at = self.records.len();
        self.records.push((s, NO));
        let from = Self::rows(&read(name).ok_or(BadRecord::Missing)?)?;
        let mut others: Map<S, D> = Map::default();
        for def in from.defs.all().filter(|def| def.kind == Kind::Extern) {
            if let Entry::Vacant(other) = others.entry(def.name) {
                other.insert(self.load(from.names.text(def.name), read)?);
            }
        }
        let first = self.count();
        let mut next = first;
        let mut defs = Vec::new();
        for def in from.defs.all() {
            defs.push(match others.get(&def.name) {
                Some(other) if def.kind == Kind::Extern => {
                    let d = other.saturating_add(def.before);
                    let same = |d: &D| *d < first && [self.kind(*d) as u32, row(self.arity(*d))] == [def.flags, def.of];
                    Some(d).filter(same).ok_or(BadRecord::Missing)?
                }
                _ => {
                    next += 1;
                    next - 1
                }
            });
        }
        let mut copy = Copier::new(&from, self, defs);
        for d in (0..from.count()).filter(|d| from.kind(*d) != Kind::Extern) {
            let def = copy.facts(d);
            copy.to.define(def);
        }
        self.index();
        self.records[at].1 = first;
        Ok(first)
    }

    /// The record of the crate whose definitions start at `first`, its root module. It holds what another crate can
    /// name, each impl for that, and what these name. The record of the standard library starts at 0. It has several
    /// crates and the known names. The second result is each definition of the crate in the record, in its order there.
    ///
    /// # Errors
    /// A type has too many levels.
    pub fn export(&self, first: D) -> Result<(Vec<u8>, Vec<D>), BadRecord> {
        let mut to = Self::default();
        let mut copy = Copier::new(self, &mut to, vec![NO; self.defs.len()]);
        copy.own = first;
        copy.public(first);
        // The crate also gives the impls of each crate that it uses.
        for (_, root) in self.records.iter().filter(|r| self.known.values().any(|d| *d == r.1)) {
            copy.def(*root);
        }
        let mut known: Vec<_> = self.known.iter().filter(|(_, d)| (first..NO).contains(*d)).collect();
        known.sort_unstable();
        for (name, d) in known {
            let row = (copy.name(*name), copy.public(*d));
            copy.to.known.insert(row.0, row.1);
        }
        let mut impls: Vec<D> = (first..self.count()).filter(|d| self.kind(*d) == Kind::Impl).collect();
        loop {
            while let Some(d) = copy.queue.pop() {
                let (new, def) = (copy.def(d), copy.facts(d));
                *copy.to.change(new) = Def {
                    flags: def.flags & !LOCAL,
                    ..def
                };
            }
            // An impl has a use when each definition in its head has one. It can need more definitions.
            let before = impls.len();
            impls.retain(|d| {
                let def = self.def(*d);
                let head = if def.of == NO { def.ty } else { def.of };
                let useful = (def.of != NO || def.flags & DARK == 0) && copy.uses(head);
                if useful {
                    copy.def(*d);
                }
                !useful
            });
            if impls.len() == before {
                let own = copy.exported;
                return Ok((to.write()?, own));
            }
        }
    }
}

/// Copies definitions from one store to another one.
struct Copier<'a> {
    from: &'a Store,
    to: &'a mut Store,
    /// The number of each definition, term and name in the other store. [`NO`] stands for one that it does not have yet.
    defs: Vec<D>,
    terms: Vec<T>,
    names: Vec<S>,
    /// The first definition that is not a definition of another record.
    own: D,
    /// The new definitions that have no facts yet.
    queue: Vec<D>,
    /// Each definition of the crate that the other store has, in its order there.
    exported: Vec<D>,
    /// The modules whose names another crate can use. Each other module only holds definitions.
    open: Map<D, ()>,
}

impl<'a> Copier<'a> {
    fn new(from: &'a Store, to: &'a mut Store, defs: Vec<D>) -> Self {
        Self {
            from,
            to,
            defs,
            terms: vec![NO; from.t.size()],
            names: vec![NO; from.names.spans.len()],
            own: 0,
            queue: Vec::new(),
            exported: Vec::new(),
            open: Map::default(),
        }
    }

    fn name(&mut self, s: S) -> S {
        if s != NO && self.names[s as usize] == NO {
            self.names[s as usize] = self.to.names.add(self.from.names.text(s));
        }
        if s == NO { NO } else { self.names[s as usize] }
    }

    fn def(&mut self, d: D) -> D {
        if d != NO && self.defs[d as usize] == NO {
            let def = *self.from.def(d);
            let mut new = Def::new(def.kind, NO, NO);
            if d < self.own {
                let (name, at) = self.from.recorded(d);
                (new.kind, new.name, new.before) = (Kind::Extern, self.name(name), at);
                (new.flags, new.of) = (def.kind as u32, row(self.from.arity(d)));
            } else {
                (new.name, new.parent) = (self.name(def.name), self.def(def.parent));
                self.queue.extend((def.kind != Kind::Mod).then_some(d));
                self.exported.push(d);
            }
            self.defs[d as usize] = self.to.define(new);
        }
        if d == NO { NO } else { self.defs[d as usize] }
    }

    /// A definition that another crate can name.
    fn public(&mut self, d: D) -> D {
        if d >= self.own && self.from.kind(d) == Kind::Mod && self.open.insert(d, ()).is_none() {
            self.queue.push(d);
        }
        self.def(d)
    }

    fn term(&mut self, t: T) -> T {
        if t == NO || self.terms[t as usize] != NO {
            return if t == NO { NO } else { self.terms[t as usize] };
        }
        let from = &self.from.t;
        let (kind, raw, base) = (from.kind(t), from.raw(t), self.to.t.begin());
        for (i, &w) in from.parts(t).iter().enumerate() {
            let w = match kind {
                _ if i >= raw => self.term(w),
                K::Param if i == 1 => self.name(w),
                K::Adt | K::FnDef | K::Alias | K::Is | K::Gives => self.def(w),
                _ => w,
            };
            self.to.t.push(w);
        }
        self.terms[t as usize] = self.to.t.finish(base, kind);
        self.terms[t as usize]
    }

    /// Whether the other store has each definition that a term names.
    fn uses(&self, t: T) -> bool {
        let from = &self.from.t;
        let named = matches!(from.kind(t), K::Adt | K::FnDef | K::Alias | K::Is | K::Gives);
        let known = |d: D| d < self.own || self.defs[d as usize] != NO;
        (!named || known(from.def(t))) && from.args(t).iter().all(|t| self.uses(*t))
    }

    /// Whether a type names the opaque type of a function.
    fn is_opaque(&self, t: T) -> bool {
        let from = &self.from.t;
        from.kind(t) == K::Alias && self.from.kind(from.def(t)) == Kind::Opaque
            || from.args(t).iter().any(|t| self.is_opaque(*t))
    }

    fn terms(&mut self, l: L) -> L {
        let terms: Vec<T> = self.from.list(l).iter().map(|t| self.term(*t)).collect();
        self.to.add_list(&terms)
    }

    /// The facts of a definition with the numbers of the other store.
    fn facts(&mut self, d: D) -> Def {
        let (from, def) = (self.from, *self.from.def(d));
        let (generics, items) = (from.list(def.generics).as_chunks().0, from.list(def.items));
        let generics = generics
            .iter()
            .map(|[name, flag, default]| [self.name(*name), *flag, self.term(*default)]);
        let generics: Vec<[u32; 3]> = generics.collect();
        let items: Vec<u32> = match def.kind {
            Kind::Mod => {
                let items = items
                    .as_chunks()
                    .0
                    .iter()
                    .map(|[name, d]| [self.name(*name), self.public(*d)]);
                items.collect::<Vec<_>>().into_flattened()
            }
            // No other crate can use a private item of an inherent impl.
            Kind::Impl if def.of == NO => {
                let items = items.iter().filter(|d| from.flag(**d, PUBLIC));
                items.map(|d| self.def(*d)).collect()
            }
            // The trait gives the types of its functions and constants. An impl can only refine an `impl Trait`.
            Kind::Impl => {
                let refines = |d: &D| match from.def(*d) {
                    Def {
                        kind: Kind::Fn, of, ty, ..
                    } if *of != NO && *ty != NO => {
                        // A record does not repeat the types of another one, and it holds only functions that refine.
                        from.kind(*of) == Kind::Extern || self.is_opaque(from.def(*of).ty)
                    }
                    item => item.kind == Kind::Type,
                };
                let items: Vec<D> = items.iter().copied().filter(refines).collect();
                items.into_iter().map(|d| self.def(d)).collect()
            }
            _ => items.iter().map(|d| self.def(*d)).collect(),
        };
        Def {
            name: self.name(def.name),
            parent: self.def(def.parent),
            of: match def.kind {
                Kind::Impl => self.term(def.of),
                Kind::Macro => self.name(def.of),
                _ => self.def(def.of),
            },
            ty: self.term(def.ty),
            place: NO,
            generics: self.to.add_list(generics.as_flattened()),
            clauses: self.terms(def.clauses),
            bounds: self.terms(def.bounds),
            items: self.to.add_list(&items),
            ..def
        }
    }
}

/// Check that each row of a record names rows that exist, so that no reader needs a check.
fn check(words: &[u32], names: usize, defs: &[Def], lists: &[u32], known: &[[u32; 2]]) -> Result<(), BadRecord> {
    let is_name = |s: u32| (s as usize) < names;
    let arity = |def: &Def| def.before.saturating_add(def.generics.1 / 3);
    // The kind of a definition and the number of its generic parameters.
    let shape_of = |d: u32| match defs.get(d as usize)? {
        def if def.kind == Kind::Extern => Some((*DEF_KINDS.get(def.flags as usize)?, def.of)),
        def => Some((def.kind, arity(def))),
    };
    let shape = |t: u32| KINDS.get((words.get(t as usize)? & 31) as usize).copied();
    let is_clause = |t: &u32| matches!(shape(*t), Some((K::Is | K::Gives, ..)));
    // The levels of the term that starts at each word. The parts of a term come before it.
    let mut levels = vec![0_u8; words.len()];
    let mut at = 0;
    while let Some(&head) = words.get(at) {
        let level = || {
            let (kind, raw, least) = shape(row(at))?;
            let parts = words.get(at + 1..)?.get(..(head >> SIZE) as usize)?;
            let (raw, terms) = parts.split_at_checked(raw.into())?;
            let of = |kinds: &[Kind], more: usize| {
                shape_of(raw[0])
                    .is_some_and(|(kind, arity)| kinds.contains(&kind) && arity as usize + more == terms.len())
            };
            let fits = match kind {
                K::Prim => (raw[0] as usize) < PRIMS.len(),
                K::Param => is_name(raw[1]),
                K::Adt => of(&[Kind::Struct, Kind::Union, Kind::Enum], 0),
                K::FnDef => of(&[Kind::Fn, Kind::Struct, Kind::Variant], 0),
                K::Alias => of(&[Kind::Type, Kind::Const, Kind::Opaque], 0),
                K::Is => of(&[Kind::Trait], 0),
                K::Gives => of(&[Kind::Type, Kind::Const], 1),
                K::Ref | K::Ptr | K::FnPtr => raw[0] < 2,
                K::Var | K::Closure => false,
                _ => true,
            };
            let fits = fits && terms.iter().all(|t| is_clause(t) == (kind == K::Dyn));
            let (mut level, mut flags) = (0, kind.flag());
            for &t in terms {
                level = level.max(*levels.get(t as usize).filter(|l| **l > 0)?);
                flags |= words[t as usize] & FLAGS;
            }
            let fits = fits && terms.len() >= least.into() && level < LEVELS && head & FLAGS == flags;
            fits.then_some(level + 1)
        };
        levels[at] = level().ok_or(BadRecord::Table("terms"))?;
        at += 1 + (head >> SIZE) as usize;
    }
    let is_term = |t: &u32| levels.get(*t as usize).is_some_and(|l| *l > 0);
    let is_type = |t: &u32| is_term(t) && !is_clause(t);
    if !words.starts_with(&Store::default().t.words.own) {
        return Err(BadRecord::Table("terms"));
    }
    let list = |l: L| lists.get(l.0 as usize..)?.get(..l.1 as usize);
    let clauses = |l| list(l).is_some_and(|l| l.iter().all(|c| is_term(c) && is_clause(c)));
    // Each definition is an item of its parent at most one time.
    let mut items_of = vec![false; defs.len()];
    let complete = |(i, def): (usize, &Def)| {
        if def.kind == Kind::Extern {
            return is_name(def.name) && shape_of(row(i)).is_some_and(|k| k.0 != Kind::Extern);
        }
        let own = |d: u32| defs.get(d as usize).filter(|def| def.kind != Kind::Extern);
        let up = own(def.parent).filter(|_| (def.parent as usize) < i);
        // The parameters of these parents are parameters of the definition too.
        let holds =
            def.kind == Kind::Opaque || up.is_some_and(|up| matches!(up.kind, Kind::Enum | Kind::Trait | Kind::Impl));
        let generics = list(def.generics).map(<[u32]>::as_chunks);
        let items = list(def.items).unwrap_or(&[NO]);
        let of = match def.kind {
            Kind::Impl => is_term(&def.of) && shape(def.of).is_some_and(|s| s.0 == K::Is),
            Kind::Macro => is_name(def.of),
            kind => shape_of(def.of).is_some_and(|k| k.0 == kind),
        };
        // The type of a function has the number for `unsafe`, the output and the inputs. The first one is `self`.
        let least = 2 + usize::from(def.flags & METHOD != 0);
        let is_fn = |t: u32| shape(t).is_some_and(|s| s.0 == K::FnPtr) && (words[t as usize] >> SIZE) as usize >= least;
        let ty = is_type(&def.ty) && (def.kind != Kind::Fn || is_fn(def.ty));
        let stands = match (def.kind, up) {
            // The impl of a `derive` stands in no module.
            (Kind::Mod | Kind::Impl, None) => def.parent == NO,
            (_, None) => false,
            (Kind::Variant, Some(up)) => up.kind == Kind::Enum,
            (Kind::Field, Some(up)) => matches!(up.kind, Kind::Struct | Kind::Union | Kind::Variant),
            (Kind::Opaque, Some(up)) => matches!(up.kind, Kind::Fn | Kind::Type) && up.ty != NO,
            _ => true,
        };
        (def.flags < PACKED || def.kind == Kind::Struct && def.flags / PACKED <= 5)
            && (def.flags & RESTRICTED == 0 || def.kind == Kind::Field)
            && (def.name == NO || is_name(def.name))
            && stands
            && (def.of == NO || of)
            && (ty
                || def.ty == NO
                    && !matches!(
                        def.kind,
                        Kind::Field | Kind::Fn | Kind::Const | Kind::Static | Kind::Impl
                    ))
            && (def.before == up.map_or(0, arity) || def.before == 0 && !holds)
            && generics.is_some_and(|(all, rest)| {
                let fits = |[name, flag, default]: &[u32; 3]| {
                    let known = *flag < 3 || flag & 3 == 1 && (flag >> 2) as usize <= PRIMS.len();
                    is_name(*name) && known && (*default == NO || is_type(default))
                };
                rest.is_empty() && all.iter().all(fits)
            })
            && clauses(def.clauses)
            && clauses(def.bounds)
            && match def.kind {
                Kind::Mod => {
                    let (all, rest) = items.as_chunks();
                    let nameless = [Kind::Field, Kind::Impl, Kind::Opaque];
                    let fits = |d| shape_of(d).is_some_and(|(kind, _)| !nameless.contains(&kind));
                    rest.is_empty() && all.iter().all(|[name, d]| is_name(*name) && fits(*d))
                }
                _ => items.iter().all(|d| {
                    own(*d).is_some_and(|item| item.parent as usize == i)
                        && !std::mem::replace(&mut items_of[*d as usize], true)
                }),
            }
    };
    if !defs.iter().enumerate().all(complete) {
        return Err(BadRecord::Table("definitions"));
    }
    if !known.iter().all(|[s, d]| is_name(*s) && shape_of(*d).is_some()) {
        return Err(BadRecord::Table("known names"));
    }
    Ok(())
}
