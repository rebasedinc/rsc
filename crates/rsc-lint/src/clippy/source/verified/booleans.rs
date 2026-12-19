use super::*;

// A method call or negation must apply to the whole expression.
fn operand(n: Node<'_>) -> Cow<'_, str> {
    match n.kind() {
        N::Path | N::Literal | N::Aggregate | N::Postfix => src(n).into(),
        _ => format!("({})", src(n)).into(),
    }
}

fn disjunction(n: Node<'_>) -> bool {
    binary(n).is_some_and(|[_, op, _]| op.text() == b"||")
}

// A custom PartialEq::ne need not be the complement of eq.
fn bool_comparison<'a>(item: Node<'_>, test: Node<'a>, symbol: &str) -> Option<(Node<'a>, Node<'a>)> {
    let [a, op, b] = binary(test)?;
    (src(op) == symbol && ty(item, src(a)) == Some("bool") && ty(item, src(b)) == Some("bool")).then_some((a, b))
}

fn negated<'a>(item: Node<'_>, test: Node<'a>) -> Cow<'a, str> {
    // A prefix expression needs no parentheses under another prefix operator.
    if test.kind() == N::Prefix {
        return match arg(test) {
            Some(value) if test.text().starts_with(b"!") => src(bare(value)).into(),
            _ => format!("!{}", src(test)).into(),
        };
    }
    for (op, inverse) in [("==", "!="), ("!=", "==")] {
        if let Some((a, b)) = bool_comparison(item, test, op) {
            return format!("{} {inverse} {}", src(a), src(b)).into();
        }
    }
    format!("!{}", operand(test)).into()
}

// Replacing an if expression can change precedence or leave a bare expression after else.
#[derive(Clone, Copy)]
enum Place {
    Statement,
    Initializer,
    Operand,
    Else,
}

impl Place {
    fn value(self, text: impl std::fmt::Display) -> String {
        if matches!(self, Self::Else) {
            format!("{{ {text} }}")
        } else {
            text.to_string()
        }
    }

    fn statement(self, text: impl std::fmt::Display) -> String {
        if matches!(self, Self::Statement) {
            text.to_string()
        } else {
            format!("{{ {text} }}")
        }
    }
}

const NEEDLESS_BOOL: &str = "clippy::needless_bool";

// Before Rust 2024 a nested call such as `n.borrow()` can outlive `n` in a tail expression.
// Each operand of a short-circuit operator already has its own temporary scope.
fn replace_value(hit: &mut Report, test: Node<'_>, text: impl FnOnce() -> String) {
    if test.edition() != rsc_syntax::Edition::E2024
        && !binary(test).is_some_and(|[_, op, _]| matches!(op.text(), b"&&" | b"||"))
        && test
            .descendants()
            .skip(1)
            .any(|n| n.kind() == N::Postfix && n.text().ends_with(b")"))
    {
        return;
    }
    hit.replace(MACHINE, text());
}

fn comment(n: Node<'_>, span: Span) -> bool {
    n.tokens().any(|(kind, r)| {
        matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)) && span.start <= r.start && r.end <= span.end
    })
}

// An `if` without `else` that only returns.
fn early_return(stmt: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    let (test, body, None) = branches(one(stmt)?)? else {
        return None;
    };
    let ret = inner(body)?;
    (!matches!(test.kind(), N::Let | N::LetChain) && word(ret, "return")).then_some((test, ret))
}

// Only a function, closure or async block returns its tail expression to the same caller as `return`.
fn return_guard(owner: Node<'_>) -> Option<Report> {
    match owner.kind() {
        N::Item if word(owner, "fn") => {}
        N::Expression if word(owner, "|") || word(owner, "async") => {}
        _ => return None,
    }
    let block = child(owner, N::Block)?;
    let [before, Some(guard), Some(tail)] = block.child_nodes().fold([None; 3], |[_, a, b], c| [a, b, Some(c)]) else {
        return None;
    };
    if !matches!(tail.text(), b"true" | b"false") {
        return None;
    }
    let (test, ret) = early_return(guard)?;
    let value = match (one(ret)?.text(), tail.text()) {
        (b"true", b"false") => src(test).into(),
        (b"false", b"true") => negated(owner, test),
        _ => return None,
    };
    let span = guard.range().start..tail.range().end;
    // Clippy keeps a sequence of guards. It also keeps a guard when the edit would remove a comment.
    if before.is_some_and(|s| early_return(s).is_some()) || comment(block, span.clone()) {
        return None;
    }
    let mut hit = Report::new(
        NEEDLESS_BOOL,
        "this `if` guard returns a bool literal and is followed by another",
        span,
    );
    // Without a local declaration, a temporary in the tail borrows only values that outlive the body.
    if block
        .child_nodes()
        .any(|s| word(s, "let") || one(s).is_some_and(|e| word(e, "!")))
    {
        replace_value(&mut hit, test, || value.into_owned());
    } else {
        hit.replace(MACHINE, value.into_owned());
    }
    Some(hit)
}

