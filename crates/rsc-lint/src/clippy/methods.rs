//! Compare authored calls in a compiler-validated crate. Neither a finding nor a suggestion authorizes a write.

use std::{fmt, ops::Range};

use rsc_analysis::{Methods, Owner, method_name};
use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

/// The rule for access to the first element of a slice or deque.
pub const GET_FIRST: &str = "clippy::get_first";

/// One diagnostic on the complete call. A replacement needs its own method lookup.
#[derive(Debug)]
pub struct FirstElement<'a> {
    receiver: &'a str,
    replacement: Option<&'static str>,
}

impl fmt::Display for FirstElement<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "accessing first element with `{}.get(0)`", self.receiver)
    }
}

impl FirstElement<'_> {
    /// Withhold edits that could change receiver behavior, change the method owner or delete a comment.
    pub fn suggestion(&self) -> Option<String> {
        self.replacement.map(|method| format!("{}.{method}()", self.receiver))
    }
}

/// Compare a direct, authored call. A named constant with value zero does not qualify.
/// Apply source policy at the call. Use the shared analysis for this exact project revision.
///
/// # Errors
/// Return the call range when the required language facts are missing or stale.
pub fn get_first<'a>(call: SyntaxNode<'a>, methods: Methods<'_>) -> Result<Option<FirstElement<'a>>, Range<usize>> {
    let Some(receiver) = call.method_receiver() else {
        return Ok(None);
    };
    let mut parts = call.child_nodes();
    let (Some(_), Some(index), None) = (parts.next(), parts.next(), parts.next()) else {
        return Ok(None);
    };
    if method_name(call) != Some("get") || !literal_zero(index) {
        return Ok(None);
    }
    let original = methods.resolve(call).map_err(|_| call.range())?;
    let method = match original.owner {
        Owner::Slice => "first",
        Owner::VecDeque => "front",
        Owner::Inherent { .. } | Owner::Trait { .. } => return Ok(None),
    };
    let tail = &call.source()[receiver.range().end..call.range().end];
    let replacement = (!tail.contains(&b'/')
        && methods.replacement(call, method) == Ok(original)
        && original.adjustments.overloaded.is_none())
    .then_some(method);
    Ok(Some(FirstElement {
        receiver: str::from_utf8(receiver.text()).map_err(|_| call.range())?,
        replacement,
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
