use super::*;
use rsc_analysis::{INTEGERS, SelfKind, Ty};
use rsc_resolve::Named;

const RULE: &str = "clippy::len_without_is_empty";

/// The result of a `len` method: an integer, or an `Option` or a `Result` of one.
#[derive(Clone, Copy)]
enum Length {
    Integer,
    Option,
    Result,
}

impl Length {
    fn of(ty: &Ty) -> Option<Self> {
        let integer = |t: &Ty| matches!(t, Ty::Std(p, _) if INTEGERS.contains(p));
        match ty {
            t if integer(t) => Some(Self::Integer),
            Ty::Std("Option", args) if args.first().is_some_and(integer) => Some(Self::Option),
            Ty::Std("Result", args) if args.first().is_some_and(integer) => Some(Self::Result),
            _ => None,
        }
    }

    // Whether a result of `is_empty` belongs to this `len`. The pinned rule reads only the head of the result of an
    // `async` function. An unknown type gives none.
    fn accepts(self, ty: &Ty, future: bool) -> Option<bool> {
        let fits = |args: &[Ty]| match args.first() {
            _ if future => Some(true),
            None | Some(Ty::Unknown) => None,
            Some(t) => Some(*t == Ty::Std("bool", Vec::new())),
        };
        match (self, ty) {
            (_, Ty::Unknown) => None,
            (_, Ty::Std("bool", _)) => Some(true),
            (Self::Option, Ty::Std("Option", args)) | (Self::Result, Ty::Std("Result", args)) => fits(args),
            _ => Some(false),
        }
    }
}

// The only parameter of a function.
fn only(f: Node<'_>) -> Option<Node<'_>> {
    let mut all = params(f);
    let parameter = all.next()?;
    all.next().is_none().then_some(parameter)
}

/// The pinned `len_without_is_empty` for an inherent implementation: an exported `len` that takes only `self` and gives
/// an integer, where the type has no exported `is_empty` with the same receiver and a `bool`.
pub(super) fn implementation(i: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    let types = exports.krate.types;
    for m in items(i).filter(|m| function(*m) && name(*m) == Some("len") && open(*m, exports).is_some()) {
        let (Some(receiver), Some(_)) = (only(m).and_then(SelfKind::of), child(m, N::Type)) else {
            continue;
        };
        let Some(length) = exports.typed(m).and_then(|t| Length::of(&t.result())) else {
            continue;
        };
        // The path can name an alias of the type.
        let Some((at, item)) = child(i, N::Type)
            .and_then(|t| child(t, N::Path))
            .and_then(|p| named(p, i, exports))
        else {
            continue;
        };
        let Some(own) = types.implementor(exports.file, i.range().start) else {
            continue;
        };
        let kind = ["struct", "enum", "union"].into_iter().find(|k| word(item, k));
        let Some(key) = title(item).map(|r| slice(item, r)) else {
            continue;
        };
        let head = format!("{} `{key}` has a public `len` method", kind.unwrap_or("type"));
        let found = types
            .associated(&own, "is_empty")
            .into_iter()
            .find(|(f, e)| exports.krate.facts.item(*f, *e).is_some());
        let message = match found {
            None => format!("{head}, but no `is_empty` method"),
            Some((file, e)) => {
                let view = Exports { file, ..exports };
                if open(e, view).is_none() {
                    format!("{head}, but a private `is_empty` method")
                } else {
                    match expected(e, view, receiver, length) {
                        Some(false) => format!("{head}, but the `is_empty` method has an unexpected signature"),
                        _ => continue,
                    }
                }
            }
        };
        let hit = out.add(RULE, message, signature(m));
        // The rule is also silent when it is off at the type.
        hit.definition = Some((at, declared(item).start));
        if let Some((_, e)) = found.filter(|(file, _)| *file == exports.file) {
            hit.also(signature(e));
        }
    }
}

// Whether `is_empty` takes the receiver of `len` and gives a `bool`. A receiver with a stated type and an unknown result
// give none.
fn expected(e: Node<'_>, view: Exports<'_>, len: SelfKind, length: Length) -> Option<bool> {
    let Some(parameter) = only(e).filter(|p| token(*p, "self").is_some()) else {
        return Some(false);
    };
    let fits = match (SelfKind::of(parameter)?, len) {
        (own, SelfKind::Shared | SelfKind::Value) => own == len,
        (own, SelfKind::Exclusive) => own != SelfKind::Value,
    };
    Some(fits && length.accepts(&view.typed(e)?.result(), word(e, "async"))?)
}

// The item of the crate that a path in item `at` names, with the index of its file.
fn named<'a>(path: Node<'_>, at: Node<'_>, exports: Exports<'a>) -> Option<(usize, Node<'a>)> {
    match lookup(path, at, exports)? {
        Named::Local(file, start) => exports.krate.types.declaration(&Ty::Local(file, start, Vec::new())),
        _ => None,
    }
}

fn lookup(path: Node<'_>, at: Node<'_>, exports: Exports<'_>) -> Option<Named> {
    let names: Vec<&str> = src(path).split('<').next()?.split("::").map(str::trim).collect();
    exports.krate.facts.named(exports.file, at.range().start, &names, false)
}

/// The pinned form of the rule for an exported trait: a `len` that takes only `self`, and no `is_empty` with one
/// parameter in the trait or in a trait above it.
pub(super) fn declaration(i: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    let len =
        |m: Node<'_>| function(m) && name(m) == Some("len") && only(m).is_some_and(|p| token(p, "self").is_some());
    if open(i, exports).is_none() || !items(i).any(len) || inherited(i, exports, &mut Vec::new()) != Some(false) {
        return;
    }
    let Some(key) = name(i) else { return };
    out.add(
        RULE,
        format!("trait `{key}` has a `len` method but no (possibly inherited) `is_empty` method"),
        declared(i),
    );
}

// Whether a trait of the crate or a trait above it has the method `is_empty`. An unknown trait gives none.
fn inherited(i: Node<'_>, exports: Exports<'_>, seen: &mut Vec<(usize, usize)>) -> Option<bool> {
    let key = (exports.file, i.range().start);
    if seen.contains(&key) {
        return Some(false);
    }
    seen.push(key);
    if items(i).any(|m| function(m) && name(m) == Some("is_empty") && only(m).is_some()) {
        return Some(true);
    }
    // A bound of the `where` clause on `Self` is a trait above this one too.
    if child(i, N::Where).is_some_and(|w| token(w, "Self").is_some()) {
        return None;
    }
    for path in i.child_nodes().filter(|c| c.kind() == N::Path) {
        let last = src(path).split('<').next()?.rsplit("::").next()?.trim();
        let standard = !matches!(last, "ExactSizeIterator" | "RangeBounds");
        match lookup(path, i, exports)? {
            Named::Local(..) => {
                let (file, item) = named(path, i, exports)?;
                if !word(item, "trait") {
                    return None;
                }
                if inherited(item, Exports { file, ..exports }, seen)? {
                    return Some(true);
                }
            }
            Named::Free | Named::Glob(true) if standard => {}
            Named::Foreign(whole)
                if standard && ["std::", "core::", "alloc::"].iter().any(|c| whole.starts_with(c)) => {}
            _ => return None,
        }
    }
    Some(false)
}
