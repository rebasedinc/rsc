use rsc_analysis::{LocalKind, Typed};

use super::*;

pub(super) fn run(
    root: Node<'_>,
    out: &mut Output,
    sizes: &[(&str, u64)],
    limit: u64,
    held: &[&str],
    exports: Exports<'_>,
) {
    let mut late = Output::default();
    let mut types = Inferred::new(exports);
    // A method and a function of an inline module have bodies too.
    for (i, top) in units(root) {
        if word(i, "impl")
            && let Some(t) = child(i, N::Type)
        {
            if src(t) == "Send"
                && let Some(ty) = i.child_nodes().filter(|x| x.kind() == N::Type).nth(1)
                && let Some(def) = items(root).find(|x| name(*x) == Some(src(ty)))
                && let Some(f) = fields(def).find(|f| src(*f).starts_with("Rc<"))
            {
                out.add(
                    "clippy::non_send_fields_in_send_ty",
                    format!("some fields in `{}` are not safe to be sent to another thread", src(ty)),
                    i.range(),
                )
                .also(f.range());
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
            for f in items(i).filter(|f| word(*f, "async") && tail(*f).is_some_and(|x| integer(x).is_some())) {
                late.add(
                    "clippy::unused_async_trait_impl",
                    "unused `async` for async trait impl function with no `.await` statements",
                    f.range(),
                );
            }
        }
        if !function(i) {
            continue;
        }
        let Some(b) = child(i, N::Block) else { continue };
        if word(i, "async") {
            if let Some(suspend) = token(b, "await") {
                if let Some(p) = params(i).find(|p| src(*p).contains("&RefCell<")).and_then(first) {
                    out.add(
                        "clippy::future_not_send",
                        "future cannot be sent between threads safely",
                        start_of(b),
                    )
                    .also(p.range());
                }
                for (p, v) in b
                    .child_nodes()
                    .filter_map(binding)
                    .filter(|(p, _)| p.range().end < suspend.start)
                {
                    if !occurrences(b, src(p)).any(|r| r.start > suspend.end) {
                        continue;
                    }
                    if src(v).ends_with(".lock().unwrap()") {
                        out.add(
                            "clippy::await_holding_lock",
                            "this `MutexGuard` is held across an await point",
                            p.range(),
                        )
                        .also(suspend.clone());
                    }
                    // `borrow` of another type, such as the `Borrow` trait, gives no guard.
                    if method(v, "borrow").is_some_and(|r| ty(i, src(r)).is_some_and(|t| t.contains("RefCell<"))) {
                        out.add(
                            "clippy::await_holding_refcell_ref",
                            "this `RefCell` reference is held across an await point",
                            p.range(),
                        )
                        .also(suspend.clone());
                    }
                    if src(v) == "String::new()" && held.contains(&"std::string::String") {
                        out.add(
                            "clippy::await_holding_invalid_type",
                            "holding a disallowed type across an await point `std::string::String`",
                            p.range(),
                        );
                    }
                }
            } else if top {
                // A method of a trait implementation keeps the `async` of the trait. Clippy skips each method here.
                late.add(
                    "clippy::unused_async",
                    "unused `async` for function with no await statements",
                    i.range(),
                );
            }
        } else if top
            && let Some(t) = child(i, N::Type)
            && let Some(output) = src(t)
                .strip_prefix("impl std::future::Future<Output=")
                .and_then(|s| s.strip_suffix('>'))
            && let Some(e) = inner(b)
            && word(e, "async")
            && let Some(body) = child(e, N::Block)
        {
            if let Some((p, _)) = body
                .child_nodes()
                .filter_map(binding)
                .find(|(_, v)| direct_call(*v, "Rc::new").is_some())
                && let Some(r) = token(body, "await")
                && occurrences(body, src(p)).any(|x| x.start > r.end)
            {
                out.add(
                    "clippy::future_not_send",
                    "future cannot be sent between threads safely",
                    t.range(),
                )
                .also(r)
                .also(p.range());
            }
            if let Some((head, _)) = src(i).split_once("->") {
                let sig = signature(i);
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
        for n in b.descendants() {
            if let Some((p, v)) = binding(n) {
                if src(p) == "_" {
                    let known = |f| types.of(f).map(|t| future(v, f, t, exports));
                    // A stated type shows that the author knows what the statement drops.
                    if child(n, N::Type).is_none() && holder(i, n.range().start).and_then(known) == Some(true) {
                        out.add(
                            "clippy::let_underscore_future",
                            "non-binding `let` on a future",
                            n.range(),
                        );
                    }
                    // Clippy reports a guard of `parking_lot`. rustc reports the guard of `std` with its own lint.
                    if method(v, "lock").is_some_and(|r| parking(root, b, i, src(r))) {
                        out.add(
                            "clippy::let_underscore_lock",
                            "non-binding `let` on a synchronization lock",
                            n.range(),
                        );
                    }
                } else if src(v).ends_with(".lock().unwrap()")
                    && two_uses(b, src(p)).is_some()
                    && src(b).contains(&format!("{}.len()", src(p)))
                    && b.child_nodes().count() > 2
                {
                    out.add(
                        "clippy::significant_drop_tightening",
                        "temporary with significant `Drop` can be early dropped",
                        p.range(),
                    )
                    .also(b.range());
                }
            }
            if direct_call(n, "Arc::new").is_some_and(|v| direct_call(v, "RefCell::new").is_some()) {
                out.add(
                    "clippy::arc_with_non_send_sync",
                    "usage of an `Arc` that is not `Send` and `Sync`",
                    n.range(),
                );
            }
            if n.kind() == N::Postfix
                && src(n).ends_with(".await")
                && let Some(v) = first(n)
                && let Some((_, size)) = sizes
                    .iter()
                    .find(|(key, sz)| *sz >= limit && src(v) == format!("{key}()"))
            {
                out.add(
                    "clippy::large_futures",
                    format!("large future with a size of {size} bytes"),
                    v.range(),
                )
                .replace(UNSPECIFIED, format!("Box::pin({})", src(v)));
            }
            if n.kind() == N::Expression
                && word(n, "async")
                && let Some(f) = holder(i, n.range().start)
                && let Some(typed) = types.of(f)
            {
                awaits(n, f, typed, exports, out);
                yields(n, f, typed, exports, out);
            }
            if root.edition() == rsc_syntax::Edition::E2021
                && let Some((c, _, Some(other))) = branches(n)
                && c.kind() == N::Let
                && let Some(lock) = arg(c).and_then(|v| method(v, "lock"))
                && let Some(second) = nodes(other, N::Postfix)
                    .filter_map(|v| method(v, "lock"))
                    .find(|v| src(*v) == src(lock))
            {
                out.add(
                    "clippy::if_let_mutex",
                    "calling `Mutex::lock` inside the scope of another `Mutex::lock` causes a deadlock",
                    n.range(),
                )
                .also(lock.range())
                .also(second.range());
            }
        }
    }
    late.0
        .sort_by_key(|r| r.finding.rule != "clippy::unused_async_trait_impl");
    out.0.extend(late.0);
}

// The value of a block, which its last statement gives.
fn result(block: Node<'_>) -> Option<Node<'_>> {
    let last = block.child_nodes().last().filter(|s| s.kind() == N::Statement)?;
    let ends = !word(last, ";") && !word(last, "let") && child(last, N::Attribute).is_none();
    ends.then(|| last.child_nodes().last()).flatten()
}

// Whether an expression is an `async` block.
fn block(n: Node<'_>) -> bool {
    n.kind() == N::Expression && word(n, "async") && !word(n, "|")
}

// Whether a value certainly is a future: an `async` block, a call of an `async` function of the crate, a value whose
// type implements or states `Future`, or a local that holds one of these.
fn future(value: Node<'_>, f: Node<'_>, typed: &Typed<'_, '_>, exports: Exports<'_>) -> bool {
    let certain = |v: Node<'_>| {
        let callee = first(v).filter(|p| v.kind() == N::Postfix && word(v, "(") && p.kind() == N::Path);
        let started = callee
            .and_then(|path| typed.function(path))
            .and_then(|(file, start)| exports.definition(file, start))
            .is_some_and(|d| word(d, "async"));
        let named = |t: &String| matches!(&**t, "std::future::Future" | "core::future::Future");
        let implemented = |t| {
            exports
                .types
                .is_some_and(|types| types.implements(&t, "future::Future"))
        };
        block(v) || started || typed.traits(v).iter().any(named) || typed.ty(v).is_some_and(implemented)
    };
    let mut value = unwrapped(value);
    // Each step enters a child, so the depth of the tree bounds the loop.
    while value.kind() == N::Block
        && let Some(last) = result(value)
    {
        value = unwrapped(last);
    }
    if certain(value) {
        return true;
    }
    let locals = typed.locals();
    let bytes = locals
        .at(value.range().start)
        .filter(|_| value.kind() == N::Path)
        .and_then(|i| locals.get(i)?.value.clone());
    bytes.is_some_and(|r| f.descendants().find(|v| v.range() == r).is_some_and(certain))
}

// The pinned `redundant_async_block`: the block only awaits one future, so the future can replace it. The block must own
// each value that it captures, and an effect of the expression before `.await` must stay in the block.
fn awaits(n: Node<'_>, f: Node<'_>, typed: &Typed<'_, '_>, exports: Exports<'_>, out: &mut Output) {
    let Some(mut at) = child(n, N::Block).filter(|_| !word(n, "|")) else {
        return;
    };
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
        // A block without `move` borrows a value that is `Copy`. An `impl` type can state that bound.
        let copied = || {
            let locals = typed.locals();
            let bytes = locals.at(inner.range().start).and_then(|i| locals.get(i)?.ty.clone());
            bytes.is_some_and(|r| slice(n, r).contains("Copy")) || typed.ty(inner).is_some_and(|t| typed.copy(&t))
        };
        let plain = place(inner) && matches!(inner.kind(), N::Path | N::Postfix);
        plain && future(inner, f, typed, exports) && (word(n, "move") || !copied())
    };
    if redundant {
        out.add(
            "clippy::redundant_async_block",
            "this async expression only awaits a single future",
            references::spanned(f, n),
        )
        .replace(MACHINE, src(value).to_owned());
    }
}

// The pinned `async_yields_async`: the value of an `async` block or closure is a future that nothing awaits.
fn yields(n: Node<'_>, f: Node<'_>, typed: &Typed<'_, '_>, exports: Exports<'_>, out: &mut Output) {
    let Some(body) = n.child_nodes().last() else { return };
    let value = match body.kind() {
        N::Block => result(body),
        N::Path => word(n, "|").then_some(body),
        _ => None,
    };
    if let Some(value) = value.filter(|v| future(*v, f, typed, exports)) {
        let text = match unwrapped(value) {
            v if block(v) => src(value).into(),
            _ => receiver(value),
        };
        out.add(
            "clippy::async_yields_async",
            "an async construct yields a type which is itself awaitable",
            value.range(),
        )
        .also(body.range())
        .replace(REVIEW, format!("{text}.await"));
    }
}

// Whether the receiver of `lock` is a `parking_lot` lock: a parameter of that type, or a local that a constructor
// of `parking_lot` makes. A name that a `use` of `parking_lot` brings counts too.
fn parking(root: Node<'_>, body: Node<'_>, f: Node<'_>, key: &str) -> bool {
    let imported = nodes(root, N::Item).any(|u| word(u, "use") && src(u).contains("parking_lot"));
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
    ty(f, key).is_some_and(lock)
        || body
            .child_nodes()
            .filter_map(binding)
            .any(|(p, v)| src(p).trim_start_matches("mut ") == key && lock(src(v)))
}
