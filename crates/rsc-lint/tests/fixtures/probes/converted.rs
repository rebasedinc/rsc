//! The edits of an implementation that another form replaces: `Into` by `From`, and a written `Default` by its derive.
#![allow(dead_code)]
#![warn(clippy::from_over_into, clippy::derivable_impls)]

struct Plain(u8);
impl Into<u8> for Plain {
    fn into(self) -> u8 {
        self.0
    }
}

struct Changed(Vec<u8>);
impl std::convert::Into<Vec<u8>> for Changed {
    fn into(mut self) -> Vec<u8> {
        self.0.push(1);
        self.0
    }
}

/// A reference has no `Self::` of its own after the edit.
struct Shared<T>(Vec<T>);
impl<'a, T: Clone> Into<Vec<T>> for &'a Shared<T> {
    fn into(self) -> Vec<T> {
        self.0.clone()
    }
}
impl<T> Shared<T> {
    fn len(&self) -> usize {
        self.0.len()
    }
}
impl<'a, T> Into<usize> for &'a Shared<T> {
    fn into(self) -> usize {
        <Self as std::borrow::Borrow<Shared<T>>>::borrow(&self).len()
    }
}

struct Named {
    val: u8,
}
impl Into<u8> for Named {
    fn into(self) -> u8 {
        self.val
    }
}
impl Into<u16> for Named {
    fn into(self) -> u16 {
        let val = 1;
        val
    }
}

#[derive(Clone)]
struct Own(u8);
impl Own {
    const LIMIT: u8 = 9;
}
impl Into<u8> for Own {
    fn into(self: Self) -> u8 {
        let Self(inner) = self;
        assert!(inner < Self::LIMIT);
        inner
    }
}
impl Into<Vec<Self>> for Own {
    fn into(self) -> Vec<Self> {
        vec![self.clone(), self]
    }
}
impl Into<String> for Own {
    fn into(self) -> String {
        format!("{}", self.0)
    }
}
impl Into<()> for Own {
    fn into(self) {}
}

macro_rules! raw {
    ($s:ident) => {
        $s.0
    };
}
struct Through(u8);
impl Into<u8> for Through {
    fn into(self) -> u8 {
        raw!(self)
    }
}

/// The derive stands below this comment.
#[derive(Debug)]
struct Limits {
    low: usize,
    high: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { low: 0, high: 0 }
    }
}
mod inner {
    /// The mark stands below the comment of the variant.
    #[derive(Debug)]
    pub enum Kind {
        /// One.
        One,
        Two(u8),
    }

    impl Default for Kind {
        fn default() -> Self {
            Kind::One
        }
    }
}
