//! The rules on `unwrap` and `expect`, and on a call after `map`, `filter`, `ok` or a search of an iterator.

use super::super::options::reindent;
use super::super::text::Text;
use super::*;

const VARIANT: &str = "clippy::manual_is_variant_and";
const DEFAULT: &str = "clippy::map_unwrap_or";

/// The name of an `Option` or a `Result` in a message, and the test of its value.
fn kind(ty: &Ty) -> Option<(&'static str, &'static str)> {
    match ty {
        Ty::Std("Option", _) => Some(("an `Option`", "is_some_and")),
        Ty::Std("Result", _) => Some(("a `Result`", "is_ok_and")),
        _ => None,
    }
}

/// A closure or a path that tests a value, or the opposite test.
fn test(body: &Body<'_, '_, '_>, f: Node<'_>, opposite: bool) -> Option<String> {
    let f = unwrapped(f);
    if f.kind() == N::Path {
        return Some(if opposite {
            format!("|x| !{}(x)", src(f))
        } else {
            src(f).to_owned()
        });
    }
    let f = Closure::of(f)?;
    let value = Text::of(f.body, Some(body.typed));
    Some(format!("{} {}", f.header(), if opposite { value.not() } else { value }))
}

/// The pinned `unwrap_used` and `expect_used`: a call `n` of the method `name` on `value`.
pub(super) fn used<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, name: &str, value: Node<'a>, out: &mut Output) {
    let Some(ty) = body.typed.ty(value) else { return };
    let error = name.ends_with("_err");
    let rule = if name.starts_with("unwrap") {
        "clippy::unwrap_used"
    } else {
        "clippy::expect_used"
    };
    let types = body.typed.types();
    let what = match ty.peeled() {
        Ty::Std("Option", _) if !error => "an `Option`",
        // The other variant of a `Result` can have a type without values.
        Ty::Std("Result", args) if let Some(other) = args.get(usize::from(!error)) => {
            let empty = types
                .declaration(other)
                .is_some_and(|(_, d)| word(d, "enum") && fields(d).next().is_none());
            if empty || *other == Ty::Unknown && !body.fails(value) {
                return;
            }
            "a `Result`"
        }
        _ => return,
    };
    let allowed = body.config.strings("allow-unwrap-types");
    let guarded = matches!(ty.peeled(), Ty::Std("Result", args) if matches!(args.get(1), Some(Ty::Std("PoisonError", _) | Ty::Unknown)));
    let exempt = |path: &&str| match path.strip_prefix("std::").or_else(|| path.strip_prefix("core::")) {
        Some("option::Option") => what == "an `Option`",
        Some("result::Result") => what == "a `Result`",
        Some("sync::LockResult") => guarded,
        // The rule cannot read another path.
        _ => true,
    };
    let settings = ["allow-unwrap-in-consts", "allow-expect-in-consts"];
    let constant = body
        .config
        .boolean(settings[usize::from(rule == "clippy::expect_used")])
        == Some(true);
    if !allowed.iter().any(exempt) && !(constant && body.compiled(n)) {
        out.add(rule, format!("used `{name}()` on {what} value"), body.span(n));
    }
}

