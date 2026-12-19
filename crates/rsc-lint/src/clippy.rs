//! Native predicates for comparison with Clippy. They have no effect on the active registry.
//!
//! The caller supplies the effective levels after configuration and source suppressions.
//! A candidate is evidence for a comparison. It never authorizes an edit or replaces a driver result.

pub mod cargo;
pub mod config;
mod formatting;
mod iteration;
mod methods;
mod numeric;
mod patterns;
mod policy;
mod precedence;
mod raw;
mod source;
mod visibility;

pub use cargo::{
    CARGO_COMMON_METADATA, CargoPolicy, FeatureName, NEGATIVE_FEATURE_NAMES, PackageMetadata, REDUNDANT_FEATURE_NAMES,
    feature_names, workspace_features,
};
pub use formatting::{FormattingMatch, formatting};
pub use iteration::{IteratorMatch, iterator_call};
pub use methods::{
    ElementAccess, GET_FIRST, GET_LAST_WITH_LEN, ITER_NEXT_SLICE, MethodEdit, element_access, get_first, method_edit,
};
pub use numeric::{NumericMatch, NumericOptions, numeric_literal, numeric_token};
pub use patterns::{PatternChecks, PatternMatch, REST_PATTERN_ACCESSIBLE_FIELD};
pub use policy::{
    AttributeMatch, CrateLevel, CratePolicy, Decision, LevelLimit, RulePolicy, SourcePolicy, attribute_argument,
};
pub use precedence::{PrecedenceMatch, precedence};
pub use raw::{NEEDLESS_RAW_STRINGS, RawStringMatch, raw_string};
pub use source::{
    AttributeChecks, ItemError, ItemMatch, ItemOrigin, SINGLE_COMPONENT_PATH_IMPORTS, SourceChecks, SourceItem,
    SourceMatch, calls, casts, conversions, expressions, import_deletions, macros, types, verified,
};
pub use visibility::{VisibilityMatch, item_visibility};

use std::{collections::BTreeSet, fmt};

use rsc_syntax::{NodeKind as N, SyntaxNode};

fn binary(node: SyntaxNode<'_>) -> Option<[SyntaxNode<'_>; 3]> {
    let mut children = node.child_nodes().filter(|n| n.kind() != N::Attribute);
    let left = children.next()?;
    let op = children.next()?;
    let right = children.next()?;
    (op.kind() == N::Operator && children.next().is_none()).then_some([left, op, right])
}

/// The rule for placeholder binding names.
pub const DISALLOWED_NAMES: &str = "clippy::disallowed_names";
/// The rule for integer operations that leave an operand unchanged.
pub const IDENTITY_OP: &str = "clippy::identity_op";

/// Check a resolved local binding outside test contexts. Use the identifier's original spelling and expansion context.
/// A macro can introduce a binding or keep an authored identifier from an argument.
/// Pass the validated `disallowed-names` set. An absent setting or a `..` entry includes the defaults.
/// A raw identifier retains its prefix. Never pass a path that might resolve to a constant.
pub fn disallowed_name<'a>(
    spelling: &'a str,
    expanded: bool,
    configured: Option<&BTreeSet<&str>>,
) -> Option<impl fmt::Display + use<'a>> {
    if expanded || spelling.starts_with("r#") {
        return None;
    }
    let found = configured.is_some_and(|names| names.contains(spelling))
        || matches!(spelling, "foo" | "baz" | "quux") && configured.is_none_or(|names| names.contains(".."));
    found.then(|| fmt::from_fn(move |f| write!(f, "use of a disallowed/placeholder name `{spelling}`")))
}

/// A resolved operator can come from a macro argument or an expansion in this crate or a dependency.
/// Use the expression's expansion context. A macro can preserve an authored argument unchanged.
#[derive(Clone, Copy, Debug)]
pub struct BinaryOperator<'a> {
    /// Original bytes at the compiler-selected operator range.
    pub text: &'a [u8],
    /// Whether the expression itself comes from an expansion.
    pub expanded: bool,
}

