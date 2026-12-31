use rsc_analysis::{Ty, Typed};
use rsc_syntax::{
    Edition, Literal,
    format::{Argument, Options, Position},
};

use super::*;

pub(super) const ROWS: &[Row] = &[Row(
    "format_in_format_args pointer_format print_with_newline to_string_in_format_args uninlined_format_args \
     unnecessary_debug_formatting unnecessary_trailing_comma unused_format_specs useless_borrows_in_formatting \
     useless_format write_with_newline println_empty_string writeln_empty_string print_literal write_literal use_debug",
    Check::Node(&[Form::Macro], check),
)];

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
    // Preserve the complete width (`1$`) and precision (`.1$` or `.*`) when changing argument numbers.
    fn positions(&self) -> impl Iterator<Item = (&Use, &'static str, &'static str)> {
        let [width, precision] = self.counts.each_ref().map(Option::as_ref);
        [(Some(&self.value), "", ""), (width, "", "$"), (precision, ".", "$")]
            .into_iter()
            .filter_map(|(u, before, after)| Some((u?, before, after)))
    }

    // The value, then the arguments of the width and of the precision.
    fn uses(&self) -> impl Iterator<Item = &Use> {
        self.positions().map(|(u, _, _)| u)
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

/// A direct call of a formatting macro: its name, its format string, the arguments after the string and the placeholders
/// of the string.
struct Call<'a> {
    name: &'a str,
    literal: Node<'a>,
    values: &'a [Node<'a>],
    list: Vec<Placeholder>,
}

impl<'a> Call<'a> {
    fn position(&self, u: &Use, before: &str, after: &str, name: &str) -> (Span, String) {
        let base = self.literal.range().start;
        let dollar = !after.is_empty()
            && src(self.literal)
                .get(u.name.end..)
                .is_some_and(|s| s.starts_with(after));
        let span = base + u.name.start - before.len()..base + u.name.end + usize::from(dollar);
        (span, format!("{before}{name}{after}"))
    }

    // Include the comma and any explicit argument name. The preceding value stays in place.
    fn removal(&self, index: usize) -> Span {
        let previous = index.checked_sub(1).map_or(self.literal, |i| self.values[i]);
        previous.range().end..self.values[index].range().end
    }
}

// An address requires a reference. Another use can need the allocated string.
// Count each value, width and precision once, including numbered uses after the current placeholder.
#[derive(Clone, Default)]
struct Usage {
    count: usize,
    address: bool,
    borrowed: bool,
}

// The value of an argument, without the name of a named argument `name = value`.
fn value_of(v: Node<'_>) -> Node<'_> {
    match binary(v) {
        Some([key, o, value]) if src(o) == "=" && identifier(key) => value,
        _ => v,
    }
}

/// The names that the `use` items of a file or a `#[macro_use] extern crate` of the crate root bind to a macro of another
/// crate that `#[clippy::format_args]` marks.
pub(super) fn bound<'a>(uses: &[Node<'a>], crates: &[&str], macros: &[&'a str]) -> Vec<(String, &'a str)> {
    // A glob and a `#[macro_use] extern crate` bind each macro under the path by its own name.
    let under = |prefix: &str| {
        let owned = macros
            .iter()
            .filter(|m| m.rsplit_once("::").is_some_and(|(p, _)| p == prefix));
        owned.map(|m| (last(m).to_owned(), last(m))).collect::<Vec<_>>()
    };
    let mut bound: Vec<_> = crates.iter().copied().flat_map(under).collect();
    for item in uses.iter().filter(|_| !macros.is_empty()) {
        for (path, _, name) in crate::check::imports::leaves(*item, item.source()) {
            let path: Vec<_> = path.iter().filter_map(|s| str::from_utf8(s).ok()).collect();
            let full = path.join("::");
            match name.map(str::from_utf8) {
                Some(Ok("*")) => bound.extend(under(&full)),
                Some(Ok(name)) => {
                    bound.extend(
                        macros
                            .iter()
                            .filter(|m| **m == full)
                            .map(|m| (name.to_owned(), last(m))),
                    );
                }
                _ => {}
            }
        }
    }
    bound
}

