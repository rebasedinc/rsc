//! Module facts of one crate: the module tree, imports with globs and re-exports, and the written and effective
//! visibility of each item. The levels follow rustc. This crate reads syntax only and starts no compiler.
//!
//! The host supplies the root file, a file loader, the edition, the external crate names and the active `cfg` set.
//! [`Crate::read`] loads each module file once, resolves the imports to a fixed point and computes the levels.
//! The selected branch of a `cfg_if!` or `cfg_select!` call adds its items to its module.
//! Another unexpanded macro can add items and imports. [`Item::largest`] bounds what its output can reach.

mod collect;
pub mod expand;
pub use collect::{Condition, Ns as Namespace, conditions, hiding};
mod levels;
mod resolve;
pub use resolve::PRELUDE;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use rsc_syntax::{Edition, SyntaxNode, SyntaxTree, parse};

/// The items that an attribute macro can write again, because it is not known here. The key holds the file and the start
/// of the item. The value holds its end and whether only a derive is not known.
pub type Rewritten = BTreeMap<(usize, usize), (usize, bool)>;

/// The most files that one crate can load.
const FILES: usize = 1 << 16;

/// The visibility of a definition. A restricted visibility names a module by its index.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Visibility {
    /// Other crates can name the definition.
    Public,
    /// The module and its descendants can name the definition. Index 0 is the crate root.
    Restricted(usize),
}

/// The effective visibility at the three levels of rustc that syntax decides.
/// The fourth level of rustc, reachable through `impl Trait`, needs inferred types. This crate omits it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Effective {
    /// The visibility through modules alone.
    pub direct: Visibility,
    /// The visibility through modules and `use` re-exports.
    pub reexported: Visibility,
    /// The visibility through modules, re-exports and the types of reachable interfaces.
    pub reachable: Visibility,
}

impl Effective {
    fn new(levels: [Visibility; 3]) -> Self {
        let [direct, reexported, reachable] = levels;
        Self {
            direct,
            reexported,
            reachable,
        }
    }
}

/// The inputs of one crate. The host owns their identity and their validation.
#[derive(Clone, Copy)]
pub struct Input<'i> {
    /// The edition of the crate.
    pub edition: Edition,
    /// The names of the external crates as the code writes them. The names of the library, such as `core`, always count.
    pub crates: &'i [&'i str],
    /// Decides one `cfg` option, a name with an optional value. `None` means that the host cannot decide it.
    pub cfg: &'i dyn Fn(&str, Option<&str>) -> Option<bool>,
}

impl fmt::Debug for Input<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Input")
            .field("edition", &self.edition)
            .field("crates", &self.crates)
            .finish_non_exhaustive()
    }
}

/// The item, member, field or variant that holds a definition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Owner {
    /// A module or a block holds an item or a foreign item.
    Module,
    /// An inherent implementation.
    Inherent,
    /// A trait or a trait implementation.
    Trait,
    /// A struct, an enum, a union or a variant holds a field or a variant.
    Type,
}

/// The facts of one definition: an item, a foreign item, a member, a field or a variant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Item {
    /// The nearest module that holds the item.
    pub module: usize,
    /// The written visibility. An item without one is restricted to its module.
    pub nominal: Visibility,
    /// The effective visibility from the source of the crate. `None` when no module or interface raises it, and in the
    /// code after the expansion.
    pub effective: Option<Effective>,
    /// The effective visibility when each name in an unexpanded macro is re-exported from the crate root.
    pub largest: Option<Effective>,
    /// The item, member, field or variant that holds the definition.
    pub owner: Owner,
    /// A `use` item can import a macro: a local macro, or an item of another crate, which can also be a macro.
    pub macros: bool,
}

/// What a path names after the imports of the crate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Named {
    /// A definition of the crate: the index of its file and the start of its item.
    Local(usize, usize),
    /// An item of another crate, by its path from the name of that crate, such as `std::collections::HashMap`.
    Foreign(String),
    /// No item, import or crate binds the single name. The prelude or a generic parameter can.
    Free,
    /// As `Free`, but a glob import of another crate can bind the name. With `true`, each such import names the
    /// standard library.
    Glob(bool),
}

