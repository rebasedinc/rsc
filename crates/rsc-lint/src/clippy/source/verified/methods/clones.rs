//! The rules on a copy of a value: `clone`, `cloned`, `to_owned` and a `map` with a function that only copies.

use super::*;
use iterators::referent;
use references::{layers, prefix};

/// A pointer whose `clone` gives another pointer to the same value.
fn counted(ty: &Ty) -> bool {
    matches!(ty, Ty::Std("Rc" | "Arc" | "Weak" | "ArcWeak", _))
}

/// The pinned `clone_on_ref_ptr` and `clone_on_copy`.
pub(super) fn method<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let Some(ty) = body.typed.ty(call.receiver) else { return };
    if let Ty::Std(name, args) = ty.peeled()
        && counted(ty.peeled())
    {
        let owner = match *name {
            "Rc" => "std::rc::Rc",
            "Arc" => "std::sync::Arc",
            "Weak" => "std::rc::Weak",
            _ => "std::sync::Weak",
        };
        let hit = out.add(
            "clippy::clone_on_ref_ptr",
            "using `.clone()` on a ref-counted pointer",
            body.span(call.node),
        );
        if let Some(value) = args.first().and_then(|t| body.typed.display_paths(t)) {
            let source = if ty.is_ref() {
                src(unwrapped(call.receiver)).to_owned()
            } else {
                format!("&{}", src(call.receiver))
            };
            hit.replace(UNSPECIFIED, format!("{owner}::<{value}>::clone({source})"));
        }
    }
    if let Some(copied) = body.typed.copied_clone(&ty) {
        copy(body, [call.node, call.receiver], copied, out);
    }
}

/// The pinned `clone_on_copy` for a path to `Clone::clone` and its argument.
pub(super) fn function<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>, own: &Ty, argument: Node<'a>, out: &mut Output) {
    let Some(copied) = body.typed.ty(argument).and_then(|ty| match ty {
        Ty::Ref(_, value) if value.is_ref() => Some((*value, 1)),
        ty => body.typed.copied_clone(&ty),
    }) else {
        return;
    };
    if *own != Ty::Unknown && *own != copied.0 {
        return;
    }
    let (source, borrowed) = match prefix(unwrapped(argument)) {
        Some(("&" | "&mut", value)) => (value, 1),
        _ => (argument, 0),
    };
    if prefix(source).is_none_or(|(sign, _)| !sign.starts_with('&')) {
        copy(body, [n, source], (copied.0, copied.1 - borrowed), out);
    }
}

// A `clone` that gives a `Copy` value. The driver skips a call under `&` or in a macro that borrows it, the value of a
// `let ref` and the receiver of a method that borrows it. The edit is the value with a `*` for each dereference, in
// parentheses before a field, an index, `?` or a method.
fn copy<'a>(body: &Body<'_, '_, 'a>, [call, source]: [Node<'a>; 2], (ty, derefs): (Ty, usize), out: &mut Output) {
    let Some(shown) = body.typed.display(&ty) else { return };
    if argument(call, body.around(call)) == Some(true) {
        return;
    }
    let suffix = match body.around(call).next() {
        Some(p) if prefix(p).is_some_and(|(sign, _)| sign.starts_with('&')) => return,
        Some(p) if word(p, "let") && first(p).is_some_and(|pattern| word(pattern, "ref")) => return,
        Some(p) if p.kind() == N::Postfix && first(p).is_some_and(|b| unwrapped(b).range() == call.range()) => {
            match body.next(call).map(|next| body.typed.receives(&ty, next.name)) {
                Some(Some(rsc_analysis::SelfKind::Value)) => true,
                Some(_) => return,
                None => !src(p).ends_with(')'),
            }
        }
        _ => false,
    };
    let text = format!("{}{}", "*".repeat(derefs), src(source));
    out.add(
        "clippy::clone_on_copy",
        format!("using `clone` on type `{shown}` which implements the `Copy` trait"),
        body.span(call),
    )
    .replace(
        MACHINE,
        if suffix && text.starts_with('*') {
            format!("({text})")
        } else {
            text
        },
    );
}

