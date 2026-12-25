//! The rules on calls that take or give a string, a character, a path or bytes.

use super::*;
use references::prefix;

/// The value of a string or character literal.
fn literal(n: Node<'_>) -> Option<String> {
    let text = src(n);
    (n.kind() == N::Literal && text.starts_with(['"', '\'', 'r'])).then(|| text::unescape(text))?
}

/// The value of a string literal, not of a character.
pub(super) fn string(n: Node<'_>) -> Option<String> {
    literal(n).filter(|_| !src(n).starts_with('\''))
}

/// The character literal for a string literal of one character.
pub(super) fn character(n: Node<'_>) -> Option<String> {
    let mut value = string(n)?;
    value.pop().filter(|_| value.is_empty())?;
    let text = src(n);
    let inner = text.trim_start_matches(['r', '#']).trim_end_matches('#');
    let inner = inner.get(1..inner.len() - 1)?;
    Some(match inner {
        "'" => "'\\''".to_owned(),
        "\\" => "'\\\\'".to_owned(),
        "\\\"" => "'\"'".to_owned(),
        c => format!("'{c}'"),
    })
}

/// The types of text.
pub(super) const TEXT: &[&str] = &["str", "String"];

impl<'a> Body<'_, 'a> {
    /// Whether a call selects a method of `str`.
    pub(super) fn textual(&self, call: &Call<'a>) -> bool {
        matches!(self.own(call), Some(Ty::Std("str" | "String", _)))
    }

    /// Whether an expression has this type, also behind references.
    pub(super) fn is(&self, n: Node<'a>, names: &[&str]) -> bool {
        matches!(self.typed.ty(n).as_ref().map(Ty::peeled), Some(Ty::Std(name, _)) if names.contains(name))
    }
}

/// The pinned `single_char_add_str`: `push_str` or `insert_str` with one character.
pub(super) fn added<'a>(body: &Body<'_, 'a>, call: &Call<'a>, out: &mut Output) {
    let (name, index, value) = match call.args[..] {
        [value] if call.name == "push_str" => ("push", String::new(), value),
        [index, value] if call.name == "insert_str" => ("insert", format!("{}, ", src(index)), value),
        _ => return,
    };
    if !matches!(body.own(call), Some(Ty::Std("String", _))) {
        return;
    }
    let (message, text) = if let Some(text) = character(value) {
        ("string literal", text)
    } else if let Some(("&", copy)) = prefix(value)
        && let Some(copy) = Call::any(copy).filter(|c| c.name == "to_string" && c.args.is_empty())
        && let Some(ty) = body.typed.ty(copy.receiver)
        && matches!(ty.peeled(), Ty::Std("char", _))
        && !matches!(&ty, Ty::Ref(_, inner) if inner.is_ref())
    {
        let star = if ty.is_ref() { "*" } else { "" };
        ("converted to string", format!("{star}{}", src(copy.receiver)))
    } else {
        return;
    };
    out.add(
        "clippy::single_char_add_str",
        format!("calling `{name}_str()` using a single-character {message}"),
        body.span(call.node),
    )
    .replace(MACHINE, format!("{}.{name}({index}{text})", src(call.receiver)));
}

