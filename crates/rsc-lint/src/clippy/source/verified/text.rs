//! The text of an expression in an edit, with the parentheses that its new place needs, as the pinned `Sugg` writes it.
//! An operation has one space on each side of its operator. A line break or a comment there stays: the formatter owns
//! the lines, and an edit must not remove a comment.

use super::*;
use rsc_analysis::{Ty, Typed};
use std::fmt;

pub(super) use rsc_analysis::unescape;

pub(super) enum Text<'a> {
    /// An expression that needs no parentheses in any place.
    Closed(&'a str),
    /// An expression that needs parentheses as an operand or as a receiver.
    Open(&'a str),
    /// The left side, the operator between its gaps, the right side, and the operator of the opposite comparison.
    Operation([&'a str; 5], Option<&'static str>),
    /// The negation of a value.
    Not(Box<Self>),
}

impl<'a> Text<'a> {
    /// Without `typed`, the negation of an ordering keeps the ordering in parentheses.
    pub(super) fn of(n: Node<'a>, typed: Option<&Typed<'_, '_>>) -> Self {
        let value = unwrapped(n);
        let own = value.range() == n.range();
        match value.kind() {
            N::Binary if let Some([a, o, b]) = binary(value) => {
                let gap = |r: Span| Some(slice(n, r)).filter(|g| g.contains(['\n', '/'])).unwrap_or(" ");
                let sides = [
                    src(a),
                    gap(a.range().end..o.range().start),
                    src(o),
                    gap(o.range().end..b.range().start),
                    src(b),
                ];
                Self::Operation(sides, opposite(src(o), [a, b], typed))
            }
            N::Range => Self::Open(src(value)),
            N::Prefix
                if src(value).starts_with('!')
                    && let Some(inner) = arg(value)
                    && typed
                        .and_then(|t| t.ty(inner))
                        .is_none_or(|ty| matches!(ty, Ty::Std("bool", _) | Ty::Unknown)) =>
            {
                Self::Not(Box::new(Self::of(inner, typed)))
            }
            N::Prefix | N::Let | N::LetChain if own => Self::Open(src(n)),
            N::Expression if own && (closure(value) || ["if", "match"].iter().any(|w| word(value, w))) => {
                Self::Open(src(n))
            }
            _ => Self::Closed(src(n)),
        }
    }

    /// The text as an operand or as a receiver.
    pub(super) fn enclosed(&self) -> Cow<'a, str> {
        match self {
            Self::Closed(text) => (*text).into(),
            _ => format!("({self})").into(),
        }
    }

    pub(super) fn not(self) -> Self {
        match self {
            Self::Not(value) => *value,
            Self::Operation([a, before, _, after, b], Some(opposite)) => {
                Self::Operation([a, before, opposite, after, b], None)
            }
            value => Self::Not(Box::new(value)),
        }
    }
}

impl fmt::Display for Text<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Closed(text) | Self::Open(text) => f.write_str(text),
            Self::Operation(parts, _) => parts.iter().try_for_each(|part| f.write_str(part)),
            // A prefix expression needs no parentheses below another prefix operator.
            Self::Not(value) => match &**value {
                Self::Open(text) if text.starts_with(['*', '!', '-', '&']) => write!(f, "!{text}"),
                Self::Not(_) => write!(f, "!{value}"),
                _ => write!(f, "!{}", value.enclosed()),
            },
        }
    }
}

// Only a total order turns around: for a NaN `!(a < b)` holds and `a >= b` does not. An unknown type can have such a
// value too. The library requires that `!=` is the opposite of `==`.
fn opposite(operator: &str, sides: [Node<'_>; 2], typed: Option<&Typed<'_, '_>>) -> Option<&'static str> {
    let ordered = |ty: Ty| match ty.peeled() {
        Ty::Std(name, _) => {
            rsc_analysis::INTEGERS.contains(name) || matches!(*name, "bool" | "char" | "str" | "String")
        }
        _ => false,
    };
    // The function does not state the type of an integer without a suffix, or of a local with such a value.
    let digits = |text: &str| text.replace('_', "").parse::<u128>().is_ok();
    let total = |v: Node<'_>| {
        let value = || {
            let locals = typed?.locals();
            locals.get(locals.at(bare(v).range().start)?)?.value.clone()
        };
        digits(src(bare(v)))
            || typed.and_then(|t| t.ty(v)).is_some_and(ordered)
            || identifier(bare(v)) && value().is_some_and(|r| digits(slice(v, r)))
    };
    match operator {
        "==" => Some("!="),
        "!=" => Some("=="),
        "<" | ">=" | ">" | "<=" if !sides.into_iter().any(total) => None,
        "<" => Some(">="),
        ">=" => Some("<"),
        ">" => Some("<="),
        "<=" => Some(">"),
        _ => None,
    }
}

/// The text of an expression in a place of its own.
pub(super) fn written(n: Node<'_>) -> Cow<'_, str> {
    match Text::of(n, None) {
        Text::Closed(text) | Text::Open(text) => text.into(),
        text => text.to_string().into(),
    }
}

/// The text of an expression as the receiver of a method.
pub(super) fn receiver(n: Node<'_>) -> Cow<'_, str> {
    Text::of(n, None).enclosed()
}
