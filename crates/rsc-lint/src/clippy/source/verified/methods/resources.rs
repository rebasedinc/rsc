//! The pinned checks of a file, a lock, a command, the standard input, an address and the process.

use super::super::maps::{Use, usage};
use super::*;
use references::prefix;

/// The pinned `nonsensical_open_options` and `suspicious_open_options`: the flags that one chain of options sets.
pub(super) fn opened<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    const RULE: &str = "clippy::nonsensical_open_options";
    let options = |n: Node<'a>| {
        body.typed
            .ty(n)
            .is_some_and(|ty| *ty.peeled() == Ty::Std("OpenOptions", Vec::new()))
    };
    // Each flag with its literal value and the range of its call, from the last call to the first one.
    let mut flags = Vec::new();
    let mut at = unwrapped(call.receiver);
    while let Some(step) = Call::any(at).filter(|s| options(s.receiver)) {
        let Some(&value) = step.args.first() else { return };
        let (value, literal) = (src(unwrapped(value)), unwrapped(value).kind() == N::Literal);
        if !literal || matches!(value, "true" | "false") {
            // A method of a trait can set each flag.
            if !["append", "create", "create_new", "read", "truncate", "write"].contains(&step.name) {
                return;
            }
            flags.push((step.name, literal.then_some(value == "true"), step.tail()));
        }
        at = unwrapped(step.receiver);
    }
    let made = first(at).filter(|p| p.kind() == N::Path && matches!(leaf(*p), Some("new" | "options")));
    if !options(at) || made.is_none() || at.method_receiver().is_some() {
        return;
    }
    let mut last: Vec<(&str, Option<bool>, Span)> = Vec::new();
    for flag in flags {
        if let Some(other) = last.iter_mut().find(|other| other.0 == flag.0) {
            let message = format!("the method `{}` is called more than once", flag.0);
            out.add(RULE, message, other.2.clone());
            *other = flag;
        } else {
            last.push(flag);
        }
    }
    let state = |name| last.iter().find(|flag| flag.0 == name).map(|flag| flag.1);
    let (on, off) = (Some(Some(true)), |name| matches!(state(name), None | Some(Some(false))));
    if state("truncate") == on {
        for (name, message) in [
            ("read", "file opened with `truncate` and `read`"),
            ("append", "file opened with `append` and `truncate`"),
        ] {
            if state(name) == on && (name == "append" || off("write")) {
                out.add(RULE, message, body.span(call.node));
            }
        }
    }
    if let Some((_, Some(true), create)) = last.iter().find(|flag| flag.0 == "create")
        && state("truncate").is_none()
        && off("append")
    {
        out.add(
            "clippy::suspicious_open_options",
            "file opened with `create`, but `truncate` behavior not defined",
            create.clone(),
        )
        .edit(create.end..create.end, REVIEW, ".truncate(true)");
    }
}

/// The pinned `read_line_without_trim`: the first use of a line after `read_line` fails on its line break.
pub(super) fn lined<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, buffer: Node<'a>, out: &mut Output) {
    let locals = body.typed.locals();
    let local = prefix(unwrapped(buffer))
        .map(|(_, v)| unwrapped(v))
        .filter(|v| identifier(*v));
    let (Some(index), Some("Stdin")) = (
        local.and_then(|v| locals.at(v.range().start)),
        body.standard(call.receiver),
    ) else {
        return;
    };
    let after = locals
        .names(index)
        .filter(|r| r.start >= call.node.range().end)
        .min_by_key(|r| r.start);
    let Some((path, parent)) = after
        .and_then(|r| spanning(body.function, &r))
        .and_then(|p| Some((p, body.around(p).next()?)))
    else {
        return;
    };
    // A literal that no line can equal.
    let cut = |n: Node<'a>| strings::string(unwrapped(n)).is_some_and(|text| !text.ends_with('\n'));
    let (span, message) = match body.next(path) {
        Some(next) if next.name == "parse" && next.args.is_empty() => {
            let around = body.around(next.node).take(2).find(|p| src(*p).ends_with([')', '?']));
            let value = match body.typed.ty(next.node) {
                Some(Ty::Std("Result", args)) if args.first().is_some_and(certain) => args.first().cloned(),
                _ => around.and_then(|p| body.value(p)),
            };
            let number = |ty: &Ty| matches!(ty, Ty::Std(name, _) if *name == "bool" || body.typed.limits(ty).is_some() || name.starts_with('f'));
            if !value.as_ref().is_some_and(number) {
                return;
            }
            (
                next.tail(),
                "calling `.parse()` on a string without trimming the trailing newline character",
            )
        }
        Some(next) if next.name == "ends_with" && matches!(next.args[..], [end] if cut(end)) => (
            body.span(next.node),
            "checking the end of a string without trimming the trailing newline character",
        ),
        None if binary(parent).is_some_and(|[a, o, b]| src(o) == "==" && (cut(a) || cut(b))) => (
            body.span(parent),
            "comparing a string literal without trimming the trailing newline character",
        ),
        _ => return,
    };
    out.add("clippy::read_line_without_trim", message, span).edit(
        path.range(),
        MACHINE,
        format!("{}.trim_end()", src(path)),
    );
}