/// The way in which a function gives a copy of its argument.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// `|&x| x`.
    Pattern,
    /// `|x| *x`.
    Dereference,
    /// `|x| x.clone()`.
    Method,
    /// `Clone::clone`, or a closure that calls it.
    Path,
}

impl<'a> Body<'_, '_, 'a> {
    // The way in which a function copies its argument, with the type that its path states and the pattern of a closure.
    fn way(&self, f: Node<'a>) -> Option<(Way, Ty, Option<Node<'a>>)> {
        let f = unwrapped(f);
        let Some(closure) = Closure::of(f) else {
            return Some((Way::Path, self.typed.clones(f)?, None));
        };
        let [pattern] = closure.parameters[..] else { return None };
        let x = named(referent(pattern)).filter(|_| !word(referent(pattern), "mut"))?;
        let value = unwrapped(unblocked(closure.body));
        let (way, ty) = if names(value, x) && src(pattern).starts_with('&') && !word(pattern, "mut") {
            (Way::Pattern, Ty::Unknown)
        } else if prefix(value).is_some_and(|(sign, v)| sign == "*" && names(v, x)) {
            (Way::Dereference, Ty::Unknown)
        } else if Call::any(value).is_some_and(|c| c.name == "clone" && names(c.receiver, x)) {
            (Way::Method, Ty::Unknown)
        } else {
            let argument = arg(value).filter(|v| names(*v, x) && value.child_nodes().count() == 2)?;
            (
                Way::Path,
                self.typed
                    .clones(first(value).filter(|p| p.range().end < argument.range().start)?)?,
            )
        };
        Some((way, ty, Some(pattern)))
    }
}

/// The pinned `map_clone`: a `map` that only copies its items.
pub(super) fn mapped<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, f: Node<'a>, out: &mut Output) {
    let own = body.typed.ty(call.receiver);
    let wrapper = matches!(own, Some(Ty::Std("Option" | "Result", _)));
    let taken = Call::any(call.receiver).is_some_and(|c| c.name == "as_ref");
    if !(body.iterates(call.receiver, "map") || wrapper && !taken) {
        return;
    }
    let Some((way, stated, pattern)) = body.way(f) else {
        return;
    };
    let item = match own.as_ref().map(Ty::peeled) {
        Some(Ty::Std("Option" | "Result", args)) => args.first(),
        Some(ty) => ty.items(),
        None => None,
    };
    // Whether `clone` on the item is its own method, and not one behind `Deref`.
    let own_clone = |ty: &Ty| body.typed.method(ty, "clone").is_some_and(|m| m.own == *ty.peeled());
    // `true` when the item is a reference to a `Copy` value, and `false` for a reference to another value.
    let copy = match item {
        Some(Ty::Ref(false, value)) if certain(value) => Some(body.typed.copy(value)),
        _ => None,
    };
    let (message, copied) = match (way, copy) {
        (Way::Pattern, _) if pattern.and_then(arg).is_none() => ("copying", true),
        (Way::Dereference, Some(_)) => ("copying", true),
        (Way::Method, Some(copy)) if pattern.is_some_and(|p| named(p).is_some()) => {
            (if copy { "copying" } else { "cloning" }, copy)
        }
        (Way::Method, None) if item.is_some_and(|t| certain(t) && !t.is_ref() && own_clone(t)) => {
            let end = call.receiver.range().end;
            out.add(
                "clippy::map_clone",
                "you are needlessly cloning iterator elements",
                end..body.span(call.node).end,
            )
            .replace(MACHINE, "");
            return;
        }
        // The driver finds the type of the item only as the first argument of the type of the receiver.
        (Way::Path, Some(_)) if wrapper => {
            let Some(Ty::Ref(_, value)) = item else { return };
            if counted(value) || stated != Ty::Unknown && stated != **value {
                return;
            }
            let method = if body.typed.copy(value.peeled()) {
                "copied"
            } else {
                "cloned"
            };
            out.add(
                "clippy::map_clone",
                "you are explicitly cloning with `.map()`",
                body.span(call.node),
            )
            .replace(MACHINE, format!("{}.{method}()", src(call.receiver)));
            return;
        }
        _ => return,
    };
    let (message, method) = if copied && body.minor >= 36 {
        (message, "copied")
    } else {
        ("cloning", "cloned")
    };
    out.add(
        "clippy::map_clone",
        format!("you are using an explicit closure for {message} elements"),
        body.span(call.node),
    )
    .replace(MACHINE, format!("{}.{method}()", src(call.receiver)));
}

