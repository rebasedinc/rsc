//! `redundant_guards`: a guard that compares a name of the pattern with a value, which the pattern can hold itself.

use super::*;
use rsc_analysis::INTEGERS;

/// A name that the pattern of an arm binds one time and the body does not use.
struct Name<'a> {
    at: Span,
    /// The part of the pattern with the name, its `ref` and its `mut`.
    part: Node<'a>,
}

impl<'a> Name<'a> {
    fn of(body: &Body<'_, '_, 'a>, arm: &Arm<'a>, n: Node<'a>) -> Option<Self> {
        let (n, pattern) = (unwrapped(n), arm.pattern?);
        let locals = body.typed.locals();
        let index = locals.at(n.range().start).filter(|_| identifier(n))?;
        let same = |(at, part): &(Span, Node<'a>)| symbol(slice(*part, at.clone())) == symbol(src(n));
        let mut names = bound(pattern).into_iter().filter(same);
        let (at, part) = names.next()?;
        // The value of a pattern after `@` can differ from the value of the guard.
        let alone = names.next().is_none() && !word(part, "@") && locals.at(at.start) == Some(index);
        (alone && !locals.within(arm.body.range()).any(|(_, i)| i == index)).then_some(Self { at, part })
    }

    /// The value that the pattern gets. A name with `ref` takes the value behind a `&`.
    fn takes(&self, n: Node<'a>) -> Option<Node<'a>> {
        let behind = match n.kind() {
            N::Pattern => match shape(n) {
                Shape::Reference(inner) => Some(inner),
                _ => None,
            },
            _ => prefix(unwrapped(n)).filter(|(o, _)| o.starts_with('&')).map(|(_, v)| v),
        };
        match (behind, word(self.part, "ref")) {
            (Some(inner), true) => Some(inner),
            (None, false) => Some(n),
            _ => None,
        }
    }

    /// The edit that puts the value in the place of the name.
    fn replaced(&self, pattern: Node<'a>, text: String) -> (Span, String) {
        let name = slice(self.part, self.at.clone());
        if self.part.kind() == N::PatternField {
            return if word(self.part, "ref") || word(self.part, "mut") {
                (self.part.range(), format!("{name}: {text}"))
            } else {
                (end_of(self.part), format!(": {text}"))
            };
        }
        (
            self.part.range(),
            if self.opens(pattern, &text) {
                format!("({text})")
            } else {
                text
            },
        )
    }

    // Whether a `&` stands before the name, and the text holds alternatives or a range.
    fn opens(&self, pattern: Node<'a>, text: &str) -> bool {
        let above = ancestors(pattern, self.part).last().copied();
        above.is_some_and(|p| matches!(shape(p), Shape::Reference(_))) && [" | ", ".."].iter().any(|o| text.contains(o))
    }
}

pub(super) fn check<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, out: &mut Output) {
    for arm in &m.arms {
        let (Some(pattern), Some(guard)) = (arm.pattern, arm.guard.and_then(one)) else {
            continue;
        };
        let Some((name, text, rest)) = redundant(body, m, arm, unwrapped(guard)) else {
            continue;
        };
        // The compiler drops the parentheses around a macro call.
        let test = if called(unwrapped(guard)).is_some() {
            unwrapped(guard)
        } else {
            guard
        };
        let rest = rest.map_or_else(String::new, |g| format!(" if {}", src(g)));
        out.add("clippy::redundant_guards", "redundant guard", test.range())
            .parts(
                REVIEW,
                vec![
                    name.replaced(pattern, text),
                    (pattern.range().end..guard.range().end, rest),
                ],
            );
    }
}

/// The name that a guard compares, the pattern that takes its place, and the rest of the guard.
fn redundant<'a>(
    body: &Body<'_, '_, 'a>,
    m: &Match<'a>,
    arm: &Arm<'a>,
    test: Node<'a>,
) -> Option<(Name<'a>, String, Option<Node<'a>>)> {
    let named = |n| Name::of(body, arm, n);
    if called(test) == Some("matches") {
        let mut parts = child(test, N::TokenTree)?.child_nodes();
        let (value, pattern, rest) = (parts.next()?, parts.next()?, parts.next());
        let name = named(value).filter(|_| pattern.kind() == N::Pattern && nestable(body.minor, pattern))?;
        let used = |g: Node<'a>| options::mentions(g, symbol(slice(g, name.at.clone())));
        let text = src(name.takes(pattern)?).to_owned();
        // The rest of the guard can need the name.
        return (!rest.is_some_and(used)).then_some((name, text, rest));
    }
    if test.kind() == N::Let {
        let (pattern, value) = (first(test)?, arg(test)?);
        let name = named(value).filter(|_| nestable(body.minor, pattern))?;
        let text = src(name.takes(pattern)?).to_owned();
        return Some((name, text, None));
    }
    if let Some((a, b)) = op(test, "==") {
        let (name, own, other) = match named(a) {
            Some(name) => (name, a, b),
            None => (named(b)?, b, a),
        };
        let value = given(body, arm.pattern?, name.part, m.scrutinee);
        let number = value.is_some_and(|v| body.typed.digits(v).is_some());
        if !literal(body, other) || !alike(body, body.typed.ty(own), number, other) {
            return None;
        }
        let text = src(name.takes(other)?).to_owned();
        return Some((name, text, None));
    }
    let (receiver, method) = (test.method_receiver()?, method_name(test)?);
    let name = named(receiver)?;
    let ty = body.typed.ty(receiver)?;
    let list = matches!(ty.peeled(), Ty::Slice(_) | Ty::Array(..));
    let text = if method == "is_empty" {
        match ty.peeled() {
            Ty::Std("str", _) if body.constant(test).is_none() => "\"\"".to_owned(),
            _ if list => "[]".to_owned(),
            _ => return None,
        }
    } else {
        let (_, needle) = prefix(unwrapped(arg(test)?)).filter(|(o, _)| list && *o == "&")?;
        let items = src(unwrapped(needle)).strip_prefix('[')?.strip_suffix(']')?;
        let items = items.trim_end().trim_end_matches(',');
        if !literal(body, needle) {
            return None;
        }
        match method {
            "starts_with" | "ends_with" if items.is_empty() => "[..]".to_owned(),
            "starts_with" => format!("[{items}, ..]"),
            "ends_with" => format!("[.., {items}]"),
            _ => return None,
        }
    };
    Some((name, text, None))
}

