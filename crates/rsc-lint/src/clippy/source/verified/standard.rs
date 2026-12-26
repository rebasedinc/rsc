use super::*;
use rsc_analysis::Ty;

pub(super) const ROWS: &[Row] = &[
    Row(&["clippy::non_std_lazy_statics"], Check::Node(&[Form::Static], lazy)),
    Row(&["clippy::manual_is_ascii_check"], Check::Node(&[Form::Macro], ascii)),
    Row(&["clippy::manual_take"], Check::Node(&[Form::If], taken)),
    Row(
        &["clippy::pathbuf_init_then_push", "clippy::read_zero_byte_vec"],
        Check::Node(&[Form::Statement], pushed),
    ),
    Row(
        &["clippy::manual_instant_elapsed", "clippy::unchecked_time_subtraction"],
        Check::Node(&[Form::Binary], subtracted),
    ),
    Row(
        &["clippy::manual_main_separator_str"],
        Check::Node(&[Form::Prefix], |_, n, out| {
            if src(n) == "&std::path::MAIN_SEPARATOR.to_string()" {
                out.add(
                    "clippy::manual_main_separator_str",
                    "taking a reference on `std::path::MAIN_SEPARATOR` conversion to `String`",
                    n.range(),
                )
                .replace(MACHINE, "std::path::MAIN_SEPARATOR_STR");
            }
        }),
    ),
    Row(
        &[
            "clippy::non_octal_unix_permissions",
            "clippy::permissions_set_readonly_false",
        ],
        Check::Body(&[Form::Call, Form::Method], permissions),
    ),
    Row(
        &["clippy::bufreader_stdin", "clippy::duration_suboptimal_units"],
        Check::Node(&[Form::Call], call),
    ),
    Row(
        &[
            "clippy::explicit_write",
            "clippy::ineffective_open_options",
            "clippy::zombie_processes",
        ],
        Check::Node(&[Form::Method], chained),
    ),
];

fn lazy<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some(r) = child(i, N::Type)
        .filter(|t| src(*t).starts_with("once_cell::sync::Lazy<"))
        .and_then(|t| sub(t, "once_cell::sync::Lazy"))
    else {
        return;
    };
    let hit = out.add(
        "clippy::non_std_lazy_statics",
        "this type has been superseded by `LazyLock` in the standard library",
        r.clone(),
    );
    // An accessor can expose the old type, even for a private static.
    if child(i, N::Visibility).is_none()
        && child(i, N::Attribute).is_none()
        && let Some(key) = name(i)
        && single_use(cx.root, key).is_some()
        && let Some(call) = child(i, N::Postfix)
        && let Some(init) = direct_call(call, "once_cell::sync::Lazy::new")
        && init.kind() == N::Path
        && let Some(constructor) = first(call)
    {
        hit.parts(
            MACHINE,
            vec![
                (r, "std::sync::LazyLock".into()),
                (constructor.range(), "std::sync::LazyLock::new".into()),
            ],
        );
    }
}

fn ascii<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some(key) = src(n)
        .strip_prefix("matches!(")
        .and_then(|s| s.strip_suffix(",'a'..='z')"))
        && cx.inner.and_then(|f| ty(f, key)) == Some("char")
    {
        out.add(
            "clippy::manual_is_ascii_check",
            "manual check for common ascii range",
            n.range(),
        )
        .replace(MACHINE, format!("{key}.is_ascii_lowercase()"));
    }
}

fn taken<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if let Some((c, body, Some(other))) = branches(n)
        && src(other) == "{false}"
        && src(body) == format!("{{{}=false;true}}", src(c))
        && cx.inner.and_then(|f| ty(f, src(c))) == Some("bool")
    {
        out.add("clippy::manual_take", "manual implementation of `mem::take`", n.range())
            .replace(MACHINE, format!("std::mem::take(&mut {})", src(c)));
    }
}

// A new local that the next statement of its block fills or reads.
fn pushed<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some((pattern, value)) = binding(n) else { return };
    let Some(key) = src(pattern).strip_prefix("mut ") else {
        return;
    };
    let after = |s: &Node<'_>| s.range().start >= n.range().end;
    let block = cx.parents(n).next();
    let Some(next) = block.and_then(|b| b.child_nodes().find(after)) else {
        return;
    };
    let Some(then) = one(next) else { return };
    if src(value).starts_with("Vec::with_capacity(")
        && let Some(read) = method(then, "unwrap")
        && method(read, "read").is_some()
        && arg(read).is_some_and(|a| src(a) == format!("&mut {key}"))
    {
        out.add(
            "clippy::read_zero_byte_vec",
            "reading zero byte data to `Vec`",
            read.range(),
        );
    }
    if src(value) == "std::path::PathBuf::new()" && method(then, "push").is_some_and(|x| src(x) == key) {
        let hit = out.add(
            "clippy::pathbuf_init_then_push",
            "calls to `push` immediately after creation",
            n.range().start..next.range().end,
        );
        if let Some(path) = arg(then)
            && path.kind() == N::Literal
            && src(path).starts_with('"')
            && [n, next].iter().all(|s| nodes(*s, N::Attribute).next().is_none())
        {
            hit.edit(
                value.range().start..next.range().end,
                REVIEW,
                format!("std::path::PathBuf::from({});", src(path)),
            );
        }
    }
}