/// The pinned `chars_next_cmp` and `chars_last_cmp`: a comparison with the first or the last character.
pub(super) fn compared<'a>(body: &Body<'_, 'a>, n: Node<'a>, out: &mut Output) {
    let Some([a, operator, b]) = binary(n) else { return };
    let sign = match src(operator) {
        "==" => "",
        "!=" => "!",
        _ => return,
    };
    for (chain, other) in [(a, b), (b, a)] {
        let Some(last) = Call::of(chain).filter(|c| c.args.is_empty()) else {
            continue;
        };
        let (taken, value) = if last.name == "unwrap" {
            let c = literal(unwrapped(other)).filter(|_| src(unwrapped(other)).starts_with('\''));
            (Call::of(last.receiver), c.map(|c| format!("'{}'", c.escape_default())))
        } else {
            let some = body.constructed(other).filter(|c| c.variant == "Some");
            (Some(last), some.and_then(|c| c.value).map(|v| src(v).to_owned()))
        };
        let (Some(taken), Some(value)) = (taken, value) else {
            continue;
        };
        let (rule, method) = match (taken.name, taken.args.is_empty()) {
            ("next", true) => ("clippy::chars_next_cmp", "starts_with"),
            ("last" | "next_back", true) => ("clippy::chars_last_cmp", "ends_with"),
            _ => continue,
        };
        let Some(chars) = Call::of(taken.receiver).filter(|c| c.name == "chars" && body.textual(c)) else {
            continue;
        };
        out.add(rule, format!("you should use the `{method}` method"), body.span(n))
            .replace(MACHINE, format!("{sign}{}.{method}({value})", src(chars.receiver)));
        return;
    }
}

/// The pinned `no_effect_replace` and `collapsible_str_replace`.
pub(super) fn replaced<'a>(body: &Body<'_, 'a>, call: &Call<'a>, [from, to]: [Node<'a>; 2], out: &mut Output) {
    if !body.textual(call) {
        return;
    }
    if string(to).is_some_and(|value| literal(from) == Some(value)) || equal::code(from, to) {
        out.add(
            "clippy::no_effect_replace",
            "replacing text with itself",
            body.span(call.node),
        );
    }
    let char = |n| body.is(n, &["char"]);
    // A call with the same new text.
    let same = |c: &Call<'a>| c.name == "replace" && matches!(c.args[..], [_, other] if equal::value(to, other));
    let outer = body.next(call.node).filter(same);
    if call.name != "replace" || outer.is_some_and(|c| char(from) == char(c.args[0])) {
        return;
    }
    let mut patterns = Vec::new();
    let mut start = call.member.start;
    let mut at = Some(Call::any(call.node)).flatten();
    if !Call::of(call.receiver).is_some_and(|c| c.name == "replace") {
        return;
    }
    // Each step enters a receiver, so the depth of the tree bounds the loop.
    while let Some(c) = at {
        if c.name == "replace" {
            if !(same(&c) && char(c.args[0])) {
                break;
            }
            patterns.insert(0, src(c.args[0]));
            start = c.member.start;
        }
        at = Call::any(c.receiver);
    }
    if patterns.len() > 1 {
        out.add(
            "clippy::collapsible_str_replace",
            "used consecutive `str::replace` call",
            start..call.node.range().end,
        )
        .since(58)
        .replace(MACHINE, format!("replace([{}], {})", patterns.join(", "), src(to)));
    }
}

/// The rules on a call without arguments after another one, as `x.bytes().count()`.
pub(super) fn chained<'a>(body: &Body<'_, 'a>, call: &Call<'a>, before: &Call<'a>, out: &mut Output) {
    let (whole, source) = (body.span(call.node), src(before.receiver));
    match (before.name, call.name) {
        ("bytes", "count") if body.is(before.receiver, TEXT) => out
            .add(
                "clippy::bytes_count_to_len",
                "using long and hard to read `.bytes().count()`",
                whole,
            )
            .proved(body.lent(call.receiver) && body.trusted(before.receiver, "len"))
            .replace(MACHINE, format!("{source}.len()")),
        ("as_bytes" | "bytes", "is_empty" | "len") if body.textual(before) => out
            .add(
                "clippy::needless_as_bytes",
                format!("needless call to `{}`", before.name),
                whole,
            )
            .proved(body.lent(call.receiver) && body.trusted(before.receiver, call.name))
            .replace(MACHINE, format!("{source}.{}()", call.name)),
        ("as_str", "as_bytes" | "is_empty") if matches!(body.typed.ty(before.receiver), Some(Ty::Std("String", _))) => {
            out.add(
                "clippy::redundant_as_str",
                "this `as_str` is redundant and can be removed as the method immediately following exists on `String` too",
                before.member.start..call.member.end,
            )
            .replace(MACHINE, call.name.to_owned());
        }
        ("trim" | "trim_start" | "trim_end", "split_whitespace") if body.textual(call) && body.textual(before) => out
            .add(
                "clippy::trim_split_whitespace",
                format!("found call to `str::{}` before `str::split_whitespace`", before.name),
                before.member.start..call.member.start,
            )
            .replace(MACHINE, ""),
        _ => {}
    }
}

