//! `manual_unwrap_or`, `manual_unwrap_or_default`, `manual_ok_err` and `match_wild_err_arm`: a `match` or an `if let` on an
//! `Option` or a `Result` that a method of these types replaces.

use super::*;

const DEFAULT: &str = "clippy::manual_unwrap_or_default";

/// Two arms without guards. The `else` of an `if let` is an arm without a pattern.
struct Pair<'a> {
    node: Node<'a>,
    scrutinee: Node<'a>,
    /// The variant and the name that the pattern of the first body binds by value.
    variant: &'static str,
    name: Span,
    /// `mut` stands before the name.
    mutable: bool,
    body: Node<'a>,
    /// The arm for the other values, and whether it is the last one.
    other: Arm<'a>,
    last: bool,
}

/// Check the arms of a `match`, or the branches of an `if let`.
pub(super) fn check<'a>(
    body: &Body<'_, '_, 'a>,
    node: Node<'a>,
    scrutinee: Node<'a>,
    arms: &[Arm<'a>],
    on: On<'_>,
    out: &mut Output,
) {
    let [a, b] = arms else { return };
    // The methods of `Option` and `Result` are not `const`.
    if a.guard.is_some() || b.guard.is_some() || body.constant(node).is_some() {
        return;
    }
    for (arm, other, last) in [(a, b, true), (b, a, false)] {
        let Some(Shape::Variant(path, parts)) = arm.pattern.map(shape) else {
            continue;
        };
        // The pinned rule ignores the pattern after `@`, but `Some(x @ 1..)` does not take each value.
        if let ([part], Some(variant)) = (parts.as_slice(), body.typed.variant(path))
            && let Shape::Name(name, None, None) = shape(*part)
        {
            let pair = Pair {
                node,
                scrutinee,
                variant,
                name,
                mutable: word(held(*part), "mut"),
                body: arm.body,
                other: Arm { ..*other },
                last,
            };
            pair.replaced(body, on, out);
            pair.converted(body, out);
        }
    }
}

impl<'a> Pair<'a> {
    /// Whether an expression is the name that the pattern binds.
    fn named(&self, body: &Body<'_, '_, 'a>, n: Node<'a>) -> bool {
        let locals = body.typed.locals();
        let local = locals.at(n.range().start).filter(|_| identifier(n));
        local.is_some() && local == locals.at(self.name.start)
    }

