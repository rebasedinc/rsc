//! The pinned `unnecessary_to_owned`: an owned copy where the borrowed value does.

use super::*;
use references::prefix;

const RULE: &str = "clippy::unnecessary_to_owned";

/// The name of an unsized type that a standard type owns. `[T]` stands for each slice.
fn view(ty: &Ty) -> Option<&'static str> {
    match ty {
        Ty::Std(name @ ("str" | "Path" | "OsStr" | "CStr"), _) => Some(name),
        Ty::Slice(_) => Some("[T]"),
        _ => None,
    }
}

// The name of the type in the arguments of a trait, as `Path` in `AsRef<std::path::Path>`.
fn stated(path: Node<'_>) -> Option<&'static str> {
    let argument = child(path, N::Generics)?.child_nodes().last()?;
    let text = src(argument).rsplit("=").next()?.trim();
    ["str", "Path", "OsStr", "CStr"]
        .into_iter()
        .find(|name| text.rsplit("::").next() == Some(name))
        .or_else(|| text.starts_with('[').then_some("[T]"))
}

impl<'a> Body<'_, 'a> {
    /// Whether a type implements `AsRef` for an unsized type.
    fn viewed(&self, ty: &Ty, target: &str) -> bool {
        match ty {
            Ty::Ref(_, inner) => self.viewed(inner, target),
            Ty::Slice(_) | Ty::Array(..) | Ty::Std("Vec", _) => target == "[T]",
            Ty::Std("str" | "String", _) => matches!(target, "str" | "OsStr" | "Path"),
            Ty::Std("Path" | "PathBuf" | "OsStr" | "OsString", _) => matches!(target, "Path" | "OsStr"),
            Ty::Std("CStr" | "CString", _) => target == "CStr",
            Ty::Std("Box" | "Rc" | "Arc" | "Cow", args) => args.first().and_then(view) == Some(target),
            Ty::Local(..) => {
                let all = self.typed.types().implementations(ty, "convert::AsRef");
                let mut paths = all.iter().filter_map(|(_, i)| child(child(*i, N::Type)?, N::Path));
                paths.any(|p| stated(p) == Some(target))
            }
            _ => false,
        }
    }

    // The type under an owned copy, when the method makes one: the target of `into_owned`, or a type that `to_string`
    // only copies.
    fn copies(&self, call: &Call<'a>) -> Option<Ty> {
        let ty = self.typed.ty(call.receiver)?;
        let own = ty.peeled();
        let unsized_target = view(own).is_some() || view(&self.typed.deref(own)).is_some();
        let copy = match call.name {
            "to_owned" => !matches!(own, Ty::Unknown | Ty::Param(_)) && self.typed.inherent(&ty, "to_owned").is_none(),
            "to_vec" => matches!(own, Ty::Array(..)) || unsized_target,
            "to_path_buf" | "to_os_string" => unsized_target,
            "to_string" => match own {
                Ty::Local(..) => self.viewed(own, "str"),
                _ => view(own) == Some("str") || view(&self.typed.deref(own)) == Some("str"),
            },
            "into_owned" => matches!(ty, Ty::Std("Cow", _)),
            _ => false,
        };
        (copy && call.args.is_empty()).then_some(ty)
    }
}

