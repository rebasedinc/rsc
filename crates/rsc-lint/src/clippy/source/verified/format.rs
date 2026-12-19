use super::*;

/// The formatting trait of one placeholder.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Trait {
    Display,
    Debug,
    Other,
}

/// One placeholder of a format string: the index of its argument, its trait, whether a number names the argument,
/// and the range of that name or number in the literal. An implicit `{}` has the empty range after `{`.
struct Placeholder {
    index: Option<usize>,
    format: Trait,
    number: bool,
    name: Span,
}

// The placeholders of a format string literal. `named[k]` is the name of argument `k`, or empty. An inline name such
// as `{x}` that no argument gives has no index. A width or a precision from an argument (`$`, `*`) and a `\u{..}`
// escape give no result.
fn placeholders(literal: &str, named: &[&str]) -> Option<Vec<Placeholder>> {
    let raw = literal.starts_with('r');
    let open = literal.find('"')? + 1;
    let body = literal.get(open..)?.trim_end_matches('#').strip_suffix('"')?;
    if !raw && body.contains("\\u{") {
        return None;
    }
    let mut out = Vec::new();
    let (mut next, mut at) = (0, 0);
    while let Some(i) = body.get(at..)?.find(['{', '}']).map(|i| at + i) {
        let tail = body.get(i..)?;
        if tail.starts_with("{{") || tail.starts_with("}}") {
            at = i + 2;
            continue;
        }
        let end = tail.find('}').filter(|_| tail.starts_with('{'))?;
        let inner = tail.get(1..end)?;
        at = i + end + 1;
        let (argument, spec) = inner.split_once(':').unwrap_or((inner, ""));
        if spec.contains(['$', '*']) {
            return None;
        }
        let start = open + i + 1 + argument.len() - argument.trim_start().len();
        let argument = argument.trim();
        let number = argument.parse::<usize>().ok();
        let index = if argument.is_empty() {
            next += 1;
            Some(next - 1)
        } else {
            number.or_else(|| named.iter().position(|n| *n == argument))
        };
        let format = match spec.chars().last() {
            Some('?') => Trait::Debug,
            Some('x' | 'X' | 'o' | 'b' | 'e' | 'E' | 'p') => Trait::Other,
            _ => Trait::Display,
        };
        out.push(Placeholder {
            index,
            format,
            number: number.is_some(),
            name: start..start + argument.len(),
        });
    }
    Some(out)
}

/// A direct call of a formatting macro: its name, its format string, the arguments after the string, the placeholders
/// of the string, and the file offset of the token tree that holds the literal and the arguments.
struct Call<'a> {
    name: &'a str,
    literal: Node<'a>,
    values: &'a [Node<'a>],
    list: Vec<Placeholder>,
    base: usize,
}