/// The pinned `useless_asref`: `as_ref` or `as_mut` that gives the type of its receiver again.
pub(super) fn viewed<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let Some(ty) = body.typed.ty(call.receiver) else { return };
    let whole = body.span(call.node);
    let source = src(call.receiver);
    if let Ty::Std("Option" | "Result", args) = ty.peeled() {
        if let Some(map) = body.next(call.node).filter(|m| m.name == "map")
            && let [f] = map.args[..]
            && let Some((Way::Method | Way::Path, _, _)) = body.way(f)
            && args.first().is_some_and(|v| certain(v) && !counted(v))
            && body.typed.cloneable(&ty)
        {
            out.add(
                "clippy::useless_asref",
                format!("this call to `{}.map(...)` does nothing", call.name),
                whole.start..body.span(map.node).end,
            )
            .replace(MACHINE, format!("{source}.clone()"));
        }
        return;
    }
    let Some(result) = body.typed.expected(call.node).map(|e| e.ty) else {
        return;
    };
    let same = result.peeled() == ty.peeled()
        && matches!(
            ty.peeled(),
            Ty::Slice(_) | Ty::Std("str" | "Path" | "OsStr" | "CStr", _)
        )
        && certain(&ty);
    if !same || layers(&ty) < layers(&result) {
        return;
    }
    let parent = body.around(call.node).next();
    // A method takes the argument with another adjustment.
    if parent.is_some_and(|p| method_name(p).is_some()) || body.next(call.node).is_some() {
        return;
    }
    let constructed = parent.is_some_and(|p| {
        p.kind() == N::Field
            || first(p)
                .and_then(leaf)
                .is_some_and(|name| name.starts_with(char::is_uppercase))
    });
    let stars = if constructed { layers(&ty) - layers(&result) } else { 0 };
    out.add(
        "clippy::useless_asref",
        format!("this call to `{}` does nothing", call.name),
        whole,
    )
    .replace(MACHINE, format!("{}{source}", "*".repeat(stars)));
}

/// The pinned `suspicious_to_owned` and `implicit_clone`.
pub(super) fn owned<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let Some(ty) = body.typed.ty(call.receiver) else { return };
    let own = ty.peeled();
    if call.name == "to_owned" && body.typed.ty(call.node).is_some_and(|t| matches!(t, Ty::Std("Cow", _))) {
        let Some(shown) = body.typed.display(own) else { return };
        let message =
            format!("this `to_owned` call clones the `{shown}` itself and does not cause its contents to become owned");
        out.add("clippy::suspicious_to_owned", message, body.span(call.node))
            .alternatives(
                REVIEW,
                ["into_owned", "clone"]
                    .map(|t| (call.member.clone(), t.to_owned()))
                    .into(),
            );
        return;
    }
    let name = match own {
        Ty::Std(name, _) => Some((*name).to_owned()),
        Ty::Local(..) => body
            .typed
            .display(own)
            .and_then(|t| t.split('<').next().map(str::to_owned)),
        _ => None,
    };
    let depth = layers(&ty);
    // The type whose method gives a value of the type of the receiver.
    let same = match (call.name, own) {
        ("to_owned", Ty::Std(name, _)) => depth == 0 && name.starts_with(char::is_uppercase),
        ("to_owned", Ty::Local(..)) => depth == 0,
        ("to_string", Ty::Std("String", _)) | ("to_vec", Ty::Std("Vec", _)) => true,
        ("to_path_buf", Ty::Std("PathBuf", _)) | ("to_os_string", Ty::Std("OsString", _)) => true,
        _ => false,
    };
    let Some(name) = name.filter(|_| same && body.typed.cloneable(own)) else {
        return;
    };
    if body
        .typed
        .method(&ty, call.name)
        .is_some_and(|m| m.inherent && matches!(m.own, Ty::Local(..)))
    {
        return;
    }
    let source = src(call.receiver);
    let text = if depth > 1 {
        format!("({}{source}).clone()", "*".repeat(depth - 1))
    } else {
        format!("{source}.clone()")
    };
    out.add(
        "clippy::implicit_clone",
        format!(
            "implicitly cloning a `{name}` by calling `{}` on its dereferenced type",
            call.name
        ),
        body.span(call.node),
    )
    .replace(MACHINE, text);
}

