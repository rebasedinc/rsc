//! The values that the compiler adjusts at their place: it borrows a reference again, dereferences it, or makes the
//! target of a pointer unsized.

use super::*;

/// What the place of an expression states about its type.
#[derive(Clone, Debug)]
enum Place {
    /// Nothing, so the expression keeps its own type.
    Free,
    /// The type of the first of several values, such as the arms of a `match` without a stated type.
    Same,
    /// A type. A part of it can be unknown.
    Stated(Ty),
    /// The analysis cannot read the place.
    Unread,
}

impl Place {
    // The place of a part of the value at this place.
    fn part(&self, part: impl FnOnce(&Ty) -> Option<Ty>) -> Self {
        match self {
            Self::Stated(ty) => part(ty).map_or(Self::Unread, Self::Stated),
            place => place.clone(),
        }
    }
}

/// How a function takes an argument.
enum Taken {
    /// Without a generic parameter in the type of the argument or of the result.
    Fixed,
    /// By a reference to a type with a generic parameter.
    Borrowed,
    /// At this place.
    At(Place),
}

impl<'a> Typed<'_, 'a> {
    /// Whether the compiler adjusts an expression at its place, or a value in the expression that a generic parameter
    /// takes, as the pinned `expr_requires_coercion`. Code that moves the expression into a closure loses such an
    /// adjustment. `None` when a type that decides is unknown.
    #[must_use]
    pub fn coerces(&self, expr: SyntaxNode<'_>) -> Option<bool> {
        let expr = self.own(expr)?;
        self.coerced(expr, &self.placed(expr, DEPTH), DEPTH)
    }

    // What the place of an expression states.
    fn placed(&self, expr: SyntaxNode<'a>, depth: usize) -> Place {
        let (Some(depth), Some((chain, at))) = (depth.checked_sub(1), self.outlet(expr)) else {
            return Place::Unread;
        };
        let Some(&parent) = chain.last() else {
            return Place::Unread;
        };
        let same = |c: Option<SyntaxNode<'a>>| c.is_some_and(|c| c.range() == at.range());
        let (first, last) = (same(parent.child_nodes().next()), same(parent.child_nodes().last()));
        let free = match parent.kind() {
            N::Statement if has(parent, "let") => last && child(parent, N::Type).is_none(),
            N::Statement => text(parent).ends_with(';'),
            // The receiver of a method and the operand of `?`.
            N::Postfix => first && !text(parent).ends_with(')'),
            N::Expression => first && has(parent, "match"),
            N::Let => last,
            _ => false,
        };
        if free {
            return Place::Free;
        }
        if parent.kind() == N::Postfix
            && !first
            && let Some(path) = parent.child_nodes().next().filter(|p| p.kind() == N::Path)
            && let Some((owner, index)) = self.wrapper(path)
        {
            return self.placed(parent, depth).part(|ty| argument(ty, owner, index));
        }
        self.expected(expr).map_or(Place::Unread, |e| Place::Stated(e.ty))
    }

    /// The variant of `Option` or `Result` that a path names: `Some`, `None`, `Ok` or `Err`, by its name in the prelude
    /// or through its type.
    #[must_use]
    pub fn variant(&self, path: SyntaxNode<'_>) -> Option<&'static str> {
        let path = self.own(path).filter(|p| p.kind() == N::Path)?;
        let at = path.range().start;
        let (names, _) = segments(path)?;
        let (last, owner) = names.split_last()?;
        let (name, of) = [
            ("Some", "Option"),
            ("None", "Option"),
            ("Ok", "Result"),
            ("Err", "Result"),
        ]
        .into_iter()
        .find(|(name, _)| name == last)?;
        let named = if owner.is_empty() {
            self.free(name, true, at)
        } else {
            matches!(self.owner(at, owner), Ty::Std(o, _) if o == of)
        };
        named.then_some(name)
    }

    /// Whether the function of a call can stand for the closure `|x| f(x)` that calls it with one argument: the
    /// compiler adjusts no argument, and the function is not `unsafe`. `None` when a fact that decides is unknown.
    #[must_use]
    pub fn reducible(&self, call: SyntaxNode<'_>) -> Option<bool> {
        let call = self.own(call)?;
        let parts: Vec<_> = call.child_nodes().collect();
        let [function, argument] = *parts.as_slice() else {
            return None;
        };
        let path = Some(function).filter(|f| f.kind() == N::Path);
        let callee = path.and_then(|p| self.callee(p));
        if callee.as_ref().is_some_and(|c| has(c.item, "unsafe")) {
            return Some(false);
        }
        let own = path.is_some_and(|p| self.wrapper(p).is_some() || self.constructed(p).is_some());
        // Only an `unsafe` context can call an `unsafe` function of another crate.
        if callee.is_none() && !own && self.above(call).into_iter().any(|n| has(n, "unsafe")) {
            return None;
        }
        let given = adaptable(&self.typed(argument, DEPTH));
        if given == Some(false) {
            return Some(true);
        }
        let path = path?;
        if self.wrapper(path).is_some() {
            return Some(true);
        }
        // A generic parameter takes the type of the argument. A stated reference gets a new borrow.
        if let Some(callee) = callee {
            let stated = callee
                .item
                .child_nodes()
                .filter(|c| c.kind() == N::Parameter)
                .find_map(|p| child(p, N::Type))?;
            if callee.scope.params.iter().any(|(name, _)| *name == text(stated)) || text(stated).starts_with("impl ") {
                return Some(true);
            }
            return adjustable(&self.types.parameter(&callee, 0, DEPTH)).map(|adjusted| !adjusted);
        }
        match self.constructed(path) {
            Some((own, variant)) => match self.types.field(&own, variant, "0", DEPTH) {
                // The field has a generic parameter, which takes the type of the argument.
                Ty::Unknown if given == Some(true) => Some(true),
                stated => adjustable(&stated).map(|adjusted| !adjusted),
            },
            // `From::from` takes its generic parameter.
            None => {
                segments(path).and_then(|(names, _)| (names.len() > 1 && names.last() == Some(&"from")).then_some(true))
            }
        }
    }

    // The standard type that a variant or a constructor makes of its only argument, and the place of the type of the
    // argument among the arguments of that type.
    fn wrapper(&self, path: SyntaxNode<'a>) -> Option<(&'static str, usize)> {
        match self.variant(path) {
            Some("Some") => return Some(("Option", 0)),
            Some("Ok") => return Some(("Result", 0)),
            Some("Err") => return Some(("Result", 1)),
            _ => {}
        }
        let (names, _) = segments(path)?;
        let (last, owner) = names.split_last().filter(|(_, owner)| !owner.is_empty())?;
        match self.owner(path.range().start, owner) {
            Ty::Std(name @ ("Box" | "Rc" | "Arc" | "ManuallyDrop"), _) if *last == "new" => Some((name, 0)),
            _ => None,
        }
    }

    // Whether the compiler adjusts an expression at a place, or a value in it. The depth of the tree and `depth` bound
    // the recursion.
    fn coerced(&self, expr: SyntaxNode<'a>, place: &Place, depth: usize) -> Option<bool> {
        let depth = depth.checked_sub(1)?;
        let expr = bare(expr);
        let target = match place {
            Place::Free => Some(false),
            // A reference gets a new borrow there, and an owner keeps its type.
            Place::Same => match self.typed(expr, depth) {
                Ty::Unknown => None,
                own => Some(own.is_ref()),
            },
            Place::Stated(ty) => adjustable(ty),
            Place::Unread => None,
        };
        let own = || match expr.kind() {
            // An operator gives a new value, and a number is no reference.
            N::Binary | N::Range => Some(false),
            N::Literal if unsuffixed(expr) => Some(false),
            N::Prefix if text(expr).starts_with(['-', '!']) => Some(false),
            _ => adaptable(&self.typed(expr, depth)),
        };
        match target {
            Some(false) => self.holds_coerced(expr, place, depth),
            target => match own() {
                Some(false) => self.holds_coerced(expr, place, depth),
                _ => target,
            },
        }
    }

    // Whether the compiler adjusts a value in an expression: a part of a tuple or an array, the value of a block or a
    // branch, or an argument for a generic parameter.
    fn holds_coerced(&self, expr: SyntaxNode<'a>, place: &Place, depth: usize) -> Option<bool> {
        let parts: Vec<_> = expr.child_nodes().collect();
        match expr.kind() {
            N::Aggregate if text(expr).starts_with('(') => any(parts.iter().enumerate().map(|(i, p)| {
                let place = place.part(|ty| match ty {
                    Ty::Tuple(types) => types.get(i).cloned(),
                    _ => None,
                });
                self.coerced(*p, &place, depth)
            })),
            N::Aggregate if text(expr).starts_with('[') => {
                let repeated = has(expr, ";");
                let elements = parts.get(..if repeated { 1 } else { parts.len() })?;
                let place = place.part(|ty| match ty {
                    Ty::Array(element, _) => Some((**element).clone()),
                    _ => None,
                });
                self.branches(elements, &place, depth)
            }
            N::Aggregate => match parts.first().filter(|p| p.kind() == N::Path) {
                // The pinned test reads the types of the fields and finds a generic parameter of the function there.
                Some(_) if self.scope.params.is_empty() => Some(false),
                Some(path) => match self.constructed(*path)? {
                    (Ty::Local(_, _, args), _) if args.is_empty() => Some(false),
                    (Ty::Local(_, _, args), None) if args.iter().any(|a| matches!(a, Ty::Param(_))) => Some(true),
                    _ => None,
                },
                None => None,
            },
            // `a..b` is a struct expression of the standard library.
            N::Range if !self.scope.params.is_empty() => {
                let types: Vec<_> = parts
                    .iter()
                    .filter(|p| p.kind() != N::Operator && !unsuffixed(**p))
                    .map(|p| self.typed(*p, depth))
                    .collect();
                if types.iter().any(|ty| matches!(ty, Ty::Param(_))) {
                    Some(true)
                } else {
                    types.iter().all(|ty| known(ty, false)).then_some(false)
                }
            }
            N::Block => match self.tail(&parts).filter(|s| s.kind() == N::Statement) {
                Some(last) if !text(last).ends_with(';') && !has(last, "let") => {
                    self.coerced(last.child_nodes().last()?, place, depth)
                }
                _ => Some(false),
            },
            N::Expression if has(expr, "unsafe") => self.coerced(*parts.first()?, place, depth),
            N::Expression if has(expr, "match") || has(expr, "if") => {
                let branches: Vec<_> = parts
                    .iter()
                    .skip(usize::from(has(expr, "match")))
                    .filter(|p| !matches!(p.kind(), N::Pattern | N::Condition | N::Attribute) && !leaves(**p))
                    .copied()
                    .collect();
                self.branches(&branches, place, depth)
            }
            N::Expression if child(expr, N::TokenTree).is_some() => {
                let name = parts.first().filter(|p| p.kind() == N::Path).map_or("", |p| text(*p));
                let known = !self.types.macros.contains(name) && self.free(name, false, expr.range().start);
                let element = |ty: &Ty| match ty {
                    Ty::Std("Vec", args) => args.first().cloned(),
                    _ => None,
                };
                match name {
                    "format" | "matches" | "write" | "writeln" | "panic" | "unreachable" | "todo" | "unimplemented"
                    | "concat" | "stringify"
                        if known =>
                    {
                        Some(false)
                    }
                    "vec" => {
                        // The elements have no nodes, so their type decides.
                        let own = self.typed(expr, depth);
                        let stated = match place {
                            Place::Stated(ty) => element(ty),
                            _ => None,
                        };
                        let single = child(expr, N::TokenTree).is_some_and(|g| !has(g, ","));
                        (stated.is_some_and(|t| adjustable(&t) == Some(false))
                            || element(&own).is_some_and(|t| adaptable(&t) == Some(false))
                            || single && matches!(place, Place::Free))
                        .then_some(false)
                    }
                    _ => None,
                }
            }
            N::Expression if ["return", "break", "yield"].into_iter().any(|w| has(expr, w)) => None,
            N::Postfix if text(expr).ends_with(')') => any(parts.iter().skip(1).enumerate().map(|(i, argument)| {
                match self.taken(expr, i, place) {
                    Taken::Fixed => Some(false),
                    Taken::Borrowed => Some(true),
                    // A closure or a function that a generic parameter takes keeps its own type.
                    Taken::At(_) if self.callable(*argument) => Some(false),
                    Taken::At(place) => self.coerced(*argument, &place, depth),
                }
            })),
            _ => Some(false),
        }
    }

    // Whether the compiler adjusts one of these values, which share one type. Without a stated type, the later values
    // take the type of the first one.
    fn branches(&self, values: &[SyntaxNode<'a>], place: &Place, depth: usize) -> Option<bool> {
        let shared = values.len() > 1 && matches!(place, Place::Free);
        any(values.iter().map(|value| {
            if shared {
                self.coerced(*value, &Place::Same, depth)
            } else {
                self.coerced(*value, place, depth)
            }
        }))
    }

    // Whether an expression is a closure or names a function.
    fn callable(&self, expr: SyntaxNode<'a>) -> bool {
        match expr.kind() {
            N::Expression => words(expr).next().is_some_and(|(_, w)| matches!(w, "|" | "move")),
            N::Path => {
                self.callee(expr).is_some()
                    || self.wrapper(expr).is_some()
                    || segments(expr).is_some_and(|(names, _)| {
                        names.len() > 1 && names.last().is_some_and(|n| n.starts_with(|c: char| c.is_lowercase()))
                    })
            }
            _ => false,
        }
    }

    // How a call takes its argument at `index`. The call itself stands at `place`.
    fn taken(&self, call: SyntaxNode<'a>, index: usize, place: &Place) -> Taken {
        let unread = Taken::At(Place::Unread);
        if let Some(name) = crate::method_name(call) {
            let Some(receiver) = call.method_receiver() else {
                return unread;
            };
            let own = self.typed(receiver, DEPTH);
            if let Some(callee) = self.types.member(own.peeled(), name) {
                return self.takes(&callee, index, place);
            }
            return match self.method(&own, name, DEPTH) {
                Some((_, _, Ty::Std(result, _))) if PRIMITIVES.contains(&result) && result != "str" => Taken::Fixed,
                _ => unread,
            };
        }
        // The pinned test reads the function of a path only.
        let Some(path) = call.child_nodes().next().filter(|p| p.kind() == N::Path) else {
            return Taken::Fixed;
        };
        if self.locals.at(path.range().start).is_some() {
            return Taken::Fixed;
        }
        if let Some((owner, at)) = self.wrapper(path) {
            return Taken::At(place.part(|ty| argument(ty, owner, at)));
        }
        if let Some(callee) = self.callee(path) {
            // A path call of a method passes the receiver first.
            let first = callee.item.child_nodes().find(|c| c.kind() == N::Parameter);
            let offset = usize::from(first.is_some_and(|p| child(p, N::Pattern).is_none()));
            return index
                .checked_sub(offset)
                .map_or(unread, |i| self.takes(&callee, i, place));
        }
        if let Some((own, variant)) = self.constructed(path) {
            let field = |ty: &Ty| self.types.field(ty, variant, &index.to_string(), DEPTH);
            return match (field(&own), &own) {
                (stated, _) if known(&stated, false) => Taken::Fixed,
                (_, Ty::Local(file, start, _)) => Taken::At(place.part(|ty| match ty {
                    Ty::Local(f, s, _) if (f, s) == (file, start) => Some(field(ty)),
                    _ => None,
                })),
                _ => unread,
            };
        }
        match segments(path) {
            // `From::from` takes its generic parameter.
            Some((names, _)) if names.len() > 1 && names.last() == Some(&"from") => Taken::At(Place::Free),
            _ => unread,
        }
    }

    // How a function of the crate takes its argument at `index`, without `self`.
    fn takes(&self, callee: &Callee<'a>, index: usize, place: &Place) -> Taken {
        let own = matches!(&callee.scope.own, Ty::Local(_, _, args) if !args.is_empty());
        let generic = |ty: SyntaxNode<'a>| {
            ty.tokens()
                .filter(|(kind, _)| matches!(kind, Kind::Ident | Kind::RawIdent | Kind::Keyword))
                .filter_map(|(_, range)| str::from_utf8(ty.source().get(range)?).ok())
                .any(|w| callee.scope.params.iter().any(|(p, _)| *p == w) || own && w == "Self")
        };
        let hidden = |ty: SyntaxNode<'a>| text(ty).contains("impl ");
        let result = child(callee.item, N::Type);
        if !result.is_some_and(|r| generic(r) || hidden(r) && !callee.scope.params.is_empty()) {
            return Taken::Fixed;
        }
        let stated = callee
            .item
            .child_nodes()
            .filter(|c| c.kind() == N::Parameter && child(*c, N::Pattern).is_some())
            .nth(index)
            .and_then(|p| child(p, N::Type));
        let Some(stated) = stated else {
            return Taken::At(Place::Unread);
        };
        if !generic(stated) && !hidden(stated) {
            return Taken::Fixed;
        }
        if text(stated).starts_with('&') {
            return Taken::Borrowed;
        }
        match self.types.parameter(callee, index, DEPTH) {
            // The generic parameter of the function takes the type of the argument, unless the place of the call states it.
            Ty::Unknown if matches!(place, Place::Free) => Taken::At(Place::Free),
            Ty::Unknown if self.opaque(callee, stated) => Taken::At(Place::Free),
            ty => Taken::At(Place::Stated(ty)),
        }
    }
}

