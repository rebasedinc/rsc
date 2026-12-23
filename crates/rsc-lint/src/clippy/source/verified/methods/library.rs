//! Rules of other pinned passes on one function or one method of the standard library.

use super::strings::{character, string};
use super::*;
use eager::eager;
use references::prefix;

const BYTES: &str = "clippy::string_lit_as_bytes";

/// The functions between a number and its bytes, with the rule on each order.
const ORDERS: [(&str, &str); 3] = [
    ("ne", "clippy::host_endian_bytes"),
    ("le", "clippy::little_endian_bytes"),
    ("be", "clippy::big_endian_bytes"),
];

// The form of the pinned `str_to_string` with the method as an argument.
fn passed(args: &[Node<'_>], out: &mut Output) {
    for path in args.iter().filter(|a| src(**a) == "str::to_string") {
        let message = "`ToString::to_string` used as `&str` to `String` converter";
        out.add("clippy::str_to_string", message, path.range())
            .replace(MACHINE, "str::to_owned");
    }
}

/// The checks of a call of a method.
pub(super) fn method<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    passed(&call.args, out);
    let span = body.span(call.node);
    let text = |n: Node<'a>| slice(n, body.span(n));
    match (call.name, call.args.as_slice()) {
        ("splitn" | "rsplitn", [_, value])
        | (
            "contains" | "starts_with" | "ends_with" | "find" | "rfind" | "split" | "split_inclusive" | "rsplit"
            | "split_terminator" | "rsplit_terminator" | "split_once" | "rsplit_once" | "matches" | "rmatches"
            | "match_indices" | "rmatch_indices" | "trim_start_matches" | "trim_end_matches",
            [value],
        )
        | ("replace", [value, _])
        | ("replacen", [value, _, _])
            if body.textual(call) || body.is(call.receiver, strings::TEXT) =>
        {
            pattern(body, *value, out);
        }
        ("is_some", []) => {
            let digit = unwrapped(call.receiver);
            // `is_digit` is a constant function since Rust 1.87.
            if body.minor < 87 && body.constant(call.node).is_some() {
                return;
            }
            let parts: Vec<_> = digit.child_nodes().collect();
            let edit = match (Call::any(digit), &parts[..]) {
                (Some(test), [_, radix]) if test.name == "to_digit" => body
                    .is(test.receiver, &["char"])
                    .then(|| format!("{}.is_digit({})", text(test.receiver), text(*radix))),
                (None, [path, value, radix]) if src(*path) == "char::to_digit" => {
                    Some(format!("char::is_digit({}, {})", text(*value), text(*radix)))
                }
                _ => None,
            };
            if let Some(edit) = edit {
                out.add("clippy::to_digit_is_some", "use of `.to_digit(..).is_some()`", span)
                    .replace(MACHINE, edit);
            }
        }
        ("to_string", []) => {
            if matches!(body.typed.ty(call.receiver), Some(Ty::Ref(_, ty)) if matches!(*ty, Ty::Std("str", _))) {
                out.add("clippy::str_to_string", "`to_string()` called on a `&str`", span)
                    .replace(MACHINE, format!("{}.to_owned()", text(call.receiver)));
            }
        }
        ("as_bytes", []) => {
            let value = unwrapped(call.receiver);
            if called(value) == Some("include_str") {
                let edit = src(value).replacen("include_str", "include_bytes", 1);
                out.add(BYTES, "calling `as_bytes()` on `include_str!(..)`", span)
                    .replace(MACHINE, edit);
            } else if short(value) {
                // A pattern of `match` takes the slice, and a byte string is an array.
                let matched = body.around(call.node).next().filter(|p| word(*p, "match"));
                if matched
                    .and_then(first)
                    .is_none_or(|v| unwrapped(v).range() != call.node.range())
                {
                    out.add(BYTES, "calling `as_bytes()` on a string literal", span)
                        .replace(MACHINE, format!("b{}", src(value)));
                }
            }
        }
        ("into_bytes", []) => {
            let copy = Call::any(call.receiver).filter(|c| matches!(c.name, "to_owned" | "to_string"));
            if let Some(value) = copy.map(|c| unwrapped(c.receiver)).filter(|v| short(*v)) {
                out.add(BYTES, "calling `into_bytes()` on a string literal", span)
                    .replace(MACHINE, format!("b{}.to_vec()", src(value)));
            }
        }
        (name, []) if let Some(order) = name.strip_prefix("to_").and_then(|n| n.strip_suffix("_bytes")) => {
            if matches!(body.typed.ty(call.receiver).as_ref().map(Ty::peeled), Some(Ty::Std(own, _)) if number(own)) {
                endian(body, "to", order, call.member.clone(), out);
            }
        }
        _ => {}
    }
}

