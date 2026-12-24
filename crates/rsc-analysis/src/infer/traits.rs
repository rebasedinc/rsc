//! The traits that the type of a value states.

use rsc_syntax::Edition;

use super::*;

/// The most traits that one answer reads.
const TRAITS: usize = 64;

/// The pairs of different standard types that `==` takes, in both directions.
const EQUAL: [(&str, &str); 23] = [
    ("String", "str"),
    ("String", "&str"),
    ("Cow<'_, str>", "str"),
    ("Cow<'_, str>", "&str"),
    ("Cow<'_, str>", "String"),
    ("OsStr", "str"),
    ("OsString", "str"),
    ("OsString", "&str"),
    ("OsString", "OsStr"),
    ("OsString", "&OsStr"),
    ("Path", "str"),
    ("Path", "String"),
    ("Path", "OsStr"),
    ("Path", "&OsStr"),
    ("Path", "OsString"),
    ("&Path", "OsStr"),
    ("&Path", "OsString"),
    ("PathBuf", "str"),
    ("PathBuf", "String"),
    ("PathBuf", "Path"),
    ("PathBuf", "&Path"),
    ("PathBuf", "OsStr"),
    ("PathBuf", "OsString"),
];

/// The operators on other types than numbers: the left type, the name of the trait and the right type.
const OPERATIONS: [(&str, &str, &str); 9] = [
    ("String", "Add", "&str"),
    ("Cow<'_, str>", "Add", "&str"),
    ("Cow<'_, str>", "Add", "Cow<'_, str>"),
    ("Duration", "Add", "Duration"),
    ("Duration", "Sub", "Duration"),
    ("Duration", "Mul", "u32"),
    ("Duration", "Div", "u32"),
    ("Instant", "Add", "Duration"),
    ("Instant", "Sub", "Duration"),
];

/// The traits of the prelude that a rule reads, with the first edition whose prelude holds the name.
const PRELUDE: [(&str, &str, Edition); 4] = [
    ("Iterator", "std::iter::Iterator", Edition::E2015),
    ("DoubleEndedIterator", "std::iter::DoubleEndedIterator", Edition::E2015),
    ("ExactSizeIterator", "std::iter::ExactSizeIterator", Edition::E2015),
    ("Future", "std::future::Future", Edition::E2024),
];

