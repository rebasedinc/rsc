use super::*;

pub(super) const ROWS: &[Row] = &[
    Row("almost_swapped manual_swap", Check::Node(&[Form::Fn], swaps)),
    Row("temporary_assignment", Check::Node(&[Form::Binary], assignment)),
    Row(
        "redundant_type_annotations semicolon_inside_block semicolon_outside_block",
        Check::Node(&[Form::Statement], statement),
    ),
    Row("semicolon_if_nothing_returned", Check::Body(&[Form::Block], unfinished)),
    Row("unnecessary_semicolon", Check::Body(&[Form::Statement], semicolon)),
    Row("redundant_closure", Check::Node(&[Form::Call, Form::Method], closures)),
    Row(
        "redundant_closure redundant_closure_for_method_calls",
        Check::Node(&[Form::Method], mapped),
    ),
    Row("redundant_closure_call", Check::Node(&[Form::Call], called_closure)),
    Row(
        "multi_assignments",
        Check::Node(&[Form::Binary], |_, n, out| {
            if op(n, "=").is_some_and(|(_, value)| op(unwrapped(value), "=").is_some()) {
                out.add(
                    "clippy::multi_assignments",
                    "assignments don't nest intuitively",
                    n.range(),
                );
            }
        }),
    ),
    Row(
        "double_parens",
        Check::Node(&[Form::Aggregate, Form::Call], parentheses),
    ),
    Row("needless_continue", Check::Node(&[Form::Statement], repeated)),
    Row("needless_parens_on_range_literals", Check::Node(&[Form::Range], bounds)),
];

fn swaps<'a>(_: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let statements: Vec<_> = child(f, N::Block).into_iter().flat_map(|b| b.child_nodes()).collect();
    let assign = |s| one(s).and_then(|n| op(n, "="));
    for p in statements.windows(3) {
        if let (Some((tmp, v)), Some((a, b)), Some((x, y))) = (binding(p[0]), assign(p[1]), assign(p[2]))
            && src(v) == src(a)
            && src(b) == src(x)
            && src(tmp) == src(y)
            && a.kind() == N::Path
            && b.kind() == N::Path
        {
            let (a, b) = (src(a), src(b));
            out.add(
                "clippy::manual_swap",
                format!("this looks like you are swapping `{a}` and `{b}` manually"),
                p[0].range().start..p[2].range().end,
            )
            .replace(MACHINE, format!("std::mem::swap(&mut {a}, &mut {b});"));
        }
    }
    for p in statements.windows(2) {
        if let (Some((a, b)), Some((x, y))) = (assign(p[0]), assign(p[1]))
            && src(a) == src(y)
            && src(b) == src(x)
            && src(a) != src(b)
        {
            out.add(
                "clippy::almost_swapped",
                format!("this looks like you are trying to swap `{}` and `{}`", src(a), src(b)),
                p[0].range().start..y.range().end,
            );
        }
    }
}

// `((x))` and `f((x))`. A nested group gives its own finding, so the call around it gives none.
fn parentheses<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let holds = |outer: Span, inner: Span| {
        let (open, close) = (outer.start..inner.start, inner.end..outer.end);
        slice(n, open).trim() == "(" && slice(n, close).trim() == ")"
    };
    let call = form(n) == Form::Call;
    let group = if call {
        let value = first(n).zip(arg(n));
        let value = value.filter(|(f, v)| holds(f.range().end..n.range().end, v.range()));
        let Some((_, value)) = value else { return };
        value
    } else {
        n
    };
    let inner = bare(group);
    let nested = inner.kind() == N::Aggregate && src(inner).starts_with('(');
    let plain = holds(group.range(), inner.range());
    if inner.range() == group.range() || nested == call || !plain && !call {
        return;
    }
    let hit = out.add("clippy::double_parens", "unnecessary parentheses", group.range());
    if plain {
        hit.replace(MACHINE, src(inner).to_owned());
    }
}

fn assignment<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if temporary(n) {
        out.add("clippy::temporary_assignment", "assignment to temporary", n.range());
    }
}

// A statement in the outermost block of a function.
fn statement<'a>(cx: &Cx<'a>, s: Node<'a>, out: &mut Output) {
    let Some((_, block)) = cx.owner(s) else { return };
    if let Some((_, v)) = binding(s)
        && let Some(t) = child(s, N::Type)
        && v.kind() == N::Literal
        && src(v).ends_with(src(t))
    {
        out.add(
            "clippy::redundant_type_annotations",
            "redundant type annotation",
            s.range(),
        );
    }
    let Some(v) = one(s) else { return };
    let closed = src(s).ends_with(';');
    if v.kind() == N::Block
        && let Some(inner) = one(v)
    {
        let last = block.child_nodes().last().is_some_and(|l| l.range() == s.range());
        if closed && !src(inner).ends_with(';') {
            out.add(
                "clippy::semicolon_inside_block",
                "consider moving the `;` inside the block for consistent formatting",
                s.range(),
            )
            .parts(
                MACHINE,
                vec![
                    (v.range().end..s.range().end, String::new()),
                    (end_of(inner), ";".into()),
                ],
            );
        } else if !last && src(inner).ends_with(';') && !closed {
            out.add(
                "clippy::semicolon_outside_block",
                "consider moving the `;` outside the block for consistent formatting",
                v.range(),
            )
            .parts(
                MACHINE,
                vec![
                    (inner.range().end - 1..inner.range().end, String::new()),
                    (end_of(v), ";".into()),
                ],
            );
        }
    }
}

