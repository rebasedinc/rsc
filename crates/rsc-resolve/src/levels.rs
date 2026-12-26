//! Effective visibility in the two passes of rustc. The resolver pass follows modules and import chains.
//! The privacy pass follows the types of each reachable interface through a queue.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use crate::Visibility;
use crate::collect::{DEPTH, Decl, DefKind, Model, direct, tokens};

/// The levels direct, re-exported and reachable, in this order.
pub(crate) type Levels = [Visibility; 3];

/// The levels of each definition that a module or an interface raises.
pub(crate) type Table = Vec<Option<Levels>>;

const DIRECT: usize = 0;
const REEXPORTED: usize = 1;
const REACHABLE: usize = 2;

/// The source of the visibility that a binding inherits.
#[derive(Clone, Copy)]
enum Parent<'t> {
    Def(usize),
    Import(Decl<'t>),
    /// The output of an unexpanded macro, re-exported from the crate root.
    Seed,
}

impl Parent<'_> {
    fn level(self) -> usize {
        match self {
            Parent::Def(_) => DIRECT,
            Parent::Import(_) | Parent::Seed => REEXPORTED,
        }
    }
}

/// The types and traits that each definition names. They depend on no level, so both computations read them.
struct Interfaces<'m, 't> {
    model: &'m Model<'t>,
    reached: Vec<OnceCell<Vec<usize>>>,
    /// The shallow heads of each implementation. `None` when a head names no definition that the source shows.
    heads: BTreeMap<usize, Option<Vec<usize>>>,
    /// The implementations of each type or trait at such a head.
    impls: BTreeMap<usize, Vec<usize>>,
}

struct Pass<'m, 't> {
    model: &'m Model<'t>,
    interfaces: &'m Interfaces<'m, 't>,
    defs: Table,
    imports: BTreeMap<Decl<'t>, Levels>,
    /// The private visibility in the module that the resolver pass walks.
    private: Visibility,
    changed: bool,
    queue: Vec<usize>,
    queued: Vec<bool>,
    seeded: bool,
}

/// Raise each level at or below `level` to the inherited level, limited to `max`. Return whether one rose.
fn raise(model: &Model<'_>, current: &mut Levels, max: Option<Visibility>, inherited: Levels, level: usize) -> bool {
    let mut changed = false;
    for (now, from) in current.iter_mut().zip(inherited).skip(level) {
        let value = match max {
            Some(max) if model.greater(from, max) => max,
            _ => from,
        };
        if model.greater(value, *now) {
            *now = value;
            changed = true;
        }
    }
    changed
}

/// Compute the levels of each definition from the source, and the levels when each name in an unexpanded macro counts as
/// re-exported from the crate root and each unresolved `use` item counts as public. Return whether both queues finished.
pub(crate) fn compute(model: &Model<'_>) -> (Table, Table, bool) {
    // Without a root file the crate has no module and no level.
    if model.scopes.is_empty() {
        return (Table::new(), Table::new(), true);
    }
    let interfaces = Interfaces::new(model);
    let named = model.scopes.iter().flat_map(|scope| &scope.names);
    // A definition without its binding is the input of a macro rewrite. Its output can be re-exported.
    let seeds: Vec<Decl<'_>> = named
        .filter(|(key, _)| model.seeds.contains(key.name))
        .map(|(_, decl)| *decl)
        .chain(model.lost.iter().map(|&d| Decl::Def(d)))
        .collect();
    let (lower, done) = Pass::run(&interfaces, None);
    if seeds.is_empty() && model.imports.iter().all(|i| i.resolved) && interfaces.heads.values().all(Option::is_some) {
        return (lower.clone(), lower, done);
    }
    let (upper, bounded) = Pass::run(&interfaces, Some(&seeds));
    (lower, upper, done && bounded)
}

