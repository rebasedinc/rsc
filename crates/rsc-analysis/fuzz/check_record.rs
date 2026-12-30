//! Each 8 bytes change one word in each note of the record of a crate: the place of the word, then its new value,
//! little-endian. The types give an error, or another crate can use them, and a third crate can use the record of that
//! one. The places give a place or none.

use std::sync::OnceLock;

use rsc_analysis::{
    Source, Types,
    store::{BadRecord, Places, Record, Store},
    typed,
};
use rsc_resolve::{Crate, Input, expand::Expanded};
use rsc_syntax::Edition;

/// A crate with each kind of definition and type.
const USED: &str = r#"
pub use shapes::{Form as Shape, *};
pub use std::collections::HashMap as Table;
mod shapes {
    use std::{fmt::Debug, future::Future};
    pub struct Point<T = f64, const N: usize = 2> { pub parts: [T; N], name: Option<&'static str> }
    impl<T: Copy, const N: usize> Point<T, N> {
        pub const SIZE: usize = N;
        pub fn new(parts: [T; N]) -> Self { Self { parts, name: None } }
        pub fn first(&self) -> Option<&T> { self.parts.first() }
        pub fn map<U: Copy>(self, f: impl Fn(T) -> U) -> Point<U, N> { Point::new(self.parts.map(f)) }
        fn name(&self) -> &'static str { self.name.unwrap_or("") }
    }
    impl<T, const N: usize> IntoIterator for Point<T, N> {
        type Item = T;
        type IntoIter = std::array::IntoIter<T, N>;
        fn into_iter(self) -> Self::IntoIter { self.parts.into_iter() }
    }
    #[derive(Debug, Default)]
    pub enum Form { Line(Point, Point), Text { text: String }, #[default] Empty }
    pub union Bits { pub whole: u32, pub real: f32 }
    pub trait Area<By: ?Sized = Self>: Debug {
        type Unit: Debug + Default;
        const SIDES: u8 = 4;
        fn area(&self) -> Self::Unit;
        fn both(&self) -> (Self::Unit, u8) { (self.area(), Self::SIDES) }
        fn each(&self) -> impl Iterator<Item = Self::Unit> { std::iter::once(self.area()) }
    }
    impl Area for Form { type Unit = u64; fn area(&self) -> u64 { 1 } }
    impl<T: Area + ?Sized> Area for &T { type Unit = T::Unit; fn area(&self) -> T::Unit { (**self).area() } }
    pub type Row<T> = Vec<Point<T, 3>>;
    pub static COUNT: (u16, char) = (1, 'a');
    pub fn all() -> impl Iterator<Item = Form> + Clone { std::iter::repeat_n(0, 2).map(|_| Form::Empty) }
    pub fn boxed(f: &mut dyn FnMut(u8) -> bool, g: unsafe fn(*const u8) -> !) -> Box<dyn Area<Unit = i8>> { loop {} }
    pub async fn later<F: Future<Output = Option<T>>, T>(value: F) -> Vec<T> { value.await.into_iter().collect() }
    fn hidden() -> u8 { 1 }
}
"#;

/// A crate that uses each of these definitions.
const USER: &str = r#"
use used::*;
pub struct Own(u8);
impl Area for Own {
    type Unit = i32;
    fn area(&self) -> i32 { 1 }
    fn each(&self) -> impl Iterator<Item = i32> { std::iter::empty() }
}
unsafe fn g(p: *const u8) -> ! { loop {} }
async fn f(shape: Shape, row: Row<u8>, bits: Bits, table: Table<u8, Shape>) {
    let point = Point::new([1u8; 3]).map(|p| p > 1);
    for part in point { if part {} }
    let first = row[0].first().copied();
    let both = (&shape).both();
    let areas: Vec<_> = all().map(|s| s.area()).collect();
    let size = match table.get(&1) {
        Some(Shape::Text { text }) => text.len(),
        Some(Shape::Line(a, b)) => a.parts.len(),
        _ => Point::<u8, 3>::SIZE,
    };
    let own = Own(1).each().next();
    let whole = unsafe { bits.whole } + u32::from(COUNT.0);
    let area = boxed(&mut |n| n > 1, g).area();
    let default = Shape::default();
    let later = later(async { Some(1u8) }).await;
}
"#;

/// Use a crate that can name the crates `inner` and `used` of the store.
pub(crate) fn with<T>(source: &str, store: &Store, f: impl FnOnce(&Crate<'_>, &Source<'_>) -> T) -> T {
    let input = Input {
        edition: Edition::E2024,
        crates: &["inner", "used"],
        cfg: &|_, _| Some(false),
    };
    let load = |path: &str| (path == "lib.rs").then_some(source.as_bytes());
    let expanded = Expanded::read("case", "lib.rs", input, store, load, || false).expect("a crate");
    let facts = expanded.facts();
    f(&facts, &Source::new(&facts))
}

/// The store with the crate `used` of this record.
pub(crate) fn used(record: &[u8]) -> Result<Store, BadRecord> {
    let mut store = Store::standard();
    let root = store.load("used", &mut |_| Some(record))?;
    store.know("crate used", root);
    Ok(store)
}

/// The record of the crate `used`.
pub(crate) fn record() -> &'static Record {
    static RECORD: OnceLock<Record> = OnceLock::new();
    RECORD.get_or_init(|| {
        let store = Store::standard();
        let record = with(USED, &store, |_, code| typed::record("used", code, store.clone()));
        record.expect("a complete record")
    })
}

pub(crate) fn input(bytes: &[u8]) {
    let Record { mut types, mut places } = record().clone();
    for note in [&mut types, &mut places] {
        let words = note.as_chunks_mut::<4>().0;
        for change in bytes.as_chunks::<8>().0 {
            let (at, value) = change.split_first_chunk().expect("two words");
            let at = u32::from_le_bytes(*at) as usize % words.len();
            words[at].copy_from_slice(value);
        }
    }
    if let Ok(places) = Places::read(places) {
        let [.., outside] = [0, 1, u32::MAX].map(|row| places.find(row));
        assert_eq!(outside, None);
    }
    if let Ok(mut store) = used(&types) {
        let user = with(USER, &store, |facts, code| {
            let record = typed::record("user", code, store.clone()).expect("a complete record");
            // The types in the bodies change nothing in the record.
            assert_eq!(
                Types::new(facts, code, store.clone()).record("user").as_ref(),
                Ok(&record)
            );
            record
        });
        store
            .load("user", &mut |_| Some(user.types.as_slice()))
            .expect("a complete record");
    }
}