/// The pinned `bytes_nth`.
pub(super) fn nth<'a>(body: &Body<'_, 'a>, call: &Call<'a>, before: &Call<'a>, index: Node<'a>, out: &mut Output) {
    let owner = match body.typed.ty(before.receiver).as_ref().map(Ty::peeled) {
        Some(Ty::Std(name @ ("str" | "String"), _)) => *name,
        _ => return,
    };
    let (source, index) = (src(before.receiver), src(index));
    let unwrap = body.next(call.node).filter(|c| c.name == "unwrap");
    let (span, called, text) = match unwrap {
        Some(c) => (body.span(c.node), ".unwrap()", format!("{source}.as_bytes()[{index}]")),
        None => (
            body.span(call.node),
            "",
            format!("{source}.as_bytes().get({index}).copied()"),
        ),
    };
    out.add(
        "clippy::bytes_nth",
        format!("called `.bytes().nth(){called}` on a `{owner}`"),
        span,
    )
    .proved(called.is_empty() && body.lent(call.receiver) && body.trusted(before.receiver, "as_bytes"))
    .replace(MACHINE, text);
}

/// The pinned `sliced_string_as_bytes`.
pub(super) fn sliced<'a>(body: &Body<'_, 'a>, call: &Call<'a>, out: &mut Output) {
    let slice = unwrapped(call.receiver);
    if slice.kind() == N::Postfix
        && src(slice).ends_with(']')
        && let (Some(text), Some(range)) = (first(slice), arg(slice).filter(|r| r.kind() == N::Range))
        && src(range) != ".."
        && body.is(text, TEXT)
    {
        out.add(
            "clippy::sliced_string_as_bytes",
            "calling `as_bytes` after slicing a string",
            body.span(call.node),
        )
        .replace(REVIEW, format!("&{}.as_bytes()[{}]", src(text), src(range)));
    }
}

/// The pinned `needless_character_iteration`: `all` or `any` on the characters of a string.
pub(super) fn tested<'a>(body: &Body<'_, 'a>, call: &Call<'a>, chars: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let Some(closure) = Closure::of(f).filter(|_| chars.args.is_empty() && body.textual(chars)) else {
        return;
    };
    let Some(name) = closure.parameter() else { return };
    // The report starts at the first receiver of the chain.
    let mut start = chars.receiver;
    while let Some(c) = Call::any(start) {
        start = c.receiver;
    }
    let start = start.range().start;
    let source = slice(call.node, start..chars.receiver.range().end);
    // The value of the closure, through a chain of locals that only name the character again.
    let (mut value, mut x, mut negated) = (closure.body, name, false);
    // Each step enters a child, so the depth of the tree bounds the loop.
    loop {
        value = unwrapped(value);
        if let Some(("!", inner)) = prefix(value) {
            (value, negated) = (inner, !negated);
        } else if value.kind() == N::Block {
            let statements: Vec<_> = value.child_nodes().collect();
            let Some((last, before)) = statements.split_last() else {
                return;
            };
            for statement in before {
                match binding(*statement).filter(|(_, v)| names(*v, x)).map(|(p, _)| named(p)) {
                    Some(Some(next)) => x = next,
                    _ => return,
                }
            }
            match one(*last).filter(|_| !src(*last).ends_with(';')) {
                Some(inner) => value = inner,
                None => return,
            }
        } else {
            break;
        }
    }
    let ascii = if let Some(test) = Call::any(value) {
        test.name == "is_ascii" && test.args.is_empty() && names(test.receiver, x)
    } else {
        let mut argument = arg(value).filter(|_| value.kind() == N::Postfix);
        while let Some((_, inner)) = argument.and_then(prefix).filter(|(sign, _)| sign.starts_with('&')) {
            argument = Some(inner);
        }
        argument.is_some_and(|v| names(v, x)) && first(value).is_some_and(|p| src(p) == "char::is_ascii")
    };
    if ascii && negated != (call.name == "all") {
        let sign = if negated { "!" } else { "" };
        out.add(
            "clippy::needless_character_iteration",
            "checking if a string is ascii using iterators",
            start..body.span(call.node).end,
        )
        .replace(MACHINE, format!("{sign}{source}.is_ascii()"));
    }
}

