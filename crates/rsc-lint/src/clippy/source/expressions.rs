//! Statement and expression checks. Only direct children can supply the relevant operators or punctuation.

use rsc_syntax::{Base, Edition, Element, Kind, Literal, LiteralExpr, NodeKind as N, SyntaxNode};

use super::{Change, MACHINE, Passes, SourceMatch, preserve_comments, text};
use crate::{
    attribute::trivia,
    clippy::{
        BinaryOperator, FormattingMatch, IDENTITY_OP, IntegerOperand, PrecedenceMatch, PrimitiveOrder, RetainedOperand,
        binary, double_comparisons, formatting, identity_op, integer_checks, precedence,
    },
};

pub(super) const SHORTHAND: &str = "clippy::redundant_field_names";
pub(super) const ROUNDING: &str = "clippy::unused_rounding";
pub(super) const ENVIRONMENT: &str = "clippy::option_env_unwrap";
pub(super) const GROUPINGS: &str = "clippy::suspicious_operation_groupings";
pub(super) const OFFSET: &str = "clippy::int_plus_one";
pub(super) const RANGE: &str = "clippy::almost_complete_range";
pub(super) const UNIT: &str = "clippy::unused_unit";

fn authored(op: SyntaxNode<'_>) -> BinaryOperator<'_> {
    BinaryOperator {
        text: op.text(),
        expanded: false,
    }
}

// The caller has verified the parameter type. Keep its raw spelling and exclude compound expressions.
fn parameter(node: SyntaxNode<'_>) -> Option<&str> {
    match node.single_token()? {
        Kind::Ident | Kind::RawIdent => text(node).ok(),
        _ => None,
    }
}

/// Compare a direct primitive operation on independently typed parameters and integer literals.
/// Verify the operand facts against this expression. Exclude adjustments, overloads, expansions and inferred bindings.
/// Use `integer_checks` separately for operations in expansions.
pub fn integer<T>(node: SyntaxNode<'_>, left: IntegerOperand<T>, right: IntegerOperand<T>) -> Vec<SourceMatch<'static>>
where
    T: Copy + Ord + From<bool> + std::ops::Not<Output = T> + std::ops::Sub<Output = T>,
{
    let mut hits = Vec::new();
    let Some([a, op, b]) = binary(node) else { return hits };
    let value = |x| {
        if let IntegerOperand::Literal(v) = x {
            Some(v)
        } else {
            None
        }
    };
    let op = authored(op);
    if let Some(keep) = identity_op(op, value(left), value(right)) {
        let mut hit = SourceMatch::new(IDENTITY_OP, node.range(), keep.to_string());
        let (operand, removed) = if keep == RetainedOperand::Left { (a, b) } else { (b, a) };
        if removed.kind() == N::Literal
            && let Some(name) = parameter(operand)
        {
            hit = hit.replace(MACHINE, name.to_owned());
        }
        hits.push(hit);
    }
    for (rule, message) in integer_checks(op, left, right) {
        let mut hit = SourceMatch::new(rule, node.range(), message);
        if rule == "clippy::integer_division" {
            hit = hit.advice("division of integers may cause loss of precision. consider using floats");
        }
        hits.push(hit);
    }
    preserve_comments(node, &mut hits);
    hits
}

/// Compare two direct comparisons of stable primitive parameters. Supply the resolved keys in source order.
/// Exclude expansions, adjustments, effects and overloaded operators. Include unordered pairs for floats.
pub fn comparisons<K: Eq>(
    node: SyntaxNode<'_>,
    order: PrimitiveOrder,
    first: [K; 2],
    second: [K; 2],
) -> Option<SourceMatch<'static>> {
    let [a, join, b] = binary(node)?;
    let [x, one, y] = binary(a)?;
    let [u, two, v] = binary(b)?;
    let relation = double_comparisons(order, authored(join), (authored(one), first), (authored(two), second))?;
    let mut hit = SourceMatch::new(
        "clippy::double_comparisons",
        node.range(),
        "this binary expression can be simplified",
    );
    if x.text() == u.text()
        && y.text() == v.text()
        && let (Some(left), Some(right)) = (parameter(x), parameter(y))
    {
        hit = hit.replace(MACHINE, format!("{left} {relation} {right}"));
    }
    preserve_comments(node, std::slice::from_mut(&mut hit));
    Some(hit)
}

pub(super) fn visit<'a>(node: SyntaxNode<'a>, run: &Passes, mut emit: impl FnMut(SourceMatch<'a>)) {
    let layout = |m: FormattingMatch| {
        let mut hit = SourceMatch::new(m.rule, m.range, m.message);
        hit.advice = Some(m.advice);
        hit
    };
    let order = |m: PrecedenceMatch<'a>| {
        let help = if node.kind() == N::Postfix {
            "consider parenthesizing the closure"
        } else {
            "consider parenthesizing your expression"
        };
        let mut hit = SourceMatch::new(m.rule, node.range(), m.message).advice(help);
        hit.change = Change::Precedence(m, 0);
        hit
    };
    let hit = match node.kind() {
        N::Statement if run.unit_tail && unit(node) => Some(delete_unit(
            node,
            node.range(),
            "unneeded unit expression",
            "remove the final `()`",
        )),
        N::Expression if run.unit_returns && matches!(node.text(), [b'r', ..] | [b'b', ..]) => {
            let Some((_, keyword)) = node.tokens().next() else {
                return;
            };
            if matches!(&node.source()[keyword], b"return" | b"break")
                && let Some(value) = node.child_nodes().last().filter(|n| unit(*n))
            {
                Some(delete_unit(node, value.range(), "unneeded `()`", "remove the `()`"))
            } else {
                None
            }
        }
        N::Statement if run.placeholder => placeholder(node),
        N::Binary if run.precedence || run.operators || run.assignments || run.groupings || run.offsets => {
            let Some(parts) = binary(node) else { return };
            if run.offsets && offset(parts) {
                // A strict comparison can remove an overflow or a call to an overloaded operator.
                emit(
                    SourceMatch::new(OFFSET, node.range(), "unnecessary `>= y + 1` or `x - 1 >=`")
                        .advice("check for overflow and overloaded operators before using a strict comparison"),
                );
            }
            if run.groupings
                && let Some(m) = groupings(parts)
            {
                emit(m);
            }
            if run.precedence
                && let Some(m) = precedence::operators(parts)
            {
                emit(order(m));
            }
            if run.operators
                && let Some(m) = formatting::operators(parts)
            {
                emit(layout(m));
            }
            if !run.assignments {
                return;
            }
            assignments(node, parts)
        }
        N::Expression if (run.branches || run.alternatives) && node.text().starts_with(b"if") => {
            let Some(parts) = formatting::alternatives(node) else {
                return;
            };
            // The missing final branch precedes a layout warning. An empty block follows it.
            let mut alternative = if run.alternatives { branch(parts) } else { None };
            if parts[1].kind() == N::Expression
                && let Some(hit) = alternative.take()
            {
                emit(hit);
            }
            if run.branches
                && let Some(m) = formatting::branch(parts)
            {
                emit(layout(m));
            }
            alternative
        }
        N::Block if run.adjacent => return formatting(node, |m| emit(layout(m))),
        N::Aggregate if run.arrays && node.text().starts_with(b"[") => return formatting(node, |m| emit(layout(m))),
        N::Aggregate if run.shorthand && node.text().ends_with(b"}") => return shorthand(node, emit),
        N::Aggregate | N::Postfix if run.parentheses && node.text().ends_with(b")") => parentheses(node),
        _ => None,
    };
    if node.kind() == N::Postfix {
        if run.precedence
            && let Some(m) = precedence(node)
        {
            emit(order(m));
        }
        if (run.rounding || run.environment)
            && let Some(m) = literal_call(node, run)
        {
            emit(m);
        }
    }
    if let Some(hit) = hit {
        emit(hit);
    }
}

