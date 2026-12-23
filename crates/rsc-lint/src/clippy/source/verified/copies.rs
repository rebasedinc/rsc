//! The rules that the pinned driver tries in one order on a `for` loop: a copy between slices, then a fill of a slice
//! and a loop counter. A copy, or a loop that can be one, silences the others and `needless_range_loop`.

use std::collections::BTreeMap;

use rsc_analysis::{INTEGERS, Ty, Typed};

use super::eager::eager;
use super::references::prefix;
use super::*;

/// Whether a `for` loop copies one slice into another.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Copies {
    Yes,
    No,
    // The type of a sequence is unknown.
    Unknown,
}

// One step of the evaluation of a block, in the order of the pinned visitors.
enum Step<'a> {
    // `let` binds this local alone, with its stated type and its value.
    Declared(usize, Option<Node<'a>>, Option<Node<'a>>),
    // An expression reads or writes this local. The parent holds it directly.
    Used(usize, Option<Node<'a>>),
    // A macro with an unknown expansion names this local.
    Opaque(usize),
    // An expression whose parts run in some passes only: a loop, or a branch.
    Open(Node<'a>, bool),
    Close(Node<'a>),
    // The body of a closure.
    Capture(Node<'a>),
    Continue,
}

fn steps<'a>(n: Node<'a>, parent: Option<Node<'a>>, typed: &Typed<'_, '_>, out: &mut Vec<Step<'a>>) {
    let all = |out: &mut Vec<Step<'a>>, parent| n.child_nodes().for_each(|c| steps(c, parent, typed, out));
    match n.kind() {
        N::Path => {
            if let Some((_, local)) = typed.locals().within(n.range()).next() {
                out.push(Step::Used(local, parent));
            }
        }
        N::Item | N::Pattern | N::Type | N::Attribute | N::Literal | N::Operator | N::Generics => {}
        N::Statement if word(n, "let") => {
            let parts: Vec<_> = n.child_nodes().filter(|c| c.kind() != N::Attribute).collect();
            let Some((pattern, rest)) = parts.split_first() else {
                return;
            };
            let stated = rest.first().copied().filter(|t| t.kind() == N::Type);
            let rest = rest.get(usize::from(stated.is_some())..).unwrap_or_default();
            if let Some(value) = rest.first() {
                steps(*value, None, typed, out);
            }
            if let Some(other) = rest.get(1) {
                out.push(Step::Open(*other, false));
                steps(*other, None, typed, out);
                out.push(Step::Close(*other));
            }
            if let [(name, _)] = &bound(*pattern)[..]
                && let Some((_, local)) = typed.locals().within(name.clone()).next()
                && nodes(*pattern, N::Pattern).count() == 1
            {
                out.push(Step::Declared(local, stated, rest.first().copied()));
            }
        }
        N::Statement | N::Block => all(out, None),
        // Parentheses are no expression of their own.
        N::Aggregate if bare(n).range() != n.range() => all(out, parent),
        // A field `S { x }` reads the local `x` without a node.
        N::Aggregate if word(n, "{") => {
            for part in n.children() {
                match part {
                    Element::Node(c) => steps(c, Some(n), typed, out),
                    Element::Token(Kind::Ident | Kind::RawIdent, r) => {
                        out.extend(
                            typed
                                .locals()
                                .within(r)
                                .next()
                                .map(|(_, local)| Step::Used(local, Some(n))),
                        );
                    }
                    Element::Token(..) => {}
                }
            }
        }
        N::Binary => {
            // The value of an assignment runs before its place.
            let assigned = child(n, N::Operator).is_some_and(equal::assigns);
            match binary(n) {
                Some([a, _, b]) if assigned => {
                    steps(b, Some(n), typed, out);
                    steps(a, Some(n), typed, out);
                }
                _ => all(out, Some(n)),
            }
        }
        N::Expression if closure(n) => {
            out.push(Step::Capture(n));
            all(out, Some(n));
            out.push(Step::Close(n));
        }
        N::Expression if let Some(name) = called(n) => {
            let plain = equal::MACROS.contains(&name);
            for (_, local) in typed.locals().within(n.range()) {
                out.push(if plain {
                    Step::Used(local, Some(n))
                } else {
                    Step::Opaque(local)
                });
            }
        }
        N::Expression if word(n, "continue") => out.push(Step::Continue),
        N::Expression if ["loop", "while", "for", "if", "match"].iter().any(|w| word(n, w)) => {
            let repeated = !word(n, "match") && !word(n, "if") || looping(n);
            out.push(Step::Open(n, repeated));
            all(out, Some(n));
            out.push(Step::Close(n));
        }
        // `?` and `.await` are a `match` for the compiler.
        N::Postfix if src(n).ends_with('?') || src(n).ends_with(".await") => {
            out.push(Step::Open(n, false));
            all(out, Some(n));
            out.push(Step::Close(n));
        }
        _ => all(out, Some(n)),
    }
}

fn looping(n: Node<'_>) -> bool {
    ["loop", "while", "for"].iter().any(|w| word(n, w))
}

// The two sides of `place op value`, when `n` is that expression.
fn assigned<'a>(n: Node<'a>, symbol: &str) -> Option<(Node<'a>, Node<'a>)> {
    let [a, o, b] = binary(n)?;
    (src(o) == symbol).then_some((a, b))
}

// The operand of `&mut`.
fn borrowed(n: Node<'_>) -> Option<Node<'_>> {
    prefix(n)
        .filter(|(o, _)| o.starts_with('&') && o.ends_with("mut"))
        .map(|(_, v)| v)
}

fn names(n: Node<'_>, local: usize, typed: &Typed<'_, '_>) -> bool {
    let n = bare(n);
    n.kind() == N::Path && typed.locals().within(n.range()).next().is_some_and(|(_, l)| l == local)
}

// The locals that each pass of a loop body increments once, without a later use: the pinned `IncrementVisitor`.
// It does not enter a closure.
fn increments(body: Node<'_>, typed: &Typed<'_, '_>) -> Vec<usize> {
    let mut all = Vec::new();
    steps(body, None, typed, &mut all);
    let mut states: BTreeMap<usize, Option<bool>> = BTreeMap::new();
    let (mut depth, mut closures) = (0usize, Vec::new());
    for step in all {
        match step {
            Step::Capture(n) => closures.push(n.range()),
            Step::Close(n) if closures.last() == Some(&n.range()) => {
                closures.pop();
            }
            _ if !closures.is_empty() => {}
            Step::Open(..) | Step::Continue => depth += 1,
            Step::Close(_) => depth = depth.saturating_sub(1),
            Step::Opaque(local) => {
                states.insert(local, Some(false));
            }
            Step::Used(local, Some(parent)) => {
                let state = states.entry(local).or_default();
                if *state == Some(true) {
                    *state = Some(false);
                    continue;
                }
                let place = binary(parent).is_some_and(|[a, o, _]| names(a, local, typed) && equal::assigns(o));
                if place {
                    let once = assigned(parent, "+=").is_some_and(|(_, v)| typed.value(v) == Some(1));
                    *state = Some(once && state.is_none() && depth == 0);
                } else if borrowed(parent).is_some() {
                    *state = Some(false);
                }
            }
            Step::Used(_, None) | Step::Declared(..) => {}
        }
    }
    states
        .into_iter()
        .filter_map(|(local, state)| (state == Some(true)).then_some(local))
        .collect()
}

// The value of a local at the start of the loop, with its stated type, when no code after the loop uses the local: the
// pinned `InitializeVisitor` on the block around the loop.
fn initial<'a>(
    block: Node<'a>,
    looped: Node<'_>,
    local: usize,
    typed: &Typed<'_, '_>,
) -> Option<(Node<'a>, Option<Node<'a>>)> {
    let mut all = Vec::new();
    steps(block, None, typed, &mut all);
    let (mut depth, mut inside, mut past) = (0usize, false, false);
    let (mut declared, mut found) = (None, None);
    for step in all {
        if inside {
            inside = !matches!(&step, Step::Close(n) if n.range() == looped.range());
            continue;
        }
        match step {
            Step::Open(n, _) if n.range() == looped.range() => (inside, past) = (true, true),
            Step::Declared(l, stated, value) if l == local => {
                declared = Some(stated);
                found = value;
            }
            _ if declared.is_none() => {}
            Step::Open(_, true) if !past => return None,
            Step::Open(..) | Step::Capture(_) => depth += 1,
            Step::Close(_) => depth = depth.saturating_sub(1),
            Step::Opaque(l) if l == local => return None,
            Step::Used(l, _) if l == local && past => return None,
            Step::Used(l, Some(parent)) if l == local => {
                if let Some((a, v)) = assigned(parent, "=").filter(|(a, _)| names(*a, local, typed)) {
                    if depth > 0 || a.range() == v.range() {
                        return None;
                    }
                    found = Some(v);
                } else if borrowed(parent).is_some()
                    || binary(parent).is_some_and(|[a, o, _]| names(a, local, typed) && equal::assigns(o))
                {
                    return None;
                }
            }
            _ => {}
        }
    }
    Some((found?, declared?))
}

/// Compare the `for` loop `n` with the pinned `manual_memcpy`, `manual_slice_fill` and `explicit_counter_loop`.
pub(super) fn check(f: Node<'_>, n: Node<'_>, typed: &Typed<'_, '_>, out: &mut Output) -> Copies {
    let (Some(pattern), Some(source), Some(body)) = (first(n), arg(n), child(n, N::Block)) else {
        return Copies::No;
    };
    let Some(block) = ancestors(f, n).into_iter().rfind(|b| b.kind() == N::Block) else {
        return Copies::No;
    };
    let (whole, label) = looped(f, n);
    let counters: Vec<_> = increments(body, typed)
        .into_iter()
        .filter_map(|local| Some((local, initial(block, n, local, typed)?)))
        .collect();
    let copies = copy(whole.clone(), pattern, source, body, &counters, typed, out);
    if copies == Copies::No {
        fill(whole.clone(), pattern, source, body, typed, out);
        let label = label.map_or_else(String::new, |r| format!("{}: ", slice(f, r)));
        for (local, begin) in counters {
            if let Some(name) = typed.locals().get(local).map(|l| slice(f, l.name.clone())) {
                counter(whole.start, &label, name, (pattern, source), begin, typed, out);
            }
        }
    }
    copies
}

// A term of an edit as the pinned `Sugg` writes it: its text, and the operator at its top. The operator is empty for
// a prefix or a branch, which needs parentheses only alone.
#[derive(Clone)]
struct Term<'a>(String, Option<&'a str>);