/// A block of more than one line that gives `()` from an expression without a semicolon.
fn unfinished<'a>(body: &Body<'a>, block: Node<'a>, out: &mut Output) {
    let Some(value) = result(block).filter(|v| src(block).contains('\n') && !src(*v).ends_with('}')) else {
        return;
    };
    if body.typed.ty(value) == Some(rsc_analysis::Ty::Tuple(Vec::new())) {
        out.add(
            "clippy::semicolon_if_nothing_returned",
            "consider adding a `;` to the last statement for consistent formatting",
            value.range(),
        )
        .replace(MACHINE, format!("{};", src(value)));
    }
}

fn mapped<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some(r) = method(n, "map")
        && let Some(fun) = arg(n)
        && let Some((x, body)) = src(fun).strip_prefix('|').and_then(|v| v.split_once('|'))
    {
        if let Some(path) = body.strip_suffix(&format!("({x})"))
            && body.starts_with("u64::")
        {
            out.add("clippy::redundant_closure", "redundant closure", fun.range())
                .replace(MACHINE, path.to_owned());
        } else if body == format!("{x}.count_ones()") && cx.inner.is_some_and(|f| ty(f, src(r)) == Some("Option<u32>"))
        {
            out.add(
                "clippy::redundant_closure_for_method_calls",
                "redundant closure",
                fun.range(),
            )
            .replace(MACHINE, "u32::count_ones");
        }
    }
}

fn called_closure<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if src(n).starts_with("(|") && arg(n).is_some() && token(n, "?").is_none() && token(n, "return").is_none() {
        out.add(
            "clippy::redundant_closure_call",
            "try not to call a closure in the expression where it is declared",
            n.range(),
        );
    }
}

fn repeated<'a>(cx: &Cx<'a>, s: Node<'a>, out: &mut Output) {
    if src(s).starts_with("for ") && src(s).ends_with("{continue;} }") && cx.owner(s).is_some() {
        for n in nodes(s, N::Expression).filter(|n| src(*n) == "continue") {
            out.add(
                "clippy::needless_continue",
                "this `continue` expression is redundant",
                n.range(),
            );
        }
    }
}

fn bounds<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    for a in n.child_nodes().filter(|a| a.kind() == N::Aggregate) {
        if let Some(x) = one(a).filter(|x| integer(*x).is_some()) {
            out.add(
                "clippy::needless_parens_on_range_literals",
                "needless parenthesis on range literals can be removed",
                a.range(),
            )
            .replace(MACHINE, src(x).to_owned());
        }
    }
}

// The pinned `temporary_assignment`: an assignment to a part of a tuple or of a struct literal. A field that the literal
// does not write can belong to the target of its `Deref`, which outlives the assignment.
fn temporary(n: Node<'_>) -> bool {
    let Some((target, _)) = op(n, "=") else { return false };
    let (mut at, mut field) = (unwrapped(target), None);
    // Each step enters a child, so the depth of the tree bounds the loop.
    while at.kind() == N::Postfix
        && let Some(value) = first(at)
    {
        let dot = arg(at).filter(|o| src(*o) == "." && !word(at, "await"));
        if dot.is_none() && !word(at, "[") {
            return false;
        }
        field = dot.map(|o| slice(at, o.range().end..at.range().end).trim());
        at = unwrapped(value);
    }
    let Some(field) = field.filter(|_| at.kind() == N::Aggregate) else {
        return false;
    };
    word(at, "(") || word(at, "{") && word(at, field)
}

