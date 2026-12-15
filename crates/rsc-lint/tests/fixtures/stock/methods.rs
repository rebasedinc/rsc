pub fn text(s: &str, i: usize) {
    let _ = s.bytes().count();
    let _ = s.bytes().nth(i);
    let _ = s.as_bytes().len();
    let _ = s[..i].as_bytes();
}

pub fn items(s: &[i32], i: usize) {
    let _ = s.get(0);
    let _ = s.get(s.len() - 1);
    let _ = s.iter().count();
    let _ = s.iter().next();
    let _ = s.iter().nth(i);
    let _ = s.iter().nth(0);
    let _ = s.iter().skip(i).next();
    let _ = s.iter().skip(0);
    let _ = s.iter().step_by(0);
    let _ = s.iter().filter(|&&n| n != 0).next();
}

pub fn stream(s: impl Iterator<Item = i32> + Clone, i: usize) {
    let _ = s.clone().nth(0);
    let _ = s.clone().skip(i).next();
    let _ = s.clone().skip(0).next();
    let _ = s.clone().step_by(0);
    let _ = s.filter(|&n| n != 0).next();
}

pub fn more(s: &mut Vec<i32>, i: usize) {
    let _ = s.iter_mut().nth(i);
    let _ = s.iter_mut().next();
    let _ = s.iter_mut().count();
    let _ = s.iter().skip(0).next();
    let _ = s.get(1);
    let _ = s.iter().step_by(1);
    let _ = s.iter().skip(1);
    let _ = s.iter().map(|x| x + 1).count();
}

pub struct Local;

impl Local {
    pub fn bytes(&self) -> &Self { self }
    pub fn as_bytes(&self) -> &Self { self }
    pub fn len(&self) -> usize { 1 }
    pub fn get(&self, _: usize) -> &Self { self }
    pub fn count(&self) -> usize { 1 }
    pub fn iter(&self) -> &Self { self }
    pub fn next(&self) -> &Self { self }
    pub fn nth(&self, _: usize) -> &Self { self }
    pub fn skip(&self, _: usize) -> &Self { self }
    pub fn step_by(&self, _: usize) -> &Self { self }
    pub fn filter(&self, _: impl Fn(&&i32) -> bool) -> &Self { self }
}

impl std::ops::Index<std::ops::RangeTo<usize>> for Local {
    type Output = Local;
    fn index(&self, _: std::ops::RangeTo<usize>) -> &Local { self }
}

pub fn same_calls(s: &Local, i: usize) {
    let _ = s.bytes().count();
    let _ = s.bytes().nth(i);
    let _ = s.as_bytes().len();
    let _ = s[..i].as_bytes();
    let _ = s.get(0);
    let _ = s.get(s.len() - 1);
    let _ = s.iter().count();
    let _ = s.iter().next();
    let _ = s.iter().nth(i);
    let _ = s.iter().nth(0);
    let _ = s.iter().skip(i).next();
    let _ = s.iter().skip(0);
    let _ = s.iter().step_by(0);
    let _ = s.iter().filter(|&&n| n != 0).next();
}

pub fn sliced(s: &mut [i32], i: usize) {
    let _ = s[i..].iter().next();
    let _ = s[..].iter_mut().next();
    let _ = s[..i].iter().next();
    let _ = s[1..].iter().next();
}

pub fn consumed(s: impl Iterator<Item = i32>, i: usize) {
    let _ = s.skip(i).next();
}

pub fn zero(s: &[u32]) {
    const ZERO: usize = 0;
    let _ = s.iter().step_by(ZERO);
    let _ = s.iter().skip(ZERO);
    let _ = s.get(ZERO);
}

pub fn last(s: &[i32]) -> Option<&i32> {
    s.get(s.len() - 1)
}

pub type Slice = [i32];

pub fn alias(s: &Slice) -> Option<&i32> {
    s.get(0x0_usize)
}

pub fn deque(s: &std::collections::VecDeque<i32>) -> Option<&i32> {
    s.get(0)
}

pub fn commented(s: &[i32]) -> Option<&i32> {
    s.get(/* retain */ 0)
}

pub struct Wrapped(pub [i32; 2]);

impl std::ops::Deref for Wrapped {
    type Target = [i32];
    fn deref(&self) -> &[i32] { &self.0 }
}

impl Wrapped {
    pub fn first(&self) -> Option<&i32> { self.0.last() }
}

pub fn wrapped(s: &Wrapped) -> Option<&i32> {
    s.get(0)
}

