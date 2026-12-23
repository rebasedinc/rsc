//! The pinned `switch_to_eager_eval`: whether an expression costs so little, and has so few effects, that it can run
//! before a test, as the argument of `unwrap_or` does. Each rule that adds or removes such a closure asks this module.

use super::*;
use rsc_analysis::{INTEGERS, Ty, Typed};

/// Whether each part of a value has the property. One part without it decides.
pub(super) fn all(parts: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    let mut whole = Some(true);
    for part in parts {
        match part {
            Some(true) => {}
            Some(false) => return Some(false),
            None => whole = None,
        }
    }
    whole
}

/// `None` when the answer needs a fact that the function does not state, such as a type.
/// `place` is the type that the place of the expression states: `Ty::Unknown` when the place can adjust the value to a
/// type that the function does not state, and `None` when it takes the value as it is.
pub(super) fn eager(n: Node<'_>, place: Option<&Ty>, typed: Option<&Typed<'_, '_>>) -> Option<bool> {
    let value = |n: Node<'_>| eager(n, None, typed);
    let placed = |n: Node<'_>| eager(n, place, typed);
    let own = match n.kind() {
        N::Pattern | N::Type | N::Operator | N::Generics | N::Attribute => return Some(true),
        // A block with a statement stays in a closure.
        N::Block => {
            return match n.child_nodes().collect::<Vec<_>>().as_slice() {
                [] => Some(true),
                [s] if s.kind() == N::Statement && !src(*s).ends_with(';') && !word(*s, "let") => placed(one(*s)?),
                _ => Some(false),
            };
        }
        N::Aggregate if bare(n).range() != n.range() => return placed(bare(n)),
        N::Expression if closure(n) || word(n, "const") => return Some(true),
        // `matches!` expands to a `match`, and each other standard macro to a literal or to calls.
        N::Expression if called(n) == Some("matches") => {
            return all(child(n, N::TokenTree).filter(|g| !opaque(*g))?.child_nodes().map(value));
        }
        N::Expression if let Some(name) = called(n) => {
            return equal::MACROS.contains(&name).then(|| equal::LITERALS.contains(&name));
        }
        N::Expression
            if ["loop", "while", "for", "break", "continue", "return", "yield"]
                .iter()
                .any(|w| word(n, w)) =>
        {
            return Some(false);
        }
        N::Expression if word(n, "match") || word(n, "if") => {
            let matched = word(n, "match");
            return all(n.child_nodes().enumerate().map(|(i, c)| match c.kind() {
                N::Condition => all(c.child_nodes().map(value)),
                _ if matched && i == 0 => value(c),
                _ => placed(c),
            }));
        }
        N::Expression if word(n, "unsafe") => return placed(child(n, N::Block)?),
        N::Expression | N::Let | N::LetChain => return all(n.child_nodes().map(value)),
        N::Literal => Some(true),
        N::Path => constructed(n, place, typed),
        N::Aggregate => {
            let named = first(n).filter(|p| p.kind() == N::Path && word(n, "{"));
            let parts = n.child_nodes().skip(usize::from(named.is_some()));
            all(named
                .map(|_| dropless(n, place, typed))
                .into_iter()
                .chain(parts.map(|p| eager(p, Some(&Ty::Unknown), typed))))
        }
        N::Prefix => prefixed(n, typed),
        N::Binary => operation(n, typed),
        N::Range => all(n.child_nodes().map(value)).filter(|now| !now),
        N::Postfix if src(n).ends_with([']', '?']) || src(n).ends_with(".await") => return Some(false),
        N::Postfix if !src(n).ends_with(')') => all([reached(n, typed), first(n).and_then(value)]),
        N::Postfix if let Some(name) = method_name(n) => {
            if !(matches!(name, "len" | "is_empty") || name.starts_with("as_")) {
                return Some(false);
            }
            let receiver = n.method_receiver()?;
            all([direct(receiver, name, typed), value(receiver)])
        }
        N::Postfix => {
            let path = first(n)?;
            let Some(name) = leaf(path) else { return Some(false) };
            if name.starts_with(char::is_uppercase) {
                let inside = match (place, typed.and_then(|t| t.variant(path))) {
                    (Some(Ty::Std("Option", args)), Some("Some")) | (Some(Ty::Std("Result", args)), Some("Ok")) => {
                        args.first()
                    }
                    (Some(Ty::Std("Result", args)), Some("Err")) => args.get(1),
                    _ => None,
                };
                let part = |p: Node<'_>| eager(p, Some(inside.unwrap_or(&Ty::Unknown)), typed);
                all(std::iter::once(dropless(n, place, typed)).chain(n.child_nodes().skip(1).map(part)))
            } else if matches!(
                name,
                "size_of" | "align_of" | "min_value" | "max_value" | "null" | "null_mut"
            ) {
                // The compiler promotes a call of these standard functions to a constant.
                None
            } else {
                Some(false)
            }
        }
        _ => return None,
    };
    all([own, place.map_or(Some(true), |to| adjusted(n, to, typed).map(|a| !a))])
}