/// The pinned `readonly_write_lock`: a write guard that the function only reads.
pub(super) fn guarded<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let typed = body.typed;
    let Some(unwrap) = body.next(call.node).filter(|c| c.name == "unwrap") else {
        return;
    };
    let Some((pattern, _)) = body.around(unwrap.node).next().and_then(binding) else {
        return;
    };
    let guard = named(pattern).filter(|name| !name.starts_with('_'));
    let name = || {
        pattern
            .tokens()
            .find(|(_, r)| Some(symbol(slice(pattern, r.clone()))) == guard)
            .map(|(_, r)| r)
    };
    let Some(index) = name().and_then(|r| typed.locals().at(r.start)) else {
        return;
    };
    let read = |at: Span| usage(typed, body.function, &at) == Use::Shared;
    let mut uses = typed
        .locals()
        .names(index)
        .filter(|r| r.start >= unwrap.node.range().end);
    if body.own(call).is_some_and(|ty| matches!(ty, Ty::Std("RwLock", _))) && uses.all(read) {
        out.add(
            "clippy::readonly_write_lock",
            "this write lock is used only for reading",
            body.span(call.node),
        )
        .replace(REVIEW, format!("{}.read()", src(call.receiver)));
    }
}

/// The pinned `suspicious_command_arg_space`: one argument that holds an option and its value.
pub(super) fn argument<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, value: Node<'a>, out: &mut Output) {
    let text = strings::string(value);
    let Some((option, rest)) = text.as_deref().and_then(|t| t.split_once(' ')) else {
        return;
    };
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    if option.starts_with('-') && option.chars().all(word) && matches!(body.own(call), Some(Ty::Std("Command", _))) {
        out.add(
            "clippy::suspicious_command_arg_space",
            "single argument that looks like it should be multiple arguments",
            value.range(),
        )
        .parts(
            REVIEW,
            vec![
                (call.member.clone(), "args".to_owned()),
                (value.range(), format!("[{option:?}, {rest:?}]")),
            ],
        );
    }
}

/// The pinned `unbuffered_bytes`: each byte of a reader without a buffer is a call of the system.
pub(super) fn unbuffered<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let (types, traits) = (body.typed.types(), body.typed.traits(call.receiver));
    let bound = |name: &str| traits.iter().any(|path| path.ends_with(name));
    let direct = match body.typed.ty(call.receiver) {
        Some(Ty::Std("File" | "Stdin" | "TcpStream", _)) => true,
        Some(ty @ Ty::Local(..)) => types.implements(&ty, "io::Read") && !types.implements(&ty, "io::BufRead"),
        _ => bound("io::Read") && !bound("io::BufRead"),
    };
    if direct {
        out.add(
            "clippy::unbuffered_bytes",
            "calling .bytes() is very inefficient when data is not in memory",
            body.span(call.node),
        );
    }
}

/// The pinned `verbose_file_reads`: a function of `fs` reads a whole file.
pub(super) fn whole<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let file = |ty: Ty| *ty.peeled() == Ty::Std("File", Vec::new());
    if unwrapped(call.receiver).kind() == N::Path && body.typed.ty(call.receiver).is_some_and(file) {
        out.add(
            "clippy::verbose_file_reads",
            format!("use of `File::{}`", call.name),
            body.span(call.node),
        );
    }
}

/// The pinned `filetype_is_file`: a file that is no directory can also be a link or a device.
pub(super) fn regular<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    if body.standard(call.receiver) != Some("FileType") {
        return;
    }
    let denied = body
        .around(call.node)
        .next()
        .filter(|p| p.kind() == N::Prefix && src(*p).starts_with('!'));
    let (node, message) = match denied {
        Some(parent) => (parent, "`!FileType::is_file()` only denies regular files"),
        None => (call.node, "`FileType::is_file()` only covers regular files"),
    };
    out.add("clippy::filetype_is_file", message, body.span(node));
}

/// The pinned `exit`: a function other than `main` ends the process.
pub(super) fn exits<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, out: &mut Output) {
    let owner = body.exports.item(body.function).map(|i| i.owner);
    if owner == Some(rsc_resolve::Owner::Module) && function(body.function) && name(body.function) != Some("main") {
        out.add("clippy::exit", "usage of `process::exit`", body.span(n));
    }
}

/// The pinned `ip_constant`: the numbers of an address that has a name.
pub(super) fn address<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, path: Node<'a>, parts: &[Node<'a>], out: &mut Output) {
    let parts: Option<Vec<_>> = parts.iter().map(|p| body.counted(*p)).collect();
    let name = match parts.as_deref() {
        Some([0, 0, 0, 0] | [0, 0, 0, 0, 0, 0, 0, 0]) => "UNSPECIFIED",
        Some([127, 0, 0, 1] | [0, 0, 0, 0, 0, 0, 0, 1]) => "LOCALHOST",
        Some([255, 255, 255, 255]) => "BROADCAST",
        _ => return,
    };
    let span = body.span(n);
    let mut edits = vec![(path.range().end - "new".len()..span.end, name.to_owned())];
    if span.start < path.range().start {
        edits.push((span.start..path.range().start, String::new()));
    }
    out.add("clippy::ip_constant", "hand-coded well-known IP address", span)
        .parts(MACHINE, edits);
}