/// The calls that make an owned copy.
pub(super) fn copy<'a>(body: &Body<'_, 'a>, call: &Call<'a>, out: &mut Output) {
    if matches!(call.name, "cloned" | "copied") {
        if call.args.is_empty() && body.iterates(call) {
            looped_by_reference(body, call, call.node, false, out);
        }
        return;
    }
    let Some(ty) = body.copies(call) else { return };
    let around = ancestors(body.function, call.node);
    // The expressions around the call, without their parentheses.
    let mut above = around.iter().rev().filter(|p| bare(**p).range() == p.range()).copied();
    let Some(parent) = above.next() else { return };
    let message = format!("unnecessary use of `{}`", call.name);
    let receiver = src(call.receiver);
    // A method of the copy: `split` and `into_iter` also take the borrowed value.
    if let Some(outer) = above
        .clone()
        .next()
        .and_then(Call::any)
        .filter(|c| unwrapped(c.receiver).range() == call.node.range())
    {
        match (outer.name, outer.args.as_slice()) {
            ("split", [separator]) => {
                let string = matches!(body.typed.ty(call.node), Some(Ty::Std("String", _)));
                let view = if string && view(&body.typed.deref(&ty)) != Some("str") {
                    ".as_ref()"
                } else {
                    ""
                };
                out.add(RULE, message, body.span(outer.node))
                    .replace(REVIEW, format!("{receiver}{view}.split({})", src(*separator)));
            }
            ("into_iter", []) => iterated(body, call, &ty, outer.node, out),
            _ => {}
        }
        return;
    }
    if word(parent, "for") && parent.kind() == N::Expression {
        return iterated(body, call, &ty, call.node, out);
    }
    if let Some((_, target)) = prefix(parent).filter(|(sign, _)| *sign == "&")
        && (coerced(body, call, &ty, parent, out) || unwrapped(target).range() != call.node.range())
    {
        return;
    }
    if decoded(body, call, &ty, &around, out) {
        return;
    }
    passed(body, call, &ty, &around, out);
}

// `&x.to_owned()` where the place takes a reference to the borrowed type.
fn coerced<'a>(body: &Body<'_, 'a>, call: &Call<'a>, ty: &Ty, whole: Node<'a>, out: &mut Output) -> bool {
    let Some(place) = body.typed.expected(whole).map(|e| e.ty) else {
        return false;
    };
    let depth = |ty: &Ty| {
        std::iter::successors(Some(ty), |t| if let Ty::Ref(_, i) = t { Some(&**i) } else { None }).count() - 1
    };
    let (Some(target), own) = (view(place.peeled()), ty.peeled()) else {
        return false;
    };
    let (needed, given) = (depth(&place), depth(ty));
    let receiver = src(call.receiver);
    let same = view(own) == Some(target);
    let (span, text) = if same && needed >= given {
        (whole.range(), format!("{}{receiver}", "&".repeat(needed - given)))
    } else if view(&body.typed.deref(own)) == Some(target)
        && matches!(own, Ty::Std("Box" | "Rc" | "Arc" | "Cow", _))
        && matches!(call.name, "to_vec" | "to_path_buf" | "to_os_string" | "into_owned")
    {
        if given > 0 {
            (whole.range(), receiver.to_owned())
        } else {
            (call.receiver.range().end..call.node.range().end, String::new())
        }
    } else if match own {
        // The clone of another type is no copy of its view.
        Ty::Array(..) => call.name != "to_owned" || body.typed.copy(own),
        Ty::Std("Box" | "Rc" | "Arc" | "Cow", _) => call.name == "to_string",
        Ty::Local(..) => call.name == "to_string",
        _ => false,
    } && body.viewed(own, target)
    {
        (whole.range(), format!("{receiver}.as_ref()"))
    } else {
        return false;
    };
    out.add(RULE, format!("unnecessary use of `{}`", call.name), span)
        .replace(MACHINE, text);
    true
}

// An iterator over the elements of a copy, as `x.to_vec().into_iter()` and `for y in x.to_vec()`.
fn iterated<'a>(body: &Body<'_, 'a>, call: &Call<'a>, ty: &Ty, whole: Node<'a>, out: &mut Output) {
    let sequence = matches!(
        ty.peeled(),
        Ty::Slice(_) | Ty::Array(..) | Ty::Std("Vec" | "VecDeque" | "HashSet" | "BTreeSet", _)
    );
    let receiver = unwrapped(call.receiver);
    let place = match receiver.kind() {
        N::Prefix => src(receiver).starts_with('*'),
        N::Postfix => !src(receiver).ends_with([')', '?']) && !word(receiver, "await"),
        kind => kind == N::Path,
    };
    if !sequence || !place || looped_by_reference(body, call, whole, true, out) != Some(false) {
        return;
    }
    let item = body.typed.ty(call.node).and_then(|ty| match ty {
        Ty::Array(item, _) => Some(*item),
        Ty::Std(_, args) => args.into_iter().next(),
        _ => None,
    });
    let Some(item) = item.filter(certain) else { return };
    let method = if body.typed.copy(&item) && body.minor >= 36 {
        "copied"
    } else {
        "cloned"
    };
    out.add(RULE, format!("unnecessary use of `{}`", call.name), body.span(whole))
        .replace(REVIEW, format!("{}.iter().{method}()", src(call.receiver)));
}

