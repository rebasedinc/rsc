//! Lower simple parameter types through local aliases. A type spelling alone cannot select a method.

use rsc_syntax::{Element, NodeKind as N, SyntaxNode};

use crate::scope::{Scope, ident, standard_path, tokens};

/// A type name borrows its declaration in the current module.
#[derive(Clone, Copy, Debug)]
pub(super) enum TypeName<'a> {
    Alias(SyntaxNode<'a>),
    Struct(usize),
}

/// The type under the shared references, with lifetimes erased.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Base<'a> {
    /// A slice of this primitive element type.
    Slice(&'a str),
    /// An array with a literal length. Slice methods require an additional unsizing adjustment.
    Array(&'a str, usize),
    /// A standard deque of this primitive element type with the default allocator.
    VecDeque(&'a str),
    /// Physical start of the local structure declaration.
    Struct(usize),
}

/// A concrete receiver. The number of shared references affects candidate order.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Receiver<'a> {
    /// Type after peeling shared references.
    pub base: Base<'a>,
    /// Number of shared references around the base.
    pub references: u8,
}

impl<'a> Scope<'a> {
    fn binding(&self, name: &str) -> Option<&TypeName<'a>> {
        let i = self.types.binary_search_by(|(key, _)| (*key).cmp(name)).ok()?;
        Some(&self.types[i].1)
    }

    pub(super) fn lower(&self, mut ty: SyntaxNode<'a>) -> Option<Receiver<'a>> {
        let mut references = 0;
        // Bound expansion even for a cycle or a long chain of flat aliases.
        for _ in 0..32 {
            let text = ty.text();
            if text.starts_with(b"&") {
                if ty.children().any(|e| match e {
                    Element::Token(_, r) => &ty.source()[r] == b"mut",
                    _ => false,
                }) {
                    return None;
                }
                references += 1;
                ty = ty.child_nodes().find(|c| c.kind() == N::Type)?;
                continue;
            }
            let mut parts = tokens(ty);
            let base = if text.starts_with(b"[") {
                let elem = parts.nth(1)?;
                let elem = self.primitive(elem)?;
                match parts.next()? {
                    b"]" if parts.next().is_none() => Base::Slice(elem),
                    b";" => {
                        // Accept only values representable on every supported target, including 16-bit usize.
                        let length = str::from_utf8(parts.next()?).ok()?.parse::<u16>().ok()?;
                        if !parts.eq([b"]".as_slice()]) {
                            return None;
                        }
                        Base::Array(elem, usize::from(length))
                    }
                    _ => return None,
                }
            } else if standard_path(&mut parts, b"collections", b"VecDeque") && parts.next() == Some(b"<") {
                let elem = parts.next()?;
                if !parts.eq([b">".as_slice()]) {
                    return None;
                }
                Base::VecDeque(self.primitive(elem)?)
            } else {
                match *self.binding(ident(text)?)? {
                    TypeName::Alias(alias) => {
                        ty = alias;
                        continue;
                    }
                    TypeName::Struct(offset) => Base::Struct(offset),
                }
            };
            return Some(Receiver { base, references });
        }
        None
    }

    fn primitive(&self, bytes: &'a [u8]) -> Option<&'a str> {
        let name = ident(bytes)?;
        if self.binding(name).is_some() || self.traits.contains_key(name) {
            return None;
        }
        match name {
            "bool" | "char" | "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64"
            | "u128" | "usize" | "f32" | "f64" => Some(name),
            _ => None,
        }
    }
}
