//! `match_single_binding` and `infallible_destructuring_match`: a `match` with one arm, which a `let` can replace.

use super::*;

const RULE: &str = "clippy::match_single_binding";
const ITSELF: &str = "this match could be replaced by its body itself";
const LET: &str = "this match could be written as a `let` statement";

pub(super) fn check<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, out: &mut Output) {
    let [arm] = m.arms.as_slice() else { return };
    let Some(pattern) = arm.pattern.map(held) else { return };
    let around: Vec<_> = body.around(m.node).take(2).collect();
    let parent = around.first().copied();
    // The `let` that takes the value of the `match`.
    let taken = parent.filter(|p| p.kind() == N::Statement && word(*p, "let"));
    if taken.is_some_and(|statement| destructured(body, m, statement, out)) || !irrefutable(body, pattern) {
        return;
    }
    let value = unblocked(arm.body);
    let mut text = reindent(slice(value, looped(body.function, value).0), indent(m.node).len());
    let own = shape(pattern);
    let edit = Edit {
        body,
        m,
        pattern,
        around: &around,
    };
    let span = body.span(m.node);
    if matches!(own, Shape::Wild) {
        if edit.statement() && single::block_of(value).is_none() {
            text.push(';');
        }
        if effects(m.scrutinee) {
            let text = edit.text(src(m.scrutinee).to_owned(), "", text, false);
            out.add(RULE, "this match could be replaced by its scrutinee and body", span)
                .replace(REVIEW, text);
        } else {
            out.add(RULE, ITSELF, span).replace(MACHINE, edit.placed(value, text));
        }
        return;
    }
    if !matches!(own, Shape::Name(..) | Shape::Tuple(_) | Shape::Struct(..)) {
        return;
    }
    let first = format!("let {} = {}", src(pattern), src(m.scrutinee));
    if let Some(statement) = taken {
        let hit = out.add(RULE, LET, declared(statement));
        // The place of the `let` can state a type, and an `else` can take another value.
        let names = statement.child_nodes().find(|p| p.kind() == N::Pattern);
        if let Some(names) = names.filter(|_| !word(statement, "else")) {
            let end = child(statement, N::Type).map_or_else(|| names.range().end, |t| t.range().end);
            let place = slice(statement, names.range().start..end);
            let space = " ".repeat(indent(m.node).len());
            hit.replace(REVIEW, format!("{first};\n{space}let {place} = {text};"));
        }
        return;
    }
    if let Some([place, _, _]) = parent.and_then(binary).filter(|[_, o, _]| src(*o) == "=") {
        // A pattern on the left side assigns to each of its places. A call there is a pattern too.
        let single = matches!(unwrapped(place).kind(), N::Path | N::Postfix | N::Prefix);
        if single && !src(unwrapped(place)).ends_with(')') && src(place) != "_" {
            let text = edit.text(first, src(place), text, edit.later());
            out.add(
                RULE,
                "this assignment could be simplified",
                place.range().start..span.end,
            )
            .replace(REVIEW, text);
        }
        return;
    }
    if edit.statement() && single::block_of(value).is_none() {
        text.push(';');
    }
    if identity(pattern, m.scrutinee) {
        out.add(RULE, ITSELF, span).replace(MACHINE, edit.placed(value, text));
        return;
    }
    let text = edit.text(first, "", text, edit.later());
    out.add(RULE, LET, span).replace(REVIEW, text);
}

/// `let x = match value { Variant(y) => y };`. The answer tells whether the statement has this form.
fn destructured<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, statement: Node<'a>, out: &mut Output) -> bool {
    let [arm] = m.arms.as_slice() else { return false };
    let (Some(pattern), Some(place)) = (arm.pattern.map(held), child(statement, N::Pattern)) else {
        return false;
    };
    let Shape::Variant(_, parts) = shape(pattern) else {
        return false;
    };
    let [part] = parts.iter().filter(|p| src(**p) != "..").collect::<Vec<_>>()[..] else {
        return false;
    };
    let Shape::Name(name, _, None) = shape(behind(*part).0) else {
        return false;
    };
    let value = unwrapped(unblocked(arm.body));
    let locals = body.typed.locals();
    if arm.guard.is_some()
        || word(statement, "else")
        || !identifier(value)
        || locals
            .at(value.range().start)
            .is_none_or(|index| locals.at(name.start) != Some(index))
    {
        return false;
    }
    let range = pattern.range();
    let text = [
        "let ",
        slice(pattern, range.start..name.start),
        src(place),
        slice(pattern, name.end..range.end),
        " = ",
        src(m.scrutinee),
        ";",
    ];
    out.add(
        "clippy::infallible_destructuring_match",
        "you seem to be trying to use `match` to destructure a single infallible pattern",
        declared(statement),
    )
    .replace(MACHINE, text.concat());
    true
}

