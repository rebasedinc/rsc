use super::{
    MACHINE, Method, N, Position, REVIEW, ResultHit, SyntaxNode, argument, at, extension, function, method_name,
    number, pair, parts, quoted, related, text, unary,
};

/// Verified standard library owner and effects for one operation.
#[derive(Clone, Copy, Debug)]
pub enum Resource<'a> {
    /// A standard error or address constructor.
    Constructor,
    /// A borrowed path on a target with a slash separator.
    Path,
    /// An owned path buffer on the same target.
    PathBuf,
    /// A command with literal arguments.
    Command,
    /// An open options builder without aliases.
    OpenOptions,
    /// A direct, unbuffered file.
    File,
    /// A buffered reader.
    Reader,
    /// The last read into this binding. Prove no later mutation and a newline-sensitive parse.
    Line(SyntaxNode<'a>),
}

pub(super) fn check(
    node: SyntaxNode<'_>,
    method: Option<&Method<'_>>,
    kind: Resource<'_>,
    position: Position,
) -> ResultHit {
    if matches!(kind, Resource::Constructor) {
        let Some(path) = node.child_nodes().next() else {
            return Ok(None);
        };
        return Ok(Some(match function(node) {
            Some("io::Error::new")
                if let Some([error, value]) = pair(node)
                    && error.text() == b"io::ErrorKind::Other" =>
            {
                parts(
                    at(
                        "clippy::io_other_error",
                        "this can be `std::io::Error::other(_)`",
                        node.range(),
                    ),
                    MACHINE,
                    vec![
                        (path.range().end - 3..path.range().end, "other".into()),
                        (error.range().start..value.range().start, String::new()),
                    ],
                )
            }
            Some("Ipv4Addr::new")
                if node
                    .child_nodes()
                    .skip(1)
                    .map(number)
                    .eq([Some(127), Some(0), Some(0), Some(1)]) =>
            {
                at("clippy::ip_constant", "hand-coded well-known IP address", node.range()).suggest(
                    path.range().end - 3..node.range().end,
                    MACHINE,
                    "LOCALHOST",
                )
            }
            _ => return Ok(None),
        }));
    }
    let Some(m) = method else { return Ok(None) };
    let recv = m.receiver;
    let input = text(recv)?;
    Ok(Some(match (kind, m.name) {
        (Resource::Path, "join") if quoted(m.arg()?).is_some_and(|s| s.starts_with('/')) =>
        // Keeping the absolute path and joining a relative one are incompatible choices.
        {
            at(
                "clippy::join_absolute_paths",
                "argument to `Path::join` starts with a path separator",
                m.arg()?.range(),
            )
        }
        (Resource::PathBuf, "push")
            if let Some(path) = quoted(m.arg()?).and_then(|s| s.strip_prefix('/'))
                && !path.is_empty()
                && !path.starts_with('/') =>
        {
            at(
                "clippy::path_buf_push_overwrite",
                "calling `push` with '/' or '\\' (file system root) will overwrite the previous path definition",
                m.arg()?.range(),
            )
            .replace(REVIEW, format!("{path:?}"))
        }
        (Resource::Path, "ends_with") if let Some(ext) = extension(m.arg()?) => m
            .hit(
                "clippy::path_ends_with_ext",
                "this looks like a failed attempt at checking for the file extension",
            )
            .replace(
                REVIEW,
                format!("{input}.extension().is_some_and(|ext| ext == \"{ext}\")"),
            ),
        (Resource::Command, "arg")
            if let Some((flag, value)) = quoted(m.arg()?).and_then(|s| s.split_once(' '))
                && flag.starts_with('-')
                && flag.len() > 1
                && !value.is_empty()
                && !value.contains(char::is_whitespace) =>
        {
            parts(
                at(
                    "clippy::suspicious_command_arg_space",
                    "single argument that looks like it should be multiple arguments",
                    m.arg()?.range(),
                ),
                REVIEW,
                vec![
                    (m.member.clone(), "args".into()),
                    (m.arg()?.range(), format!("[{flag:?}, {value:?}]")),
                ],
            )
        }
        (Resource::OpenOptions, "open") => return options(m),
        (Resource::File, "seek") if unary(m.arg()?, "SeekFrom::Current").and_then(number) == Some(0) => m
            .hit(
                "clippy::seek_from_current",
                "using `SeekFrom::Current` to start from current position",
            )
            .replace(MACHINE, format!("{input}.stream_position()")),
        (Resource::File, "seek")
            if position == Position::Discarded && unary(m.arg()?, "SeekFrom::Start").and_then(number) == Some(0) =>
        {
            at(
                "clippy::seek_to_start_instead_of_rewind",
                "used `seek` to go to the start of the stream",
                m.tail(),
            )
            .replace(MACHINE, "rewind()")
        }
        (Resource::File, "read_to_end") => m.hit("clippy::verbose_file_reads", "use of `File::read_to_end`"),
        (Resource::File, "bytes") => m.hit(
            "clippy::unbuffered_bytes",
            "calling .bytes() is very inefficient when data is not in memory",
        ),
        (Resource::Reader, "filter_map") if method_name(recv) == Some("lines") && m.arg()?.text() == b"Result::ok" => {
            related(
                at(
                    "clippy::lines_filter_map_ok",
                    "`filter_map()` will run forever if the iterator repeatedly produces an `Err`",
                    m.tail(),
                )
                .replace(REVIEW, "map_while(Result::ok)"),
                recv,
                concat!(
                    "this expression returning a `std::io::Lines` may produce an infinite number of `Err` ",
                    "in case of a read error",
                ),
            )
        }
        (Resource::Line(read), "parse") if recv.kind() == N::Path => {
            if !std::ptr::eq(read.source(), node.source())
                || read.edition() != node.edition()
                || read.range().end > node.range().start
            {
                return Err(read.range());
            }
            if method_name(read) != Some("read_line")
                || !argument(read).is_some_and(|arg| {
                    arg.kind() == N::Prefix
                        && arg.text().starts_with(b"&mut ")
                        && arg.child_nodes().last().is_some_and(|v| v.text() == recv.text())
                })
            {
                return Ok(None);
            }
            related(
                at(
                    "clippy::read_line_without_trim",
                    "calling `.parse()` on a string without trimming the trailing newline character",
                    m.tail(),
                )
                .suggest(recv.range(), MACHINE, format!("{input}.trim_end()")),
                read,
                concat!(
                    "call to `.read_line()` here, which leaves a trailing newline character in the buffer, ",
                    "which in turn will cause the checking to always fail",
                ),
            )
        }
        _ => return Ok(None),
    }))
}

