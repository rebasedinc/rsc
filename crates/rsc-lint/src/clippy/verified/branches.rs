use super::*;

pub(super) const ROWS: &[Row] = &[
    Row(
        "ignored_unit_patterns manual_let_else",
        Check::Node(&[Form::Statement], statement),
    ),
    Row(
        "pattern_type_mismatch",
        Check::Node(&[Form::Match], |_, n, out| {
            if src(n).starts_with("match &")
                && let Some(p) = nodes(n, N::Pattern).next()
                && src(p).starts_with("Some(")
            {
                out.add(
                    "clippy::pattern_type_mismatch",
                    "type of pattern does not match the expression type",
                    p.range(),
                );
            }
        }),
    ),
    Row(
        "block_scrutinee branches_sharing_code equatable_if_let redundant_else same_functions_in_if_condition",
        Check::Node(&[Form::If], condition),
    ),
    Row(
        "else_if_without_else needless_else",
        Check::Node(&[Form::If], alternative),
    ),
    Row("blocks_in_conditions", Check::Body(&[Form::If, Form::Match], braces)),
    Row(
        "manual_range_patterns needless_borrow needless_borrowed_reference ref_binding_to_reference ref_patterns \
         rest_pattern_accessible_field unnecessary_rest_pattern",
        Check::Node(&[Form::Pattern, Form::PatternField], pattern),
    ),
    Row("useless_let_if_seq", Check::Node(&[Form::Block], initialized)),
];

fn statement<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some((pat, v)) = binding(n) else { return };
    let ty = |v: Node<'_>| cx.inner.and_then(|f| ty(f, src(v)));
    if src(pat) == "_" && ty(v) == Some("()") {
        out.add(
            "clippy::ignored_unit_patterns",
            "matching over `()` is more explicit",
            pat.range(),
        )
        .replace(MACHINE, "()");
    }
    if let Some((input, bound, body)) = option_match(v, "return") {
        let hit = out.add(
            "clippy::manual_let_else",
            "this could be rewritten as `let...else`",
            n.range(),
        );
        if identifier(pat)
            && body.text() == bound.text()
            && child(n, N::Type).is_none()
            && nodes(n, N::Attribute).next().is_none()
            && ty(input).is_some_and(|t| t.starts_with("Option<"))
        {
            hit.replace(
                PLACEHOLDERS,
                format!("let Some({}) = {} else {{ return }};", src(pat), src(input)),
            );
        }
    }
}

// A local with a number that the next `if` can replace.
fn initialized<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let mut s = n.child_nodes();
    if let (Some(a), Some(b)) = (s.next(), s.next())
        && let Some((pat, v)) = binding(a)
        && integer(v).is_some()
        && let Some(key) = src(pat).strip_prefix("mut ")
        && let Some((test, body, None)) = one(b).and_then(branches)
        && let Some((l, r)) = inner(body).and_then(|v| op(v, "="))
        && src(l) == key
        && integer(r).is_some()
    {
        let hit = out.add(
            "clippy::useless_let_if_seq",
            "`if _ { .. } else { .. }` is an expression",
            a.range().start..b.range().end,
        );
        if cx.inner.and_then(|f| ty(f, src(test))) == Some("bool")
            && src(test) != key
            && child(a, N::Type).is_none()
            && child(a, N::Attribute).is_none()
            && child(b, N::Attribute).is_none()
            && s.next().is_some_and(|tail| src(tail) == key)
            && s.next().is_none()
        {
            hit.replace(
                REVIEW,
                format!("let {key} = if {} {{ {} }} else {{ {} }};", src(test), src(r), src(v)),
            );
        }
    }
}

fn alternative<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some((_, then, Some(next))) = branches(n) else {
        return;
    };
    if let Some((_, _, None)) = branches(next) {
        out.add(
            "clippy::else_if_without_else",
            "`if` expression with an `else if`, but without a final `else`",
            next.range(),
        );
    }
    let text = slice(n, then.range().end..next.range().end);
    if next.kind() == N::Block && first(next).is_none() && text.split_whitespace().collect::<String>() == "else{}" {
        let end = next.range().end;
        out.add(
            "clippy::needless_else",
            "this `else` branch is empty",
            end - text.trim_start().len()..end,
        )
        .replace(MACHINE, "");
    }
}

