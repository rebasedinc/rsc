use super::*;
use comparisons::truth;
use returns::block_like_left;
use rsc_analysis::{INTEGERS, Ty, Typed};
use text::Text;

const NEEDLESS_BOOL: &str = "clippy::needless_bool";
const COMPLEX: &str = "clippy::overly_complex_bool_expr";
const SIMPLE: &str = "clippy::nonminimal_bool";

pub(super) const ROWS: &[Row] = &[
    Row(
        &[NEEDLESS_BOOL],
        Check::Node(&[Form::Fn, Form::Closure, Form::Async], return_guards),
    ),
    Row(&["clippy::needless_ifs"], Check::Node(&[Form::If], needless)),
    Row(
        &["clippy::if_same_then_else", "clippy::ifs_same_cond"],
        Check::Node(&[Form::If], repeated),
    ),
    Row(
        &[
            "clippy::bool_to_int_with_if",
            "clippy::collapsible_else_if",
            "clippy::collapsible_if",
            "clippy::comparison_chain",
            "clippy::if_not_else",
            "clippy::if_then_some_else_none",
            "clippy::ifs_as_logical_ops",
            "clippy::manual_assert",
            NEEDLESS_BOOL,
            "clippy::needless_bool_assign",
        ],
        Check::Node(&[Form::If], conditional),
    ),
    Row(&[COMPLEX], Check::Node(&[Form::Binary], complex)),
    Row(&[SIMPLE], Check::Node(&[Form::Prefix], negated)),
];

fn disjunction(n: Node<'_>) -> bool {
    binary(n).is_some_and(|[_, op, _]| op.text() == b"||")
}

// The sides of `a != b` for two values with the stated type `bool`.
fn unequal<'a>(item: Node<'_>, test: Node<'a>) -> Option<(Node<'a>, Node<'a>)> {
    let (a, b) = op(test, "!=")?;
    [a, b]
        .iter()
        .all(|v| ty(item, src(*v)) == Some("bool"))
        .then_some((a, b))
}

// Replacing an if expression can change precedence or leave a bare expression after else.
#[derive(Clone, Copy)]
enum Place {
    Statement,
    /// A place that takes each expression, such as an initializer or an argument.
    Value,
    Operand,
    Else,
}