/// Whether the place of a reference dereferences it through a `Deref` implementation, as `&String` for a `&str`.
fn adjusted(n: Node<'_>, place: &Ty, typed: Option<&Typed<'_, '_>>) -> Option<bool> {
    if !matches!(place, Ty::Ref(..) | Ty::Unknown) {
        return Some(false);
    }
    let value = references::prefix(n)
        .filter(|(sign, _)| *sign == "&")
        .map_or(n, |(_, v)| v);
    let builtin = |n| operand(n, typed).is_some_and(|o| o != Operand::Other);
    if constant(value, typed) || number(value, typed) || callable(n, typed) || builtin(value) {
        return Some(false);
    }
    match typed?.ty(n) {
        None => None,
        Some(ty @ Ty::Ref(..)) => match overloaded(ty.peeled(), typed) {
            Some(true) => certain(place).then(|| *place != ty),
            other => other,
        },
        Some(_) => Some(false),
    }
}

/// Whether `*value` calls a `Deref` implementation. The compiler dereferences a `Box` itself.
fn overloaded(ty: &Ty, typed: Option<&Typed<'_, '_>>) -> Option<bool> {
    match ty {
        Ty::Param(_) | Ty::Unknown => None,
        Ty::Std("Box", args) => overloaded(args.first()?, typed),
        Ty::Std(name, _) => Some(matches!(
            *name,
            "String" | "Vec" | "Rc" | "Arc" | "Cow" | "PathBuf" | "OsString" | "CString" | "ManuallyDrop"
        )),
        Ty::Local(..) => Some(typed?.deref(ty) != Ty::Unknown),
        Ty::Ref(..) | Ty::Slice(_) | Ty::Array(..) | Ty::Tuple(_) => Some(false),
    }
}

// A path. A constant, a local and a function need no destructor. A unit struct or a variant can have one.
fn constructed(path: Node<'_>, place: Option<&Ty>, typed: Option<&Typed<'_, '_>>) -> Option<bool> {
    let last = leaf(path)?;
    if !last.starts_with(char::is_uppercase) || constant(path, typed) {
        return Some(true);
    }
    // Without types, a name such as `LIMIT` has the form of a constant.
    let form = || (!last.contains(char::is_lowercase)).then_some(true);
    match typed {
        Some(typed) if typed.ty(path).is_some() => dropless(path, place, Some(typed)),
        _ => form(),
    }
}

/// Whether the drop of the value that a constructor makes only frees memory.
fn dropless(n: Node<'_>, place: Option<&Ty>, typed: Option<&Typed<'_, '_>>) -> Option<bool> {
    let typed = typed?;
    let quiet = |ty: &Ty| typed.significant_drop(ty).map(|d| !d);
    // The type of the place also states the part that the constructor leaves open.
    if let Some(known) = place.filter(|to| certain(to)).map(quiet) {
        return known;
    }
    if first(n).and_then(|c| typed.variant(c)) == Some("Some") && arg(n).is_some_and(|v| number(v, Some(typed))) {
        return Some(true);
    }
    quiet(&typed.ty(n)?)
}

/// Whether an expression is a number, whose type the function often does not state.
fn number(n: Node<'_>, typed: Option<&Typed<'_, '_>>) -> bool {
    digits(n, typed).is_some()
}

