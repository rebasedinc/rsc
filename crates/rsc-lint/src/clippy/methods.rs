//! Compare authored calls in a compiler-validated crate. Neither a finding nor a suggestion authorizes a write.

use std::{fmt, ops::Range};

use rsc_analysis::{Deref, Methods, Owner, method_name};
use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

/// The rule for access to the first element of a slice or deque.
pub const GET_FIRST: &str = "clippy::get_first";

/// Last element access through a length subtraction.
pub const GET_LAST_WITH_LEN: &str = "clippy::get_last_with_len";
/// The first element of an iterator over a range with no upper bound.
pub const ITER_NEXT_SLICE: &str = "clippy::iter_next_slice";

/// A source-checked method proposal. The host must still verify the driver result and every required context.
#[derive(Debug)]
pub struct MethodEdit {
    /// The selector whose diagnostic must match.
    pub rule: &'static str,
    /// Source range of the diagnostic in bytes.
    pub primary: Range<usize>,
    /// Bytes to replace. A method name change can cover only part of the diagnostic.
    pub range: Range<usize>,
    /// Expected text for this exact range.
    pub replacement: String,
    /// The one incorrect shared access that can require a mutable correction.
    pub rejected_shared_borrow: Option<String>,
}

/// Check an authored method replacement independently of the driver's applicability label.
/// Keep the comparison proposal visible even when the method can have different effects.
///
/// # Errors
/// Return the call range when its binding or method selection is missing.
pub fn method_edit(call: SyntaxNode<'_>, methods: Methods<'_>) -> Result<Option<MethodEdit>, Range<usize>> {
    if let Some(hit) = element_access(call, methods)? {
        return Ok(hit.suggestion().map(|replacement| MethodEdit {
            rule: hit.rule,
            primary: call.range(),
            range: call.range(),
            replacement,
            rejected_shared_borrow: hit.rejected_shared_borrow(),
        }));
    }
    let Some(hit) = super::iterator_call(call, methods)? else {
        return Ok(None);
    };
    let Some((range, "MachineApplicable", replacement)) = hit.suggestion else {
        return Ok(None);
    };
    Ok(hit.preserves_effects.then_some(MethodEdit {
        rule: hit.rule,
        primary: hit.range,
        range,
        replacement,
        rejected_shared_borrow: None,
    }))
}

/// One diagnostic on the complete call. A replacement needs its own method lookup.
#[derive(Debug)]
pub struct ElementAccess<'a> {
    /// Stable identity of the matched check.
    pub rule: &'static str,
    receiver: &'a str,
    argument: &'a str,
    mutable: bool,
    replacement: Option<&'static str>,
}

impl fmt::Display for ElementAccess<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = self.receiver;
        match self.rule {
            GET_LAST_WITH_LEN => write!(f, "accessing last element with `{name}.get({name}.len() - 1)`"),
            ITER_NEXT_SLICE if self.mutable => f.write_str("using `.iter_mut.next()` on a Slice without end index"),
            ITER_NEXT_SLICE => f.write_str("using `.iter.next()` on a Slice without end index"),
            _ => write!(f, "accessing first element with `{name}.get(0)`"),
        }
    }
}

impl ElementAccess<'_> {
    /// Identify the specific shared borrow that Clippy proposes for a proved mutable lookup.
    /// A different index, receiver or method needs a separate review.
    pub fn rejected_shared_borrow(&self) -> Option<String> {
        (self.rule == ITER_NEXT_SLICE && self.replacement == Some("get_mut"))
            .then(|| format!("{}.get({})", self.receiver, self.argument))
    }

    /// Withhold edits that could change receiver behavior, change the method owner or delete a comment.
    pub fn suggestion(&self) -> Option<String> {
        self.replacement
            .map(|method| format!("{}.{method}({})", self.receiver, self.argument))
    }
}

/// Compare a direct, authored call. A named constant with value zero does not qualify.
/// Apply source policy at the call. Use the shared analysis for this exact project revision.
///
/// # Errors
/// Return the call range when the required language facts are missing or stale.
pub fn get_first<'a>(call: SyntaxNode<'a>, methods: Methods<'_>) -> Result<Option<ElementAccess<'a>>, Range<usize>> {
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
        Owner::Vec | Owner::Inherent { .. } | Owner::Trait { .. } => return Ok(None),
    };
    let tail = &call.source()[receiver.range().end..call.range().end];
    let replacement = (!tail.contains(&b'/')
        && matches!(original.adjustments.overloaded, None | Some(Deref::Vec))
        && methods.replacement(call, method) == Ok(original))
    .then_some(method);
    Ok(Some(ElementAccess {
        rule: GET_FIRST,
        mutable: false,
        argument: "",
        receiver: str::from_utf8(receiver.text()).map_err(|_| call.range())?,
        replacement,
    }))
}