impl<'a> Typed<'_, 'a> {
    /// The whole path of each trait that the type of a value states: the bounds of a generic parameter, the supertraits
    /// of `Self` in a trait, or the traits of the `dyn` or `impl` type that a local or the function of a call states. A
    /// trait of the crate also gives its supertraits. References and boxes around the type do not count. A name that only
    /// a glob import of the standard library can bind stays as the code writes it. Of the names of the prelude, only
    /// `Future` and the iterator traits count.
    #[must_use]
    pub fn traits(&self, value: SyntaxNode<'_>) -> Vec<String> {
        let Some(value) = self.own(value) else {
            return Vec::new();
        };
        let ty = self.ty(value);
        let mut at = ty.as_ref();
        // Each step enters a part of the type.
        while let Some(Ty::Ref(_, _) | Ty::Std("Box", _)) = at {
            at = match at {
                Some(Ty::Ref(_, inner)) => Some(&**inner),
                Some(Ty::Std(_, args)) => args.first(),
                _ => None,
            };
        }
        // Each trait, with the file and the item whose scope names it.
        let mut work = match at {
            Some(Ty::Param(name)) => self.bounds_of(name),
            _ => self.stated_traits(value),
        };
        let mut found = Vec::new();
        let mut next = 0;
        while let Some(&(file, item, path)) = work.get(next).filter(|_| next < TRAITS) {
            next += 1;
            let Some((names, _)) = segments(path) else { continue };
            match self.types.facts.named(file, item, &names, false) {
                Some(Named::Foreign(whole)) => found.push(whole),
                Some(Named::Glob(true)) => found.push(names.join("::")),
                Some(Named::Local(f, s)) => work.extend(self.types.supertraits(f, s)),
                Some(Named::Free) => {
                    let known = PRELUDE
                        .iter()
                        .find(|(name, _, since)| names[..] == [*name] && path.edition() >= *since);
                    found.extend(known.map(|(_, whole, _)| (*whole).to_owned()));
                }
                _ => {}
            }
        }
        found
    }

    // The bounds of a generic parameter in the function and in the item around it. A trait bounds `Self` by its
    // supertraits.
    fn bounds_of(&self, name: &str) -> Vec<(usize, usize, SyntaxNode<'a>)> {
        let mut found = Vec::new();
        for item in [Some(self.function), self.owner].into_iter().flatten() {
            let start = item.range().start;
            let stated = bounds(item).into_iter().filter(|(n, _)| *n == name);
            found.extend(stated.map(|(_, b)| (self.scope.file, start, b)));
            if name == "Self" {
                found.extend(self.types.supertraits(self.scope.file, start));
            }
        }
        found
    }

    // The traits of the `dyn` or `impl` type that the declaration of a local or the function of a call states.
    fn stated_traits(&self, value: SyntaxNode<'a>) -> Vec<(usize, usize, SyntaxNode<'a>)> {
        let local = || {
            let local = self.locals.get(self.locals.at(value.range().start)?)?;
            let ty = self.node(local.ty.as_ref()?, Some(N::Type))?;
            Some((self.scope.file, self.key(ty.range().start), ty))
        };
        let called = || {
            let path = value
                .child_nodes()
                .next()
                .filter(|p| has(value, "(") && p.kind() == N::Path)?;
            let callee = self
                .callee(path)
                .filter(|_| self.locals.at(path.range().start).is_none())?;
            Some((
                callee.scope.file,
                callee.item.range().start,
                child(callee.item, N::Type)?,
            ))
        };
        let stated = match value.kind() {
            N::Path => local(),
            N::Postfix => called(),
            _ => None,
        };
        let Some((file, key, ty)) = stated else {
            return Vec::new();
        };
        let mut at = Some(ty);
        // Each step enters a child, so the depth of the tree bounds the loop.
        while let Some(ty) = at {
            if has(ty, "dyn") || has(ty, "impl") {
                let paths = ty.child_nodes().filter(|c| c.kind() == N::Path);
                return paths.map(|p| (file, key, p)).collect();
            }
            at = child(ty, N::Type).or_else(|| {
                let (names, arguments) = segments(child(ty, N::Path)?)?;
                child(arguments.filter(|_| names == ["Box"])?, N::Type)
            });
        }
        Vec::new()
    }
}

impl<'a> Types<'a> {
    // The supertraits that the trait of the crate at `start` of file `file` states after its name.
    fn supertraits(&self, file: usize, start: usize) -> Vec<(usize, usize, SyntaxNode<'a>)> {
        let item = self.items.get(&(file, start)).filter(|i| has(**i, "trait"));
        let paths = item
            .into_iter()
            .flat_map(|i| i.child_nodes().filter(|c| c.kind() == N::Path));
        paths.map(|p| (file, start, p)).collect()
    }
}

impl<'a> Types<'a> {
    /// Whether `From` gives a value of type `to` for a value of another type `from`: between the types of the language,
    /// or by an implementation of the crate.
    #[must_use]
    pub fn converts(&self, from: &Ty, to: &Ty) -> bool {
        // Whether a number has a sign, with the bits that it holds exactly.
        let exact = |name: &str| match name {
            "f32" => Some((true, 25)),
            "f64" => Some((true, 54)),
            "f16" | "f128" => None,
            _ => Some((name.starts_with('i'), name.get(1..)?.parse::<u8>().ok()?)),
        };
        if let (Ty::Std(from, _), Ty::Std(to, _)) = (from, to) {
            return match (*from, *to) {
                ("bool", to) => to != "bool" && exact(to).is_some() || matches!(to, "isize" | "usize"),
                ("char", "u32" | "u64" | "u128")
                | ("u8", "char" | "isize" | "usize")
                | ("u16", "usize")
                | ("i8" | "i16", "isize")
                | ("f32", "f64") => true,
                (from, _) if from.starts_with('f') => false,
                (from, to) => match (exact(from), exact(to)) {
                    (Some((signed, bits)), Some((other, more))) => bits < more && (signed == other || other),
                    _ => false,
                },
            };
        }
        known(from, true)
            && self
                .implementations(to, "convert::From")
                .into_iter()
                .any(|(file, i)| self.header(file, i).is_some_and(|(_, argument)| argument == *from))
    }