/// Whether an expression gives a value that the pattern takes apart into the same names.
fn identity<'a>(pattern: Node<'a>, value: Node<'a>) -> bool {
    let value = unwrapped(value);
    let each = |parts: Vec<Node<'a>>, values: Vec<Node<'a>>| {
        parts.len() == values.len()
            && parts
                .iter()
                .zip(values)
                .all(|(p, v)| src(*p) != ".." && identity(*p, v))
    };
    let list = |open| value.kind() == N::Aggregate && src(value).starts_with(open);
    match shape(pattern) {
        // The body can change the local of a `mut` binding.
        Shape::Name(name, None, None) => {
            !word(held(pattern), "mut") && identifier(value) && symbol(src(value)) == symbol(slice(value, name))
        }
        Shape::Tuple(parts) => list('(') && each(parts, value.child_nodes().collect()),
        Shape::Slice(parts) => list('[') && !word(value, ";") && each(parts, value.child_nodes().collect()),
        Shape::Variant(path, parts) => {
            value.kind() == N::Postfix
                && src(value).ends_with(')')
                && first(value).is_some_and(|f| f.kind() == N::Path && equal::code(f, path))
                && each(parts, value.child_nodes().skip(1).collect())
        }
        _ => false,
    }
}

/// The edit for one `match`.
struct Edit<'x, 'f, 't, 'a> {
    body: &'x Body<'f, 't, 'a>,
    m: &'x Match<'a>,
    pattern: Node<'a>,
    /// The two nodes around the `match`, without parentheses.
    around: &'x [Node<'a>],
}

impl<'a> Edit<'_, '_, '_, 'a> {
    /// Whether the `match` is a statement without a semicolon, and not the value of its block.
    fn statement(&self) -> bool {
        self.m.stands(self.around)
    }

    /// Whether the code after the statement uses a local whose name the pattern binds again.
    fn later(&self) -> bool {
        let mut up = self.body.around(self.m.node).skip_while(|p| p.kind() != N::Statement);
        let (Some(statement), Some(block)) = (up.next().map(|s| s.range()), up.next()) else {
            return false;
        };
        let names: Vec<_> = bound(self.pattern)
            .into_iter()
            .map(|(name, n)| symbol(slice(n, name)))
            .collect();
        let locals = self.body.typed.locals();
        locals.within(statement.end..block.range().end).any(|(used, index)| {
            let before = locals.get(index).is_some_and(|l| l.name.start < statement.start);
            before && names.contains(&symbol(slice(block, used)))
        })
    }

    /// The scrutinee as a statement before the body, as the pinned `sugg_with_curlies` writes them. `place` takes the
    /// value of the body. `later` tells that the names of the pattern need a block of their own.
    fn text(&self, scrutinee: String, place: &str, body: String, later: bool) -> String {
        let outer = " ".repeat(indent(self.m.scrutinee).len());
        let place = if place.is_empty() {
            String::new()
        } else {
            format!("{place} = ")
        };
        if !self.enclosed(!place.is_empty(), later) {
            return format!("{scrutinee};\n{outer}{place}{body}");
        }
        let block = body
            .strip_prefix('{')
            .and_then(|b| b.strip_suffix('}'))
            .filter(|_| place.is_empty());
        let body = match block {
            Some(inner) => inner.trim().to_owned(),
            None => {
                let second = body.lines().nth(1).map_or(0, |l| l.len() - l.trim_start().len());
                reindent(&body, second)
            }
        };
        let inner = " ".repeat(indent(self.pattern).len());
        format!("{{\n{inner}{scrutinee};\n{inner}{place}{body}\n{outer}}}")
    }

    /// Whether the statements of the edit need a block of their own.
    fn enclosed(&self, assigned: bool, later: bool) -> bool {
        let place = if assigned {
            self.around.get(1)
        } else {
            self.around.first()
        };
        let Some(place) = place else { return true };
        match place.kind() {
            N::Statement => word(*place, "let") || later,
            // `_ = value;` drops the value.
            N::Binary => binary(*place).is_none_or(|[a, o, _]| src(o) != "=" || src(a) != "_"),
            _ => true,
        }
    }

    /// The body in the place of the `match`, with the parentheses that an operator around it needs.
    fn placed(&self, value: Node<'a>, text: String) -> String {
        let Some(parent) = self.around.first() else { return text };
        let own = match value.kind() {
            N::Binary => binary(value).map_or(0, |[_, o, _]| strength(src(o))),
            N::Range | N::Let | N::LetChain => 0,
            N::Prefix => PREFIX,
            N::Expression if called(value).is_none() => 0,
            _ => return text,
        };
        let same = |n: Node<'_>| unwrapped(n).range() == self.m.node.range();
        let open = match parent.kind() {
            N::Prefix => own < PREFIX,
            N::Postfix => first(*parent).is_some_and(same),
            N::Binary => binary(*parent).is_some_and(|[a, o, _]| {
                let around = strength(src(o));
                src(o) != "=" && (own < around || own == around && !same(a))
            }),
            _ => false,
        };
        if open { format!("({text})") } else { text }
    }
}

/// How tight a prefix operator binds.
const PREFIX: u8 = 10;

/// How tight an operator binds.
fn strength(operator: &str) -> u8 {
    match operator {
        "as" => 9,
        "*" | "/" | "%" => 8,
        "+" | "-" => 7,
        "<<" | ">>" => 6,
        "&" => 5,
        "^" => 4,
        "|" => 3,
        "==" | "!=" | "<" | "<=" | ">" | ">=" => 2,
        "&&" => 1,
        _ => 0,
    }
}
