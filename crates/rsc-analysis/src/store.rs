//! One store for each definition and each type. The record of other crates, the source of the crate and the solver
//! share it.
//!
//! A term is a type, a constant or a clause: a head, raw numbers, then terms. Equal terms have one place, so a
//! comparison is one integer comparison. No lifetime is stored, because type inference does not read it.
//!
//! A record holds the definitions of another crate, and [`Store::read`] reads it. Copies share the standard library and the
//! linked records. Each solver adds its own rows.

mod record;

use std::{
    collections::HashMap,
    hash::{BuildHasherDefault, Hasher},
    ops::{Index, IndexMut},
    slice::SliceIndex,
    sync::{Arc, OnceLock},
};

pub use record::{BadRecord, Places, Record};

/// A term: the place of its head in the words.
pub type T = u32;
/// A definition: its row.
pub type D = u32;
/// A name.
pub type S = u32;
/// No term, no definition, no name.
pub const NO: u32 = u32::MAX;

/// The number of a row. A table never holds [`NO`] rows, because the fuel of a body and the source bound it.
pub(crate) fn row(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(NO)
}

/// A hash for keys of one or two numbers.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Fx(u64);

impl Fx {
    fn add(&mut self, w: u64) {
        self.0 = (self.0.rotate_left(5) ^ w).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn of(words: &[u32]) -> u64 {
        let mut hash = Self::default();
        words.iter().for_each(|w| hash.add(u64::from(*w)));
        hash.finish()
    }
}

impl Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            self.add(c.iter().fold(0, |n, b| n << 8 | u64::from(*b)));
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.add(u64::from(n));
    }

    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }

    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }

    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }
}

pub(crate) type Map<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;

/// Two numbers as one key.
pub(crate) fn pair(a: u32, b: u32) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}

/// Link records once. Each solver then writes only to its own part.
#[derive(Clone, Debug, Default)]
struct Added<T> {
    linked: Arc<T>,
    local: Option<T>,
}

impl<T: Clone> Added<T> {
    fn edit(&mut self) -> &mut T {
        self.local.as_mut().unwrap_or_else(|| Arc::make_mut(&mut self.linked))
    }
}

/// Each list or term belongs to one part of the table.
#[derive(Clone, Debug)]
struct Rows<R> {
    shared: Arc<Vec<R>>,
    added: Added<Vec<R>>,
}

impl<R: Copy> Rows<R> {
    fn new(shared: Vec<R>) -> Self {
        Self {
            shared: shared.into(),
            added: Added::default(),
        }
    }

    fn len(&self) -> usize {
        self.shared.len() + self.added.linked.len() + self.added.local.as_ref().map_or(0, Vec::len)
    }

    fn part(&self, i: usize) -> (&[R], usize) {
        let Some(i) = i.checked_sub(self.shared.len()) else {
            return (&self.shared, i);
        };
        match i.checked_sub(self.added.linked.len()) {
            Some(i) => (self.added.local.as_deref().unwrap_or_default(), i),
            None => (&self.added.linked, i),
        }
    }

    fn get(&self, i: usize) -> Option<&R> {
        let (rows, i) = self.part(i);
        rows.get(i)
    }

    fn range(&self, at: usize, len: usize) -> Option<&[R]> {
        let (rows, at) = self.part(at);
        rows.get(at..)?.get(..len)
    }

    fn slice(&self, at: usize, len: usize) -> &[R] {
        self.range(at, len).expect("the rows belong to one table")
    }

    fn extend(&mut self, rows: &[R]) -> u32 {
        let at = row(self.len());
        if !rows.is_empty() {
            self.added.edit().extend_from_slice(rows);
        }
        at
    }

    fn all(&self) -> impl Iterator<Item = &R> {
        self.shared
            .iter()
            .chain(self.added.linked.iter())
            .chain(self.added.local.iter().flatten())
    }
}

impl<R: Copy> Index<usize> for Rows<R> {
    type Output = R;

    fn index(&self, i: usize) -> &R {
        let (rows, i) = self.part(i);
        &rows[i]
    }
}

impl<R: Copy> IndexMut<usize> for Rows<R> {
    fn index_mut(&mut self, i: usize) -> &mut R {
        let end = self.len();
        let rows = self.added.edit();
        let first = end - rows.len();
        &mut rows[i - first]
    }
}

/// A hash table that holds places only. The owner holds the values.
#[derive(Clone, Debug, Default)]
struct Table {
    shared: Arc<[u32]>,
    added: Added<Vec<u32>>,
    count: usize,
}

impl Table {
    /// The shared table of these places.
    fn new(places: impl ExactSizeIterator<Item = u32>, hash: impl Fn(u32) -> u64) -> Self {
        let len = (places.len() * 2).next_power_of_two();
        let mut shared = Arc::from_iter(std::iter::repeat_n(NO, len));
        let slots = Arc::get_mut(&mut shared).expect("only the builder holds the slots");
        for at in places {
            if let Err(free) = Self::probe(slots, hash(at), |_| false) {
                slots[free] = at;
            }
        }
        Self {
            shared,
            ..Self::default()
        }
    }

    /// The place with this hash that `same` accepts, or the free slot. At least half of the slots are free.
    fn probe(slots: &[u32], hash: u64, same: impl Fn(u32) -> bool) -> Result<u32, usize> {
        let mask = slots.len().wrapping_sub(1);
        let mut i = (hash >> 32) as usize & mask;
        loop {
            match slots.get(i) {
                None | Some(&NO) => return Err(i),
                Some(&at) if same(at) => return Ok(at),
                _ => i = (i + 1) & mask,
            }
        }
    }

