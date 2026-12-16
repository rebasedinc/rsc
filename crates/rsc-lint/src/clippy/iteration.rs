//! Compare standard string and iterator calls. The driver and the native comparison share no predicates.

use std::ops::Range;

use rsc_analysis::{Methods, Sequence, method_name};
use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use super::methods::literal_zero;

/// One finding. The proposed edit can cover less than the primary diagnostic.
#[derive(Debug)]
pub struct IteratorMatch {
    pub(super) preserves_effects: bool,
    /// Canonical identity for policy selection.
    pub rule: &'static str,
    /// Primary source range in bytes.
    pub range: Range<usize>,
    /// Diagnostic text before rendering.
    pub message: &'static str,
    /// A binding that the proposed change needs to borrow mutably.
    pub related: Option<(Range<usize>, String)>,
    /// Replacement range, applicability and text for comparison only.
    pub suggestion: Option<(Range<usize>, &'static str, String)>,
}

const MACHINE: &str = "MachineApplicable";
const REVIEW: &str = "MaybeIncorrect";

impl IteratorMatch {
    fn new(rule: &'static str, message: &'static str, range: Range<usize>) -> Self {
        Self {
            preserves_effects: false,
            rule,
            message,
            range,
            related: None,
            suggestion: None,
        }
    }