/// The pinned `inefficient_to_string`: `to_string` on two references to a string, before Rust 1.82.
pub(super) fn string<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, out: &mut Output) {
    let Some(ty) = body.typed.ty(call.receiver) else { return };
    let shown = match ty.peeled() {
        Ty::Std("str", _) => "str",
        Ty::Std("String", _) => "std::string::String",
        Ty::Std("Cow", args) if matches!(args[..], [Ty::Std("str", _)]) => "std::borrow::Cow<'_, str>",
        _ => return,
    };
    let depth = layers(&ty);
    if depth < 2 || body.minor >= 82 {
        return;
    }
    let (borrows, stars) = ("&".repeat(depth), "*".repeat(depth - 1));
    out.add(
        "clippy::inefficient_to_string",
        format!("calling `to_string` on `{borrows}{shown}`"),
        body.span(call.node),
    )
    .replace(MACHINE, format!("({stars}{}).to_string()", src(call.receiver)));
}

/// The pinned `cloned_instead_of_copied` and `option_as_ref_cloned`.
pub(super) fn cloned<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, before: Option<&Call<'a>>, out: &mut Output) {
    let own = body.typed.ty(call.receiver);
    let (item, since) = match own.as_ref() {
        Some(Ty::Std("Option", args)) => (args.first(), 35),
        Some(ty) if body.iterates(call.receiver, "cloned") => (ty.peeled().items(), 36),
        _ => (None, 0),
    };
    if let Some(Ty::Ref(_, value)) = item
        && body.typed.copy(value)
    {
        out.add(
            "clippy::cloned_instead_of_copied",
            "used `cloned` where `copied` could be used instead",
            call.member.clone(),
        )
        .since(since)
        .replace(MACHINE, "copied");
    }
    if let Some(before) = before.filter(|b| matches!(b.name, "as_ref" | "as_mut") && b.args.is_empty())
        && matches!(
            body.typed.ty(before.receiver).as_ref().map(Ty::peeled),
            Some(Ty::Std("Option", _))
        )
    {
        out.add(
            "clippy::option_as_ref_cloned",
            format!("cloning an `Option<_>` using `.{}().cloned()`", before.name),
            before.member.start..call.member.end,
        )
        .replace(MACHINE, "clone");
    }
}

/// The pinned `iter_cloned_collect`: `x.iter().cloned().collect()` on a slice to a `Vec`.
pub(super) fn collected<'a>(body: &Body<'_, '_, 'a>, call: &Call<'a>, copy: &Call<'a>, out: &mut Output) {
    let slice = Call::any(copy.receiver).and_then(|iter| body.slice(iter.node));
    // The crate can collect items of its own types to a `Vec` of another type.
    if let (Some(Ty::Std("Vec", args)), Some(slice)) = (body.value(call.node), slice)
        && let (Some(own), Some(item)) = (args.first(), body.sliced(slice))
        && (*own == item || *own == Ty::Unknown || item == Ty::Unknown)
    {
        out.add(
            "clippy::iter_cloned_collect",
            format!(
                "called `.iter().{}().collect()` on a slice to create a `Vec`",
                copy.name
            ),
            slice.range().end..body.span(call.node).end,
        )
        .replace(MACHINE, ".to_vec()");
    }
}