    fn find(&self, hash: u64, same: impl Fn(u32) -> bool) -> Option<u32> {
        self.added
            .local
            .as_ref()
            .and_then(|slots| Self::probe(slots, hash, &same).ok())
            .or_else(|| Self::probe(&self.added.linked, hash, &same).ok())
            .or_else(|| Self::probe(&self.shared, hash, same).ok())
    }

    /// Add a place that is not in the table. `hash` gives the hash of each place.
    fn add(&mut self, at: u32, hash: impl Fn(u32) -> u64) {
        let slots = self.added.edit();
        let set = |slots: &mut [u32], at| {
            if let Err(free) = Self::probe(slots, hash(at), |_| false) {
                slots[free] = at;
            }
        };
        if self.count * 2 >= slots.len() {
            // A small crate or a single draft often needs at most 32 entries.
            let size = (slots.len() * 2).max(64);
            let old = std::mem::replace(slots, vec![NO; size]);
            old.into_iter().filter(|at| *at != NO).for_each(|at| set(slots, at));
        }
        set(slots, at);
        self.count += 1;
    }

    fn start(&mut self) {
        self.added.local = Some(Vec::new());
        self.count = 0;
    }
}

/// The kind of a term. The comment gives the raw numbers, then the terms.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum K {
    /// The number of a primitive type in [`PRIMS`].
    Prim,
    /// The index and the name of a generic parameter.
    Param,
    /// The number of an inference variable.
    Var,
    /// A struct, an enum or a union: the definition. The arguments.
    Adt,
    /// 1 for `mut`. The type.
    Ref,
    /// 1 for `mut`. The type.
    Ptr,
    /// The element.
    Slice,
    /// The element, the length.
    Array,
    /// The parts.
    Tuple,
    /// The function, or the constructor of a struct or a variant. The arguments.
    FnDef,
    /// 1 for `unsafe`. The output, the inputs.
    FnPtr,
    /// The first byte of a closure or an `async` block, and its number.
    Closure,
    /// The clauses with the self type `This`.
    Dyn,
    /// An associated type or constant, or an opaque type. The arguments.
    Alias,
    /// The self type in the clauses of a `dyn` type.
    This,
    /// Four words of a constant, the lowest one first.
    Val,
    /// Not known. Each answer that needs it stays unknown.
    Error,
    /// The clause `self: Trait<args>`. The trait. The self type, the arguments.
    Is,
    /// The clause `<self as Trait<args>>::Item == value`. The item. The value, the self type, the arguments.
    Gives,
}

impl K {
    /// The flag of a term of this kind and of each term that holds it.
    fn flag(self) -> u32 {
        match self {
            Self::Var => VAR,
            Self::Param => PARAM,
            Self::Alias => ALIAS,
            Self::This => THIS,
            Self::Error => ERROR,
            Self::Closure => CLOSURE,
            _ => 0,
        }
    }
}

/// Each kind with the number of its raw numbers and the least number of its terms.
const KINDS: [(K, u8, u8); 19] = [
    (K::Prim, 1, 0),
    (K::Param, 2, 0),
    (K::Var, 1, 0),
    (K::Adt, 1, 0),
    (K::Ref, 1, 1),
    (K::Ptr, 1, 1),
    (K::Slice, 0, 1),
    (K::Array, 0, 2),
    (K::Tuple, 0, 0),
    (K::FnDef, 1, 0),
    (K::FnPtr, 1, 1),
    (K::Closure, 2, 0),
    (K::Dyn, 0, 1),
    (K::Alias, 1, 0),
    (K::This, 0, 0),
    (K::Val, 4, 0),
    (K::Error, 0, 0),
    (K::Is, 1, 1),
    (K::Gives, 1, 2),
];

// A term holds an inference variable, a parameter, an alias, `This`, an unknown part or a closure. The bits stand in its
// head.
pub(crate) const VAR: u32 = 1 << 5;
pub(crate) const PARAM: u32 = 1 << 6;
pub(crate) const ALIAS: u32 = 1 << 7;
pub(crate) const THIS: u32 = 1 << 8;
pub(crate) const ERROR: u32 = 1 << 9;
pub(crate) const CLOSURE: u32 = 1 << 10;
const FLAGS: u32 = VAR | PARAM | ALIAS | THIS | ERROR | CLOSURE;
/// The size of a term starts at this bit of its head.
const SIZE: u32 = 11;

/// The primitive types in the order of their numbers.
pub const PRIMS: [&str; 20] = [
    "bool", "char", "i8", "i16", "i32", "i64", "i128", "isize", "u8", "u16", "u32", "u64", "u128", "usize", "f16",
    "f32", "f64", "f128", "!", "str",
];
pub(crate) const BOOL: u32 = 0;
pub(crate) const CHAR: u32 = 1;
pub(crate) const I8: u32 = 2;
pub(crate) const I32: u32 = 4;
pub(crate) const ISIZE: u32 = 7;
pub(crate) const U8: u32 = 8;
pub(crate) const U32: u32 = 10;
pub(crate) const USIZE: u32 = 13;
pub(crate) const F16: u32 = 14;
pub(crate) const F64: u32 = 16;
pub(crate) const F128: u32 = 17;
pub(crate) const NEVER: u32 = 18;
pub(crate) const STR: u32 = 19;

/// The number of a primitive type with this name.
pub(crate) fn primitive(name: &str) -> Option<u32> {
    PRIMS.iter().position(|p| *p == name).map(row)
}

/// A primitive type at a resolved path in the standard library.
pub(crate) fn primitive_path(path: &str) -> Option<u32> {
    match path.rsplit_once("::")? {
        ("std::primitive" | "core::primitive", name) => primitive(name),
        _ => None,
    }
}

/// The flag of a constant parameter in [`Def::generics`], with the number of its type.
pub const fn constant_flag(ty: Option<u32>) -> u32 {
    match ty {
        Some(ty) => 1 | (ty + 1) << 2,
        None => 1,
    }
}

