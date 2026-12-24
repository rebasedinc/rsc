//! The comparison of two expressions as the pinned `SpanlessEq` does it, on the source. Parentheses, whitespace and
//! comments inside an expression do not count. A comment between two statements counts. The parser limits the depth of
//! a tree, so the recursion has a bound.

use super::*;

/// The macros of the standard library with an expansion that the pinned comparison can read. Another macro can expand
/// to a closure or to a `static`, which equal nothing.
pub(super) const MACROS: [&str; 25] = [
    "assert",
    "assert_eq",
    "assert_ne",
    "cfg",
    "concat",
    "dbg",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "env",
    "eprint",
    "eprintln",
    "file",
    "format",
    "format_args",
    "matches",
    "module_path",
    "panic",
    "print",
    "println",
    "stringify",
    "unreachable",
    "vec",
    "write",
    "writeln",
];

/// Whether `n` calls a macro with an unknown expansion, which can hold a `return`.
pub(super) fn unread(n: Node<'_>) -> bool {
    let known = |m| MACROS.contains(&m) || matches!(m, "todo" | "unimplemented");
    n.kind() == N::Expression && child(n, N::TokenTree).is_some() && !called(n).is_some_and(known)
}

/// The macros of that list with an expansion that calls no function.
pub(super) const LITERALS: [&str; 6] = ["cfg", "concat", "env", "file", "module_path", "stringify"];

/// Whether both expressions have the same code.
pub(super) fn code(a: Node<'_>, b: Node<'_>) -> bool {
    matching(a, b, &|_, _| false)
}

/// Whether both expressions have the same code, where `equal` can join two parts that differ.
pub(super) fn matching(a: Node<'_>, b: Node<'_>, equal: &dyn Fn(Node<'_>, Node<'_>) -> bool) -> bool {
    same(a, b, equal) && a.descendants().all(comparable)
}

/// Whether both blocks of an `if` have the same code. The pinned `eq_block` also compares the comments before a single
/// `return`.
pub(super) fn blocks(a: Node<'_>, b: Node<'_>) -> bool {
    written(a, b, &|_, _| false) && a.descendants().all(comparable)
}

/// Whether both expressions have the same value and no effect, as the pinned `eq_expr_value` decides.
pub(super) fn value(a: Node<'_>, b: Node<'_>) -> bool {
    code(a, b) && !a.descendants().any(effect)
}

/// The same decision with the types of the function: two constant numbers can have different code, and the operands of
/// `a + b` can change places.
pub(super) fn typed(body: &super::body::Body<'_, '_, '_>, a: Node<'_>, b: Node<'_>) -> bool {
    matching(a, b, &|a, b| joined(body, a, b)) && !a.descendants().any(effect)
}

fn joined(body: &super::body::Body<'_, '_, '_>, a: Node<'_>, b: Node<'_>) -> bool {
    let typed = body.typed;
    let constant = |n| typed.evaluated(n, None).filter(|_| typed.fixed(n));
    if let (Some(x), Some(y)) = (typed.number(a), typed.number(b))
        && (x == y || x.starts_with('{') || y.starts_with('{'))
        && let Some(value) = constant(a)
    {
        return constant(b) == Some(value);
    }
    let equal = |a, b| same(a, b, &|a, b| joined(body, a, b));
    match (binary(unwrapped(a)), binary(unwrapped(b))) {
        (Some([v, o, w]), Some([x, p, y])) => {
            src(o) == src(p)
                && matches!(src(o), "+" | "*" | "&&" | "||" | "&" | "|" | "^")
                && (typed.number(v).is_some() || matches!(typed.ty(v), Some(rsc_analysis::Ty::Std("bool", _))))
                && equal(v, y)
                && equal(w, x)
        }
        _ => false,
    }
}