    /// Whether a type implements an operator trait of the library, such as `ops::Add` or `cmp::PartialEq`, for an
    /// operand of the type `other`. `None` when the types do not show it.
    #[must_use]
    pub fn operates(&self, own: &Ty, path: &str, other: &Ty) -> Option<bool> {
        if !known(own, true) || !known(other, true) {
            return None;
        }
        if held(own) || held(other) {
            // Only the crate can implement a trait for its types. A derived trait takes the same type.
            return match self.operation(own, path, other)? {
                None if own == other => Some(self.derived(own, path).is_some()),
                found => Some(found.is_some()),
            }
            .filter(|found| *found || !matches!((own, other), (Ty::Ref(..), Ty::Ref(..))))
            .or_else(|| match (own, other) {
                (Ty::Ref(_, a), Ty::Ref(_, b)) if path.starts_with("cmp::") => self.operates(a, path, b),
                _ => Some(false),
            });
        }
        let (_, name) = path.rsplit_once("::")?;
        let shown = [own, other].map(|t| self.display(t, false, DEPTH));
        let [Some(a), Some(b)] = &shown else { return None };
        if path.starts_with("cmp::") {
            return match (own, other) {
                (Ty::Ref(_, a), Ty::Ref(_, b)) => self.operates(a, path, b),
                _ if own == other => self.compares(own, name).then_some(true),
                _ if name == "PartialEq" && (EQUAL.contains(&(a, b)) || EQUAL.contains(&(b, a))) => Some(true),
                // The table holds no pair of collections.
                (Ty::Std(_, a), Ty::Std(_, b)) if a.is_empty() && b.is_empty() => [own, other]
                    .into_iter()
                    .all(|t| self.compares(t, name))
                    .then_some(false),
                (Ty::Ref(_, a), b) | (b, Ty::Ref(_, a)) if **a == *b => Some(false),
                _ => None,
            };
        }
        let name = name.strip_suffix("Assign").unwrap_or(name);
        if let (Some(Ty::Std(a, _)), Some(Ty::Std(b, _))) = (operated(own.clone()), operated(other.clone())) {
            let integers = [a, b].iter().all(|t| INTEGERS.contains(t));
            return Some(match name {
                "Shl" | "Shr" => integers,
                "BitAnd" | "BitOr" | "BitXor" => a == b && (integers || a == "bool"),
                _ => a == b && a != "bool",
            });
        }
        let wraps = own == other && matches!(own, Ty::Std("Saturating" | "Wrapping", _)) && !name.starts_with("Sh");
        (wraps || OPERATIONS.contains(&(a, name, b))).then_some(true)
    }

    /// The type that an operator gives for operands of these types, of which the first one is no number.
    #[must_use]
    pub fn operated(&self, own: &Ty, path: &str, other: &Ty) -> Option<Ty> {
        if !held(own) && !held(other) {
            // An operator of the library gives the first type, but for the time between two points.
            let between = || matches!(own, Ty::Std("Instant", _)) && self.operates(own, path, other) != Some(true);
            let library = matches!(own, Ty::Std(name, _) if !PRIMITIVES.contains(name)) && !between();
            return library.then(|| own.clone());
        }
        let (file, i) = self.operation(own, path, other)??;
        let output = i
            .child_nodes()
            .find(|m| m.kind() == N::Item && has(*m, "type") && named(*m) == Some("Output"))?;
        Some(self.lower(child(output, N::Type)?, &self.members(file, i, own), DEPTH))
    }

    // The implementation of an operator trait in the crate for these types. The outer `None` tells that the types do not
    // show whether one fits.
    fn operation(&self, own: &Ty, path: &str, other: &Ty) -> Option<Option<(usize, SyntaxNode<'a>)>> {
        let mut open = false;
        for (file, item) in self.named.get(path.rsplit("::").next()?).into_iter().flatten() {
            if !self.of_trait(*file, *item, path) {
                continue;
            }
            let (stated, argument) = self.header(*file, *item)?;
            match (fits(&stated, own), fits(&argument, other)) {
                (Some(true), Some(true)) => return Some(Some((*file, *item))),
                (Some(false), _) | (_, Some(false)) => {}
                _ => open = true,
            }
        }
        (!open).then_some(None)
    }

