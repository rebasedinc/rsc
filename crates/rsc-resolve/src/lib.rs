//! Module facts of one crate: the module tree, imports with globs and re-exports, and the written and effective
//! visibility of each item. The levels follow rustc. This crate reads syntax only and starts no compiler.
//!
//! The host supplies the root file, a file loader, the edition, the external crate names and the active `cfg` set.
//! [`Crate::read`] loads each module file once, resolves the imports to a fixed point and computes the levels.
//! An unexpanded macro can add items and imports. [`Item::largest`] bounds what its output can reach.

mod collect;
mod levels;
mod resolve;

use std::collections::BTreeMap;
use std::fmt;

use rsc_syntax::{Edition, SyntaxNode, SyntaxTree, parse};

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
    /// The names of the external crates as the code writes them. `std`, `core` and `alloc` always count.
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

/// The facts of one item, foreign item or inherent associated item. rustc's `unreachable_pub` reads these items.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Item {
    /// The nearest module that holds the item.
    pub module: usize,
    /// The written visibility. An item without one is restricted to its module.
    pub nominal: Visibility,
    /// The effective visibility from the source of the crate. `None` when no module or interface raises it.
    /// An implementation whose self type the crate does not define in its source counts as public.
    pub effective: Option<Effective>,
    /// The effective visibility when each name in an unexpanded macro is re-exported from the crate root.
    pub largest: Option<Effective>,
    /// The item belongs to an inherent implementation.
    pub associated: bool,
}

/// The module facts of one crate.
#[derive(Debug)]
pub struct Crate<'s> {
    files: Vec<(String, SyntaxTree<'s>)>,
    parents: Vec<Option<usize>>,
    items: BTreeMap<(usize, usize), Item>,
    partial: Option<&'static str>,
}

impl<'s> Crate<'s> {
    /// Read the crate whose root file is `root`. `load` returns the source of a path, or `None` for no file.
    /// A path is relative to the base of the loader and uses `/` between components.
    pub fn read(root: &str, input: &Input<'_>, load: &mut dyn FnMut(&str) -> Option<&'s [u8]>) -> Self {
        let mut files: Vec<(String, SyntaxTree<'s>)> = Vec::new();
        let mut links = BTreeMap::new();
        let mut partial = None;
        let mut queue = Vec::new();
        if let Some(source) = load(root) {
            files.push((root.to_owned(), parse(source, input.edition)));
            let dir = directory(root).to_owned();
            queue.push((0, dir.clone(), dir));
        } else {
            partial = Some("module file");
        }
        // Each queued file is new, so the queue holds at most `FILES` entries.
        while let Some((file, own, base)) = queue.pop() {
            let (_, tree) = &files[file];
            if tree.diagnostics().iter().any(|d| d.rejects_parse()) {
                partial = Some("syntax");
            }
            let mut found = Vec::new();
            collect::declarations(tree.root(), input.cfg, [&own, &base], false, &mut found, &mut partial);
            for (start, candidates, attribute) in found {
                let Some((path, source)) = candidates.iter().find_map(|p| Some((p, load(p)?))) else {
                    partial = Some("module file");
                    continue;
                };
                if files.len() >= FILES {
                    partial = Some("module file");
                    break;
                }
                let dir = directory(path).to_owned();
                let children = match path.strip_suffix(".rs") {
                    Some(stem) if !attribute && !path.ends_with("/mod.rs") && path != "mod.rs" => stem.to_owned(),
                    _ => dir.clone(),
                };
                links.insert((file, start), files.len());
                queue.push((files.len(), dir, children));
                files.push((path.clone(), parse(source, input.edition)));
            }
        }
        let (parents, items, incomplete) = {
            let mut model = collect::collect(&files, &links, input);
            model.resolve_imports();
            let (lower, done) = levels::compute(&model, false);
            let (upper, bounded) = levels::compute(&model, true);
            if !done || !bounded {
                model.partial.get_or_insert("visibility fixed point");
            }
            let parents = (0..model.scopes.len()).map(|s| model.parent_module(s)).collect();
            let items = model
                .defs
                .iter()
                .enumerate()
                .filter(|(_, def)| def.checked)
                .map(|(d, def)| {
                    let item = Item {
                        module: def.module,
                        nominal: def.nominal,
                        effective: lower.get(&d).copied().map(Effective::new),
                        largest: upper.get(&d).copied().map(Effective::new),
                        associated: def.owner.is_some(),
                    };
                    ((def.file, def.node.range().start), item)
                })
                .collect();
            (parents, items, model.partial)
        };
        Self {
            files,
            parents,
            items,
            partial: partial.or(incomplete),
        }
    }

    /// Each file of the crate with its path. Index 0 is the crate root.
    pub fn files(&self) -> impl Iterator<Item = (&str, &SyntaxTree<'s>)> {
        self.files.iter().map(|(path, tree)| (path.as_str(), tree))
    }

    /// The facts of an item node in the file with this index. Inactive items and other nodes have none.
    pub fn item(&self, file: usize, node: SyntaxNode<'_>) -> Option<Item> {
        self.items.get(&(file, node.range().start)).copied()
    }

    /// The parent of a module. The crate root has none.
    pub fn parent(&self, module: usize) -> Option<usize> {
        self.parents.get(module).copied().flatten()
    }

    /// The reason that the facts are partial. A partial result proves reachability only.
    pub fn partial(&self) -> Option<&'static str> {
        self.partial
    }
}

/// The directory of a path, or the empty path.
fn directory(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Join a directory and a relative path.
fn join(dir: &str, path: &str) -> String {
    if dir.is_empty() {
        path.to_owned()
    } else {
        format!("{dir}/{path}")
    }
}