/// The type of a constant parameter with a flag.
pub(crate) fn constant_type(flag: u32) -> Option<u32> {
    (flag >> 2).checked_sub(1)
}

/// The terms. The first ones are the primitive types, in their order, then `ERROR`, `UNIT` and `THIS`, so their places
/// are known.
#[derive(Clone, Debug)]
pub struct Terms {
    words: Rows<u32>,
    table: Table,
    /// The local slots of the definitions while the editor adds terms for one draft.
    definitions: Vec<u32>,
    stack: Vec<u32>,
}

impl Terms {
    /// The unknown type.
    pub const ERROR: T = Self::prim(STR + 1);
    /// The type `()`.
    pub const UNIT: T = Self::ERROR + 1;
    /// The self type in the clauses of a `dyn` type.
    pub const THIS: T = Self::UNIT + 1;

    /// The terms without their table.
    fn new(words: Vec<u32>) -> Self {
        Self {
            words: Rows::new(words),
            table: Table::default(),
            definitions: Vec::new(),
            stack: Vec::new(),
        }
    }

    /// Keep the slots of the definitions separate. A draft can then drop its slots without indexing the definitions again.
    pub(crate) fn keep(&mut self) -> (usize, usize) {
        self.definitions = std::mem::take(self.table.added.edit());
        self.table.count = 0;
        self.stack = Vec::new();
        let words = self.words.added.edit();
        (words.len(), words.capacity())
    }

    /// Drop the terms of the draft and return any extra space that its words needed.
    pub(crate) fn release(&mut self, (len, capacity): (usize, usize)) {
        let words = self.words.added.edit();
        words.truncate(len);
        words.shrink_to(capacity);
        self.table.start();
        self.stack = Vec::new();
    }

    /// Each store starts with these terms at fixed positions.
    fn initial() -> Self {
        let mut terms = Self::new(Vec::new());
        for p in 0..row(PRIMS.len()) {
            terms.make(K::Prim, &[p], &[]);
        }
        for kind in [K::Error, K::Tuple, K::This] {
            terms.make(kind, &[], &[]);
        }
        terms
    }

    /// Validation already counted the term heads and checked their lengths.
    fn index(&mut self, count: usize) {
        let mut at = 0;
        let places = (0..count).map(|_| {
            let t = row(at);
            at += 1 + self.len(t);
            t
        });
        self.table = Table::new(places, |t| self.hash(t));
    }

    /// A primitive type.
    #[must_use]
    pub const fn prim(p: u32) -> T {
        p * 2
    }

    fn hash(&self, t: T) -> u64 {
        Fx::of(self.words.slice(t as usize, 1 + self.len(t)))
    }

    /// The raw numbers and the terms.
    fn parts(&self, t: T) -> &[u32] {
        self.words.slice(t as usize + 1, self.len(t))
    }

    /// The number of raw numbers and terms.
    pub(crate) fn len(&self, t: T) -> usize {
        (self.words[t as usize] >> SIZE) as usize
    }

    /// The number of words of all terms.
    #[must_use]
    pub fn size(&self) -> usize {
        self.words.len()
    }

    fn shape(&self, t: T) -> (K, u8, u8) {
        KINDS[(self.words[t as usize] & 31) as usize]
    }

    /// The kind of a term.
    #[must_use]
    pub fn kind(&self, t: T) -> K {
        self.shape(t).0
    }

    pub(crate) fn has(&self, t: T, flags: u32) -> bool {
        self.words[t as usize] & flags != 0
    }

    /// The number of raw numbers.
    pub(crate) fn raw(&self, t: T) -> usize {
        self.shape(t).1.into()
    }

    /// The raw number or the term with this index.
    pub(crate) fn word(&self, t: T, i: usize) -> u32 {
        self.words[t as usize + 1 + i]
    }

    /// The first raw number: a definition for most kinds.
    #[must_use]
    pub fn def(&self, t: T) -> u32 {
        self.word(t, 0)
    }

    /// The terms of a term.
    #[must_use]
    pub fn args(&self, t: T) -> &[T] {
        &self.parts(t)[self.raw(t)..]
    }

    /// The term with this index. A term that is not there is not known.
    #[must_use]
    pub fn arg(&self, t: T, i: usize) -> T {
        self.args(t).get(i).copied().unwrap_or(Self::ERROR)
    }

    /// The number of a primitive type.
    pub(crate) fn number(&self, t: T) -> Option<u32> {
        (self.kind(t) == K::Prim).then(|| self.def(t))
    }

    /// The first word of a new term on the stack.
    pub(crate) fn begin(&self) -> usize {
        self.stack.len()
    }

    pub(crate) fn push(&mut self, w: u32) {
        self.stack.push(w);
    }

    /// The term of the words from `base`, which leave the stack.
    pub(crate) fn finish(&mut self, base: usize, kind: K) -> T {
        let parts = &self.stack[base..];
        let terms = parts[KINDS[kind as usize].1.into()..].iter();
        let flags = terms.fold(kind.flag(), |f, t| f | self.words[*t as usize] & FLAGS);
        let head = kind as u32 | flags | row(parts.len()) << SIZE;
        let mut hash = Fx::default();
        hash.add(u64::from(head));
        parts.iter().for_each(|w| hash.add(u64::from(*w)));
        // An equal head gives an equal size.
        let same = |at: u32| {
            let at = at as usize;
            self.words[at] == head && self.words.slice(at + 1, parts.len()) == parts
        };
        let hash = hash.finish();
        let found = self
            .table
            .find(hash, same)
            .or_else(|| Table::probe(&self.definitions, hash, same).ok());
        let at = found.unwrap_or_else(|| {
            let at = row(self.words.len());
            let words = self.words.added.edit();
            words.reserve(1 + parts.len());
            words.push(head);
            words.extend_from_slice(parts);
            let words = &self.words;
            let hash = |at: u32| Fx::of(words.slice(at as usize, 1 + (words[at as usize] >> SIZE) as usize));
            self.table.add(at, hash);
            at
        });
        self.stack.truncate(base);
        at
    }