// The pinned `redundant_closure` where the syntax decides it: `|| vec![]` as an argument of a call, and a closure that
// passes its parameters in order to `Some`, `Ok`, `Err` or a local tuple constructor. The driver needs no adjustment
// of an argument and no late-bound lifetime in the closure input. So the second form must be an argument of a standard
// adapter, and its fields must take no coercion. The driver skips a callee whose generic arguments hold a type
// parameter, so a generic constructor stays silent in an item that declares one (git2, probe closures95).
fn closures<'a>(cx: &Cx<'a>, call: Node<'a>, out: &mut Output) {
    const ADAPTERS: &[&str] = &[
        "map",
        "and_then",
        "map_err",
        "or_else",
        "map_or",
        "map_or_else",
        "unwrap_or_else",
        "filter_map",
        "flat_map",
        "map_while",
        "find_map",
    ];
    let receiver = call.method_receiver().map(|r| r.range());
    let adapter = method_name(call).is_some_and(|m| ADAPTERS.contains(&m));
    for c in call.child_nodes().filter(|c| Some(c.range()) != receiver) {
        let head = c.tokens().next().map(|(_, r)| slice(c, r));
        if c.kind() != N::Expression || !matches!(head, Some("|" | "move")) {
            continue;
        }
        let Some(body) = c.child_nodes().last().filter(|b| b.kind() != N::Parameter) else {
            continue;
        };
        let names: Vec<_> = params(c)
            .map(|p| (p.single_token() == Some(Kind::Ident)).then(|| src(p)))
            .collect();
        let replacement = if names.is_empty() {
            if called(body) != Some("vec") || child(body, N::TokenTree).is_none_or(|t| src(t).len() != 2) {
                continue;
            }
            // The driver names the crate of `Vec`, which a `cfg_attr` on the crate root can choose.
            match cx.krate.no_std {
                Some(true) => "alloc::vec::Vec::new",
                Some(false) => "std::vec::Vec::new",
                None => continue,
            }
        } else {
            let mut parts = body.child_nodes();
            let (Some(callee), args) = (parts.next(), parts.collect::<Vec<_>>()) else {
                continue;
            };
            let passed = args.len() == names.len()
                && args
                    .iter()
                    .zip(&names)
                    .all(|(a, n)| a.single_token() == Some(Kind::Ident) && Some(src(*a)) == *n);
            if !adapter || !passed || form(body) != Form::Call {
                continue;
            }
            let path = src(callee);
            let generic = if matches!(path, "Some" | "Ok" | "Err") {
                Some(true)
            } else {
                constructor(cx.root, path, args.len())
            };
            let in_generic = || {
                cx.parents(c).any(|a| {
                    a.kind() == N::Item
                        && (word(a, "trait") || parameters(a) || params(a).any(|p| src(p).contains("impl ")))
                })
            };
            if generic.is_none_or(|generic| generic && in_generic()) {
                continue;
            }
            path
        };
        out.add("clippy::redundant_closure", "redundant closure", c.range())
            .replace(MACHINE, replacement.to_owned());
    }
}

// The pinned `unnecessary_semicolon`: a semicolon after an `if` or a `match` that gives the unit value.
fn semicolon<'a>(body: &Body<'a>, s: Node<'a>, out: &mut Output) {
    let unit = |n| matches!(body.typed.ty(n), Some(rsc_analysis::Ty::Tuple(parts)) if parts.is_empty());
    let value = s.child_nodes().find(|c| c.kind() != N::Attribute);
    let Some(v) = value.filter(|v| matches!(form(*v), Form::If | Form::Match) && word(s, ";") && unit(*v)) else {
        return;
    };
    // Without the semicolon, the attribute of a statement would stand on an expression.
    if child(s, N::Attribute).is_some() && !body.krate.facts.feature("stmt_expr_attributes") {
        return;
    }
    // Without the semicolon, the last statement is the value of the block. A temporary value of it can then live longer
    // before Rust 2024, and the type of a block that never ends changes.
    let block = body.parents(s).next();
    if let Some(block) = block.filter(|b| b.child_nodes().last().is_some_and(|l| l.range() == s.range()))
        && (v.edition() < rsc_syntax::Edition::E2024
            && temporaries::kept(body.typed, v, temporaries::Kept::Borrowed) != Some(false)
            || !unit(block))
    {
        return;
    }
    out.add(
        "clippy::unnecessary_semicolon",
        "unnecessary semicolon",
        v.range().end..s.range().end,
    )
    .replace(MACHINE, "");
}

// Whether an item declares a type parameter.
fn parameters(item: Node<'_>) -> bool {
    child(item, N::Generics).is_some_and(|g| child(g, N::TypeParameter).is_some())
}

// A local tuple struct or tuple variant with `count` fields that take no coercion: each field type is a path without
// generic arguments, and no local type alias has its name. The answer tells whether its type declares a parameter.
fn constructor(root: Node<'_>, path: &str, count: usize) -> Option<bool> {
    let items: Vec<_> = nodes(root, N::Item).collect();
    let find = |keyword: &str, key: &str| {
        items
            .iter()
            .copied()
            .find(|i| word(*i, keyword) && name(*i) == Some(key))
    };
    let (item, owner) = match path.split_once("::") {
        None => find("struct", path).map(|s| (s, s))?,
        Some((owner, variant)) => {
            let e = find("enum", owner)?;
            (e, fields(e).find(|v| name(*v) == Some(variant))?)
        }
    };
    let plain = |t: &str| {
        t.chars().all(|c| c.is_alphanumeric() || c == '_' || c == ':')
            && !items
                .iter()
                .any(|i| word(*i, "type") && name(*i) == t.rsplit("::").next())
    };
    let types: Vec<_> = fields(owner)
        .map(|f| child(f, N::Type).filter(|_| name(f).is_none()).map(src))
        .collect();
    (types.len() == count && types.iter().all(|t| t.is_some_and(plain))).then(|| parameters(item))
}
