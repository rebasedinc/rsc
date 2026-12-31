//! Paths, imports and the fixed point of the import tables.

use crate::collect::{DEPTH, Decl, DefKind, Key, Model, Ns, Space, Target, direct, header};
use crate::expand::{Address, Error};
use crate::{Named, Names, Scopes, Visibility};
use std::collections::{BTreeMap, BTreeSet};

/// The first segment selects the starting module. A captured last segment retains its own access.
#[derive(Clone, Copy, Default)]
pub(crate) struct Origin {
    pub(crate) marked: Option<(usize, usize)>,
    pub(crate) root: Option<usize>,
    pub(crate) module: Option<Address>,
    pub(crate) access: Option<Address>,
    pub(crate) local_access: Option<usize>,
}

/// The crates that come with the compiler. Cargo links `proc_macro` to each procedural macro crate.
pub(crate) const LIBRARY: [&str; 4] = ["std", "core", "alloc", "proc_macro"];

/// The primitive types and the types and traits of the standard prelude. None of them is a local definition.
pub const PRELUDE: &[&str] = &[
    "AsMut",
    "AsRef",
    "Box",
    "Clone",
    "Copy",
    "Default",
    "DoubleEndedIterator",
    "Drop",
    "Eq",
    "ExactSizeIterator",
    "Extend",
    "Fn",
    "FnMut",
    "FnOnce",
    "From",
    "FromIterator",
    "Into",
    "IntoIterator",
    "Iterator",
    "Option",
    "Ord",
    "PartialEq",
    "PartialOrd",
    "Result",
    "Send",
    "Sized",
    "String",
    "Sync",
    "ToOwned",
    "ToString",
    "TryFrom",
    "TryInto",
    "Unpin",
    "Vec",
    "bool",
    "char",
    "f16",
    "f32",
    "f64",
    "f128",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "str",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
];

impl<'t> Model<'t> {
    /// The nearest module at or above a scope.
    pub(crate) fn normal(&self, mut scope: usize) -> usize {
        for _ in 0..DEPTH {
            let s = &self.scopes[scope];
            match (s.space, s.parent) {
                (Space::Module, _) | (_, None) => return scope,
                (_, Some(parent)) => scope = parent,
            }
        }
        scope
    }

    /// The module that holds a scope. The crate root has none.
    pub(crate) fn parent_module(&self, scope: usize) -> Option<usize> {
        self.scopes[scope].parent.map(|p| self.normal(p))
    }

    /// The module that a module declares with this name.
    pub(crate) fn child_module(&self, module: usize, name: &'t str) -> Option<usize> {
        match self.scopes[module].names.get(&Key {
            name,
            ns: Ns::Type,
            anon: 0,
        })? {
            Decl::Def(d) => match self.defs[*d].kind {
                DefKind::Mod(s) => Some(s),
                _ => None,
            },
            _ => None,
        }
    }

    /// `a` is `b` or a module above it.
    fn contains(&self, a: usize, mut b: usize) -> bool {
        for _ in 0..DEPTH {
            if a == b {
                return true;
            }
            match self.parent_module(b) {
                Some(parent) => b = parent,
                None => return false,
            }
        }
        false
    }

    /// `a` reaches strictly more modules than `b`. Two unrelated restrictions are unordered.
    pub(crate) fn greater(&self, a: Visibility, b: Visibility) -> bool {
        match (a, b) {
            (Visibility::Public, Visibility::Restricted(_)) => true,
            (Visibility::Restricted(x), Visibility::Restricted(y)) => x != y && self.contains(x, y),
            _ => false,
        }
    }

    fn at_least(&self, a: Visibility, b: Visibility) -> bool {
        a == b || self.greater(a, b)
    }

    fn accessible(&self, vis: Visibility, scope: usize) -> bool {
        match vis {
            Visibility::Public => true,
            Visibility::Restricted(m) => self.contains(m, self.normal(scope)),
        }
    }

    /// A crate in the extern prelude, or the crate of a macro that wrote the path ([`crate::expand::Foreign::root`]).
    fn external(&self, name: &str) -> bool {
        self.links.and_then(|l| l.root(name)).is_some()
            || LIBRARY.contains(&name)
            || name.starts_with('$')
            || self.externs.iter().any(|c| c == name)
    }

