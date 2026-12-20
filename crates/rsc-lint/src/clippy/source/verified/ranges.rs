//! The pinned `needless_range_loop` on the types and the locals of the crate: `for i in a..b` whose body indexes one
//! sequence with `i` alone. The driver walks the expansion of each macro. So the walk reads each macro group that
//! parses as an expression, and a use of `i` or of the sequence in another group leaves the loop unknown.

use std::collections::BTreeSet;

use rsc_analysis::{INTEGERS, SelfKind, Ty, Typed};

use super::references::prefix;
use super::*;

/// The deepest expression that the walk of a loop body visits.
const DEPTH: usize = 128;

/// One sequence that the loop variable indexes alone.
struct Direct {
    /// The name at the base of the sequence.
    name: String,
    /// The sequence as written, without white space: the key of the pinned map.
    key: String,
    /// The sequence as written.
    text: String,
    /// The byte of the base name in the file.
    at: usize,
    /// The fields from the base to the sequence, when the sequence holds no index.
    fields: Option<Vec<String>>,
    /// The range of the index expression in the file.
    index: Span,
    /// The range and the kind of the sequence in the function, outside each macro group.
    node: Option<(Span, N)>,
}

/// What the pinned `VarVisitor` finds in the body of a loop.
#[derive(Default)]
struct Walk {
    /// Names whose index is a mutable place.
    mutable: BTreeSet<String>,
    /// The loop variable indexes a sequence in another way than alone, as `v[i + 1]`.
    indirect: bool,
    /// Each sequence that the loop variable indexes alone, first seen first.
    direct: Vec<Direct>,
    /// The loop variable indexes an array literal.
    unnamed: bool,
    /// The names of locals that the body uses outside an index.
    referenced: BTreeSet<String>,
    /// The body uses the loop variable outside an index.
    other: bool,
    /// The byte of each name that the walk read as a path.
    seen: BTreeSet<usize>,
    /// The ranges of the index expressions that the walk took whole.
    covered: Vec<Span>,
    /// The ranges of the macro groups that do not parse as an expression.
    opaque: Vec<Span>,
    /// The walk met a form that it cannot read.
    unknown: bool,
    /// The base names of the receivers that hold the loop variable where the walk cannot tell whether the method takes
    /// the receiver mutably. `*` stands for a receiver without such a name.
    unsure: BTreeSet<String>,
}

// The value of an integer literal, also with a type suffix.
fn value(n: Node<'_>) -> Option<u128> {
    if n.kind() != N::Literal {
        return None;
    }
    let digits = src(n).replace('_', "");
    let digits = INTEGERS.iter().find_map(|t| digits.strip_suffix(t)).unwrap_or(&digits);
    match digits.strip_prefix("0x") {
        Some(hex) => u128::from_str_radix(hex, 16).ok(),
        None => digits.parse().ok(),
    }
}

// The sequence and the index of `seq[idx]`.
fn indexed(n: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    let (seq, idx) = (first(n)?, arg(n)?);
    let rest = slice(n, seq.range().end..n.range().end).trim_start();
    (n.kind() == N::Postfix && rest.starts_with('[')).then_some((seq, idx))
}