// The pinned rule needs an `is_empty(self)` on the receiver type: an array, a slice, `str`, or a type with an inherent
// `is_empty`, also through `Deref`. The type comes from the syntax. A receiver without a stated type gets no finding.
fn has_is_empty(root: Node<'_>, f: Node<'_>, recv: Node<'_>) -> bool {
    fn base(t: &str) -> &str {
        let path = t.split('<').next().unwrap_or(t).trim();
        path.rsplit("::").next().unwrap_or(path)
    }
    let Some(rsc_analysis::Type::Stated(mut t)) = rsc_analysis::Declared::of(root, f).ty(recv) else {
        return false;
    };
    for _ in 0..4 {
        while let Some((rest, _)) = target(t) {
            t = rest;
        }
        let own = base(t);
        if t.starts_with('[')
            || matches!(
                own,
                "str"
                    | "Vec"
                    | "String"
                    | "VecDeque"
                    | "LinkedList"
                    | "BinaryHeap"
                    | "HashMap"
                    | "HashSet"
                    | "BTreeMap"
                    | "BTreeSet"
                    | "OsStr"
                    | "OsString"
            )
        {
            return true;
        }
        if !matches!(own, "Box" | "Rc" | "Arc" | "Cow") {
            return nodes(root, N::Item).any(|x| {
                word(x, "impl")
                    && !word(x, "for")
                    && x.child_nodes()
                        .filter(|t| t.kind() == N::Type)
                        .last()
                        .is_some_and(|t| base(src(t)) == own)
                    && items(x).any(|m| name(m) == Some("is_empty") && params(m).count() == 1)
            });
        }
        // A smart pointer dereferences to its type argument. `Cow` states a lifetime first.
        let inner = t
            .split_once('<')
            .map_or("", |(_, a)| a.strip_suffix('>').unwrap_or(a).trim());
        t = inner
            .strip_prefix('\'')
            .and_then(|l| l.split_once(','))
            .map_or(inner, |(_, b)| b.trim());
    }
    false
}