// The pinned `blocks_in_conditions`: a plain block as the condition of an `if` or as the scrutinee of a `match`.
fn braces<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    const RULE: &str = "clippy::blocks_in_conditions";
    let (word, place, test) = if let Some((test, ..)) = branches(n) {
        ("if", "an `if` condition", test)
    } else if let Some(value) = first(n).filter(|v| word(n, "match") && v.range().start > n.range().start) {
        ("match", "a `match` scrutinee", value)
    } else {
        return;
    };
    let block = bare(test);
    if block.kind() != N::Block {
        return;
    }
    let parts: Vec<_> = block.child_nodes().filter(|c| c.kind() != N::Attribute).collect();
    let value = |s: &Node<'_>| {
        s.child_nodes()
            .find(|c| c.kind() != N::Attribute)
            .is_some_and(|v| called(v).is_some())
    };
    let end = parts
        .last()
        .filter(|s| s.kind() == N::Statement && !super::word(**s, ";") && !super::word(**s, "let"));
    match (parts.as_slice(), end) {
        ([s], Some(_)) => {
            let Some(v) = one(*s).filter(|v| called(*v).is_none()) else {
                return;
            };
            // Without the block, a value such as a guard lives until the end of the `if`.
            if !leaves(v) && temporaries::kept(body.typed, v, temporaries::Kept::Droppable) == Some(false) {
                out.add(RULE, "omit braces around single expression condition", test.range())
                    .replace(MACHINE, options::reindent(src(v), indent(n).len()));
            }
        }
        ([start, ..], end) if !value(end.unwrap_or(start)) => {
            let span = n.range().start..test.range().end;
            let hit = out.add(
                RULE,
                format!(
                    "in {place}, avoid complex blocks or closures with blocks; instead, move the block or closure \
                     higher and bind it with a `let`"
                ),
                span,
            );
            // A new `let` can stand before a statement only.
            let statement = |p: Node<'_>| p.kind() == N::Statement && !super::word(p, "let");
            if body.parents(n).next().is_some_and(statement) {
                let block = options::reindent(src(block), indent(n).len());
                hit.replace(MACHINE, format!("let res = {block}; {word} res"));
            }
        }
        _ => {}
    }
}

// Whether an expression can return from its function, outside its closures.
fn leaves(e: Node<'_>) -> bool {
    e.descendants().any(|n| match n.kind() {
        N::Expression => word(n, "return") && !nodes(e, N::Expression).any(|c| closure(c) && contains(c, n)),
        N::TokenTree => opaque(n) && word(n, "return"),
        _ => false,
    })
}

fn contains(outer: Node<'_>, n: Node<'_>) -> bool {
    outer.range().start <= n.range().start && n.range().end <= outer.range().end
}