    /// The term with this kind, these raw numbers and these terms.
    pub fn make(&mut self, kind: K, raw: &[u32], args: &[T]) -> T {
        let base = self.begin();
        self.stack.extend_from_slice(raw);
        self.stack.extend_from_slice(args);
        self.finish(base, kind)
    }

    /// Copy a range of immutable arguments directly to the term under construction.
    pub(crate) fn push_args(&mut self, t: T, range: impl SliceIndex<[T], Output = [T]>) {
        let parts = self.words.slice(t as usize + 1, self.len(t));
        self.stack.extend_from_slice(&parts[self.raw(t)..][range]);
    }

    /// Start with the given words and take the remaining arguments from an existing term.
    pub(crate) fn with_args(&mut self, kind: K, prefix: &[u32], t: T, range: impl SliceIndex<[T], Output = [T]>) -> T {
        let base = self.begin();
        self.stack.extend_from_slice(prefix);
        self.push_args(t, range);
        self.finish(base, kind)
    }

    /// A constant.
    pub fn value(&mut self, n: u128) -> T {
        let words = n.to_le_bytes();
        let words = words.as_chunks().0.iter().map(|w| u32::from_le_bytes(*w));
        let base = self.begin();
        self.stack.extend(words);
        self.finish(base, K::Val)
    }

    /// The number of a constant.
    pub(crate) fn number_of(&self, t: T) -> Option<u128> {
        let words = self.parts(t).iter().rev();
        (self.kind(t) == K::Val).then(|| words.fold(0, |n, w| n << 32 | u128::from(*w)))
    }

    pub(crate) fn reference(&mut self, mutable: bool, t: T) -> T {
        self.make(K::Ref, &[mutable.into()], &[t])
    }

    /// Replace each parameter by the argument of `by` at its index.
    pub(crate) fn subst(&mut self, t: T, by: T) -> T {
        if !self.has(t, PARAM) {
            return t;
        }
        if self.kind(t) == K::Param {
            return self.arg(by, self.def(t) as usize);
        }
        self.each(t, |terms, w| terms.subst(w, by))
    }

    /// Replace `This` by `by`.
    pub(crate) fn this_is(&mut self, t: T, by: T) -> T {
        match self.kind(t) {
            K::This => by,
            K::Dyn => t,
            _ if !self.has(t, THIS) => t,
            _ => self.each(t, |terms, w| terms.this_is(w, by)),
        }
    }

    /// The term with each of its terms replaced.
    fn each(&mut self, t: T, mut f: impl FnMut(&mut Self, T) -> T) -> T {
        let (base, raw, kind) = (self.begin(), self.raw(t), self.kind(t));
        for i in 0..self.len(t) {
            let w = self.word(t, i);
            let w = if i < raw { w } else { f(self, w) };
            self.push(w);
        }
        self.finish(base, kind)
    }
}

/// The names. Equal names have one number.
#[derive(Clone, Debug)]
pub struct Names {
    text: Rows<u8>,
    spans: Rows<[u32; 2]>,
    table: Table,
}

impl Names {
    /// The names without their table.
    fn new(text: Vec<u8>, spans: Vec<[u32; 2]>) -> Self {
        Self {
            text: Rows::new(text),
            spans: Rows::new(spans),
            table: Table::default(),
        }
    }

    fn index(&mut self) {
        self.table = Table::new(0..row(self.spans.len()), |s| Self::hash(self.bytes(s)));
    }

    fn hash(text: &[u8]) -> u64 {
        let mut h = Fx::default();
        h.write(text);
        h.finish()
    }

    fn bytes(&self, s: S) -> &[u8] {
        let [lo, hi] = self.spans[s as usize];
        self.text.slice(lo as usize, (hi - lo) as usize)
    }

    /// The text of a name.
    #[must_use]
    pub fn text(&self, s: S) -> &str {
        std::str::from_utf8(self.bytes(s)).unwrap_or("")
    }

    pub(crate) fn find(&self, text: &str) -> Option<S> {
        let text = text.as_bytes();
        self.table.find(Self::hash(text), |s| self.bytes(s) == text)
    }

    /// The number of a name.
    pub fn add(&mut self, text: &str) -> S {
        self.find(text).unwrap_or_else(|| {
            let lo = self.text.extend(text.as_bytes());
            let s = self.spans.extend(&[[lo, row(self.text.len())]]);
            let (all, spans) = (&self.text, &self.spans);
            self.table.add(s, |s| {
                let [lo, hi] = spans[s as usize];
                Self::hash(all.slice(lo as usize, (hi - lo) as usize))
            });
            s
        })
    }
}

/// The kind of a definition. The comment gives the meaning of its fields.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Kind {
    /// A module or a crate. The items are pairs of a name and a definition.
    Mod,
    /// The items are the fields.
    Struct,
    /// The items are the fields.
    Union,
    /// The items are the variants.
    Enum,
    /// The items are the fields.
    Variant,
    /// A field of a struct, a union or a variant.
    Field,
    /// The bounds are the supertraits. The items are the associated items.
    Trait,
    /// An alias or an associated type. The bounds are those of the associated type.
    Type,
    /// The type is a [`K::FnPtr`].
    Fn,
    /// A constant, also of a trait or an impl.
    Const,
    /// A static.
    Static,
    /// The type is the self type, `of` the trait clause. The items are the associated items.
    Impl,
    /// The bounds of an `impl Trait`.
    Opaque,
    /// A definition that no type needs.
    Other,
    /// A macro that a call with `!` names. Only the items of a module name it. `of` is the name that holds its rules, or
    /// [`NO`] when they are not known.
    Macro,
    /// Only in a record: the definition of another one. The name is the one of that record, and `before` is the row.
    Extern,
}