impl<'a> Term<'a> {
    fn of(n: Node<'a>) -> Self {
        let text = written(n).into_owned();
        let operator = binary(bare(n)).map(|[_, o, _]| src(o));
        let operator = operator.or_else(|| (receiver(n) != text).then_some(""));
        Self(text, operator)
    }

    fn plain(text: impl Into<String>) -> Self {
        Self(text.into(), None)
    }

    fn zero(&self) -> bool {
        self.1.is_none() && self.0 == "0"
    }

    fn enclosed(&self) -> String {
        if self.1.is_some() {
            format!("({})", self.0)
        } else {
            self.0.clone()
        }
    }

    // `self + other`, or `self - other` with `minus`, without a term that is zero.
    fn join(&self, other: &Self, minus: bool) -> Self {
        if other.zero() {
            return self.clone();
        }
        match (self.zero(), minus) {
            (true, false) => return other.clone(),
            (true, true) => return Self(format!("-{}", other.enclosed()), Some("")),
            (false, true) if self.0 == other.0 => return Self::plain("0"),
            _ => {}
        }
        let tight = |o: &Option<&str>| matches!(o, None | Some("" | "*" | "/" | "%" | "as"));
        let left = tight(&self.1) || self.1 == Some("+");
        let right = tight(&other.1) || (!minus && other.1 == Some("+"));
        let text = |term: &Self, open: bool| if open { term.0.clone() } else { term.enclosed() };
        let sign = if minus { "-" } else { "+" };
        Self(
            format!("{} {sign} {}", text(self, left), text(other, right)),
            Some(sign),
        )
    }
}

