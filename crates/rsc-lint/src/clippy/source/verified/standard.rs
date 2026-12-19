use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, minor: u32) {
    io_other(root, minor, out);
    let mut late = Output::default();
    // A method and a function of an inline module have bodies too.
    for (i, _) in units(root) {
        if word(i, "static")
            && let Some(t) = child(i, N::Type)
            && src(t).starts_with("once_cell::sync::Lazy<")
            && let Some(r) = sub(t, "once_cell::sync::Lazy")
        {
            let hit = late.add(
                "clippy::non_std_lazy_statics",
                "this type has been superseded by `LazyLock` in the standard library",
                r.clone(),
            );
            // An accessor can expose the old type, even for a private static.
            if child(i, N::Visibility).is_none()
                && child(i, N::Attribute).is_none()
                && let Some(key) = name(i)
                && single_use(root, key).is_some()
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
        if !function(i) {
            continue;
        }
        let Some(b) = child(i, N::Block) else { continue };
        for n in b.child_nodes().filter_map(one) {
            // `read` and `write` of `std::io` take a buffer. The guards of a lock take no argument.
            if let Some(call) = method(n, "unwrap").filter(|c| arg(*c).is_some()) {
                if method(call, "read").is_some() {
                    out.add("clippy::unused_io_amount", "read amount is not handled", n.range());
                }
                if method(call, "write").is_some() {
                    out.add("clippy::unused_io_amount", "written amount is not handled", n.range());
                }
            }
        }
        for p in b.child_nodes().collect::<Vec<_>>().windows(2) {
            if let Some((pat, v)) = binding(p[0])
                && let Some(key) = src(pat).strip_prefix("mut ")
                && src(v).starts_with("Vec::with_capacity(")
                && let Some(read) = one(p[1]).and_then(|v| method(v, "unwrap"))
                && method(read, "read").is_some()
                && arg(read).is_some_and(|a| src(a) == format!("&mut {key}"))
            {
                out.add(
                    "clippy::read_zero_byte_vec",
                    "reading zero byte data to `Vec`",
                    read.range(),
                );
            }
        }
        for n in b.descendants() {
            if n.kind() == N::Expression {
                if let Some(key) = src(n)
                    .strip_prefix("matches!(")
                    .and_then(|s| s.strip_suffix(",'a'..='z')"))
                    && ty(i, key) == Some("char")
                {
                    out.add(
                        "clippy::manual_is_ascii_check",
                        "manual check for common ascii range",
                        n.range(),
                    )
                    .replace(MACHINE, format!("{key}.is_ascii_lowercase()"));
                }
                if let Some((c, body, other)) = branches(n) {
                    if let Some(x) = method(c, "starts_with")
                        && let Some(prefix) = arg(c)
                            .map(src)
                            .and_then(|x| x.strip_prefix('"'))
                            .and_then(|x| x.strip_suffix('"'))
                        && !prefix.contains('\\')
                        && let Some(p) =
                            nodes(body, N::Prefix).find(|s| src(*s) == format!("&{}[{}..]", src(x), prefix.len()))
                        // The pinned rule skips a target that the block changes, such as `line = &line[1..]`
                        // (chrono, ignore, pyo3-macros-backend).
                        && !nodes(body, N::Binary)
                            .filter_map(|a| op(a, "="))
                            .any(|(d, _)| src(d).trim_start_matches('*') == src(x))
                    {
                        let head = n.range().start..c.range().end;
                        let hit = out
                            .add("clippy::manual_strip", "stripping a prefix manually", p.range())
                            .also(head.clone());
                        if ty(i, src(x)) == Some("&str")
                            && !src(root).contains("stripped")
                            && one(body)
                                .and_then(binding)
                                .is_some_and(|(_, init)| init.range() == p.range())
                        {
                            hit.parts(
                                REVIEW,
                                vec![
                                    (
                                        head,
                                        format!("if let Some(stripped) = {}.strip_prefix(\"{prefix}\")", src(x)),
                                    ),
                                    (p.range(), "stripped".into()),
                                ],
                            );
                        }
                    }
                    if ty(i, src(c)) == Some("bool")
                        && src(body) == format!("{{{}=false;true}}", src(c))
                        && other.is_some_and(|x| src(x) == "{false}")
                    {
                        out.add("clippy::manual_take", "manual implementation of `mem::take`", n.range())
                            .replace(MACHINE, format!("std::mem::take(&mut {})", src(c)));
                    }
                }
            }
            if n.kind() == N::Statement
                && let Some((p, v)) = binding(n)
                && src(v) == "std::path::PathBuf::new()"
                && let Some(k) = src(p).strip_prefix("mut ")
                && let Some(next) = b.child_nodes().find(|x| x.range().start >= n.range().end)
                && let Some(push) = one(next)
                && method(push, "push").is_some_and(|x| src(x) == k)
            {
                let hit = out.add(
                    "clippy::pathbuf_init_then_push",
                    "calls to `push` immediately after creation",
                    n.range().start..next.range().end,
                );
                if let Some(value) = arg(push)
                    && value.kind() == N::Literal
                    && src(value).starts_with('"')
                    && nodes(n, N::Attribute).next().is_none()
                    && nodes(next, N::Attribute).next().is_none()
                {
                    hit.edit(
                        v.range().start..next.range().end,
                        REVIEW,
                        format!("std::path::PathBuf::from({});", src(value)),
                    );
                }
            }
            if n.kind() == N::Binary
                && let Some((a, z)) = op(n, "-")
            {
                if src(a) == "Instant::now()" && ty(i, src(z)) == Some("Instant") {
                    out.add(
                        "clippy::manual_instant_elapsed",
                        "manual implementation of `Instant::elapsed`",
                        n.range(),
                    )
                    .replace(MACHINE, format!("{}.elapsed()", src(z)));
                }
                if ty(i, src(a)) == Some("Instant") && src(z).starts_with("Duration::") {
                    out.add(
                        "clippy::unchecked_time_subtraction",
                        "unchecked subtraction of a `Duration`",
                        n.range(),
                    )
                    .replace(MACHINE, format!("{}.checked_sub({}).unwrap()", src(a), src(z)));
                }
            }
            if n.kind() == N::Prefix && src(n) == "&std::path::MAIN_SEPARATOR.to_string()" {
                out.add(
                    "clippy::manual_main_separator_str",
                    "taking a reference on `std::path::MAIN_SEPARATOR` conversion to `String`",
                    n.range(),
                )
                .replace(MACHINE, "std::path::MAIN_SEPARATOR_STR");
            }
            if n.kind() == N::Postfix {
                call(n, ancestors(b, n).last().copied(), out);
            }
        }
    }
    out.0.extend(late.0);
}
fn call(n: Node<'_>, parent: Option<Node<'_>>, out: &mut Output) {
    if method(n, "set_mode").is_some()
        && let Some(v) = arg(n)
        && !src(v).starts_with('0')
        && src(v).bytes().all(|c| matches!(c, b'0'..=b'7'))
    {
        out.add(
            "clippy::non_octal_unix_permissions",
            "using a non-octal value to set unix file permissions",
            v.range(),
        )
        .replace(MACHINE, format!("0o{}", src(v)));
    }
    if method(n, "set_readonly").is_some() && arg(n).is_some_and(|v| src(v) == "false") {
        out.add(
            "clippy::permissions_set_readonly_false",
            "call to `set_readonly` with argument `false`",
            n.range(),
        );
    }
    if direct_call(n, "std::io::BufReader::new").is_some_and(|x| src(x) == "std::io::stdin()") {
        out.add(
            "clippy::bufreader_stdin",
            "wrapping already buffered `Stdin` into a `BufReader`",
            n.range(),
        )
        .replace(REVIEW, "std::io::stdin().lock()");
    }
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
        let dropped = parent.is_some_and(|s| {
            s.kind() == N::Statement
                && (src(s).ends_with(';') && !word(s, "let") || binding(s).is_some_and(|(p, _)| src(p) == "_"))
        });
        if method(v, "spawn").is_some() && src(v).starts_with("std::process::Command::new(") && dropped {
            let end = n.range().end;
            out.add(
                "clippy::zombie_processes",
                "spawned process is never `wait()`ed on",
                n.range(),
            )
            .edit(end..end, REVIEW, ".wait()");
        }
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
        .parts(
            MACHINE,
            vec![(r, "from_mins".into()), (x.range(), (secs / 60).to_string())],
        );
    }
    if method(n, "split").is_some()
        && let Some(fun) = arg(n)
        && let Some(body) = child(fun, N::Binary)
        && let Some((l, r)) = op(body, "||")
        && let (Some((a, x)), Some((b, y))) = (op(l, "=="), op(r, "=="))
        && src(a) == src(b)
        // The compared value must be the parameter of the closure, as in the pinned driver.
        && child(fun, N::Parameter).is_some_and(|p| src(p) == src(a) || first(p).is_some_and(|q| src(q) == src(a)))
        && src(x).starts_with('\'')
        && src(y).starts_with('\'')
    {
        out.add(
            "clippy::manual_pattern_char_comparison",
            "this manual char comparison can be written more succinctly",
            fun.range(),
        )
        .replace(MACHINE, format!("[{}, {}]", src(x), src(y)));
    }
}

