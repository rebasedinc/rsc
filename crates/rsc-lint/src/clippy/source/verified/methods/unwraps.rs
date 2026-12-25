//! The rules on a default value or a message that a call computes, also when the call does not need it.

use super::*;
use references::prefix;

impl<'a> Body<'_, 'a> {
    /// Whether a function, or a closure without parameters, gives the default value of its type.
    fn empty(&self, f: Node<'a>) -> bool {
        let f = unwrapped(f);
        match Closure::of(f) {
            Some(closure) => {
                closure.parameters.is_empty()
                    && Call::any(closure.body).is_some_and(|c| {
                        c.name == "to_string" && matches!(src(unwrapped(c.receiver)), "\"\"" | "r\"\"")
                    })
            }
            None => self.typed.default_function(f),
        }
    }

    // The first call that an expression makes, also in a macro, outside each `const` block.
    fn made(&self, n: Node<'a>) -> Option<Node<'a>> {
        if n.kind() == N::Expression && (word(n, "const") || called(n).is_some_and(|m| equal::LITERALS.contains(&m))) {
            return None;
        }
        let call = n.kind() == N::Postfix && src(n).ends_with(')') || called(n).is_some();
        call.then_some(n).or_else(|| n.child_nodes().find_map(|c| self.made(c)))
    }
}

/// The pinned `unwrap_or_default` and `or_fun_call`: a call in the argument of a method that often does not need it.
pub(super) fn computed<'a>(body: &Body<'_, 'a>, call: &Call<'a>, out: &mut Output) {
    let (method, called) = match call.name {
        "unwrap_or" => ("unwrap_or_default", true),
        "unwrap_or_else" => ("unwrap_or_default", false),
        "or_insert" => ("or_default", true),
        "or_insert_with" => ("or_default", false),
        "get_or_insert" | "map_or" | "ok_or" | "or" | "and" => ("", true),
        _ => return,
    };
    let (argument, second) = match call.args[..] {
        [argument] => (argument, None),
        [argument, second] => (argument, Some(second)),
        _ => return,
    };
    let inner = unblocked(argument);
    let value = unwrapped(inner);
    // The function that a call without arguments takes its value from.
    let function = first(value).filter(|p| {
        value.kind() == N::Postfix
            && p.kind() == N::Path
            && arg(value).is_none()
            && slice(value, p.range().end..value.range().end).trim() == "()"
    });
    let source = if called { function } else { Some(value) };
    if let Some(source) = source.filter(|_| second.is_none() && !method.is_empty())
        && body.defaults(call, method)
        && body.empty(source)
        && body.typed.certain(call.receiver)
    {
        out.add(
            "clippy::unwrap_or_default",
            format!("use of `{}` to construct default value", call.name),
            body.tail(call),
        )
        .replace(MACHINE, format!("{method}()"));
        return;
    }
    let Some(Ty::Std(owner, _)) = body.typed.ty(call.receiver).filter(|_| called) else {
        return;
    };
    let (suffix, taken) = match (owner, call.name) {
        ("Entry" | "BTreeEntry", "or_insert") | ("Option", "get_or_insert") => ("with", ""),
        ("Option", "map_or" | "ok_or" | "or" | "unwrap_or") => ("else", ""),
        ("Result", "map_or" | "or" | "unwrap_or") => ("else", "_"),
        ("Option" | "Result", "and") => ("then", "_"),
        _ => return,
    };
    if !body.costs(argument) {
        return;
    }
    let mut text = match function.filter(|_| taken.is_empty()) {
        Some(function) => src(function).to_owned(),
        None => format!("|{taken}| {}", src(argument)),
    };
    if let Some(second) = second {
        text = format!("{text}, {}", src(second));
    }
    out.add(
        "clippy::or_fun_call",
        format!("function call inside of `{}`", call.name),
        body.tail(call),
    )
    .replace(PLACEHOLDERS, format!("{}_{suffix}({text})", call.name));
}

