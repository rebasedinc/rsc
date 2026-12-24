//! The rules on a default value or a message that a call computes, also when the call does not need it.

use super::*;
use references::prefix;

/// How many locals the question for the type of an expression follows. Each operator can ask two times.
const HOPS: u32 = 8;

/// The methods of a trait, of a slice and of a string whose result has a type that no argument states.
const OPEN: [&str; 25] = [
    "as_mut",
    "as_ref",
    "borrow",
    "borrow_mut",
    "cloned",
    "collect",
    "concat",
    "copied",
    "filter_map",
    "find_map",
    "flat_map",
    "fold",
    "into",
    "map",
    "map_while",
    "parse",
    "partition",
    "product",
    "scan",
    "sum",
    "to_array",
    "try_fold",
    "try_for_each",
    "try_into",
    "unzip",
];

// Whether a type or a list of generic arguments leaves no part to inference.
fn spelled(n: Node<'_>) -> bool {
    n.tokens().all(|(_, r)| slice(n, r) != "_")
}

impl<'a> Body<'_, '_, 'a> {
    /// Whether the type of an expression follows from its own parts, as the pinned `expr_type_is_certain` reads it.
    pub(in super::super) fn stated(&self, n: Node<'a>) -> bool {
        self.settles(n, false, HOPS)
    }

    // `argument` tells an argument of a call, where a number needs no suffix.
    fn settles(&self, n: Node<'a>, argument: bool, hops: u32) -> bool {
        let n = unwrapped(n);
        let part = |n| self.settles(n, argument, hops);
        match n.kind() {
            N::Literal => argument || self.typed.ty(n).is_some(),
            N::Prefix => n.child_nodes().last().is_some_and(part),
            N::Binary => {
                binary(n).is_some_and(|[a, o, b]| if src(o) == "as" { spelled(b) } else { part(a) || part(b) })
            }
            N::Aggregate if src(n).starts_with('(') => n.child_nodes().all(part),
            N::Aggregate if src(n).starts_with('[') => !word(n, ";") && n.child_nodes().any(part),
            N::Aggregate => self.typed.ty(n).is_some_and(|ty| certain(&ty)),
            N::Path => self.named(n, hops),
            N::Postfix if let Some(call) = Call::any(n) => {
                let known = || call.args.iter().all(|a| self.settles(*a, true, hops));
                let own = || self.typed.method(&self.typed.ty(call.receiver)?, call.name);
                self.settles(call.receiver, false, hops)
                    && match own() {
                        // The driver finds an inherent method by the path of its type.
                        Some(m) if m.inherent => match m.own {
                            Ty::Local(..) => true,
                            Ty::Std("Vec" | "String", _) => !OPEN.contains(&call.name) && known(),
                            Ty::Std(name, _) if name.starts_with(char::is_uppercase) => true,
                            _ => !OPEN.contains(&call.name) && known(),
                        },
                        _ => !OPEN.contains(&call.name) && known(),
                    }
            }
            N::Postfix if src(n).ends_with(')') => self.states(n, hops),
            // A field and an index.
            N::Postfix => !src(n).ends_with('?') && !word(n, "await") && first(n).is_some_and(part),
            _ => false,
        }
    }

    // A local has the type that it states, or the type of its value.
    fn named(&self, path: Node<'a>, hops: u32) -> bool {
        if src(path) == "self" {
            return true;
        }
        let locals = self.typed.locals();
        let Some(local) = locals.at(path.range().start).and_then(|i| locals.get(i)) else {
            let primitive = src(path)
                .split_once("::")
                .is_some_and(|(owner, _)| integer_type(owner) || matches!(owner, "f32" | "f64"));
            return !primitive && self.typed.ty(path).is_some_and(|ty| certain(&ty));
        };
        let node = |r: &Option<Span>| r.as_ref().and_then(|r| spanning(self.function, r));
        node(&local.ty).is_some_and(spelled)
            || hops > 0 && node(&local.value).is_some_and(|v| self.settles(v, false, hops - 1))
    }

    // Whether the callee and the arguments of a call state the type of its result.
    fn states(&self, n: Node<'a>, hops: u32) -> bool {
        let Some(path) = first(n).filter(|p| p.kind() == N::Path) else {
            return false;
        };
        let mut args = n.child_nodes().skip(1).peekable();
        let some = args.peek().is_some();
        let mut known = || args.all(|a| self.settles(a, true, hops));
        if let Some(generics) = child(path, N::Generics) {
            return spelled(generics);
        }
        if let Some(variant) = self.typed.variant(path) {
            return variant == "Some" && known();
        }
        let name = leaf(path).unwrap_or_default();
        if let Some((file, start)) = self.typed.function(path) {
            let Some(item) = self.exports.definition(file, start) else {
                return false;
            };
            // Each parameter of the function needs an argument that states it. None states a constant, or a lifetime
            // that a bound names.
            let header = || [N::Generics, N::Where].into_iter().filter_map(|kind| child(item, kind));
            let bound = |l| {
                let names = header()
                    .flat_map(|n| n.tokens())
                    .filter(|(_, r)| slice(item, r.clone()) == src(l));
                names.count() > 1
            };
            let open = child(item, N::Generics).is_some_and(|g| {
                let unstated = |p| !params(item).any(|a| token(a, src(p)).is_some());
                word(g, "const")
                    || nodes(g, N::TypeParameter).any(unstated)
                    || nodes(g, N::LifetimeParameter).any(|l| unstated(l) || bound(l))
            });
            let owned = self.typed.qualifier(path);
            return (owned == Ty::Unknown || certain(&owned)) && !open && known();
        }
        match self.typed.qualifier(path) {
            Ty::Local(..) => self.typed.ty(n).is_some_and(|ty| certain(&ty)),
            Ty::Std("Box" | "Rc" | "Arc" | "Cell" | "RefCell" | "Mutex" | "RwLock", _) => name == "new" && known(),
            Ty::Std(owner, _) if owner.starts_with(char::is_uppercase) => {
                !matches!(name, "default" | "from" | "from_str" | "from_iter")
                    && self.typed.ty(n).is_some_and(|ty| certain(&ty))
            }
            _ => some && self.typed.ty(n).is_some() && known(),
        }
    }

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
pub(super) fn computed<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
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
        && body.stated(call.receiver)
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
        ("Entry", "or_insert") | ("Option", "get_or_insert") => ("with", ""),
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

impl<'a> Body<'_, '_, 'a> {
    // Whether the type of a receiver has this method, which takes only the receiver. The call does not stand in it.
    fn defaults(&self, call: &Call<'a>, method: &str) -> bool {
        match self.own(call) {
            Some(Ty::Std("Option", _)) => method == "unwrap_or_default",
            Some(Ty::Std("Result", _)) => method == "unwrap_or_default" && self.minor >= 16,
            Some(Ty::Std("Entry", _)) => method == "or_default",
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
            N::Expression if ["break", "continue", "return", "yield"].iter().any(|w| word(n, w)) => {
                *lazy = false;
                return None;
            }
            N::Expression if let Some(name) = called(n) => *lazy |= !equal::LITERALS.contains(&name) && name != "vec",
            N::Expression => *lazy |= ["loop", "while", "for"].iter().any(|w| word(n, w)),
            N::Postfix if src(n).ends_with('?') => {
                *lazy = false;
                return None;
            }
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
pub(super) fn message<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, argument: Node<'a>, out: &mut Output) {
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