// The pinned `check_for_loop_iter`: a loop over owned items that only reads references to them. `Some(false)` when the
// expression is no iterator of a loop, or when the loop needs the items. `Some(true)` after a report. `None` when the
// function does not show how the loop uses an item.
fn looped_by_reference<'a>(
    body: &Body<'_, 'a>,
    call: &Call<'a>,
    whole: Node<'a>,
    owned: bool,
    out: &mut Output,
) -> Option<bool> {
    let around = ancestors(body.function, whole);
    let at_loop = around.iter().rev().find(|p| bare(**p).range() == p.range());
    let Some(&at_loop) = at_loop.filter(|p| p.kind() == N::Expression && word(**p, "for")) else {
        return Some(false);
    };
    let (Some(pattern), Some(block)) = (child(at_loop, N::Pattern), child(at_loop, N::Block)) else {
        return None;
    };
    let mut parts = Vec::new();
    let locals = body.typed.locals();
    for (token, _) in bound(pattern) {
        let index = locals.at(token.start)?;
        for used in locals.names(index).filter(|r| block.range().contains(&r.start)) {
            let Some(path) = nodes(block, N::Path).find(|p| p.range() == used) else {
                // A format macro takes a reference to each value.
                let within = nodes(block, N::Expression)
                    .filter(|m| m.range().contains(&used.start))
                    .filter_map(called);
                let last = within.last()?;
                if matches!(last, "println" | "print" | "eprintln" | "eprint" | "format" | "panic") {
                    continue;
                }
                return None;
            };
            let above = ancestors(block, path);
            let mut above = above.iter().rev().filter(|p| bare(**p).range() == p.range());
            let parent = *above.next()?;
            if prefix(parent).is_some_and(|(sign, _)| sign == "&") {
                parts.push((parent.range().start..path.range().start, String::new()));
                continue;
            }
            let method = above
                .next()
                .copied()
                .and_then(Call::any)
                .filter(|c| parent.kind() == N::Postfix && unwrapped(c.receiver).range() == path.range());
            let Some(method) = method else { return Some(false) };
            match body.typed.receives(&body.typed.ty(path)?, method.name)? {
                rsc_analysis::SelfKind::Shared => {}
                _ => return Some(false),
            }
        }
    }
    // The receiver under each method call. The loop must not change it.
    let mut source = unwrapped(call.receiver);
    while let Some(inner) = source.method_receiver() {
        source = unwrapped(inner);
    }
    let root = |n: Node<'a>| {
        n.tokens()
            .find(|(k, _)| matches!(k, Kind::Ident | Kind::Keyword))
            .map(|(_, r)| slice(n, r))
    };
    let changed = nodes(block, N::Binary)
        .filter_map(binary)
        .any(|[a, o, _]| equal::assigns(o) && root(a) == root(source));
    if changed {
        return None;
    }
    // The loop over a reference to a collection gives references to its items.
    let direct = |n: Node<'a>| {
        let ty = body.typed.ty(n)?;
        let known = matches!(
            ty.peeled(),
            Ty::Slice(_) | Ty::Array(..) | Ty::Std("Vec" | "VecDeque" | "HashSet" | "BTreeSet", _)
        );
        known.then_some(ty.is_ref())
    };
    let inner = Call::any(call.receiver)
        .filter(|c| c.name == "iter" && c.args.is_empty())
        .map(|c| c.receiver);
    let text = match inner.filter(|n| direct(*n) == Some(true)) {
        Some(collection) => src(collection).to_owned(),
        None if owned && direct(call.receiver) == Some(false) => format!("&{}", src(call.receiver)),
        None => src(call.receiver).to_owned(),
    };
    parts.push((whole.range(), text));
    out.add(RULE, format!("unnecessary use of `{}`", call.name), body.span(whole))
        .parts(if owned { REVIEW } else { MACHINE }, parts);
    Some(true)
}