pub(super) fn run(root: Node<'_>, out: &mut Output, enabled: &impl Fn(&'static str) -> bool, minor: u32) {
    // Let chains need Rust 2024 and Rust 1.88.
    let chains = root.edition() >= rsc_syntax::Edition::E2024 && minor >= 88;
    const COMPLEX: &str = "clippy::overly_complex_bool_expr";
    const SIMPLE: &str = "clippy::nonminimal_bool";
    let complex = enabled(COMPLEX);
    let simple = enabled(SIMPLE);
    let guards = enabled(NEEDLESS_BOOL);
    let mut priority = Output::default();
    let mut pending = Vec::new();
    for item in items(root) {
        let start = out.0.len();
        let mut statement = None;
        // Preorder visits the entire then block before its else branch. Nested chains finish first.
        let mut alternatives = Vec::new();
        for n in item.descendants() {
            if guards && let Some(hit) = return_guard(n) {
                pending.push(hit);
            }
            if n.kind() == N::Statement {
                statement = Some(n);
            } else if let Some(parts @ (_, _, no)) = branches(n) {
                // Earlier statements can contain a closure with its own guard.
                if let Some(hit) = pending.pop_if(|r| r.finding.range.start == n.range().start) {
                    out.0.push(hit);
                    continue;
                }
                let place = if alternatives.pop_if(|start| *start == n.range().start).is_some() {
                    Place::Else
                } else if let Some(stmt) =
                    statement.filter(|s| s.child_nodes().last().is_some_and(|v| v.range() == n.range()))
                {
                    if one(stmt).is_some() {
                        Place::Statement
                    } else {
                        Place::Initializer
                    }
                } else {
                    Place::Operand
                };
                if let Some(other) = no.filter(|v| v.kind() == N::Expression) {
                    alternatives.push(other.range().start);
                }
                conditional(item, n, parts, place, chains, out);
            } else if n.kind() == N::Binary
                && let Some([a, symbol, b]) = binary(n)
            {
                if complex
                    && symbol.text() == b"||"
                    && let Some((v, w)) = op(b, "&&")
                    && a.text() == v.text()
                {
                    priority
                        .add(COMPLEX, "this boolean expression contains a logic bug", n.range())
                        .also(w.range())
                        .replace(UNSPECIFIED, src(a).to_owned());
                }
                if symbol.text() != b"==" {
                    continue;
                }
                match b.text() {
                    // A local needs the type `bool`. Another type can compare with `true` through `PartialEq<bool>`
                    // (schemars).
                    b"true" if !identifier(a) || stated_bool(root, n, a) => out
                        .add(
                            "clippy::bool_comparison",
                            "equality checks against true are unnecessary",
                            n.range(),
                        )
                        .replace(MACHINE, src(a).to_owned()),
                    b"\"\"" => out
                        .add("clippy::comparison_to_empty", "comparison to empty slice", n.range())
                        .replace(MACHINE, format!("{}.is_empty()", operand(a))),
                    b"None" => out
                        .add(
                            "clippy::partialeq_to_none",
                            "binary comparison to literal `Option::None`",
                            n.range(),
                        )
                        .replace(MACHINE, format!("{}.is_none()", operand(a))),
                    b"0" => {
                        // The pinned rule skips a comparison in the body of an `is_empty` method.
                        let inner = item
                            .descendants()
                            .filter(|f| f.kind() == N::Item && word(*f, "fn") && f.range().contains(&n.range().start))
                            .last();
                        if let Some(s) = method(a, "len")
                            && let Some(f) = inner.filter(|f| name(*f) != Some("is_empty"))
                            && has_is_empty(root, f, s)
                        {
                            out.add("clippy::len_zero", "length comparison to zero", n.range())
                                .replace(MACHINE, format!("{}.is_empty()", src(s)));
                        }
                    }
                    _ => {}
                }
            } else if simple
                && n.kind() == N::Prefix
                && n.text().starts_with(b"!")
                && let Some(v) = arg(n)
            {
                if let Some(x) = src(v).strip_prefix('!') {
                    out.add(SIMPLE, "this boolean expression can be simplified", n.range())
                        .replace(UNSPECIFIED, x.to_owned());
                } else if let Some(x) = method(v, "is_some") {
                    out.add(SIMPLE, "this boolean expression can be simplified", n.range())
                        .replace(MACHINE, format!("{}.is_none()", src(x)));
                }
            }
        }
        // Clippy reports logic bugs before the other findings in the same item.
        if !priority.0.is_empty() {
            out.0.splice(start..start, priority.0.drain(..));
        }
    }
}

// `Some(value)` ends the first block. The second block is `None`.
fn optional(n: Node<'_>, test: Node<'_>, yes: Node<'_>, other: Node<'_>, out: &mut Output) {
    let (Some(last), Some((none, true))) = (yes.child_nodes().last(), branch(other)) else {
        return;
    };
    let Some((some, v)) = one(last).and_then(|e| Some((e, arg(e)?))) else {
        return;
    };
    // A closure cannot contain the exit of its caller.
    if last.text().ends_with(b";")
        || src(none) != "None"
        || !first(some).is_some_and(|p| src(p) == "Some")
        || yes
            .tokens()
            .any(|(_, r)| matches!(slice(yes, r), "?" | "return" | "break" | "continue" | "await" | "yield"))
    {
        return;
    }
    // A statement, a call, an index or an operator on a value can have an effect.
    // It must run only when the condition holds.
    let single = one(yes).is_some();
    let eager = single
        && v.descendants().all(|x| match x.kind() {
            N::Path | N::Literal | N::Aggregate | N::Operator | N::Type => true,
            N::Prefix => x.text().starts_with(b"&") || arg(x).is_some_and(|v| v.kind() == N::Literal),
            N::Binary => binary(x).is_some_and(|[_, op, _]| op.text() == b"as"),
            N::Postfix => !x.text().ends_with(b")") && !x.text().ends_with(b"]"),
            _ => false,
        });
    let (name, lazy) = if eager { ("then_some", "") } else { ("then", "|| ") };
    let hit = out.add(
        "clippy::if_then_some_else_none",
        format!("this could be simplified with `bool::{name}`"),
        n.range(),
    );
    let (block, call) = (yes.range(), some.range());
    let (open, close) = if single {
        ("", "")
    } else {
        (slice(yes, block.start..call.start), slice(yes, call.end..block.end))
    };
    replace_value(hit, test, || {
        format!("{}.{name}({lazy}{open}{}{close})", operand(test), src(v))
    });
}