fn condition<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(c) = child(n, N::Condition).and_then(one) else {
        return;
    };
    // An `unsafe` or `const` block wraps its block in another node. The driver skips both.
    if c.kind() == N::Let
        && n.edition() == rsc_syntax::Edition::E2021
        && let Some(b) = child(c, N::Block)
        && let Some(v) = inner(b)
    {
        let hit = out.add(
            "clippy::block_scrutinee",
            "this scrutinee is wrapped in a block",
            b.range(),
        );
        // A direct call without arguments has no argument temporaries to extend.
        if v.kind() == N::Postfix
            && one(v).is_some_and(identifier)
            && src(v).ends_with(')')
            && first(b).is_some_and(|s| !word(s, ";"))
        {
            hit.replace(REVIEW, src(v).to_owned());
        }
    }
    if let Some(p) = child(c, N::Pattern)
        && integer(p).is_some()
        && let Some(rhs) = arg(c)
    {
        out.add(
            "clippy::equatable_if_let",
            "this pattern matching can be expressed using equality",
            c.range(),
        )
        .replace(MACHINE, format!("{} == {}", src(rhs), src(p)));
    }
    if let Some((test, then, Some(other))) = branches(n) {
        let head = cx.chained(n).is_none();
        // Clippy checks a whole `if` chain from its first `if`. `ifs_same_cond` reports equal values.
        if head {
            let (tests, _) = equal::chain(n);
            for group in equal::groups(&tests, |a, b| !equal::value(a, b) && equal::code(a, b)) {
                let Some(first) = group.first() else { continue };
                out.add(
                    "clippy::same_functions_in_if_condition",
                    "these `if` branches have the same function call",
                    first.range(),
                );
            }
        }
        // A shared statement must not change a local of the condition (arrow).
        if head
            && let (Some(a), Some(b)) = (first(then), first(other))
            && src(a) == src(b)
            && !changes(a, test)
        {
            let hit = out.add(
                "clippy::branches_sharing_code",
                "all if blocks contain the same code at the start",
                n.range().start..a.range().end,
            );
            // Only move a complete call across a pure comparison in a standalone statement.
            if let Some((x, limit)) = op(test, ">")
                && cx.inner.and_then(|f| ty(f, src(x))).is_some_and(integer_type)
                && limit.kind() == N::Literal
                && let Some(call) = one(a)
                && word(a, ";")
                && arg(call).is_some_and(|v| v.kind() == N::Literal && passes(call, v))
                && cx.parents(n).next().and_then(|s| cx.owner(s)).is_some()
            {
                let prefix = slice(n, n.range().start..a.range().start);
                hit.parts(
                    REVIEW,
                    vec![
                        (
                            n.range().start..a.range().end,
                            format!("{}\n{}{prefix}", src(a), indent(n)),
                        ),
                        (b.range(), String::new()),
                    ],
                );
            }
        } else if src(then) == "{return;}"
            && other.kind() == N::Block
            && let Some(r) = token(n, "else")
            && let Some(body) = src(other).strip_prefix('{').and_then(|s| s.strip_suffix('}'))
        {
            out.add("clippy::redundant_else", "redundant else block", r.start..n.range().end)
                .replace(MACHINE, body.to_owned());
        }
    }
}
fn pattern<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let s = src(n);
    // An or-pattern needs one binding mode in each alternative.
    let alternative = || {
        let around = cx
            .parents(n)
            .take_while(|p| matches!(p.kind(), N::Pattern | N::PatternField));
        std::iter::once(n).chain(around).filter(|p| word(*p, "|")).last()
    };
    if s.starts_with("ref") && word(n, "ref") && !word(n, "mut") {
        out.add("clippy::ref_patterns", "usage of ref pattern", n.range());
        if !word(n, "@")
            && let Some((rule, parts)) = referenced(cx, n, alternative())
        {
            out.add(rule, "this pattern creates a reference to a reference", n.range())
                .parts(MACHINE, parts);
        }
    }
    if n.kind() == N::PatternField {
        return;
    }
    if s.starts_with('&')
        && !s.starts_with("&mut")
        && let Some(inner) = one(n)
        && alternative().is_none()
    {
        borrowed(n, inner, out);
    }
    if s.contains('|')
        && let Some(nums) = s
            .split('|')
            .map(|s| s.trim().parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()
        && nums.len() >= 3
        && nums.windows(2).all(|p| p[0].checked_add(1) == Some(p[1]))
    {
        out.add(
            "clippy::manual_range_patterns",
            "this OR pattern can be rewritten using a range",
            n.range(),
        )
        .replace(MACHINE, format!("{}..={}", nums[0], nums[nums.len() - 1]));
    }
    if let Some((key, rest)) = s.split_once('{')
        && rest.ends_with("..}")
        && let Some(def) = items(cx.root).find(|d| name(*d) == Some(key))
        && let Some(r) = sub(n, "..")
    {
        let missing = fields(def)
            .filter_map(name)
            .filter(|k| token(n, k).is_none())
            .collect::<Vec<_>>();
        if missing.is_empty() {
            out.add(
                "clippy::unnecessary_rest_pattern",
                "unnecessary rest pattern (`..`)",
                n.range(),
            )
            .edit(r, MACHINE, "");
        } else {
            out.add(
                "clippy::rest_pattern_accessible_field",
                "struct destructuring with rest (`..`)",
                n.range(),
            )
            .edit(
                r,
                MACHINE,
                missing.iter().map(|v| format!("{v}: _")).collect::<Vec<_>>().join(", "),
            );
        }
    }
}