// The sequence and the index of `seq[index]`.
fn indexed(n: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    let n = bare(n);
    let parts = (first(n)?, arg(n)?);
    (n.kind() == N::Postfix && src(n).ends_with(']') && parts.1.kind() != N::Range).then_some(parts)
}

// A counter: its local, its value at the start of the loop and its stated type.
type Counter<'a> = (usize, (Node<'a>, Option<Node<'a>>));
// One side of a copy: the sequence, then the counter that gives the index, its offset, and whether the index is minus
// that offset.
type Side<'a> = (Node<'a>, (Option<Node<'a>>, Term<'a>, bool));

fn copy(
    whole: Span,
    pattern: Node<'_>,
    source: Node<'_>,
    body: Node<'_>,
    counters: &[Counter<'_>],
    typed: &Typed<'_, '_>,
    out: &mut Output,
) -> Copies {
    let Some([start, sign, end]) = binary(source).filter(|_| source.kind() == N::Range) else {
        return Copies::No;
    };
    let [(name, _)] = &bound(pattern)[..] else {
        return Copies::No;
    };
    let Some((_, var)) = typed.locals().within(name.clone()).next() else {
        return Copies::No;
    };
    let element = |base: Node<'_>| match typed.ty(base).as_ref().map(Ty::peeled) {
        Some(Ty::Slice(e) | Ty::Array(e, _)) => Some(Some((**e).clone())),
        Some(Ty::Std("Vec", args)) => Some(Some(args.first().cloned().unwrap_or(Ty::Unknown))),
        Some(_) => Some(None),
        None => None,
    };
    let local = |e: Node<'_>| {
        let e = bare(e);
        (e.kind() == N::Path)
            .then(|| typed.locals().within(e.range()).next())
            .flatten()
            .map(|(_, l)| l)
    };
    // The start that an index names: none for the loop variable, else the value of a counter.
    let begin = |e: Node<'_>| {
        let l = local(e)?;
        if l == var {
            return Some(None);
        }
        counters.iter().find(|(c, _)| *c == l).map(|(_, (v, _))| Some(*v))
    };
    let offset = |e: Node<'_>| match e.kind() {
        N::Literal => typed.value(e).map(|v| Term::plain(v.to_string())),
        N::Path if begin(e).is_none() => Some(Term::plain(src(e))),
        _ => None,
    };
    let details = |at: Node<'_>| -> Option<_> {
        let at = bare(at);
        if at.kind() == N::Path {
            return Some((begin(at)?, Term::plain("0"), false));
        }
        let [a, o, b] = binary(at)?;
        match src(o) {
            "+" => begin(a)
                .zip(offset(b))
                .or_else(|| begin(b).zip(offset(a)))
                .map(|(s, o)| (s, o, false)),
            "-" => begin(a).zip(offset(b)).map(|(s, o)| (s, o, true)),
            _ => None,
        }
    };
    let mut unknown = false;
    let mut copies = Vec::new();
    for s in body.child_nodes() {
        if s.kind() != N::Statement || word(s, "let") {
            continue;
        }
        let Some(e) = s.child_nodes().find(|c| c.kind() != N::Attribute) else {
            continue;
        };
        if let Some([place, o, _]) = binary(e)
            && equal::assigns(o)
            && src(o) != "="
        {
            if local(place).is_some_and(|l| !counters.iter().any(|(c, _)| *c == l)) {
                return Copies::No;
            }
            continue;
        }
        let Some((to, from)) = assigned(e, "=") else {
            return Copies::No;
        };
        let from = method(from, "clone").unwrap_or(from);
        let (Some((left, i)), Some((right, j))) = (indexed(to), indexed(from)) else {
            return Copies::No;
        };
        let (Some(i), Some(j)) = (details(i), details(j)) else {
            return Copies::No;
        };
        let uses = |b: Node<'_>| typed.locals().within(b.range()).any(|(_, l)| l == var);
        if uses(left) || uses(right) || local(left) == local(right) {
            return Copies::No;
        }
        let (Some(to), Some(from)) = (element(left), element(right)) else {
            unknown = true;
            continue;
        };
        let (Some(item), Some(other)) = (to, from) else {
            return Copies::No;
        };
        // Both sides have the same element type.
        let method = if typed.literals(left) || typed.literals(right) || typed.copy(&item) || typed.copy(&other) {
            Some("copy")
        } else {
            [&item, &other].iter().any(|t| **t != Ty::Unknown).then_some("clone")
        };
        copies.push((method, (left, i), (right, j)));
    }
    if unknown {
        return Copies::Unknown;
    }
    if copies.is_empty() {
        return Copies::No;
    }
    let (first, last) = (Term::of(start), Term::of(end));
    let closed = src(sign) == "..=";
    let size = |b: Node<'_>| match typed.ty(b).as_ref().map(Ty::peeled) {
        Some(Ty::Array(_, Some(size))) => {
            let literal = |e: Node<'_>| typed.value(e).filter(|_| e.kind() == N::Literal);
            literal(start)
                .zip(literal(end))
                .is_some_and(|(a, b)| b.checked_sub(a) == Some(*size))
        }
        _ => false,
    };
    let part = |(base, (begin, offset, minus)): &Side<'_>, whole: bool| {
        let from = begin.map_or_else(|| first.clone(), Term::of).join(offset, *minus);
        let mut to = last.join(offset, *minus);
        if let Some(value) = begin {
            to = to.join(&Term::of(*value), false).join(&first, true);
        }
        let from = if from.0 == "0" { Term::plain("") } else { from };
        if method(end, "len").is_some_and(|r| local(r) == local(*base)) {
            if to.0 == last.0 {
                to = Term::plain("");
            }
        } else if closed {
            to = to.join(&Term::plain("1"), false);
        }
        if size(*base) || whole && from.0.is_empty() && to.0.is_empty() {
            src(*base).to_owned()
        } else {
            format!("{}[{}..{}]", src(*base), from.enclosed(), to.enclosed())
        }
    };
    let hit = out.add(
        "clippy::manual_memcpy",
        "it looks like you're manually copying between slices",
        whole,
    );
    let lines: Option<Vec<_>> = copies
        .iter()
        .map(|(method, to, from)| {
            let method = (*method)?;
            Some(format!(
                "{}.{method}_from_slice(&{});",
                part(to, true),
                part(from, false)
            ))
        })
        .collect();
    if let Some(lines) = lines {
        hit.replace(UNSPECIFIED, lines.join("\n    "));
    }
    Copies::Yes
}

