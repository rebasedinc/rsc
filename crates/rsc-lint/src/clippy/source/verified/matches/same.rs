//! `match_same_arms`: arms with equal bodies, which one arm with all their patterns can replace.

use super::*;

const RULE: &str = "clippy::match_same_arms";

/// The values that a pattern takes, as the pinned rule reads them. `Any` stands for each other form.
enum Values<'a> {
    Any,
    /// The parts before the `..` and after it, with the variant of an enum.
    Parts(Option<&'a str>, Vec<Self>, Option<Vec<Self>>),
    Fields(Option<&'a str>, Vec<(&'a str, Self)>),
    Or(Vec<Self>),
    Path(Option<&'a str>),
    Text(String),
    Truth(bool),
    /// The first number and the last one.
    Numbers(u128, u128),
}

impl<'a> Values<'a> {
    // The parser limits the depth of a tree, so the recursion has a bound.
    fn of(body: &Body<'_, '_, 'a>, pattern: Node<'a>) -> Self {
        let all = |parts: &[Node<'a>]| parts.iter().map(|p| Self::of(body, *p)).collect::<Vec<_>>();
        let parts = |name, parts: &[Node<'a>]| match parts.iter().position(|p| open(*p)) {
            Some(at) => Self::Parts(name, all(&parts[..at]), Some(all(&parts[at + 1..]))),
            None => Self::Parts(name, all(parts), None),
        };
        // A struct has no variant, and `Self` can name it.
        let name = |path: Node<'a>| match body.typed.constructor(path) {
            Some((_, variant)) => variant,
            None => leaf(path),
        };
        match shape(pattern) {
            Shape::Name(_, _, Some(inner)) | Shape::Reference(inner) => Self::of(body, inner),
            Shape::Or(parts) => Self::Or(all(&parts)),
            Shape::Path(path) => Self::Path(name(path)),
            Shape::Variant(path, list) => parts(name(path), &list),
            Shape::Tuple(list) | Shape::Slice(list) => parts(None, &list),
            Shape::Struct(path, fields) => {
                let value = |f: Node<'a>| {
                    let inner = child(f, N::Pattern)?;
                    let name = slice(f, f.range().start..inner.range().start);
                    Some((name.trim_end().trim_end_matches(':').trim_end(), Self::of(body, inner)))
                };
                Self::Fields(name(path), fields.into_iter().filter_map(value).collect())
            }
            Shape::Literal(_) | Shape::Range => Self::literal(body, held(pattern)).unwrap_or(Self::Any),
            _ => Self::Any,
        }
    }

    // The pinned rule reads no negative number and no constant.
    fn literal(body: &Body<'_, '_, 'a>, p: Node<'a>) -> Option<Self> {
        let number = |n: Node<'a>| {
            let number = || body.typed.value(n).or_else(|| character(n).map(u128::from));
            (n.kind() == N::Literal).then(number).flatten()
        };
        let mut ends = p.child_nodes();
        if word(p, "-") {
            return None;
        }
        let from = if src(p).starts_with('.') { None } else { ends.next() };
        if !word(p, ".") {
            let n = from?;
            return match (boolean(src(n)), number(n)) {
                (Some(value), _) => Some(Self::Truth(value)),
                (_, Some(value)) => Some(Self::Numbers(value, value)),
                _ => text::unescape(src(n)).map(Self::Text),
            };
        }
        let to = match ends.next() {
            Some(n) => number(n)?.checked_sub(u128::from(!closed(p)))?,
            None => u128::MAX,
        };
        Some(Self::Numbers(from.map_or(Some(0), number)?, to))
    }

    /// Whether both patterns take one value.
    fn meets(&self, other: &Self) -> bool {
        let each = |a: &[Self], b: &[Self]| a.iter().zip(b).all(|(a, b)| a.meets(b));
        let ends = |a: &[Self], b: &[Self]| a.iter().rev().zip(b.iter().rev()).all(|(a, b)| a.meets(b));
        match (self, other) {
            (Self::Or(parts), other) | (other, Self::Or(parts)) => parts.iter().any(|p| p.meets(other)),
            (Self::Parts(a, left, None), Self::Parts(b, right, None)) => {
                a == b && left.len() == right.len() && each(left, right)
            }
            (Self::Parts(a, all, None), Self::Parts(b, front, Some(back)))
            | (Self::Parts(b, front, Some(back)), Self::Parts(a, all, None)) => {
                a == b && all.len() >= front.len() + back.len() && each(all, front) && ends(all, back)
            }
            (Self::Parts(a, left, Some(l)), Self::Parts(b, right, Some(r))) => {
                a == b && each(left, right) && ends(l, r)
            }
            (Self::Fields(a, left), Self::Fields(b, right)) => {
                let same = |name| right.iter().filter(move |(n, _)| *n == name);
                a == b && left.iter().all(|(name, p)| same(*name).all(|(_, q)| p.meets(q)))
            }
            (Self::Parts(a, ..), Self::Fields(b, _))
            | (Self::Fields(a, _), Self::Parts(b, ..))
            | (Self::Path(a), Self::Path(b)) => a == b,
            (Self::Path(_), Self::Parts(..) | Self::Fields(..))
            | (Self::Parts(..) | Self::Fields(..), Self::Path(_)) => false,
            (Self::Text(a), Self::Text(b)) => a == b,
            (Self::Truth(a), Self::Truth(b)) => a == b,
            (Self::Numbers(a, b), Self::Numbers(c, d)) => a <= d && c <= b,
            _ => true,
        }
    }
}