// Inspect only a direct builder chain. A later option, an alias or a nonconstant flag can change the result.
fn options(m: &Method<'_>) -> ResultHit {
    let (mut read, mut write, mut create, mut truncate) = (false, false, None, None);
    let mut cursor = m.receiver;
    for _ in 0..=4 {
        if function(cursor) == Some("OpenOptions::new") {
            if read && !write && truncate == Some(true) {
                return Ok(Some(m.hit(
                    "clippy::nonsensical_open_options",
                    "file opened with `truncate` and `read`",
                )));
            }
            if let Some(span) = create
                && write
                && truncate.is_none()
            {
                let hit = at(
                    "clippy::suspicious_open_options",
                    "file opened with `create`, but `truncate` behavior not defined",
                    span,
                );
                let end = hit.range.end;
                return Ok(Some(hit.suggest(end..end, REVIEW, ".truncate(true)")));
            }
            return Ok(None);
        }
        let Some(step) = Method::read(cursor)? else {
            return Ok(None);
        };
        let flag = match step.arg()?.text() {
            b"true" => true,
            b"false" => false,
            _ => return Ok(None),
        };
        match step.name {
            "read" if flag && !read => read = true,
            "write" if flag && !write => write = true,
            "create" if flag && create.is_none() => create = Some(step.tail()),
            "truncate" if truncate.is_none() => truncate = Some(flag),
            _ => return Ok(None),
        }
        cursor = step.receiver;
    }
    Ok(None)
}