fn offset([left, op, right]: [SyntaxNode<'_>; 3]) -> bool {
    let add = match op.text() {
        b"<=" => true,
        b">=" => false,
        _ => return false,
    };
    let shifted = |node: SyntaxNode<'_>, plus| {
        node.kind() == N::Binary
            && binary(node).is_some_and(|[a, sign, b]| {
                if plus {
                    sign.text() == b"+" && (one(a) || one(b))
                } else {
                    sign.text() == b"-" && one(b)
                }
            })
    };
    shifted(left, add) || shifted(right, !add)
}

// In each radix the value one has only leading zeroes and one final digit.
fn one(node: SyntaxNode<'_>) -> bool {
    let Some(Kind::Literal(Literal::Integer(base))) = node.single_token() else {
        return false;
    };
    let digits = if base == Base::Decimal {
        node.text()
    } else {
        &node.text()[2..]
    };
    digits
        .iter()
        .copied()
        .take_while(|&b| b != b'u' && b != b'i')
        .filter(|&b| b != b'_')
        .skip_while(|&b| b == b'0')
        .eq(*b"1")
}

pub(super) fn range(node: SyntaxNode<'_>, inclusive: bool) -> Option<SourceMatch<'_>> {
    let bound = |mut n: SyntaxNode<'_>| {
        while let Some(inner) = enclosed(n) {
            n = inner;
        }
        Some((n.single_token()?, LiteralExpr::cast(n)?.ascii()?))
    };
    let mut parts = node
        .children()
        .filter(|part| !matches!(part, Element::Token(k, _) if trivia(*k)));
    let Element::Node(first) = parts.next()? else {
        return None;
    };
    let (kind, start) = bound(first)?;
    // Expressions store the operator as a node. Patterns keep its two punctuation tokens.
    let dots = match parts.next()? {
        Element::Node(op) if op.kind() == N::Operator && op.text() == b".." => op.range(),
        Element::Token(Kind::Punct(b'.'), a) => match parts.next()? {
            Element::Token(Kind::Punct(b'.'), b) if a.end == b.start => a.start..b.end,
            _ => return None,
        },
        _ => return None,
    };
    let Element::Node(last) = parts.next()? else {
        return None;
    };
    let (other, end) = bound(last)?;
    if kind != other || parts.next().is_some() || !matches!((start, end), (b'a', b'z') | (b'A', b'Z') | (b'0', b'9')) {
        return None;
    }
    let mut hit = SourceMatch::new(RANGE, node.range(), "almost complete ascii range");
    // Before Rust 1.26 a pattern takes `...` and an expression has no inclusive form.
    if inclusive || node.kind() == N::Pattern {
        hit = hit.advice("use an inclusive range");
        hit.change = Change::Suggest(dots, "MaybeIncorrect", if inclusive { "..=" } else { "..." }.into());
    }
    Some(hit)
}