// The value of a body that holds one expression, also in blocks and before `;`.
fn only(n: Node<'_>) -> Node<'_> {
    let mut n = n;
    while n.kind() == N::Block
        && let Some(value) = one(n).filter(|s| s.kind() == N::Statement).and_then(one)
    {
        n = value;
    }
    n
}

fn fill(whole: Span, pattern: Node<'_>, source: Node<'_>, body: Node<'_>, typed: &Typed<'_, '_>, out: &mut Output) {
    let Some((place, value)) = assigned(only(body), "=") else {
        return;
    };
    let [(name, _)] = &bound(pattern)[..] else { return };
    let Some((_, var)) = typed.locals().within(name.clone()).next() else {
        return;
    };
    let uses = |e: Node<'_>| typed.locals().within(e.range()).any(|(_, l)| l == var);
    if called(value).is_some() || uses(value) || eager(value, None, Some(typed)) != Some(true) {
        return;
    }
    // A slice has no `Clone`, so the pinned rule needs an array or a `Vec`.
    let sequence = |seq: Node<'_>, ty: Option<Ty>| {
        ty.is_some_and(|ty| {
            matches!(ty, Ty::Array(..) | Ty::Std("Vec", _)) && (typed.literals(seq) || typed.cloneable(&ty))
        })
    };
    let path = |e: Node<'_>| e.kind() == N::Path && names(e, var, typed);
    let filled = if let Some((start, end)) = op(source, "..").filter(|_| source.kind() == N::Range) {
        indexed(place)
            .filter(|(seq, i)| {
                src(start) == "0"
                    && path(*i)
                    && seq.kind() == N::Path
                    && method(end, "len").is_some_and(|r| r.kind() == N::Path && src(r) == src(*seq))
                    && sequence(*seq, typed.ty(*seq))
            })
            .map(|(seq, _)| seq)
    } else if prefix(place).is_some_and(|(o, v)| o == "*" && path(v)) {
        match borrowed(source) {
            Some(seq) if seq.kind() == N::Path => Some(seq).filter(|s| sequence(*s, typed.ty(*s))),
            _ => Some(source).filter(|s| match typed.ty(*s) {
                Some(Ty::Ref(true, inner)) => sequence(*s, Some(*inner)),
                _ => false,
            }),
        }
    } else {
        None
    };
    if let Some(seq) = filled {
        out.add("clippy::manual_slice_fill", "manually filling a slice", whole)
            .since(50)
            .replace(MACHINE, format!("{}.fill({});", src(seq), src(value)));
    }
}

