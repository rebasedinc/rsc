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
    /// The place of the name of each definition in `types`. [`Places::read`] reads it.
    pub places: Vec<u8>,
}

impl Record {
    /// `spots` gives the path of the file and the first byte of the name for each definition of `types`, in their order.
    pub fn new<P: AsRef<str>>(types: Vec<u8>, spots: impl Iterator<Item = Option<(P, u32)>>) -> Self {
        let mut files = Names::new(Vec::new(), Vec::new());
        let mut places = Vec::new();
        put(&mut places, [FORMAT, 0]);
        for spot in spots {
            put(
                &mut places,
                spot.map_or([NO; 2], |(path, at)| [files.add(path.as_ref()), at]),
            );
        }
        let count = row(places.len() / 8 - 1);
        places[4..8].copy_from_slice(&count.to_le_bytes());
        for s in 0..row(files.spans.len()) {
            if s != 0 {
                places.push(0);
            }
            places.extend_from_slice(files.bytes(s));
        }
        Self { types, places }
    }
}

/// The locations of one source revision. Keep this note with that revision, even when its types stay the same.
#[derive(Debug)]
pub struct Places {
    bytes: Vec<u8>,
    /// The first byte of each filename.
    files: Vec<usize>,
}

impl Places {
    /// Check the location note and index its NUL-separated filenames.
    /// The header and each row hold two little-endian 32-bit words.
    ///
    /// # Errors
    /// The version, row table, file numbers or UTF-8 text are invalid.
    pub fn read(bytes: Vec<u8>) -> Result<Self, BadRecord> {
        let mut text = bytes.as_slice();
        let Some([FORMAT, count]) = take::<2>(&mut text, 1, BadRecord::Format)?.next() else {
            return Err(BadRecord::Format);
        };
        let bad = BadRecord::Table("places");
        let rows = take::<2>(&mut text, count, bad)?;
        let names = str::from_utf8(text).map_err(|_| bad)?;
        let mut at = bytes.len() - names.len();
        let mut files = Vec::new();
        for name in names.split('\0') {
            if files.len() == rows.len().max(1) {
                return Err(bad);
            }
            files.push(at);
            at += name.len() + 1;
        }
        for [file, at] in rows {
            if [file, at] != [NO; 2] && file as usize >= files.len() {
                return Err(bad);
            }
        }
        Ok(Self { bytes, files })
    }

    /// The filename and byte of a definition. An unknown row or a definition without a source gives none.
    #[must_use]
    pub fn find(&self, row: u32) -> Option<(&str, usize)> {
        let rows = self.bytes[8..self.files[0]].as_chunks::<4>().0.as_chunks::<2>().0;
        let [file, at] = rows.get(row as usize)?.map(u32::from_le_bytes);
        let (&start, rest) = self.files.get(file as usize..)?.split_first()?;
        let end = rest.first().map_or(self.bytes.len(), |next| next - 1);
        Some((str::from_utf8(&self.bytes[start..end]).ok()?, at as usize))
    }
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

    fn read(w: [u32; WIDTH]) -> Option<Self> {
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

/// Each field is a little-endian 32-bit word.
fn put<const N: usize>(out: &mut Vec<u8>, fields: [u32; N]) {
    out.extend_from_slice(fields.map(u32::to_le_bytes).as_flattened());
}

/// Check the extent of a table now. Decode each row when the caller consumes it.
fn take<'a, const N: usize>(
    bytes: &mut &'a [u8],
    count: u32,
    error: BadRecord,
) -> Result<impl ExactSizeIterator<Item = [u32; N]> + Clone + use<'a, N>, BadRecord> {
    let size = (count as usize).checked_mul(N * 4).ok_or(error)?;
    let table = bytes.split_off(..size).ok_or(error)?;
    Ok(table
        .as_chunks::<4>()
        .0
        .as_chunks::<N>()
        .0
        .iter()
        .map(|w| w.map(u32::from_le_bytes)))
}

