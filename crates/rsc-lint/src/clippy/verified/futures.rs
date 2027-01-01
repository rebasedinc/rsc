use rsc_analysis::{LocalKind, SelfKind, Ty, Typed};

use super::*;

pub(super) const ROWS: &[Row] = &[
    Row(
        "manual_noop_waker non_send_fields_in_send_ty",
        Check::Node(&[Form::Impl], implementation),
    ),
    Row("unused_async unused_async_trait_impl", Check::Node(&[Form::Fn], unused)),
    Row(
        "await_holding_invalid_type await_holding_lock await_holding_refcell_ref future_not_send",
        Check::Node(&[Form::Fn, Form::Async, Form::Closure], suspended),
    ),
    Row("future_not_send manual_async_fn", Check::Node(&[Form::Fn], returned)),
    Row(
        "let_underscore_future let_underscore_lock significant_drop_tightening",
        Check::Body(&[Form::Statement], bound_value),
    ),
    Row(
        "arc_with_non_send_sync",
        Check::Body(&[Form::Call], |_, n, out| {
            if direct_call(n, "Arc::new").is_some_and(|v| direct_call(v, "RefCell::new").is_some()) {
                out.add(
                    "clippy::arc_with_non_send_sync",
                    "usage of an `Arc` that is not `Send` and `Sync`",
                    n.range(),
                );
            }
        }),
    ),
    Row("redundant_async_block", Check::Body(&[Form::Async], awaits)),
    Row("async_yields_async", Check::Body(&[Form::Async, Form::Closure], yields)),
    Row("if_let_mutex", Check::Body(&[Form::If], locked)),
];

fn implementation<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let mut types = i.child_nodes().filter(|x| x.kind() == N::Type);
    let (Some(t), own) = (types.next(), types.next()) else {
        return;
    };
    if src(t) == "Send"
        && let Some(ty) = own
        && let Some(def) = items(cx.root).find(|x| name(*x) == Some(src(ty)))
        && fields(def).any(|f| src(f).starts_with("Rc<"))
    {
        out.add(
            "clippy::non_send_fields_in_send_ty",
            format!("some fields in `{}` are not safe to be sent to another thread", src(ty)),
            i.range(),
        );
    }
    if src(t) == "std::task::Wake"
        && items(i).any(|f| name(f) == Some("wake") && child(f, N::Block).is_some_and(|b| first(b).is_none()))
    {
        out.add(
            "clippy::manual_noop_waker",
            "manual implementation of a no-op waker",
            t.range(),
        );
    }
}

fn unused<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let Some(b) = child(f, N::Block).filter(|_| word(f, "async")) else {
        return;
    };
    // The driver also runs unused_async_trait_impl on inherent methods.
    if cx.item.is_none() {
        if token(b, "await").is_none() {
            out.add(
                "clippy::unused_async",
                "unused `async` for function with no await statements",
                f.range(),
            );
        }
    } else if let Some(owner) = cx.item.filter(|i| form(*i) == Form::Impl)
        && let Some(value) = inner(b).filter(|x| integer(*x).is_some())
    {
        let hit = out.add(
            "clippy::unused_async_trait_impl",
            "unused `async` for async trait impl function with no `.await` statements",
            declared(f),
        );
        if let Some(parts) = ready(cx, owner, f, value) {
            hit.parts(REVIEW, parts);
        }
    }
}