// The iterator that a loop makes of its value, as the pinned `make_iterator_snippet` writes it.
pub(super) fn iterator(source: Node<'_>, typed: &Typed<'_, '_>) -> Option<String> {
    let enclosed = |n: Node<'_>| {
        if matches!(n.kind(), N::Binary | N::Range | N::Prefix) {
            format!("({})", src(n))
        } else {
            src(n).to_owned()
        }
    };
    if source.kind() == N::Range {
        return Some(enclosed(source));
    }
    match typed.ty(source)? {
        ty if ty.items().is_some() => Some(enclosed(source)),
        Ty::Ref(mutable, inner) => {
            let listed = matches!(
                *inner,
                Ty::Slice(_)
                    | Ty::Array(..)
                    | Ty::Std(
                        "Vec" | "VecDeque" | "HashMap" | "HashSet" | "BTreeMap" | "BTreeSet" | "Option" | "Result",
                        _
                    )
            );
            let caller = prefix(source).map_or(source, |(_, v)| v);
            listed.then(|| format!("{}.{}()", enclosed(caller), if mutable { "iter_mut" } else { "iter" }))
        }
        Ty::Slice(_) | Ty::Array(..) | Ty::Std(..) => Some(format!("{}.into_iter()", enclosed(source))),
        _ => None,
    }
}

