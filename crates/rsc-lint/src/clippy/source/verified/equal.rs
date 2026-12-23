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

/// Whether both expressions have the same value and no effect, as the pinned `eq_expr_value` decides.
pub(super) fn value(a: Node<'_>, b: Node<'_>) -> bool {
    code(a, b) && !a.descendants().any(effect)
}

// `todo!`, `unimplemented!`, a closure, an `async` block, a type with a trait object or a function pointer and the
// definition of a type equal nothing.
fn comparable(n: Node<'_>) -> bool {
    match n.kind() {
        N::Expression => {
            !word(n, "|") && !word(n, "async") && (!word(n, "!") || called(n).is_some_and(|m| MACROS.contains(&m)))
        }
        N::Type => !n
            .tokens()
            .next()
            .is_some_and(|(_, r)| matches!(slice(n, r), "dyn" | "fn" | "unsafe" | "extern" | "impl" | "for" | "!")),
        N::Item => ["fn", "const", "static", "type", "use", "mod"]
            .iter()
            .any(|w| word(n, w)),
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

fn alike(a: Node<'_>, b: Node<'_>, equal: &dyn Fn(Node<'_>, Node<'_>) -> bool) -> bool {
    let (a, b) = (bare(a), bare(b));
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
pub(super) fn groups<'a>(all: &[Node<'a>], same: impl Fn(Node<'a>, Node<'a>) -> bool) -> Vec<Vec<Node<'a>>> {
    let mut groups: Vec<Vec<Node<'a>>> = Vec::new();
    for n in all {
        match groups.iter_mut().find(|g| g.first().is_some_and(|v| same(*n, *v))) {
            Some(group) => group.push(*n),
            None => groups.push(vec![*n]),
        }
    }
    groups.retain(|g| g.len() > 1);
    groups
}