/// The pinned `string_extend_chars`.
pub(super) fn extended<'a>(body: &Body<'_, 'a>, call: &Call<'a>, value: Node<'a>, out: &mut Output) {
    let Some(chars) = Call::of(value).filter(|c| c.name == "chars" && c.args.is_empty()) else {
        return;
    };
    let borrow = match body.typed.ty(chars.receiver).as_ref().map(Ty::peeled) {
        Some(Ty::Std("str", _)) if !src(unwrapped(chars.receiver)).ends_with(']') => "",
        Some(Ty::Std("str" | "String", _)) => "&",
        _ => return,
    };
    if body.is(call.receiver, &["String"]) {
        out.add(
            "clippy::string_extend_chars",
            "calling `.extend(_.chars())`",
            body.span(call.node),
        )
        .replace(
            MACHINE,
            format!("{}.push_str({borrow}{})", src(call.receiver), src(chars.receiver)),
        );
    }
}

/// The pinned `string_from_utf8_as_bytes`: `from_utf8(&x.as_bytes()[a..b])`.
pub(super) fn decoded<'a>(body: &Body<'_, 'a>, n: Node<'a>, argument: Node<'a>, out: &mut Output) {
    if let Some(("&", slice)) = prefix(argument)
        && let (Some(bytes), Some(range)) = (first(slice), arg(slice).filter(|r| r.kind() == N::Range))
        && src(slice).ends_with(']')
        && op(range, "..").is_some()
        && let Some(bytes) = Call::of(bytes).filter(|c| c.name == "as_bytes" && c.args.is_empty())
    {
        out.add(
            "clippy::string_from_utf8_as_bytes",
            "calling a slice of `as_bytes()` with `from_utf8` should be not necessary",
            body.span(n),
        )
        .replace(REVIEW, format!("Some(&{}[{}])", src(bytes.receiver), src(range)));
    }
}

/// The pinned `str_split_at_newline`: `x.trim().split("\n")`.
pub(super) fn lines<'a>(body: &Body<'_, 'a>, call: &Call<'a>, trim: &Call<'a>, at: Node<'a>, out: &mut Output) {
    let constant = |n: Node<'a>| n.kind() == N::Literal || n.kind() == N::Path && body.typed.constant(n);
    if body.textual(trim)
        && !constant(unwrapped(trim.receiver))
        && literal(at).is_some_and(|v| v == "\n" || v == "\r\n" && !src(at).starts_with('\''))
    {
        out.add(
            "clippy::str_split_at_newline",
            "using `str.trim().split()` with hard-coded newlines",
            body.span(call.node),
        )
        .edit(trim.member.start..call.node.range().end, REVIEW, "lines()");
    }
}

/// The pinned `repeat_once`.
pub(super) fn repeated<'a>(body: &Body<'_, 'a>, call: &Call<'a>, count: Node<'a>, out: &mut Output) {
    let (owner, method) = match body.typed.ty(call.receiver).as_ref().map(Ty::peeled) {
        Some(Ty::Std("str", _)) => ("str", "to_string"),
        Some(Ty::Slice(_) | Ty::Array(..)) => ("slice", "to_vec"),
        Some(Ty::Std("String", _)) => ("a string literal", "clone"),
        _ => return,
    };
    if body.counted(count) == Some(1) {
        out.add(
            "clippy::repeat_once",
            format!("calling `repeat(1)` on {owner}"),
            body.span(call.node),
        )
        .replace(MACHINE, format!("{}.{method}()", src(call.receiver)));
    }
}