/// The pinned `map_unwrap_or`, and the form of `manual_is_variant_and` with `unwrap_or_default`: a default value after
/// `map`. Gives whether the call gets a report.
pub(super) fn defaulted<'a>(
    body: &Body<'_, '_, 'a>,
    call: &Call<'a>,
    map: &Call<'a>,
    f: Node<'a>,
    out: &mut Output,
) -> bool {
    let Some(ty) = body.typed.ty(map.receiver) else {
        return false;
    };
    let Some((what, test)) = kind(ty.peeled()).filter(|(_, test)| *test == "is_some_and" || body.minor >= 41) else {
        return false;
    };
    let span = body.span(call.node);
    let after = body.span(map.node).end..span.end;
    match call.args[..] {
        [other] if call.name == "unwrap_or" => {
            if !body.typed.ty(other).is_some_and(|ty| body.typed.copy(&ty)) && body.named_before(call.node, other) {
                return false;
            }
            let none = test == "is_some_and" && body.typed.variant(unwrapped(other)) == Some("None");
            let (default, method) = match src(unwrapped(other)) {
                _ if none => ("None", "and_then"),
                "false" if body.minor >= 70 => ("false", test),
                _ => ("<a>", "map_or"),
            };
            let message = format!("called `map(<f>).unwrap_or({default})` on {what} value");
            let report = out.add(DEFAULT, message, span);
            let mut parts = vec![(map.member.clone(), method.to_owned()), (after, String::new())];
            if method == "map_or" {
                let start = body.span(f).start;
                parts.push((start..start, format!("{}, ", slice(other, body.span(other)))));
            }
            // An argument that a coercion changes can have another type as the argument of `map_or`.
            if method != "map_or" || body.typed.coerces(other) == Some(false) {
                report.parts(MACHINE, parts);
            }
        }
        [] => match body.typed.ty(call.node) {
            Some(Ty::Std("bool", _)) if body.minor >= 70 && !ty.is_ref() => {
                let message = format!("called `map(<f>).unwrap_or_default()` on {what} value");
                out.add(VARIANT, message, map.member.start..span.end)
                    .replace(MACHINE, format!("{test}({})", slice(f, body.span(f))));
            }
            Some(ty) if body.minor >= 98 && certain(&ty) && ty != Ty::Std("bool", Vec::new()) => {
                out.add(
                    DEFAULT,
                    format!("called `map(_).unwrap_or_default()` on {what} value"),
                    span,
                )
                .parts(
                    MACHINE,
                    vec![
                        (after, String::new()),
                        (map.member.clone(), "map_or_default".to_owned()),
                    ],
                );
            }
            _ => return false,
        },
        [other] => {
            // Both arguments of `map_or_else` can borrow a local only when at most one of them changes it.
            let changes = |n: Node<'a>, place: Node<'a>| {
                let mut uses = nodes(n, N::Path).filter(|p| src(*p) == src(place));
                super::super::unwraps::mutated(n, place, body.typed)
                    || uses.any(|p| body.next(p).is_some() && body.shared(p) != Some(true))
            };
            let mut places = nodes(map.receiver, N::Path).filter(|p| identifier(*p));
            if places.any(|p| changes(map.receiver, p) && changes(other, p)) {
                return false;
            }
            let [receiver, other, f] = [map.receiver, other, f].map(|n| slice(n, body.span(n)));
            out.add(
                DEFAULT,
                format!("called `map(<f>).unwrap_or_else(<g>)` on {what} value"),
                span,
            )
            .replace(MACHINE, format!("{receiver}.map_or_else({other}, {f})"));
        }
        _ => return false,
    }
    true
}

/// The form of the pinned `manual_is_variant_and` with a comparison: `x.map(f) == Some(true)`.
pub(super) fn compared<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, out: &mut Output) {
    let Some([a, o, b]) = binary(n) else { return };
    for (value, mapped) in [(a, b), (b, a)] {
        let (Some(found), Some(map)) = (body.constructed(value), Call::of(mapped)) else {
            continue;
        };
        let (owner, positive) = match found.variant {
            "Some" => ("Option", "Some"),
            "Ok" => ("Result", "Ok"),
            _ => continue,
        };
        let constant = found.value.map(|v| src(unwrapped(v)));
        let equal = src(o) == "==";
        let (inverted, method, opposite) = match (owner, constant) {
            ("Option", Some("true" | "false")) if equal => ("", "is_some_and", constant == Some("false")),
            ("Option", Some("true" | "false")) if body.minor >= 82 => ("", "is_none_or", constant == Some("true")),
            ("Result", Some("true" | "false")) => {
                (if equal { "" } else { "!" }, "is_ok_and", constant == Some("false"))
            }
            _ => continue,
        };
        if let ("map", [f]) = (map.name, &map.args[..])
            && body.minor >= 70
            && body.standard(map.receiver) == Some(owner)
            && let Some(test) = test(body, *f, opposite)
        {
            let receiver = slice(n, body.span(map.receiver));
            out.add(
                VARIANT,
                format!("called `.map() {} {positive}()`", src(o)),
                body.span(n),
            )
            .replace(MACHINE, format!("{inverted}{receiver}.{method}({test})"));
            return;
        }
    }
}

/// The form of the pinned `manual_is_variant_and` with two tests: `x.is_none() || x.is_some_and(f)`.
pub(super) fn either<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, out: &mut Output) {
    let Some([a, _, b]) = binary(n).filter(|_| body.minor >= 82) else {
        return;
    };
    let (Some(a), Some(b)) = (Call::of(a), Call::of(b)) else {
        return;
    };
    let (none, some) = if a.name == "is_none" { (a, b) } else { (b, a) };
    let option = |c: &Call<'a>| {
        body.typed
            .ty(c.receiver)
            .is_some_and(|ty| matches!(ty.peeled(), Ty::Std("Option", _)))
    };
    if let ("is_none", "is_some_and", [], [f]) = (none.name, some.name, &none.args[..], &some.args[..])
        && option(&none)
        && option(&some)
        && equal::code(none.receiver, some.receiver)
        && let Some(test) = test(body, *f, false)
    {
        let receiver = slice(n, body.span(some.receiver));
        out.add(VARIANT, "manual implementation of `Option::is_none_or`", body.span(n))
            .replace(MACHINE, format!("{receiver}.is_none_or({test})"));
    }
}