    /// Whether a method can take the value: it is `Copy` or a temporary, or nothing uses its local after the `match`.
    fn movable(&self, body: &Body<'_, '_, 'a>) -> bool {
        let field = |n: Node<'a>| n.kind() == N::Postfix && !src(n).ends_with([')', ']', '?']) && !word(n, "await");
        let mut at = unwrapped(self.scrutinee);
        let place = match at.kind() {
            N::Path => true,
            N::Prefix => src(at).starts_with('*'),
            N::Postfix => src(at).ends_with(']') || field(at),
            _ => false,
        };
        if !place || body.typed.ty(at).is_some_and(|ty| body.typed.copy(&ty)) {
            return true;
        }
        // Each step enters a child, so the depth of the tree bounds the loop.
        while field(at)
            && let Some(owner) = first(at).map(unwrapped)
            && let Some(Ty::Local(..) | Ty::Tuple(_)) =
                body.typed.ty(owner).filter(|ty| body.typed.deref(ty) == Ty::Unknown)
        {
            at = owner;
        }
        !body.used_after(at)
    }

    /// The text in the place of the `match`. The `else` part of another `if` needs a block.
    fn placed(&self, body: &Body<'_, '_, 'a>, text: String) -> String {
        let around = ancestors(body.function, self.node);
        match around.last().filter(|_| maps::otherwise(body.function, self.node)) {
            Some(parent) => reindent(&format!("{{\n    {text}\n}}"), indent(*parent).len()),
            None => text,
        }
    }

    /// `manual_unwrap_or` and `manual_unwrap_or_default`.
    fn replaced(&self, body: &Body<'_, '_, 'a>, on: On<'_>, out: &mut Output) {
        let typed = body.typed;
        let owner = match self.variant {
            "Some" => "Option",
            "Ok" => "Result",
            _ => return,
        };
        let taken = match self.other.pattern.map(shape) {
            None | Some(Shape::Wild) => self.last,
            Some(Shape::Path(path) | Shape::Variant(path, _)) => matches!(typed.variant(path), Some("None" | "Err")),
            _ => false,
        };
        let (value, other) = (maps::plain(self.body), maps::plain(self.other.body));
        if !taken || !self.named(body, value) || !self.agree(body, value, other) {
            return;
        }
        let movable = owner == "Option" || self.movable(body);
        // The pinned rule stays silent for a local that the function uses later.
        if !movable && identifier(unwrapped(self.scrutinee)) {
            return;
        }
        let span = body.span(self.node);
        let value_text = receiver(self.scrutinee);
        if on(DEFAULT, self.node) && default(body, other) {
            let kind = if self.other.pattern.is_some() {
                "match"
            } else {
                "if let"
            };
            let message = format!("{kind} can be simplified with `.unwrap_or_default()`");
            let hit = out.add(DEFAULT, message, span);
            let scrutinee = unwrapped(self.scrutinee);
            let (text, mode) = if typed.variant(scrutinee) == Some("None") && child(scrutinee, N::Generics).is_none() {
                let Some(ty) = typed.ty(other).and_then(|ty| typed.display(&ty)) else {
                    return;
                };
                (format!("{value_text}::<{ty}>"), MACHINE)
            } else {
                // The type can come from the default value.
                (
                    value_text.into_owned(),
                    if body.stated(self.scrutinee) {
                        MACHINE
                    } else {
                        UNSPECIFIED
                    },
                )
            };
            if movable {
                let mode = if commented(self.node) && mode == MACHINE {
                    REVIEW
                } else {
                    mode
                };
                hit.replace(mode, self.placed(body, format!("{text}.unwrap_or_default()")));
            }
        } else if constant(other) && typed.coerces(value) == Some(false) {
            let message = format!("this pattern reimplements `{owner}::unwrap_or`");
            let hit = out.add("clippy::manual_unwrap_or", message, span);
            if movable {
                let other = reindent(src(other), indent(self.node).len());
                hit.replace(MACHINE, self.placed(body, format!("{value_text}.unwrap_or({other})")));
            }
        }
    }

    /// Whether both bodies have one type and the pattern takes the value by itself. The compiler can adjust a reference or
    /// a pointer to the type of the other body.
    fn agree(&self, body: &Body<'_, '_, 'a>, value: Node<'a>, other: Node<'a>) -> bool {
        let fixed = |ty: &Ty| {
            !matches!(
                ty,
                Ty::Unknown | Ty::Ref(..) | Ty::Std("Box" | "Rc" | "Arc" | "*const" | "*mut", _)
            )
        };
        let [own, second] = [value, other].map(|n| body.typed.ty(n));
        own.as_ref().is_some_and(fixed)
            || second.as_ref().is_some_and(fixed)
            || temporaries::numeric(body.typed, other)
            || body.typed.integer(other).is_some()
            || matches!(body.typed.ty(self.scrutinee), Some(Ty::Std(..)))
                && own.as_ref().is_some_and(certain)
                && own == second
    }

    /// `manual_ok_err`.
    fn converted(&self, body: &Body<'_, '_, 'a>, out: &mut Output) {
        let typed = body.typed;
        let (method, opposite) = match self.variant {
            "Ok" => ("ok", "Err"),
            "Err" => ("err", "Ok"),
            _ => return,
        };
        let value = maps::full(typed, maps::plain(self.body)).map(unwrapped);
        let Some(value) = value.filter(|v| !self.mutable && self.named(body, *v)) else {
            return;
        };
        // The value has the type in the `Option` that the place takes.
        let same = || {
            let own = typed.ty(value).filter(certain);
            let place = typed.expected(self.node).map(|e| e.ty);
            own.is_some() && matches!(place, Some(Ty::Std("Option", args)) if args.first() == own.as_ref())
        };
        if !self.other.pattern.map_or(self.last, |p| self.rest(body, p, opposite))
            || !maps::empty(typed, maps::plain(self.other.body))
            || typed.coerces(value) != Some(false) && !same()
        {
            return;
        }
        let hit = out.add(
            "clippy::manual_ok_err",
            format!("manual implementation of `{method}`"),
            body.span(self.node),
        );
        let by = match typed.ty(self.scrutinee) {
            Some(ty @ Ty::Ref(..)) => {
                let layers =
                    std::iter::successors(Some(&ty), |t| if let Ty::Ref(_, t) = t { Some(&**t) } else { None });
                if layers.clone().all(|t| !matches!(t, Ty::Ref(false, _))) {
                    ".as_mut()"
                } else {
                    ".as_ref()"
                }
            }
            Some(_) if self.movable(body) => "",
            _ => return,
        };
        let mode = if commented(self.node) { REVIEW } else { MACHINE };
        let text = format!("{}{by}.{method}()", receiver(self.scrutinee));
        hit.replace(mode, self.placed(body, text));
    }

    /// Whether a pattern takes each value with the other variant.
    fn rest(&self, body: &Body<'_, '_, 'a>, pattern: Node<'a>, variant: &str) -> bool {
        match shape(pattern) {
            Shape::Wild | Shape::Path(_) | Shape::Name(_, _, None) => self.last,
            Shape::Variant(path, _) => body.typed.variant(path) == Some(variant),
            Shape::Name(_, _, Some(inner)) | Shape::Reference(inner) => self.rest(body, inner, variant),
            _ => false,
        }
    }
}