impl Place {
    fn of(cx: &Cx<'_>, n: Node<'_>) -> Self {
        let whole = cx.enclosed(n);
        let last = |p: Node<'_>| p.child_nodes().last().is_some_and(|v| v.range() == n.range());
        match cx.parents(whole).next() {
            Some(p) if form(p) == Form::If && last(p) => Self::Else,
            Some(p) if p.kind() == N::Statement && last(p) && one(p).is_some() => Self::Statement,
            Some(p) if matches!(p.kind(), N::Binary | N::LetChain | N::Range | N::Prefix) => Self::Operand,
            Some(p) if p.kind() == N::Postfix && first(p).is_some_and(|v| v.range() == whole.range()) => Self::Operand,
            _ => Self::Value,
        }
    }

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

// The only expression of a block through nested blocks, also before a semicolon.
fn only(n: Node<'_>) -> Node<'_> {
    let mut n = n;
    while n.kind() == N::Block
        && let Some((value, _)) = branch(n)
    {
        n = value;
    }
    n
}

// An `if` without `else` that only returns a value: the condition and that value.
fn early_return(stmt: Node<'_>) -> Option<(Node<'_>, Node<'_>)> {
    let (test, body, None) = branches(one(stmt)?)? else {
        return None;
    };
    let ret = only(body);
    if matches!(test.kind(), N::Let | N::LetChain) || !word(ret, "return") {
        return None;
    }
    Some((test, one(ret)?))
}

// `true` or `false`, also as the only argument of a function such as `Ok`.
fn wrapped(n: Node<'_>) -> Option<(Option<Node<'_>>, bool)> {
    if let Some(value) = truth(n) {
        return Some((None, value));
    }
    let call = bare(unblocked(bare(n)));
    let function = first(call).filter(|f| call.kind() == N::Postfix && f.kind() == N::Path)?;
    let mut arguments = call.child_nodes().skip(1);
    let value = truth(arguments.next()?)?;
    arguments.next().is_none().then_some((Some(function), value))
}

// The blocks whose value a function, a closure or an async block gives to its caller.
fn final_blocks(owner: Node<'_>) -> Vec<Node<'_>> {
    let mut found = Vec::new();
    let mut open: Vec<_> = child(owner, N::Block).into_iter().collect();
    while let Some(n) = open.pop() {
        if n.kind() == N::Block {
            found.push(n);
            let last = n.child_nodes().last().filter(|s| !word(*s, ";") && !word(*s, "let"));
            open.extend(last.and_then(one));
        } else if let Some((_, yes, Some(other))) = branches(n) {
            open.extend([yes, other]);
        } else if word(n, "match") && !word(n, "if") {
            let arms = n.child_nodes().skip(1);
            open.extend(arms.filter(|c| !matches!(c.kind(), N::Pattern | N::Condition | N::Attribute)));
        }
    }
    found
}

// Only a function, closure or async block returns its last value to the same caller as `return`.
fn return_guards<'a>(cx: &Cx<'a>, owner: Node<'a>, out: &mut Output) {
    let typed = if function(owner) { Some(owner) } else { cx.inner }.and_then(|f| cx.typed(f));
    let blocks = final_blocks(owner).into_iter();
    out.0.extend(blocks.filter_map(|b| return_guard(b, typed, cx)));
}

fn return_guard(block: Node<'_>, typed: Option<&Typed<'_>>, cx: &Cx<'_>) -> Option<Report> {
    let [before, Some(guard), Some(tail)] = block.child_nodes().fold([None; 3], |[_, a, b], c| [a, b, Some(c)]) else {
        return None;
    };
    let (function, value) = wrapped(one(tail).filter(|_| !word(tail, ";"))?)?;
    let (test, returned) = early_return(guard)?;
    let (other, returned) = wrapped(returned)?;
    // A constructor has no effect. Another function can have one.
    let constructor = |path: Node<'_>| {
        let typed = typed?;
        if typed.variant(path).is_some() {
            return Some(true);
        }
        match typed.named(path.range().start, &defaults::words(path), false)? {
            rsc_resolve::Named::Local(file, start) => {
                let item = cx.definition(file, start)?;
                Some(word(item, "struct") && word(item, "("))
            }
            _ => None,
        }
    };
    let same = match (function, other) {
        (None, None) => true,
        (Some(a), Some(b)) => equal::code(a, b) && constructor(a) == Some(true),
        _ => false,
    };
    let span = one(guard)?.range().start..one(tail)?.range().end;
    // Clippy keeps a sequence of guards. It also keeps a guard when the edit would remove a comment.
    if value == returned || !same || before.is_some_and(|s| early_return(s).is_some()) || comment(block, span.clone()) {
        return None;
    }
    let mut hit = Report::new(
        NEEDLESS_BOOL,
        "this `if` guard returns a bool literal and is followed by another",
        span,
    );
    let text = Text::of(test, typed);
    let text = if returned { text } else { text.not() };
    let text = match function {
        Some(function) => format!("{}({text})", src(function)),
        None => text.to_string(),
    };
    // Without a local declaration, a temporary in the tail borrows only values that outlive the body.
    if block
        .child_nodes()
        .any(|s| word(s, "let") || one(s).is_some_and(|e| word(e, "!")))
    {
        replace_value(&mut hit, test, || text);
    } else {
        hit.replace(MACHINE, text);
    }
    Some(hit)
}

fn complex<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some([a, symbol, b]) = binary(n)
        && symbol.text() == b"||"
        && let Some((v, _)) = op(b, "&&")
        && a.text() == v.text()
    {
        out.add(COMPLEX, "this boolean expression contains a logic bug", n.range())
            .replace(UNSPECIFIED, src(a).to_owned());
    }
}

fn negated<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(v) = arg(n).filter(|_| n.text().starts_with(b"!")) else {
        return;
    };
    if let Some(x) = src(v).strip_prefix('!') {
        out.add(SIMPLE, "this boolean expression can be simplified", n.range())
            .replace(UNSPECIFIED, x.to_owned());
    } else if let Some(x) = method(v, "is_some") {
        out.add(SIMPLE, "this boolean expression can be simplified", n.range())
            .replace(MACHINE, format!("{}.is_none()", src(x)));
    }
}

// `Some(value)` ends the first block. The second block is `None`.
fn optional(cx: &Cx<'_>, n: Node<'_>, (test, yes, other): (Node<'_>, Node<'_>, Node<'_>), out: &mut Output) {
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
        cx.span(n),
    );
    let (block, call) = (yes.range(), some.range());
    let (open, close) = if single {
        ("", "")
    } else {
        (slice(yes, block.start..call.start), slice(yes, call.end..block.end))
    };
    replace_value(hit, test, || {
        format!("{}.{name}({lazy}{open}{}{close})", receiver(test), src(v))
    });
}

// A semicolon discards the expression's value. Assignments still take effect.
fn branch(block: Node<'_>) -> Option<(Node<'_>, bool)> {
    let stmt = one(block)?;
    Some((one(stmt)?, !stmt.text().ends_with(b";")))
}