/// `..`, also with a name.
fn open(pattern: Node<'_>) -> bool {
    match shape(pattern) {
        Shape::Rest => true,
        Shape::Name(_, _, Some(inner)) => matches!(shape(inner), Shape::Rest),
        _ => false,
    }
}

pub(super) fn check<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, on: On<'_>, out: &mut Output) {
    if !on(RULE, m.node) && !m.arms.iter().any(|a| a.marked) {
        return;
    }
    let Some(patterns) = m.arms.iter().map(|a| a.pattern.map(held)).collect::<Option<Vec<_>>>() else {
        return;
    };
    let values: Vec<_> = patterns.iter().map(|p| Values::of(body, *p)).collect();
    let count = values.len();
    // The first arm below each arm, and the last one above it, that takes one of its values.
    let below: Vec<_> = (0..count)
        .map(|i| (i + 1..count).find(|j| values[i].meets(&values[*j])).unwrap_or(count))
        .collect();
    let above: Vec<_> = (0..count)
        .map(|i| {
            let mut near = (0..i).rev().skip_while(|j| below[*j] > i);
            near.find(|j| below[*j] == i || values[i].meets(&values[*j]))
                .unwrap_or(0)
        })
        .collect();
    let same = |a: usize, b: usize| {
        let (first, last) = (a.min(b), a.max(b));
        let (one, two) = (&m.arms[first], &m.arms[last]);
        let equal = |a, b| equal(body, (patterns[first], a), (patterns[last], b));
        (above[last] <= first || below[first] >= last)
            && match (one.guard, two.guard) {
                (None, None) => true,
                (Some(a), Some(b)) => equal(a, b),
                _ => false,
            }
            && equal(one.body, two.body)
    };
    let span = |i: usize| patterns[i].range().start..m.arms[i].body.range().end;
    let removed = |i: &usize| {
        let Span { start, end } = span(*i);
        let after = slice(m.node, end..m.node.range().end);
        let rest = after.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
        (start..end + after.len() - rest.len(), String::new())
    };
    for group in equal::groups(&(0..count).collect::<Vec<_>>(), same) {
        let group: Vec<_> = group.into_iter().filter(|i| on(RULE, patterns[*i])).collect();
        let [first, others @ ..] = group.as_slice() else {
            continue;
        };
        let Some((last, front)) = group.split_last().filter(|_| !others.is_empty()) else {
            continue;
        };
        // The driver puts the wildcard arm first.
        let wild = match shape(patterns[*last]) {
            Shape::Wild => true,
            Shape::Or(parts) => parts.last().is_some_and(|p| matches!(shape(*p), Shape::Wild)),
            _ => false,
        };
        let (main, rest) = if wild { (last, front) } else { (first, others) };
        let hit = out.add(RULE, "these match arms have identical bodies", span(*main));
        for other in rest {
            hit.also(span(*other));
        }
        let parts = if wild {
            front.iter().map(removed).collect()
        } else {
            let up = above[*last] < *first || above[*last] == 0 && below[*first] <= *last;
            let (kept, gone) = if up { (first, others) } else { (last, front) };
            let text: Vec<_> = group.iter().map(|i| src(patterns[*i])).collect();
            let merged = (patterns[*kept].range(), text.join(" | "));
            gone.iter().map(removed).chain([merged]).collect()
        };
        hit.parts(REVIEW, parts);
    }
}

/// Whether two expressions of two arms do the same. Each name that a pattern binds must have the same type in both, and
/// the expression must use it.
fn equal<'a>(body: &Body<'_, '_, 'a>, (left, a): (Node<'a>, Node<'a>), (right, b): (Node<'a>, Node<'a>)) -> bool {
    let locals = body.typed.locals();
    let names = |p: Node<'a>| {
        bound(p)
            .into_iter()
            .filter_map(|(r, _)| locals.at(r.start))
            .collect::<Vec<_>>()
    };
    let (lefts, rights) = (names(left), names(right));
    let (us, them) = (uses(body, a), uses(body, b));
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let same = us.len() == them.len()
        && us.iter().zip(&them).all(|(x, y)| match (x, y) {
            ((r, Err(i)), (s, Err(j))) if lefts.contains(i) && rights.contains(j) => {
                if let Some((_, known)) = pairs.iter().find(|(l, _)| l == i) {
                    return known == j;
                }
                pairs.push((*i, *j));
                let ty = |r: &Span| body.typed.place(r.start, symbol(slice(body.function, r.clone())), &[]);
                let own = ty(r).filter(certain);
                own.is_some() && own == ty(s)
            }
            ((_, x), (_, y)) => x == y,
        });
    same && equal::code(a, b)
        && lefts.iter().all(|l| pairs.iter().any(|(i, _)| i == l))
        && rights.iter().all(|r| pairs.iter().any(|(_, j)| j == r))
}