// `todo!`, `unimplemented!`, a closure, an `async` block, a type with a trait object or a function pointer, the
// definition of a type and a function that uses its parameters equal nothing.
fn comparable(n: Node<'_>) -> bool {
    match n.kind() {
        N::Expression => {
            !word(n, "|") && !word(n, "async") && (!word(n, "!") || called(n).is_some_and(|m| MACROS.contains(&m)))
        }
        N::Type => !n
            .tokens()
            .next()
            .is_some_and(|(_, r)| matches!(slice(n, r), "dyn" | "fn" | "unsafe" | "extern" | "impl" | "for" | "!")),
        N::Item if word(n, "fn") => {
            let used = |(name, p): (Span, Node<'_>)| occurrences(n, slice(p, name)).nth(1).is_some();
            !nodes(n, N::Pattern)
                .take_while(|p| child(n, N::Block).is_none_or(|b| p.range().end <= b.range().start))
                .flat_map(bound)
                .any(used)
        }
        N::Item => ["const", "static", "type", "use", "mod"].iter().any(|w| word(n, w)),
        _ => true,
    }
}

// A call, `?`, `.await`, an assignment, the range `a..=b` and a `for` loop call a function or change a place.
fn effect(n: Node<'_>) -> bool {
    match n.kind() {
        N::Postfix => src(n).ends_with([')', '?']) || word(n, "await"),
        N::Binary => binary(n).is_some_and(|[_, o, _]| assigns(o)),
        N::Range => src(n).contains("..="),
        N::Expression => word(n, "for") || word(n, "!") && called(n).is_none_or(|m| !LITERALS.contains(&m)),
        _ => false,
    }
}

/// `=` or a compound assignment.
pub(super) fn assigns(operator: Node<'_>) -> bool {
    src(operator)
        .strip_suffix('=')
        .is_some_and(|o| !matches!(o, "=" | "!" | "<" | ">"))
}

fn same(a: Node<'_>, b: Node<'_>, equal: &dyn Fn(Node<'_>, Node<'_>) -> bool) -> bool {
    alike(a, b, equal) || equal(a, b)
}

// The `return` in a block of its own. The pinned `eq_expr` ignores such a block.
fn reduced(n: Node<'_>) -> Node<'_> {
    let n = unwrapped(n);
    let statement = one(n).filter(|s| n.kind() == N::Block && s.kind() == N::Statement && !word(*s, "let"));
    let jump = statement.and_then(one).map(unwrapped);
    jump.filter(|v| v.kind() == N::Expression && word(*v, "return"))
        .unwrap_or(n)
}

fn alike(a: Node<'_>, b: Node<'_>, equal: &dyn Fn(Node<'_>, Node<'_>) -> bool) -> bool {
    written(reduced(a), reduced(b), equal)
}

fn written(a: Node<'_>, b: Node<'_>, equal: &dyn Fn(Node<'_>, Node<'_>) -> bool) -> bool {
    let same = |a: Node<'_>, b: Node<'_>| same(a, b, equal);
    if a.kind() != b.kind() {
        return false;
    }
    if let (Some([v, o, w]), Some([x, p, y])) = (binary(a), binary(b)) {
        // A comparison can also stand in the other direction.
        let turned = match src(o) {
            "<" => ">",
            ">" => "<",
            "<=" => ">=",
            ">=" => "<=",
            equality @ ("==" | "!=") => equality,
            _ => "",
        };
        return src(o) == src(p) && same(v, x) && same(w, y) || src(p) == turned && same(v, y) && same(w, x);
    }
    // A comment counts only between two statements.
    fn parts<'a>(n: Node<'a>, block: bool) -> impl Iterator<Item = Element<'a>> {
        n.children().filter(move |c| match c {
            Element::Token(Kind::LineComment(_) | Kind::BlockComment(_), _) => block,
            Element::Token(kind, _) => *kind != Kind::Whitespace,
            Element::Node(_) => true,
        })
    }
    let block = a.kind() == N::Block;
    let mut right = parts(b, block);
    for x in parts(a, block) {
        let equal = match (x, right.next()) {
            (Element::Node(x), Some(Element::Node(y))) => same(x, y),
            (Element::Token(_, x), Some(Element::Token(_, y))) => slice(a, x) == slice(b, y),
            _ => false,
        };
        if !equal {
            return false;
        }
    }
    right.next().is_none()
}

/// The conditions and the blocks of an `if` chain. A final `else` adds a block without a condition.
pub(super) fn chain(n: Node<'_>) -> (Vec<Node<'_>>, Vec<Node<'_>>) {
    let (mut tests, mut blocks) = (Vec::new(), Vec::new());
    let mut at = Some(n);
    while let Some(next) = at {
        let Some((test, yes, no)) = branches(next) else {
            blocks.push(next);
            break;
        };
        tests.push(test);
        blocks.push(yes);
        at = no;
    }
    (tests, blocks)
}

/// The groups of two or more equal expressions, in the order of their first members.
pub(super) fn groups<T: Copy>(all: &[T], same: impl Fn(T, T) -> bool) -> Vec<Vec<T>> {
    let mut groups: Vec<Vec<T>> = Vec::new();
    for n in all {
        match groups.iter_mut().find(|g| g.first().is_some_and(|v| same(*n, *v))) {
            Some(group) => group.push(*n),
            None => groups.push(vec![*n]),
        }
    }
    groups.retain(|g| g.len() > 1);
    groups
}