// The pinned `needless_ifs`: a statement `if test {}` without a semicolon that is not the value of its block. The block
// holds only braces and whitespace: a comment keeps the branch. The condition stays when it can have an effect.
fn needless<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some((test, yes, None)) = branches(n) else { return };
    let empty = src(yes)
        .bytes()
        .all(|b| matches!(b, b'{' | b'}' | b'\x0b') || b.is_ascii_whitespace());
    if !empty || matches!(test.kind(), N::Let | N::LetChain) {
        return;
    }
    let mut around = cx.parents(n);
    let whole = |s: &Node<'_>| s.kind() == N::Statement && !word(*s, ";") && !word(*s, "let");
    let Some(stmt) = around.next().filter(whole) else {
        return;
    };
    if around
        .next()
        .and_then(|b| b.child_nodes().last())
        .is_none_or(|last| last.range() == stmt.range())
    {
        return;
    }
    let c = src(test);
    // A statement that starts with a block would end after that block.
    let text = match c.strip_prefix('{') {
        _ if !effects(test) && one(stmt).is_some() => String::new(),
        Some(_) => format!("({c});"),
        None => format!("{c};"),
    };
    out.add("clippy::needless_ifs", "this `if` branch is empty", n.range())
        .replace(MACHINE, text);
}

// The pinned `ifs_same_cond` and `if_same_then_else` read a whole `if` chain from its first `if`.
fn repeated<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if !matches!(branches(n), Some((_, _, Some(_)))) || matches!(Place::of(cx, n), Place::Else) {
        return;
    }
    let (tests, blocks) = equal::chain(n);
    // The same method call can give another value when its receiver can change.
    let equal = |a: Node<'_>, b: Node<'_>| match a.method_receiver() {
        Some(receiver) => equal::code(a, b) && stable(receiver, cx),
        None => equal::value(a, b),
    };
    for group in equal::groups(&tests, equal) {
        if let Some(first) = group.first() {
            out.add(
                "clippy::ifs_same_cond",
                "these `if` branches have the same condition",
                first.range(),
            );
        }
    }
    let binds = |i: usize| tests.get(i).is_some_and(|t| matches!(t.kind(), N::Let | N::LetChain));
    for (i, pair) in blocks.windows(2).enumerate() {
        if let [a, b] = *pair
            && !binds(i)
            && !binds(i + 1)
            && equal::blocks(a, b)
        {
            out.add("clippy::if_same_then_else", "this `if` has identical blocks", a.range());
        }
    }
}

// A local of a plain `let x = value`, with a type that holds no cell and is no mutable pointer. The setting can name a
// cell that counts as none.
fn stable(receiver: Node<'_>, cx: &Cx<'_>) -> bool {
    fn frozen(ty: &rsc_analysis::Ty, ignored: &[&str]) -> bool {
        use rsc_analysis::Ty;
        let cell = |module: &str, name: &str| {
            let named = |c| ignored.contains(&format!("{c}::{module}::{name}").as_str());
            !["std", "core"].iter().any(named)
        };
        match ty {
            Ty::Ref(mutable, inner) => !mutable && frozen(inner, ignored),
            Ty::Slice(inner) | Ty::Array(inner, _) => frozen(inner, ignored),
            Ty::Local(..) | Ty::Param(_) | Ty::Other(_) | Ty::Unknown | Ty::Std("*mut", _) => false,
            Ty::Std(name @ ("Cell" | "RefCell"), _) if cell("cell", name) => false,
            Ty::Std(name @ ("Mutex" | "RwLock"), _) if cell("sync", name) => false,
            Ty::Tuple(parts) | Ty::Std(_, parts) => parts.iter().all(|p| frozen(p, ignored)),
        }
    }
    let ignored = cx.config.strings("ignore-interior-mutability");
    let at = receiver.range().start;
    let Some(typed) = cx.inner.filter(|_| identifier(receiver)).and_then(|f| cx.typed(f)) else {
        return false;
    };
    let locals = typed.locals();
    let fixed =
        |l: &rsc_analysis::Local| l.value.is_some() && !slice(receiver, 0..l.name.start).trim_end().ends_with("mut");
    locals.at(at).and_then(|i| locals.get(i)).is_some_and(fixed)
        && typed.ty(receiver).is_some_and(|t| frozen(&t, &ignored))
}

