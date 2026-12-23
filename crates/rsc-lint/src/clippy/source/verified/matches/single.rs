//! `single_match`, `single_match_else` and `match_bool`: a `match` with two arms that an `if` can replace.

use super::*;
use rsc_syntax::Literal;

const BOOLEAN: &str = "clippy::match_bool";

/// The operators that bind less tight than `==`, or as tight.
const COMPARISONS: [&str; 8] = ["==", "!=", "<", "<=", ">", ">=", "&&", "||"];

/// The enums of the standard library without fields that derive `PartialEq`.
const FIELDLESS: [&str; 4] = [
    "cmp::Ordering",
    "io::ErrorKind",
    "num::FpCategory",
    "sync::atomic::Ordering",
];

pub(super) fn check<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, on: On<'_>, out: &mut Output) {
    let [one, two] = m.arms.as_slice() else { return };
    let (Some(pattern), Some(last)) = (one.pattern, two.pattern) else {
        return;
    };
    let own = body.typed.ty(m.scrutinee);
    let flag = Ty::Std("bool", Vec::new());
    if own.as_ref() == Some(&flag) && bound(pattern).is_empty() && bound(last).is_empty() {
        logic(body, m, [one, two], out);
    }
    let (inner, borrows) = behind(pattern);
    let test = boolean(src(inner));
    if own.as_ref().map_or_else(|| test.is_some(), |ty| *ty.peeled() == flag) && on(BOOLEAN, m.scrutinee) {
        return;
    }
    if one.guard.is_some()
        || two.guard.is_some()
        || [pattern, last].into_iter().any(|p| word(held(p), "!"))
        || matches!(shape(pattern), Shape::Or(_))
        || !bound(last).is_empty()
    {
        return;
    }
    let noted = |n: Node<'_>| ["//", "/*"].iter().any(|c| src(n).contains(c));
    let other = if unit(two.body) && !noted(two.body) {
        None
    } else {
        // One statement or one value stays in its arm.
        let block = block_of(two.body);
        if block.is_none_or(|b| b.child_nodes().filter(|s| src(*s) != ";").count() == 1) {
            return;
        }
        block
    };
    let mut cover = Cover::Open;
    if !cover.add(body, last) && !cover.add(body, pattern) {
        return;
    }
    let rule = match other {
        Some(_) => "clippy::single_match_else",
        None => "clippy::single_match",
    };
    let mode = if m.commented { REVIEW } else { MACHINE };
    let span = body.span(m.node);
    if src(m.scrutinee) == src(pattern) {
        let mut text = String::new();
        if !unit(one.body) {
            text = reindent(src(one.body), indent(m.node).len());
            let around: Vec<_> = body.around(m.node).take(2).collect();
            if one.body.kind() != N::Block && m.stands(&around) {
                text.push(';');
            }
        }
        out.add(rule, "this pattern is irrefutable, `match` is useless", span)
            .replace(mode, text);
        return;
    }
    let Some(compared) = compared(body, own.as_ref(), inner) else {
        return;
    };
    // Both arms have one type, so the first body gives `()` too, or no value.
    let empty = match (other, body.typed.ty(one.body)) {
        (Some(_), Some(ty)) => ty == Ty::Tuple(Vec::new()),
        (Some(block), None) => result(block).is_none(),
        (None, _) => true,
    };
    let then = m.block(body, one.body, empty);
    let other = other.map_or_else(String::new, |_| format!(" else {}", m.block(body, two.body, false)));
    if !compared {
        let message =
            "you seem to be trying to use `match` for destructuring a single pattern. Consider using `if let`";
        out.add(rule, message, span).replace(
            mode,
            format!("if let {} = {} {then}{other}", src(pattern), src(m.scrutinee)),
        );
        return;
    }
    let message = "you seem to be trying to use `match` for an equality check. Consider using `if`";
    let hit = out.add(rule, message, span);
    let references = match &own {
        Some(ty) => references::layers(ty),
        // The function does not have to state the type of a number.
        None if body.typed.digits(m.scrutinee).is_some() => 0,
        None => return,
    };
    // The type of a string literal is a reference.
    let text = matches!(
        literal(inner),
        Some(Literal::Str | Literal::RawStr | Literal::ByteStr | Literal::RawByteStr)
    );
    let borrows = borrows + usize::from(text);
    let (mut value, mut more) = (m.scrutinee, references.saturating_sub(borrows));
    while let Some((_, next)) = prefix(unwrapped(value)).filter(|(o, _)| more > 0 && matches!(*o, "&" | "&mut")) {
        (value, more) = (next, more - 1);
    }
    let condition = if let Some(yes) = test {
        let text = Text::of(value, Some(body.typed));
        if yes { text } else { text.not() }.to_string()
    } else {
        // `PartialEq` needs one number of references on both sides.
        let adjusted = if more > 0 {
            "&".to_owned()
        } else {
            "*".repeat(borrows.saturating_sub(references))
        };
        format!("{} == {adjusted}{}", operand(value, &COMPARISONS), src(pattern))
    };
    hit.replace(mode, format!("if {condition} {then}{other}"));
}