/// The checks of a call of a path.
pub(super) fn function<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, path: Node<'a>, args: &[Node<'a>], out: &mut Output) {
    let Some(name) = path.tokens().filter(|(k, _)| *k == Kind::Ident).last().map(|(_, r)| r) else {
        return;
    };
    passed(args, out);
    let owner = || body.typed.qualifier(path);
    match (slice(path, name.clone()), args) {
        ("create_dir", [_]) if body.foreign(path, "fs::create_dir") => {
            let mut parts = vec![(name.end..name.end, "_all".to_owned())];
            if identifier(path) {
                parts.push((name.start..name.start, "std::fs::".to_owned()));
            }
            out.add(
                "clippy::create_dir",
                "calling `std::fs::create_dir` where there may be a better way",
                body.span(n),
            )
            .parts(REVIEW, parts);
        }
        ("size_of_val", [value]) if body.foreign(path, "mem::size_of_val") => {
            if matches!(body.typed.ty(*value), Some(Ty::Ref(_, inner)) if inner.is_ref()) {
                out.add(
                    "clippy::size_of_ref",
                    "argument to `size_of_val()` is a reference to a reference",
                    body.span(n),
                );
            }
        }
        ("forget", [value]) if body.foreign(path, "mem::forget") => {
            let what = match body.typed.ty(*value) {
                Some(Ty::Std("Vec" | "VecDeque" | "LinkedList" | "BTreeMap" | "Box" | "Rc" | "Arc", _)) => {
                    "`Drop` type"
                }
                Some(ty @ Ty::Local(..)) if body.typed.types().implements(&ty, "ops::Drop") => "`Drop` type",
                Some(Ty::Std("String" | "PathBuf" | "OsString" | "HashMap" | "HashSet" | "BTreeSet" | "File", _)) => {
                    "type with `Drop` fields"
                }
                _ => return,
            };
            out.add(
                "clippy::mem_forget",
                format!("usage of `mem::forget` on {what}"),
                body.span(n),
            );
        }
        ("from_str_radix", [text, radix]) if src(unwrapped(*radix)).trim_end_matches("u32") == "10" => {
            let ty = match owner() {
                Ty::Std("NonZero", args) if body.minor >= 98 && args.first().is_some_and(whole) => {
                    slice(path, path.range().start..name.start)
                        .trim_end()
                        .trim_end_matches("::")
                }
                ty @ Ty::Std(own, _) if whole(&ty) => own,
                _ => return,
            };
            if body.constant(n).is_some() {
                return;
            }
            // `parse` borrows the text itself.
            let lent = prefix(unwrapped(*text))
                .filter(|(sign, _)| *sign == "&")
                .map(|(_, v)| v);
            let value = lent.filter(|v| body.is(*v, strings::TEXT)).unwrap_or(*text);
            out.add(
                "clippy::from_str_radix_10",
                "this call to `from_str_radix` can be replaced with a call to `str::parse`",
                body.span(n),
            )
            .replace(REVIEW, format!("{}.parse::<{ty}>()", receiver(value)));
        }
        (found, [_])
            if let Some((way, order)) = found.strip_suffix("_bytes").and_then(|n| n.split_once('_'))
                && matches!(way, "from" | "to")
                && matches!(owner(), Ty::Std(own, _) if number(own)) =>
        {
            endian(body, way, order, name, out);
        }
        _ => {}
    }
}