/// The pinned `is_digit_ascii_radix`.
pub(super) fn digit<'a>(body: &Body<'_, 'a>, call: &Call<'a>, radix: Node<'a>, out: &mut Output) {
    let (number, method) = match body.counted(radix) {
        Some(10) => (10, "is_ascii_digit"),
        Some(16) => (16, "is_ascii_hexdigit"),
        _ => return,
    };
    if body.is(call.receiver, &["char"]) {
        out.add(
            "clippy::is_digit_ascii_radix",
            format!("use of `char::is_digit` with literal radix of {number}"),
            body.span(call.node),
        )
        .replace(MACHINE, format!("{}.{method}()", src(call.receiver)));
    }
}

/// The pinned `case_sensitive_file_extension_comparisons` and `path_ends_with_ext`.
pub(super) fn ending<'a>(body: &Body<'_, 'a>, call: &Call<'a>, end: Node<'a>, out: &mut Output) {
    const DOTFILES: [&str; 12] = [
        "git", "svn", "gem", "npm", "vim", "env", "rnd", "ssh", "vnc", "smb", "nvm", "bin",
    ];
    let Some(value) = string(end) else { return };
    let Some(extension) = value.strip_prefix('.') else {
        return;
    };
    let whole = body.span(call.node);
    let source = src(call.receiver);
    let test = if body.minor >= 70 {
        "is_some_and("
    } else {
        "map_or(false, "
    };
    if body.is(call.receiver, &["Path"])
        && src(end).starts_with('"')
        && (1..=3).contains(&extension.len())
        && extension.chars().all(char::is_alphanumeric)
        && !DOTFILES.contains(&extension)
        && !body.config.strings("allowed-dotfiles").contains(&extension)
    {
        out.add(
            "clippy::path_ends_with_ext",
            "this looks like a failed attempt at checking for the file extension",
            whole,
        )
        .replace(
            REVIEW,
            format!("{source}.extension().{test}|ext| ext == \"{extension}\")"),
        );
        return;
    }
    let cased = Call::any(call.receiver).is_some_and(|c| {
        matches!(
            c.name,
            "to_lowercase" | "to_uppercase" | "to_ascii_lowercase" | "to_ascii_uppercase"
        )
    });
    let digit = |c: char| c.is_ascii_digit();
    if !cased
        && body.is(call.receiver, TEXT)
        && (1..=5).contains(&extension.len())
        && (extension.chars().all(|c| c.is_uppercase() || digit(c))
            || extension.chars().all(|c| c.is_lowercase() || digit(c)))
        && !extension.chars().all(digit)
    {
        let borrow = if body.typed.ty(call.receiver).is_some_and(|t| t.is_ref()) {
            ""
        } else {
            "&"
        };
        let gap = " ".repeat(indent(call.node).len() + 4);
        out.add(
            "clippy::case_sensitive_file_extension_comparisons",
            "case-sensitive file extension comparison",
            whole,
        )
        .replace(
            REVIEW,
            format!(
                "std::path::Path::new({borrow}{source})\n{gap}.extension()\n{gap}.{test}|ext| ext.eq_ignore_ascii_case(\"{extension}\"))"
            ),
        );
    }
}