fn unit(node: SyntaxNode<'_>) -> bool {
    node.text().starts_with(b"(")
        && node.text().ends_with(b")")
        && node
            .tokens()
            .filter(|(k, _)| !trivia(*k))
            .map(|(k, _)| k)
            .eq([Kind::Punct(b'('), Kind::Punct(b')')])
}

fn delete_unit(
    node: SyntaxNode<'_>,
    range: std::ops::Range<usize>,
    message: &'static str,
    help: &'static str,
) -> SourceMatch<'static> {
    let mut hit = SourceMatch::new(UNIT, range, message);
    // Tail expressions run early. Explicit returns and signatures run after expansion.
    hit.late = node.kind() != N::Statement;
    if !node.source()[hit.range.clone()].contains(&b'/') {
        hit = hit.advice(help);
        hit.change = Change::Replace("");
    }
    hit
}

// Whether the last statement of a block has a value that the program never reaches.
fn endless(statement: SyntaxNode<'_>) -> bool {
    let word = |n: SyntaxNode<'_>, words: &[&[u8]]| {
        n.tokens()
            .find(|(k, _)| !trivia(*k))
            .is_some_and(|(_, r)| n.source().get(r).is_some_and(|t| words.contains(&t)))
    };
    let mut nodes = statement.child_nodes();
    let (Some(value), None) = (nodes.next(), nodes.next()) else {
        return false;
    };
    if statement.kind() != N::Statement || statement.text().ends_with(b";") || value.kind() != N::Expression {
        return false;
    }
    let called = value.child_nodes().any(|n| n.kind() == N::TokenTree);
    if called {
        let path = value.child_nodes().next().map_or(&b""[..], SyntaxNode::text);
        let name = path.rsplit(|b| *b == b':').next().unwrap_or_default();
        return [&b"panic"[..], b"todo", b"unimplemented", b"unreachable"].contains(&name);
    }
    word(value, &[b"return", b"break", b"continue"])
        || word(value, &[b"loop"])
            && !value
                .descendants()
                .any(|n| n.kind() == N::Expression && word(n, &[b"break"]))
}