/// The forms of the pinned `manual_is_variant_and` with a filter: `x.filter(f).is_some()`.
pub(super) fn filtered<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, filter: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let some = call.name == "is_some";
    let option = matches!(
        body.typed.ty(filter.receiver).as_ref().map(Ty::peeled),
        Some(Ty::Std("Option", _))
    );
    if option
        && (some || body.minor >= 82)
        && let Some(test) = test(body, f, !some)
    {
        let method = if some { "is_some_and" } else { "is_none_or" };
        let receiver = body.span(filter.receiver);
        let span = receiver.start..call.node.range().end;
        out.add(VARIANT, format!("manual implementation of `Option::{method}`"), span)
            .replace(MACHINE, format!("{}.as_ref().{method}({test})", slice(f, receiver)));
    }
}

/// The form of the pinned `manual_is_variant_and` with `ok`: `x.ok().is_some_and(f)`.
pub(super) fn converted<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, ok: &Call<'a>, f: Node<'a>, out: &mut Output) {
    if body.standard(ok.receiver) == Some("Result") {
        let [receiver, f] = [ok.receiver, f].map(|n| slice(n, body.span(n)));
        out.add(
            VARIANT,
            "called `.ok().is_some_and(..)` on a `Result` value",
            body.span(call.node),
        )
        .replace(MACHINE, format!("{receiver}.is_ok_and({f})"));
    }
}

/// The pinned `return_and_then`: an `and_then` whose value the function returns.
pub(super) fn returned<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let (Some(Ty::Std("Option" | "Result", args)), Some(closure)) = (body.typed.ty(call.receiver), Closure::of(f))
    else {
        return;
    };
    // The `?` ends the life of a temporary value that a reference in the variant can borrow.
    let borrows = args.first().is_none_or(|ty| ty.is_ref() || !certain(ty));
    if borrows && body.borrowed(call.receiver) || !body.leaves(call.node) {
        return;
    }
    let value = unblocked(closure.body);
    let text = src(value);
    let inner = text.strip_prefix('{').and_then(|t| t.strip_suffix('}'));
    let inner = inner.map_or(text, |t| t.trim_start_matches('\n').trim_end());
    let parameter = child(closure.node, N::Parameter).map_or("_", src);
    let receiver = slice(f, body.span(call.receiver));
    let around = body.around(call.node).next();
    let start = around.filter(|p| p.kind() == N::Expression).map(|p| {
        // The line of an arm is the line of its pattern.
        let arms = p.child_nodes().filter(|c| word(p, "match") && c.kind() == N::Pattern);
        let arm = arms.take_while(|c| c.range().end <= call.node.range().start).last();
        (arm.unwrap_or(p), word(p, "break"))
    });
    let indented = |text: &str, by: usize| reindent(&format!("\n{text}"), by);
    let edit = if let Some((place, breaks)) = start {
        let (open, close) = if breaks { ("(", ")") } else { ("", "") };
        let by = indent(place).len();
        let head = reindent(&format!("{open}{{\nlet {parameter} = {receiver}?;"), by + 4);
        format!(
            "{head}{}{}",
            indented(inner, by + 4),
            indented(&format!("}}{close}"), by)
        )
    } else {
        format!(
            "let {parameter} = {receiver}?;{}",
            indented(inner, indent(call.node).len())
        )
    };
    out.add(
        "clippy::return_and_then",
        "use the `?` operator instead of an `and_then` call",
        body.span(call.node),
    )
    .replace(MACHINE, edit);
}