/// The pinned `join_absolute_paths` and `path_buf_push_overwrite`.
pub(super) fn joined<'a>(body: &Body<'_, 'a>, call: &Call<'a>, part: Node<'a>, out: &mut Output) {
    let text = body.initial(part);
    let Some(value) = string(text).filter(|v| v.starts_with(['/', '\\'])) else {
        return;
    };
    let written = src(text);
    if call.name == "push" {
        if part.kind() == N::Literal && value.starts_with('/') && matches!(body.own(call), Some(Ty::Std("PathBuf", _)))
        {
            out.add(
                "clippy::path_buf_push_overwrite",
                "calling `push` with '/' or '\\' (file system root) will overwrite the previous path definition",
                part.range(),
            )
            .replace(REVIEW, format!("\"{}\"", value.trim_start_matches(['/', '\\'])));
        }
        return;
    }
    if body.is(call.receiver, &["Path", "PathBuf"]) {
        let separator = match value.starts_with('/') {
            true => "/",
            false if written.starts_with('r') => "\\",
            false => "\\\\",
        };
        out.add(
            "clippy::join_absolute_paths",
            "argument to `Path::join` starts with a path separator",
            part.range(),
        )
        .alternatives(
            UNSPECIFIED,
            vec![
                (text.range(), written.replacen(separator, "", 1)),
                (body.span(call.node), format!("PathBuf::from({written})")),
            ],
        );
    }
}

/// The pinned `manual_str_repeat`: `repeat(x).take(n).collect()` to a `String`.
pub(super) fn copies<'a>(body: &Body<'_, 'a>, call: &Call<'a>, take: &Call<'a>, out: &mut Output) {
    let ([count], repeat) = (&take.args[..], unwrapped(take.receiver)) else {
        return;
    };
    let Some((path, value)) = first(repeat).zip(arg(repeat)) else {
        return;
    };
    if !body.foreign(path, "iter::repeat") || !matches!(body.value(call.node), Some(Ty::Std("String", _))) {
        return;
    }
    let text = if src(value).starts_with('\'') && value.kind() == N::Literal {
        match literal(value).as_deref() {
            Some("'") => "\"'\"".to_owned(),
            Some("\"") => "\"\\\"\"".to_owned(),
            _ => format!("\"{}\"", src(value).trim_matches('\'')),
        }
    } else {
        let ty = body.typed.ty(value);
        let held = |ty: &Ty| match ty {
            Ty::Std("Box" | "Cow", args) => matches!(args[..], [Ty::Std("str", _)]),
            ty => matches!(ty.peeled(), Ty::Std("str" | "String", _)),
        };
        if !ty.is_some_and(|t| held(&t)) {
            return;
        }
        receiver(value).into_owned()
    };
    out.add(
        "clippy::manual_str_repeat",
        "manual implementation of `str::repeat` using iterators",
        body.span(call.node),
    )
    .replace(MACHINE, format!("{text}.repeat({})", src(*count)));
}

/// The pinned `suspicious_splitn`, `needless_splitn` and `manual_split_once`.
pub(super) fn limited<'a>(body: &Body<'_, 'a>, call: &Call<'a>, count: Node<'a>, out: &mut Output) {
    let Some(count) = body.typed.value(count) else { return };
    let whole = body.span(call.node);
    if count <= 1 {
        let owned = body
            .own(call)
            .is_some_and(|own| matches!(own, Ty::Slice(_) | Ty::Array(..) | Ty::Std("str" | "String" | "Vec", _)));
        if owned && !matches!(src(unwrapped(call.receiver)), "[]" | "\"\"") {
            let splits = if count == 0 { "`0` splits" } else { "`1` split" };
            out.add(
                "clippy::suspicious_splitn",
                format!("`{}` called with {splits}", call.name),
                whole,
            );
        }
        return;
    }
    let (true, [_, pattern]) = (body.textual(call), &call.args[..]) else {
        return;
    };
    let (r, field) = if call.name == "splitn" { ("", 1) } else { ("r", 0) };
    let (source, pattern) = (src(call.receiver), src(*pattern));
    let once = format!("{source}.{r}split_once({pattern})");
    let message = format!("manual implementation of `{r}split_once`");
    let Some((index, node)) = body.taken(call.node) else {
        if count == 2 {
            pair(body, call, [r, &once, &message], out);
        }
        return;
    };
    if count > index + 1 {
        out.add(
            "clippy::needless_splitn",
            format!("unnecessary use of `{r}splitn`"),
            whole,
        )
        .replace(MACHINE, format!("{source}.{r}split({pattern})"));
    } else if count == 2 && index == 1 {
        let (span, text) = match body.unwraps(node) {
            Some((end, "?")) => (end.range(), format!("{once}?.{field}")),
            Some((end, _)) => (body.span(end), format!("{once}.unwrap().{field}")),
            None => (body.span(node), format!("{once}.map(|x| x.{field})")),
        };
        out.add("clippy::manual_split_once", message, span)
            .since(52)
            .replace(MACHINE, text);
    }
}