impl<'a> From<rsc_syntax::SyntaxOperator<'a>> for BinaryOperator<'a> {
    fn from(operator: rsc_syntax::SyntaxOperator<'a>) -> Self {
        Self {
            text: operator.text(),
            expanded: false,
        }
    }
}

/// The operand that survives the removal of an identity operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RetainedOperand {
    /// Keep the expression before the operator.
    Left,
    /// Keep the expression after the operator.
    Right,
}

impl fmt::Display for RetainedOperand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("this operation has no effect")
    }
}

/// Check one resolved primitive integer operation. Use the actual integer type for the constant values.
/// `None` means a nonconstant operand. A named user constant does not count as a simple constant.
/// Do not call this predicate on unknown types, overloaded operators, or unqualified constant evaluation.
/// For a shift, only a zero right operand matters. A single-bit mask such as `1 << 0` is intentional.
pub fn identity_op<T>(operator: BinaryOperator<'_>, left: Option<T>, right: Option<T>) -> Option<RetainedOperand>
where
    T: Copy + Ord + From<bool> + std::ops::Not<Output = T> + std::ops::Sub<Output = T>,
{
    use RetainedOperand::{Left, Right};
    if operator.expanded {
        return None;
    }
    let zero = T::from(false);
    let one = T::from(true);
    let either = |value| {
        if left == Some(value) {
            Some(Right)
        } else {
            (right == Some(value)).then_some(Left)
        }
    };
    match operator.text {
        b"+" | b"|" | b"^" => either(zero),
        b"-" | b">>" => (right == Some(zero)).then_some(Left),
        b"<<" => (right == Some(zero) && left != Some(one)).then_some(Left),
        b"*" => either(one),
        b"/" => (right == Some(one)).then_some(Left),
        b"&" => either(!zero),
        b"%" => left
            .zip(right)
            .is_some_and(|(a, b)| {
                // Compare magnitudes without negating the minimum signed integer.
                match (a < zero, b < zero) {
                    (false, false) => a < b,
                    (true, true) => a > b,
                    (false, true) => zero - a > b,
                    (true, false) => a > zero - b,
                }
            })
            .then_some(Left),
        _ => None,
    }
}

/// The order of the resolved primitive operands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrimitiveOrder {
    /// Exactly one of less, equal and greater holds.
    Total,
    /// Either operand can be NaN. All three comparisons can then be false.
    Float,
}

/// Reduce two comparisons on the same pair of stable values. Use resolved keys as for [`eq_op`].
/// Exclude overloaded operators and operands with effects. The replacement must also work for unordered pairs.
pub fn double_comparisons<K: Eq>(
    order: PrimitiveOrder,
    join: BinaryOperator<'_>,
    (first, left): (BinaryOperator<'_>, [K; 2]),
    (second, right): (BinaryOperator<'_>, [K; 2]),
) -> Option<&'static str> {
    if join.expanded || first.expanded || second.expanded || left != right {
        return None;
    }
    match (join.text, first.text, second.text) {
        (b"||", b"<", b">") | (b"||", b">", b"<") => (order == PrimitiveOrder::Total).then_some("!="),
        (b"||", b"<", b"==") | (b"||", b"==", b"<") => Some("<="),
        (b"||", b">", b"==") | (b"||", b"==", b">") => Some(">="),
        (b"&&", b"<=", b">=") | (b"&&", b">=", b"<=") => Some("=="),
        (b"&&", b"<=", b"!=") | (b"&&", b"!=", b"<=") => Some("<"),
        (b"&&", b">=", b"!=") | (b"&&", b"!=", b">=") => Some(">"),
        _ => None,
    }
}

/// Compare a nonnegative integer literal cast to a thin raw pointer with the target alignment in bytes.
/// Supply the resolved alignment for the pointee. Use this check only where the API is available.
/// A smaller address can encode a different resource identifier.
pub fn manual_dangling_ptr(
    address: u128,
    alignment: Option<std::num::NonZeroU64>,
    mutable: bool,
) -> Option<&'static str> {
    (address == u128::from(alignment?.get())).then_some(if mutable { "dangling_mut" } else { "dangling" })
}