const DEF_KINDS: [Kind; 16] = [
    Kind::Mod,
    Kind::Struct,
    Kind::Union,
    Kind::Enum,
    Kind::Variant,
    Kind::Field,
    Kind::Trait,
    Kind::Type,
    Kind::Fn,
    Kind::Const,
    Kind::Static,
    Kind::Impl,
    Kind::Opaque,
    Kind::Other,
    Kind::Macro,
    Kind::Extern,
];

/// The function takes `self`.
pub const METHOD: u32 = 1;
/// The fields have no names, or there are none and no braces.
pub const TUPLE: u32 = 1 << 1;
/// A struct or a variant without fields and without braces.
pub const UNIT: u32 = 1 << 2;
/// `impl !Trait`.
pub const NEGATIVE: u32 = 1 << 3;
/// An auto trait.
pub const AUTO: u32 = 1 << 4;
/// Each crate can name the definition.
pub const PUBLIC: u32 = 1 << 5;
/// The trait gives a value.
pub const DEFAULT: u32 = 1 << 6;
/// A definition of the crate itself.
pub const LOCAL: u32 = 1 << 7;
/// The definition needs an unstable feature.
pub const UNSTABLE: u32 = 1 << 8;
/// `#[rustc_skip_during_method_dispatch(array)]`.
pub const SKIP_ARRAY: u32 = 1 << 9;
/// `#[rustc_skip_during_method_dispatch(boxed_slice)]`.
pub const SKIP_BOXED: u32 = 1 << 10;
/// An impl has an unknown trait.
pub(crate) const DARK: u32 = 1 << 11;
/// An item of an `extern` block.
pub(crate) const FOREIGN: u32 = 1 << 12;
/// A macro that is not known can give the type or the trait more impls. The crate of such a root module can have more
/// traits and impls.
pub(crate) const OPEN: u32 = 1 << 13;
/// Two bits from here on hold the number of lifetime parameters, where 3 stands for each larger number. The root module of
/// a crate has its edition there.
pub const LIFETIME: u32 = 1 << 14;
/// `#[rustc_insignificant_dtor]`: only the arguments of the type can make its drop count.
pub const FREES: u32 = 1 << 16;
/// `#[doc(hidden)]`: only the code of a macro names the definition.
pub const HIDDEN: u32 = 1 << 17;
/// The definition has a bound whose trait is not known, so its parameters, or its type, can have more traits.
pub(crate) const VAGUE: u32 = 1 << 18;
/// A pattern restricts the valid bit patterns of the field beyond its recorded type.
pub const RESTRICTED: u32 = 1 << 19;
/// One unit of the packing limit. Zero means ordinary alignment.
pub(crate) const PACKED: u32 = 1 << 20;
/// The three bits that store one plus the base-two logarithm of the packing limit.
pub const PACKING: u32 = 7 * PACKED;

/// Encode the alignment cap in bytes. No scalar in the size calculation needs more than 16 bytes.
#[must_use]
pub fn packing(bytes: u64) -> u32 {
    let power = if bytes.is_power_of_two() {
        bytes.trailing_zeros().min(4)
    } else {
        0
    };
    (power + 1) * PACKED
}

/// Some words of the lists of a store: the first one and their number.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct L(u32, u32);

impl L {
    fn in_rows(self, lists: &Rows<u32>) -> &[u32] {
        if self.1 == 0 {
            return &[];
        }
        lists.slice(self.0 as usize, self.1 as usize)
    }
}

/// One definition.
#[derive(Clone, Copy, Debug)]
pub struct Def {
    /// The kind, which gives the meaning of the other fields.
    pub kind: Kind,
    /// Its properties, such as [`METHOD`].
    pub flags: u32,
    /// Its name, or [`NO`].
    pub name: S,
    /// The definition that holds it, or [`NO`]. Its row is smaller.
    pub parent: D,
    /// The trait clause of an impl, the trait item of an item of an impl, or the rules of a macro.
    pub of: u32,
    /// Its type, or [`NO`].
    pub ty: T,
    /// The first byte of the name of a definition of the crate.
    pub place: u32,
    /// The number of generic parameters of the parents.
    pub before: u32,
    /// For each parameter: its name, 2 for an `impl Trait` or the [flag of a constant](constant_flag), and its default.
    pub generics: L,
    /// The where clauses.
    pub clauses: L,
    /// The clauses that hold for each value of the definition.
    pub bounds: L,
    /// The definitions that it holds.
    pub items: L,
}

impl Def {
    /// A definition without facts.
    #[must_use]
    pub fn new(kind: Kind, name: S, parent: D) -> Self {
        let l = L(0, 0);
        Self {
            kind,
            flags: 0,
            name,
            parent,
            of: NO,
            ty: NO,
            place: NO,
            before: 0,
            generics: l,
            clauses: l,
            bounds: l,
            items: l,
        }
    }
}

/// Public names in definition order. The shortest path to each definition comes first.
#[derive(Clone, Debug, Default)]
pub(crate) struct Paths(pub(crate) Arc<[(D, D, S)]>);

/// Only a completion on a type or a value needs this index.
#[derive(Clone, Debug)]
pub(crate) struct Holders {
    inherent: Box<[(u32, D)]>,
    /// The trait and name of each stable method in declaration order.
    pub(crate) methods: Box<[(D, S)]>,
}