    /// Look a name up in a scope and in each block around it, up to the nearest module.
    pub(crate) fn first(&self, mut scope: usize, name: &'t str, ns: Ns, skip: Option<usize>) -> Option<Decl<'t>> {
        for _ in 0..DEPTH {
            let s = &self.scopes[scope];
            let key = Key { name, ns, anon: 0 };
            match s.names.get(&key) {
                // An import does not name itself. It can name the glob binding that it shadows.
                Some(Decl::Single(i, _)) if Some(*i) == skip => return s.shadowed.get(&key).copied(),
                Some(decl) => return Some(*decl),
                None => {}
            }
            if let Some(i) = s.open {
                return Some(Decl::Glob(i, key));
            }
            match (s.space, s.parent) {
                (Space::Block, Some(parent)) => scope = parent,
                _ => return None,
            }
        }
        None
    }

    /// Look a name up below a module. The only glob import of another crate there gives each type that nothing else binds.
    fn member(&self, scope: usize, name: &'t str, ns: Ns) -> Option<Decl<'t>> {
        let (names, key) = (&self.scopes[scope].names, Key { name, ns, anon: 0 });
        let outside = || {
            let mut globs = self.stars(scope);
            let glob = globs.next().filter(|_| ns == Ns::Type && globs.next().is_none())?;
            // An import or an item that is not known yet hides the glob.
            let hidden = (self.imports.iter()).any(|i| i.scope == scope && i.binding == name)
                || (self.undecided.iter()).any(|(s, n)| *s == scope && (n.is_empty() || *n == name));
            (!hidden).then_some(Decl::Glob(glob, key))
        };
        names.get(&key).copied().or_else(outside)
    }

    /// The glob imports of other crates whose names a scope has.
    fn stars(&self, scope: usize) -> impl Iterator<Item = usize> {
        let star = |anon| Key {
            name: "*",
            ns: Ns::Type,
            anon,
        };
        let globs = self.scopes[scope].names.range(star(1)..=star(usize::MAX));
        globs.map(|(glob, _)| glob.anon - 1)
    }

    fn extern_decl(&self, name: &str) -> Decl<'t> {
        if let Some(&decl @ Decl::Def(d)) = self.scopes[0].names.get(&Key {
            name,
            ns: Ns::Type,
            anon: 0,
        }) && self.defs[d].kind == DefKind::ExternCrate
        {
            return decl;
        }
        self.links
            .and_then(|links| links.root(name))
            .map_or(Decl::Foreign, Decl::Linked)
    }

    /// A type of the standard prelude, without the source of the library.
    fn prelude(&self, name: &str, ns: Ns) -> Option<Decl<'t>> {
        let library = self.library?;
        let known = ns == Ns::Type && self.links.and_then(|l| l.root(library)).is_none() && PRELUDE.contains(&name);
        known.then_some(Decl::Foreign)
    }

