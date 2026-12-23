//! The traits that the type of a value states.

use rsc_syntax::Edition;

use super::*;

/// The most traits that one answer reads.
const TRAITS: usize = 64;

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

impl Types<'_> {
    /// Whether `From` gives a value of type `to` for a value of another type `from`: between the types of the language,
    /// or by an implementation of the crate.
    #[must_use]
    pub fn converts(&self, from: &Ty, to: &Ty) -> bool {
        // Whether a number has a sign, with the bits that it holds exactly.
        let exact = |name: &str| match name {
            "f32" => Some((true, 25)),
            "f64" => Some((true, 54)),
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
                ("f32" | "f64", _) => false,
                (from, to) => match (exact(from), exact(to)) {
                    (Some((signed, bits)), Some((other, more))) => bits < more && (signed == other || other),
                    _ => false,
                },
            };
        }
        known(from, true)
            && self.implementations(to, "convert::From").into_iter().any(|(file, i)| {
                let scope = Scope {
                    file,
                    item: i.range().start,
                    own: Ty::Unknown,
                    params: generics(i).into_iter().map(|g| (g, Ty::Unknown)).collect(),
                };
                let path = child(i, N::Type).and_then(|t| child(t, N::Path));
                let argument = path.and_then(segments).and_then(|(_, list)| child(list?, N::Type));
                argument.is_some_and(|t| self.lower(t, &scope, DEPTH) == *from)
            })
    }
}