fn subtracted<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some((a, z)) = op(n, "-") else { return };
    let instant = |v: Node<'_>| cx.inner.and_then(|f| ty(f, src(v))) == Some("Instant");
    if src(a) == "Instant::now()" && instant(z) {
        out.add(
            "clippy::manual_instant_elapsed",
            "manual implementation of `Instant::elapsed`",
            n.range(),
        )
        .replace(MACHINE, format!("{}.elapsed()", src(z)));
    }
    if src(z).starts_with("Duration::") && instant(a) {
        out.add(
            "clippy::unchecked_time_subtraction",
            "unchecked subtraction of a `Duration`",
            n.range(),
        )
        .replace(MACHINE, format!("{}.checked_sub({}).unwrap()", src(a), src(z)));
    }
}

// Another type can have a method with one of these names.
fn permissions<'a>(body: &Body<'a>, n: Node<'a>, out: &mut Output) {
    let own = |r| body.typed.ty(r).map(|ty| ty.peeled().clone());
    let permissions = Some(Ty::Std("Permissions", Vec::new()));
    let mode = match method_name(n) {
        Some("mode") => n.method_receiver().and_then(own) == Some(Ty::Std("OpenOptions", Vec::new())),
        Some("set_mode") => n.method_receiver().and_then(own) == permissions,
        Some("set_readonly") => {
            if arg(n).is_some_and(|v| src(unwrapped(v)) == "false")
                && n.method_receiver().and_then(|r| body.typed.ty(r)) == permissions
            {
                out.add(
                    "clippy::permissions_set_readonly_false",
                    "call to `set_readonly` with argument `false`",
                    n.range(),
                );
            }
            false
        }
        Some(_) => false,
        None => first(n)
            .filter(|p| leaf(*p) == Some("from_mode"))
            .is_some_and(|p| Some(body.typed.qualifier(p)) == permissions),
    };
    let decimal = |v: &Node<'_>| v.kind() == N::Literal && !src(*v).starts_with("0o") && !src(*v).starts_with("0b");
    if let Some(v) = arg(n).filter(|v| mode && decimal(v)) {
        out.add(
            "clippy::non_octal_unix_permissions",
            "using a non-octal value to set unix file permissions",
            v.range(),
        )
        .replace(MACHINE, format!("0o{}", src(v)));
    }
}

fn call<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if direct_call(n, "std::io::BufReader::new").is_some_and(|x| src(x) == "std::io::stdin()") {
        out.add(
            "clippy::bufreader_stdin",
            "wrapping already buffered `Stdin` into a `BufReader`",
            n.range(),
        )
        .replace(REVIEW, "std::io::stdin().lock()");
    }
    if let Some(x) = direct_call(n, "Duration::from_secs")
        && let Some(secs) = integer(x)
        && secs >= 3600
        && secs.is_multiple_of(60)
        && !secs.is_multiple_of(3600)
        && let Some(r) = token(n, "from_secs")
    {
        out.add(
            "clippy::duration_suboptimal_units",
            "constructing a `Duration` using a smaller unit when a larger unit would be more readable",
            n.range(),
        )
        .since(91)
        .parts(
            MACHINE,
            vec![(r, "from_mins".into()), (x.range(), (secs / 60).to_string())],
        );
    }
}

fn chained<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    if method(n, "append").is_some()
        && src(n).ends_with(".write(true).append(true)")
        && let Some(r) = sub(n, ".write(true)")
    {
        out.add(
            "clippy::ineffective_open_options",
            "unnecessary use of `.write(true)` because there is `.append(true)`",
            r,
        )
        .replace(MACHINE, "");
    }
    if let Some(v) = method(n, "unwrap") {
        if let Some(args) = src(v)
            .strip_prefix("writeln!(std::io::stdout(),")
            .and_then(|s| s.strip_suffix(')'))
        {
            out.add(
                "clippy::explicit_write",
                "use of `writeln!(stdout(), ...).unwrap()`",
                n.range(),
            )
            .replace(MACHINE, format!("println!({args})"));
        }
        // Clippy reports a child that the statement drops at once. A bound child needs its uses.
        let dropped = |s: Node<'_>| {
            s.kind() == N::Statement
                && (src(s).ends_with(';') && !word(s, "let") || binding(s).is_some_and(|(p, _)| src(p) == "_"))
        };
        if method(v, "spawn").is_some()
            && src(v).starts_with("std::process::Command::new(")
            && cx.parents(n).next().is_some_and(dropped)
        {
            let end = n.range().end;
            out.add(
                "clippy::zombie_processes",
                "spawned process is never `wait()`ed on",
                n.range(),
            )
            .edit(end..end, REVIEW, ".wait()");
        }
    }
}