impl Holders {
    pub(crate) fn inherent(&self, key: u32) -> impl Iterator<Item = D> {
        let start = self.inherent.partition_point(|item| item.0 < key);
        self.inherent[start..]
            .iter()
            .take_while(move |item| item.0 == key)
            .map(|item| item.1)
    }
}

/// The derived tables. A record does not hold them.
#[derive(Clone, Debug, Default)]
struct Tables {
    /// The first impl of a trait for a key of the self type. The key `NO` has the blanket impls.
    impls: Map<u64, D>,
    /// The first item of the inherent impls, by the key of the self type and the name.
    inherent: Map<u64, D>,
    /// The first item of the traits, by name.
    of_traits: Map<S, D>,
    /// The type and the value that a name of a module, an enum or a trait gives.
    children: Map<u64, [D; 2]>,
    holders: OnceLock<Holders>,
    paths: OnceLock<(Vec<D>, Paths)>,
}

impl Tables {
    fn name_items(&mut self, d: D, defs: &Rows<Def>, lists: &Rows<u32>) {
        for &item in defs[d as usize].items.in_rows(lists) {
            self.children.insert(pair(d, defs[item as usize].name), [item; 2]);
        }
    }

    fn invalidate(&mut self) {
        self.holders.take();
        self.paths.take();
    }
}

/// The definitions, their types and their names.
#[derive(Clone, Debug)]
pub struct Store {
    /// The terms.
    pub t: Terms,
    /// The names.
    pub names: Names,
    defs: Rows<Def>,
    lists: Rows<u32>,
    /// The definitions that the compiler knows by name, then the root of each crate.
    known: Arc<Map<S, D>>,
    /// Each record and its first definition. [`NO`] marks a failed record or a crate without a name.
    records: Arc<Vec<(S, D)>>,
    shared: Arc<Tables>,
    added: Added<Tables>,
    /// The next definition with the same key in `impls`, `inherent` or `of_traits`. Each one has at most one key.
    next: Rows<D>,
}

impl Default for Store {
    fn default() -> Self {
        Self::new(
            Terms::initial(),
            Names::new(Vec::new(), Vec::new()),
            Vec::new(),
            Vec::new(),
        )
    }
}

impl Store {
    /// The rows before the store builds the derived tables.
    fn new(t: Terms, names: Names, defs: Vec<Def>, lists: Vec<u32>) -> Self {
        Self {
            t,
            names,
            defs: Rows::new(defs),
            lists: Rows::new(lists),
            known: Arc::default(),
            records: Arc::default(),
            shared: Arc::default(),
            added: Added::default(),
            next: Rows::new(Vec::new()),
        }
    }

    /// The store with its tables, which its copies share.
    fn indexed(mut self, count: usize) -> Self {
        self.t.index(count);
        self.names.index();
        self.index();
        self.shared = std::mem::take(&mut self.added.linked);
        self.next.shared = std::mem::take(&mut self.next.added.linked);
        self
    }

    /// The words of a list.
    #[must_use]
    pub fn list(&self, l: L) -> &[u32] {
        l.in_rows(&self.lists)
    }

    /// A new list.
    pub fn add_list(&mut self, words: &[u32]) -> L {
        L(self.lists.extend(words), row(words.len()))
    }

    /// Change the flag of a generic parameter of a definition, which is `part` 1, or the default, which is `part` 2.
    pub(crate) fn set_generic(&mut self, d: D, i: usize, part: usize, value: u32) {
        let l = self.def(d).generics;
        self.lists[l.0 as usize + i * 3 + part] = value;
    }

    /// Add a definition.
    pub fn define(&mut self, def: Def) -> D {
        self.defs.extend(&[def])
    }

    /// The number of definitions.
    pub fn count(&self) -> u32 {
        row(self.defs.len())
    }

    /// A definition.
    #[must_use]
    pub fn def(&self, d: D) -> &Def {
        &self.defs[d as usize]
    }

    /// A definition of this store, to change its facts.
    pub fn change(&mut self, d: D) -> &mut Def {
        if self.added.local.is_none() && !self.records.is_empty() {
            self.added.edit().invalidate();
        }
        &mut self.defs[d as usize]
    }

    pub(crate) fn kind(&self, d: D) -> Kind {
        self.def(d).kind
    }

    pub(crate) fn flag(&self, d: D, flag: u32) -> bool {
        self.def(d).flags & flag != 0
    }

    pub(crate) fn text(&self, d: D) -> &str {
        match self.def(d).name {
            NO => "",
            s => self.names.text(s),
        }
    }

    /// The items of a definition.
    pub(crate) fn items(&self, d: D) -> &[D] {
        self.list(self.def(d).items)
    }

    /// The number of generic parameters, with those of the parents.
    pub(crate) fn arity(&self, d: D) -> usize {
        let def = self.def(d);
        (def.before + def.generics.1 / 3) as usize
    }

    /// The number of lifetime parameters that rustc counts, where 3 stands for each larger number.
    pub(crate) fn lifetimes(&self, d: D) -> u32 {
        (self.def(d).flags / LIFETIME) & 3
    }

    /// Give a definition the name that [`Store::known`] finds: the name of a lang item, or `crate` and the name of a
    /// crate for its root.
    pub fn know(&mut self, name: &str, d: D) {
        let name = self.names.add(name);
        Arc::make_mut(&mut self.known).entry(name).or_insert(d);
    }

    /// Whether a path leads into a crate that [`Self::know`] has without a definition: a crate of procedural macros.
    pub(crate) fn is_empty(&self, path: &str) -> bool {
        let name = path.split("::").next().unwrap_or(path);
        let name = self.names.find(&format!("crate {name}"));
        name.and_then(|name| self.known.get(&name)) == Some(&NO)
    }

    /// Whether a crate is not known, or can have more items than its record. A path starts with its name.
    pub(crate) fn lacks(&self, path: &str) -> bool {
        match self.path(path.split("::").next().unwrap_or(path), false) {
            NO => !self.is_empty(path),
            root => self.flag(root, OPEN),
        }
    }

