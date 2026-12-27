//! Source interfaces of the units in one project revision. A link names the exact configured unit.
//! Import resolution uses the same namespace tables for authored and expanded definitions.

use super::{Error, Expanded, RuleSource, Span, Traced};
use crate::collect::{self, Decl, DefKind, Import, Model, Ns};
use crate::{Input, Loaded, Visibility};
use rsc_syntax::{Edition, Kind, NodeKind as N, SyntaxNode};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::rc::Rc;

/// The role of a compilation in the host plan. A native build can have the same triple for both roles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    /// A dependency of a tool that runs on the host.
    Host,
    /// A dependency of the requested artifact.
    Target,
}

/// A link from one unit's extern prelude to a unit in this project.
#[derive(Clone, Copy, Debug)]
pub struct Link<'s> {
    /// Local spelling, including any rename.
    pub name: &'s str,
    /// The unique unit key in the same revision.
    pub unit: &'s str,
}

/// A configured crate from the host plan. Supply library sources as units of the selected toolchain.
/// The host fixes source revisions, flags, configuration and observations for the entire request.
#[derive(Clone, Copy, Debug)]
pub struct Unit<'s> {
    /// The logical package, target, role and configuration slot. Exclude source contents.
    pub key: &'s str,
    /// Role in the plan.
    pub role: Role,
    /// Target triple of this unit.
    pub target: &'s str,
    /// Source of the crate root.
    pub root: &'s str,
    /// The unit's edition, other external names and configuration, including features.
    pub input: Input<'s>,
    /// Linked dependency units, including selected standard library crates.
    pub links: &'s [Link<'s>],
}

/// A failed observation cannot prove absence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    /// The host refused the read.
    Denied,
    /// The current request has no such input.
    Unsupported,
    /// The read failed.
    Failed,
}

/// An input at one immutable revision. Only `Ok(None)` proves absence.
pub type Read<T> = Result<Option<T>, Failure>;

/// The host supplies only the observations available to this request. Neither method starts a build.
pub trait Host<'s> {
    /// Read a source, library or generated file for a specific unit.
    ///
    /// # Errors
    /// Distinguish a refusal or failed read from an absent file.
    fn file(&self, unit: &str, path: &str) -> Read<&'s [u8]>;
    /// Read the compilation environment of the unit that invokes the built-in.
    ///
    /// # Errors
    /// Distinguish a refusal or failed read from an absent variable.
    fn env(&self, unit: &str, name: &str) -> Read<&'s str>;
}

/// The selected definition in this revision. The range belongs to the unit's expanded tree.
/// The source span separately identifies the authored or generated declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Binding {
    /// Logical unit key, independent of any rename.
    pub unit: String,
    /// File index for `Crate::files` in this unit.
    pub file: usize,
    /// Range of the defining item.
    pub range: Range<usize>,
    /// Location of its source.
    pub source: Span,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Address {
    pub unit: usize,
    pub def: usize,
}

impl Address {
    pub(crate) fn root(unit: usize) -> Self {
        Self { unit, def: 0 }
    }
}

#[derive(Debug)]
struct Symbol {
    module: usize,
    file: usize,
    range: Range<usize>,
    source: Span,
    rules: Option<RuleSource>,
}

#[derive(Debug)]
struct Entry {
    target: Address,
    // The module definition that restricts access. Only public entries can enter an external glob.
    restricted_to: Option<usize>,
}

type Exports = BTreeMap<(Ns, String), Result<Entry, Error>>;

#[derive(Debug)]
struct Interface {
    symbols: Vec<Symbol>,
    builtins: BTreeMap<usize, (String, Option<Edition>)>,
    paths: BTreeMap<usize, String>,
    // A private name must not turn into a missing external name or a prelude fallback.
    names: BTreeMap<usize, Exports>,
    missing: BTreeMap<usize, Error>,
}

#[derive(Clone, Default, Debug)]
pub(crate) struct Links {
    pub slot: usize,
    pub aliases: BTreeMap<String, usize>,
    // Keep one interface per unit. Re-exports and $crate can refer to a transitive dependency.
    dependencies: BTreeMap<usize, Rc<Interface>>,
}

impl Links {
    pub(super) fn same_revision(&self, other: &Self) -> bool {
        self.slot == other.slot
            && self.aliases == other.aliases
            && self.dependencies.len() == other.dependencies.len()
            && self
                .dependencies
                .iter()
                .all(|(k, a)| other.dependencies.get(k).is_some_and(|b| Rc::ptr_eq(a, b)))
    }

    pub(crate) fn root(&self, name: &str) -> Option<Address> {
        self.aliases.get(name).copied().map(Address::root)
    }