/// What a name names, or `None` when the facts cannot state it, and the code that can use the name.
pub type Binding = (Option<Named>, Visibility);

/// The names of one scope after the imports.
#[derive(Debug, Default)]
pub(crate) struct Names {
    pub(crate) parent: Option<usize>,
    /// A block of a body. A name that it lacks can come from the scope around it.
    pub(crate) block: bool,
    /// The path of each glob import of another crate, and the code that can use its names here. Such an import can bind
    /// any name.
    pub(crate) open: Vec<(Box<str>, Visibility)>,
    /// The traits that `use Trait as _` brings into scope.
    pub(crate) hidden: Vec<Binding>,
    pub(crate) types: BTreeMap<Box<str>, Binding>,
    pub(crate) values: BTreeMap<Box<str>, Binding>,
    /// The macros that a path can name.
    pub(crate) macros: BTreeMap<Box<str>, Binding>,
    /// Each `macro_rules!` that the code in this scope and in the scopes below it can use without a path.
    pub(crate) rules: Vec<(Box<str>, Named)>,
}

impl Names {
    // The type table also holds imports of unknown namespace. A conflict there cannot prove a value name free.
    fn get(&self, name: &str, value: bool) -> Option<&Option<Named>> {
        let foreign = || {
            self.types
                .get(name)
                .filter(|n| matches!(n.0, None | Some(Named::Foreign(_))))
        };
        let found = if value {
            self.values.get(name).or_else(foreign)
        } else {
            self.types.get(name)
        };
        found.map(|n| &n.0)
    }
}

// Whether the path of an import names the standard library.
fn standard(path: &str) -> bool {
    matches!(path.split("::").next(), Some("std" | "core" | "alloc"))
}

/// A table from the file and the start of a definition to a scope.
pub(crate) type Scopes = BTreeMap<(usize, usize), usize>;

/// The module facts of one crate.
#[derive(Debug)]
pub struct Crate<'s> {
    expansion: Option<&'s expand::Expanded<'s>>,
    files: Vec<(String, SyntaxTree<'s>)>,
    parents: Vec<Option<usize>>,
    items: BTreeMap<(usize, usize), Item>,
    /// The name of each module below the root, and the key of its `mod` item.
    modules: BTreeMap<usize, (Box<str>, (usize, usize))>,
    /// The file and the item start of the `mod` item or macro call that adds each tree. The root has none.
    declared: Vec<Option<(usize, usize)>>,
    /// The code of each file whose `cfg` is false or undecided.
    conditions: Vec<Vec<Condition>>,
    /// The names of each scope.
    names: Vec<Names>,
    /// The scope that resolves the paths of each definition, by its file and its start.
    resolving: Scopes,
    /// The scope that each module, enum and trait opens.
    opened: Scopes,
    /// The crate behind each name that a path can start with in every module. `self` is this crate.
    crates: BTreeMap<String, String>,
    partial: Option<&'static str>,
    /// A macro that is not known can add any item.
    open: bool,
    rewritten: Rewritten,
    /// The size of a pointer of the target in bytes, from `target_pointer_width`.
    pointer: Option<u64>,
    /// The unstable features that the crate root enables.
    features: BTreeSet<String>,
    /// The library whose prelude the compiler adds.
    library: Option<&'static str>,
    macros: BTreeSet<Vec<u8>>,
}

struct Loaded<'s> {
    missing: BTreeMap<(usize, usize), Vec<String>>,
    files: Vec<(String, SyntaxTree<'s>)>,
    links: BTreeMap<(usize, usize), usize>,
    removed: BTreeSet<(usize, usize)>,
    partial: Option<&'static str>,
    declared: Vec<Option<(usize, usize)>>,
}