fn digits<'a>(n: Node<'a>, typed: Option<&Typed<'_, 'a>>) -> Option<&'a str> {
    let literal = || Some(src(unwrapped(n))).filter(|text| text.starts_with(|c: char| c.is_ascii_digit()));
    typed
        .and_then(|t| t.digits(n))
        .or_else(literal)
        .filter(|_| n.kind() != N::Range)
}

/// Whether a path names a function.
fn callable(n: Node<'_>, typed: Option<&Typed<'_, '_>>) -> bool {
    let local = || typed.is_some_and(|t| t.locals().at(n.range().start).is_some());
    leaf(n).is_some_and(|name| name.starts_with(char::is_lowercase) && name != "self") && !local()
}

/// Whether the pinned evaluator has the value of an expression: a literal, a constant, or an operator on them.
pub(super) fn constant(n: Node<'_>, typed: Option<&Typed<'_, '_>>) -> bool {
    let n = unwrapped(n);
    match n.kind() {
        N::Literal => true,
        N::Path => {
            typed.is_some_and(|t| t.constant(n))
                || src(n)
                    .split_once("::")
                    .is_some_and(|(owner, name)| integer_type(owner) && matches!(name, "MAX" | "MIN" | "BITS"))
        }
        N::Prefix => src(n).starts_with(['-', '!']) && n.child_nodes().last().is_some_and(|v| constant(v, typed)),
        N::Binary => binary(n).is_some_and(|[a, o, b]| src(o) != "as" && constant(a, typed) && constant(b, typed)),
        _ => false,
    }
}

// What an operator of the language takes. A reference and another type call an implementation.
#[derive(Clone, Copy, PartialEq)]
enum Operand {
    Integer,
    Float,
    Plain,
    Other,
}

fn operand(n: Node<'_>, typed: Option<&Typed<'_, '_>>) -> Option<Operand> {
    let n = unwrapped(n);
    if let Some(text) = digits(n, typed) {
        let float = text.contains('.') || !text.starts_with("0x") && (text.contains(['e', 'E']) || text.contains("f"));
        return Some(if float { Operand::Float } else { Operand::Integer });
    }
    if let Some(Ty::Std(name, _)) = typed.and_then(|t| t.ty(n)) {
        return Some(match name {
            _ if INTEGERS.contains(&name) => Operand::Integer,
            "f32" | "f64" => Operand::Float,
            "bool" | "char" => Operand::Plain,
            _ => Operand::Other,
        });
    }
    if typed.is_some_and(|t| t.ty(n).is_some()) {
        return Some(Operand::Other);
    }
    // Two literals give a number of their form.
    match n.kind() {
        N::Prefix if src(n).starts_with(['-', '!']) => operand(n.child_nodes().last()?, typed),
        N::Binary => match binary(n)? {
            [a, o, b] if ["+", "-", "*", "/", "%", "&", "|", "^"].contains(&src(o)) => {
                operand(a, typed).filter(|x| operand(b, typed) == Some(*x))
            }
            [a, o, _] if matches!(src(o), "<<" | ">>") => operand(a, typed),
            _ => None,
        },
        N::Path if constant(n, typed) && src(n).contains("::") => Some(Operand::Integer),
        _ => None,
    }
}

fn prefixed(n: Node<'_>, typed: Option<&Typed<'_, '_>>) -> Option<bool> {
    let inner = n.child_nodes().last()?;
    let value = || eager(inner, None, typed);
    match (src(n).chars().next()?, operand(inner, typed)) {
        ('&', _) => value(),
        ('*', _) => match typed?.ty(inner)? {
            Ty::Ref(..) | Ty::Std("Box", _) => value(),
            _ => Some(false),
        },
        // The negation of an integer that is no constant can overflow.
        ('-', Some(Operand::Integer)) => Some(constant(inner, typed)),
        ('-', Some(Operand::Float)) | ('!', Some(Operand::Integer | Operand::Plain)) => value(),
        (_, None) => value().filter(|now| !now),
        _ => Some(false),
    }
}