    fn replace(mut self, range: Range<usize>, mode: &'static str, text: String) -> Self {
        self.suggestion = Some((range, mode, text));
        self
    }
}

fn text(node: SyntaxNode<'_>) -> Result<&str, Range<usize>> {
    str::from_utf8(node.text()).map_err(|_| node.range())
}

// The partial edit starts at the first method name and ends at the second name, before its argument list.
pub(super) fn member(call: SyntaxNode<'_>) -> Option<Range<usize>> {
    call.child_nodes().next()?.children().find_map(|child| match child {
        Element::Token(Kind::Ident | Kind::RawIdent, r) => Some(r),
        _ => None,
    })
}

/// Compare one authored call in preorder. Visit the inner call even when an outer call also reports.
/// The caller applies source policy at the primary range. A comparison cannot authorize writes.
///
/// # Errors
/// Return the range that needs a missing receiver or method selection.
pub fn iterator_call(call: SyntaxNode<'_>, methods: Methods<'_>) -> Result<Option<IteratorMatch>, Range<usize>> {
    let Some(receiver) = call.method_receiver() else {
        return Ok(None);
    };
    let Some(name) = method_name(call) else {
        return Ok(None);
    };
    let inner = method_name(receiver);
    let operation = match (name, inner) {
        ("next", Some("skip" | "filter")) => receiver,
        ("count", Some("bytes" | "iter" | "iter_mut")) | ("len", Some("as_bytes")) => call,
        ("as_bytes", _) if receiver.kind() == N::Postfix && receiver.text().ends_with(b"]") => call,
        ("nth" | "skip" | "step_by", _) => call,
        _ => return Ok(None),
    };
    let facts = methods.iteration(operation).map_err(|_| call.range())?;
    let origin = &facts.sequence;
    let range = call.range();
    let input = operation.method_receiver().ok_or_else(|| range.clone())?;
    let argument = operation.child_nodes().nth(1);
    let hit = match (name, origin, argument) {
        (_, Sequence::Local, _) => return Ok(None),
        ("as_bytes", Sequence::TextRange, None) => {
            let mut index = input.child_nodes();
            let path = text(index.next().ok_or_else(|| range.clone())?)?;
            let bounds = index.next().ok_or_else(|| range.clone())?;
            if bounds.child_nodes().count() == 1 {
                return Ok(None);
            }
            IteratorMatch::new(
                "clippy::sliced_string_as_bytes",
                "calling `as_bytes` after slicing a string",
                range.clone(),
            )
            .replace(range, REVIEW, format!("&{path}.as_bytes()[{}]", text(bounds)?))
        }
        ("len" | "count", _, None) => {
            let (rule, message) = match origin {
                Sequence::Bytes => (
                    "clippy::bytes_count_to_len",
                    "using long and hard to read `.bytes().count()`",
                ),
                Sequence::ByteSlice => ("clippy::needless_as_bytes", "needless call to `as_bytes`"),
                Sequence::Elements { mutable: true, .. } => {
                    ("clippy::iter_count", "called `.iter_mut().count()` on a `slice`")
                }
                Sequence::Elements { .. } => ("clippy::iter_count", "called `.iter().count()` on a `slice`"),
                _ => return Ok(None),
            };
            let path = text(input.method_receiver().ok_or_else(|| range.clone())?)?;
            IteratorMatch::new(rule, message, range.clone()).replace(range, MACHINE, format!("{path}.len()"))
        }
        ("nth", Sequence::Bytes, Some(index)) => {
            let path = text(input.method_receiver().ok_or_else(|| range.clone())?)?;
            IteratorMatch::new("clippy::bytes_nth", "called `.bytes().nth()` on a `str`", range.clone()).replace(
                range,
                MACHINE,
                format!("{path}.as_bytes().get({}).copied()", text(index)?),
            )
        }
        ("nth", Sequence::Elements { mutable, vector }, Some(_)) => {
            let message = match (mutable, vector) {
                (true, true) => "called `.iter_mut().nth()` on a `Vec`",
                (true, false) => "called `.iter_mut().nth()` on a slice",
                (false, true) => "called `.iter().nth()` on a `Vec`",
                (false, false) => "called `.iter().nth()` on a slice",
            };
            let start = member(input).ok_or_else(|| range.clone())?.start;
            let end = member(call).ok_or_else(|| range.clone())?.end;
            IteratorMatch::new("clippy::iter_nth", message, range).replace(
                start..end,
                MACHINE,
                if *mutable { "get_mut" } else { "get" }.to_owned(),
            )
        }
        ("nth", Sequence::Iterator { .. } | Sequence::Chars, Some(index)) if literal_zero(index) => IteratorMatch::new(
            "clippy::iter_nth_zero",
            "called `.nth(0)` on a `std::iter::Iterator`, when `.next()` is equivalent",
            range.clone(),
        )
        .replace(range, MACHINE, format!("{}.next()", text(input)?)),
        ("skip", _, Some(count)) if literal_zero(count) => IteratorMatch::new(
            "clippy::iter_skip_zero",
            "usage of `.skip(0)`",
            count.range(),
        )
        .replace(count.range(), REVIEW, "1".to_owned()),
        ("step_by", _, Some(step)) if facts.zero_constant || literal_zero(step) => IteratorMatch::new(
            "clippy::iterator_step_by_zero",
            "`Iterator::step_by(0)` will panic at runtime",
            range,
        ),
        ("next", _, Some(arg)) => next(input, arg, range, inner == Some("skip"), origin)?,
        _ => return Ok(None),
    };
    // A comment between tokens can disappear even from a partial replacement.
    let mut hit = hit;
    if let Some((span, ..)) = &hit.suggestion
        && call
            .tokens()
            .any(|(kind, r)| matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)) && span.contains(&r.start))
    {
        hit.suggestion = None;
    }
    // The standard iterators below borrow their inputs and own no value with a destructor.
    // A generic iterator or its clone can override nth. Borrowing it can also postpone Drop.
    // A named or move predicate needs separate evidence about the lifetime of its captures.
    hit.preserves_effects = matches!(
        origin,
        Sequence::Bytes | Sequence::Chars | Sequence::Elements { .. } | Sequence::ByteSlice
    ) && (inner != Some("filter") || argument.is_some_and(|arg| arg.text().starts_with(b"|")));
    Ok(Some(hit))
}

fn next(
    input: SyntaxNode<'_>,
    argument: SyntaxNode<'_>,
    mut range: Range<usize>,
    skip: bool,
    origin: &Sequence,
) -> Result<IteratorMatch, Range<usize>> {
    let arg = text(argument)?;
    let receiver = text(input)?;
    let (rule, message, change) = if skip {
        range.start = input.range().end;
        (
            "clippy::iter_skip_next",
            "called `skip(..).next()` on an iterator",
            format!(".nth({arg})"),
        )
    } else {
        (
            "clippy::filter_next",
            "called `filter(..).next()` on an `Iterator`",
            format!("{receiver}.find({arg})"),
        )
    };
    let mut hit = IteratorMatch::new(rule, message, range.clone());
    let mode = if let Sequence::Iterator {
        immutable: Some(binding),
    } = origin
    {
        let note = if skip {
            format!("for this change `{receiver}` has to be mutable")
        } else {
            format!("you will also need to make `{receiver}` mutable, because `find` takes `&mut self`")
        };
        hit.related = Some((binding.clone(), note));
        "Unspecified"
    } else {
        MACHINE
    };
    Ok(hit.replace(range, mode, change))
}