// The full path of a written path at its place, after the `use` item of the module that binds its first segment.
fn full_path<'t>(imports: &crate::check::imports::Imports<'t>, n: Node<'t>) -> Vec<u8> {
    let mut words: Vec<&[u8]> = src(n).trim_start_matches("::").split("::").map(str::as_bytes).collect();
    imports.expand(n.range().start, &mut words);
    words.join(&b"::"[..])
}

// The pinned `io_other_error` from Rust 1.74: `io::Error::new(io::ErrorKind::Other, e)` becomes
// `io::Error::other(e)`. The callee must name `std::io::Error::new` and the kind `std::io::ErrorKind::Other`, written
// in full or through a `use` item of the module. The edit renames `new` and removes the kind with its comma.
fn io_other(root: Node<'_>, minor: u32, out: &mut Output) {
    if minor < 74 {
        return;
    }
    let imports = crate::check::imports::Imports::read(root, root.source());
    let path = |n: Node<'_>| src(n).chars().all(|c| c.is_alphanumeric() || c == '_' || c == ':');
    for call in nodes(root, N::Postfix).filter(|c| src(*c).ends_with(')') && method_name(*c).is_none()) {
        let mut parts = call.child_nodes();
        let (Some(callee), Some(kind), Some(error), None) = (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if !src(callee).ends_with("::new") || !src(kind).ends_with("::Other") || !path(callee) || !path(kind) {
            continue;
        }
        if full_path(&imports, callee) == b"std::io::Error::new"
            && full_path(&imports, kind) == b"std::io::ErrorKind::Other"
        {
            let end = callee.range().end;
            out.add(
                "clippy::io_other_error",
                "this can be `std::io::Error::other(_)`",
                call.range(),
            )
            .parts(
                MACHINE,
                vec![
                    (end - 3..end, "other".into()),
                    (kind.range().start..error.range().start, String::new()),
                ],
            );
        }
    }
}