pub(super) fn unit_return(item: SyntaxNode<'_>) -> Option<SourceMatch<'_>> {
    let result = item.child_nodes().filter(|n| n.kind() == N::Type).last()?;
    if !unit(result) {
        return None;
    }
    if item.kind() == N::Item {
        let body = item.child_nodes().find(|n| n.kind() == N::Block)?;
        // The result of an `async fn` is a future. From the 2024 edition, a body that never ends needs the type.
        let future = item
            .children()
            .any(|c| matches!(c, Element::Token(_, r) if item.source().get(r.clone()) == Some(b"async")));
        if future || item.edition() >= Edition::E2024 && body.child_nodes().last().is_some_and(endless) {
            return None;
        }
    }
    let mut line_comment = false;
    let arrow = item.children().find_map(|part| match part {
        Element::Token(Kind::Punct(b'-'), range) if range.start < result.range().start => Some(range.start),
        Element::Token(Kind::Whitespace, _) => None,
        _ => {
            line_comment = matches!(part, Element::Token(Kind::LineComment(_), _));
            None
        }
    })?;
    let start = item.range().start;
    let before = str::from_utf8(&item.source()[start..arrow]).ok()?;
    let mut hit = delete_unit(
        item,
        start + before.trim_end().len()..result.range().end,
        "unneeded unit return type",
        "remove the `-> ()`",
    );
    // Removing the preceding newline would put the body inside the comment.
    if line_comment && matches!(hit.change, Change::Replace(_)) {
        hit.change = Change::Remove(arrow..result.range().end);
    }
    Some(hit)
}

// In parallel field comparisons, a repeated field on one side may be a typo.
// Even if the replacement compiles, only the author knows which coordinates should agree.
fn groupings([left, op, right]: [SyntaxNode<'_>; 3]) -> Option<SourceMatch<'_>> {
    if !matches!(op.text(), b"&&" | b"||" | b"+" | b"-" | b"*" | b"/") {
        return None;
    }
    let field = |operand: SyntaxNode<'_>| {
        if operand.kind() != N::Postfix {
            return None;
        }
        let Element::Token(Kind::Ident | Kind::RawIdent, range) = operand.children().last()? else {
            return None;
        };
        Some(range)
    };
    let pair = |term| {
        let [a, relation, b] = binary(term)?;
        if !matches!(
            relation.text(),
            b"==" | b"!=" | b"<" | b">" | b"<=" | b">=" | b"+" | b"-" | b"*" | b"/"
        ) {
            return None;
        }
        Some([field(a)?, field(b)?])
    };
    // In a left-associated chain, the inner binary node already checks the previous pair.
    let previous = binary(left).filter(|[_, link, _]| link.text() == op.text());
    let term = previous.map_or(left, |[_, _, last]| last);
    let left = enclosed(term).unwrap_or(term);
    let right = enclosed(right).unwrap_or(right);
    let first = pair(left)?;
    let second = pair(right)?;
    let source = op.source();
    let same = |[a, b]: &[std::ops::Range<usize>; 2]| source[a.clone()] == source[b.clone()];
    let (baseline, node, [a, b]) = match (same(&first), same(&second)) {
        (true, false) => (&source[first[0].clone()], right, second),
        (false, true) if previous.is_none() => (&source[second[0].clone()], left, first),
        _ => return None,
    };
    let (old, new) = if &source[a.clone()] == baseline { (a, b) } else { (b, a) };
    let range = node.range();
    let mut replacement = str::from_utf8(node.text()).ok()?.to_owned();
    replacement.replace_range(
        old.start - range.start..old.end - range.start,
        str::from_utf8(&source[new]).ok()?,
    );
    let mut hit = SourceMatch::new(
        GROUPINGS,
        range,
        "this sequence of operators looks suspiciously like a bug",
    )
    .advice("did you mean");
    hit.change = Change::Proposal("MaybeIncorrect", replacement.into());
    Some(hit)
}

fn shorthand<'a>(node: SyntaxNode<'a>, mut emit: impl FnMut(SourceMatch<'a>)) {
    let source = node.source();
    let mut parts = node
        .children()
        .filter(|e| !matches!(e, Element::Token(k, _) if trivia(*k)));
    while let Some(part) = parts.next() {
        let Element::Token(Kind::Ident | Kind::RawIdent, name) = part else {
            continue;
        };
        if !matches!(parts.next(), Some(Element::Token(Kind::Punct(b':'), _))) {
            continue;
        }
        let Some(Element::Node(value)) = parts.next() else {
            continue;
        };
        if value.kind() != N::Path {
            continue;
        }
        let field = &source[name.clone()];
        let path = value.text();
        if field.strip_prefix(b"r#").unwrap_or(field) != path.strip_prefix(b"r#").unwrap_or(path) {
            continue;
        }
        let range = name.start..value.range().end;
        let mut hit = SourceMatch::new(SHORTHAND, range, "redundant field names in struct initialization");
        hit.site = node.range().start;
        if !source[name.end..value.range().start].contains(&b'/')
            && let Ok(text) = str::from_utf8(field)
        {
            hit = hit.advice("replace it with");
            hit.change = Change::Replace(text);
        }
        emit(hit);
    }
}

fn literal_call<'a>(call: SyntaxNode<'a>, run: &Passes) -> Option<SourceMatch<'a>> {
    let receiver = call.method_receiver()?;
    if run.environment && receiver.kind() == N::Expression {
        let mut parts = receiver.child_nodes();
        let path = parts.next()?;
        if path.kind() == N::Path
            && path.text() == b"option_env"
            && parts.next()?.kind() == N::TokenTree
            && matches!(rsc_analysis::method_name(call)?, "unwrap" | "expect")
        {
            return Some(
                SourceMatch::new(
                    ENVIRONMENT,
                    call.range(),
                    "this will panic at run-time if the environment variable doesn't exist at compile-time",
                )
                .advice("consider using the `env!` macro instead"),
            );
        }
        return None;
    }
    if !run.rounding
        || !matches!(
            receiver.single_token()?,
            Kind::Literal(Literal::Float | Literal::Integer(Base::Decimal))
        )
    {
        return None;
    }
    let method = rsc_analysis::method_name(call)?;
    if !matches!(method, "round" | "ceil" | "floor") || call.child_nodes().nth(1).is_some() {
        return None;
    }
    let text = str::from_utf8(receiver.text()).ok()?;
    let digits = text
        .strip_suffix("f32")
        .or_else(|| text.strip_suffix("f64"))?
        .trim_end_matches('_');
    let value = if digits.contains('_') {
        digits.replace('_', "").parse::<f64>()
    } else {
        digits.parse()
    }
    .ok()?;
    if value.fract() != 0.0 {
        return None;
    }
    let mut hit = SourceMatch::new(
        ROUNDING,
        call.range(),
        format!("used the `{method}` method with a whole number float"),
    );
    if !call.source()[receiver.range().end..call.range().end].contains(&b'/') {
        hit = hit.advice(format!("remove the `{method}` method call"));
        hit.change = Change::Replace(text);
    }
    Some(hit)
}