fn whole(ty: &Ty) -> bool {
    matches!(ty, Ty::Std(name, _) if rsc_analysis::INTEGERS.contains(name))
}

fn number(ty: &str) -> bool {
    rsc_analysis::INTEGERS.contains(&ty) || matches!(ty, "f16" | "f32" | "f64" | "f128")
}

// An ASCII string literal with at most 32 bytes.
fn short(n: Node<'_>) -> bool {
    string(n).is_some_and(|text| text.is_ascii() && text.len() <= 32)
}

// The pinned `endian_bytes` rules. An order whose rule is off here can replace the order of the call.
fn endian(body: &Body<'_, '_, '_>, way: &str, order: &str, name: Span, out: &mut Output) {
    let Some((_, rule)) = ORDERS.iter().find(|(o, _)| *o == order) else {
        return;
    };
    let others = ORDERS
        .iter()
        .filter(|(_, other)| other != rule && body.exports.on(other, name.start) == Some(false));
    let edits: Vec<_> = others
        .map(|(o, _)| (name.clone(), format!("{way}_{o}_bytes")))
        .collect();
    let report = out.add(rule, format!("use of `{way}_{order}_bytes`"), name);
    if !edits.is_empty() {
        report.alternatives(REVIEW, edits);
    }
}

// The pinned `single_char_pattern` and `manual_pattern_char_comparison`: the pattern of a method of `str`.
fn pattern<'a>(body: &Body<'_, '_, 'a>, value: Node<'a>, out: &mut Output) {
    let span = body.span(value);
    if string(unwrapped(value)).is_some_and(|text| text.len() == 1)
        && let Some(edit) = character(unwrapped(value))
    {
        out.add(
            "clippy::single_char_pattern",
            "single-character string constant used as pattern",
            span,
        )
        .replace(MACHINE, edit);
    } else if let Some(test) = Closure::of(value)
        && let Some(name) = test.parameter()
        && let Some(all) = body.characters(test.body, name)
        && (all.len() == 1 || body.minor >= 58)
    {
        let edit = if let [one] = all[..] {
            one.to_owned()
        } else {
            format!("[{}]", all.join(", "))
        };
        out.add(
            "clippy::manual_pattern_char_comparison",
            "this manual char comparison can be written more succinctly",
            span,
        )
        .replace(MACHINE, edit);
    }
}

impl<'a> Body<'_, '_, 'a> {
    // The characters that a test compares with the local `name`, when it does nothing else.
    fn characters(&self, test: Node<'a>, name: &str) -> Option<Vec<&'a str>> {
        let test = unwrapped(test);
        if let Some([a, o, b]) = binary(test) {
            return match src(o) {
                "||" => Some([self.characters(a, name)?, self.characters(b, name)?].concat()),
                "==" => {
                    let other = if names(a, name) { b } else { a };
                    if !names(a, name) && !names(b, name) {
                        return None;
                    }
                    let ready =
                        self.is(other, &["char"]) && eager(other, Some(&Ty::Unknown), Some(self.typed)) == Some(true);
                    ready.then(|| vec![slice(other, self.span(other))])
                }
                _ => None,
            };
        }
        let group = child(test, N::TokenTree).filter(|_| called(test) == Some("matches"))?;
        let [value, pattern] = group.child_nodes().collect::<Vec<_>>()[..] else {
            return None;
        };
        let all = if word(pattern, "|") {
            pattern.child_nodes().collect()
        } else {
            vec![pattern]
        };
        let literal = |p: Node<'a>| {
            nodes(p, N::Literal)
                .next()
                .map(src)
                .filter(|t| *t == src(p) && t.starts_with('\''))
        };
        names(value, name).then(|| all.into_iter().map(literal).collect::<Option<_>>())?
    }
}
