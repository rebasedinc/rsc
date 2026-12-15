fn alternatives() {
    match (op, width) {
        (ir::ArgumentExtension::Uext, n)
        | (ir::ArgumentExtension::Sext, n)
        | (ir::ArgumentExtension::Other, n)
            if n < word_bits =>
        {
            convert(op, n);
        }
        A | B if ready => {
            work();
        }
        _ => (),
    }
}
fn guard_let() {
    match os {
        "linux"
            if let Ok(libc) = env::var(EnvVars::UV_LIBC)
                && !libc.is_empty() =>
        {
            Self::from_str(&libc)
        }
        Err(_)
            if let Ok(bytes) = fs_err::read(path)
                && verify_bytes(artifact, &bytes).is_ok() =>
        {
            Ok(())
        }
        Some(x)
            if let Some(v) = x
                && valid(v) =>
        {
            Ok(())
        }
        None if a && b => fallback(),
        _ => {}
    }
}
fn long_guard() {
    match result {
        Err(e)
            if spectre
                && e.to_string().contains(
                    "when signals-based traps are disabled then spectre mitigations \
must also be disabled",
                ) =>
        {
            return Ok(());
        }
        _ => {}
    }
}