fn counter(
    start: usize,
    label: &str,
    name: &str,
    (pattern, source): (Node<'_>, Node<'_>),
    (value, stated): (Node<'_>, Option<Node<'_>>),
    typed: &Typed<'_, '_>,
    out: &mut Output,
) {
    let literal = value.kind() == N::Literal && typed.value(value).is_some();
    let integer = |t: &Ty| matches!(t, Ty::Std(p, _) if INTEGERS.contains(p));
    if !literal && !typed.ty(value).as_ref().is_some_and(integer) {
        return;
    }
    let header = start..source.range().end;
    let hit = out.add(
        "clippy::explicit_counter_loop",
        format!("the variable `{name}` is used as a loop counter"),
        header,
    );
    let Some(items) = iterator(source, typed) else { return };
    let zero = typed.value(value) == Some(0) && literal;
    let own = stated.map(src).filter(|t| *t != "usize");
    let pat = src(pattern);
    if own.is_none() && zero {
        hit.replace(REVIEW, format!("{label}for ({name}, {pat}) in {items}.enumerate()"));
        return;
    }
    let bare_literal = literal && typed.ty(value).is_none();
    let from = match own.filter(|_| bare_literal) {
        Some(t) => format!("{}_{t}", src(value)),
        None => written(value).into_owned(),
    };
    if pat == "_"
        && let Some((start, end)) = op(source, "..")
        && src(start) == "0"
    {
        hit.replace(REVIEW, format!("{label}for {name} in ({from}..).take({})", src(end)));
        return;
    }
    hit.replace(REVIEW, format!("{label}for ({name}, {pat}) in ({from}..).zip({items})"));
}