impl Store {
    /// The header gives the format and six row counts. Only the final UTF-8 text counts bytes.
    fn write(&self) -> Result<Vec<u8>, BadRecord> {
        let mut header = [FORMAT; HEADER];
        let mut size = HEADER * 4;
        let tables = [
            (self.t.size(), 4),
            (self.names.spans.len(), 8),
            (self.defs.len(), WIDTH * 4),
            (self.lists.len(), 4),
            (self.known.len(), 8),
            (self.names.text.len(), 1),
        ];
        for (field, (count, width)) in header[1..].iter_mut().zip(tables) {
            *field = u32::try_from(count).map_err(|_| BadRecord::Format)?;
            size = count
                .checked_mul(width)
                .and_then(|n| size.checked_add(n))
                .ok_or(BadRecord::Format)?;
        }
        let known = self.known.iter().map(|(s, d)| [*s, *d]);
        check(self, known.clone())?;
        let mut out = Vec::new();
        out.try_reserve_exact(size).map_err(|_| BadRecord::Format)?;
        put(&mut out, header);
        self.t.words.all().for_each(|w| put(&mut out, [*w]));
        self.names.spans.all().for_each(|span| put(&mut out, *span));
        self.defs.all().for_each(|def| put(&mut out, def.write()));
        self.lists.all().for_each(|w| put(&mut out, [*w]));
        let start = out.len();
        known.for_each(|pair| put(&mut out, pair));
        // Each name occurs once. Order the pairs by numeric name, even on a big-endian host.
        let pairs = out[start..].as_chunks_mut::<4>().0.as_chunks_mut::<2>().0;
        pairs.sort_unstable_by_key(|[s, _]| u32::from_le_bytes(*s));
        out.extend(self.names.text.all());
        assert_eq!(out.len(), size);
        Ok(out)
    }

    /// The rows of a record and the number of term heads. Only a standalone store needs their index.
    fn rows(mut bytes: &[u8]) -> Result<(Self, usize), BadRecord> {
        let mut header = take::<HEADER>(&mut bytes, 1, BadRecord::Format)?;
        let Some([FORMAT, t, s, d, l, k, n]) = header.next() else {
            return Err(BadRecord::Format);
        };
        let terms = take::<1>(&mut bytes, t, BadRecord::Table("terms"))?;
        let spans = take::<2>(&mut bytes, s, BadRecord::Table("names"))?;
        let rows = take::<WIDTH>(&mut bytes, d, BadRecord::Table("definitions"))?;
        let lists = take::<1>(&mut bytes, l, BadRecord::Table("lists"))?;
        let known = take::<2>(&mut bytes, k, BadRecord::Table("known names"))?;
        if bytes.len() != n as usize {
            return Err(BadRecord::Table("names"));
        }
        let text = str::from_utf8(bytes).map_err(|_| BadRecord::Table("names"))?;
        let spans: Vec<_> = spans.collect();
        if spans
            .iter()
            .any(|[lo, hi]| text.get(*lo as usize..*hi as usize).is_none())
        {
            return Err(BadRecord::Table("names"));
        }
        let mut defs = Vec::new();
        defs.try_reserve_exact(rows.len())
            .map_err(|_| BadRecord::Table("definitions"))?;
        for w in rows {
            defs.push(Def::read(w).ok_or(BadRecord::Table("definitions"))?);
        }
        let terms = Terms::new(terms.flatten().collect());
        let names = Names::new(bytes.to_vec(), spans);
        let mut store = Self::new(terms, names, defs, lists.flatten().collect());
        let count = check(&store, known.clone())?;
        Arc::make_mut(&mut store.known).extend(known.map(|[s, d]| (s, d)));
        Ok((store, count))
    }

    /// The store of the record of the standard library. Its copies share its rows.
    ///
    /// # Errors
    /// The bytes are no complete record of this version.
    pub fn read(bytes: &[u8]) -> Result<Self, BadRecord> {
        let (store, count) = Self::rows(bytes)?;
        let mut store = store.indexed(count);
        Arc::make_mut(&mut store.records).push((store.names.add("std"), 0));
        Ok(store)
    }