    /// The definitions of the crate itself start here.
    pub(crate) fn start(&mut self) -> D {
        let first = self.count();
        if self.added.local.is_some() {
            Arc::make_mut(&mut self.records).push((NO, first));
            return first;
        }
        self.t.words.added.local = Some(Vec::new());
        self.t.table.start();
        self.names.spans.added.local = Some(Vec::new());
        self.names.text.added.local = Some(Vec::new());
        self.names.table.start();
        self.defs.added.local = Some(Vec::new());
        self.lists.added.local = Some(Vec::new());
        self.next.added.local = Some(Vec::new());
        self.added.local = Some(Tables::default());
        first
    }

    fn records(&self) -> impl Iterator<Item = (S, D)> {
        let local = self
            .defs
            .added
            .local
            .as_ref()
            .map(|defs| (NO, self.count() - row(defs.len())));
        self.records.iter().copied().chain(local)
    }

    /// The first definition of the crate of a definition, and the first one that this crate cannot name, because it does
    /// not know the crates that use it.
    pub(crate) fn krate(&self, d: D) -> (D, D) {
        self.records().fold((0, NO), |(start, end), (_, first)| {
            if first <= d {
                (start.max(first), end)
            } else {
                (start, end.min(first))
            }
        })
    }

    /// The name of the record that holds a definition, and the number of the definition there. The last record that starts
    /// before the definition holds it. The standard library and the crate itself have no name.
    #[must_use]
    pub fn recorded(&self, d: D) -> (S, u32) {
        let records = self.records().filter(|r| r.1 <= d);
        let (name, first) = records.max_by_key(|r| r.1).unwrap_or((NO, 0));
        (name, d - first)
    }

    /// The definition that the compiler knows by this name, or [`NO`].
    #[must_use]
    pub fn known(&self, name: &str) -> D {
        self.names
            .find(name)
            .and_then(|s| self.known.get(&s))
            .copied()
            .unwrap_or(NO)
    }

    /// The definition at a path from the root of a crate. With `value`, a function or a constant wins over a type. The
    /// imports `use a::{a, X}` give `a::a::X`. When `a::a` is only a macro or a function, `a` is still the crate. In the
    /// output of a macro of another crate, `$` and the number of the root module name that crate.
    pub(crate) fn path(&self, path: &str, value: bool) -> D {
        match path.rsplit_once("::") {
            Some((module, name)) => self.child(self.opened(module), name, value),
            None => self.opened(path),
        }
    }

    /// The definition at a path that a name follows.
    fn opened(&self, path: &str) -> D {
        let mut parts = path.split("::");
        let first = parts.next().unwrap_or_default();
        let root = match first.strip_prefix('$').map(str::parse) {
            Some(Ok(root)) if self.records().any(|(_, first)| first == root) => root,
            _ => self.known(&format!("crate {first}")),
        };
        parts.fold(root, |at, part| {
            let [ty, value] = self
                .names
                .find(part)
                .and_then(|s| self.children(at, s))
                .unwrap_or([NO; 2]);
            if ty != NO {
                ty
            } else if part == first && root != NO && !self.flag(root, OPEN) {
                root
            } else {
                value
            }
        })
    }

    /// Each definition at a path from the root of a crate: a type, a value and a macro can have one name.
    pub(crate) fn paths(&self, path: &str) -> Vec<D> {
        let (module, name) = path.rsplit_once("::").unwrap_or_default();
        let (module, name) = (self.opened(module), self.names.find(name));
        let mut found = vec![self.path(path, false)];
        if module != NO && self.kind(module) == Kind::Mod {
            let named = self
                .items(module)
                .as_chunks()
                .0
                .iter()
                .filter(|[own, _]| Some(*own) == name);
            found = named.map(|[_, d]| *d).collect();
        }
        found.retain(|d| *d != NO);
        found
    }

    /// The namespace of a definition: 0 for a type, 1 for a value, 2 for a macro.
    pub(crate) fn space(&self, d: D) -> u8 {
        match self.kind(d) {
            Kind::Fn | Kind::Const | Kind::Static => 1,
            Kind::Macro => 2,
            _ => 0,
        }
    }

    /// Whether the name of a definition is also the one of a value: that of a constructor, a function or a constant.
    pub(crate) fn is_value(&self, d: D) -> bool {
        self.space(d) == 1 || self.kind(d) == Kind::Variant || self.flag(d, TUPLE | UNIT)
    }

    pub(crate) fn child(&self, at: D, name: &str, value: bool) -> D {
        let found = self.names.find(name).and_then(|s| self.children(at, s));
        let [ty, val] = found.unwrap_or([NO; 2]);
        if value && val != NO || ty == NO { val } else { ty }
    }

    // The derived tables.

    /// Reuse paths only for the same ordered roots. A different prelude or extern list gets its own paths.
    pub(crate) fn public_paths(&self, roots: &[D], build: impl Fn() -> Paths) -> Paths {
        let (held, paths) = self.added.linked.paths.get_or_init(|| (roots.to_vec(), build()));
        if held == roots { paths.clone() } else { build() }
    }