fn operation(n: Node<'_>, typed: Option<&Typed<'_, '_>>) -> Option<bool> {
    use Operand::{Float, Integer, Other, Plain};
    let [a, operator, b] = binary(n)?;
    let value = |n: Node<'_>| eager(n, None, typed);
    let both = || all([value(a), value(b)]);
    let symbol = src(operator);
    if symbol == "as" {
        // A cast to a reference can be an adjustment.
        return all([value(a), (!src(b).starts_with('&')).then_some(true)]);
    }
    if equal::assigns(operator) {
        return Some(false);
    }
    if matches!(symbol, "&&" | "||") {
        return both();
    }
    match (operand(a, typed), operand(b, typed)) {
        (Some(Other), _) | (_, Some(Other)) => Some(false),
        (Some(left), Some(right)) => match symbol {
            "==" | "!=" | "<" | "<=" | ">" | ">=" if left == right => both(),
            "&" | "|" | "^" if left == right && left != Float => both(),
            "+" | "-" | "*" | "/" | "%" if (left, right) == (Float, Float) => both(),
            _ if (left, right) != (Integer, Integer) => (left != Plain && right != Plain).then_some(false),
            // An operator that can overflow or divide by zero needs constants. The compiler rejects a wrong constant.
            "+" | "-" | "*" => Some(constant(a, typed) && constant(b, typed)),
            _ if !constant(b, typed) => Some(false),
            // Only `-1` can overflow a division.
            "/" | "%" if b.kind() != N::Literal && typed.and_then(|t| t.value(b)).is_none() => {
                if references::prefix(unwrapped(b)).is_some_and(|(_, v)| src(unwrapped(v)) != "1") {
                    value(a)
                } else {
                    Some(constant(a, typed)).filter(|c| *c)
                }
            }
            _ => value(a),
        },
        _ => both().filter(|now| !now),
    }
}

/// Whether a field access reaches its field without a `Deref` implementation.
fn reached(n: Node<'_>, typed: Option<&Typed<'_, '_>>) -> Option<bool> {
    let typed = typed?;
    let mut own = typed.ty(first(n)?)?.peeled().clone();
    let field = src(n).rsplit('.').next()?.trim();
    // `Box<Box<T>>` ends after its written parts.
    while let Ty::Std("Box", args) = own {
        own = args.into_iter().next()?.peeled().clone();
    }
    match &own {
        Ty::Tuple(_) => Some(true),
        Ty::Local(..) => {
            let (_, item) = typed.types().declaration(&own)?;
            let index = field.parse::<usize>().ok();
            let has = fields(item)
                .enumerate()
                .any(|(i, f)| index.map_or_else(|| title(f).is_some_and(|t| slice(f, t) == field), |at| at == i));
            Some(has)
        }
        Ty::Std(..) => Some(false),
        _ => None,
    }
}

/// Whether a method such as `len` or `as_ref` is a standard method of the type of its receiver, so that the call runs
/// no `Deref` implementation and no function of the crate.
fn direct(receiver: Node<'_>, name: &str, typed: Option<&Typed<'_, '_>>) -> Option<bool> {
    let mut own = typed?.ty(receiver)?.peeled().clone();
    while let Ty::Std("Box", args) = own {
        own = args.into_iter().next()?.peeled().clone();
    }
    // The compiler evaluates a call on constants, which the pinned rule keeps.
    if constant(receiver, typed) {
        return Some(false);
    }
    let size = matches!(name, "len" | "is_empty");
    match own {
        Ty::Local(..) => Some(false),
        Ty::Slice(_) | Ty::Array(..) if size => Some(true),
        Ty::Std(owner, _) => match owner {
            "str" | "OsStr" if size => Some(true),
            "str" if name == "as_bytes" => Some(true),
            "HashMap" | "HashSet" | "BTreeMap" | "BTreeSet" | "VecDeque" | "BinaryHeap" if size => Some(true),
            "String" if size || matches!(name, "as_str" | "as_mut_str" | "as_bytes") => Some(true),
            "Vec" if size || matches!(name, "as_slice" | "as_mut_slice" | "as_ptr" | "as_mut_ptr") => Some(true),
            "Option" | "Result" if matches!(name, "as_ref" | "as_mut" | "as_deref" | "as_deref_mut") => Some(true),
            "PathBuf" if name == "as_path" => Some(true),
            "Path" | "OsString" if name == "as_os_str" => Some(true),
            "Rc" | "Arc" | "Cow" | "ManuallyDrop" => Some(false),
            _ => None,
        },
        _ => None,
    }
}