impl<'a> Typed<'_, 'a> {
    // Whether a stated type is an associated type, as `R::Token`, of a generic parameter that stays generic here. No
    // other type becomes it, unless a bound such as `R: Raw<Token = &'a u8>` states it.
    fn opaque(&self, callee: &Callee<'a>, stated: SyntaxNode<'a>) -> bool {
        let Some((names, None)) = child(stated, N::Path)
            .filter(|p| p.range() == stated.range())
            .and_then(segments)
        else {
            return false;
        };
        let [owner, name] = names.as_slice() else {
            return false;
        };
        let generic = |(p, ty): &(&str, Ty)| p == owner && matches!(ty, Ty::Param(_));
        callee.scope.params.iter().any(generic) && {
            let mut before = "";
            // The item of the module holds each bound that applies to the function.
            let item = self.types.items.get(&(self.scope.file, self.scope.item));
            !item.copied().unwrap_or(self.function).tokens().any(|(kind, range)| {
                let word = self
                    .function
                    .source()
                    .get(range)
                    .and_then(|w| str::from_utf8(w).ok())
                    .unwrap_or_default();
                if matches!(kind, Kind::Whitespace) {
                    return false;
                }
                let equal = before == *name && word == "=";
                before = word;
                equal
            })
        }
    }
}

