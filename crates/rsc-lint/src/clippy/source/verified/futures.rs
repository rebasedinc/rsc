use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, sizes: &[(&str, u64)], limit: u64, held: &[&str]) {
    let mut late = Output::default();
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
                    if first(v).is_some_and(|path| items(root).any(|f| word(f, "async") && name(f) == Some(src(path))))
                    {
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
                && let Some(body) = child(n, N::Block)
                && let Some(x) = inner(body)
            {
                if let Some(key) = src(x).strip_suffix(".await")
                    && first(x).is_some_and(|v| v.kind() == N::Path)
                {
                    out.add(
                        "clippy::redundant_async_block",
                        "this async expression only awaits a single future",
                        n.range(),
                    )
                    .replace(MACHINE, key.to_owned());
                } else if word(x, "async") {
                    out.add(
                        "clippy::async_yields_async",
                        "an async construct yields a type which is itself awaitable",
                        x.range(),
                    )
                    .also(body.range())
                    .replace(REVIEW, format!("{}.await", src(x)));
                }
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