    pub(crate) fn parent(&self, item: Address) -> Option<Address> {
        let symbol = self.dependencies.get(&item.unit)?.symbols.get(item.def)?;
        (item.def != 0).then_some(Address {
            def: symbol.module,
            ..item
        })
    }

    pub(crate) fn get_from(
        &self,
        module: Address,
        name: &str,
        ns: Ns,
        from: Option<Address>,
    ) -> Result<Address, Error> {
        let dep = self.dependencies.get(&module.unit).ok_or(Error::Definition)?;
        match dep.names.get(&module.def).and_then(|m| m.get(&(ns, name.to_owned()))) {
            Some(Ok(entry)) => {
                if let Some(restriction) = entry.restricted_to
                    && !std::iter::successors(from.filter(|s| s.unit == module.unit), |&s| self.parent(s))
                        .take(collect::DEPTH)
                        .any(|s| s.def == restriction)
                {
                    return Err(Error::Private(name.into()));
                }
                Ok(entry.target)
            }
            Some(Err(issue)) => Err(issue.clone()),
            None => Err(dep
                .missing
                .get(&module.def)
                .cloned()
                .unwrap_or_else(|| Error::Unresolved(name.into()))),
        }
    }

    pub(crate) fn get(&self, module: Address, name: &str, ns: Ns) -> Result<Address, Error> {
        self.get_from(module, name, ns, None)
    }

    pub(crate) fn glob(&self, module: Address) -> impl Iterator<Item = (&str, Ns, Address)> {
        self.dependencies
            .get(&module.unit)
            .and_then(|dep| dep.names.get(&module.def))
            .into_iter()
            .flatten()
            .filter_map(|((ns, name), a)| {
                let entry = a.as_ref().ok()?;
                entry
                    .restricted_to
                    .is_none()
                    .then_some((name.as_str(), *ns, entry.target))
            })
    }

    pub(super) fn path(&self, unit: usize, file: usize) -> Option<&str> {
        Some(self.dependencies.get(&unit)?.paths.get(&file)?)
    }

    // The operation of a declaration and the edition that it gives to the panic calls of its expansion.
    pub(crate) fn builtin(&self, address: Address) -> Option<(&str, Option<Edition>)> {
        let (operation, edition) = self.dependencies.get(&address.unit)?.builtins.get(&address.def)?;
        Some((operation, *edition))
    }

    pub(super) fn rules(&self, address: Address) -> Result<(&Span, &RuleSource), Error> {
        let symbol = self
            .dependencies
            .get(&address.unit)
            .and_then(|d| d.symbols.get(address.def))
            .ok_or(Error::Definition)?;
        Ok((&symbol.source, symbol.rules.as_ref().ok_or(Error::Definition)?))
    }
}

/// All requested units at one revision. The project retains no borrowed compiler metadata.
#[derive(Debug)]
pub struct Project<'s> {
    units: Vec<(Unit<'s>, Traced<'s>, Rc<Interface>)>,
    by_key: BTreeMap<&'s str, usize>,
}

impl<'s> Project<'s> {
    /// Expand dependencies before their users. The host may give units in any order.
    /// A missing file stays in the affected unit's observations. Invalid links fail the request.
    ///
    /// # Errors
    /// Reject cycles, duplicate keys or aliases, missing units, cancellation and exhausted bounds.
    pub fn read(units: &[Unit<'s>], host: &impl Host<'s>, cancel: impl Fn() -> bool) -> Result<Self, Error> {
        if units.len() > 65_536 {
            return Err(Error::Limit);
        }
        let mut work = BTreeMap::new();
        let mut users: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        let mut ready = BTreeSet::new();
        let mut edges = 0usize;
        for unit in units {
            if cancel() {
                return Err(Error::Cancelled);
            }
            if unit.key.is_empty()
                || unit.target.is_empty()
                || unit.root.is_empty()
                || work.insert(unit.key, (unit, unit.links.len())).is_some()
            {
                return Err(Error::Graph(unit.key.into()));
            }
            edges = edges.saturating_add(unit.links.len());
            if edges > 1 << 20 {
                return Err(Error::Limit);
            }
            if unit.links.is_empty() {
                ready.insert(unit.key);
            }
            for link in unit.links {
                users.entry(link.unit).or_default().push(unit.key);
            }
        }
        if let Some(missing) = users.keys().find(|k| !work.contains_key(**k)) {
            return Err(Error::Graph((*missing).into()));
        }
        let mut project = Self {
            units: Vec::new(),
            by_key: BTreeMap::new(),
        };
        let mut remaining = 1usize << 22;
        // Each unit becomes ready once. Charge every transitive link before copying it.
        while let Some(key) = ready.pop_first() {
            if cancel() {
                return Err(Error::Cancelled);
            }
            let unit = work.remove(key).ok_or(Error::Definition)?.0;
            let mut view = Expanded::new(key, unit.root, unit.input, true);
            let slot = project.units.len();
            view.links.slot = slot;
            for link in unit.links {
                let id = project.by_key[link.unit];
                if link.name.is_empty() || view.links.aliases.insert(link.name.into(), id).is_some() {
                    return Err(Error::Graph(link.name.into()));
                }
                let (_, dep, interface) = &project.units[id];
                remaining = remaining
                    .checked_sub(1 + dep.links.dependencies.len())
                    .ok_or(Error::Limit)?;
                view.links.dependencies.insert(id, interface.clone());
                view.links
                    .dependencies
                    .extend(dep.links.dependencies.iter().map(|(&k, v)| (k, v.clone())));
            }
            let view = view.expand(|path| host.file(key, path), Some(host), &|_| None, &cancel)?;
            let interface = Rc::new(view.interface());
            project.by_key.insert(key, slot);
            project.units.push((*unit, Traced(view), interface));
            for user in users.get(key).into_iter().flatten() {
                let (_, pending) = work.get_mut(user).ok_or(Error::Definition)?;
                *pending = pending.checked_sub(1).ok_or(Error::Definition)?;
                if *pending == 0 {
                    ready.insert(*user);
                }
            }
        }
        if let Some((key, _)) = work.first_key_value() {
            return Err(Error::Graph((*key).into()));
        }
        if cancel() {
            return Err(Error::Cancelled);
        }
        Ok(project)
    }

    /// Current expanded unit by logical key.
    pub fn view(&self, key: &str) -> Option<&Traced<'s>> {
        Some(&self.units[*self.by_key.get(key)?].1)
    }