// The base and the name of the field access `base.name`.
fn field(n: Node<'_>) -> Option<(Node<'_>, &str)> {
    let base = first(n).filter(|_| n.kind() == N::Postfix && method_name(n).is_none())?;
    let rest = slice(n, base.range().end..n.range().end)
        .trim_start()
        .strip_prefix('.')?
        .trim();
    let name = rest.trim_start_matches("r#");
    (!name.is_empty() && name != "await" && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        .then_some((base, rest))
}

// The name under each index and field of a place, such as `v` of `v.list[i]`.
fn base(n: Node<'_>) -> Option<Node<'_>> {
    let mut at = n;
    for _ in 0..DEPTH {
        at = match indexed(at)
            .map(|(inner, _)| inner)
            .or_else(|| field(at).map(|(inner, _)| inner))
        {
            Some(inner) => inner,
            None => break,
        };
    }
    single(at).then_some(at)
}

// A single name: a local, `self`, a constant or a static.
fn single(n: Node<'_>) -> bool {
    n.kind() == N::Path && (identifier(n) || src(n) == "self")
}

// The expression without white space, as the pinned `SpanlessEq` compares it.
fn spanless(n: Node<'_>) -> String {
    src(n).split_whitespace().collect()
}

// Whether a token of the expression is the name `name`, as the pinned `contains_name` reads it.
fn mentions(n: Node<'_>, name: &str) -> bool {
    n.tokens()
        .any(|(kind, r)| matches!(kind, Kind::Ident | Kind::RawIdent | Kind::Keyword) && slice(n, r) == name)
}

// Whether a method takes its receiver as `&mut self`. `None` when the walk cannot tell.
fn exclusive(typed: &Typed<'_, '_>, receiver: Option<Ty>, name: &str) -> Option<bool> {
    let receiver = receiver?;
    if let Some(kind) = typed.inherent(&receiver, name) {
        return Some(kind == SelfKind::Exclusive);
    }
    // A shared reference has no method that needs a mutable place. Among the inherent methods of the primitive
    // types, only the `make_ascii_` methods take `&mut self`, and no trait method of the prelude does.
    // A generic parameter has the methods of its bounds. These methods of the standard traits take `&self` or `self`.
    match receiver {
        Ty::Ref(false, _) => Some(false),
        Ty::Std(p, _) if INTEGERS.contains(&p) || matches!(p, "bool" | "char" | "f32" | "f64") => {
            Some(name.starts_with("make_ascii_"))
        }
        Ty::Param(_)
            if matches!(
                name,
                "borrow" | "clone" | "eq" | "ne" | "cmp" | "partial_cmp" | "hash" | "as_ref" | "to_string" | "into"
            ) =>
        {
            Some(false)
        }
        _ => None,
    }
}

// The pinned `VarVisitor::visit_expr`. Byte 0 of the tree of `e` is byte `at` of the file. With `mutable`, the place is
// mutable.
fn visit(typed: &Typed<'_, '_>, var: usize, w: &mut Walk, e: Node<'_>, at: usize, mutable: bool, depth: usize) {
    let Some(depth) = depth.checked_sub(1) else {
        w.unknown = true;
        return;
    };
    if matches!(
        e.kind(),
        N::Pattern | N::Type | N::Item | N::Attribute | N::Literal | N::Operator | N::Generics
    ) {
        return;
    }
    let locals = typed.locals();
    let shifted = |n: Node<'_>| n.range().start + at..n.range().end + at;
    let uses = |n: Node<'_>| {
        let r = shifted(n);
        locals.names(var).any(|u| r.start <= u.start && u.end <= r.end)
    };
    // A macro call: its group as an expression.
    if e.kind() == N::Expression
        && let Some(group) = child(e, N::TokenTree)
    {
        match group.parse_expression() {
            Some(tree) => visit(typed, var, w, tree.root(), at + group.range().start, false, depth),
            None => w.opaque.push(shifted(group)),
        }
        return;
    }
    if let Some((seq, idx)) = indexed(e)
        && !index(typed, var, w, (e, seq, idx), at, mutable)
    {
        return;
    }
    if e.kind() == N::Path {
        if single(e)
            && let Some(local) = locals.at(e.range().start + at)
        {
            w.seen.insert(e.range().start + at);
            if local == var {
                w.other = true;
            } else {
                w.referenced.insert(src(e).to_owned());
            }
        }
        return;
    }
    let ty = |n: Node<'_>| if at == 0 { typed.ty(n) } else { None };
    let borrowed = |n: Node<'_>| {
        prefix(n).is_some_and(|(o, _)| o.replace(char::is_whitespace, "") == "&mut")
            || ty(n).is_some_and(|t| matches!(t, Ty::Ref(true, _)))
    };
    if let Some([lhs, o, rhs]) = binary(e).filter(|_| e.kind() == N::Binary)
        && matches!(
            src(o),
            "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "^=" | "&=" | "|=" | "<<=" | ">>="
        )
    {
        visit(typed, var, w, lhs, at, true, depth);
        visit(typed, var, w, rhs, at, false, depth);
        return;
    }
    if let Some((o, operand)) = prefix(e) {
        let exclusive = o.replace(char::is_whitespace, "") == "&mut";
        visit(typed, var, w, operand, at, mutable || exclusive, depth);
        return;
    }
    if let (Some(name), Some(receiver)) = (method_name(e), e.method_receiver()) {
        if matches!(name, "index" | "index_mut") && uses(e) {
            w.unknown = true;
            return;
        }
        let taken = exclusive(typed, ty(receiver), name);
        if taken.is_none() && uses(receiver) {
            w.unsure.insert(base(receiver).map_or("*", src).to_owned());
        }
        visit(typed, var, w, receiver, at, taken == Some(true), depth);
        for a in e.child_nodes().skip(1) {
            visit(typed, var, w, a, at, borrowed(a), depth);
        }
        return;
    }
    if e.kind() == N::Postfix
        && let Some(callee) = first(e)
        && slice(e, callee.range().end..e.range().end)
            .trim_start()
            .starts_with('(')
    {
        visit(typed, var, w, callee, at, mutable, depth);
        for a in e.child_nodes().skip(1) {
            visit(typed, var, w, a, at, borrowed(a), depth);
        }
        return;
    }
    for c in e.child_nodes() {
        visit(typed, var, w, c, at, mutable, depth);
    }
}