    /// The crate that an `extern crate` item names.
    fn original(&self, d: usize) -> Option<&'t str> {
        let words = (self.defs[d].kind == DefKind::ExternCrate).then(|| direct(self.defs[d].node))?;
        words.get(2).map(|w| w.0)
    }

    /// Each crate that a path can start with in every module. An `extern crate` item of the root can rename one.
    pub(crate) fn crates(&self) -> BTreeMap<String, String> {
        let known = LIBRARY.into_iter().chain(self.externs.iter().map(String::as_str));
        let root = self.scopes.first().into_iter().flat_map(|root| &root.names);
        let own = root.filter_map(|(key, decl)| match decl {
            Decl::Def(d) => Some((key.name, self.original(*d)?)),
            _ => None,
        });
        let named = known.map(|name| (name, name)).chain(own);
        named.map(|(name, own)| (name.to_owned(), own.to_owned())).collect()
    }

    /// The binding that import `i` names in one namespace.
    fn lookup(&self, i: usize, name: &'t str, ns: Ns) -> Option<Decl<'t>> {
        if ns == Ns::Macro
            && let Some(d) = self.imports[i].textual
        {
            return Some(Decl::Def(d));
        }
        if name == "crate" && self.imports[i].path.is_empty() {
            return (ns == Ns::Type).then_some(Decl::Def(0));
        }
        match self.imports[i].target {
            Target::Scope(s) => {
                let key = Key { name, ns, anon: 0 };
                // The root of a crate of Rust 2015 has the library as an item.
                let library = s == 0 && !self.modern && ns == Ns::Type && self.library == Some(name);
                match self.scopes[s].names.get(&key) {
                    Some(Decl::Single(j, _)) if *j == i => self.scopes[s].shadowed.get(&key).copied(),
                    None if library => Some(self.extern_decl(name)),
                    _ => self.member(s, name, ns),
                }
            }
            Target::Lexical => self
                .first(self.imports[i].scope, name, ns, Some(i))
                .or_else(|| (ns == Ns::Type && self.external(name)).then(|| self.extern_decl(name)))
                .or_else(|| self.prelude(name, ns)),
            Target::External if !self.imports[i].path.is_empty() => (ns == Ns::Type).then_some(Decl::Foreign),
            Target::External => (ns == Ns::Type).then(|| self.extern_decl(name)),
            Target::Linked(module) => self.links?.get(module, name, ns).ok().map(Decl::Linked),
            Target::Missing | Target::Unknown => None,
        }
    }

    /// The binding that an import binding refers to.
    pub(crate) fn source(&self, decl: Decl<'t>) -> Option<Decl<'t>> {
        match decl {
            Decl::Def(_) | Decl::Linked(_) | Decl::Foreign => None,
            Decl::Single(i, ns) => self.lookup(i, self.imports[i].name?, ns),
            Decl::Glob(..) if self.ambiguous.contains(&decl) => None,
            Decl::Glob(i, key) => match self.imports[i].target {
                Target::Scope(s) => self.scopes[s].names.get(&key).copied(),
                Target::Linked(module) => self.links?.get(module, key.name, key.ns).ok().map(Decl::Linked),
                Target::External => Some(Decl::Foreign),
                _ => None,
            },
        }
    }

    /// The definition or foreign item at the end of an import chain.
    pub(crate) fn end(&self, mut decl: Decl<'t>) -> Option<Decl<'t>> {
        for _ in 0..DEPTH {
            match decl {
                Decl::Def(_) | Decl::Linked(_) | Decl::Foreign => return Some(decl),
                _ => decl = self.source(decl)?,
            }
        }
        None
    }

    /// The visibility of a binding. An import narrows a wider binding to its own visibility.
    pub(crate) fn decl_vis(&self, decl: Decl<'t>) -> Visibility {
        let mut chain = Vec::new();
        let mut at = decl;
        let mut vis = Visibility::Public;
        for _ in 0..DEPTH {
            match at {
                Decl::Def(d) => {
                    vis = self.defs[d].nominal;
                    break;
                }
                Decl::Foreign | Decl::Linked(_) => break,
                Decl::Single(i, _) | Decl::Glob(i, _) => {
                    // A public re-export cannot narrow the visibility of its source.
                    if let Visibility::Restricted(module) = self.imports[i].nominal {
                        chain.push(module);
                    }
                    match self.source(at) {
                        Some(next) => at = next,
                        None => break,
                    }
                }
            }
        }
        for module in chain.into_iter().rev() {
            let import = Visibility::Restricted(module);
            if self.at_least(vis, import) {
                vis = import;
            }
        }
        vis
    }

    /// The scope that holds a binding.
    pub(crate) fn holder(&self, decl: Decl<'t>) -> usize {
        match decl {
            Decl::Def(d) => self.defs[d].scope,
            Decl::Single(i, _) | Decl::Glob(i, _) => self.imports[i].scope,
            Decl::Foreign | Decl::Linked(_) => 0,
        }
    }

    /// The scope that a binding opens for the next path segment.
    pub(crate) fn follow(&self, decl: Decl<'t>) -> Target {
        match self.end(decl) {
            Some(Decl::Def(d)) => match self.defs[d].kind {
                DefKind::Mod(s) | DefKind::Enum(s) | DefKind::Trait(s) => Target::Scope(s),
                DefKind::ExternCrate => match self.original(d) {
                    Some("self") => Target::Scope(0),
                    name => name
                        .and_then(|name| self.links?.root(name))
                        .map_or(Target::External, Target::Linked),
                },
                _ => Target::Missing,
            },
            Some(Decl::Linked(addr)) => Target::Linked(addr),
            Some(_) => Target::External,
            None => Target::Missing,
        }
    }

    /// The scope that a path of modules names. A `use` path in Rust 2015 starts at the crate root.
    fn module_path(&self, scope: usize, path: &[&'t str], global: bool, import: bool) -> Target {
        self.module_from(scope, path, global, import, Origin::default())
            .unwrap_or(Target::Missing)
    }

    fn module_from(
        &self,
        scope: usize,
        path: &[&'t str],
        global: bool,
        import: bool,
        origin: Origin,
    ) -> Result<Target, Error> {
        let Some((first, rest)) = path.split_first() else {
            return Ok(Target::Missing);
        };
        let root = |name: &'t str| match self.scopes[0].names.get(&Key {
            name,
            ns: Ns::Type,
            anon: 0,
        }) {
            Some(decl) => self.follow(*decl),
            None if self.external(name) => self.follow(self.extern_decl(name)),
            None => Target::Missing,
        };
        let mut at = match *first {
            "crate" => origin
                .root
                .or_else(|| origin.module.map(|m| m.unit))
                .map_or(Target::Scope(0), |slot| Target::Linked(Address::root(slot))),
            name if let Some(module) = origin.module => {
                let links = self.links.ok_or(Error::Definition)?;
                match name {
                    "self" => Target::Linked(module),
                    "super" => links.parent(module).map_or(Target::Missing, Target::Linked),
                    _ => Target::Linked(links.get_from(module, name, Ns::Type, origin.module)?),
                }
            }
            "self" => Target::Scope(self.normal(scope)),
            "super" => self
                .parent_module(self.normal(scope))
                .map_or(Target::Missing, Target::Scope),
            name if global && self.modern => self.follow(self.extern_decl(name)),
            name if global || (import && !self.modern) => root(name),
            name => match self.first(scope, name, Ns::Type, None) {
                Some(decl) => self.follow(decl),
                None if self.external(name) || matches!(self.extern_decl(name), Decl::Def(_)) => {
                    self.follow(self.extern_decl(name))
                }
                None => self
                    .prelude(name, Ns::Type)
                    .map_or(Target::Missing, |decl| self.follow(decl)),
            },
        };
        for &name in rest {
            at = match at {
                Target::Scope(s) if name == "super" => self
                    .parent_module(self.normal(s))
                    .map_or(Target::Missing, Target::Scope),
                Target::Scope(s) if name == "self" => Target::Scope(s),
                Target::Scope(s) => match self.member(s, name, Ns::Type) {
                    Some(decl) => self.follow(decl),
                    None => Target::Missing,
                },
                Target::Linked(module) if name == "super" => self
                    .links
                    .ok_or(Error::Definition)?
                    .parent(module)
                    .map_or(Target::Missing, Target::Linked),
                Target::Linked(module) => Target::Linked(self.links.ok_or(Error::Definition)?.get_from(
                    module,
                    name,
                    Ns::Type,
                    origin.module,
                )?),
                other => other,
            };
        }
        Ok(at)
    }

    /// An unavailable module or a private dependency name also prevents the use of its alias.
    pub(crate) fn import_issue(&self, import: &crate::collect::Import<'t>) -> Option<Error> {
        if import.resolved || import.path.is_empty() {
            return None;
        }
        match self.module_from(
            import.scope,
            &import.path,
            import.global,
            true,
            Origin {
                root: import.root,
                ..Origin::default()
            },
        ) {
            Err(error) => Some(error),
            Ok(Target::Scope(s)) => self.unavailable.get(&self.scopes[s].def).cloned(),
            Ok(Target::Linked(module)) => {
                let links = self.links?;
                let name = import.name.unwrap_or("*");
                [Ns::Type, Ns::Value, Ns::Macro]
                    .into_iter()
                    .filter_map(|ns| links.get(module, name, ns).err())
                    .find(|e| !matches!(e, Error::Unresolved(_)))
            }
            _ => None,
        }
    }

    /// Follow the final import in the requested namespace after checking access.
    pub(crate) fn bound(
        &self,
        scope: usize,
        path: &[&'t str],
        global: bool,
        ns: Ns,
        origin: Origin,
    ) -> Result<Address, Error> {
        let unresolved = || Error::Unresolved(path.join("::"));
        let Some(decl) = self.binding(scope, path, global, ns, origin)? else {
            let unavailable = |error: &Error| !matches!(error, Error::Unresolved(_));
            if let [name] = path
                && let Some(issue) = self
                    .imports
                    .iter()
                    .filter(|i| i.scope == scope && i.binding == *name)
                    .find_map(|i| self.import_issue(i))
                    .or_else(|| self.crate_macros(name).filter_map(Result::err).find(unavailable))
                    .or_else(|| {
                        self.import_issue(&self.imports[*self.preludes.last()?])
                            .filter(unavailable)
                    })
            {
                return Err(issue);
            }
            return Err(unresolved());
        };
        if !self.accessible(self.decl_vis(decl), origin.local_access.unwrap_or(scope)) {
            return Err(Error::Private(path.join("::")));
        }
        match self.end(decl) {
            Some(Decl::Def(def)) => Ok(Address {
                unit: self.links.ok_or(Error::Definition)?.slot,
                def,
            }),
            Some(Decl::Linked(address)) => Ok(address),
            _ => Err(unresolved()),
        }
    }

    /// A name from outside the modules: a macro of a `#[macro_use]` crate, else an item of the prelude.
    /// `#[no_implicit_prelude]` hides both, except the compiler operations and the crates of a Rust 2015 unit.
    fn implicit(&self, scope: usize, name: &'t str, ns: Ns) -> Option<Decl<'t>> {
        let hidden = self.scopes[scope].no_prelude;
        if ns == Ns::Macro
            && !(hidden && self.modern)
            && let Some(Ok(address)) = self.crate_macros(name).find(Result::is_ok)
        {
            return Some(Decl::Linked(address));
        }
        let &i = self.preludes.last()?;
        let decl = self.lookup(i, name, ns)?;
        let visible = match self.end(decl) {
            _ if !hidden => true,
            Some(Decl::Def(d)) => self.builtins.contains_key(&d),
            Some(Decl::Linked(address)) => self.links?.builtin(address).is_some(),
            _ => false,
        };
        (visible && self.accessible(self.decl_vis(decl), self.imports[i].scope)).then_some(decl)
    }

    /// Look a macro up in each `#[macro_use]` crate that can supply it, the last one first.
    fn crate_macros(&self, name: &'t str) -> impl Iterator<Item = Result<Address, Error>> {
        let crates = self.macro_crates.iter().rev();
        crates
            .filter(move |(_, names)| names.is_empty() || names.contains(&name))
            .filter_map(move |&(def, _)| match self.follow(Decl::Def(def)) {
                Target::Linked(root) => Some(self.links?.get(root, name, Ns::Macro)),
                _ => None,
            })
    }

    /// Look up a path before following its final imports or checking the caller's access.
    fn binding(
        &self,
        scope: usize,
        path: &[&'t str],
        global: bool,
        ns: Ns,
        origin: Origin,
    ) -> Result<Option<Decl<'t>>, Error> {
        let (&name, prefix) = path.split_last().ok_or(Error::Definition)?;
        if prefix.is_empty() && !global {
            if let Some((mut at, mark)) = origin.marked {
                for _ in 0..DEPTH {
                    if let Some(&def) = self.marked.get(&(at, mark, ns, name)) {
                        return Ok(Some(Decl::Def(def)));
                    }
                    let block = &self.scopes[at];
                    let Some(parent) = block.parent.filter(|_| block.space == Space::Block) else {
                        break;
                    };
                    at = parent;
                }
            }
            if let Some(module) = origin.module {
                return self
                    .links
                    .ok_or(Error::Definition)?
                    .get_from(module, name, ns, origin.access)
                    .map(|d| Some(Decl::Linked(d)));
            }
            return Ok(self
                .first(scope, name, ns, None)
                .or_else(|| self.implicit(scope, name, ns)));
        }
        match self.module_from(scope, prefix, global, false, origin)? {
            Target::Scope(target) => {
                if let Some(error) = self.unavailable.get(&self.scopes[target].def) {
                    return Err(error.clone());
                }
                Ok(self.scopes[target].names.get(&Key { name, ns, anon: 0 }).copied())
            }
            Target::Linked(module) => self
                .links
                .ok_or(Error::Definition)?
                .get_from(module, name, ns, origin.access)
                .map(|d| Some(Decl::Linked(d))),
            _ => Ok(None),
        }
    }

    /// The definition that a type path names. The caller removes generic parameters and `Self`.
    pub(crate) fn type_def(&self, scope: usize, path: &[&'t str], global: bool) -> Option<usize> {
        if matches!(path, ["crate" | "self" | "super"]) {
            return None;
        }
        let decl = self.binding(scope, path, global, Ns::Type, Origin::default()).ok()??;
        match self.end(decl)? {
            Decl::Def(d) => Some(d),
            Decl::Foreign | Decl::Linked(_) | Decl::Single(..) | Decl::Glob(..) => None,
        }
    }

    /// An import that can name a macro: a local macro, or an item of another crate, which can also be a macro.
    pub(crate) fn macros(&self, i: usize) -> bool {
        let Some(name) = self.imports[i].name else {
            return self.imports[i].target == Target::External;
        };
        [Ns::Type, Ns::Value, Ns::Macro].into_iter().any(|ns| {
            match self.lookup(i, name, ns).and_then(|decl| self.end(decl)) {
                Some(Decl::Foreign) => true,
                Some(Decl::Linked(_)) => ns == Ns::Macro,
                Some(Decl::Def(d)) => matches!(self.defs[d].kind, DefKind::Macro(_)),
                _ => false,
            }
        })
    }

    /// A type path that names no definition of the crate, its external crates or the prelude. A macro can define it.
    pub(crate) fn unresolved(&self, scope: usize, path: &[&'t str], global: bool) -> bool {
        let Some((&last, prefix)) = path.split_last() else {
            return false;
        };
        if prefix.is_empty() {
            return !global
                && self.first(scope, last, Ns::Type, None).is_none()
                && !self.external(last)
                && !PRELUDE.contains(&last);
        }
        match self.module_path(scope, prefix, global, false) {
            Target::Scope(s) => !self.scopes[s].names.contains_key(&Key {
                name: last,
                ns: Ns::Type,
                anon: 0,
            }),
            Target::Missing => true,
            Target::Linked(module) => self
                .links
                .is_none_or(|links| links.get(module, last, Ns::Type).is_err()),
            Target::External | Target::Lexical | Target::Unknown => false,
        }
    }

    /// The path of the item of another crate that a binding names, from the name of that crate.
    fn foreign_path(&self, decl: Decl<'t>, depth: usize) -> Option<String> {
        let depth = depth.checked_sub(1)?;
        if let Decl::Def(d) = decl {
            return self.original(d).map(str::to_owned);
        }
        let source = self.source(decl)?;
        if !matches!(source, Decl::Foreign | Decl::Linked(_)) {
            return self.foreign_path(source, depth);
        }
        let (i, name) = match decl {
            Decl::Single(i, _) => (i, self.imports[i].name?),
            Decl::Glob(i, key) => (i, key.name),
            _ => return None,
        };
        if self.imports[i].path.is_empty() {
            return Some(self.outer(name));
        }
        Some(self.foreign_module(i, depth)? + "::" + name)
    }

    /// The path of each import that names an item of another crate.
    pub(crate) fn outside_names(&self) -> impl Iterator<Item = String> {
        (0..self.imports.len()).filter_map(|i| self.foreign_path(Decl::Single(i, Ns::Type), DEPTH))
    }

    /// The path of the module of another crate that holds the names of import `i`.
    fn foreign_module(&self, i: usize, depth: usize) -> Option<String> {
        let import = &self.imports[i];
        let near = self.modern || matches!(import.path.first(), Some(&("self" | "super")));
        let scope = if near { import.scope } else { 0 };
        self.elsewhere(scope, &import.path, import.global, Some(i), depth)
    }

    /// The path of what `path` names in another crate, from the name of that crate. Import `skip` does not name itself.
    fn elsewhere(
        &self,
        mut scope: usize,
        path: &[&'t str],
        global: bool,
        skip: Option<usize>,
        depth: usize,
    ) -> Option<String> {
        let mut parts = path.iter();
        // Modules of this crate can come before the local name of a crate or of a module of one.
        let mut below = false;
        let mut path = loop {
            let part = *parts.next()?;
            let found = if below {
                self.member(scope, part, Ns::Type)
            } else {
                self.first(scope, part, Ns::Type, skip)
            };
            below = true;
            scope = match part {
                _ if global && self.modern => break self.outer(part),
                "crate" => 0,
                "self" => self.normal(scope),
                "super" => self.parent_module(self.normal(scope))?,
                _ => match found {
                    None => break self.outer(part),
                    Some(decl) => match self.follow(decl) {
                        Target::Scope(inner) => inner,
                        _ => break self.foreign_path(decl, depth)?,
                    },
                },
            };
        };
        for part in parts {
            path.push_str("::");
            path.push_str(part);
        }
        Some(path)
    }

    /// The paths where another crate can have the macro that `path` names in a scope, each one from the name of that crate
    /// and the nearest one first. An import of another crate does not tell whether its name is a macro.
    pub(crate) fn outside(&self, mut scope: usize, path: &[&'t str], global: bool) -> Vec<String> {
        let start = if global && !self.modern { 0 } else { scope };
        let mut found: Vec<_> = (self.elsewhere(start, path, global, None, DEPTH).into_iter()).collect();
        let (&[name], false) = (path, global) else {
            return found;
        };
        let in_module = |i| Some(self.foreign_module(i, DEPTH)? + "::");
        for _ in 0..DEPTH {
            let at = &self.scopes[scope];
            // A type or a module of the crate can have the name of an imported macro.
            let key = Key {
                name,
                ns: Ns::Type,
                anon: 0,
            };
            if let Some(Decl::Def(_)) = at.names.get(&key) {
                let named = (0..self.imports.len()).filter(|i| {
                    let import = &self.imports[*i];
                    import.scope == scope && import.binding == name
                });
                found.extend(named.filter_map(|i| Some(in_module(i)? + self.imports[i].name?)));
            }
            found.extend(self.stars(scope).filter_map(|i| Some(in_module(i)? + name)));
            match (at.space, at.parent) {
                (Space::Block, Some(parent)) => scope = parent,
                _ => break,
            }
        }
        let crates = self.macro_crates.iter().rev();
        let crates = crates.filter(|(_, names)| names.is_empty() || names.contains(&name));
        found.extend(crates.filter_map(|(krate, _)| Some(format!("{}::{name}", self.original(*krate)?))));
        found
    }

    /// The path of a name that no scope binds: a crate, or an item of the standard prelude.
    fn outer(&self, name: &str) -> String {
        match (self.extern_decl(name), self.library) {
            (Decl::Def(d), _) if let Some(original) = self.original(d) => original.to_owned(),
            (_, Some(library)) if !self.external(name) => format!("{library}::prelude::v1::{name}"),
            _ => name.to_owned(),
        }
    }

    /// The names of each scope in owned form, the scope that resolves the paths of each definition, and the scope
    /// that each module, enum and trait opens.
    pub(crate) fn tables(&self) -> (Vec<Names>, Scopes, Scopes) {
        // The root has the place behind its last item.
        let key = |d: usize| match (d, self.defs[d].node.range()) {
            (0, range) => (0, range.end),
            (_, range) => (self.defs[d].file, range.start),
        };
        // Keep insertion order for the output tables. Read a header only for a scope with undecided names.
        let mut unknown = self.undecided.clone();
        unknown.sort_unstable();
        let unsure = |d: usize| {
            let def = &self.defs[d];
            d != 0
                && unknown.binary_search_by_key(&def.scope, |&(s, _)| s).is_ok()
                && unknown.binary_search(&(def.scope, header(&direct(def.node)).1)).is_ok()
        };
        let mut names: Vec<_> = self
            .scopes
            .iter()
            .map(|scope| {
                // The key of a glob import of another crate holds the index of the import after its own.
                let globs = scope.names.iter().filter(|(k, _)| k.name == "*").map(|(k, decl)| {
                    let path = k.anon.checked_sub(1).and_then(|i| self.foreign_module(i, DEPTH));
                    (path.unwrap_or_default().into(), self.decl_vis(*decl))
                });
                let mut names = Names {
                    parent: scope.parent,
                    block: scope.space == Space::Block,
                    open: globs.collect(),
                    ..Names::default()
                };
                for (k, decl) in scope.names.iter().filter(|(k, _)| k.name != "*") {
                    let named = match self.end(*decl) {
                        Some(end @ Decl::Def(d)) if self.follow(end) == Target::External => {
                            self.original(d).map(|name| Named::Foreign(name.to_owned()))
                        }
                        Some(Decl::Def(d)) => Some(d)
                            .filter(|d| !unsure(*d))
                            .map(|d| Named::Local(key(d).0, key(d).1)),
                        Some(Decl::Foreign | Decl::Linked(_)) => self.foreign_path(*decl, DEPTH).map(Named::Foreign),
                        _ => None,
                    };
                    let vis = self.decl_vis(*decl);
                    if k.anon != 0 {
                        names.hidden.push((named, vis));
                        continue;
                    }
                    // Only the host knows whether a name of another crate is a macro.
                    if k.ns == Ns::Macro && matches!(named, Some(Named::Foreign(_))) {
                        names.types.entry(k.name.into()).or_insert((named, vis));
                        continue;
                    }
                    let table = match k.ns {
                        Ns::Type => &mut names.types,
                        Ns::Value => &mut names.values,
                        Ns::Macro => &mut names.macros,
                    };
                    table.insert(k.name.into(), (named, vis));
                }
                names
            })
            .collect();
        drop(unknown);
        // An unresolved glob can hide any name. A known module can also export no names.
        for import in self.imports.iter().filter(|i| !i.resolved && i.anon == 0) {
            let names = &mut names[import.scope];
            if import.name.is_none() {
                if import.target == Target::Missing {
                    // A procedural macro crate can be known only to the type store. It exports no types.
                    let path = match import.path.as_slice() {
                        [name] => *name,
                        _ => "",
                    };
                    names.open.push((path.into(), import.nominal));
                }
                continue;
            }
            for table in [&mut names.types, &mut names.values] {
                table.entry(import.binding.into()).or_insert((None, import.nominal));
            }
        }
        for (scope, name) in &self.undecided {
            let (names, own) = (&mut names[*scope], Visibility::Restricted(self.normal(*scope)));
            if name.is_empty() {
                names.open.push(("".into(), own));
                continue;
            }
            for table in [&mut names.types, &mut names.values] {
                table.insert((*name).into(), (None, own));
            }
        }
        let rules = |d: &usize| matches!(self.defs[*d].kind, DefKind::Macro(kind) if kind.legacy);
        for d in (1..self.defs.len()).filter(rules) {
            let (name, mut scope) = (header(&direct(self.defs[d].node)).1, self.defs[d].at);
            names[scope].rules.push((name.into(), Named::Local(key(d).0, key(d).1)));
            // `#[macro_use]` gives the macros of a module to the scope around it.
            while let Some(up) = self.scopes[scope].parent.filter(|_| self.scopes[scope].macro_use) {
                names[up].rules.push((name.into(), Named::Local(key(d).0, key(d).1)));
                scope = up;
            }
        }
        let resolving = (1..self.defs.len()).map(|d| (key(d), self.defs[d].at)).collect();
        let opened = (0..self.defs.len())
            .filter_map(|d| match self.follow(Decl::Def(d)) {
                Target::Scope(s) => Some((key(d), s)),
                _ => None,
            })
            .collect();
        (names, resolving, opened)
    }

    /// Resolve the imports to a fixed point. A round that changes no table ends the work.
    /// Without `values`, no import binds a value. The names of one namespace never decide a name of another, so
    /// the types and the macros get the same bindings. Only the report of an unresolved import needs its values.
    pub(crate) fn resolve_imports(&mut self, values: bool) {
        let mut done = false;
        let mut add = Vec::new();
        let mut ambiguous = BTreeSet::new();
        // A conflict can invalidate an entire chain of module paths after the names settle.
        for _ in 0..2 * self.imports.len() + 2 {
            // A later single import can settle a conflict or make two paths name the same definition.
            ambiguous.clear();
            let mut changed = false;
            for i in 0..self.imports.len() {
                changed |= self.import(i, values, &mut add, &mut ambiguous);
            }
            if !changed {
                if self.ambiguous == ambiguous {
                    done = true;
                    break;
                }
                std::mem::swap(&mut self.ambiguous, &mut ambiguous);
            }
        }
        drop(add);
        if !done {
            self.partial.get_or_insert("import fixed point");
        }
        // An import is resolved when a table holds one of its bindings.
        for decl in self.scopes.iter().flat_map(|s| s.names.values()) {
            if let Decl::Single(i, _) | Decl::Glob(i, _) = decl {
                self.imports[*i].resolved = true;
            }
        }
        if !values && self.imports.iter().any(|i| self.import_issue(i).is_some()) {
            // The order of the full resolution can select another glob, so start again from the definitions.
            for scope in &mut self.scopes {
                scope.names.retain(|_, decl| matches!(decl, Decl::Def(_)));
                scope.shadowed.clear();
            }
            for import in &mut self.imports {
                (import.target, import.resolved) = (Target::Unknown, false);
            }
            self.ambiguous.clear();
            self.resolve_imports(true);
        }
    }

    /// Foreign items without a linked definition have only their paths for comparison.
    fn same_item(&self, a: Decl<'t>, b: Decl<'t>) -> bool {
        let end = self.end(a);
        end == self.end(b) && (end != Some(Decl::Foreign) || self.foreign_path(a, DEPTH) == self.foreign_path(b, DEPTH))
    }

    /// The chain of a binding ends at an item of another crate.
    fn foreign(&self, decl: Decl<'t>) -> bool {
        self.source(decl).and_then(|d| self.end(d)) == Some(Decl::Foreign)
    }

    /// Resolve one import with the current tables. Return whether a table or a target changed.
    fn import(
        &mut self,
        i: usize,
        values: bool,
        add: &mut Vec<(Key<'t>, Decl<'t>, bool)>,
        ambiguous: &mut BTreeSet<Decl<'t>>,
    ) -> bool {
        let import = &self.imports[i];
        let (scope, name, binding, anon, types) =
            (import.scope, import.name, import.binding, import.anon, import.types);
        let target = if import.path.is_empty() {
            match (import.global, self.modern) {
                (true, true) => Target::External,
                (_, false) => Target::Scope(0),
                (false, true) => Target::Lexical,
            }
        } else {
            self.module_from(
                scope,
                &import.path,
                import.global,
                true,
                Origin {
                    root: import.root,
                    ..Origin::default()
                },
            )
            .unwrap_or(Target::Missing)
        };
        let mut changed = self.imports[i].target != target;
        self.imports[i].target = target;
        // The prelude is a fallback for unqualified paths. A normal glob would also bind `crate::name`.
        if self.preludes.contains(&i) {
            return changed;
        }
        match name {
            Some(name) => {
                for ns in [Ns::Type, Ns::Value, Ns::Macro] {
                    if types && ns != Ns::Type || !values && ns == Ns::Value {
                        continue;
                    }
                    if let Some(source) = self.lookup(i, name, ns)
                        && self.accessible(self.decl_vis(source), scope)
                    {
                        let (foreign, decl) = (self.end(source) == Some(Decl::Foreign), Decl::Single(i, ns));
                        let known = self.macros.filter(|macros| foreign && !macros.is_empty());
                        let path = known.and_then(|_| self.foreign_path(decl, DEPTH));
                        // A name that is only a macro of another crate hides no type of a glob import.
                        let ns = match path.filter(|path| known.is_some_and(|macros| macros.contains(path))) {
                            Some(_) => Ns::Macro,
                            None => ns,
                        };
                        add.push((
                            Key {
                                name: binding,
                                ns,
                                anon,
                            },
                            decl,
                            foreign,
                        ));
                    }
                }
            }
            None => match target {
                Target::Scope(t) if t != scope => {
                    let into = &self.scopes[scope];
                    for (key, decl) in self.scopes[t].names.iter().filter(|n| values || n.0.ns != Ns::Value) {
                        let done = match into.names.get(key) {
                            Some(Decl::Glob(j, _)) => *j == i,
                            // A single import can still need a glob behind it.
                            Some(Decl::Single(..)) => into.shadowed.contains_key(key),
                            old => old.is_some(),
                        };
                        if done {
                            continue;
                        }
                        if self.accessible(self.decl_vis(*decl), scope) {
                            add.push((*key, Decl::Glob(i, *key), false));
                        }
                    }
                }
                Target::Linked(module) => {
                    if let Some(links) = self.links {
                        for (name, ns, _) in links.glob(module).filter(|n| values || n.1 != Ns::Value) {
                            let key = Key { name, ns, anon: 0 };
                            add.push((key, Decl::Glob(i, key), false));
                        }
                    }
                }
                Target::External => {
                    let key = Key {
                        name: "*",
                        ns: Ns::Type,
                        anon: i + 1,
                    };
                    add.push((key, Decl::Glob(i, key), true));
                }
                _ => {}
            },
        }
        for (key, decl, foreign) in add.drain(..) {
            let current = self.scopes[scope].names.get(&key).copied();
            let free = match current {
                None => true,
                Some(Decl::Glob(..)) if matches!(decl, Decl::Single(..)) => true,
                Some(old @ Decl::Glob(..)) if !self.same_item(decl, old) => {
                    ambiguous.insert(old);
                    false
                }
                Some(old @ Decl::Glob(..)) => self.greater(self.decl_vis(decl), self.decl_vis(old)),
                // An item of another crate can live in another namespace. A local import of the name wins.
                Some(old @ Decl::Single(j, _)) => {
                    j != i && !foreign && matches!(decl, Decl::Single(..)) && self.foreign(old)
                }
                Some(_) => false,
            };
            let s = &mut self.scopes[scope];
            if !free {
                if matches!(decl, Decl::Glob(..)) && matches!(current, Some(Decl::Single(..))) {
                    s.shadowed.entry(key).or_insert(decl);
                }
                continue;
            }
            let old = s.names.insert(key, decl);
            if let (Some(glob @ Decl::Glob(..)), Decl::Single(..)) = (old, decl) {
                s.shadowed.insert(key, glob);
            }
            changed |= old != Some(decl);
        }
        changed
    }
}