    /// Discover methods once per part, in definition order.
    pub(crate) fn holders(&self) -> impl Iterator<Item = &Holders> {
        let std = row(self.defs.shared.len());
        let linked = std + row(self.defs.added.linked.len());
        let parts = [(0..std, &*self.shared), (std..linked, &*self.added.linked)];
        let local = self.added.local.as_ref().map(|tables| (linked..self.count(), tables));
        parts.into_iter().chain(local).map(|(range, tables)| {
            tables.holders.get_or_init(|| {
                let (mut inherent, mut methods) = (Vec::new(), Vec::new());
                let defs = self.defs.slice(range.start as usize, range.len());
                for (d, def) in range.zip(defs) {
                    match def.kind {
                        Kind::Impl if def.of == NO && def.ty != NO => inherent.push((self.key(def.ty), d)),
                        Kind::Trait => {
                            let items = self.list(def.items).iter().map(|item| self.def(*item));
                            let stable =
                                items.filter(|item| item.flags & (METHOD | UNSTABLE) == METHOD && item.name != NO);
                            methods.extend(stable.map(|item| (d, item.name)));
                        }
                        _ => {}
                    }
                }
                inherent.sort_unstable();
                Holders {
                    inherent: inherent.into(),
                    methods: methods.into(),
                }
            })
        })
    }

    /// The newest entry for a key, including earlier records and the standard library.
    fn entry<T: Copy>(&self, find: impl Fn(&Tables) -> Option<&T>) -> Option<T> {
        self.added
            .local
            .as_ref()
            .and_then(&find)
            .or_else(|| find(&self.added.linked))
            .or_else(|| find(&self.shared))
            .copied()
    }

    /// The type and the value that a name of a module, an enum or a trait gives.
    pub(crate) fn children(&self, at: D, name: S) -> Option<[D; 2]> {
        self.entry(|tables| tables.children.get(&pair(at, name)))
    }

    /// The definitions behind the first one with a key.
    fn chain(&self, first: Option<D>) -> impl Iterator<Item = D> {
        std::iter::successors(first, |d| Some(self.next[*d as usize]).filter(|d| *d != NO))
    }

    /// The impls of a trait for a key of the self type.
    pub(crate) fn impls(&self, of: D, key: u32) -> impl Iterator<Item = D> {
        self.chain(self.entry(|tables| tables.impls.get(&pair(of, key))))
    }

    /// The items with this name of the inherent impls for a key of the self type.
    pub(crate) fn inherent(&self, key: u32, name: S) -> impl Iterator<Item = D> {
        self.chain(self.entry(|tables| tables.inherent.get(&pair(key, name))))
    }

    /// The items with this name of the traits.
    pub(crate) fn of_traits(&self, name: S) -> impl Iterator<Item = D> {
        self.chain(self.entry(|tables| tables.of_traits.get(&name)))
    }

    /// The key of the head of a type: equal keys can match. `NO` can match each type.
    pub(crate) fn key(&self, t: T) -> u32 {
        let of = self.t.kind(t);
        match of {
            K::Prim => self.t.def(t),
            K::Ref => 100 + self.t.def(t),
            K::Ptr => 102 + self.t.def(t),
            K::Slice => 104,
            K::Array => 105,
            K::FnDef => 106,
            K::FnPtr => 107,
            K::Closure => 108,
            K::This => 109,
            K::Tuple => 110 + row(self.t.len(t)).min(800),
            K::Adt => 1000 + self.t.def(t),
            K::Dyn => 1 << 31 | self.t.def(self.t.arg(t, 0)),
            _ => NO,
        }
    }

    /// The names that a trait or an enum gives.
    pub(crate) fn name_items(&mut self, d: D) {
        self.added.edit().name_items(d, &self.defs, &self.lists);
    }

    /// Add the definitions since the last call to the derived tables.
    pub(crate) fn index(&mut self) {
        let first = self.next.len();
        if first == self.defs.len() {
            return;
        }
        // Take the writable tables once. Earlier tables still supply the tails of the chains.
        let mut tables = std::mem::take(self.added.edit());
        tables.invalidate();
        let mut next = std::mem::take(self.next.added.edit());
        let offset = first - next.len();
        next.resize(self.defs.len() - offset, NO);
        for i in first..self.defs.len() {
            let (d, def) = (row(i), self.defs[i]);
            match def.kind {
                Kind::Impl if def.of != NO => {
                    let key = pair(self.t.def(def.of), self.key(def.ty));
                    let old = tables.impls.insert(key, d);
                    next[i - offset] = old.or_else(|| self.entry(|t| t.impls.get(&key))).unwrap_or(NO);
                }
                Kind::Impl if def.ty != NO && def.flags & DARK == 0 => {
                    let of = self.key(def.ty);
                    for &item in def.items.in_rows(&self.lists) {
                        let key = pair(of, self.def(item).name);
                        let old = tables.inherent.insert(key, item);
                        next[item as usize - offset] =
                            old.or_else(|| self.entry(|t| t.inherent.get(&key))).unwrap_or(NO);
                    }
                }
                Kind::Trait => {
                    tables.name_items(d, &self.defs, &self.lists);
                    for &item in def.items.in_rows(&self.lists) {
                        let name = self.def(item).name;
                        let old = tables.of_traits.insert(name, item);
                        next[item as usize - offset] =
                            old.or_else(|| self.entry(|t| t.of_traits.get(&name))).unwrap_or(NO);
                    }
                }
                Kind::Enum => tables.name_items(d, &self.defs, &self.lists),
                Kind::Mod => {
                    for &[name, item] in def.items.in_rows(&self.lists).as_chunks().0 {
                        let (of, space) = (*self.def(item), self.space(item));
                        if space == 2 {
                            continue;
                        }
                        let slot = tables.children.entry(pair(d, name)).or_insert([NO; 2]);
                        match of.kind {
                            // Another item with the name leaves only the type or the value.
                            Kind::Struct | Kind::Variant if of.flags & (TUPLE | UNIT) != 0 => {
                                slot.iter_mut().filter(|d| **d == NO).for_each(|d| *d = item);
                            }
                            _ => slot[usize::from(space)] = item,
                        }
                    }
                }
                _ => {}
            }
        }
        *self.next.added.edit() = next;
        *self.added.edit() = tables;
    }
}
