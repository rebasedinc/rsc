//! Method comparisons on active, compiler-validated calls. The caller supplies resolution for this exact revision.

use std::{fmt, ops::Range};

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use super::method_receiver;

/// The rule for access to the first element of a slice or deque.
pub const GET_FIRST: &str = "clippy::get_first";

/// The implementation that declares the selected method, after receiver adjustments.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MethodOwner {
    /// An inherent method on `[T]`.
    Slice,
    /// An inherent method on the standard `VecDeque<T>`.
    VecDeque,
    /// A different resolved method, including a trait method.
    Other,
}

/// One diagnostic on the complete call. A replacement needs its own method lookup.
#[derive(Debug)]
pub struct FirstElement<'a> {
    receiver: &'a str,
    owner: MethodOwner,
    comment: bool,
}

impl fmt::Display for FirstElement<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "accessing first element with `{}.get(0)`", self.receiver)
    }
}

impl FirstElement<'_> {
    /// Name to resolve on the original receiver.
    pub fn method(&self) -> &'static str {
        if self.owner == MethodOwner::Slice {
            "first"
        } else {
            "front"
        }
    }

    /// Supply the replacement's owner only after verifying equivalent receiver adjustments and effects.
    /// A wrapper can inherit slice access through `Deref` and declare its own `first`.
    pub fn suggestion(&self, replacement: Option<MethodOwner>) -> Option<String> {
        (!self.comment && replacement == Some(self.owner)).then(|| format!("{}.{}()", self.receiver, self.method()))
    }
}

/// Compare a direct, authored call. Exclude expansions and inactive arguments before this check.
/// A named constant with value zero does not qualify. Apply source policy at the call.
///
/// # Errors
/// Return the original call range when the comparison needs a method identity.
pub fn get_first(call: SyntaxNode<'_>, method: Option<MethodOwner>) -> Result<Option<FirstElement<'_>>, Range<usize>> {
    let Some(receiver) = method_receiver(call) else {
        return Ok(None);
    };
    let mut parts = call.child_nodes();
    let (Some(member), Some(index), None) = (parts.next(), parts.next(), parts.next()) else {
        return Ok(None);
    };
    let get = member.children().any(|element| match element {
        Element::Token(Kind::Ident | Kind::RawIdent, span) => matches!(&call.source()[span], b"get" | b"r#get"),
        _ => false,
    });
    if !get || !literal_zero(index) {
        return Ok(None);
    }
    let owner = method.ok_or_else(|| call.range())?;
    if owner == MethodOwner::Other {
        return Ok(None);
    }
    let tail = &call.source()[receiver.range().end..call.range().end];
    Ok(Some(FirstElement {
        receiver: str::from_utf8(receiver.text()).map_err(|_| call.range())?,
        owner,
        comment: tail.contains(&b'/'),
    }))
}

fn literal_zero(mut index: SyntaxNode<'_>) -> bool {
    // Each pair of parentheses descends one level. A singleton tuple has a comma.
    while index.kind() == N::Aggregate && index.text().starts_with(b"(") {
        if index
            .children()
            .any(|e| matches!(e, Element::Token(Kind::Punct(b','), _)))
        {
            return false;
        }
        let Some(inner) = index.child_nodes().next() else {
            return false;
        };
        index = inner;
    }
    if index.kind() != N::Literal {
        return false;
    }
    let text = index.text();
    let digits = text.strip_suffix(b"usize").unwrap_or(text);
    let digits = match digits {
        [b'0', b'x' | b'b' | b'o', digits @ ..] => digits,
        _ => digits,
    };
    digits.contains(&b'0') && digits.iter().all(|&b| matches!(b, b'0' | b'_'))
}
