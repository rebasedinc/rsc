//! The pinned rule does not collect the check of a direct `else if`.
#![warn(clippy::unnecessary_unwrap, clippy::panicking_unwrap)]
#![allow(unused)]
struct S { a: Option<u8> }
impl S {
    fn a01(&self, c: bool) -> u8 { if c { 1 } else if self.a.is_none() { 2 } else { self.a.unwrap() } }
    fn a02(&self, c: bool) -> u8 { if c { 1 } else if self.a.is_some() { self.a.unwrap() } else { 2 } }
    fn a03(&self, c: bool) -> u8 { if c { 1 } else { if self.a.is_some() { self.a.unwrap() } else { 2 } } }
    fn a04(&self, c: bool) -> u8 { if c { 1 } else if c { 3 } else if self.a.is_some() { self.a.unwrap() } else { 2 } }
    fn a05(&self, c: bool) -> u8 { if c { 1 } else if c { 3 } else if c { 4 } else if self.a.is_some() { self.a.unwrap() } else { 2 } }
    fn a06(&self, c: bool) -> u8 { if self.a.is_some() { 1 } else if c { self.a.unwrap() } else { 2 } }
    fn a07(&self, c: bool) -> u8 { if self.a.is_some() { 1 } else if self.a.is_none() { self.a.unwrap() } else { 2 } }
}