impl<'a> Body<'_, 'a> {
    // Whether the type of a receiver has this method, which takes only the receiver. The call does not stand in it.
    fn defaults(&self, call: &Call<'a>, method: &str) -> bool {
        match self.own(call) {
            Some(Ty::Std("Option", _)) => method == "unwrap_or_default",
            Some(Ty::Std("Result", _)) => method == "unwrap_or_default" && self.minor >= 16,
            Some(Ty::Std("Entry" | "BTreeEntry", _)) => method == "or_default",
            Some(own @ Ty::Local(..)) => {
                let found = self.typed.types().associated(&own, method);
                let one = |(_, item): &(usize, Node<'_>)| {
                    params(*item).count() == 1 && item.range().start != self.function.range().start
                };
                !found.is_empty() && found.iter().all(one)
            }
            _ => false,
        }
    }

    // Whether the pinned `switch_to_lazy_eval` moves an expression into a closure: it makes a call that can cost time, and
    // no jump and no value with a destructor prevent it. A call of constants costs none.
    fn costs(&self, n: Node<'a>) -> bool {
        let mut lazy = false;
        _ = self.weighs(n, &mut lazy);
        lazy
    }

    // `None` ends the walk, as the pinned visitor does.
    fn weighs(&self, n: Node<'a>, lazy: &mut bool) -> Option<()> {
        match n.kind() {
            N::Type | N::Pattern | N::Generics | N::Operator => return Some(()),
            N::Expression if closure(n) => return Some(()),
            // `for`, `while` and `.await` expand to a loop with a `break`.
            N::Expression | N::Postfix
                if ["break", "continue", "return", "yield", "for", "while", "await"]
                    .iter()
                    .any(|w| word(n, w))
                    || n.kind() == N::Postfix && src(n).ends_with('?') =>
            {
                *lazy = false;
                return None;
            }
            // `matches!` expands to a `match`, so its parts decide.
            N::Expression if let Some(name) = called(n) => {
                *lazy |= !equal::LITERALS.contains(&name) && !matches!(name, "matches" | "vec");
            }
            N::Expression => *lazy |= word(n, "loop"),
            // A collection gives its element by a function. A slice and an array do not.
            N::Postfix if src(n).ends_with(']') => {
                let ty = first(n).and_then(|v| self.typed.ty(v));
                *lazy |= matches!(ty, Some(Ty::Std("HashMap" | "BTreeMap", _)));
            }
            N::Postfix if let Some(call) = Call::any(n) => {
                let ty = self.typed.ty(call.receiver)?;
                let found = self.typed.method(&ty, call.name);
                let cheap = matches!(call.name, "len" | "is_empty") || call.name.starts_with("as_");
                let tested = matches!(call.name, "is_some" | "is_none" | "is_ok" | "is_err");
                *lazy |= !cheap && !tested && found.is_some();
            }
            N::Postfix if src(n).ends_with(')') => {
                let path = first(n)?;
                let constant = n.child_nodes().skip(1).all(|a| eager::constant(a, Some(self.typed)));
                let constructor = leaf(path).is_some_and(|name| name.starts_with(char::is_uppercase));
                if constructor {
                    if self.typed.ty(n).and_then(|ty| self.typed.significant_drop(&ty)) != Some(false) {
                        *lazy = false;
                        return None;
                    }
                } else if let Some((file, start)) = self.typed.function(path) {
                    let item = self.exports.definition(file, start)?;
                    if constant && word(item, "const") {
                        return None;
                    }
                    *lazy = true;
                } else {
                    // The driver knows which functions of the library run at compile time.
                    let known = matches!(
                        (self.typed.qualifier(path), leaf(path)?),
                        (Ty::Std(..), "with_capacity" | "from" | "try_from" | "from_str") | (_, "default")
                    );
                    if constant && !known {
                        return None;
                    }
                    *lazy = true;
                }
            }
            _ => {}
        }
        n.child_nodes().try_for_each(|c| self.weighs(c, lazy))
    }
}

/// The pinned `expect_fun_call`: a message for `expect` that a call computes.
pub(super) fn message<'a>(body: &Body<'_, 'a>, call: &Call<'a>, argument: Node<'a>, out: &mut Output) {
    let mut root = unblocked(argument);
    // Each step enters a child, so the depth of the tree bounds the loop.
    loop {
        let inner = unwrapped(root);
        root = if let Some((sign, value)) = prefix(inner).filter(|(sign, _)| sign.starts_with('&')) {
            // The value of `x[..]` is a `str`, which needs its reference.
            if sign == "&" && matches!(body.typed.ty(value), Some(Ty::Std("str", _))) || src(value).ends_with(']') {
                break;
            }
            value
        } else if let Some(view) = Call::any(inner).filter(|c| {
            matches!(c.name, "as_ref" | "as_str") && c.args.is_empty() && body.is(c.receiver, strings::TEXT)
        }) {
            view.receiver
        } else {
            break;
        };
    }
    let taken = match body.own(call) {
        Some(Ty::Std("Option", _)) => "||",
        Some(Ty::Std("Result", _)) => "|_|",
        _ => return,
    };
    let constant = || {
        body.around(call.node)
            .any(|p| p.kind() == N::Expression && word(p, "const"))
    };
    if body.made(root).is_none() || constant() || root.tokens().any(|(_, r)| slice(root, r) == "return") {
        return;
    }
    let arguments = match child(root, N::TokenTree).filter(|_| called(root).is_some()) {
        Some(tree) if called(root) == Some("format") => {
            let text = src(tree);
            let inner = text.get(1..text.len() - 1).unwrap_or_default().trim();
            inner.strip_suffix(',').unwrap_or(inner).trim_end().to_owned()
        }
        Some(_) => return,
        None => format!("\"{{}}\", {}", src(root)),
    };
    out.add(
        "clippy::expect_fun_call",
        "function call inside of `expect`",
        body.tail(call),
    )
    .replace(MACHINE, format!("unwrap_or_else({taken} panic!({arguments}))"));
}