/// Whether both sides of `==` have one type. `own` is the type of the name, and `number` tells that its value is a number
/// of a type that the function does not state. A value can equal a value of another type through `PartialEq`.
fn alike<'a>(body: &Body<'_, '_, 'a>, own: Option<Ty>, number: bool, other: Node<'a>) -> bool {
    let other = unwrapped(other);
    if let Some((_, value)) = prefix(other).filter(|(o, _)| *o == "&") {
        return match own {
            Some(Ty::Ref(false, inner)) => alike(body, Some(*inner).filter(|t| *t != Ty::Unknown), number, value),
            None => alike(body, None, number, value),
            _ => false,
        };
    }
    let digits = || body.typed.digits(other).is_some();
    let ty = body.typed.ty(other);
    match own {
        None => number && digits(),
        Some(Ty::Std(name, _)) if INTEGERS.contains(&name) || matches!(name, "f32" | "f64") => digits(),
        // These types equal only a value of the same type.
        Some(Ty::Std(name @ ("Option" | "Result"), _)) => matches!(ty, Some(Ty::Std(n, _)) if n == name),
        Some(Ty::Tuple(_)) => matches!(ty, Some(Ty::Tuple(_))),
        own => own.as_ref().is_some_and(certain) && ty == own,
    }
}

/// Whether a pattern can hold a value and matches what `==` finds equal: a literal, or a constructor of a type that derives
/// `PartialEq` with such parts.
fn literal<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>) -> bool {
    let n = unwrapped(n);
    let parts = |skip| n.child_nodes().skip(skip).all(|v| literal(body, v));
    let constructor = |path: Node<'a>| {
        path.kind() == N::Path
            && (body.typed.variant(path).is_some()
                || single::fieldless(body, path)
                || body
                    .typed
                    .constructor(path)
                    .is_some_and(|(ty, _)| body.typed.types().derived(&ty, "cmp::PartialEq").is_some()))
    };
    match n.kind() {
        N::Literal => !src(n).starts_with('c'),
        N::Path => constructor(n),
        N::Prefix => prefix(n).is_some_and(|(o, v)| match o {
            "&" | "&mut" => literal(body, v),
            _ => o == "-" && v.kind() == N::Literal,
        }),
        N::Postfix => src(n).ends_with(')') && first(n).is_some_and(constructor) && parts(1),
        N::Aggregate if word(n, "{") => {
            // A field without a value names a local.
            let names = n
                .children()
                .filter(|c| matches!(c, Element::Token(Kind::Ident | Kind::RawIdent, _)));
            names.count() == n.child_nodes().skip(1).count()
                && !word(n, ".")
                && first(n).is_some_and(constructor)
                && parts(1)
        }
        N::Aggregate => !word(n, ";") && parts(0),
        _ => false,
    }
}