// The replacement evaluates the result at the call. Keep it to a literal and no owned arguments.
fn ready(cx: &Cx<'_>, owner: Node<'_>, f: Node<'_>, value: Node<'_>) -> Option<Vec<(Span, String)>> {
    use rsc_resolve::Named;
    let ty = child(f, N::Type).filter(|t| integer_type(src(*t)))?;
    let library = cx.krate.facts.library()?;
    let named = |name| cx.krate.facts.named(cx.file, f.range().start, &[name], false);
    if params(f).any(|p| src(p) != "&self")
        || [owner, f].iter().any(|i| child(*i, N::Generics).is_some())
        || matches::commented(f)
        || !cx.implicit_prelude(f)
        || !matches!(named(library), Some(Named::Foreign(path)) if path == library)
    {
        return None;
    }
    let imported = match named("Future") {
        Some(Named::Foreign(path)) => matches!(path.as_str(), "std::future::Future" | "core::future::Future"),
        Some(Named::Free) => f.edition() == rsc_syntax::Edition::E2024,
        _ => false,
    };
    let prefix = if imported {
        String::new()
    } else {
        format!("{library}::future::")
    };
    let head = declared(f).start;
    let (before, _) = slice(f, head..ty.range().start).rsplit_once("->")?;
    let start = head + before.trim_end().len();
    let mut words = tokens(f);
    let (_, keyword) = words.find(|(word, r)| *word == "async" && r.start >= head)?;
    let ("fn", next) = words.next()? else { return None };
    Some(vec![
        (keyword.start..next.start, String::new()),
        (
            start..ty.range().end,
            format!(" -> impl {prefix}Future<Output = {}>", src(ty)),
        ),
        (value.range(), format!("{library}::future::ready({})", src(value))),
    ])
}

/// A suspension belongs to the innermost future. A guard belongs to its block, even without a later use.
fn suspended<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let Some(b) = child(f, N::Block).filter(|_| word(f, "async")) else {
        return;
    };
    let own = |n| !cx.between(b, n).any(|p| p.kind() == N::Item || closure(p)) && cx.active(n);
    let mut waits: Vec<_> = nodes(b, N::Postfix)
        .filter(|n| word(*n, "await") && own(*n))
        .map(|n| n.range().end)
        .collect();
    if waits.is_empty() {
        return;
    }
    if function(f) && params(f).any(|p| src(p).contains("&RefCell<")) {
        out.add(
            "clippy::future_not_send",
            "future cannot be sent between threads safely",
            start_of(b),
        );
    }
    let Some(typed) = function(f).then_some(f).or(cx.inner).and_then(|owner| cx.typed(owner)) else {
        return;
    };
    let locals = typed.locals();
    if locals.partial() {
        return;
    }
    waits.sort_unstable();
    let denied = cx.config.paths("await-holding-invalid-types");
    for statement in nodes(b, N::Statement) {
        let Some((pattern, value)) = binding(statement) else {
            continue;
        };
        let end = statement.range().end;
        let Some(&wait) = waits.get(waits.partition_point(|&at| at <= end)) else {
            continue;
        };
        if !own(statement)
            || !cx
                .parents(statement)
                .next()
                .is_some_and(|scope| scope.range().end >= wait)
        {
            continue;
        }
        let Some((name, index)) = locals.within(pattern.range()).next() else {
            continue;
        };
        if !locals
            .get(index)
            .is_some_and(|local| local.value == Some(value.range()))
        {
            continue;
        }
        let Some(ty) = typed.place(name.start, slice(pattern, name), &[]) else {
            continue;
        };
        let (rule, message): (_, Cow<'static, str>) = match &ty {
            Ty::Std("MutexGuard" | "RwLockReadGuard" | "RwLockWriteGuard", _) => (
                "clippy::await_holding_lock",
                "this `MutexGuard` is held across an await point".into(),
            ),
            Ty::Std("Ref" | "RefMut", _) => (
                "clippy::await_holding_refcell_ref",
                "this `RefCell` reference is held across an await point".into(),
            ),
            _ if !denied.is_empty() => {
                let Some(path) = ty.path().filter(|path| denied.iter().any(|t| t.path == *path)) else {
                    continue;
                };
                (
                    "clippy::await_holding_invalid_type",
                    format!("holding a disallowed type across an await point `{path}`").into(),
                )
            }
            _ => continue,
        };
        // A by-value use can move or drop the guard. A later binding of the same spelling has another index.
        let borrowed = |part: Span| {
            let Some(path) = cx.holding(&part) else { return false };
            let receiver = cx.enclosed(path);
            let mut parents = cx.parents(receiver);
            let Some(n) = parents.next() else { return false };
            n.kind() == N::Prefix && child(n, N::Operator).is_some_and(|op| matches!(src(op), "&" | "*"))
                || parents.next().is_some_and(|call| {
                    call.method_receiver().is_some_and(|r| r.range() == receiver.range())
                        && method_name(call)
                            .and_then(|method| typed.receives(&ty, method))
                            .is_some_and(|kind| kind != SelfKind::Value)
                })
        };
        if locals
            .within(end..wait)
            .all(|(part, used)| used != index || borrowed(part))
        {
            out.add(rule, message, pattern.range());
        }
    }
}