fn placeholder(stmt: SyntaxNode<'_>) -> Option<SourceMatch<'_>> {
    let source = stmt.source();
    let mut parts = stmt.children().filter(|e| match e {
        Element::Token(k, _) => !trivia(*k),
        Element::Node(n) => n.kind() != N::Attribute,
    });
    let Element::Token(_, start) = parts.next()? else {
        return None;
    };
    if &source[start.clone()] != b"let" {
        return None;
    }
    let Element::Node(pattern) = parts.next()? else {
        return None;
    };
    let Element::Token(Kind::Punct(b':'), colon) = parts.next()? else {
        return None;
    };
    let Element::Node(ty) = parts.next()? else { return None };
    if ty.kind() != N::Type || ty.text() != b"_" {
        return None;
    }
    let mut hit = SourceMatch::new(
        "clippy::let_with_type_underscore",
        start.start..stmt.range().end,
        "variable declared with type underscore",
    );
    let from = pattern.range().end;
    let prefix = str::from_utf8(&source[from..colon.start]).ok()?;
    let remove = from + prefix.trim_end().len()..ty.range().end;
    if !source[remove.clone()].contains(&b'/') {
        hit = hit.advice("remove the explicit type `_` declaration");
        hit.change = Change::Remove(remove);
    }
    Some(hit)
}

// A trailing comma changes parentheses into a tuple. Never unwrap a tuple or a call's argument list.
fn enclosed(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    if node.kind() != N::Aggregate || !node.text().starts_with(b"(") {
        return None;
    }
    let mut nodes = node.child_nodes();
    let inner = nodes.next()?;
    if nodes.next().is_some()
        || node
            .children()
            .any(|e| matches!(e, Element::Token(Kind::Punct(b','), _)))
    {
        return None;
    }
    Some(inner)
}

fn assignments<'a>(node: SyntaxNode<'a>, [_, op, mut rhs]: [SyntaxNode<'a>; 3]) -> Option<SourceMatch<'a>> {
    if op.text() != b"=" {
        return None;
    }
    while let Some(inner) = enclosed(rhs) {
        rhs = inner;
    }
    if rhs.kind() != N::Binary || binary(rhs)?[1].text() != b"=" {
        return None;
    }
    Some(SourceMatch::new(
        "clippy::multi_assignments",
        node.range(),
        "assignments don't nest intuitively",
    ))
}

fn branch([then, next]: [SyntaxNode<'_>; 2]) -> Option<SourceMatch<'_>> {
    if next.kind() == N::Expression && next.text().starts_with(b"if") {
        let mut nested = next.child_nodes();
        nested.find(|n| n.kind() == N::Block)?;
        return nested.next().is_none().then(|| {
            SourceMatch::new(
                "clippy::else_if_without_else",
                next.range(),
                "`if` expression with an `else if`, but without a final `else`",
            )
            .advice("add an `else` block here")
        });
    }
    if next.kind() != N::Block || next.child_nodes().next().is_some() {
        return None;
    }
    let from = then.range().end;
    let gap = str::from_utf8(&then.source()[from..next.range().start]).ok()?;
    let body = str::from_utf8(next.text()).ok()?.strip_prefix('{')?.strip_suffix('}')?;
    if gap.trim() != "else" || !body.trim().is_empty() {
        return None;
    }
    let mut hit = SourceMatch::new(
        "clippy::needless_else",
        from + gap.len() - gap.trim_start().len()..next.range().end,
        "this `else` branch is empty",
    );
    hit = hit.advice("you can remove it");
    hit.change = Change::Replace("");
    Some(hit)
}

fn parentheses(node: SyntaxNode<'_>) -> Option<SourceMatch<'_>> {
    let call = node.kind() == N::Postfix;
    let group = if call {
        let mut args = node.child_nodes();
        let callee = args.next()?;
        let arg = args.next()?;
        if args.next().is_some() || !surrounds(node, callee.range().end, arg) {
            return None;
        }
        arg
    } else {
        node
    };
    let inner = enclosed(group)?;
    let nested = inner.kind() == N::Aggregate && inner.text().starts_with(b"(");
    // A nested group has its own visit. Never count it again at the call.
    if nested == call {
        return None;
    }
    let mut hit = SourceMatch::new("clippy::double_parens", group.range(), "unnecessary parentheses");
    if surrounds(group, group.range().start, inner) {
        hit = hit.advice("remove them");
        hit.change = Change::Replace(str::from_utf8(inner.text()).ok()?);
    } else if !call {
        return None;
    }
    Some(hit)
}

fn surrounds(outer: SyntaxNode<'_>, start: usize, inner: SyntaxNode<'_>) -> bool {
    let source = outer.source();
    source[start..inner.range().start].trim_ascii() == b"("
        && source[inner.range().end..outer.range().end].trim_ascii() == b")"
}

/// A reason to decline a comparison of an authored argument.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ExpressionError {
    /// The source or revision does not match.
    Stale,
    /// An incomplete expansion can affect the answer.
    Coverage,
    /// An occurrence lacks an exact argument mapping.
    Origin,
    /// A local binding or primitive operation lacks proof.
    Binding,
    /// Effective levels are absent or disagree.
    Policy,
    /// The comparison exceeded its work limit.
    Work,
    /// The host cancelled this comparison.
    Cancelled,
}

/// Why a diagnostic has no candidate edit.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum Refusal {
    /// Another occurrence observes the spelling.
    Spelling,
    /// The edit would delete a comment.
    Comment,
    /// The expression can change from a value to a place.
    Context,
    /// A fresh expansion or binding comparison failed.
    Recheck,
}

/// A single shadow finding after comparison of all copies. The host still controls any write.
#[derive(Debug)]
pub struct ExpressionMatch {
    /// Effective level at the authored argument.
    pub level: crate::Level,
    /// One diagnostic in the original bytes.
    pub finding: SourceMatch<'static>,
    /// Local declaration ranges in expanded order.
    pub bindings: Vec<std::ops::Range<usize>>,
    /// A failed edit check does not suppress a verified finding.
    pub refusal: Option<Refusal>,
}

/// Compare an integer local plus zero in a compiler-validated view. Supply the current original file
/// and the effective Clippy level at each expanded operation. The host verifies the remaining inputs.
/// This does not select a lint provider, run a compiler or write a file.
///
/// # Errors
/// Decline stale input, incomplete coverage, conflicting policy or any unproved occurrence.
pub fn expanded_identity(
    facts: &rsc_resolve::Crate<'_>,
    path: &str,
    current: &[u8],
    range: std::ops::Range<usize>,
    mut policy: impl FnMut(usize) -> Option<crate::Level>,
    cancel: impl Fn() -> bool,
) -> Result<Option<ExpressionMatch>, ExpressionError> {
    use ExpressionError as E;
    use rsc_resolve::expand::Contribution;
    let view = facts.expansion().ok_or(E::Coverage)?;
    if view.source(path) != Some(current) {
        return Err(E::Stale);
    }
    let source = current.get(range.clone()).ok_or(E::Stale)?;
    let id = view.file(path).ok_or(E::Origin)?;
    let file = facts.files().position(|(p, _)| p == path).ok_or(E::Origin)?;
    if !view.calls().iter().any(|call| {
        call.parent.is_none()
            && call.site.unit == view.slot()
            && call.site.file == id
            && call
                .inputs
                .iter()
                .any(|input| input.unit == view.slot() && input.file == id && input.range.start == range.start)
            && call
                .inputs
                .iter()
                .any(|input| input.unit == view.slot() && input.file == id && input.range.end == range.end)
    }) {
        return Err(E::Origin);
    }
    let mut refusal = None;
    let mut bindings = Vec::new();
    let mut checks = Vec::new();
    let mut level = None;
    let mut keep = None;
    let types = rsc_analysis::Types::new(facts);
    for copy in view.uses(path, id, range.start) {
        if cancel() {
            return Err(E::Cancelled);
        }
        if copy.step.contribution == Contribution::Combined {
            refusal = Some(Refusal::Spelling);
            continue;
        }
        if checks.len() >= 4096 {
            return Err(E::Work);
        }
        if !std::iter::successors(Some(copy.step), |s| s.previous.as_deref())
            .all(|s| matches!(s.contribution, Contribution::Capture(_)))
            || copy.span.range.start != range.start
            || copy.span.context != 0
        {
            return Err(E::Origin);
        }
        let local = types.local_use(file, &copy.range).ok_or(E::Binding)?;
        let operation = local.operation.ok_or(E::Origin)?;
        let [a, op, b] = binary(operation).ok_or(E::Origin)?;
        let plus = view.origin(path, op.range().start).ok_or(E::Origin)?;
        let zero = view.origin(path, b.range().start).ok_or(E::Origin)?;
        if a.range() != copy.range
            || plus.step != copy.step
            || zero.step != copy.step
            || plus.span.unit != view.slot()
            || zero.span.unit != view.slot()
            || plus.span.file != id
            || zero.span.file != id
            || zero.span.range.end != range.end
            || plus.span.range.start < copy.span.range.end
            || plus.span.range.end > zero.span.range.start
            || b.text() != b"0"
            || op.text() != b"+"
            || parameter(a).is_none()
        {
            return Err(E::Origin);
        }
        if !matches!(&local.ty,Some(rsc_analysis::Ty::Std(t,_)) if rsc_analysis::INTEGERS.contains(t))
            || local.ty != local.result
        {
            return Err(E::Binding);
        }
        let retained = identity_op(authored(op), None, Some(0i128)).ok_or(E::Binding)?;
        if !local.value {
            refusal.get_or_insert(Refusal::Context);
        }
        let active = policy(operation.range().start).ok_or(E::Policy)?;
        if level.replace(active).is_some_and(|previous| previous != active) {
            return Err(E::Policy);
        }
        bindings.push(local.binding);
        checks.push((local.local, local.ty, plus.span.range.start, zero.span.range.start));
        keep = Some((copy.span.range.end, retained));
    }
    let (end, retained) = keep.ok_or(E::Origin)?;
    let level = level.ok_or(E::Policy)?;
    if level == crate::Level::Allow {
        return Ok(None);
    }
    // Each suffix token must belong to precisely these operations. Reject any additional use.
    for at in [checks[0].2, checks[0].3] {
        let mut count = 0;
        for use_site in view.uses(path, id, at) {
            if use_site.step.contribution == Contribution::Combined {
                refusal = Some(Refusal::Spelling);
            } else {
                count += 1
            }
        }
        if count != checks.len() {
            return Err(E::Origin);
        }
    }
    if source.windows(2).any(|pair| matches!(pair, b"//" | b"/*")) {
        refusal.get_or_insert(Refusal::Comment);
    }
    let mut finding = SourceMatch::new(IDENTITY_OP, range.clone(), retained.to_string());
    if refusal.is_none() {
        let mut bytes = current.to_vec();
        bytes.drain(end..range.end);
        let next = view.revised(path, &bytes, &cancel).map_err(|error| match error {
            rsc_resolve::expand::Error::Cancelled => E::Cancelled,
            _ => E::Coverage,
        })?;
        let fresh = next.facts();
        let after = rsc_analysis::Types::new(&fresh);
        let mut copies = next.uses(path, id, range.start);
        if view.same_except(&next, path, end..range.end)
            && checks.iter().all(|(index, ty, _, _)| {
                copies
                    .next()
                    .and_then(|c| after.local_use(file, &c.range))
                    .is_some_and(|u| u.local == *index && u.ty == *ty)
            })
            && copies.next().is_none()
        {
            let name = std::str::from_utf8(current.get(range.start..end).ok_or(E::Origin)?).map_err(|_| E::Origin)?;
            finding = finding.replace(MACHINE, name.to_owned());
        } else {
            refusal = Some(Refusal::Recheck);
        }
    }
    if cancel() {
        return Err(E::Cancelled);
    }
    Ok(Some(ExpressionMatch {
        level,
        finding,
        bindings,
        refusal,
    }))
}