// An unused binding and one hidden by a later local have no use from which to infer the type.
fn referenced(
    cx: &Cx<'_>,
    pat: Node<'_>,
    alternatives: Option<Node<'_>>,
) -> Option<(&'static str, Vec<(Span, String)>)> {
    use rsc_analysis::Ty;

    let typed = cx.typed(cx.inner?)?;
    let locals = typed.locals();
    let name = bound_name(pat)?;
    let mut uses = locals.names(locals.at(name.start)?);
    if uses.next()? != name || !typed.types().binds(cx.file, name.start) {
        return None;
    }
    let spelling = slice(pat, name.clone());
    let Ty::Ref(false, inner) = typed.place(name.start, spelling, &[])? else {
        return None;
    };
    if !matches!(*inner, Ty::Ref(false, _)) {
        return None;
    }
    const BORROW: &str = "clippy::ref_binding_to_reference";
    let warning = || Some((BORROW, Vec::new()));
    let mut rule = "clippy::needless_borrow";
    let mut parts = vec![(pat.range(), spelling.into())];
    if let Some(group) = alternatives {
        // Only the first declaration has uses. Each branch must lose the same borrow in one edit.
        for (at, local) in locals.within(group.range()) {
            if at == name || locals.get(local)?.name != at || symbol(slice(group, at.clone())) != symbol(spelling) {
                continue;
            }
            let other = cx.holding(&at)?;
            if at.start < name.start
                || !word(other, "ref")
                || word(other, "mut")
                || word(other, "@")
                || bound_name(other)? != at
            {
                return None;
            }
            parts.push((other.range(), slice(other, at).into()));
        }
    }
    for at in uses {
        let path = cx.holding(&at)?;
        if path.kind() == N::Aggregate && word(path, "{") {
            // The aggregate contains a shorthand field. It needs a name.
            return warning();
        }
        if path.kind() != N::Path || path.range() != at {
            let call = cx.parents(path).find(|p| called(*p).is_some())?;
            if format::captures(cx, call, at)? {
                return warning();
            }
            continue;
        }
        if cx.parents(path).any(|p| matches!(p.kind(), N::TokenTree | N::Argument)) {
            // A new ampersand can select a different macro arm, even for an expression capture.
            return (typed.types().declared(cx.file, path) == Some(name.start)).then_some((BORROW, Vec::new()));
        }
        if typed.dereferences(path).is_some_and(|(count, _)| count >= 2) {
            continue;
        }
        let value = cx.enclosed(path);
        let parent = cx.parents(value).next()?;
        if parent.kind() == N::Prefix && child(parent, N::Operator).is_some_and(|op| src(op) == "*") {
            parts.push((cx.span(parent), src(value).into()));
        } else if let Some((target, init)) = binding(parent)
            && init.range() == value.range()
        {
            // A borrow of the new binding cannot satisfy an explicit lifetime or escape into another use.
            let unused = src(target) == "_"
                || identifier(target) && locals.names(locals.at(target.range().start)?).nth(1).is_none();
            let local = child(parent, N::Type).is_none_or(|ty| {
                word(ty, "&")
                    && child(ty, N::Type).is_some_and(|t| word(t, "&"))
                    && !ty
                        .tokens()
                        .any(|(k, _)| matches!(k, Kind::Lifetime | Kind::RawLifetime))
            });
            if !unused || !local {
                return warning();
            }
            rule = BORROW;
            parts.push((value.range(), format!("&{}", src(value))));
        } else if parent.kind() == N::Statement && !word(parent, ";") && typed.ty(path)? == typed.result() {
            return warning();
        } else {
            return None;
        }
    }
    Some((rule, parts))
}

// The pinned `needless_borrowed_reference` for `&`: a `ref` binding, or a tuple, struct or slice pattern whose
// elements are `ref` bindings or `_`. The edit removes the `&` and each `ref`. `&mut ref mut` needs later uses.
fn borrowed(n: Node<'_>, inner: Node<'_>, out: &mut Output) {
    const RULE: &str = "clippy::needless_borrowed_reference";
    // The start of the name of a `ref` binding without a subpattern.
    let name = |p: Node<'_>| {
        let binding = word(p, "ref") && !word(p, "mut") && !word(p, "@");
        p.tokens().last().map(|(_, r)| r.start).filter(|_| binding)
    };
    if let Some(at) = name(inner) {
        out.add(
            RULE,
            "this pattern takes a reference on something that is being dereferenced",
            n.range(),
        )
        .edit(n.range().start..at, MACHINE, "");
        return;
    }
    let s = src(inner);
    let elements = inner.child_nodes().filter(|c| src(*c) != "..");
    let (message, elements): (_, Vec<_>) = if s.starts_with('[') {
        (
            "dereferencing a slice pattern where every element takes a reference",
            elements.collect(),
        )
    } else if inner.child_nodes().any(|c| c.kind() == N::PatternField) {
        (
            "dereferencing a struct pattern where every field's pattern takes a reference",
            elements
                .filter(|c| c.kind() == N::PatternField)
                .map(|c| one(c).unwrap_or(c))
                .collect(),
        )
    } else if s.ends_with(')') && (s.contains(',') || !s.starts_with('(')) {
        (
            "dereferencing a tuple pattern where every element takes a reference",
            elements.filter(|c| c.kind() == N::Pattern).collect(),
        )
    } else {
        return;
    };
    let mut parts = Vec::new();
    for e in elements {
        match name(e) {
            Some(at) => parts.push((e.range().start..at, String::new())),
            None if src(e) == "_" => {}
            None => return,
        }
    }
    if !parts.is_empty() {
        parts.push((n.range().start..inner.range().start, String::new()));
        out.add(RULE, message, n.range()).parts(MACHINE, parts);
    }
}

// A statement that assigns to a local of the condition, or borrows one mutably, can change the condition.
fn changes(s: Node<'_>, test: Node<'_>) -> bool {
    let used = |x: Node<'_>| {
        x.tokens()
            .next()
            .is_some_and(|(_, r)| occurrences(test, slice(x, r)).next().is_some())
    };
    nodes(s, N::Binary).any(|b| {
        binary(b).is_some_and(|[l, o, _]| {
            matches!(
                src(o),
                "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>="
            ) && used(l)
        })
    }) || nodes(s, N::Prefix).any(|p| src(p).starts_with("&mut") && p.child_nodes().next().is_some_and(used))
}