// The value of an argument, without the name of a named argument `name = value`.
fn value_of(v: Node<'_>) -> Node<'_> {
    match binary(v) {
        Some([key, o, value]) if src(o) == "=" && identifier(key) => value,
        _ => v,
    }
}

/// The macros that `#[clippy::format_args]` marks and that a file can call: the paths of the dependency macros, the
/// names of the local macros, and the names that the `use` items of the file or a `#[macro_use] extern crate` of the
/// crate root bind to a dependency macro.
struct Marks<'m, 'x> {
    macros: &'m [&'m str],
    local: Vec<&'x str>,
    bound: Vec<(String, &'m str)>,
}

impl<'m, 'x> Marks<'m, 'x> {
    fn new(root: Node<'_>, macros: &'m [&'m str], exports: Exports<'x>) -> Self {
        // A glob and a `#[macro_use] extern crate` bind each macro under the path by its own name.
        let under = |prefix: &str| {
            macros
                .iter()
                .filter_map(|m| {
                    let last = m
                        .strip_prefix(prefix)?
                        .strip_prefix("::")
                        .filter(|r| !r.contains("::"))?;
                    Some((last.to_owned(), *m))
                })
                .collect::<Vec<_>>()
        };
        let mut bound: Vec<_> = exports.macro_use().into_iter().flat_map(under).collect();
        for item in nodes(root, N::Item).filter(|i| word(*i, "use")) {
            for (path, _, name) in crate::check::imports::leaves(item, root.source()) {
                let full = path
                    .iter()
                    .filter_map(|s| str::from_utf8(s).ok())
                    .collect::<Vec<_>>()
                    .join("::");
                match name.map(str::from_utf8) {
                    Some(Ok("*")) => bound.extend(under(&full)),
                    Some(Ok(name)) => {
                        bound.extend(macros.iter().filter(|m| **m == full).map(|m| (name.to_owned(), *m)))
                    }
                    _ => {}
                }
            }
        }
        Self {
            macros,
            local: exports.format_macros(),
            bound,
        }
    }

    // The name of the marked macro that `path!` calls, as the driver names it in a message.
    fn resolve(&self, path: &str) -> Option<&str> {
        let path = path.trim_start_matches("::");
        let last = |m: &'m str| m.rsplit("::").next().unwrap_or(m);
        match path.rsplit_once("::") {
            Some(("crate", name)) => self.local.iter().copied().find(|l| *l == name),
            Some(_) => self.macros.iter().copied().find(|m| *m == path).map(last),
            None => self
                .local
                .iter()
                .copied()
                .find(|l| *l == path)
                .or_else(|| self.bound.iter().find(|(n, _)| n == path).map(|(_, m)| last(m))),
        }
    }
}

// The name of a named argument `name = value`, else an empty name.
fn key(v: Node<'_>) -> &str {
    match binary(v) {
        Some([k, o, _]) if src(o) == "=" && identifier(k) => src(k),
        _ => "",
    }
}

// The positions of the string literals that can be the format string of a marked macro. Each argument after the
// literal has a placeholder, and each placeholder has an argument or names one of the scope, as `format_args!`
// requires. Clippy finds the string in the expansion, so a call with more than one such literal stays silent.
fn candidates(parts: &[Node<'_>]) -> Vec<usize> {
    (0..parts.len())
        .filter(|&i| {
            let Some(&literal) = parts
                .get(i)
                .filter(|l| l.kind() == N::Literal && src(**l).starts_with(['"', 'r']))
            else {
                return false;
            };
            let values = parts.get(i + 1..).unwrap_or_default();
            let named: Vec<_> = values.iter().map(|v| key(*v)).collect();
            placeholders(src(literal), &named).is_some_and(|list| {
                (0..values.len()).all(|k| list.iter().any(|p| p.index == Some(k)))
                    && list.iter().all(|p| p.index.is_none_or(|k| k < values.len()))
            })
        })
        .collect()
}

// The value of a string literal, or none for an escape that the rules do not read. Rust reads a CRLF line break in
// the source as `\n`. A `\` before a line break removes the break and the whitespace after it.
fn unescape(literal: &str) -> Option<String> {
    let open = literal.find('"')?;
    let body = literal
        .get(open + 1..)?
        .trim_end_matches('#')
        .strip_suffix('"')?
        .replace("\r\n", "\n");
    if open > 0 {
        return Some(body);
    }
    let mut value = String::with_capacity(body.len());
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            value.push(c);
            continue;
        }
        match chars.next()? {
            'n' => value.push('\n'),
            'r' => value.push('\r'),
            't' => value.push('\t'),
            '0' => value.push('\0'),
            e @ ('\\' | '"' | '\'') => value.push(e),
            'x' => {
                let digits: String = chars.by_ref().take(2).collect();
                value.push(char::from(u8::from_str_radix(&digits, 16).ok()?));
            }
            'u' => {
                let rest = chars.as_str();
                let close = rest.find('}')?;
                let digits = rest.get(1..close)?.replace('_', "");
                value.push(char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?);
                chars = rest.get(close + 1..)?.chars();
            }
            '\n' => chars = chars.as_str().trim_start_matches([' ', '\t', '\n', '\r']).chars(),
            _ => return None,
        }
    }
    Some(value)
}

// The pinned `write_with_newline` and `print_with_newline`: the format string of `write!`, `print!` or `eprint!` ends
// in its only line break (`\n` or `\r`). The edit calls the `ln` form and removes the `\n` escape. When the break is
// the whole string, it removes the string, and for `write!` also the comma before it. Another form gets no edit.
fn newline(n: Node<'_>, head: Span, call: &Call<'_>, out: &mut Output) {
    let name = call.name;
    if !matches!(name, "write" | "print" | "eprint") {
        return;
    }
    let text = src(call.literal);
    let Some(value) = unescape(text) else { return };
    if !value.ends_with('\n') || value.matches(['\n', '\r']).count() != 1 {
        return;
    }
    let rule = if name == "write" {
        "clippy::write_with_newline"
    } else {
        "clippy::print_with_newline"
    };
    let hit = out.add(
        rule,
        format!("using `{name}!()` with a format string that ends in a single newline"),
        n.range(),
    );
    let (start, end) = (
        call.base + call.literal.range().start,
        call.base + call.literal.range().end,
    );
    let removed = if value == "\n" {
        let comma = slice(n, call.base..start).rfind(',').map(|i| call.base + i);
        match (name, comma) {
            ("write", Some(c)) => c..end,
            ("write", None) => return,
            _ => start..end,
        }
    } else if text.ends_with("\\n\"") {
        end - 3..end - 1
    } else {
        return;
    };
    hit.parts(MACHINE, vec![(head, format!("{name}ln")), (removed, String::new())]);
}

// The pinned `useless_format`: `format!` with a string and no placeholder. The edit converts the string with
// `.to_string()`, and gives the string itself to a borrow `&format!(..)`. `format!("")` becomes `String::new()`.
fn useless(n: Node<'_>, call: &Call<'_>, borrow: Option<Node<'_>>, out: &mut Output) {
    if call.name != "format" || !call.values.is_empty() || !call.list.is_empty() {
        return;
    }
    let text = src(call.literal);
    let Some(value) = unescape(text) else { return };
    let plain = text.replace("{{", "{").replace("}}", "}");
    let (span, edit) = match borrow {
        _ if value.is_empty() => (n.range(), "String::new()".to_owned()),
        Some(b) => (b.range(), plain),
        None => (n.range(), format!("{plain}.to_string()")),
    };
    out.add("clippy::useless_format", "useless use of `format!`", span)
        .replace(MACHINE, edit);
}

// The rules on the arguments of each direct call of a standard formatting macro or of a marked macro. `borrow` is the
// expression `&n` when one holds the call.
fn arguments(
    root: Node<'_>,
    n: Node<'_>,
    borrow: Option<Node<'_>>,
    (minor, mixed): (u32, bool),
    marks: &Marks<'_, '_>,
    out: &mut Output,
) {
    let (Some(path), Some(g)) = (first(n), child(n, N::TokenTree)) else {
        return;
    };
    let written = src(path).rsplit("::").next().unwrap_or_default();
    let known = match written {
        // The driver gives no finding in `panic!` of Rust 2021 and later, which expands twice (wiremock).
        "format" | "print" | "println" | "eprint" | "eprintln" | "format_args" | "todo" | "unimplemented" => Some(0),
        "write" | "writeln" | "assert" | "debug_assert" => Some(1),
        "assert_eq" | "assert_ne" | "debug_assert_eq" | "debug_assert_ne" => Some(2),
        _ => None,
    };
    let Some(name) = known.map(|_| written).or_else(|| marks.resolve(src(path))) else {
        return;
    };
    if slice(n, path.range().end..g.range().start).trim() != "!" {
        return;
    }
    let Some(tree) = g.parse_expression() else { return };
    let parts: Vec<_> = tree.root().child_nodes().collect();
    let Some(position) = known.or_else(|| match candidates(&parts).as_slice() {
        [one] => Some(*one),
        _ => None,
    }) else {
        return;
    };
    let Some(&literal) = parts.get(position).filter(|l| l.kind() == N::Literal) else {
        return;
    };
    let values = parts.get(position + 1..).unwrap_or_default();
    // A named argument `name = value` also has its position.
    let named: Vec<_> = values.iter().map(|v| key(*v)).collect();
    let Some(list) = placeholders(src(literal), &named) else {
        return;
    };
    let call = Call {
        name,
        literal,
        values,
        list,
        base: g.range().start,
    };
    borrows(root, &call, out);
    uninlined(n, &call, minor, mixed, out);
    if known.is_some() {
        newline(n, path.range(), &call, out);
        useless(n, &call, borrow, out);
    }
}

// The pinned `useless_borrows_in_formatting`: a `&` before an argument of a `Display` or `Debug` placeholder of a
// formatting macro. A borrow of a dereference or of a range index stays, because its value is unsized.
fn borrows(root: Node<'_>, call: &Call<'_>, out: &mut Output) {
    for (k, value) in call.values.iter().enumerate() {
        let value = value_of(*value);
        let uses: Vec<_> = call.list.iter().filter(|p| p.index == Some(k)).collect();
        let [p] = uses.as_slice() else { continue };
        if p.format == Trait::Other {
            continue;
        }
        let mut peeled = value;
        while peeled.kind() == N::Prefix
            && src(peeled).starts_with('&')
            && let Some(inner) = arg(peeled)
        {
            peeled = inner;
        }
        // A field of this file with an unsized type, such as `ron: str`, also keeps it (ron).
        let field = src(peeled).rsplit_once('.').map(|(_, f)| f.trim());
        let unsized_field = field.is_some_and(|f| {
            nodes(root, N::Field).any(|x| {
                super::name(x) == Some(f)
                    && child(x, N::Type).is_some_and(|t| {
                        let t = src(t);
                        t == "str" || t.starts_with("dyn ") || t.starts_with('[') && !t.contains(';')
                    })
            })
        });
        let unsized_value = unsized_field
            || peeled.kind() == N::Prefix && src(peeled).starts_with('*')
            || peeled.kind() == N::Postfix
                && src(peeled).ends_with(']')
                && arg(peeled).is_some_and(|i| i.kind() == N::Range);
        if peeled.range() == value.range() || unsized_value {
            continue;
        }
        out.add(
            "clippy::useless_borrows_in_formatting",
            format!("redundant reference in `{}!` argument", call.name),
            call.base + value.range().start..call.base + value.range().end,
        )
        .replace(MACHINE, src(peeled).to_owned());
    }
}

// The pinned `uninlined_format_args` from Rust 1.58: the name of each argument that is a plain identifier or `self`
// moves into its placeholder, and the argument goes. An argument that cannot move stops the rule when a number names it,
// or when mixed forms are allowed (`allow-mixed-uninlined-format-args`). A name that the string holds does not stop it.
// `assert!`, `todo!` and `unimplemented!` pass the string through a second formatting call, and the driver gives no
// finding there. It reports `assert_eq!` (probe format95, colored in corpus run 96).
fn uninlined(n: Node<'_>, call: &Call<'_>, minor: u32, mixed: bool, out: &mut Output) {
    if minor < 58 || matches!(call.name, "assert" | "debug_assert" | "todo" | "unimplemented") {
        return;
    }
    let start = call.base + call.literal.range().start;
    let mut fixes = Vec::new();
    for p in &call.list {
        let Some(k) = p.index else { continue };
        let Some(value) = call.values.get(k).map(|v| value_of(*v)) else {
            return;
        };
        if value.single_token() == Some(Kind::Ident) || src(value) == "self" {
            // The argument goes with the comma and the name before it.
            let previous = k
                .checked_sub(1)
                .and_then(|i| call.values.get(i))
                .map_or(call.literal, |v| value_of(*v));
            fixes.push((start + p.name.start..start + p.name.end, src(value).to_owned()));
            fixes.push((
                call.base + previous.range().end..call.base + value.range().end,
                String::new(),
            ));
        } else if p.number || mixed {
            return;
        }
    }
    if fixes.is_empty() {
        return;
    }
    fixes.sort_by_key(|(r, _)| (r.start, r.end));
    fixes.dedup_by_key(|(r, _)| (r.start, r.end));
    out.add(
        "clippy::uninlined_format_args",
        "variables can be used directly in the `format!` string",
        n.range(),
    )
    .parts(MACHINE, fixes);
}

pub(super) fn run(root: Node<'_>, out: &mut Output, minor: u32, mixed: bool, macros: &[&str], exports: Exports<'_>) {
    let marks = Marks::new(root, macros, exports);
    for f in items(root) {
        // Each shared borrow `&value` by the range of its value. HIR has no parentheses.
        let refs: Vec<_> = f
            .descendants()
            .filter(|p| p.kind() == N::Prefix)
            .filter_map(|p| {
                let v = arg(p)?;
                let value = if src(v).ends_with(",)") { v } else { bare(v) };
                (slice(p, p.range().start..v.range().start).trim() == "&").then_some((value.range(), p))
            })
            .collect();
        for n in f.descendants().filter(|n| n.kind() == N::Expression) {
            let borrow = refs.iter().find(|(r, _)| *r == n.range()).map(|(_, p)| *p);
            arguments(root, n, borrow, (minor, mixed), &marks, out);
            let (Some(path), Some(g)) = (first(n), child(n, N::TokenTree)) else {
                continue;
            };
            if !matches!(src(path), "format" | "println") {
                continue;
            }
            let Some(tree) = g.parse_expression() else { continue };
            let (Some(literal), Some(v)) = (first(tree.root()), arg(tree.root())) else {
                continue;
            };
            let base = g.range().start;
            let s = src(literal);
            let Some((i, j)) = s.find('{').zip(s.find('}')).filter(|(i, j)| i < j) else {
                continue;
            };
            let start = base + literal.range().start;
            let field = start + i..start + j + 1;
            let a = base + v.range().start..base + v.range().end;
            match (s.get(i..=j), src(path)) {
                (Some("{}"), "format") => {
                    if src(v).starts_with("format!(") {
                        out.add(
                            "clippy::format_in_format_args",
                            "`format!` in `format!` args",
                            n.range(),
                        );
                    } else if let Some(x) = method(v, "to_string") {
                        out.add(
                            "clippy::to_string_in_format_args",
                            "`to_string` applied to a type that implements `Display` in `format!` args",
                            base + x.range().end..a.end,
                        )
                        .replace(MACHINE, "");
                    }
                }
                (Some("{:p}"), _) => {
                    out.add("clippy::pointer_format", "pointer formatting detected", field);
                }
                (Some("{:?}"), "println") if ty(f, src(v)) == Some("&std::path::Path") => {
                    out.add(
                        "clippy::unnecessary_debug_formatting",
                        "unnecessary `Debug` formatting in `println!` args",
                        a,
                    );
                }
                (Some(spec), _) if spec.starts_with("{:") && src(v).starts_with("format_args!(") => {
                    // Both alternatives replace the same formatting operation in different ways.
                    out.add(
                        "clippy::unused_format_specs",
                        "format specifiers have no effect on `format_args!()`",
                        field,
                    );
                }
                _ => {}
            }
            if src(g).ends_with(",)") {
                let end = g.range().end - 1;
                out.add(
                    "clippy::unnecessary_trailing_comma",
                    "unnecessary trailing comma",
                    end - 1..end,
                )
                .replace(MACHINE, "");
            }
        }
    }
}