fn conditional<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let (Some((test, yes, no)), Some(item)) = (branches(n), cx.top) else {
        return;
    };
    let place = Place::of(cx, n);
    let typed = cx.inner.and_then(|f| cx.typed(f));
    // Let chains need Rust 2024 and Rust 1.88.
    let chains = n.edition() >= rsc_syntax::Edition::E2024 && cx.minor >= 88;
    let binding = matches!(test.kind(), N::Let | N::LetChain);
    let c = src(test);
    let Some(other) = no else {
        // The pinned `collapsible_if` joins an outer `if let` only where let chains are available (backtrace, ignore).
        if binding && !chains {
            return;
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
            } else if !binding
                && !matches!(place, Place::Else)
                && !c.contains('\n')
                && let Some(msg) = src(nested).strip_prefix("panic!(").and_then(|v| v.strip_suffix(')'))
            {
                out.add(
                    "clippy::manual_assert",
                    "only a `panic!` in `if`-then statement",
                    n.range(),
                )
                .replace(
                    MACHINE,
                    place.statement(format_args!("assert!({}, {msg});", Text::of(test, typed).not())),
                );
            }
        }
        return;
    };
    if let Some((next, greater, equal)) = branches(other) {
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
    let mut invert = |message: &'static str, positive: &str| {
        out.add("clippy::if_not_else", message, cx.span(n))
            .replace(MACHINE, format!("if {positive} {} else {}", src(other), src(yes)));
    };
    if test.kind() == N::Prefix
        && let Some(positive) = c.strip_prefix('!')
    {
        invert("unnecessary boolean `not` operation", positive);
    } else if let Some((a, b)) = unequal(item, test) {
        invert("unnecessary `!=` operation", &format!("{} == {}", src(a), src(b)));
    }
    // Clippy reports only the first `if` of a chain.
    if !binding && !matches!(place, Place::Else) {
        optional(cx, n, (test, yes, other), out);
    }
    if !binding && !comment(n, n.range()) {
        literals(cx, n, (test, yes, other), place, typed, out);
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
                cx.span(n),
            );
            if let Some(Ty::Std(name, _)) = typed.and_then(|t| t.ty(a))
                && INTEGERS.contains(&name)
            {
                replace_value(hit, test, || place.value(format_args!("{name}::from({c})")));
            }
        }
        (true, x, "false") if a.kind() == N::Path || a.method_receiver().is_some() => {
            let left = if disjunction(test) { receiver(test) } else { c.into() };
            let text = match place {
                Place::Operand => format!("({left} && {x})"),
                _ => place.value(format_args!("{left} && {x}")),
            };
            out.add(
                "clippy::ifs_as_logical_ops",
                "`if` expression that could be written as a logical && expression",
                cx.span(n),
            )
            .replace(MACHINE, text);
        }
        _ => {}
    }
}

// The pinned `needless_bool` and `needless_bool_assign`: both branches give, return or assign `true` or `false`.
fn literals(
    cx: &Cx<'_>,
    n: Node<'_>,
    (test, yes, other): (Node<'_>, Node<'_>, Node<'_>),
    place: Place,
    typed: Option<&Typed<'_>>,
    out: &mut Output,
) {
    let text = |positive: bool| {
        let text = Text::of(test, typed);
        if positive { text } else { text.not() }
    };
    let span = || cx.span(n);
    // Whether the branch returns, and its value.
    let form = |block: Node<'_>| {
        let value = only(block);
        if word(value, "return") {
            Some((true, truth(one(value)?)?))
        } else {
            Some((false, truth(block)?))
        }
    };
    if let (Some((returns, a)), Some((same, b))) = (form(yes), form(other))
        && returns == same
    {
        if a == b {
            let message = format!("this if-then-else expression will always return {a}");
            out.add(NEEDLESS_BOOL, message, span());
            return;
        }
        let message = "this if-then-else expression returns a bool literal";
        let hit = out.add(NEEDLESS_BOOL, message, span());
        replace_value(hit, test, || {
            let text = text(a);
            match place {
                _ if returns => place.value(format_args!("return {text}")),
                Place::Operand => text.enclosed().into_owned(),
                // A statement that starts with a block would end after that block.
                Place::Statement if block_like_left(bare(test)) => text.enclosed().into_owned(),
                _ => place.value(text),
            }
        });
        return;
    }
    let assigned = |block| op(only(block), "=").and_then(|(place, value)| Some((place, truth(value)?)));
    if let (Some((x, a)), Some((y, b))) = (assigned(yes), assigned(other))
        && equal::code(x, y)
    {
        let x = src(x);
        let text = if a == b {
            format!("{}; {x} = {a};", text(true))
        } else {
            format!("{x} = {};", text(a))
        };
        out.add(
            "clippy::needless_bool_assign",
            "this if-then-else expression assigns a bool literal",
            span(),
        )
        .replace(MACHINE, place.statement(text));
    }
}