impl<'s> Loaded<'s> {
    /// `load` gives the tree of a file with its number. `included` gives the path of the file that an `include!` put at a
    /// byte of the tree with a number.
    fn read<'p>(
        root: &str,
        input: &Input<'_>,
        structural: bool,
        mut load: impl FnMut(&str) -> expand::Read<(usize, SyntaxTree<'s>)>,
        included: impl Fn(usize, usize) -> Option<&'p str>,
        forwarded: impl Fn(usize, usize) -> bool,
    ) -> Self {
        let mut files: Vec<(String, SyntaxTree<'s>)> = Vec::new();
        let mut links = BTreeMap::new();
        // The `mod` items whose file an inner `cfg` removes. The driver never reads such a file.
        let mut removed = BTreeSet::new();
        let mut partial = None;
        let mut queue = Vec::new();
        let mut declared = vec![None];
        let mut missing = BTreeMap::new();
        if let Ok(Some((id, tree))) = load(root) {
            files.push((root.to_owned(), tree));
            let dir = directory(root).to_owned();
            queue.push((0, id, [dir.clone(), dir, String::new()]));
        } else {
            missing.insert((0, 0), vec![root.to_owned()]);
            partial = Some("module file");
        }
        // Each queued tree is new, so the queue holds at most `FILES` entries.
        while let Some((file, id, places)) = queue.pop() {
            let (name, tree) = &files[file];
            if tree.diagnostics().iter().any(|d| d.rejects_parse()) {
                partial = Some("syntax");
            }
            let mut declared_here = collect::Declared {
                tree,
                cfg: input.cfg,
                structural,
                included: &|byte| included(id, byte),
                forwarded: &|byte| forwarded(id, byte),
                found: Vec::new(),
                partial,
            };
            declared_here.read(tree.root(), places.each_ref().map(String::as_str));
            partial = declared_here.partial;
            let (name, found) = (name.clone(), declared_here.found);
            for (start, next) in found {
                if files.len() >= FILES {
                    partial = Some("module file");
                    break;
                }
                let (path, (id, tree), places) = match next {
                    collect::Next::Empty => {
                        removed.insert((file, start));
                        continue;
                    }
                    collect::Next::Branch(tree, places) => (name.clone(), (id, tree), places),
                    collect::Next::Module(candidates, attribute) => {
                        // A denied candidate cannot establish that another path is the module.
                        let selected = candidates.iter().find_map(|p| Some((load(p).transpose()?, p.clone())));
                        let (tree, path) = match selected {
                            Some((Ok(tree), path)) => (tree, path),
                            other => {
                                let paths = other.map_or(candidates, |(_, path)| vec![path]);
                                missing.insert((file, start), paths);
                                partial = Some("module file");
                                continue;
                            }
                        };
                        let dir = directory(&path).to_owned();
                        let children = match path.strip_suffix(".rs") {
                            Some(stem) if !attribute && !path.ends_with("/mod.rs") && path != "mod.rs" => {
                                stem.to_owned()
                            }
                            _ => dir.clone(),
                        };
                        if collect::removed(&tree.1, input.cfg) {
                            removed.insert((file, start));
                            continue;
                        }
                        (path, tree, [dir, children, String::new()])
                    }
                };
                links.insert((file, start), files.len());
                declared.push(Some((file, start)));
                queue.push((files.len(), id, places));
                files.push((path, tree));
            }
        }
        Self {
            missing,
            files,
            links,
            removed,
            partial,
            declared,
        }
    }

    /// The model of the crate with the names of its imports.
    fn model<'a>(
        &'a self,
        input: &Input<'a>,
        expanding: bool,
        view: Option<&'a expand::Expanded<'_>>,
    ) -> collect::Model<'a> {
        let mut model = self.collect(input, expanding, view).finish();
        model.resolve_imports(true);
        model
    }

    fn collect<'a>(
        &'a self,
        input: &Input<'a>,
        expanding: bool,
        view: Option<&'a expand::Expanded<'_>>,
    ) -> collect::Collector<'a, 'a> {
        let mut collector = collect::collect(&self.files, &self.links, &self.removed, input, expanding, view);
        if let Some(view) = view {
            view.link(self, &mut collector.model);
        }
        collector
    }
}