/// `match_bool` on a `match` without a binding.
fn logic<'a>(body: &Body<'_, '_, 'a>, m: &Match<'a>, [one, two]: [&Arm<'a>; 2], out: &mut Output) {
    let hit = out.add(BOOLEAN, "`match` on a boolean expression", body.span(m.node));
    let Some(yes) = one.pattern.and_then(|p| boolean(src(held(p)))) else {
        return;
    };
    let text = Text::of(m.scrutinee, Some(body.typed));
    let test = if yes { text } else { text.not() };
    let (mut test, not) = match one.guard.and_then(self::one) {
        None => (test.to_string(), test.not().to_string()),
        Some(guard) => {
            let value = if yes {
                operand(m.scrutinee, &["||"])
            } else {
                test.to_string()
            };
            let both = format!("{value} && {}", operand(guard, &["||"]));
            let not = format!("!({both})");
            (both, not)
        }
    };
    let text = match (unit(one.body), unit(two.body)) {
        (true, true) => return,
        (true, false) => {
            test = not;
            m.block(body, two.body, false)
        }
        (false, true) => m.block(body, one.body, false),
        (false, false) => format!(
            "{} else {}",
            m.block(body, one.body, false),
            m.block(body, two.body, false)
        ),
    };
    hit.replace(MACHINE, format!("if {test} {text}"));
}

/// The text of an operand. An operator of the list and a range get parentheses.
fn operand(n: Node<'_>, weak: &[&str]) -> String {
    let value = unwrapped(n);
    let open = binary(value).is_some_and(|[_, o, _]| weak.contains(&src(o))) || value.kind() == N::Range;
    let text = Text::of(n, None);
    if open {
        text.enclosed().into_owned()
    } else {
        text.to_string()
    }
}

/// The block of an expression that is a block, also with `unsafe`.
pub(super) fn block_of(n: Node<'_>) -> Option<Node<'_>> {
    let n = unwrapped(n);
    match n.kind() {
        N::Block => Some(n),
        N::Expression if word(n, "unsafe") => child(n, N::Block),
        _ => None,
    }
}

/// The kind of the literal in a pattern.
fn literal(pattern: Node<'_>) -> Option<Literal> {
    match child(pattern, N::Literal)?.single_token()? {
        Kind::Literal(kind) => Some(kind),
        _ => None,
    }
}

/// Whether `==` can replace a pattern: a literal, or a path of a type that derives `PartialEq`. The type can be the type
/// of the value or the type of the path. `None` when it is unknown.
fn compared<'a>(body: &Body<'_, '_, 'a>, own: Option<&Ty>, pattern: Node<'a>) -> Option<bool> {
    let path = match shape(pattern) {
        Shape::Literal(p) => return Some(literal(p) != Some(Literal::Float)),
        Shape::Path(path) => path,
        _ => return Some(false),
    };
    let types = body.typed.types();
    let equal = |ty: &Ty| variants::implements(types, ty, "cmp::PartialEq");
    let named = own.map(Ty::peeled).cloned().or_else(|| body.typed.ty(path));
    let known = match named {
        Some(Ty::Std("f32" | "f64", _)) => Some(false),
        Some(Ty::Std("Option" | "Result" | "Poll", parts)) => {
            parts.iter().map(equal).try_fold(true, |all, part| Some(all && part?))
        }
        Some(Ty::Slice(part) | Ty::Array(part, _)) => equal(&part),
        Some(Ty::Std(name, _)) if rsc_analysis::INTEGERS.contains(&name) || matches!(name, "bool" | "char" | "str") => {
            Some(true)
        }
        Some(ty @ Ty::Local(..)) if types.derived(&ty, "cmp::PartialEq").is_some() => equal(&ty),
        Some(Ty::Local(..)) => Some(false),
        _ => None,
    };
    known.or_else(|| fieldless(body, path).then_some(true))
}