/// The pinned `search_is_some`: `is_some` or `is_none` after a search.
pub(super) fn searched<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, search: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let string = |n: Node<'a>| {
        body.typed
            .ty(n)
            .is_some_and(|ty| matches!(ty.peeled(), Ty::Std("str" | "String", _)))
    };
    let (place, edit) = if body.iterates(search.receiver, search.name) {
        let edit = if search.name == "find" {
            direct(body, f)
        } else {
            Some((MACHINE, src(f).to_owned()))
        };
        let place = format!("after searching an `Iterator` with `{}`", search.name);
        (place, edit.map(|(mode, test)| (mode, format!("any({test})"))))
    } else if search.name == "find" && string(search.receiver) && string(f) {
        let edit = (MACHINE, format!("contains({})", src(f)));
        ("after calling `find()` on a string".to_owned(), Some(edit))
    } else {
        return;
    };
    let message = format!("called `{}()` {place}", call.name);
    let whole = body.span(call.node);
    let some = call.name == "is_some";
    let span = if some { search.member.start } else { whole.start }..whole.end;
    let report = out.add("clippy::search_is_some", message, span);
    if let Some((mode, test)) = edit {
        let negated = || format!("!{}.{test}", slice(f, body.span(search.receiver)));
        let text = match body.next(call.node) {
            _ if some => test.clone(),
            Some(_) => format!("({})", negated()),
            None => negated(),
        };
        report.replace(mode, text);
    }
}

// The test of `find` as a test of `any`, whose parameter has one reference less. None for a use of the parameter that
// the rule does not read.
fn direct(body: &Body<'_, '_, '_>, f: Node<'_>) -> Option<(&'static str, String)> {
    let text = src(f);
    let Some(closure) = Closure::of(f) else {
        return Some((MACHINE, text.to_owned()));
    };
    let pattern = *closure.parameters.first()?;
    if src(pattern).starts_with('&') {
        return Some((MACHINE, text.replacen('&', "", 1)));
    }
    let Some(name) = named(pattern) else {
        return Some((MACHINE, text.to_owned()));
    };
    let stated = child(closure.node, N::Parameter).and_then(|p| child(p, N::Type));
    let double = stated.is_some_and(|t| src(t).starts_with("&&"));
    let locals = body.typed.locals();
    let own = |p: &Node<'_>| {
        let local = locals.at(p.range().start).and_then(|i| locals.get(i));
        local.is_some_and(|l| pattern.range().contains(&l.name.start))
    };
    let mut mode = MACHINE;
    let mut parts: Vec<(Span, String)> = Vec::new();
    for p in nodes(closure.body, N::Path).filter(|p| identifier(*p) && symbol(src(*p)) == name) {
        if !own(&p) {
            continue;
        }
        let mut around = ancestors(closure.body, p)
            .into_iter()
            .rev()
            .filter(|a| bare(*a).range() == a.range());
        let mut at = p;
        let mut depth = 0_usize;
        let mut projected = false;
        let mut above = around.next();
        while let Some(parent) = above {
            match parent.kind() {
                N::Prefix if src(parent).starts_with('*') => depth += 1,
                N::Postfix
                    if first(parent).is_some_and(|v| unwrapped(v).range() == at.range())
                        && !src(parent).ends_with(')') =>
                {
                    // A field, an element or the name of a method.
                    let called = body.next(at).is_some();
                    if called {
                        break;
                    }
                    (projected, depth) = (true, 0);
                }
                _ => break,
            }
            at = parent;
            above = around.next();
        }
        let argument = above.filter(|a| a.kind() == N::Postfix && src(*a).ends_with(')'));
        let receiver = body.next(at).is_some();
        let closed = body.span(at);
        let less = |n: usize| format!("{}{name}", "*".repeat(n));
        if receiver {
            continue;
        }
        if above.is_some_and(|a| closure_or_test(a)) {
            return None;
        }
        if depth == 0 && !projected {
            parts.push((closed, format!("&{name}")));
        } else if argument.is_some() {
            match body.value(at)? {
                Ty::Ref(false, _) if projected || double => {
                    if !projected {
                        parts.push((closed, name.to_owned()));
                    }
                }
                Ty::Ref(false, _) => parts.push((closed, format!("&{name}"))),
                Ty::Unknown => return None,
                _ => {
                    mode = UNSPECIFIED;
                    if !projected {
                        parts.push((closed, less(depth - 1)));
                    }
                }
            }
        } else if !projected {
            parts.push((closed, less(depth - 1)));
        }
    }
    let start = body.span(f).start;
    let mut edited = slice(f, body.span(f)).to_owned();
    parts.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let changed = !parts.is_empty();
    for (range, text) in parts {
        edited.replace_range(range.start - start..range.end - start, &text);
    }
    if double && changed {
        edited = edited.replacen('&', "", 1);
    }
    Some((mode, edited))
}

// A closure that captures a local, or a pattern that takes it apart.
fn closure_or_test(n: Node<'_>) -> bool {
    closure(n) || n.kind() == N::Let || n.kind() == N::Expression && word(n, "match") || n.kind() == N::TokenTree
}