impl<'s> Crate<'s> {
    /// Read the crate whose root file is `root`. `load` returns the source of a path, or `None` for no file.
    /// A path is relative to the base of the loader and uses `/` between components.
    /// Each tree holds the arguments of the standard macros ([`SyntaxTree::open`]).
    pub fn read(root: &str, input: &Input<'_>, load: &mut dyn FnMut(&str) -> Option<&'s [u8]>) -> Self {
        let mut tree = |path: &str| Ok(load(path).map(|bytes| (0, parse(bytes, input.edition))));
        let loaded = Loaded::read(root, input, true, &mut tree, |_, _| None, |_, _| false);
        Self::from_loaded(loaded, input, None, |_| &[])
    }

    /// The facts of the loaded files, whose trees get the arguments of the standard macros and the known arguments of the
    /// other ones.
    fn from_loaded<'r>(
        mut loaded: Loaded<'s>,
        input: &Input<'_>,
        view: Option<&'s expand::Expanded<'s>>,
        known: impl Fn(&str) -> &'r [std::ops::Range<usize>],
    ) -> Self {
        // A macro of the crate can read other input than the standard macro with its name.
        let own: BTreeSet<Vec<u8>> = loaded
            .files
            .iter()
            .flat_map(|(_, tree)| collect::macros(tree, input.cfg))
            .collect();
        let open = |(path, tree): (String, SyntaxTree<'s>)| {
            let tree = tree.open(|name| !own.contains(name), known(&path));
            (path, tree)
        };
        loaded.files = loaded.files.into_iter().map(open).collect();
        let (parents, items, modules, (incomplete, open, rewritten), root, (names, resolving, opened)) = {
            let mut model = loaded.model(input, false, view);
            // The rules on visibility read the code as the source writes it, with an upper bound for each macro.
            let (lower, upper, done) = match view {
                Some(_) => (Vec::new(), Vec::new(), true),
                None => levels::compute(&model),
            };
            if !done {
                model.partial.get_or_insert("visibility fixed point");
            }
            let parents = (0..model.scopes.len()).map(|s| model.parent_module(s)).collect();
            let macros: std::collections::BTreeSet<usize> = (0..model.imports.len())
                .filter(|&i| model.macros(i))
                .map(|i| model.imports[i].def)
                .collect();
            let modules = model
                .defs
                .iter()
                .skip(1)
                .filter_map(|def| match def.kind {
                    collect::DefKind::Mod(s) => {
                        let name = collect::direct(def.node)
                            .into_iter()
                            .skip_while(|t| t.0 != "mod")
                            .nth(1)?
                            .0;
                        Some((s, (name.into(), (def.file, def.node.range().start))))
                    }
                    _ => None,
                })
                .collect();
            let items = model
                .defs
                .iter()
                .enumerate()
                .filter(|(d, def)| *d != 0 && !matches!(def.kind, collect::DefKind::Macro(_)))
                .map(|(d, def)| {
                    let owner = match def.owner.map(|o| model.defs[o].kind) {
                        None => Owner::Module,
                        Some(collect::DefKind::Impl(false)) => Owner::Inherent,
                        Some(collect::DefKind::Impl(true) | collect::DefKind::Trait(_)) => Owner::Trait,
                        Some(_) => Owner::Type,
                    };
                    let item = Item {
                        module: def.module,
                        nominal: def.nominal,
                        effective: lower.get(d).copied().flatten().map(Effective::new),
                        largest: upper.get(d).copied().flatten().map(Effective::new),
                        owner,
                        macros: macros.contains(&d),
                    };
                    ((def.file, def.node.range().start), item)
                })
                .collect();
            // An attribute that the host cannot decide can state a feature or another library.
            let library = model.library.filter(|_| model.partial != Some("cfg"));
            let features = model.features.iter().map(|f| (*f).to_owned()).collect();
            let root = (features, library, model.crates());
            (
                parents,
                items,
                modules,
                (model.partial, model.open, std::mem::take(&mut model.rewritten)),
                root,
                model.tables(),
            )
        };
        let (features, library, crates) = root;
        let Loaded {
            files,
            partial,
            declared,
            ..
        } = loaded;
        let conditions = files
            .iter()
            .map(|(_, tree)| collect::conditions(tree, input.cfg))
            .collect();
        Self {
            expansion: view,
            files,
            parents,
            items,
            modules,
            declared,
            conditions,
            names,
            resolving,
            opened,
            crates,
            partial: partial.or(incomplete),
            open,
            rewritten,
            pointer: [("64", 8), ("32", 4), ("16", 2)].into_iter().find_map(|(bits, bytes)| {
                (input.cfg)("target_pointer_width", Some(bits))
                    .filter(|on| *on)
                    .map(|_| bytes)
            }),
            features,
            library,
            macros: own,
        }
    }

    /// Whether the active code of the crate defines a macro with this name.
    #[must_use]
    pub fn defines_macro(&self, name: &[u8]) -> bool {
        self.macros.contains(name)
    }

    /// Whether a local or label in lexical scope can bind this use under mixed-site hygiene.
    pub fn local_visible(&self, file: usize, declaration: usize, usage: usize) -> bool {
        let Some((path, _)) = self.files.get(file) else {
            return false;
        };
        self.expansion
            .is_none_or(|view| view.local_visible(path, declaration, usage))
    }

    /// The expansion that supplied this syntax, if any.
    pub fn expansion(&self) -> Option<&expand::Expanded<'_>> {
        self.expansion
    }

    /// Find the type or module that `path` names at the definition at `start` in `file`.
    /// Set `value` to find a function, constant or static. Use the start of an item in a block for its local scope.
    /// Return `None` if the facts cannot identify the item. This includes competing glob imports of distinct items
    /// in the same namespace and paths below an unknown glob binding.
    #[must_use]
    pub fn named(&self, file: usize, start: usize, path: &[&str], value: bool) -> Option<Named> {
        self.named_in(self.scope(file, start)?, path, value)
    }

    /// As [`Crate::named`], for code in a scope.
    #[must_use]
    pub fn named_in(&self, mut scope: usize, path: &[&str], value: bool) -> Option<Named> {
        let mut found = None;
        let mut foreign: Option<String> = None;
        let mut open = None;
        for (i, part) in path.iter().enumerate() {
            if let Some(whole) = &mut foreign {
                whole.push_str("::");
                whole.push_str(part);
                continue;
            }
            let value = value && i + 1 == path.len();
            // A `::` in front of a path starts it at a crate, or in Rust 2015 at the root of this one.
            let (part, global) = part
                .strip_prefix("::")
                .map_or((*part, false), |name| (name.trim_start(), true));
            let bound = match part {
                name if global => {
                    let old = self
                        .files
                        .first()
                        .is_some_and(|(_, tree)| tree.edition() == Edition::E2015);
                    self.names
                        .first()
                        .filter(|_| old)
                        .and_then(|names| names.get(name, value))
                }
                "crate" if i == 0 => {
                    scope = 0;
                    continue;
                }
                "self" => {
                    scope = self.normal(scope)?;
                    continue;
                }
                "super" => {
                    scope = self.above(scope)?;
                    continue;
                }
                name if i == 0 => {
                    let mut at = scope;
                    loop {
                        let names = self.names.get(at)?;
                        if let Some(bound) = names.get(name, value) {
                            break Some(bound);
                        }
                        if !names.open.is_empty() {
                            open = Some(open.unwrap_or(true) && names.open.iter().all(|path| standard(&path.0)));
                        }
                        match names.parent.filter(|_| names.block) {
                            Some(parent) => at = parent,
                            None => break None,
                        }
                    }
                }
                name => {
                    let names = self.names.get(scope)?;
                    let bound = names.get(name, value);
                    // The only glob import of another crate gives each name that the module does not bind.
                    if let (None, [(module, _)]) = (bound, &names.open[..])
                        && !module.is_empty()
                    {
                        foreign = Some(format!("{module}::{name}"));
                        continue;
                    }
                    bound
                }
            };
            match bound {
                Some(Some(Named::Foreign(whole))) => foreign = Some(whole.clone()),
                Some(Some(Named::Local(f, s))) => {
                    if i + 1 < path.len() {
                        scope = *self.opened.get(&(*f, *s))?;
                    }
                    found = Some(Named::Local(*f, *s));
                }
                Some(_) => return None,
                None if i == 0
                    && let Some(name) = self.crates.get(part) =>
                {
                    match &**name {
                        "self" => scope = 0,
                        _ => foreign = Some(name.clone()),
                    }
                }
                // A macro of another crate wrote the path.
                None if i == 0 && part.starts_with('$') => foreign = Some(part.to_owned()),
                None if path.len() == 1 => return Some(open.map_or(Named::Free, Named::Glob)),
                None => return None,
            }
        }
        foreign.map(Named::Foreign).or(found)
    }

    /// The nearest module at or above a scope. A parent has a smaller index than its scope, so the walk ends.
    #[must_use]
    pub fn normal(&self, mut scope: usize) -> Option<usize> {
        while self.names.get(scope)?.block {
            scope = self.names.get(scope)?.parent?;
        }
        Some(scope)
    }

    // The module above that of a scope.
    fn above(&self, scope: usize) -> Option<usize> {
        self.normal(self.names.get(self.normal(scope)?)?.parent?)
    }

    /// The scope of the module that the inline modules `inside` of file `file` hold.
    #[must_use]
    pub fn module_in(&self, file: usize, inside: &[&str]) -> Option<usize> {
        let mut scope = match self.declaration(file) {
            None => (file == 0).then_some(0)?,
            // A macro call adds its tree to the scope around it.
            Some(at) => *self.opened.get(&at).or_else(|| self.resolving.get(&at))?,
        };
        for name in inside {
            scope = self.opens(scope, &["self", name])?;
        }
        Some(scope)
    }

    /// The module, the enum or the trait of the crate whose names can follow `path` in the code of a scope.
    #[must_use]
    pub fn opens(&self, scope: usize, path: &[&str]) -> Option<usize> {
        let (last, before) = path.split_last()?;
        let from = || {
            if before.is_empty() {
                Some(scope)
            } else {
                self.opens(scope, before)
            }
        };
        match *last {
            "crate" => Some(0),
            "self" => self.normal(from()?),
            "super" => self.above(from()?),
            _ => match self.named_in(scope, path, false)? {
                Named::Local(file, start) => self.opened.get(&(file, start)).copied(),
                _ => None,
            },
        }
    }

    /// The scope, and each scope around it whose names its code also sees.
    pub fn around(&self, scope: Option<usize>) -> impl Iterator<Item = usize> {
        std::iter::successors(scope, |scope| {
            self.names.get(*scope).filter(|names| names.block)?.parent
        })
    }

    fn names(&self, scope: Option<usize>) -> impl Iterator<Item = &Names> {
        self.around(scope).filter_map(|scope| self.names.get(scope))
    }

    /// The names that a scope binds: its types, its values, then the macros that a path can name. A name of another crate
    /// is one of the types, because its namespace is unknown.
    pub fn bound(&self, scope: usize) -> impl Iterator<Item = (&str, &Binding)> {
        let names = self.names.get(scope).into_iter();
        let all = names.flat_map(|names| names.types.iter().chain(&names.values).chain(&names.macros));
        all.map(|(name, binding)| (&**name, binding))
    }

    /// The module of another crate behind each glob import of a scope, and the code that can use its names here.
    pub fn opened(&self, scope: usize) -> impl Iterator<Item = (&str, Visibility)> {
        let names = self.names.get(scope).into_iter();
        names.flat_map(|names| names.open.iter().map(|(path, vis)| (&**path, *vis)))
    }

    /// Each `macro_rules!` that the code of a scope can use without a path. An inner one comes first. The order of the
    /// definitions in a file has no effect.
    pub fn rules(&self, scope: usize) -> impl Iterator<Item = (&str, &Named)> {
        let up = std::iter::successors(self.names.get(scope), |names| self.names.get(names.parent?));
        up.flat_map(|names| names.rules.iter().rev().map(|(name, named)| (&**name, named)))
    }

    /// Each crate that a path can start with in every module: its name in the code, then its own name. This crate is
    /// `self`.
    pub fn crates(&self) -> impl Iterator<Item = (&str, &str)> {
        self.crates.iter().map(|(name, own)| (&**name, &**own))
    }

    /// Whether an import or a `macro` item gives the code of the definition at `start` of file `file` a macro of the crate
    /// with this name.
    #[must_use]
    pub fn imports_macro(&self, file: usize, start: usize, name: &str) -> bool {
        let mut scopes = self.names(self.scope(file, start));
        scopes.any(|names| names.macros.contains_key(name))
    }

    /// Whether the code of a module can use a name with this visibility.
    #[must_use]
    pub fn accessible(&self, module: usize, vis: Visibility) -> bool {
        match vis {
            Visibility::Public => true,
            Visibility::Restricted(to) => std::iter::successors(Some(module), |m| self.parent(*m)).any(|m| m == to),
        }
    }

    /// The path of each glob import of another crate that can bind a name where the definition at `start` of file
    /// `file` writes it, such as `std::collections`.
    pub fn globs(&self, file: usize, start: usize) -> impl Iterator<Item = &str> {
        self.globs_in(self.scope(file, start))
    }

    /// As [`Crate::globs`], for code in a scope.
    pub fn globs_in(&self, scope: Option<usize>) -> impl Iterator<Item = &str> {
        self.names(scope)
            .flat_map(|names| names.open.iter().map(|path| &*path.0))
    }

    /// Each tree of the crate with the path of its file. Index 0 is the crate root.
    /// The selected branch of a `cfg_if!` or `cfg_select!` call is a tree of its own with the ranges of its file.
    pub fn files(&self) -> impl Iterator<Item = (&str, &SyntaxTree<'s>)> {
        self.files.iter().map(|(path, tree)| (path.as_str(), tree))
    }

    /// The scope that resolves the paths of the definition at `start` of file `file`. Definitions with one scope see
    /// the same names. Code without facts has none.
    pub fn scope(&self, file: usize, start: usize) -> Option<usize> {
        self.resolving.get(&(file, start)).copied()
    }

    /// The types and the traits that the code of a scope can name without a path, also the traits of `use Trait as _`.
    pub fn visible(&self, scope: Option<usize>) -> impl Iterator<Item = &Named> {
        self.names(scope)
            .flat_map(|names| names.types.values().chain(&names.hidden).filter_map(|n| n.0.as_ref()))
    }

    /// The names of a module that each crate can use, with what they name. The name `*` has a module of another crate,
    /// whose public names belong to this module too. The name `_` has the trait of a `use Trait as _`.
    pub fn exports(&self, module: usize) -> impl Iterator<Item = (&str, Named)> {
        let hidden = self.names.get(module).into_iter().flat_map(|names| &names.hidden);
        let own = self.bound(module).chain(hidden.map(|n| ("_", n)));
        let own = own.filter(|(_, n)| n.1 == Visibility::Public);
        let open = self.opened(module).filter(|n| n.1 == Visibility::Public);
        own.filter_map(|(name, n)| Some((name, n.0.clone()?)))
            .chain(open.map(|n| ("*", Named::Foreign(n.0.to_owned()))))
    }

    /// Each module below the root with its name. A parent comes first.
    pub fn modules(&self) -> impl Iterator<Item = (usize, &str)> {
        self.modules.iter().map(|(module, (name, _))| (*module, &**name))
    }

    /// The module that the `mod` item at `start` of file `file` declares, or the root for a name of the crate itself.
    pub fn module_at(&self, file: usize, start: usize) -> Option<usize> {
        let scope = self.opened.get(&(file, start))?;
        (*scope == 0 || self.modules.contains_key(scope)).then_some(*scope)
    }

    /// The facts of an item, member, field or variant node in the file with this index. Inactive code has none.
    pub fn item(&self, file: usize, node: SyntaxNode<'_>) -> Option<Item> {
        self.item_at(file, node.range().start)
    }

    /// The facts of the item, member, field or variant that starts at a byte of the file with this index.
    pub fn item_at(&self, file: usize, start: usize) -> Option<Item> {
        self.items.get(&(file, start)).copied()
    }

    /// The facts of the `mod` item that declares a module. The crate root has none.
    pub fn module(&self, module: usize) -> Option<Item> {
        self.items.get(&self.modules.get(&module)?.1).copied()
    }

    /// The file index and the item start of the `mod` item or macro call that adds the tree with this index.
    /// The crate root has none. A host applies the attributes of that item to the whole tree.
    pub fn declaration(&self, file: usize) -> Option<(usize, usize)> {
        self.declared.get(file).copied().flatten()
    }

    /// The parent of a module. The crate root has none.
    pub fn parent(&self, module: usize) -> Option<usize> {
        self.parents.get(module).copied().flatten()
    }

    /// The size of a pointer of the target in bytes, or `None` when the host `cfg` does not state it.
    #[must_use]
    pub fn pointer(&self) -> Option<u64> {
        self.pointer
    }

    /// Whether an active attribute of the crate root enables the unstable feature `name`.
    #[must_use]
    pub fn feature(&self, name: &str) -> bool {
        self.features.contains(name)
    }

    /// The library whose prelude the compiler adds to the crate: `std`, or `core` under `#![no_std]`. `None` under
    /// `#![no_core]` and when the host cannot decide a `cfg`.
    #[must_use]
    pub fn library(&self) -> Option<&'static str> {
        self.library
    }

    /// The reason that the facts are partial. A partial result proves reachability only.
    pub fn partial(&self) -> Option<&'static str> {
        self.partial
    }

    /// Whether the crate can have a trait or an impl that the facts lack: a part is missing or the host cannot decide it,
    /// or a macro that is not known adds items. A derive adds impls of its own type alone.
    #[must_use]
    pub fn open(&self) -> bool {
        self.open || self.partial.is_some_and(|reason| reason != "expansion")
    }

    /// Whether the code at `range` of file `file` is active in the configuration of the host: `Some(false)` inside code
    /// whose `cfg` attribute is false and inside a `cfg_attr` attribute whose condition is false, `None` inside code that
    /// the host cannot decide, else `Some(true)`. An attribute on an argument, a field value or a `match` arm decides that
    /// part only.
    #[must_use]
    pub fn active(&self, file: usize, range: &core::ops::Range<usize>) -> Option<bool> {
        active(self.conditional(file), range)
    }

    /// The parts of file `file` that [`Crate::active`] reads: each one with `Some(false)` when it has no effect, and with
    /// `None` when the host cannot decide it.
    #[must_use]
    pub fn conditional(&self, file: usize) -> &[Condition] {
        self.conditions.get(file).map_or(&[], Vec::as_slice)
    }

    /// The items with an attribute macro that is not known.
    #[must_use]
    pub const fn rewritten(&self) -> &Rewritten {
        &self.rewritten
    }
}

/// As [`Crate::active`], for a file with these [`conditions`].
#[must_use]
pub fn active(conditions: &[Condition], range: &core::ops::Range<usize>) -> Option<bool> {
    let inside = conditions
        .iter()
        .filter(|(r, _)| r.start <= range.start && range.end <= r.end);
    let mut active = Some(true);
    for (_, condition) in inside {
        match condition {
            Some(false) => return Some(false),
            _ => active = None,
        }
    }
    active
}

/// The directory of a path, or the empty path.
fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Join a directory and a relative path.
fn join(dir: &str, path: &str) -> String {
    match (dir, path) {
        ("", one) | (one, "") => one.to_owned(),
        _ => format!("{dir}/{path}"),
    }
}