/// Whether a path names a variant of an enum of the list [`FIELDLESS`].
pub(super) fn fieldless<'a>(body: &Body<'_, '_, 'a>, path: Node<'a>) -> bool {
    let names = defaults::words(path);
    let Some(rsc_resolve::Named::Foreign(whole)) = body.typed.named(path.range().start, &names, true) else {
        return false;
    };
    let owner = whole
        .split_once("::")
        .and_then(|(_, item)| Some(item.rsplit_once("::")?.0));
    owner.is_some_and(|owner| FIELDLESS.contains(&owner))
}

/// What the patterns of a `match` cover, as the pinned `PatState` follows it. An enum of a crate can get a new variant, so
/// only a wildcard covers it. An unknown type counts as such an enum.
enum Cover {
    Open,
    All,
    /// The two variants of a `Result` or a `Cow`.
    Variants(Box<[Self; 2]>),
}

impl Cover {
    fn all(&self) -> bool {
        matches!(self, Self::All)
    }

    /// Add a pattern. The answer tells whether the patterns cover each value.
    fn add<'a>(&mut self, body: &Body<'_, '_, 'a>, pattern: Node<'a>) -> bool {
        match shape(pattern) {
            Shape::Name(_, _, Some(inner)) | Shape::Reference(inner) => return self.add(body, inner),
            Shape::Or(parts) => return parts.into_iter().any(|p| self.add(body, p)),
            Shape::Tuple(parts) if parts.len() == 1 && src(parts[0]) != ".." => return self.add(body, parts[0]),
            Shape::Tuple(parts) | Shape::Slice(parts) => return self.product(body, parts.into_iter().map(Some)),
            Shape::Variant(path, parts) => return self.constructor(body, path, parts.into_iter().map(Some).collect()),
            Shape::Struct(path, fields) => {
                let parts = fields
                    .into_iter()
                    .filter(|f| src(*f) != "..")
                    .map(|f| child(f, N::Pattern));
                return self.constructor(body, path, parts.collect());
            }
            Shape::Path(path) if !primitive(body, path) => return self.all(),
            Shape::Other => return self.all(),
            _ => {}
        }
        *self = Self::All;
        true
    }

    /// A field without a pattern binds its name.
    fn product<'a>(&mut self, body: &Body<'_, '_, 'a>, mut parts: impl Iterator<Item = Option<Node<'a>>>) -> bool {
        let all = parts.all(|p| p.is_none_or(|p| Self::Open.add(body, p)));
        if all {
            *self = Self::All;
        }
        all
    }

    fn constructor<'a>(&mut self, body: &Body<'_, '_, 'a>, path: Node<'a>, parts: Vec<Option<Node<'a>>>) -> bool {
        let single = match parts[..] {
            [Some(p)] if src(p) != ".." => Some(p),
            _ => None,
        };
        if let Some(own) = structure(body, path) {
            return match single.filter(|_| body.typed.types().fields(&own).len() == 1) {
                Some(p) => self.add(body, p),
                None => self.product(body, parts.into_iter()),
            };
        }
        let index = match body.typed.variant(path) {
            Some("Some") => {
                return match single {
                    Some(p) => self.add(body, p),
                    None => self.product(body, std::iter::empty()),
                };
            }
            Some("Ok") => 0,
            Some("Err") => 1,
            _ if body.foreign(path, "borrow::Cow::Borrowed") => 0,
            _ if body.foreign(path, "borrow::Cow::Owned") => 1,
            _ => return self.all(),
        };
        if let Self::Open = self {
            *self = Self::Variants(Box::new([Self::Open, Self::Open]));
        }
        let Self::Variants(states) = self else { return true };
        let own = match single {
            Some(p) => states[index].add(body, p),
            None => states[index].product(body, parts.into_iter()),
        };
        let all = own && states.iter().all(Self::all);
        if all {
            *self = Self::All;
        }
        all
    }
}

/// Whether a path names a constant of a primitive type or a struct without fields.
fn primitive<'a>(body: &Body<'_, '_, 'a>, path: Node<'a>) -> bool {
    match body.typed.ty(path) {
        Some(Ty::Std(name, _)) => {
            rsc_analysis::INTEGERS.contains(&name) || matches!(name, "bool" | "char" | "str" | "f32" | "f64")
        }
        _ => structure(body, path).is_some_and(|ty| body.typed.types().fields(&ty).is_empty()),
    }
}