    /// The type of an implementation and the argument of its trait, which is the type itself when the trait states none.
    /// A generic parameter is unknown.
    #[must_use]
    pub fn header(&self, file: usize, implementation: SyntaxNode<'a>) -> Option<(Ty, Ty)> {
        let scope = Scope {
            file,
            item: implementation.range().start,
            own: Ty::Unknown,
            params: generics(implementation).into_iter().map(|g| (g, Ty::Unknown)).collect(),
        };
        let mut types = implementation.child_nodes().filter(|c| c.kind() == N::Type);
        let (of_trait, own) = (types.next()?, types.next()?);
        let own = self.lower(own, &scope, DEPTH);
        let (_, list) = segments(child(of_trait, N::Path)?)?;
        let argument = list.and_then(|l| child(l, N::Type));
        let argument = argument.map(|t| {
            let own = own.clone();
            self.lower(t, &Scope { own, ..scope }, DEPTH)
        });
        Some((own.clone(), argument.unwrap_or(own)))
    }

    // Whether values of a type without a type of the crate compare with each other.
    fn compares(&self, ty: &Ty, name: &str) -> bool {
        let all = |parts: &[Ty]| parts.iter().all(|p| self.compares(p, name));
        match ty {
            Ty::Ref(_, inner) | Ty::Slice(inner) | Ty::Array(inner, _) => self.compares(inner, name),
            Ty::Tuple(parts) => all(parts),
            Ty::Std("HashMap" | "HashSet", args) => name == "PartialEq" && all(args),
            Ty::Std(
                "BTreeMap" | "BTreeSet" | "Box" | "Cow" | "LinkedList" | "Option" | "Rc" | "Arc" | "Result" | "Vec"
                | "VecDeque",
                args,
            ) => all(args),
            Ty::Std("Duration" | "Instant" | "OsStr" | "OsString" | "Path" | "PathBuf" | "String", _) => true,
            Ty::Std(name, _) => PRIMITIVES.contains(name),
            _ => false,
        }
    }
}

/// The path of the trait of a binary operator.
#[must_use]
pub fn operation(sign: &str) -> Option<&'static str> {
    Some(match sign {
        "+" => "ops::Add",
        "-" => "ops::Sub",
        "*" => "ops::Mul",
        "/" => "ops::Div",
        "%" => "ops::Rem",
        "&" => "ops::BitAnd",
        "|" => "ops::BitOr",
        "^" => "ops::BitXor",
        "<<" => "ops::Shl",
        ">>" => "ops::Shr",
        "==" | "!=" => "cmp::PartialEq",
        "<" | "<=" | ">" | ">=" => "cmp::PartialOrd",
        _ => return None,
    })
}

// Whether a type names a type of the crate.
fn held(ty: &Ty) -> bool {
    match ty {
        Ty::Local(..) => true,
        Ty::Ref(_, inner) | Ty::Slice(inner) | Ty::Array(inner, _) => held(inner),
        Ty::Tuple(parts) | Ty::Std(_, parts) => parts.iter().any(held),
        Ty::Param(_) | Ty::Unknown => false,
    }
}

// Whether a type has the form that an implementation states.
fn fits(stated: &Ty, own: &Ty) -> Option<bool> {
    let all = |x: &[Ty], y: &[Ty]| {
        let parts: Option<Vec<_>> = x.iter().zip(y).map(|(x, y)| fits(x, y)).collect();
        if x.len() != y.len() {
            Some(false)
        } else {
            parts.map(|p| !p.contains(&false))
        }
    };
    match (stated, own) {
        (Ty::Unknown, _) | (_, Ty::Unknown) => None,
        (Ty::Ref(m, x), Ty::Ref(n, y)) => fits(x, y).map(|f| f && m == n),
        (Ty::Slice(x), Ty::Slice(y)) | (Ty::Array(x, _), Ty::Array(y, _)) => fits(x, y),
        (Ty::Tuple(x), Ty::Tuple(y)) => all(x, y),
        (Ty::Std(a, x), Ty::Std(b, y)) if a == b => all(x, y),
        (Ty::Local(f, s, x), Ty::Local(g, t, y)) if (f, s) == (g, t) => all(x, y),
        _ => Some(false),
    }
}