/// A function that gives an `async` block.
fn returned<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let Some(b) = child(f, N::Block).filter(|_| cx.item.is_none() && !word(f, "async")) else {
        return;
    };
    let Some(t) = child(f, N::Type) else { return };
    let output = src(t)
        .strip_prefix("impl std::future::Future<Output=")
        .and_then(|s| s.strip_suffix('>'));
    let (Some(output), Some(body)) = (
        output,
        inner(b)
            .filter(|e| form(*e) == Form::Async)
            .and_then(|e| child(e, N::Block)),
    ) else {
        return;
    };
    let mut held = body.child_nodes().filter_map(binding);
    if let Some((p, _)) = held.find(|(_, v)| direct_call(*v, "Rc::new").is_some())
        && let Some(r) = token(body, "await")
        && occurrences(body, src(p)).any(|x| x.start > r.end)
    {
        out.add(
            "clippy::future_not_send",
            "future cannot be sent between threads safely",
            t.range(),
        );
    }
    if let Some((head, _)) = src(f).split_once("->") {
        let sig = signature(f);
        out.add(
            "clippy::manual_async_fn",
            "this function can be simplified using the `async fn` syntax",
            sig.clone(),
        )
        .parts(
            MACHINE,
            vec![
                (sig, format!("async {} -> {output}", head.trim_end())),
                (b.range(), src(body).into()),
            ],
        );
    }
}

fn bound_value<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some((p, v)) = binding(n) else { return };
    let block = child(body.function, N::Block);
    if src(p) == "_" {
        // A stated type shows that the author knows what the statement drops.
        if child(n, N::Type).is_none() && future(v, body.typed) {
            out.add(
                "clippy::let_underscore_future",
                "non-binding `let` on a future",
                n.range(),
            );
        }
        // Clippy reports a guard of `parking_lot`. rustc reports the guard of `std` with its own lint.
        if method(v, "lock").is_some_and(|r| parking(body, block, src(r))) {
            out.add(
                "clippy::let_underscore_lock",
                "non-binding `let` on a synchronization lock",
                n.range(),
            );
        }
    } else if identifier(p)
        && method(v, "unwrap").and_then(|r| method(r, "lock")).is_some()
        && body.standard(v) == Some("MutexGuard")
        && let Some(b) = body.parents(n).next().filter(|b| b.kind() == N::Block)
        && let Some((_, use_at)) = two_uses(b, src(p))
    {
        let mut rest = b.child_nodes().filter(|s| s.range().start >= n.range().end);
        let Some(read) = rest.find(|s| s.range().contains(&use_at.start)) else {
            return;
        };
        let Some((name, len)) = binding(read) else { return };
        if rest.next().is_none() || arg(len).is_some() || method(len, "len").is_none_or(|r| r.range() != use_at) {
            return;
        }
        let hit = out.add(
            "clippy::significant_drop_tightening",
            "temporary with significant `Drop` can be early dropped",
            p.range(),
        );
        // Never move a read over another statement or remove a name captured by a format string.
        if identifier(name)
            && body.standard(len) == Some("usize")
            && slice(b, n.range().end..read.range().start).trim().is_empty()
            && !slice(b, read.range().end..b.range().end).contains(src(p))
            && [n, read]
                .iter()
                .all(|s| child(*s, N::Attribute).is_none() && child(*s, N::Type).is_none() && !matches::commented(*s))
        {
            let text = format!("\n{}let {} = {}.len();", indent(n), src(name), src(v));
            hit.parts(REVIEW, vec![(n.range(), text), (read.range(), String::new())]);
        }
    }
}

fn locked<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    if body.root.edition() == rsc_syntax::Edition::E2021
        && let Some((c, _, Some(other))) = branches(n)
        && c.kind() == N::Let
        && let Some(lock) = arg(c).and_then(|v| method(v, "lock"))
        && nodes(other, N::Postfix)
            .filter_map(|v| method(v, "lock"))
            .any(|v| src(v) == src(lock))
    {
        out.add(
            "clippy::if_let_mutex",
            "calling `Mutex::lock` inside the scope of another `Mutex::lock` causes a deadlock",
            n.range(),
        );
    }
}

