use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, exports: Exports<'_>) {
    let mut types = Inferred::new(exports);
    for f in functions(root) {
        // An or-pattern needs one binding mode in each alternative.
        let mut alternatives = 0..0;
        // The start of each `else if` that the walk still has to reach.
        let mut chained = Vec::new();
        for n in f.descendants() {
            if n.kind() == N::Pattern && word(n, "|") && !alternatives.contains(&n.range().start) {
                alternatives = n.range();
            }
            if let Some((pat, v)) = binding(n) {
                if src(pat) == "_" && ty(f, src(v)) == Some("()") {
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
                        && ty(f, src(input)).is_some_and(|t| t.starts_with("Option<"))
                    {
                        hit.replace(
                            PLACEHOLDERS,
                            format!("let Some({}) = {} else {{ return }};", src(pat), src(input)),
                        );
                    }
                }
            }
            if n.kind() == N::Expression
                && src(n).starts_with("match &")
                && let Some(p) = nodes(n, N::Pattern).next()
                && src(p).starts_with("Some(")
            {
                out.add(
                    "clippy::pattern_type_mismatch",
                    "type of pattern does not match the expression type",
                    p.range(),
                );
            }
            if n.kind() == N::Expression && word(n, "if") {
                let head = chained.pop_if(|start| *start == n.range().start).is_none();
                if let Some((_, _, Some(other))) = branches(n)
                    && other.kind() == N::Expression
                {
                    chained.push(other.range().start);
                }
                condition(f, n, head, out);
            }
            if n.kind() == N::Expression {
                braces(f, n, &mut types, out);
            }
            if n.kind() == N::Pattern {
                pattern(root, n, alternatives.contains(&n.range().start), out);
            }
            // A field pattern such as `S { ref a, .. }` binds by reference too.
            if n.kind() == N::PatternField && src(n).starts_with("ref ") && !src(n).starts_with("ref mut ") {
                out.add("clippy::ref_patterns", "usage of ref pattern", n.range());
            }
            if n.kind() == N::Block {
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
                    if ty(f, src(test)) == Some("bool")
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
        }
        for p in params(f) {
            if let Some(pat) = child(p, N::Pattern)
                && let Some(key) = src(pat).strip_prefix("&ref ")
                && child(p, N::Type).is_some_and(|t| src(t).starts_with("&&"))
                && let Some(b) = child(f, N::Block)
                && let Some((a, z)) = two_uses(b, key)
                && b.source()[z.start - 1] == b'*'
            {
                let r = pat.range().start + 1..pat.range().end;
                out.add(
                    "clippy::ref_binding_to_reference",
                    "this pattern creates a reference to a reference",
                    r.clone(),
                )
                .parts(
                    MACHINE,
                    vec![
                        (r, key.into()),
                        (a, format!("&{key}")),
                        (z.start - 1..z.end, key.into()),
                    ],
                );
            }
        }
    }
}
// The pinned `blocks_in_conditions`: a plain block as the condition of an `if` or as the scrutinee of a `match`.
fn braces(f: Node<'_>, n: Node<'_>, types: &mut Inferred<'_>, out: &mut Output) {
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
            if !leaves(v)
                && holder(f, n.range().start)
                    .and_then(|f| types.of(f))
                    .is_some_and(|t| temporaries::kept(t, v, temporaries::Kept::Droppable) == Some(false))
            {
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
            if ancestors(f, n)
                .last()
                .is_some_and(|p| p.kind() == N::Statement && !super::word(*p, "let"))
            {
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

fn condition(f: Node<'_>, n: Node<'_>, head: bool, out: &mut Output) {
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
        // Clippy checks a whole `if` chain from its first `if`. `ifs_same_cond` reports equal values.
        if head {
            let (tests, _) = equal::chain(n);
            for group in equal::groups(&tests, |a, b| !equal::value(a, b) && equal::code(a, b)) {
                let mut spans = group.iter().map(|n| n.range());
                let Some(first) = spans.next() else { continue };
                let hit = out.add(
                    "clippy::same_functions_in_if_condition",
                    "these `if` branches have the same function call",
                    first,
                );
                hit.locations.extend(spans);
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
                && ty(f, src(x)).is_some_and(integer_type)
                && limit.kind() == N::Literal
                && let Some(call) = one(a)
                && word(a, ";")
                && arg(call).is_some_and(|v| v.kind() == N::Literal && passes(call, v))
                && standalone(f, n)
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
fn pattern(root: Node<'_>, n: Node<'_>, alternative: bool, out: &mut Output) {
    let s = src(n);
    if !alternative
        && s.starts_with('&')
        && !s.starts_with("&mut")
        && let Some(inner) = one(n)
    {
        borrowed(n, inner, out);
    }
    // Clippy reports a shared `ref` binding only.
    if s.starts_with("ref ") && !s.starts_with("ref mut ") {
        out.add("clippy::ref_patterns", "usage of ref pattern", n.range());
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
        && let Some(def) = items(root).find(|d| name(*d) == Some(key))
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

// The pinned `needless_borrowed_reference` for `&`: a `ref` binding, or a tuple, struct or slice pattern whose
// elements are `ref` bindings or `_`. The edit removes the `&` and each `ref`. `&mut ref mut` needs later uses.
fn borrowed(n: Node<'_>, inner: Node<'_>, out: &mut Output) {
    const RULE: &str = "clippy::needless_borrowed_reference";
    // The start of the name of a `ref` binding without a subpattern.
    let name = |p: Node<'_>| {
        let binding = src(p).starts_with("ref ") && !src(p).starts_with("ref mut ") && token(p, "@").is_none();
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