/// Equal operands in a binary expression.
pub const EQ_OP: &str = "clippy::eq_op";

/// Compare stable keys for resolved, side-effect-free operands outside test functions and expansions.
/// Use binding identities or typed constants. A call or an unknown identity has no key.
/// Textual equality cannot distinguish bindings or prove that two evaluations return the same value.
pub fn eq_op<'a, K: Eq>(
    operator: BinaryOperator<'a>,
    left: Option<K>,
    right: Option<K>,
) -> Option<impl fmt::Display + use<'a, K>> {
    if operator.expanded {
        return None;
    }
    let op = str::from_utf8(operator.text).ok()?;
    (matches!(
        op,
        "==" | "!=" | "<" | "<=" | ">" | ">=" | "-" | "/" | "&" | "|" | "^" | "&&" | "||"
    ) && left? == right?)
        .then(|| fmt::from_fn(move |f| write!(f, "equal expressions as operands to `{op}`")))
}

/// Compare both arguments of a direct standard equality assertion outside test functions.
/// Use the resolved macro name and the same stable keys as [`eq_op`].
/// Preserve the identity of named user constants. A standard numeric constant can use its evaluated value.
/// The primary range starts at the first argument and ends after the second. Exclude any message.
pub fn eq_assertion<'a, K: Eq>(
    name: &'a str,
    left: Option<K>,
    right: Option<K>,
) -> Option<impl fmt::Display + use<'a, K>> {
    (matches!(name, "assert_eq" | "assert_ne" | "debug_assert_eq" | "debug_assert_ne") && left? == right?)
        .then(|| fmt::from_fn(move |f| write!(f, "identical args used in this `{name}!` macro call")))
}

/// One resolved operand of a primitive integer operation. Parentheses do not change its form.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IntegerOperand<T> {
    /// A reference to an integer.
    Reference,
    /// An integer literal with its typed value.
    Literal(T),
    /// Unary minus with its evaluated result.
    Negated(T),
    /// Another simple constant, excluding named user constants and casts.
    Constant(T),
    /// A known integer expression outside these constant forms.
    Other,
}

/// Compare three rules on one binary expression. Supply the actual integer type, excluding overloads and unknown facts.
/// Use the original operator bytes at the compiler-selected range, including operators inside macro arguments.
/// Check division and remainder even in a dependency macro. Resolve their levels at the call site.
/// A zero numerator and an integer divisor can produce two independent findings.
pub fn integer_checks<T>(
    operator: BinaryOperator<'_>,
    left: IntegerOperand<T>,
    right: IntegerOperand<T>,
) -> impl Iterator<Item = (&'static str, &'static str)>
where
    T: Copy + Ord + From<bool> + std::ops::Not<Output = T>,
{
    use IntegerOperand::{Constant, Literal, Negated, Reference};
    let zero = T::from(false);
    let is_zero = |x| matches!(x, Literal(v) | Negated(v) | Constant(v) if v == zero);
    let erases = match operator.text {
        b"/" => is_zero(left),
        b"*" | b"&" => is_zero(left) || is_zero(right),
        _ => false,
    };
    let remainder = match (operator.text, right) {
        (b"%", Literal(n)) if n == T::from(true) => Some("any number modulo 1 will be 0"),
        (b"%", Negated(n)) if n < zero && n == !zero => Some("any number modulo -1 will panic/overflow or result in 0"),
        _ => None,
    };
    [
        (!operator.expanded && erases).then_some((
            "clippy::erasing_op",
            "this operation will always return zero. This is likely not the intended outcome",
        )),
        remainder.map(|m| ("clippy::modulo_one", m)),
        (operator.text == b"/" && left != Reference && right != Reference)
            .then_some(("clippy::integer_division", "integer division")),
    ]
    .into_iter()
    .flatten()
}