// The argument at `index` of the standard type `owner`.
fn argument(ty: &Ty, owner: &str, index: usize) -> Option<Ty> {
    match ty {
        Ty::Std(name, args) if *name == owner => args.get(index).cloned(),
        _ => None,
    }
}

// The expression in its parentheses. The depth of the tree bounds the loop.
fn bare(expr: SyntaxNode<'_>) -> SyntaxNode<'_> {
    let mut at = expr;
    while at.kind() == N::Aggregate && text(at).starts_with('(') && !has(at, ",") {
        let mut parts = at.child_nodes();
        match (parts.next(), parts.next()) {
            (Some(inner), None) => at = inner,
            _ => break,
        }
    }
    at
}

// Whether the compiler can adjust a value of this type: a reference, or an owner, which can become an owner of an
// unsized value.
fn adaptable(ty: &Ty) -> Option<bool> {
    match ty {
        Ty::Std("Box" | "Rc" | "Arc", _) => None,
        ty => adjustable(ty),
    }
}

// Whether an adjustment can give a value of this type: a reference, or an owner of an unsized value. A trait object is an
// unknown type here.
fn adjustable(ty: &Ty) -> Option<bool> {
    match ty {
        Ty::Ref(..) => Some(true),
        Ty::Std("Box" | "Rc" | "Arc", args) => match args.first() {
            None | Some(Ty::Unknown | Ty::Slice(_) | Ty::Std("str" | "Path" | "OsStr" | "CStr", _)) => None,
            Some(_) => Some(false),
        },
        Ty::Std("Iterator", _) | Ty::Unknown => None,
        _ => Some(false),
    }
}

// The answer for a value with these parts: `true` when one part says so.
fn any(parts: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let found: Vec<_> = parts.collect();
    if found.contains(&Some(true)) {
        Some(true)
    } else if found.contains(&None) {
        None
    } else {
        Some(false)
    }
}