impl<'a> Body<'_, 'a> {
    // The index of the item that `next`, `nth` or `skip` and `next` take from an iterator, and the last of these calls.
    fn taken(&self, n: Node<'a>) -> Option<(u128, Node<'a>)> {
        let call = self.next(n)?;
        match (call.name, &call.args[..]) {
            ("next", []) => Some((0, call.node)),
            ("nth", [index]) => Some((self.typed.value(*index)?, call.node)),
            ("skip", [index]) => {
                let next = self.next(call.node).filter(|c| c.name == "next" && c.args.is_empty())?;
                Some((self.typed.value(*index)?, next.node))
            }
            _ => None,
        }
    }

    // The `unwrap` or the `?` on a value, and its text.
    fn unwraps(&self, n: Node<'a>) -> Option<(Node<'a>, &'static str)> {
        if let Some(call) = self.next(n) {
            return (call.name == "unwrap").then_some((call.node, ".unwrap()"));
        }
        let parent = self.around(n).next()?;
        (parent.kind() == N::Postfix && src(parent).ends_with('?')).then_some((parent, "?"))
    }
}

// `let mut it = x.splitn(2, p); let a = it.next()?; let b = it.next()?;`.
fn pair<'a>(body: &Body<'_, 'a>, call: &Call<'a>, [r, once, message]: [&str; 3], out: &mut Output) {
    let mut around = body.around(call.node);
    let (Some(statement), Some(block)) = (around.next(), around.next()) else {
        return;
    };
    let Some(name) = binding(statement).and_then(|(p, _)| src(p).strip_prefix("mut ")) else {
        return;
    };
    let after = block
        .child_nodes()
        .skip_while(|s| s.range() != statement.range())
        .skip(1)
        .take(2);
    let uses: Vec<_> = after
        .filter_map(|s| {
            let (pattern, value) = binding(s)?;
            let nodes = nodes(value, N::Path).find(|p| names(*p, name))?;
            let (0, node) = body.taken(nodes)? else { return None };
            let (end, unwrap) = body.unwraps(node)?;
            (end.range() == unwrapped(value).range()).then_some((
                s,
                identifier(pattern).then(|| src(pattern))?,
                unwrap,
                nodes,
            ))
        })
        .collect();
    let [(first, a, unwrap, _), (second, b, other, last)] = uses[..] else {
        return;
    };
    if unwrap != other || a == b || body.used_after(last) {
        return;
    }
    let (left, right) = if r.is_empty() { (a, b) } else { (b, a) };
    out.add("clippy::manual_split_once", message.to_owned(), statement.range())
        .since(52)
        .parts(
            MACHINE,
            vec![
                (statement.range(), format!("let ({left}, {right}) = {once}{unwrap};")),
                (first.range(), String::new()),
                (second.range(), String::new()),
            ],
        );
}

const TERMINATED: &str = "clippy::manual_c_str_literals";

// The C string literal for a string or byte string literal with a NUL at its end.
fn terminated(n: Node<'_>) -> Option<String> {
    let text = Some(src(n).trim_start_matches('b')).filter(|t| n.kind() == N::Literal && t.starts_with('"'))?;
    let inner = text.strip_prefix('"')?.strip_suffix('"')?;
    let inner = ["\\x00", "\\0", "\0"].iter().find_map(|end| inner.strip_suffix(end))?;
    text::unescape(text)?.ends_with('\0').then(|| format!("c\"{inner}\""))
}