// The name of the marked macro that `path!` calls, as the driver names it in a message.
fn marked<'a>(cx: &Cx<'a>, path: &str) -> Option<&'a str> {
    let path = path.trim_start_matches("::");
    let local = |name: &str| cx.krate.marked.iter().copied().find(|l| *l == name);
    match path.rsplit_once("::") {
        Some(("crate", name)) => local(name),
        Some(_) => cx.krate.package.macros.iter().find(|m| **m == path).map(|m| last(m)),
        None => local(path).or_else(|| {
            let mut bound = cx.krate.files[cx.file].macros.iter();
            bound.find(|(n, _)| n == path).map(|(_, m)| *m)
        }),
    }
}

// The name of a macro without its path.
fn last(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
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

// The pinned `write_with_newline` and `print_with_newline`: the format string of `write!`, `print!` or `eprint!` ends
// in its only line break (`\n` or `\r`). The edit calls the `ln` form and removes the `\n` escape. When the break is
// the whole string, it removes the string, and for `write!` also the comma before it. Another form gets no edit.
fn newline(n: Node<'_>, head: Span, call: &Call<'_>, out: &mut Output) {
    let name = call.name;
    if !matches!(name, "write" | "print" | "eprint") {
        return;
    }
    let text = src(call.literal);
    let Some(value) = text::unescape(text) else { return };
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
    let Span { start, end } = call.literal.range();
    let removed = if value == "\n" {
        let comma = slice(n, head.end..start).rfind(',').map(|i| head.end + i);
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
fn useless(cx: &Cx<'_>, n: Node<'_>, call: &Call<'_>, out: &mut Output) {
    if call.name != "format" || !call.values.is_empty() || !call.list.is_empty() {
        return;
    }
    let text = src(call.literal);
    let Some(value) = text::unescape(text) else { return };
    let plain = text.replace("{{", "{").replace("}}", "}");
    let around = cx.parents(cx.enclosed(n)).next();
    let borrow = around.filter(|p| references::prefix(*p).is_some_and(|(sign, _)| sign == "&"));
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

// The argument that holds the format string of a standard macro.
fn position(name: &str) -> Option<usize> {
    match name {
        "format" | "print" | "println" | "eprint" | "eprintln" | "format_args" | "panic" => Some(0),
        "write" | "writeln" | "assert" | "debug_assert" => Some(1),
        "assert_eq" | "assert_ne" | "debug_assert_eq" | "debug_assert_ne" => Some(2),
        _ => None,
    }
}

// A named argument can supply a placeholder that looks like a use of a local.
pub(super) fn captures(cx: &Cx<'_>, call: Node<'_>, at: Span) -> Option<bool> {
    let name = called(call)?;
    let index = position(name)?;
    if cx.krate.types.defines_macro(name) || !cx.implicit_prelude(cx.inner?) {
        return None;
    }
    let tree = child(call, N::TokenTree)?.parse_expression()?;
    let mut parts = tree.root().child_nodes();
    let literal = parts.nth(index)?;
    let start = literal.range().start;
    let named: Vec<_> = parts.map(key).collect();
    let list = placeholders(src(literal), &named)?;
    let arg = list
        .iter()
        .flat_map(Placeholder::uses)
        .find(|a| start + a.name.start == at.start && start + a.name.end == at.end)?;
    Some(arg.index.is_none())
}

// The rules on a direct call of a standard formatting macro or of a marked macro. `todo!` and `unimplemented!` pass their
// arguments through a second formatting call, and the driver gives no finding there.
fn check<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let (Some(path), Some(g)) = (first(n), child(n, N::TokenTree)) else {
        return;
    };
    let written = src(path).rsplit("::").next().unwrap_or_default();
    let known = position(written);
    let Some(name) = known.map(|_| written).or_else(|| marked(cx, src(path))) else {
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
    };
    let standard = known.is_some() && standard(cx, src(path));
    let output = standard && matches!(name, "print" | "println" | "eprint" | "eprintln" | "write" | "writeln");
    if output && name.ends_with("ln") && text::unescape(src(literal)).is_some_and(|s| s.is_empty()) {
        empty(n, &call, out);
    }
    let mut usage = vec![Usage::default(); values.len()];
    for p in &call.list {
        for i in p.uses().filter_map(|u| u.index) {
            let Some(entry) = usage.get_mut(i) else { return };
            entry.count += 1;
            entry.address |= p.format == "p" && p.value.index == Some(i);
        }
    }
    let mut literals = Vec::new();
    let typed = cx.inner.and_then(|f| cx.typed(f));
    for p in &call.list {
        specs(&call, p, typed, out);
        if (standard || known.is_none())
            && p.format.is_empty()
            && p.options == Options::default()
            && p.counts.iter().all(Option::is_none)
            && let Some(i) = p.value.index
            && usage[i].count == 1
        {
            let v = value_of(values[i]);
            if output && v.kind() == N::Literal {
                if let Some(text) = literal_text(src(v), src(literal).starts_with('r')) {
                    literals.push((i, p, v.range(), text));
                }
            } else {
                display(cx, n, name, v, typed, out);
            }
        }
        if output
            && p.format == "?"
            && !cx
                .parents(n)
                .any(|i| form(i) == Form::Impl && token(i, "Debug").is_some())
        {
            let at = literal.range().start;
            out.add(
                "clippy::use_debug",
                "use of `Debug`-based formatting",
                at + p.range.start..at + p.range.end,
            );
        }
        if !matches!(&*p.format, "" | "?") {
            continue;
        }
        for k in p.uses().filter_map(|u| u.index) {
            let entry = &mut usage[k];
            if !entry.address && !entry.borrowed {
                entry.borrowed = true;
                borrows(&call, value_of(values[k]), typed, out);
            }
        }
    }
    literal_arguments(&call, literals, out);
    uninlined(cx, n, &call, out);
    if known.is_some() {
        newline(n, path.range(), &call, out);
        useless(cx, n, &call, out);
    }
    if matches!(src(path), "format" | "println") {
        single(cx, n, &call, out);
    }
}

// An unqualified name can refer to a local definition or an imported macro.
fn standard(cx: &Cx<'_>, name: &str) -> bool {
    !name.contains("::")
        && cx.krate.macro_use.is_empty()
        && !cx.krate.types.defines_macro(name)
        && cx.item.is_some_and(|item| {
            !cx.krate.facts.imports_macro(cx.file, item.range().start, name) && cx.implicit_prelude(item)
        })
}

// The value supplies just one plain Display placeholder. Other uses can need the allocated string.
fn display(cx: &Cx<'_>, n: Node<'_>, name: &str, v: Node<'_>, typed: Option<&Typed<'_>>, out: &mut Output) {
    if called(v) == Some("format") && first(v).is_some_and(|p| standard(cx, src(p))) {
        out.add(
            "clippy::format_in_format_args",
            format!("`format!` in `{name}!` args"),
            n.range(),
        );
    } else if let Some(x) = method(v, "to_string")
        && let Some(t) = typed
        && t.selects(v, "string::ToString::to_string")
        && let Some(ty) = t.ty(x)
        && t.holds(&ty, "fmt::Display") == Some(true)
        && t.holds(&ty, "marker::Sized") == Some(true)
    {
        out.add(
            "clippy::to_string_in_format_args",
            format!("`to_string` applied to a type that implements `Display` in `{name}!` args"),
            x.range().end..v.range().end,
        )
        .replace(MACHINE, "");
    }
}

// With `writeln!` the destination remains. Remove the comma before the empty format string too.
fn empty(n: Node<'_>, call: &Call<'_>, out: &mut Output) {
    let name = call.name;
    let rule = if name == "writeln" {
        "clippy::writeln_empty_string"
    } else {
        "clippy::println_empty_string"
    };
    let hit = out.add(rule, format!("empty string literal in `{name}!`"), n.range());
    if matches::commented(n) {
        return;
    }
    let mut start = call.literal.range().start;
    if name == "writeln" {
        let Some(comma) = slice(n, n.range().start..start).rfind(',') else {
            return;
        };
        start = n.range().start + comma;
    }
    hit.edit(start..n.range().end - 1, MACHINE, "");
}

// Keep the spelling of ordinary string escapes. A raw destination cannot interpret a cooked escape.
fn literal_text(s: &str, raw: bool) -> Option<String> {
    if matches!(s, "true" | "false") {
        return Some(s.to_owned());
    }
    if !s.starts_with(['"', '\'', 'r']) {
        return None;
    }
    if raw && s.starts_with('"') {
        let mut chars = s.chars();
        while let Some(c) = chars.next() {
            if c == '\\' && !matches!(chars.next(), Some('\\' | '"')) {
                return None;
            }
        }
    }
    let value = text::unescape(s)?;
    if !raw && s.starts_with('"') && !value.contains(['{', '}']) {
        return Some(s.strip_prefix('"')?.strip_suffix('"')?.to_owned());
    }
    let value = value.replace('{', "{{").replace('}', "}}");
    if raw {
        return Some(value);
    }
    if s.starts_with('r') {
        return Some(value.replace('\\', "\\\\").replace('"', "\\\""));
    }
    let quoted = format!("{value:?}");
    Some(quoted.strip_prefix('"')?.strip_suffix('"')?.to_owned())
}

// One warning covers all the literals. Numbered arguments after a deletion must still refer to the same value.
fn literal_arguments(call: &Call<'_>, literals: Vec<(usize, &Placeholder, Span, String)>, out: &mut Output) {
    let rule = if call.name.starts_with("write") {
        "clippy::write_literal"
    } else {
        "clippy::print_literal"
    };
    let Some(span) = literals
        .iter()
        .map(|(_, _, r, _)| r.clone())
        .reduce(|a, b| a.start.min(b.start)..a.end.max(b.end))
    else {
        return;
    };
    let hit = out.add(rule, "literal with an empty format string", span);
    let start = call.literal.range().start;
    let mut edits = Vec::new();
    let mut removed = Vec::new();
    for (i, p, _, value) in literals {
        if src(call.literal).starts_with('r') && value.contains(['"', '#']) {
            return;
        }
        edits.push((start + p.range.start..start + p.range.end, value));
        edits.push((call.removal(i), String::new()));
        removed.push(i);
    }
    removed.sort_unstable();
    for p in &call.list {
        if p.value.index.is_some_and(|i| removed.binary_search(&i).is_ok()) {
            continue;
        }
        for (u, before, after) in p.positions().filter(|(u, _, _)| u.number) {
            let Some(i) = u.index else { return };
            let index = i - removed.partition_point(|k| *k < i);
            edits.push(call.position(u, before, after, &index.to_string()));
        }
    }
    hit.parts(MACHINE, edits);
}

// The rules on the first placeholder and the first argument.
fn single(cx: &Cx<'_>, n: Node<'_>, call: &Call<'_>, out: &mut Output) {
    let (Some(p), Some(&v)) = (call.list.first(), call.values.first()) else {
        return;
    };
    match (src(call.literal).get(p.range.clone()), call.name) {
        (Some("{:p}"), _) => {
            let start = call.literal.range().start;
            let field = start + p.range.start..start + p.range.end;
            out.add("clippy::pointer_format", "pointer formatting detected", field);
        }
        (Some("{:?}"), "println") if cx.top.and_then(|f| ty(f, src(v))) == Some("&std::path::Path") => {
            out.add(
                "clippy::unnecessary_debug_formatting",
                "unnecessary `Debug` formatting in `println!` args",
                v.range(),
            );
        }
        _ => {}
    }
    if src(n).ends_with(",)") {
        let end = n.range().end - 1;
        out.add(
            "clippy::unnecessary_trailing_comma",
            "unnecessary trailing comma",
            end - 1..end,
        )
        .replace(MACHINE, "");
    }
}

// The pinned `unused_format_specs`: `format_args!(..)` ignores the options of its placeholder, and a width below the
// shortest output of the format type changes nothing.
fn specs(call: &Call<'_>, p: &Placeholder, typed: Option<&Typed<'_>>, out: &mut Output) {
    const RULE: &str = "clippy::unused_format_specs";
    let start = call.literal.range().start;
    let whole = start + p.range.start..start + p.range.end;
    let counted = p.counts.iter().any(Option::is_some) || p.options.width.is_some() || p.options.precision.is_some();
    if counted || p.options != Options::default() {
        let value = p.value.index.and_then(|k| call.values.get(k)).map(|v| value_of(*v));
        let captured = start + p.value.name.start..start + p.value.name.end;
        let ty = typed.and_then(|t| match value {
            Some(value) => t.ty(value),
            None => t.place(captured.start, slice(call.literal, captured.clone()), &[]),
        });
        let arguments = |v: &Node<'_>| called(*v) == Some("format_args");
        // The compiler joins `(format_args!(..))` with the string around it.
        let joined = value.is_some_and(|v| !arguments(&v) && arguments(&unwrapped(v)));
        if !joined && ty.is_some_and(|ty| matches!(ty.peeled(), Ty::Std("Arguments", _))) {
            let hit = out.add(
                RULE,
                "format specifiers have no effect on `format_args!()`",
                whole.clone(),
            );
            let removed = start + p.value.name.end..whole.end - 1;
            // `format!` writes a text that has the width and the precision.
            match value.filter(|v| counted && arguments(v)).and_then(first) {
                Some(path) => {
                    hit.alternatives(
                        REVIEW,
                        vec![(path.range(), "format".to_owned()), (removed, String::new())],
                    );
                }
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
fn borrows(call: &Call<'_>, value: Node<'_>, typed: Option<&Typed<'_>>, out: &mut Output) {
    let mut peeled = value;
    while let Some((operator, inner)) = references::prefix(unwrapped(peeled))
        && operator.starts_with('&')
        && !operator.contains("raw")
        && !open_ended(unwrapped(inner), typed)
    {
        peeled = inner;
    }
    if peeled.range() == value.range() {
        return;
    }
    out.add(
        "clippy::useless_borrows_in_formatting",
        format!("redundant reference in `{}!` argument", call.name),
        value.range(),
    )
    .replace(MACHINE, src(peeled).to_owned());
}

// Whether an argument of a formatting macro can lack a size. Only the target of a dereference, an element and a field can.
// A field of an unknown type counts as one with a size, because only the last field of few structs lacks it.
fn open_ended(n: Node<'_>, typed: Option<&Typed<'_>>) -> bool {
    let sized = || typed.and_then(|t| t.holds(&t.ty(n)?, "marker::Sized"));
    match n.kind() {
        N::Prefix => src(n).starts_with('*') && sized() != Some(true),
        N::Postfix if src(n).ends_with(']') => sized() != Some(true),
        N::Postfix => sized() == Some(false),
        _ => false,
    }
}

// The pinned `uninlined_format_args` from Rust 1.58: the name of each argument that is a plain identifier or `self`
// moves into its placeholder, and the argument goes. An argument that cannot move stops the rule when a number names it,
// or when mixed forms are allowed (`allow-mixed-uninlined-format-args`). A name that the string holds does not stop it.
// Before Rust 2021 a macro that panics shows a lone string without its placeholders, so its names must stay arguments.
fn uninlined(cx: &Cx<'_>, n: Node<'_>, call: &Call<'_>, out: &mut Output) {
    if cx.minor < 58 || n.edition() < Edition::E2021 && panics(call.name) {
        return;
    }
    let mixed = cx.config.boolean("allow-mixed-uninlined-format-args") == Some(true);
    let mut fixes = Vec::new();
    for (used, before, after) in call.list.iter().flat_map(Placeholder::positions) {
        let Some(k) = used.index else { continue };
        let Some(value) = call.values.get(k).map(|v| value_of(*v)) else {
            return;
        };
        if value.single_token() == Some(Kind::Ident) || src(value) == "self" {
            fixes.push(call.position(used, before, after, src(value)));
            fixes.push((call.removal(k), String::new()));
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