    /// The unit of a source span or expansion step in this revision.
    pub fn unit(&self, index: usize) -> Option<&Unit<'s>> {
        Some(&self.units.get(index)?.0)
    }

    /// Resolve a syntax path in the scope of its owning item. Take the path from the requested expanded view.
    ///
    /// # Errors
    /// A mismatched view, private item, missing observation or unresolved path cannot supply a binding.
    pub fn resolve(
        &self,
        key: &str,
        file: usize,
        owner: usize,
        path: SyntaxNode<'_>,
        ns: Ns,
    ) -> Result<Binding, Error> {
        let view = self.view(key).ok_or_else(|| Error::Graph(key.into()))?;
        let loaded = view.loaded(false);
        let (_, tree) = loaded.files.get(file).ok_or(Error::Definition)?;
        if path.kind() != N::Path || !std::ptr::eq(path.source(), tree.source()) {
            return Err(Error::Definition);
        }
        let model = loaded.model(&view.input, true, Some(view));
        let scope = model
            .defs
            .iter()
            .skip(1)
            .find(|d| d.file == file && d.node.range().start == owner && d.node.range().contains(&path.range().start))
            .ok_or(Error::Definition)?
            .at;
        let parts: Vec<_> = collect::tokens(path)
            .into_iter()
            .filter(|(_, k)| matches!(k, Kind::Ident | Kind::RawIdent | Kind::Keyword))
            .map(|t| t.0)
            .collect();
        let address = if ns == Ns::Macro
            && let Some(site) = model.sites.iter().find(|s| s.file == file && s.path == path.range())
        {
            view.macro_binding(&loaded, &model, site)?
        } else {
            let (scope, origin) = view.lookup(&model, view.id(&loaded.files, file), path.range(), scope)?;
            model.bound(scope, &parts, path.text().starts_with(b"::"), ns, origin)?
        };
        let (unit, _, interface) = self.units.get(address.unit).ok_or(Error::Definition)?;
        let symbol = interface.symbols.get(address.def).ok_or(Error::Definition)?;
        Ok(Binding {
            unit: unit.key.into(),
            file: symbol.file,
            range: symbol.range.clone(),
            source: symbol.source.clone(),
        })
    }
}