/// The pinned `manual_c_str_literals` for `"x\0".as_ptr()` outside a function of `CStr`.
pub(super) fn pointer<'a>(body: &Body<'_, 'a>, call: &Call<'a>, out: &mut Output) {
    let literal = unwrapped(call.receiver);
    let Some(text) = terminated(literal).filter(|_| call.node.edition() >= rsc_syntax::Edition::E2021) else {
        return;
    };
    // The function that takes the pointer, below each cast of it.
    let mut at = call.node;
    let taker = loop {
        let parent = body.around(at).next();
        at = match (parent, body.next(at)) {
            (_, Some(cast)) if cast.name == "cast" && cast.args.is_empty() => cast.node,
            (Some(p), _) if binary(p).is_some_and(|[_, o, _]| src(o) == "as") => p,
            (parent, _) => break parent,
        };
    };
    let owner = taker.and_then(first).map(|p| body.typed.qualifier(p));
    if !matches!(owner, Some(Ty::Std("CStr", _))) {
        out.add(
            TERMINATED,
            "manually constructing a nul-terminated string",
            literal.range(),
        )
        .replace(PLACEHOLDERS, text);
    }
}

/// The pinned `manual_c_str_literals` for a function of `CStr`.
pub(super) fn constructed<'a>(body: &Body<'_, 'a>, n: Node<'a>, function: &str, argument: Node<'a>, out: &mut Output) {
    if n.edition() < rsc_syntax::Edition::E2021 {
        return;
    }
    if function == "from_ptr" {
        let mut at = unwrapped(argument);
        // Each step enters a child, so the depth of the tree bounds the loop.
        while let Some(inner) = Call::any(at)
            .filter(|c| c.name == "cast" && c.args.is_empty())
            .map(|c| c.receiver)
            .or_else(|| op(at, "as").map(|(v, _)| v))
        {
            at = unwrapped(inner);
        }
        let literal = Call::any(at)
            .filter(|c| c.name == "as_ptr" && src(c.receiver).starts_with('b'))
            .and_then(|c| terminated(c.receiver));
        if let Some(text) = literal {
            out.add(
                TERMINATED,
                "calling `CStr::from_ptr` with a byte string literal",
                body.span(n),
            )
            .replace(MACHINE, text);
        }
    } else if let Some(text) = terminated(argument).filter(|_| function.starts_with("from_bytes_with_nul")) {
        let taken = body.next(n).filter(|c| matches!(c.name, "unwrap" | "expect"));
        let mode = if taken.is_some() || function.ends_with("unchecked") {
            MACHINE
        } else {
            PLACEHOLDERS
        };
        out.add(
            TERMINATED,
            "calling `CStr::new` with a byte string literal",
            body.span(taken.map_or(n, |c| c.node)),
        )
        .replace(mode, text);
    }
}

/// The pinned `string_lit_chars_any`: a pattern of `matches!` holds the characters of a literal.
pub(super) fn matching<'a>(body: &Body<'_, 'a>, call: &Call<'a>, chars: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let (Some(text), Some(closure)) = (string(unwrapped(chars.receiver)), Closure::of(f)) else {
        return;
    };
    let Some([a, o, b]) = binary(unwrapped(unblocked(unwrapped(closure.body)))) else {
        return;
    };
    let own = |n: Node<'a>| closure.parameter().is_some_and(|name| names(n, name));
    let local = |n: Node<'a>| identifier(unwrapped(n)) && body.declaration(n).is_some();
    let other = match (own(a), own(b)) {
        (true, false) => b,
        (false, true) => a,
        _ => return,
    };
    if src(o) == "==" && local(other) && body.minor >= 42 {
        let characters: Vec<_> = text.chars().map(|c| format!("{c:?}")).collect();
        out.add(
            "clippy::string_lit_chars_any",
            "usage of `.chars().any(...)` to check if a char matches any from a string literal",
            body.span(call.node),
        )
        .replace(MACHINE, format!("matches!({}, {})", src(other), characters.join(" | ")));
    }
}