// Whether an expression is an `async` block.
fn block(n: Node<'_>) -> bool {
    n.kind() == N::Expression && word(n, "async") && !word(n, "|")
}

// Whether the type of a value implements `Future`.
fn future(value: Node<'_>, typed: &Typed<'_>) -> bool {
    typed
        .ty(value)
        .is_some_and(|ty| typed.holds(&ty, "future::Future") == Some(true))
}

// The pinned `redundant_async_block`: the block only awaits one future, so the future can replace it. The block must own
// each value that it captures, and an effect of the expression before `.await` must stay in the block.
fn awaits<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let typed = body.typed;
    let Some(mut at) = child(n, N::Block) else { return };
    // Each step enters a child, so the depth of the tree bounds the loop.
    while at.kind() == N::Block
        && let Some(value) = result(at).filter(|_| one(at).is_some())
    {
        at = value;
    }
    let Some(value) = first(at).filter(|_| at.kind() == N::Postfix && word(at, "await")) else {
        return;
    };
    let outer = |block: Node<'_>| {
        let range = block.range();
        typed.locals().within(range.clone()).any(|(_, i)| {
            let local = typed.locals().get(i);
            local.is_some_and(|l| {
                matches!(l.kind, LocalKind::Parameter | LocalKind::Binding) && !range.contains(&l.name.start)
            })
        })
    };
    let owns = |block: Node<'_>| word(block, "move") || !outer(block);
    let inner = unwrapped(value);
    let redundant = if inner.kind() == N::Expression {
        block(inner) && owns(n) && owns(inner)
    } else {
        // A block without `move` borrows a value that is `Copy`.
        let copied = || typed.ty(inner).is_some_and(|t| typed.copy(&t));
        let plain = place(inner) && matches!(inner.kind(), N::Path | N::Postfix);
        plain && future(inner, typed) && (word(n, "move") || !copied())
    };
    if redundant {
        out.add(
            "clippy::redundant_async_block",
            "this async expression only awaits a single future",
            body.span(n),
        )
        .replace(MACHINE, src(value).to_owned());
    }
}

// The pinned `async_yields_async`: the value of an `async` block or closure is a future that nothing awaits.
fn yields<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let Some(own) = n.child_nodes().last().filter(|_| word(n, "async")) else {
        return;
    };
    let value = match own.kind() {
        N::Block => result(own),
        N::Path => word(n, "|").then_some(own),
        _ => None,
    };
    if let Some(value) = value.filter(|v| future(*v, body.typed)) {
        let text = match unwrapped(value) {
            v if block(v) => src(value).into(),
            _ => receiver(value),
        };
        out.add(
            "clippy::async_yields_async",
            "an async construct yields a type which is itself awaitable",
            value.range(),
        )
        .replace(REVIEW, format!("{text}.await"));
    }
}

// Whether the receiver of `lock` is a `parking_lot` lock: a parameter of that type, or a local that a constructor
// of `parking_lot` makes. A name that a `use` of `parking_lot` brings counts too.
fn parking(body: &Body<'_>, block: Option<Node<'_>>, key: &str) -> bool {
    let uses = &body.krate.files[body.file].uses;
    let imported = uses.iter().any(|u| src(*u).contains("parking_lot"));
    let lock = |t: &str| {
        let t = t
            .trim_start_matches('&')
            .trim_start_matches("std::sync::Arc<")
            .trim_start_matches("Arc<");
        t.starts_with("parking_lot::")
            || imported
                && ["Mutex", "RwLock", "ReentrantMutex", "FairMutex"]
                    .iter()
                    .any(|k| t.starts_with(k))
    };
    ty(body.function, key).is_some_and(lock)
        || block
            .into_iter()
            .flat_map(|b| b.child_nodes())
            .filter_map(binding)
            .any(|(p, v)| src(p).trim_start_matches("mut ") == key && lock(src(v)))
}