impl Expanded<'_> {
    /// Unit number in this immutable view.
    pub fn slot(&self) -> usize {
        self.links.slot
    }

    /// Path of one source observation, including included files outside the module tree.
    pub fn path(&self, file: usize) -> Option<&str> {
        self.files
            .iter()
            .find_map(|(p, f)| (f.id == file).then_some(p.as_str()))
    }

    pub(crate) fn link<'t>(&'t self, loaded: &Loaded<'_>, model: &mut Model<'t>) {
        model.links = Some(&self.links);
        for (index, def) in model.defs.iter().enumerate().skip(1) {
            if let DefKind::Macro(kind) = def.kind
                && kind.transparency == collect::Transparency::Opaque
            {
                let span = self.span(self.id(&loaded.files, def.file), def.node);
                model
                    .definitions
                    .insert((span.unit, span.file, span.range.start, span.context), def.at);
            }
            if matches!(def.kind, DefKind::Mod(_))
                && let Some(paths) = loaded.missing.get(&(def.file, def.node.range().start))
                && let Some(path) = paths.first()
            {
                model.unavailable.insert(index, self.file_error(path));
            }
        }
        if loaded.files.is_empty() {
            model.unavailable.insert(0, self.file_error(&self.root));
        }
        for import in &mut model.imports {
            if import.path.first() == Some(&"crate") {
                let d = &model.defs[import.def];
                import.root = self.crate_root(self.id(&loaded.files, d.file), d.node.range())
            }
        }
        // The compiler adds this import to each crate. A written `#[prelude_import]` replaces it.
        if model.preludes.is_empty()
            && let Some(name) = model.library
            && let Some(library) = self.links.root(name)
        {
            let edition = match self.input.edition {
                Edition::E2015 => "rust_2015",
                Edition::E2018 => "rust_2018",
                Edition::E2021 => "rust_2021",
                Edition::E2024 => "rust_2024",
            };
            model.preludes.insert(model.imports.len());
            model.imports.push(Import {
                textual: None,
                root: Some(library.unit),
                scope: 0,
                def: 0,
                path: vec!["crate", "prelude", edition],
                global: false,
                name: None,
                binding: name,
                anon: 0,
                types: false,
                nominal: Visibility::Restricted(0),
                target: collect::Target::Unknown,
                resolved: false,
            });
        }
    }

    fn crate_root(&self, id: usize, range: Range<usize>) -> Option<usize> {
        let stream = self.stream(id)?;
        let tokens = &stream.pieces[stream.buffer.indices(range)];
        tokens
            .iter()
            .find(|p| p.text() == "crate")?
            .crate_root()
            .filter(|&slot| slot != self.links.slot)
    }

    fn interface(&self) -> Interface {
        let loaded = self.loaded(false);
        let model = loaded.model(&self.input, true, Some(self));
        let mut symbols = Vec::with_capacity(model.defs.len());
        for def in &model.defs {
            symbols.push(Symbol {
                module: model.scopes[def.module].def,
                file: def.file,
                range: def.node.range(),
                source: self.span(self.id(&loaded.files, def.file), def.node),
                rules: None,
            });
        }
        let mut names = BTreeMap::new();
        for scope in &model.scopes {
            if scope.space == collect::Space::Block {
                continue;
            }
            let mut entries = BTreeMap::new();
            for (key, &decl) in &scope.names {
                if key.anon != 0 {
                    continue;
                }
                let restricted_to = match model.decl_vis(decl) {
                    Visibility::Public => None,
                    Visibility::Restricted(module) => Some(model.scopes[module].def),
                };
                let target = match model.end(decl) {
                    // A re-exported `extern crate` item names the root of that crate.
                    Some(Decl::Def(def))
                        if model.defs[def].kind == DefKind::ExternCrate
                            && let collect::Target::Linked(root) = model.follow(decl) =>
                    {
                        Ok(root)
                    }
                    Some(Decl::Def(def)) => {
                        let item = &model.defs[def];
                        if matches!(item.kind, DefKind::Macro(_))
                            && !model.builtins.contains_key(&def)
                            && symbols[def].rules.is_none()
                        {
                            // A definition that a person has not finished has no rules. Each call of it is a gap.
                            symbols[def].rules = self.rule_tokens(self.id(&loaded.files, item.file), item).ok();
                        }
                        Ok(Address { unit: self.slot(), def })
                    }
                    Some(Decl::Linked(target)) => Ok(target),
                    _ if restricted_to.is_some() => Err(Error::Private(key.name.into())),
                    _ => continue,
                };
                entries.insert(
                    (key.ns, key.name.into()),
                    target.map(|target| Entry { target, restricted_to }),
                );
            }
            names.insert(scope.def, entries);
        }
        for import in &model.imports {
            if import.nominal == Visibility::Public
                && let Some(issue) = model.import_issue(import)
                && let Some(entries) = names.get_mut(&model.scopes[import.scope].def)
            {
                for ns in [Ns::Type, Ns::Value, Ns::Macro] {
                    entries
                        .entry((ns, import.binding.into()))
                        .or_insert_with(|| Err(issue.clone()));
                }
            }
        }
        let builtins = model.builtins.iter().map(|(&index, &name)| {
            let edition = model.panic_edition(index, symbols[index].source.edition);
            (index, (name.to_owned(), edition))
        });
        let builtins = builtins.collect();
        let missing = model.unavailable;
        let paths = self.files.iter().map(|(path, file)| (file.id, path.clone())).collect();
        Interface {
            symbols,
            builtins,
            paths,
            names,
            missing,
        }
    }
}