pub mod competing {
    pub trait Lookup {
        fn get(self, i: usize) -> i32;
    }

    impl Lookup for &&[i32] {
        fn get(self, _: usize) -> i32 { 41 }
    }

    pub fn inner(s: &&[i32]) -> i32 { s.get(0) }
}

pub fn outer<'a>(s: &&'a [i32]) -> Option<&'a i32> {
    s.get(0)
}

#[allow(clippy::get_first)]
pub fn allowed(s: &[i32]) { let _ = s.get(0); }

#[expect(clippy::get_first)]
pub fn expected(s: &[i32]) { let _ = s.get(0); }

pub mod collections {
    use std::collections::VecDeque;
    use std::vec::Vec as List;
    type Queue = VecDeque<i32>;
    pub fn deque(s: &VecDeque<i32>) -> Option<&i32> { s.get(0) }
    pub fn vector(s: &Vec<i32>) -> Option<&i32> { s.get(0) }
    pub fn named(s: &List<i32>) -> Option<&i32> { s.get(0) }
    pub fn alias(s: &Queue) -> Option<&i32> { s.get(0) }
    pub fn explicit(s: &std::vec::Vec<i32>) -> Option<&i32> { s.get(0) }
    pub fn commented(s: &Vec<i32>) -> Option<&i32> { s.get(/* keep */ 0) }
    pub mod closer {
        pub trait Head { fn first(&self) -> Option<&i32>; }
        impl Head for Vec<i32> { fn first(&self) -> Option<&i32> { self.last() } }
        pub fn item(s: &Vec<i32>) -> Option<&i32> { s.get(0) }
    }
    pub mod other {
        pub trait Read { fn get(&self, index: usize) -> Option<&i32>; }
        impl Read for Vec<i32> { fn get(&self, _: usize) -> Option<&i32> { self.last() } }
        pub fn item(s: &Vec<i32>) -> Option<&i32> { s.get(0) }
    }
    pub mod renamed {
        use std::collections::VecDeque as Vec;
        pub fn item(s: &Vec<i32>) -> Option<&i32> { s.get(0) }
    }
    pub mod local {
        pub struct Vec;
        impl Vec { pub fn get(&self, _: usize) -> i32 { 4 } }
        pub fn item(s: &Vec) -> i32 { s.get(0) }
    }
    pub mod child {
        pub fn item(s: &Vec<i32>) -> Option<&i32> { s.get(0) }
    }
    pub fn nested<'a>(s: &'a &Vec<i32>) -> Option<&'a i32> { s.get(0) }
}

pub fn writable(mut items: impl Iterator<Item = u8>) {
    let _ = items.nth(0);
    let _ = items.skip(0).next();
}

pub fn byte_zero(s: &str) {
    let _ = s.bytes().nth(0);
    let _ = s[..].as_bytes();
}

pub fn arrays(s: &[u16; 3]) {
    let _ = s.iter().nth(0);
    let _ = s.iter().count();
}

pub fn first_char(s: &str) -> Option<char> { s.chars().nth(0) }

pub fn search(mut s: impl Iterator<Item = i32>) {
    let _ = s.next();
    let _ = s.filter(|&n| n != 0).next();
}

pub fn nested(s: &[i32], t: &str) {
    let _ = s.iter().skip(t.bytes().count()).next();
}

pub mod imported {
    use crate::api::{Queue as Vec, Buffer};
    pub fn queue(s: &Vec<i32>) -> Option<&i32> { s.get(0) }
    pub fn list(s: &Buffer<i32>) -> Option<&i32> { s.get(0) }
    pub fn write(s: &mut Buffer<i32>, i: usize) -> Option<&mut i32> { s.iter_mut().nth(i) }
}

pub mod api {
    pub use std::{collections::{VecDeque as Queue}, vec::Vec as Buffer};
}

pub fn operands(configuration_probe: u32, foo: u32, x: u32, y: u32, a: f32, b: f32) {
    let _ = (configuration_probe, foo);
    let _ = x == x;
    let _ = x == y;
    let _ = x + 0;
    let _ = 0 + y;
    let _ = x + 1;
    let _ = 0 / x;
    let _ = x % 1;
    let _ = x % 2;
    let _ = a / b;
    let _ = x < y || x > y;
    let _ = a < b || a > b;
    let _ = x < y || x > foo;
    let _ = 1 as *const u32;
    let _ = 4 as *mut u32;
    let _ = 5 as *const u32;
}