/// Whether an expression gives the default value of its type, as the pinned `is_default_equivalent` reads it.
fn default<'a>(body: &Body<'_, '_, 'a>, n: Node<'a>) -> bool {
    let n = maps::plain(n);
    let typed = body.typed;
    let empty = |n: Node<'a>| n.kind() == N::Aggregate && src(n).starts_with('[') && n.child_nodes().next().is_none();
    match n.kind() {
        N::Literal => matches!(src(n), "false" | "\"\"") || typed.integer(n) == Some(0),
        N::Aggregate if word(n, "{") => false,
        N::Aggregate if word(n, ";") => {
            let length = arg(n).filter(|l| l.kind() == N::Literal).and_then(|l| typed.integer(l));
            length.is_some_and(|l| l <= 32) && first(n).is_some_and(|v| default(body, v))
        }
        N::Aggregate => n.child_nodes().all(|v| default(body, v)),
        N::Path => maps::empty(typed, n),
        N::Prefix => prefix(n).is_some_and(|(o, v)| o == "&" && empty(unwrapped(v))),
        N::Expression => {
            let group = child(n, N::TokenTree).filter(|_| called(n) == Some("vec"));
            group.is_some_and(|g| g.child_nodes().next().is_none()) && matches!(typed.ty(n), Some(Ty::Std("Vec", _)))
        }
        N::Postfix if src(n).ends_with(')') => {
            let Some(path) = first(n).filter(|p| p.kind() == N::Path) else {
                return false;
            };
            match (typed.qualifier(path), leaf(path), arg(n)) {
                (Ty::Std("String", _), Some("from"), Some(v)) => src(unwrapped(v)) == "\"\"",
                (Ty::Std("Vec", _), Some("from"), Some(v)) => empty(unwrapped(v)),
                (own @ Ty::Local(..), Some(name), None) if name != "default" => implemented(body, &own, n, name),
                (_, _, None) => typed.default_function(path),
                _ => false,
            }
        }
        _ => false,
    }
}

/// Whether the `Default` implementation of a type of the crate only calls the function that the expression calls.
fn implemented<'a>(body: &Body<'_, '_, 'a>, own: &Ty, call: Node<'a>, name: &str) -> bool {
    let types = body.typed.types();
    let item = types.declaration(own).map(|(_, i)| i.range());
    let gives = body
        .typed
        .ty(call)
        .and_then(|ty| types.declaration(&ty))
        .map(|(_, i)| i.range());
    let calls = |f: Node<'_>| {
        let value = child(f, N::Block)
            .map(maps::plain)
            .filter(|v| v.kind() == N::Postfix && src(*v).ends_with("()"));
        let path = value.and_then(first);
        path.is_some_and(|p| {
            let own = types.declaration(own).and_then(|(_, i)| self::name(i));
            matches!(defaults::words(p)[..], [owner, n] if n == name && (owner == "Self" || Some(owner) == own))
        })
    };
    item.is_some()
        && item == gives
        && types
            .implementations(own, "default::Default")
            .into_iter()
            .any(|(_, i)| items(i).any(|f| self::name(f) == Some("default") && calls(f)))
}

/// `match_wild_err_arm`: an arm `Err(_)` that only panics.
pub(super) fn panics<'a>(body: &Body<'_, '_, 'a>, arms: &[Arm<'a>], out: &mut Output) {
    let locals = body.typed.locals();
    for arm in arms {
        let Some((pattern, Shape::Variant(path, parts))) = arm.pattern.map(|p| (held(p), shape(p))) else {
            continue;
        };
        let unused = |p: &Node<'a>| match shape(*p) {
            Shape::Name(name, _, None) => {
                let index = locals.at(name.start);
                let text = slice(*p, name);
                (text.starts_with('_') && !locals.within(arm.body.range()).any(|(_, i)| Some(i) == index))
                    .then_some(text)
            }
            _ => None,
        };
        let name = if parts.iter().any(|p| matches!(shape(*p), Shape::Wild)) {
            Some("_")
        } else {
            parts.iter().filter_map(unused).next_back()
        };
        if let Some(name) = name
            && src(path) == "Err"
            && body.typed.variant(path) == Some("Err")
            && called(unwrapped(sole(arm.body))) == Some("panic")
            && body.constant(pattern).is_none()
        {
            let message = format!("`Err({name})` matches all errors");
            out.add("clippy::match_wild_err_arm", message, pattern.range());
        }
    }
}