// `&String::from_utf8(x.to_vec()).unwrap()` as a `&str`.
fn decoded<'a>(body: &Body<'_, 'a>, call: &Call<'a>, ty: &Ty, around: &[Node<'a>], out: &mut Output) -> bool {
    let mut above = around.iter().rev().filter(|p| bare(**p).range() == p.range()).copied();
    let mut argument = call.node;
    let Some(from) = above.find(|p| match prefix(*p).filter(|(sign, _)| *sign == "&") {
        Some(_) => {
            argument = *p;
            false
        }
        None => true,
    }) else {
        return false;
    };
    let Some(path) = first(from).filter(|p| leaf(*p) == Some("from_utf8") && from.kind() == N::Postfix) else {
        return false;
    };
    if !matches!(body.typed.qualifier(path), Ty::Std("String", _)) {
        return false;
    }
    // The member and the call of `unwrap`, and the reference.
    let (Some(taken), Some(whole)) = (above.nth(1).and_then(Call::any), above.next()) else {
        return false;
    };
    let string = |ty: Ty| matches!(ty, Ty::Ref(false, inner) if *inner == Ty::Std("str", Vec::new()));
    if !matches!(taken.name, "unwrap" | "expect")
        || prefix(whole).is_none_or(|(sign, _)| sign != "&")
        || !body.typed.expected(whole).is_some_and(|e| string(e.ty))
    {
        return false;
    }
    let borrow = if ty.is_ref() { "" } else { "&" };
    out.add(
        RULE,
        "allocating a new `String` only to create a temporary `&str` from it",
        whole.range(),
    )
    .parts(
        MACHINE,
        vec![
            (path.range(), "core::str::from_utf8".to_owned()),
            (whole.range().start..taken.node.range().start, String::new()),
            (argument.range(), format!("{borrow}{}", src(call.receiver))),
        ],
    );
    true
}

// An argument of a function of the crate with one bound, `AsRef` or `Deref`.
fn passed<'a>(body: &Body<'_, 'a>, call: &Call<'a>, ty: &Ty, around: &[Node<'a>], out: &mut Output) {
    let above = around.iter().rev().filter(|p| bare(**p).range() == p.range()).copied();
    let mut argument = call.node;
    let mut function = None;
    for p in above {
        if prefix(p).is_none_or(|(sign, _)| sign != "&") {
            function = Some(p).filter(|p| p.kind() == N::Postfix && src(*p).ends_with(')'));
            break;
        }
        argument = p;
    }
    let Some(index) = function.and_then(|f| f.child_nodes().position(|a| unwrapped(a).range() == argument.range()))
    else {
        return;
    };
    let item = function.and_then(|f| match Call::any(f) {
        Some(method) => {
            let own = body.typed.ty(method.receiver)?.peeled().clone();
            match body.typed.types().associated(&own, method.name)[..] {
                [(_, item)] => Some((item, index)),
                _ => None,
            }
        }
        None => {
            let (file, start) = body.typed.function(first(f)?)?;
            Some((body.exports.definition(file, start)?, index.checked_sub(1)?))
        }
    });
    let Some((item, index)) = item else { return };
    let Some(parameter) = params(item).nth(index).and_then(|p| child(p, N::Type)) else {
        return;
    };
    let plain = src(parameter);
    // The result of an `async` function, and an opaque result, hold the type of the argument.
    let opaque = word(item, "async") || child(item, N::Type).is_some_and(|t| token(t, "impl").is_some());
    if opaque || plain.starts_with('&') {
        return;
    }
    // The bounds of `impl Trait`, or of a generic parameter that nothing else of the signature uses.
    let traits: Vec<_> = if plain.starts_with("impl ") {
        nodes(parameter, N::Path)
            .filter(|p| ancestors(parameter, *p).iter().all(|a| a.kind() != N::Generics))
            .collect()
    } else {
        let uses = params(item)
            .chain(child(item, N::Type))
            .filter(|p| token(*p, plain).is_some());
        if uses.count() != 1 {
            return;
        }
        rsc_analysis::bounds(item)
            .into_iter()
            .filter(|(name, _)| *name == plain)
            .map(|(_, b)| b)
            .collect()
    };
    let [bound] = traits[..] else { return };
    let dereferenced = match leaf(bound) {
        Some("AsRef") => false,
        Some("Deref") => true,
        _ => return,
    };
    let Some(target) = stated(bound) else { return };
    let holds = if dereferenced {
        matches!(ty, Ty::Ref(_, inner) if view(inner) == Some(target))
    } else {
        body.viewed(ty, target)
    };
    let borrow = if body.typed.copy(ty) { "" } else { "&" };
    // A reference to the value has no `Deref` to the same target.
    if holds && (borrow.is_empty() || !dereferenced && certain(ty)) {
        out.add(RULE, format!("unnecessary use of `{}`", call.name), argument.range())
            .replace(MACHINE, format!("{borrow}{}", src(call.receiver)));
    }
}