impl<'m, 't> Pass<'m, 't> {
    /// One computation. The seeds make it the upper bound.
    fn run(interfaces: &'m Interfaces<'m, 't>, seeds: Option<&[Decl<'t>]>) -> (Table, bool) {
        let model = interfaces.model;
        let mut pass = Self {
            model,
            interfaces,
            defs: vec![None; model.defs.len()],
            imports: BTreeMap::new(),
            private: Visibility::Restricted(0),
            changed: true,
            queue: Vec::new(),
            queued: vec![false; model.defs.len()],
            seeded: seeds.is_some(),
        };
        pass.defs[0] = Some([Visibility::Public; 3]);
        pass.bindings(0);
        for decl in seeds.unwrap_or_default() {
            pass.chain(*decl, Parent::Seed);
        }
        // Each round that changes a level raises one of finitely many levels.
        for _ in 0..DEPTH {
            if !pass.changed {
                break;
            }
            pass.changed = false;
            pass.walk(0, 0);
        }
        // A `use` item has the largest levels of its imports.
        for (decl, levels) in std::mem::take(&mut pass.imports) {
            if let Decl::Single(i, _) | Decl::Glob(i, _) = decl {
                pass.widen(model.imports[i].def, levels);
            }
        }
        if pass.seeded {
            for import in model.imports.iter().filter(|i| !i.resolved) {
                pass.widen(import.def, [Visibility::Public; 3]);
            }
        }
        // Each item without an owner. Fields, variants and members follow their owner.
        for (d, def) in model.defs.iter().enumerate() {
            if def.owner.is_none() {
                pass.check(d);
            }
        }
        let limit = model.defs.len().saturating_mul(16).saturating_add(64);
        let mut steps = 0;
        while let Some(d) = pass.queue.pop() {
            pass.queued[d] = false;
            pass.check(d);
            steps += 1;
            if steps > limit {
                return (pass.defs, false);
            }
        }
        (pass.defs, true)
    }

    fn private_def(&self, d: usize) -> Visibility {
        Visibility::Restricted(self.model.defs[d].module)
    }

    fn private_decl(&self, decl: Decl<'t>) -> Visibility {
        Visibility::Restricted(self.model.normal(self.model.holder(decl)))
    }

    fn parent_vis(&self, parent: Parent<'t>) -> Visibility {
        match parent {
            Parent::Def(d) => self.model.defs[d].nominal,
            Parent::Import(decl) => self.model.decl_vis(decl),
            Parent::Seed => Visibility::Public,
        }
    }

    /// The levels of a parent. A parent without levels caches its private visibility.
    fn parent_levels(&mut self, parent: Parent<'t>) -> Levels {
        match parent {
            Parent::Def(d) => {
                let private = self.private_def(d);
                *self.defs[d].get_or_insert([private; 3])
            }
            Parent::Import(decl) => {
                let private = self.private_decl(decl);
                *self.imports.entry(decl).or_insert([private; 3])
            }
            Parent::Seed => [Visibility::Public; 3],
        }
    }

    /// The levels of the bindings in a module, an enum or a trait, with their whole import chains.
    fn bindings(&mut self, scope: usize) {
        let model = self.model;
        let owner = model.scopes[scope].def;
        for decl in model.scopes[scope].names.values() {
            self.chain(*decl, Parent::Def(owner));
        }
    }

    /// Give each import of a chain the level of its parent and the definition at its end the re-exported level.
    fn chain(&mut self, mut decl: Decl<'t>, mut parent: Parent<'t>) {
        for _ in 0..DEPTH {
            let private = match parent {
                Parent::Def(_) => self.private,
                Parent::Import(_) | Parent::Seed => self.private_decl(decl),
            };
            let nominal = self.model.decl_vis(decl);
            // A binding or a parent at its private visibility cannot raise a level.
            if nominal != private && self.parent_vis(parent) != private {
                let inherited = self.parent_levels(parent);
                let current = match decl {
                    Decl::Def(d) => self.defs[d].get_or_insert([private; 3]),
                    Decl::Single(..) | Decl::Glob(..) => self.imports.entry(decl).or_insert([private; 3]),
                    Decl::Linked(_) | Decl::Foreign => return,
                };
                self.changed |= raise(self.model, current, Some(nominal), inherited, parent.level());
            }
            match decl {
                Decl::Single(..) | Decl::Glob(..) => match self.model.source(decl) {
                    Some(next) => {
                        parent = Parent::Import(decl);
                        decl = next;
                    }
                    None => return,
                },
                Decl::Def(_) | Decl::Linked(_) | Decl::Foreign => return,
            }
        }
    }

    /// The resolver pass over the items of one module and its child modules.
    fn walk(&mut self, module: usize, depth: usize) {
        let model = self.model;
        if depth > DEPTH {
            return;
        }
        for &d in &model.scopes[module].items {
            match model.defs[d].kind {
                DefKind::Mod(inner) => {
                    let outer = std::mem::replace(&mut self.private, Visibility::Restricted(inner));
                    self.bindings(inner);
                    self.walk(inner, depth + 1);
                    self.private = outer;
                }
                DefKind::Enum(inner) => {
                    self.bindings(inner);
                    for &v in &model.defs[d].children {
                        for &f in &model.defs[v].children {
                            self.field(f, v);
                        }
                    }
                }
                DefKind::Struct | DefKind::Union => {
                    for &f in &model.defs[d].children {
                        self.field(f, d);
                    }
                }
                DefKind::Trait(inner) => self.bindings(inner),
                _ => {}
            }
        }
    }

    fn field(&mut self, f: usize, owner: usize) {
        let (nominal, private, parent) = (self.model.defs[f].nominal, self.private, Parent::Def(owner));
        if nominal != private && self.parent_vis(parent) != private {
            let inherited = self.parent_levels(parent);
            let current = self.defs[f].get_or_insert([private; 3]);
            self.changed |= raise(self.model, current, Some(nominal), inherited, DIRECT);
        }
    }

    /// Raise each level of a definition to at least these levels.
    fn widen(&mut self, d: usize, levels: Levels) {
        let model = self.model;
        let current = self.defs[d].get_or_insert(levels);
        for (now, value) in current.iter_mut().zip(levels) {
            if model.greater(value, *now) {
                *now = value;
            }
        }
    }

    /// Raise a definition from inherited levels. The private visibility of its module raises nothing.
    fn update(&mut self, d: usize, inherited: Levels, max: Option<Visibility>, level: usize) -> bool {
        let private = self.private_def(d);
        if max == Some(private) {
            return false;
        }
        let current = self.defs[d].get_or_insert([private; 3]);
        raise(self.model, current, max, inherited, level)
    }

    fn enqueue(&mut self, d: usize) {
        let model = self.model;
        let targets = match model.defs[d].kind {
            DefKind::Struct | DefKind::Enum(_) | DefKind::Union | DefKind::Trait(_) | DefKind::ForeignTy => {
                let mut all = vec![d];
                all.extend(self.interfaces.impls.get(&d).into_iter().flatten());
                all
            }
            DefKind::Fn | DefKind::Alias => vec![d],
            DefKind::AssocFn | DefKind::AssocConst | DefKind::AssocTy => model.defs[d].owner.into_iter().collect(),
            _ => Vec::new(),
        };
        for t in targets {
            if !std::mem::replace(&mut self.queued[t], true) {
                self.queue.push(t);
            }
        }
    }

    /// The privacy pass for one item: its interface and the levels of its fields, variants and members.
    fn check(&mut self, d: usize) {
        let model = self.model;
        let def = &model.defs[d];
        let levels = self.defs[d];
        match def.kind {
            DefKind::Fn | DefKind::Const | DefKind::Static | DefKind::Alias | DefKind::ForeignTy => {
                if let Some(levels) = levels {
                    self.reach(d, levels);
                }
            }
            DefKind::Trait(_) => {
                if let Some(levels) = levels {
                    self.reach(d, levels);
                    for &a in &def.children {
                        self.update(a, levels, Some(model.defs[a].nominal), REACHABLE);
                        self.reach(a, levels);
                    }
                }
            }
            DefKind::Impl(of_trait) => {
                // A self type or trait that a macro defines can have any levels. The upper bound takes public ones.
                let levels = match self.implementation(d) {
                    Some(levels) => levels,
                    None if self.seeded => [Visibility::Public; 3],
                    None => return,
                };
                self.update(d, levels, None, DIRECT);
                self.reach(d, levels);
                for &a in &def.children {
                    let max = (!of_trait).then_some(model.defs[a].nominal);
                    self.update(a, levels, max, DIRECT);
                    if let Some(own) = self.defs[a] {
                        self.reach(a, own);
                    }
                }
            }
            DefKind::Enum(_) => {
                if let Some(levels) = levels {
                    self.reach(d, levels);
                }
                for &v in &def.children {
                    if let Some(levels) = levels {
                        self.update(v, levels, Some(model.defs[v].nominal), REACHABLE);
                    }
                    if let Some(variant) = self.defs[v] {
                        for &f in &model.defs[v].children {
                            self.update(f, variant, Some(model.defs[f].nominal), REACHABLE);
                            self.reach(f, variant);
                        }
                        // A reachable variant makes its enum reachable.
                        if self.update(d, variant, Some(def.nominal), REACHABLE) {
                            self.enqueue(d);
                        }
                    }
                }
            }
            DefKind::Struct | DefKind::Union => {
                if let Some(levels) = levels {
                    self.reach(d, levels);
                    for &f in &def.children {
                        self.update(f, levels, Some(model.defs[f].nominal), REACHABLE);
                        if let Some(field) = self.defs[f] {
                            self.reach(f, field);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Raise each type and trait in the interface of a definition to the reachable level.
    fn reach(&mut self, d: usize, levels: Levels) {
        let interfaces = self.interfaces;
        for &r in interfaces.reached[d].get_or_init(|| interfaces.interface(d)) {
            if self.update(r, levels, Some(self.model.defs[r].nominal), REACHABLE) {
                self.enqueue(r);
            }
        }
    }

    /// The levels of an implementation: the lowest levels of the heads of its self type and its trait.
    fn implementation(&self, d: usize) -> Option<Levels> {
        let model = self.model;
        let mut lowest = [Visibility::Public; 3];
        for &head in self.interfaces.heads.get(&d)?.as_ref()? {
            let mut levels = self.defs[head].unwrap_or_else(|| [self.private_def(head); 3]);
            for (level, low) in levels.iter_mut().zip(lowest) {
                if model.greater(*level, low) {
                    *level = low;
                }
            }
            lowest = levels;
        }
        Some(lowest)
    }
}

impl<'m, 't> Interfaces<'m, 't> {
    fn new(model: &'m Model<'t>) -> Self {
        let mut found = Self {
            model,
            reached: model.defs.iter().map(|_| OnceCell::new()).collect(),
            heads: BTreeMap::new(),
            impls: BTreeMap::new(),
        };
        for (d, def) in model.defs.iter().enumerate() {
            if matches!(def.kind, DefKind::Impl(_)) {
                let heads = found.heads(d);
                for head in heads.iter().flatten() {
                    found.impls.entry(*head).or_default().push(d);
                }
                found.heads.insert(d, heads);
            }
        }
        found
    }

    /// The types and traits in the interface of a definition.
    fn interface(&self, d: usize) -> Vec<usize> {
        let model = self.model;
        let def = &model.defs[d];
        let mut found = Vec::new();
        // A constant or a field ends its interface at `=`. A function body, a field list and members are not in it.
        let bounded = matches!(
            def.kind,
            DefKind::Const | DefKind::Static | DefKind::AssocConst | DefKind::Field
        );
        for element in def.node.children() {
            match element {
                Element::Token(_, range)
                    if bounded && def.node.source().get(range.clone()).is_some_and(|t| t == b"=") =>
                {
                    break;
                }
                Element::Node(node) if interface(node.kind()) => self.walk_type(node, d, &mut found, 0),
                _ => {}
            }
        }
        // The type of an associated function includes the self type of its implementation.
        if def.kind == DefKind::AssocFn
            && let Some(owner) = def.owner
            && matches!(model.defs[owner].kind, DefKind::Impl(_))
            && let Some(ty) = self_type(model, owner)
        {
            self.walk_type(ty, owner, &mut found, 0);
        }
        found
    }

    /// A generic parameter of a definition or of an item that holds it.
    fn param(&self, mut d: usize, name: &str) -> bool {
        for _ in 0..DEPTH {
            let def = &self.model.defs[d];
            if def.params.contains(&name) {
                return true;
            }
            match def.owner {
                Some(owner) => d = owner,
                None => return false,
            }
        }
        false
    }

    /// Collect the types and traits that a type node names. `d` gives the scope and the generic parameters.
    fn walk_type(&self, node: SyntaxNode<'t>, d: usize, found: &mut Vec<usize>, depth: usize) {
        if depth > DEPTH {
            return;
        }
        match node.kind() {
            N::Path => self.path(node, d, found, depth),
            // An array length is an expression.
            N::Type if node.text().first() == Some(&b'[') => {
                if let Some(element) = node.child_nodes().find(|c| c.kind() == N::Type) {
                    self.walk_type(element, d, found, depth + 1);
                }
            }
            N::Parameter => {
                for c in node.child_nodes().filter(|c| c.kind() == N::Type) {
                    self.walk_type(c, d, found, depth + 1);
                }
            }
            N::Type | N::Generics | N::Where => {
                for c in node.child_nodes().filter(|c| interface(c.kind())) {
                    self.walk_type(c, d, found, depth + 1);
                }
            }
            _ => {}
        }
    }

    fn path(&self, node: SyntaxNode<'t>, d: usize, found: &mut Vec<usize>, depth: usize) {
        let model = self.model;
        let words = direct(node);
        let qualified = words.first().is_some_and(|t| t.0 == "<");
        let global = words.first().is_some_and(|t| t.0 == ":");
        let segments: Vec<&'t str> = words
            .iter()
            .filter(|(_, k)| matches!(k, Kind::Ident | Kind::RawIdent | Kind::Keyword))
            .map(|t| t.0)
            .collect();
        let resolved = match segments.first() {
            _ if qualified => None,
            None | Some(&"Self") => None,
            Some(first) if self.param(d, first) => None,
            Some(_) => model.type_def(model.defs[d].at, &segments, global),
        };
        let args = || {
            node.child_nodes()
                .filter(|c| c.kind() == N::Generics)
                .flat_map(arguments)
        };
        match resolved.map(|r| (r, model.defs[r].kind)) {
            Some((alias, DefKind::Alias)) => return self.alias(alias, args().collect(), d, found, depth),
            Some((r, DefKind::Struct | DefKind::Enum(_) | DefKind::Union | DefKind::Trait(_) | DefKind::ForeignTy)) => {
                found.push(r);
            }
            _ => {}
        }
        for c in node.child_nodes() {
            match c.kind() {
                N::Generics => {
                    for a in arguments(c) {
                        self.walk_type(a, d, found, depth + 1);
                    }
                }
                N::Type | N::Path => self.walk_type(c, d, found, depth + 1),
                _ => {}
            }
        }
    }

    /// Expand a type alias: its target in its own scope, and each argument for a parameter that the target uses.
    fn alias(&self, alias: usize, arguments: Vec<SyntaxNode<'t>>, d: usize, found: &mut Vec<usize>, depth: usize) {
        let def = &self.model.defs[alias];
        let Some(target) = def.node.child_nodes().find(|c| c.kind() == N::Type) else {
            return;
        };
        self.walk_type(target, alias, found, depth + 1);
        let used: BTreeSet<&str> = tokens(target).into_iter().map(|t| t.0).collect();
        for (param, argument) in def.params.iter().zip(arguments) {
            if used.contains(param) {
                self.walk_type(argument, d, found, depth + 1);
            }
        }
    }

    /// The heads of an implementation: the type or traits of its self type and its trait.
    fn heads(&self, d: usize) -> Option<Vec<usize>> {
        let model = self.model;
        let def = &model.defs[d];
        let mut heads = Vec::new();
        let types: Vec<SyntaxNode<'t>> = def.node.child_nodes().filter(|c| c.kind() == N::Type).collect();
        if def.kind == DefKind::Impl(true)
            && let Some(path) = types
                .first()
                .and_then(|t| t.child_nodes().find(|c| c.kind() == N::Path))
        {
            heads.extend(
                self.head(path, d)
                    .ok()?
                    .filter(|h| matches!(model.defs[*h].kind, DefKind::Trait(_))),
            );
        }
        if let Some(ty) = self_type(model, d) {
            self.shallow(ty, d, &mut heads, 0).ok()?;
        }
        Some(heads)
    }

    /// The definition at the head of a path, without its arguments. `Err` when the path names nothing that the
    /// source shows.
    fn head(&self, path: SyntaxNode<'t>, d: usize) -> Result<Option<usize>, ()> {
        let words = direct(path);
        if words.first().is_some_and(|t| t.0 == "<") {
            return Ok(None);
        }
        let global = words.first().is_some_and(|t| t.0 == ":");
        let segments: Vec<&'t str> = words
            .iter()
            .filter(|(_, k)| matches!(k, Kind::Ident | Kind::RawIdent | Kind::Keyword))
            .map(|t| t.0)
            .collect();
        let at = self.model.defs[d].at;
        match segments.first() {
            None | Some(&"Self") => Ok(None),
            Some(first) if self.param(d, first) => Ok(None),
            Some(_) => match self.model.type_def(at, &segments, global) {
                Some(h) => Ok(Some(h)),
                None if self.model.unresolved(at, &segments, global) => Err(()),
                None => Ok(None),
            },
        }
    }

    /// The heads of a type: a local type, each local trait of a trait object, or the head of an alias target.
    fn shallow(&self, ty: SyntaxNode<'t>, d: usize, heads: &mut Vec<usize>, depth: usize) -> Result<(), ()> {
        let model = self.model;
        let words = direct(ty);
        let paths: Vec<SyntaxNode<'t>> = ty.child_nodes().filter(|c| c.kind() == N::Path).collect();
        let object = words.first().is_some_and(|t| t.0 == "dyn");
        // Parentheses around a type do not change its head. A tuple has a comma.
        let inner = ty.child_nodes().find(|c| c.kind() == N::Type);
        if let Some(inner) = inner.filter(|_| depth <= DEPTH && words.iter().map(|t| t.0).eq(["(", ")"])) {
            return self.shallow(inner, d, heads, depth + 1);
        }
        if depth > DEPTH || !(object || (words.is_empty() && paths.len() == 1)) {
            return Ok(());
        }
        for path in paths {
            match self.head(path, d)? {
                Some(alias) if model.defs[alias].kind == DefKind::Alias => {
                    if let Some(target) = model.defs[alias].node.child_nodes().find(|c| c.kind() == N::Type) {
                        self.shallow(target, alias, heads, depth + 1)?;
                    }
                }
                Some(h)
                    if matches!(
                        model.defs[h].kind,
                        DefKind::Struct | DefKind::Enum(_) | DefKind::Union | DefKind::Trait(_) | DefKind::ForeignTy
                    ) =>
                {
                    heads.push(h);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// A child node that can hold a type of an interface.
fn interface(kind: N) -> bool {
    matches!(kind, N::Type | N::Path | N::Generics | N::Where | N::Parameter)
}

/// The type arguments of a generic argument list. A name before `=` or `:` is an associated item.
fn arguments(generics: SyntaxNode<'_>) -> Vec<SyntaxNode<'_>> {
    let mut found = Vec::new();
    let mut pending = None;
    for element in generics.children() {
        match element {
            Element::Node(node) => {
                found.extend(pending.take());
                if matches!(node.kind(), N::Type | N::Path) {
                    pending = Some(node);
                }
            }
            Element::Token(kind, range)
                if !matches!(kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)) =>
            {
                let text = generics.source().get(range).unwrap_or_default();
                if text == b"=" || text == b":" {
                    pending = None;
                } else {
                    found.extend(pending.take());
                }
            }
            Element::Token(..) => {}
        }
    }
    found.extend(pending);
    found
}

/// The self type of an implementation: its last type before the members.
fn self_type<'t>(model: &Model<'t>, d: usize) -> Option<SyntaxNode<'t>> {
    model.defs[d].node.child_nodes().filter(|c| c.kind() == N::Type).last()
}