// The pinned `VarVisitor::check` for the index expression `seq[idx]`. `false` when it takes the index whole, so the
// walk does not enter it.
fn index(
    typed: &Typed<'_, '_>,
    var: usize,
    w: &mut Walk,
    (e, seq, idx): (Node<'_>, Node<'_>, Node<'_>),
    at: usize,
    mutable: bool,
) -> bool {
    let locals = typed.locals();
    let shifted = |r: Span| r.start + at..r.end + at;
    let uses = |n: Node<'_>| {
        let r = shifted(n.range());
        locals.names(var).any(|u| r.start <= u.start && u.end <= r.end)
    };
    let alone = |n: Node<'_>| identifier(n) && locals.at(n.range().start + at) == Some(var);
    let (mut count, mut direct) = (0, true);
    if uses(idx) {
        count += 1;
        direct &= alone(idx);
    }
    // The indexes of the sequence that use the variable too, as in `a[0][i][i]`.
    let (mut nested, mut span) = (seq, e.range());
    for _ in 0..DEPTH {
        match indexed(nested) {
            Some((inner, i)) if uses(i) => {
                count += 1;
                direct &= alone(i);
                span = nested.range();
                nested = inner;
            }
            _ => break,
        }
    }
    // The base under each index and field, and the fields when no index is between.
    let (mut base, mut fields) = (nested, Some(Vec::new()));
    for _ in 0..DEPTH {
        if let Some((inner, _)) = indexed(base) {
            (base, fields) = (inner, None);
        } else if let Some((inner, name)) = field(base) {
            if let Some(list) = &mut fields {
                list.insert(0, name.to_owned());
            }
            base = inner;
        } else {
            break;
        }
    }
    match count {
        0 => return true,
        1 => {}
        _ => w.other = true,
    }
    if base.kind() == N::Aggregate && src(base).starts_with('[') {
        w.unnamed = true;
        w.covered.push(shifted(e.range()));
        return false;
    }
    if !single(base) {
        return true;
    }
    let name = src(base).to_owned();
    let start = base.range().start + at;
    // A local, a constant or a static of the crate. Another name, such as a constant of another crate, is unknown.
    if locals.at(start).is_none() && !typed.global(start, &name) {
        w.unknown = true;
        return false;
    }
    if mutable {
        w.mutable.insert(name.clone());
    }
    w.covered.push(shifted(e.range()));
    if !direct {
        w.indirect = true;
        return false;
    }
    let key = spanless(nested);
    match w.direct.iter_mut().find(|d| d.name == name && d.key == key) {
        Some(d) => d.index = shifted(span),
        None => w.direct.push(Direct {
            name,
            key,
            text: src(nested).to_owned(),
            at: start,
            fields,
            index: shifted(span),
            node: (at == 0).then(|| (nested.range(), nested.kind())),
        }),
    }
    false
}

