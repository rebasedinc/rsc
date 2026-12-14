//! Standard sequence operations on direct parameters in a scope without competing traits.

use std::{collections::BTreeMap, ops::Range};

use rsc_syntax::{NodeKind as N, SyntaxNode};

use crate::{
    Base, Methods, Missing, method_name,
    scope::{Reference, Scope, ident, tokens},
};

/// The receiver of a standard operation. The host supplies a compiler-validated crate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Sequence {
    /// A string slice after range indexing. The index checks UTF-8 boundaries.
    TextRange,
    /// The shared byte slice returned by str::as_bytes.
    ByteSlice,
    /// The iterator returned by str::bytes.
    Bytes,
    /// The iterator returned by str::chars. Its first character can span several bytes.
    Chars,
    /// A slice iterator. A vector reaches the slice through its standard dereference.
    Elements {
        /// Whether the call starts on a vector.
        vector: bool,
        /// Whether the iterator borrows each element exclusively.
        mutable: bool,
    },
    /// An opaque iterator parameter or a temporary from its Clone bound.
    Iterator {
        /// A direct immutable binding needs a change before it can supply a mutable borrow.
        immutable: Option<Range<usize>>,
    },
    /// A local receiver outside the supported standard sequences.
    Local,
}

/// One direct operation, including the value of a local constant when available.
#[derive(Debug)]
pub struct Iteration {
    /// Origin of the receiver before this call.
    pub sequence: Sequence,
    /// Whether the argument names a local usize constant with a literal value of zero.
    pub zero_constant: bool,
}

impl<'a> Methods<'a> {
    /// Look up a standard sequence operation on this revision.
    ///
    /// # Errors
    /// Reject a stale node, an unsupported call or a missing binding.
    pub fn iteration(self, call: SyntaxNode<'_>) -> Result<&'a Iteration, Missing> {
        if !call.belongs_to(self.0.input.tree) {
            return Err(Missing::Stale);
        }
        call.method_receiver().ok_or(Missing::Method)?;
        let r = call.range();
        self.0.iterations.get(&(r.start, r.end)).ok_or(Missing::Receiver)
    }
}

pub(super) enum Parameter<'a> {
    Reference(Reference<'a>),
    Text,
    Iterator {
        immutable: Option<Range<usize>>,
        clone: bool,
    },
}

impl<'a> Parameter<'a> {
    pub(super) fn reference(&self) -> Option<Reference<'a>> {
        match self {
            Self::Reference(r) => Some(*r),
            _ => None,
        }
    }
}

impl<'a> Scope<'a> {
    pub(super) fn parameter(&self, pattern: SyntaxNode<'a>, ty: SyntaxNode<'a>) -> Option<(&'a str, Parameter<'a>)> {
        let mut binding = tokens(pattern);
        let first = binding.next()?;
        let mutable = first == b"mut";
        let name = ident(if mutable { binding.next()? } else { first })?;
        if binding.next().is_some() {
            return None;
        }
        if !mutable && let Some(r) = self.reference(ty) {
            return Some((name, Parameter::Reference(r)));
        }
        if !self.traits.is_empty() {
            return None;
        }
        let mut parts = tokens(ty);
        match parts.next()? {
            b"&" if !mutable && self.binding("str").is_none() => {
                let mut next = parts.next()?;
                if next.starts_with(b"'") {
                    next = parts.next()?;
                }
                (next == b"str" && parts.next().is_none()).then_some((name, Parameter::Text))
            }
            b"impl" if self.binding("Iterator").is_none() => {
                if !parts.by_ref().take(4).eq([b"Iterator".as_slice(), b"<", b"Item", b"="]) {
                    return None;
                }
                self.primitive(parts.next()?)?;
                if parts.next()? != b">" {
                    return None;
                }
                let clone = match parts.next() {
                    None => false,
                    Some(b"+") if self.binding("Clone").is_none() && parts.eq([b"Clone".as_slice()]) => true,
                    _ => return None,
                };
                Some((
                    name,
                    Parameter::Iterator {
                        immutable: (!mutable).then(|| pattern.range()),
                        clone,
                    },
                ))
            }
            _ => None,
        }
    }
}

// Local integer constants cannot introduce methods. Leave every other local item unresolved.
pub(super) fn constant(item: SyntaxNode<'_>) -> Option<(&str, bool)> {
    let mut parts = tokens(item);
    if parts.next()? != b"const" {
        return None;
    }
    let name = ident(parts.next()?)?;
    if !parts.by_ref().take(3).eq([b":".as_slice(), b"usize", b"="]) {
        return None;
    }
    let value = str::from_utf8(parts.next()?).ok()?.parse::<u16>().ok()?;
    parts.eq([b";".as_slice()]).then_some((name, value == 0))
}

pub(super) fn resolve(
    call: SyntaxNode<'_>,
    params: &BTreeMap<&str, Parameter<'_>>,
    constants: &BTreeMap<&str, bool>,
) -> Option<Iteration> {
    let op = method_name(call)?;
    if !matches!(op, "count" | "nth" | "skip" | "step_by" | "filter" | "len" | "as_bytes") {
        return None;
    }
    let receiver = call.method_receiver()?;
    let (path, origin) = if receiver.kind() == N::Path {
        (receiver, None)
    } else if receiver.text().ends_with(b"]") && op == "as_bytes" {
        let mut parts = receiver.child_nodes();
        let path = parts.next()?;
        if parts.next()?.kind() != N::Range || parts.next().is_some() {
            return None;
        }
        (path, None)
    } else {
        (receiver.method_receiver()?, Some(method_name(receiver)?))
    };
    if path.kind() != N::Path {
        return None;
    }
    let param = params.get(ident(path.text())?)?;
    let sequence = match (param, origin) {
        (Parameter::Text, None) if op == "as_bytes" && receiver.kind() == N::Postfix => Sequence::TextRange,
        (Parameter::Text, Some("as_bytes")) if op == "len" => Sequence::ByteSlice,
        (Parameter::Reference(r), _) if matches!(r.ty.base, Base::Struct(_)) => Sequence::Local,
        _ if matches!(op, "as_bytes" | "len") => return None,
        (Parameter::Text, Some("bytes")) => Sequence::Bytes,
        (Parameter::Text, Some("chars")) => Sequence::Chars,
        (Parameter::Iterator { immutable, .. }, None) => Sequence::Iterator {
            immutable: immutable.clone(),
        },
        (Parameter::Iterator { clone: true, .. }, Some("clone")) => Sequence::Iterator { immutable: None },
        (Parameter::Reference(r), Some(name @ ("iter" | "iter_mut")))
            if r.ty.references == 1
                && matches!(r.ty.base, Base::Slice(_) | Base::Array(..) | Base::Vec(_))
                && (name == "iter" || r.exclusive) =>
        {
            Sequence::Elements {
                vector: matches!(r.ty.base, Base::Vec(_)),
                mutable: name == "iter_mut",
            }
        }
        _ => return None,
    };
    let zero_constant = call
        .child_nodes()
        .nth(1)
        .filter(|arg| arg.kind() == N::Path)
        .and_then(|arg| ident(arg.text()))
        .is_some_and(|name| constants.get(name) == Some(&true));
    Some(Iteration {
        sequence,
        zero_constant,
    })
}