    /// Load the dependencies and return the root module of this crate.
    /// `read` can return borrowed or owned bytes. The store retains only the decoded facts.
    ///
    /// # Errors
    /// One of the records is missing or not complete.
    pub fn load<B: AsRef<[u8]>>(
        &mut self,
        name: &str,
        read: &mut dyn FnMut(&str) -> Option<B>,
    ) -> Result<D, BadRecord> {
        let s = self.names.add(name);
        if let Some((_, first)) = self.records.iter().find(|r| r.0 == s) {
            return Some(*first).filter(|d| *d != NO).ok_or(BadRecord::Missing);
        }
        // A record that needs itself finds this row.
        let at = self.records.len();
        Arc::make_mut(&mut self.records).push((s, NO));
        let (from, _) = Self::rows(read(name).ok_or(BadRecord::Missing)?.as_ref())?;
        let mut others = Map::default();
        for def in from.defs.all().filter(|def| def.kind == Kind::Extern) {
            if let Entry::Vacant(other) = others.entry(def.name) {
                let root = self.load(from.names.text(def.name), read)?;
                other.insert(root..self.krate(root).1.min(self.count()));
            }
        }
        let first = self.count();
        let mut next = first;
        let mut defs = Vec::with_capacity(from.defs.len());
        for def in from.defs.all() {
            if def.kind == Kind::Extern {
                let other = &others[&def.name];
                let d = other.start.saturating_add(def.before);
                if d >= other.end || self.kind(d) as u32 != def.flags || row(self.arity(d)) != def.of {
                    return Err(BadRecord::Missing);
                }
                defs.push(d);
            } else {
                defs.push(next);
                next += 1;
            }
        }
        drop(others);
        self.defs.added.edit().reserve((next - first) as usize);
        let mut copy = Copier::new(&from, self, defs);
        for d in (0..from.count()).filter(|d| from.kind(*d) != Kind::Extern) {
            let def = copy.facts(d);
            copy.to.define(def);
        }
        drop(copy);
        drop(from);
        self.index();
        Arc::make_mut(&mut self.records)[at].1 = first;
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
            Arc::make_mut(&mut copy.to.known).insert(row.0, row.1);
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
    /// Copy item identities before the types, then write the items after the types in the record.
    items: Vec<u32>,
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
            items: Vec::new(),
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

    /// Names and terms add no list of their own.
    fn list<const N: usize>(&mut self, l: L, copy: impl Fn(&mut Self, [u32; N]) -> [u32; N]) -> L {
        let start = row(self.to.lists.len());
        for &part in self.from.list(l).as_chunks().0 {
            let words = copy(self, part);
            self.to.lists.extend(&words);
        }
        L(start, l.1)
    }

    /// The facts of a definition with the numbers of the other store.
    fn facts(&mut self, d: D) -> Def {
        let (from, def) = (self.from, *self.from.def(d));
        let generics = self.list(def.generics, |c, [name, flag, default]| {
            [c.name(name), flag, c.term(default)]
        });
        let items = from.list(def.items);
        self.items.clear();
        self.items.reserve(items.len());
        if def.kind == Kind::Mod {
            for &[name, d] in items.as_chunks().0 {
                let pair = [self.name(name), self.public(d)];
                self.items.extend(pair);
            }
        } else {
            for &item in items {
                if def.kind != Kind::Impl || self.exported_item(def.of, item) {
                    let item = self.def(item);
                    self.items.push(item);
                }
            }
        }
        let terms = |c: &mut Self, [t]: [T; 1]| [c.term(t)];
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
            generics,
            clauses: self.list(def.clauses, terms),
            bounds: self.list(def.bounds, terms),
            items: self.to.add_list(&self.items),
            ..def
        }
    }

    /// An inherent impl gives public items. A trait impl gives types and methods that refine an `impl Trait`.
    fn exported_item(&self, of: T, item: D) -> bool {
        if of == NO {
            return self.from.flag(item, PUBLIC);
        }
        let item = self.from.def(item);
        match item.kind {
            Kind::Fn if item.of != NO && item.ty != NO => {
                let method = self.from.def(item.of);
                method.kind == Kind::Extern || self.is_opaque(method.ty)
            }
            _ => item.kind == Kind::Type,
        }
    }
}

/// Check that each row of a record names rows that exist, so that no reader needs a check.
fn check(store: &Store, mut known: impl Iterator<Item = [u32; 2]>) -> Result<usize, BadRecord> {
    let (words, defs, lists) = (&store.t.words, &store.defs, &store.lists);
    let is_name = |s: u32| (s as usize) < store.names.spans.len();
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
    let (mut at, mut count) = (0, 0);
    while let Some(&head) = words.get(at) {
        let level = || {
            let (kind, raw, least) = shape(row(at))?;
            let parts = words.range(at + 1, (head >> SIZE) as usize)?;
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
        count += 1;
    }
    let is_term = |t: &u32| levels.get(*t as usize).is_some_and(|l| *l > 0);
    let is_type = |t: &u32| is_term(t) && !is_clause(t);
    let initial = Terms::initial().words.added.linked;
    if words.range(0, initial.len()) != Some(initial.as_slice()) {
        return Err(BadRecord::Table("terms"));
    }
    let list = |l: L| lists.range(l.0 as usize, l.1 as usize);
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
    if !defs.all().enumerate().all(complete) {
        return Err(BadRecord::Table("definitions"));
    }
    if !known.all(|[s, d]| is_name(s) && shape_of(d).is_some()) {
        return Err(BadRecord::Table("known names"));
    }
    Ok(count)
}