// A semicolon discards the expression's value. Assignments still take effect.
fn branch(block: Node<'_>) -> Option<(Node<'_>, bool)> {
    let stmt = one(block)?;
    Some((one(stmt)?, !stmt.text().ends_with(b";")))
}

fn conditional(
    item: Node<'_>,
    n: Node<'_>,
    (test, yes, no): (Node<'_>, Node<'_>, Option<Node<'_>>),
    place: Place,
    chains: bool,
    out: &mut Output,
) {
    let binding = matches!(test.kind(), N::Let | N::LetChain);
    let c = src(test);
    let Some(other) = no else {
        // The pinned `collapsible_if` joins an outer `if let` only where let chains are available (backtrace, ignore).
        if binding && !chains {
            return;
        }
        // The pinned rule checks an expression statement whose block holds only braces and whitespace. A comment, an
        // `else if` and an initializer keep the branch (h2, opentelemetry_sdk).
        if !binding
            && matches!(place, Place::Statement)
            && src(yes)
                .bytes()
                .all(|b| matches!(b, b'{' | b'}' | b'\x0b') || b.is_ascii_whitespace())
        {
            out.add("clippy::needless_ifs", "this `if` branch is empty", n.range())
                .replace(MACHINE, "");
        }
        if let Some(nested) = inner(yes) {
            if let Some((second, _, None)) = branches(nested) {
                let chain = matches!(second.kind(), N::Let | N::LetChain);
                // Clippy keeps the nesting below a comment.
                if comment(yes, yes.range().start..nested.range().start) || chain && !chains {
                    return;
                }
                let hit = out.add(
                    "clippy::collapsible_if",
                    "this `if` statement can be collapsed",
                    n.range(),
                );
                // A let chain keeps the order and the scope of each binding, so the edit is the same.
                let mut parts = vec![
                    (test.range().end..yes.range().start + 1, String::new()),
                    (nested.range().end..yes.range().end, String::new()),
                    (nested.range().start..nested.range().start + 2, "&&".into()),
                ];
                for term in [test, second] {
                    if disjunction(term) {
                        let r = term.range();
                        parts.push((r.start..r.start, "(".into()));
                        parts.push((r.end..r.end, ")".into()));
                    }
                }
                hit.parts(MACHINE, parts);
            } else if !binding && let Some(msg) = src(nested).strip_prefix("panic!(").and_then(|v| v.strip_suffix(')'))
            {
                out.add(
                    "clippy::manual_assert",
                    "only a `panic!` in `if`-then statement",
                    n.range(),
                )
                .replace(
                    MACHINE,
                    place.statement(format_args!("assert!({}, {msg});", negated(item, test))),
                );
            }
        }
        return;
    };
    if let Some((next, greater, equal)) = branches(other) {
        if test.text() == next.text() {
            out.add(
                "clippy::ifs_same_cond",
                "these `if` branches have the same condition",
                test.range(),
            )
            .also(next.range());
        }
        if let (Some((a, b)), Some((v, w))) = (op(test, "<"), op(next, ">"))
            && a.text() == v.text()
            && b.text() == w.text()
        {
            let hit = out.add(
                "clippy::comparison_chain",
                "`if` chain can be rewritten with `match`",
                n.range(),
            );
            if let Some(equal) = equal
                && equal.kind() == N::Block
                && b.kind() == N::Literal
                && ty(item, src(a)).is_some_and(integer_type)
                && standalone(item, n)
            {
                hit.replace(
                    REVIEW,
                    format!(
                        "match {}.cmp(&{}) {{ std::cmp::Ordering::Less => {}, \
                     std::cmp::Ordering::Greater => {}, std::cmp::Ordering::Equal => {} }}",
                        src(a),
                        src(b),
                        src(yes),
                        src(greater),
                        src(equal)
                    ),
                );
            }
        }
        return;
    }
    // A name that the `let` pattern binds names another value in the `else` block.
    let rebinds = binding
        && nodes(test, N::Pattern)
            .flat_map(bound)
            .any(|(r, p)| occurrences(yes, slice(p, r)).next().is_some());
    if yes.text() == other.text() && !rebinds {
        out.add(
            "clippy::if_same_then_else",
            "this `if` has identical blocks",
            yes.range(),
        )
        .also(other.range());
        return;
    }
    let mut invert = |message: &'static str, positive: &str| {
        out.add("clippy::if_not_else", message, n.range())
            .replace(MACHINE, format!("if {positive} {} else {}", src(other), src(yes)));
    };
    if test.kind() == N::Prefix
        && let Some(positive) = c.strip_prefix('!')
    {
        invert("unnecessary boolean `not` operation", positive);
    } else if let Some((a, b)) = bool_comparison(item, test, "!=") {
        invert("unnecessary `!=` operation", &format!("{} == {}", src(a), src(b)));
    }
    // Clippy reports only the first `if` of a chain.
    if !binding && !matches!(place, Place::Else) {
        optional(n, test, yes, other, out);
    }
    let (Some((a, then_value)), Some((b, else_value))) = (branch(yes), branch(other)) else {
        return;
    };
    // A comment or an attribute around the inner `if` keeps the block (arrow-select).
    if else_value
        && branches(b).is_some()
        && slice(other, other.range().start..b.range().start)
            .bytes()
            .all(|c| c == b'{' || c.is_ascii_whitespace())
        && slice(other, b.range().end..other.range().end)
            .bytes()
            .all(|c| c == b'}' || c.is_ascii_whitespace())
    {
        let gap = if n.source()[..other.range().start].ends_with(b"else") {
            " "
        } else {
            ""
        };
        out.add(
            "clippy::collapsible_else_if",
            "this `else { if .. }` block can be collapsed",
            other.range(),
        )
        .replace(MACHINE, format!("{gap}{}", src(b)));
    }
    if binding {
        return;
    }
    match (then_value && else_value, src(a), src(b)) {
        (true, "1", "0") => {
            let hit = out.add(
                "clippy::bool_to_int_with_if",
                "boolean to int conversion using if",
                n.range(),
            );
            replace_value(hit, test, || place.value(format_args!("i32::from({c})")));
        }
        (true, "true", "false") => {
            let hit = out.add(
                NEEDLESS_BOOL,
                "this if-then-else expression returns a bool literal",
                n.range(),
            );
            replace_value(hit, test, || {
                if matches!(place, Place::Operand) {
                    operand(test).into_owned()
                } else {
                    place.value(c)
                }
            });
        }
        (true, x, "false") if a.kind() == N::Path || a.method_receiver().is_some() => {
            let left = if disjunction(test) { operand(test) } else { c.into() };
            let text = match place {
                Place::Operand => format!("({left} && {x})"),
                _ => place.value(format_args!("{left} && {x}")),
            };
            out.add(
                "clippy::ifs_as_logical_ops",
                "`if` expression that could be written as a logical && expression",
                n.range(),
            )
            .replace(MACHINE, text);
        }
        _ => {
            if let (Some((x, v)), Some((y, w))) = (op(a, "="), op(b, "="))
                && x.text() == y.text()
                && src(v) == "true"
                && src(w) == "false"
            {
                out.add(
                    "clippy::needless_bool_assign",
                    "this if-then-else expression assigns a bool literal",
                    n.range(),
                )
                .replace(MACHINE, place.statement(format_args!("{} = {c};", src(x))));
            }
        }
    }
}

// The stated type of `x` is `bool` in the innermost function that holds `n`.
fn stated_bool(root: Node<'_>, n: Node<'_>, x: Node<'_>) -> bool {
    functions(root)
        .filter(|f| f.range().start <= n.range().start && n.range().end <= f.range().end)
        .max_by_key(|f| f.range().start)
        .is_some_and(|f| rsc_analysis::Declared::of(root, f).ty(x) == Some(rsc_analysis::Type::Stated("bool")))
}