/// `list.contains(&x.to_string())`, and a getter of a map or a set with an owned copy as its key.
pub(super) fn key<'a>(body: &Body<'_, 'a>, call: &Call<'a>, argument: Node<'a>, out: &mut Output) {
    let Some(copy) = prefix(argument)
        .filter(|(sign, _)| *sign == "&")
        .and_then(|(_, v)| Call::any(v))
    else {
        return;
    };
    let (Some(own), Some(ty)) = (body.typed.ty(call.receiver), body.typed.ty(copy.receiver)) else {
        return;
    };
    let text = matches!(&ty, Ty::Ref(false, inner) if view(inner) == Some("str"));
    match (call.name, &own) {
        (
            "contains" | "contains_key" | "get" | "get_mut" | "get_key_value" | "remove" | "remove_entry" | "take",
            Ty::Std("HashMap" | "HashSet" | "BTreeMap" | "BTreeSet", args),
        ) => {
            let known = args.first().is_some_and(|k| !matches!(k, Ty::Ref(..) | Ty::Unknown));
            let edit = match (copy.name, ty.peeled()) {
                ("to_owned" | "to_string", Ty::Std("str", _)) | ("to_owned" | "to_vec", Ty::Slice(_)) => "",
                ("to_vec", Ty::Array(..)) => ".as_slice()",
                _ => return,
            };
            if known && copy.args.is_empty() {
                out.add(RULE, format!("unnecessary use of `{}`", copy.name), argument.range())
                    .replace(REVIEW, format!("{}{edit}", src(copy.receiver)));
            }
        }
        ("contains", _) if copy.name == "to_string" && text && copy.plain() => {
            let sequence = matches!(
                own.peeled(),
                Ty::Slice(_) | Ty::Array(..) | Ty::Std("Vec" | "VecDeque", _)
            );
            if !sequence {
                return;
            }
            let name = if mentions(copy.receiver, "i") { "j" } else { "i" };
            let stated = if body.typed.certain(call.receiver) {
                ""
            } else {
                ": &String"
            };
            out.add(RULE, "unnecessary use of `.to_string()`", call.tail()).parts(
                MACHINE,
                vec![
                    (
                        call.member.start..copy.receiver.range().start,
                        format!("iter().any(|{name}{stated}| {name} == "),
                    ),
                    (copy.receiver.range().end..copy.node.range().end, String::new()),
                ],
            );
        }
        _ => {}
    }
}
