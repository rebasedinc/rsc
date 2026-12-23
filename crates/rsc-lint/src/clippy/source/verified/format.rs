use rsc_analysis::{Ty, Typed};
use rsc_syntax::{
    Edition, Literal,
    format::{Argument, Options, Position},
};

use super::*;

/// One use of an argument in a format string: the index of the argument, whether a number names it, and the range of
/// that name or number in the literal. An implicit value has only the white space after `{`.
struct Use {
    index: Option<usize>,
    number: bool,
    name: Span,
}

/// One placeholder of a format string: its value, the arguments that give its width and its precision, its range in the
/// literal, its other options and its format type.
struct Placeholder {
    value: Use,
    counts: [Option<Use>; 2],
    range: Span,
    options: Options,
    format: String,
}

impl Placeholder {
    // The value, then the arguments of the width and of the precision.
    fn uses(&self) -> impl Iterator<Item = &Use> {
        std::iter::once(&self.value).chain(self.counts.iter().flatten())
    }
}

// The placeholders of a format string literal. `named[k]` is the name of argument `k`, or empty. An inline name such
// as `{x}` that no argument gives has no index. An invalid string gives no result.
fn placeholders(literal: &str, named: &[&str]) -> Option<Vec<Placeholder>> {
    let form = if literal.starts_with('r') {
        Literal::RawStr
    } else {
        Literal::Str
    };
    let used = |a: Argument| Use {
        number: matches!(a.position, Position::Index(_)),
        index: match a.position {
            Position::Next(k) | Position::Index(k) => Some(k),
            Position::Name(name) => named.iter().position(|n| *n == name),
        },
        name: a.range,
    };
    form.placeholders(literal)?
        .map(|read| {
            let p = read.ok()?;
            Some(Placeholder {
                value: used(p.value),
                counts: [p.width.map(used), p.precision.map(used)],
                range: p.range,
                options: p.options,
                format: p.format,
            })
        })
        .collect()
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
                let used: Vec<_> = list
                    .iter()
                    .flat_map(Placeholder::uses)
                    .filter_map(|u| u.index)
                    .collect();
                (0..values.len()).all(|k| used.contains(&k)) && used.iter().all(|k| *k < values.len())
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

// Whether the macro panics with its format string as the message.
fn panics(name: &str) -> bool {
    matches!(name, "panic" | "assert" | "debug_assert")
}

// The rules on the arguments of each direct call of a standard formatting macro or of a marked macro. `borrow` is the
// expression `&n` when one holds the call. `todo!` and `unimplemented!` pass their arguments through a second
// formatting call, and the driver gives no finding there.
fn arguments(
    root: Node<'_>,
    n: Node<'_>,
    borrow: Option<Node<'_>>,
    (minor, mixed): (u32, bool),
    marks: &Marks<'_, '_>,
    types: &mut Inferred<'_>,
    out: &mut Output,
) {
    let (Some(path), Some(g)) = (first(n), child(n, N::TokenTree)) else {
        return;
    };
    let written = src(path).rsplit("::").next().unwrap_or_default();
    let known = match written {
        "format" | "print" | "println" | "eprint" | "eprintln" | "format_args" | "panic" => Some(0),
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
    // These macros show the one argument of `"{}"` without a format string (wiremock).
    if panics(name) && src(literal) == "\"{}\"" && values.len() == 1 {
        return;
    }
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
    let mut borrowed = Vec::new();
    for p in &call.list {
        specs(root, n, &call, p, types, out);
        if !matches!(&*p.format, "" | "?") {
            continue;
        }
        for k in p.uses().filter_map(|u| u.index) {
            // `{:p}` writes an address, so its argument stays a reference.
            let address = call.list.iter().any(|q| q.format == "p" && q.value.index == Some(k));
            if !address
                && !borrowed.contains(&k)
                && let Some(value) = call.values.get(k)
            {
                borrowed.push(k);
                borrows(root, n, &call, value_of(*value), types, out);
            }
        }
    }
    uninlined(n, &call, minor, mixed, out);
    if known.is_some() {
        newline(n, path.range(), &call, out);
        useless(n, &call, borrow, out);
    }
}

// The pinned `unused_format_specs`: `format_args!(..)` ignores the options of its placeholder, and a width below the
// shortest output of the format type changes nothing. `n` is the macro call.
fn specs(root: Node<'_>, n: Node<'_>, call: &Call<'_>, p: &Placeholder, types: &mut Inferred<'_>, out: &mut Output) {
    const RULE: &str = "clippy::unused_format_specs";
    let start = call.base + call.literal.range().start;
    let whole = start + p.range.start..start + p.range.end;
    let counted = p.counts.iter().any(Option::is_some) || p.options.width.is_some() || p.options.precision.is_some();
    if counted || p.options != Options::default() {
        let value = p.value.index.and_then(|k| call.values.get(k)).map(|v| value_of(*v));
        // The compiler joins `(format_args!(..))` with the string around it, so those parentheses stay.
        let mut inner = value;
        while let Some((operator, v)) = inner.map(unwrapped).and_then(references::prefix)
            && operator.starts_with('&')
        {
            inner = Some(unwrapped(v));
        }
        let plain = inner.map(unwrapped);
        let arguments = |v: Node<'_>| called(v) == Some("format_args");
        // The byte of a name that a local with such a value can have.
        let named = match plain {
            None => Some(start + p.value.name.start),
            Some(v) => identifier(v).then(|| call.base + v.range().start),
        };
        let mut local = || {
            let f = holder(root, n.range().start)?;
            let locals = types.of(f)?.locals();
            let bytes = locals.get(locals.at(named?)?)?.value.clone()?;
            nodes(f, N::Expression).find(|v| v.range() == bytes)
        };
        if inner.is_some_and(arguments) || plain.is_none_or(identifier) && local().is_some_and(arguments) {
            let hit = out.add(
                RULE,
                "format specifiers have no effect on `format_args!()`",
                whole.clone(),
            );
            let removed = start + p.value.name.end..whole.end - 1;
            // `format!` writes a text that has the width and the precision.
            match value.filter(|v| counted && arguments(*v)).and_then(first) {
                Some(path) => hit.alternatives(vec![
                    (
                        call.base + path.range().start..call.base + path.range().end,
                        "format".to_owned(),
                    ),
                    (removed, String::new()),
                ]),
                None => hit.edit(removed, REVIEW, ""),
            }
        }
    }
    let prefixed = p.options.alternate && matches!(&*p.format, "b" | "o" | "x" | "X");
    if (prefixed || matches!(&*p.format, "e" | "E" | "p")) && p.options.width.is_some_and(|w| w < 4) {
        out.add(
            RULE,
            "format width has no effect on the output for this format trait",
            whole,
        );
    }
}

// The pinned `useless_borrows_in_formatting`: a formatting macro borrows each argument, so a borrow of a value with a
// size is redundant.
fn borrows(root: Node<'_>, n: Node<'_>, call: &Call<'_>, value: Node<'_>, types: &mut Inferred<'_>, out: &mut Output) {
    let mut peeled = value;
    while let Some((operator, inner)) = references::prefix(unwrapped(peeled))
        && operator.starts_with('&')
        && !operator.contains("raw")
        && !open_ended(root, n, call.base, unwrapped(inner), types)
    {
        peeled = inner;
    }
    if peeled.range() == value.range() {
        return;
    }
    out.add(
        "clippy::useless_borrows_in_formatting",
        format!("redundant reference in `{}!` argument", call.name),
        call.base + value.range().start..call.base + value.range().end,
    )
    .replace(MACHINE, src(peeled).to_owned());
}

// Whether an argument of the macro call `n` can lack a size: the target of a dereference, an element or a field. Each
// other expression gives a value with a size. `base` is the offset of the tokens of the call in the file.
fn open_ended(root: Node<'_>, n: Node<'_>, base: usize, place: Node<'_>, types: &mut Inferred<'_>) -> bool {
    let target = references::prefix(place).filter(|(o, _)| *o == "*").map(|(_, v)| v);
    let index = (place.kind() == N::Postfix && word(place, "[")).then(|| place.child_nodes().last());
    let field = place.kind() == N::Postfix && arg(place).is_some_and(|o| src(o) == ".") && !word(place, "await");
    if target.is_none() && index.is_none() && !field {
        return false;
    }
    let exports = types.exports;
    let typed = holder(root, n.range().start).and_then(|f| types.of(f));
    if let Some(v) = target {
        // The type behind an unknown reference can lack one.
        let ty = typed.and_then(|t| Some(t.deref(&reached(v, base, t)?)));
        return ty.is_none_or(|t| t == Ty::Unknown || lacks(&t, root, exports));
    }
    if let Some(at) = index {
        // `Index` of another type can give `str` or a slice, as `regex::Captures` does.
        let element = |t: &Typed<'_, '_>| {
            let (own, at) = (reached(first(place)?, base, t)?, at?);
            let range = at.kind() == N::Range
                || t.locals()
                    .at(base + at.range().start)
                    .is_some_and(|i| ranged(root, t, i));
            let known = matches!(own.peeled(), Ty::Std("HashMap" | "BTreeMap", _)) || t.first_element(&own).is_some();
            Some(known && !range)
        };
        return typed.and_then(element) != Some(true);
    }
    match typed.and_then(|t| reached(place, base, t)) {
        Some(ty) => lacks(&ty, root, exports),
        None => stated(place, root),
    }
}

// Whether a local can hold a range, by its declaration.
fn ranged(root: Node<'_>, typed: &Typed<'_, '_>, local: usize) -> bool {
    typed.locals().get(local).is_some_and(|l| {
        let text = |r: &Option<Span>| r.clone().map_or("", |r| slice(root, r));
        text(&l.ty).contains("Range") || text(&l.value).contains("..")
    })
}

// The type of a name with its fields in the tokens that start at byte `base` of the file.
fn reached(n: Node<'_>, base: usize, typed: &Typed<'_, '_>) -> Option<Ty> {
    let (mut fields, mut at) = (Vec::new(), unwrapped(n));
    // Each step enters a child, so the depth of the tree bounds the loop.
    while at.kind() == N::Postfix
        && let Some((value, dot)) = first(at).zip(arg(at))
        && src(dot) == "."
    {
        // `a.0.1` holds the number `0.1`.
        fields.extend(slice(at, dot.range().end..at.range().end).rsplit('.').map(str::trim));
        at = unwrapped(value);
    }
    fields.reverse();
    let name = identifier(at) || src(at) == "self";
    name.then(|| typed.place(base + at.range().start, src(at), &fields))
        .flatten()
}

// Whether a value of the type can lack a size. The last field of a struct decides for the struct.
fn lacks(ty: &Ty, root: Node<'_>, exports: Exports<'_>) -> bool {
    let mut ty = ty.clone();
    for _ in 0..8 {
        ty = match &ty {
            Ty::Slice(_) | Ty::Std("str" | "Path" | "OsStr" | "CStr", _) => return true,
            Ty::Param(_) => return src(root).contains("?Sized"),
            Ty::Local(..) => {
                let Some(types) = exports.types else { return true };
                let last = types
                    .declaration(&ty)
                    .filter(|(_, i)| word(*i, "struct"))
                    .and_then(|(_, i)| fields(i).last());
                if last.and_then(|f| child(f, N::Type)).is_some_and(|t| word(t, "dyn")) {
                    return true;
                }
                match types.fields(&ty).pop().filter(|_| last.is_some()) {
                    Some(field) => field,
                    None => return false,
                }
            }
            _ => return false,
        };
    }
    true
}

// Whether a struct of this file states a type without a size for a field with this name or this position, such as
// `ron: str` (ron).
fn stated(place: Node<'_>, root: Node<'_>) -> bool {
    let Some((_, key)) = src(place).rsplit_once('.') else {
        return false;
    };
    let key = key.trim();
    let open = |f: Node<'_>| {
        child(f, N::Type).is_some_and(|t| {
            word(t, "dyn")
                || word(t, "[") && !word(t, ";")
                || matches!(src(t).rsplit("::").next(), Some("str" | "Path" | "OsStr" | "CStr"))
        })
    };
    nodes(root, N::Item).any(|i| match key.parse() {
        Ok(k) => fields(i).nth(k).is_some_and(|f| super::name(f).is_none() && open(f)),
        Err(_) => fields(i).any(|f| super::name(f) == Some(key) && open(f)),
    })
}

// The pinned `uninlined_format_args` from Rust 1.58: the name of each argument that is a plain identifier or `self`
// moves into its placeholder, and the argument goes. An argument that cannot move stops the rule when a number names it,
// or when mixed forms are allowed (`allow-mixed-uninlined-format-args`). A name that the string holds does not stop it.
// Before Rust 2021 a macro that panics shows a lone string without its placeholders, so its names must stay arguments.
fn uninlined(n: Node<'_>, call: &Call<'_>, minor: u32, mixed: bool, out: &mut Output) {
    if minor < 58 || n.edition() < Edition::E2021 && panics(call.name) {
        return;
    }
    let start = call.base + call.literal.range().start;
    let mut fixes = Vec::new();
    // The name replaces the whole width `1$` and the whole precision `.1$` or `.*`.
    let uses = call.list.iter().flat_map(|p| {
        let [width, precision] = p.counts.each_ref().map(Option::as_ref);
        [(Some(&p.value), "", ""), (width, "", "$"), (precision, ".", "$")]
    });
    for (used, before, after) in uses.filter_map(|(u, before, after)| Some((u?, before, after))) {
        let Some(k) = used.index else { continue };
        let Some(value) = call.values.get(k).map(|v| value_of(*v)) else {
            return;
        };
        if value.single_token() == Some(Kind::Ident) || src(value) == "self" {
            // The argument goes with the comma and the name before it.
            let previous = k
                .checked_sub(1)
                .and_then(|i| call.values.get(i))
                .map_or(call.literal, |v| value_of(*v));
            let dollar = src(call.literal)
                .get(used.name.end..)
                .is_some_and(|t| !after.is_empty() && t.starts_with(after));
            fixes.push((
                start + used.name.start - before.len()..start + used.name.end + usize::from(dollar),
                format!("{before}{}{after}", src(value)),
            ));
            fixes.push((
                call.base + previous.range().end..call.base + value.range().end,
                String::new(),
            ));
        } else if used.number || mixed {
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
    let mut types = Inferred::new(exports);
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
            arguments(root, n, borrow, (minor, mixed), &marks, &mut types, out);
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