pub(super) fn literal_zero(mut index: SyntaxNode<'_>) -> bool {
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

/// Check the original call independently of its proposed edit. Unsupported contexts cannot justify edits.
///
/// # Errors
/// Return the call range if lookup or binding information is missing.
pub fn element_access<'a>(
    call: SyntaxNode<'a>,
    methods: Methods<'_>,
) -> Result<Option<ElementAccess<'a>>, Range<usize>> {
    match method_name(call) {
        Some("get") => {
            if let Some(index) = call.child_nodes().nth(1)
                && let Some([len, op, one]) = super::binary(index)
                && op.text() == b"-"
                && matches!(one.text(), b"1" | b"1usize" | b"1_usize")
                && method_name(len) == Some("len")
            {
                return last(call, len, methods);
            }
            get_first(call, methods)
        }
        Some("next") => from_range(call, methods),
        _ => Ok(None),
    }
}

fn last<'a>(
    call: SyntaxNode<'a>,
    len: SyntaxNode<'a>,
    methods: Methods<'_>,
) -> Result<Option<ElementAccess<'a>>, Range<usize>> {
    let (Some(receiver), Some(measured)) = (call.method_receiver(), len.method_receiver()) else {
        return Ok(None);
    };
    // Both direct paths occur in the same statement. A repeated call or dereference can have effects.
    if receiver.text() != measured.text() || len.child_nodes().count() != 1 || call.child_nodes().count() != 2 {
        return Ok(None);
    }
    let selected = methods.resolve(call).map_err(|_| call.range())?;
    let name = match selected.owner {
        Owner::Slice => "last",
        Owner::VecDeque => "back",
        _ => return Ok(None),
    };
    if methods.replacement(call, "len") != Ok(selected) {
        return Err(call.range());
    }
    let safe = methods.minimum_len(call).is_ok_and(|n| n > 0)
        && methods.replacement(call, name) == Ok(selected)
        && !call.text().contains(&b'/');
    Ok(Some(ElementAccess {
        rule: GET_LAST_WITH_LEN,
        receiver: str::from_utf8(receiver.text()).map_err(|_| call.range())?,
        mutable: false,
        argument: "",
        replacement: safe.then_some(name),
    }))
}

fn from_range<'a>(call: SyntaxNode<'a>, methods: Methods<'_>) -> Result<Option<ElementAccess<'a>>, Range<usize>> {
    let Some(iter) = call.method_receiver() else {
        return Ok(None);
    };
    let mutable = match method_name(iter) {
        Some("iter_mut") => true,
        Some("iter") => false,
        _ => return Ok(None),
    };
    if call.child_nodes().count() != 1 || iter.child_nodes().count() != 1 {
        return Ok(None);
    }
    let Some(index) = iter
        .method_receiver()
        .filter(|n| n.kind() == N::Postfix && n.text().ends_with(b"]"))
    else {
        return Ok(None);
    };
    let mut parts = index.child_nodes();
    let (Some(receiver), Some(range), None) = (parts.next(), parts.next(), parts.next()) else {
        return Ok(None);
    };
    if range.kind() != N::Range {
        return Ok(None);
    }
    let mut bounds = range.child_nodes();
    let (Some(start), Some(op), None) = (bounds.next(), bounds.next(), bounds.next()) else {
        return Ok(None);
    };
    if op.text() != b".." || start.kind() != N::Literal {
        return Ok(None);
    }
    let literal = str::from_utf8(start.text()).map_err(|_| call.range())?;
    let at = literal.parse::<usize>().map_err(|_| call.range())?;
    // Range indexing borrows a slice. Its iterator yields a reference with the same mutability.
    let slice = methods.indexed(index).map_err(|_| call.range())?;
    if mutable && !slice.mutable {
        return Err(call.range());
    }
    let (name, argument) = match (mutable, at) {
        (true, 0) => ("first_mut", ""),
        (true, _) => ("get_mut", literal),
        (false, 0) => ("first", ""),
        (false, _) => ("get", literal),
    };
    let safe =
        at <= slice.minimum && methods.before_index(index, name) == Ok(Owner::Slice) && !call.text().contains(&b'/');
    Ok(Some(ElementAccess {
        rule: ITER_NEXT_SLICE,
        mutable,
        receiver: str::from_utf8(receiver.text()).map_err(|_| call.range())?,
        argument,
        replacement: safe.then_some(name),
    }))
}