/// Check the `for` expression `n` of function `f`, as the pinned `needless_range_loop` does.
///
/// The loop takes a range with a start and binds one name. The body indexes one sequence with the name alone and no
/// sequence in another way. The sequence is a local declared before the loop, a constant or a static, with a type that
/// has an `iter` method, and the body uses it nowhere else. The edit needs the length of an array and the mutability
/// of each place.
pub(super) fn check(typed: &Typed<'_, '_>, f: Node<'_>, n: Node<'_>, out: &mut Output) {
    let (Some(p), Some(v), Some(body)) = (first(n), arg(n), child(n, N::Block)) else {
        return;
    };
    let range = bare(v);
    let parts: Vec<_> = range.child_nodes().collect();
    let (N::Range, [start, o, rest @ ..]) = (range.kind(), parts.as_slice()) else {
        return;
    };
    if o.kind() != N::Operator || !identifier(p) {
        return;
    }
    let (closed, end) = (src(*o) == "..=", rest.first().copied());
    let locals = typed.locals();
    let Some(var) = locals.at(p.range().start) else { return };
    let mut w = Walk::default();
    visit(typed, var, &mut w, body, 0, false, DEPTH);
    let [d] = w.direct.as_slice() else { return };
    if w.unknown || w.indirect || w.unnamed {
        return;
    }
    let inside = |r: &Span, of: &Span| of.start <= r.start && r.end <= of.end;
    let read = |r: &Span| w.seen.contains(&r.start) || w.covered.iter().any(|c| inside(r, c));
    let hidden = |r: &Span| w.opaque.iter().any(|g| inside(r, g));
    let mut other = w.other;
    // Each use that the walk did not read: an argument of a format string, a field shorthand or a macro group.
    for u in locals.names(var).filter(|u| inside(u, &body.range()) && !read(u)) {
        if hidden(&u) {
            return;
        }
        other = true;
    }
    let mut referenced = w.referenced.contains(&d.name);
    let named = (0..)
        .map_while(|i| locals.get(i).map(|l| (i, l)))
        .filter(|(_, l)| slice(f, l.name.clone()) == d.name);
    for (i, _) in named {
        for u in locals.names(i).filter(|u| inside(u, &body.range()) && !read(u)) {
            if hidden(&u) {
                return;
            }
            referenced = true;
        }
    }
    let global = locals.at(d.at).is_none();
    let grouped = |g: &Span| {
        f.tokens()
            .any(|(k, r)| k == Kind::Ident && inside(&r, g) && slice(f, r) == d.name)
    };
    if referenced || global && w.opaque.iter().any(grouped) {
        return;
    }
    // The sequence exists before the loop.
    let declared = locals.at(d.at).and_then(|l| locals.get(l));
    if declared.is_some_and(|l| inside(&l.name, &n.range())) {
        return;
    }
    let ty = match &d.node {
        Some((r, kind)) => f
            .descendants()
            .find(|x| x.range() == *r && x.kind() == *kind)
            .and_then(|x| typed.ty(x)),
        None => d.fields.as_ref().and_then(|list| {
            let list: Vec<&str> = list.iter().map(String::as_str).collect();
            typed.place(d.at, &d.name, &list)
        }),
    };
    let Some(ty) = ty else { return };
    let own = match &ty {
        Ty::Ref(_, inner) => &**inner,
        other => other,
    };
    let iterable = matches!(
        own,
        Ty::Array(..)
            | Ty::Slice(_)
            | Ty::Std(
                "Vec"
                    | "VecDeque"
                    | "HashMap"
                    | "HashSet"
                    | "BTreeMap"
                    | "BTreeSet"
                    | "Option"
                    | "Result"
                    | "PathBuf"
                    | "Path",
                _
            )
    );
    if !iterable {
        return;
    }
    let zero = value(*start) == Some(0);
    let mutated = w.mutable.contains(&d.name);
    // A method may take the sequence mutably. Another place that takes it mutably settles the question.
    let unsure = !mutated && (w.unsure.contains(&d.name) || w.unsure.contains("*"));
    let skip = if zero {
        String::new()
    } else if (mutated || unsure) && mentions(*start, &d.name) {
        return;
    } else {
        format!(".skip({})", src(*start))
    };
    let mut edit = !unsure;
    let mut swapped = false;
    let take = match end {
        None => String::new(),
        Some(end) => {
            let mut take = end;
            if let Some([l, plus, r]) = binary(end).filter(|_| end.kind() == N::Binary)
                && src(plus) == "+"
            {
                if spanless(*start) == spanless(l) {
                    (take, swapped) = (r, true);
                } else if spanless(*start) == spanless(r) {
                    (take, swapped) = (l, true);
                }
            }
            let length = method(end, "len").is_some_and(|x| single(x) && src(x) == d.name) && arg(end).is_none();
            // A literal end that reaches the length of an array needs no `take`.
            let whole = match (value(end), own) {
                (Some(last), Ty::Array(_, Some(size))) => Some(last.saturating_add(u128::from(closed)) >= *size),
                (Some(_), Ty::Array(_, None)) => None,
                _ => Some(false),
            };
            if length || whole == Some(true) {
                String::new()
            } else if (mutated || unsure) && mentions(take, &d.name) {
                return;
            } else {
                edit &= whole.is_some();
                let atom = matches!(take.kind(), N::Path | N::Literal | N::Postfix | N::Aggregate)
                    || binary(take).is_some_and(|[_, x, _]| matches!(src(x), "+" | "-" | "*" | "/" | "%"));
                if !closed {
                    format!(".take({})", src(take))
                } else if atom {
                    format!(".take({} + 1)", src(take))
                } else {
                    edit = false;
                    String::new()
                }
            }
        }
    };
    let (reference, adapter) = if mutated { ("mut ", "iter_mut") } else { ("", "iter") };
    let whole = zero && take.is_empty();
    let (before, after) = if swapped { (skip, take) } else { (take, skip) };
    let name = src(p);
    let message = if other {
        format!("the loop variable `{name}` is used to index `{}`", d.text)
    } else {
        format!("the loop variable `{name}` is only used to index `{}`", d.text)
    };
    let hit = out.add("clippy::needless_range_loop", message, v.range());
    hit.also(d.index.clone());
    if !edit {
        return;
    }
    let parts = if other {
        vec![
            (p.range(), format!("({name}, <item>)")),
            (v.range(), format!("{}.{adapter}().enumerate(){before}{after}", d.text)),
        ]
    } else if whole {
        vec![
            (p.range(), "<item>".to_owned()),
            (v.range(), format!("&{reference}{}", d.text)),
        ]
    } else {
        vec![
            (p.range(), "<item>".to_owned()),
            (v.range(), format!("{}.{adapter}(){before}{after}", d.text)),
        ]
    };
    hit.parts(PLACEHOLDERS, parts);
}