impl<'a> Body<'_, '_, 'a> {
    // Whether a call of the library gives a `Result` whose error always has values. The other names give an error of a
    // type that the caller selects, which can be `Infallible`.
    fn fails(&self, value: Node<'a>) -> bool {
        let value = unwrapped(value);
        let known = |ty: Ty| !matches!(ty, Ty::Local(..) | Ty::Param(_) | Ty::Unknown);
        let selected = |name: &str| matches!(name, "parse" | "from_str" | "try_from" | "try_into");
        if let Some(call) = Call::any(value) {
            return !selected(call.name) && self.own(&call).is_some_and(known);
        }
        first(value).filter(|p| p.kind() == N::Path).is_some_and(|path| {
            let names = defaults::words(path);
            let library = || match self.typed.named(path.range().start, &names, true) {
                Some(rsc_resolve::Named::Foreign(whole)) => whole.starts_with("std::"),
                _ => false,
            };
            !leaf(path).is_some_and(selected) && (known(self.typed.qualifier(path)) || library())
        })
    }

    // Whether the method on an expression takes it by value or by `&`.
    fn shared(&self, n: Node<'a>) -> Option<bool> {
        let kind = self.typed.receives(&self.typed.ty(n)?, self.next(n)?.name)?;
        Some(kind != rsc_analysis::SelfKind::Exclusive)
    }

    // Whether the body around a call names a local of `value` before `value`.
    fn named_before(&self, call: Node<'a>, value: Node<'a>) -> bool {
        let start = self
            .around(call)
            .find(|p| closure(*p))
            .unwrap_or(self.function)
            .range()
            .start;
        let locals = self.typed.locals();
        nodes(value, N::Path).filter(|p| identifier(*p)).any(|p| {
            let Some(index) = locals.at(p.range().start) else {
                return false;
            };
            let declared = locals.get(index).map(|l| l.name.clone());
            let mut uses = locals.names(index).filter(|r| Some((*r).clone()) != declared);
            uses.any(|r| (start..value.range().start).contains(&r.start))
        })
    }

    // Whether an expression can lend from a value that no local holds.
    fn borrowed(&self, n: Node<'a>) -> bool {
        let n = unwrapped(n);
        let made = |v: Node<'a>| {
            let v = unwrapped(v);
            !(v.kind() == N::Path || v.kind() == N::Literal || v.kind() == N::Postfix && !src(v).ends_with([')', '?']))
        };
        match Call::any(n) {
            Some(call) => {
                let owned = || self.typed.receives(&self.typed.ty(call.receiver)?, call.name);
                made(call.receiver) && owned() != Some(rsc_analysis::SelfKind::Value)
                    || self.borrowed(call.receiver)
                    || call.args.iter().any(|a| self.borrowed(*a))
            }
            None if n.kind() == N::Postfix && src(n).ends_with(')') => {
                n.child_nodes().skip(1).any(|a| self.borrowed(a))
            }
            None if n.kind() == N::Prefix => src(n).starts_with('&') && arg(n).is_some_and(made),
            None => !matches!(n.kind(), N::Path | N::Literal | N::Postfix),
        }
    }

    // Whether the value of an expression can be the result of the function or of the closure around it.
    fn leaves(&self, n: Node<'a>) -> bool {
        let mut n = n;
        // Each step goes to an outer expression, so the depth of the tree bounds the loop.
        loop {
            let Some((chain, at)) = self.typed.outlet(n) else {
                return false;
            };
            let mut above = chain.into_iter().rev().filter(|p| bare(*p).range() == p.range());
            let Some(parent) = above.next() else { return false };
            if parent.kind() == N::Block {
                return above.next().is_some_and(|a| a.range() == self.function.range());
            }
            if closure(parent) {
                return parent
                    .child_nodes()
                    .last()
                    .is_some_and(|b| unwrapped(b).range() == unwrapped(at).range());
            }
            if parent.kind() != N::Expression || word(parent, "return") {
                return parent.kind() == N::Expression;
            }
            if !word(parent, "break") {
                return false;
            }
            let label = src(parent).split_whitespace().nth(1).filter(|l| l.starts_with('\''));
            let target = above.find(|p| match label {
                Some(label) => {
                    let before = slice(*p, 0..p.range().start).trim_end();
                    before.strip_suffix(':').is_some_and(|b| b.trim_end().ends_with(label))
                }
                None => word(*p, "loop"),
            });
            let Some(target) = target else { return false };
            n = target;
        }
    }
}
