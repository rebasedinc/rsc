//! Imports: the imports of a group, the order of their names and the rows of their lists.

use crate::comments::digest;
use crate::lists::{Format, Item, Tactic, Wish, ends_in_line_comment};
use crate::shape::Shape;
use crate::text::{P, Text};
use crate::{Engine, GroupImports, ImportsGranularity, ImportsLayout, R};
use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use rsc_syntax::Edition;
use rsc_syntax::ast::{Form, GLOBAL, Id, K, PAREN, REST};

/// The most names in a path that can join another one. The syntax tree has the same limit for lists in lists.
const LONGEST_PATH: usize = 64;

/// The bytes in the paths of the largest group whose imports can join.
const LARGEST_GROUP: usize = 1 << 22;

/// A name in an import with its new name.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
struct Name<'a> {
    text: &'a str,
    alias: Option<&'a str>,
    /// The name has the leading `::` of the path.
    global: bool,
}

#[derive(Clone, PartialEq)]
enum Seg<'a> {
    Name(Name<'a>),
    Glob,
    List(Vec<Tree<'a>>),
    /// A list with only comments between these places.
    Note(u32, u32),
}

/// One import, or one item in the list of an import.
#[derive(Clone, PartialEq)]
pub(crate) struct Tree<'a> {
    path: Vec<Seg<'a>>,
    /// The comments around the item in its list.
    item: Option<Item>,
}

/// An import in the layout of a group.
#[derive(Clone)]
pub(crate) struct Use<'a> {
    /// The first source import that it holds. It has the same attributes and visibility.
    pub(crate) id: Id,
    pub(crate) tree: Tree<'a>,
    /// The comments around it.
    pub(crate) item: Item,
    /// The number of its group. A blank row stands between two groups.
    pub(crate) group: u8,
    /// It holds a name of the last source import.
    pub(crate) is_last: bool,
}

/// A path of an import without a list. The name of a glob is `*`.
struct Path<'a> {
    names: Vec<Name<'a>>,
    /// Paths with the same number have the same attributes and visibility.
    head: usize,
    /// The number of the source import.
    source: usize,
    /// The number of the path in the source.
    place: usize,
}

impl<'a> Path<'a> {
    /// Paths with the same key are one import. One name does not join the paths behind it.
    fn key(&self, granularity: ImportsGranularity) -> (usize, bool, &[Name<'a>]) {
        let count = self.names.len();
        let shared = match granularity {
            ImportsGranularity::Crate => 1,
            ImportsGranularity::Module => count.saturating_sub(1).max(1),
            ImportsGranularity::One => return (self.head, true, &[]),
            ImportsGranularity::Item | ImportsGranularity::Preserve => count,
        };
        (self.head, count > 1, &self.names[..shared])
    }
}

impl Seg<'_> {
    /// `self`, `super`, `crate`, names, `*`, lists.
    fn rank(&self) -> u8 {
        match self {
            Self::Name(n) if n.global => 3,
            Self::Name(n) => match n.text {
                "self" => 0,
                "super" => 1,
                "crate" => 2,
                _ => 3,
            },
            Self::Glob => 4,
            Self::List(_) | Self::Note(..) => 5,
        }
    }

    fn order(&self, other: &Self, alias: bool, new: bool) -> Ordering {
        match (self, other) {
            (Self::Name(a), Self::Name(b)) if self.rank() == other.rank() => {
                let by_name = if self.rank() == 3 {
                    a.order(b, new)
                } else {
                    Ordering::Equal
                };
                by_name.then_with(|| match (a.alias, b.alias) {
                    _ if !alias => Ordering::Equal,
                    (Some(a), Some(b)) if new => version_order(
                        a.trim_start_matches("r#").as_bytes(),
                        b.trim_start_matches("r#").as_bytes(),
                    ),
                    (a, b) => a.cmp(&b),
                })
            }
            (Self::List(a), Self::List(b)) => {
                let by_item = a.iter().zip(b).map(|(a, b)| a.order(b, new)).find(|o| o.is_ne());
                by_item.unwrap_or_else(|| a.len().cmp(&b.len()))
            }
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

impl Name<'_> {
    fn order(&self, other: &Self, new: bool) -> Ordering {
        if self.global || other.global {
            let full = |n: &Self| {
                if n.global {
                    format!("::{}", n.text)
                } else {
                    n.text.to_owned()
                }
            };
            return names_order(&full(self), &full(other), new);
        }
        names_order(self.text, other.text, new)
    }
}

fn names_order(a: &str, b: &str, new: bool) -> Ordering {
    if new {
        return version_order(
            a.trim_start_matches("r#").as_bytes(),
            b.trim_start_matches("r#").as_bytes(),
        );
    }
    let key = |s: &str| {
        (
            s.chars().all(|c| c.is_uppercase() || c == '_' || c.is_numeric()),
            s.starts_with(char::is_uppercase),
        )
    };
    key(a).cmp(&key(b)).then_with(|| a.cmp(b))
}

/// `version_sort`: digits compare as numbers, and `_` comes first.
fn version_order(mut a: &[u8], mut b: &[u8]) -> Ordering {
    let mut zeros = Ordering::Equal;
    while !a.is_empty() && !b.is_empty() {
        let (ka, x, rest_a) = chunk(a);
        let (kb, y, rest_b) = chunk(b);
        let order = if ka == 2 && kb == 2 {
            let digits = |s: &[u8]| s.iter().position(|b| *b != b'0').unwrap_or(s.len());
            let (dx, dy) = (&x[digits(x)..], &y[digits(y)..]);
            if zeros == Ordering::Equal {
                zeros = y.len().cmp(&x.len());
            }
            dx.len().cmp(&dy.len()).then_with(|| dx.cmp(dy))
        } else if ka == 0 || kb == 0 {
            ka.cmp(&kb)
        } else {
            x.cmp(y)
        };
        if order != Ordering::Equal {
            return order;
        }
        a = rest_a;
        b = rest_b;
    }
    a.len().cmp(&b.len()).then(zeros)
}

/// The first run of `_`, letters or digits: its class, its bytes and the rest.
fn chunk(s: &[u8]) -> (u8, &[u8], &[u8]) {
    let class = |b: u8| {
        if b == b'_' {
            0
        } else if b.is_ascii_digit() {
            2
        } else {
            1
        }
    };
    let kind = class(s[0]);
    let end = if kind == 0 {
        1
    } else {
        s.iter().position(|b| class(*b) != kind).unwrap_or(s.len())
    };
    (kind, &s[..end], &s[end..])
}

impl<'a> Tree<'a> {
    fn is_self(&self) -> bool {
        matches!(&self.path[..], [seg @ Seg::Name(_)] if seg.rank() == 0)
    }

    /// `UseTree::cmp`: a difference in new names counts only when nothing else differs.
    pub(crate) fn order(&self, other: &Self, new: bool) -> Ordering {
        for (a, b) in self.path.iter().zip(&other.path) {
            let order = a.order(b, true, new);
            if order.is_ne() && a.order(b, false, new).is_ne() {
                return order;
            }
        }
        self.path.len().cmp(&other.path.len())
    }

    /// `UseTree::normalize`: a list with one name joins its path, and the names of a list are sorted. The second one of two
    /// equal names has no effect.
    fn normalize(mut self, new: bool) -> Self {
        if let Some(Seg::List(list)) = self.path.last_mut() {
            let is_bare = |t: &Self| !t.item.is_some_and(|i| i.has_comment());
            let mut names: Vec<Self> = core::mem::take(list).into_iter().map(|t| t.normalize(new)).collect();
            names.sort_by(|a, b| a.order(b, new));
            names.dedup_by(|b, a| a.path == b.path && is_bare(b));
            if let [one] = &mut names[..]
                && !one.is_self()
                && is_bare(one)
            {
                let path = core::mem::take(&mut one.path);
                self.path.pop();
                self.path.extend(path);
            } else {
                *list = names;
            }
        }
        self
    }

    /// `UseTree::flatten`: the names of each path behind the names in `front`. Nothing when a path has too many names, when
    /// a list is empty, or when no byte is `left`.
    fn flatten(&self, front: &mut Vec<Name<'a>>, paths: &mut Vec<Vec<Name<'a>>>, left: &mut usize) -> Option<()> {
        let count = front.len();
        for seg in &self.path {
            match seg {
                Seg::Name(name) => front.push(*name),
                Seg::Glob => front.push(Name {
                    text: "*",
                    alias: None,
                    global: false,
                }),
                Seg::List(list) => {
                    for tree in list {
                        tree.flatten(front, paths, left)?;
                    }
                    front.truncate(count);
                    return (!list.is_empty()).then_some(());
                }
                Seg::Note(..) => return None,
            }
        }
        let bytes: usize = front.iter().map(|name| name.text.len() + 2).sum();
        *left = left.saturating_sub(bytes);
        if *left == 0 || front.len() > LONGEST_PATH {
            return None;
        }
        paths.push(front.clone());
        front.truncate(count);
        Some(())
    }

    /// The import of these sorted paths, without their first `at` names. Each path has the same ones.
    fn join(paths: &[&Path<'a>], at: usize, new: bool) -> Self {
        let (first, last) = (&paths[0].names, &paths[paths.len() - 1].names);
        let mut end = first.len();
        if paths.len() > 1 {
            end = first.iter().zip(last).take_while(|(a, b)| a == b).count().min(end - 1);
        } else if end > at + 1 && first[end - 1].text == "self" {
            // Rust needs braces around `self` behind another name.
            end -= 1;
        }
        let seg = |name: &Name<'a>| if name.text == "*" { Seg::Glob } else { Seg::Name(*name) };
        let mut path: Vec<Seg<'a>> = first[at..end].iter().map(seg).collect();
        if end < first.len() {
            // A name stays beside the paths behind it, because it can also be a macro or a function.
            let runs = paths.chunk_by(|a, b| a.names.len() > end + 1 && a.names[end] == b.names[end]);
            let place = |run: &[&Path<'a>]| run.iter().map(|path| path.place).min();
            let mut list: Vec<_> = runs.map(|run| (Self::join(run, end, new), place(run))).collect();
            // Two new names of one name keep the order of the source.
            list.sort_by(|a, b| a.0.order(&b.0, new).then_with(|| a.1.cmp(&b.1)));
            path.push(Seg::List(list.into_iter().map(|(tree, _)| tree).collect()));
        }
        Self { path, item: None }
    }

    /// `group_imports` with `StdExternalCrate`: the number of the group.
    fn origin(&self) -> u8 {
        match self.path.first() {
            Some(Seg::Name(name)) if !name.global => match name.text {
                "std" | "core" | "alloc" => 0,
                "self" | "super" | "crate" => 2,
                _ => 1,
            },
            _ => 1,
        }
    }
}

impl<'a> Engine<'a> {
    /// Can an import move? As in rustfmt, only then its names have an order, and it can join another import.
    pub(crate) fn moves_imports(&self) -> bool {
        self.cfg.options.reorder_imports || self.cfg.options.group_imports != GroupImports::Preserve
    }

    /// The imports in the layout of the group `ids`, in their order. `comments` has the comments of each source import.
    pub(crate) fn uses(&mut self, ids: &[Id], comments: &[Item]) -> Vec<Use<'a>> {
        let (options, new) = (self.cfg.options, self.cfg.e24);
        let moves = !self.exact && self.moves_imports();
        let mut uses = Vec::with_capacity(ids.len());
        for (i, (id, item)) in ids.iter().zip(comments).enumerate() {
            let tree = self.read_use(self.ast.item_of(*id).value, None);
            uses.push(Use {
                id: *id,
                tree: if moves { tree.normalize(new) } else { tree },
                item: *item,
                group: 0,
                is_last: i + 1 == ids.len(),
            });
        }
        if !moves {
            return uses;
        }
        if options.imports_granularity != ImportsGranularity::Preserve
            && let Some(joined) = self.join(&uses, options.imports_granularity)
        {
            uses = joined;
        }
        if options.group_imports == GroupImports::StdExternalCrate {
            for u in &mut uses {
                u.group = u.tree.origin();
            }
        }
        uses.sort_by(|a, b| {
            a.group.cmp(&b.group).then_with(|| {
                if options.reorder_imports {
                    a.tree.order(&b.tree, new)
                } else {
                    Ordering::Equal
                }
            })
        });
        uses
    }

    /// `normalize_use_trees_with_granularity`. Nothing when the group is too large.
    ///
    /// Rustfmt adds one path after the other, so its result can depend on their order. Here the sorted paths give it.
    /// Rustfmt also loses three kinds of imports that stay here: the same path with another visibility or attribute
    /// (`Item`), a second new name of a crate (`One`), and a macro or a function with the name of a module (`One`).
    fn join(&mut self, uses: &[Use<'a>], granularity: ImportsGranularity) -> Option<Vec<Use<'a>>> {
        let mut heads = BTreeMap::new();
        let mut paths = Vec::new();
        // Each import and the place of its first path: the number of the source import and the number of the path.
        let mut found = Vec::new();
        let mut left = LARGEST_GROUP;
        for (source, u) in uses.iter().enumerate() {
            let it = *self.ast.item_of(u.id);
            let (lo, start, hi) = (self.ast.lo(u.id), self.ast.get(u.id).lo, self.ast.get(it.value).hi);
            let mut all = Vec::new();
            if u.item.has_comment()
                || self.ast.has_plain_comment(lo, hi)
                || self.ast.has_outer_attr(u.id) && granularity != ImportsGranularity::Item
                || u.tree.flatten(&mut Vec::new(), &mut all, &mut left).is_none()
            {
                found.push(((source, 0), u.clone()));
                continue;
            }
            let vis = self.vis(it.vis);
            let head = (self.ast.text(lo, start), self.buf.get(vis).to_vec());
            let next = heads.len();
            let head = *heads.entry(head).or_insert(next);
            for names in all {
                let place = paths.len();
                paths.push(Path {
                    names,
                    head,
                    source,
                    place,
                });
            }
        }
        if left == 0 {
            return None;
        }
        self.join_crates(&mut paths, granularity);
        paths.sort_by(|a, b| {
            let order = a.key(granularity).cmp(&b.key(granularity));
            order.then_with(|| a.names.cmp(&b.names))
        });
        for run in paths.chunk_by(|a, b| a.key(granularity) == b.key(granularity)) {
            let Some(first) = run.iter().min_by_key(|path| path.place) else {
                continue;
            };
            let mut all: Vec<_> = run.iter().collect();
            all.dedup_by(|a, b| a.names == b.names);
            let u = Use {
                id: uses[first.source].id,
                tree: Tree::join(&all, 0, self.cfg.e24),
                item: Item::new(None),
                group: 0,
                is_last: run.iter().any(|path| path.source + 1 == uses.len()),
            };
            found.push(((first.source, first.place), u));
        }
        found.sort_by_key(|(place, _)| *place);
        Some(found.into_iter().map(|(_, u)| u).collect())
    }

    /// Let `use a;` join `use a::b;` as `a::{self, b}`. Since Rust 2018, `a` is a crate, or a macro that the file defines.
    fn join_crates(&mut self, paths: &mut [Path<'a>], granularity: ImportsGranularity) {
        if self.edition < Edition::E2018 || granularity == ImportsGranularity::Item {
            return;
        }
        let behind = paths.iter().filter(|path| path.names.len() > 1);
        let crates: BTreeSet<_> = behind.map(|path| (path.head, path.names[0])).collect();
        for path in paths {
            let [Name { text, alias, global }] = path.names[..] else {
                continue;
            };
            let name = Name {
                text,
                alias: None,
                global,
            };
            if (alias.is_none() || granularity == ImportsGranularity::One)
                && crates.contains(&(path.head, name))
                && !self.defines_macro(text)
            {
                let text = "self";
                path.names = vec![
                    name,
                    Name {
                        text,
                        alias,
                        global: false,
                    },
                ];
            }
        }
    }

    /// Does the file define a macro with this name?
    fn defines_macro(&mut self, name: &str) -> bool {
        let ast = self.ast;
        let macros = self.macros.get_or_insert_with(|| {
            let items = ast.items.iter().filter(|it| it.form == Form::MacroDef);
            items.map(|it| ast.text(it.name.0, it.name.1)).collect()
        });
        macros.contains(name.as_bytes())
    }

    fn read_use(&mut self, id: Id, item: Option<Item>) -> Tree<'a> {
        let ast = self.ast;
        let n = ast.get(id);
        let (names, trees) = ast.kids(id).split_at(n.a as usize);
        let str = |lo, hi| core::str::from_utf8(ast.text(lo, hi)).unwrap_or("");
        // Before the 2018 edition each path starts at the root of the crate.
        let keyword = |id: &Id| {
            matches!(
                ast.text(ast.get(*id).lo, ast.get(*id).hi),
                b"crate" | b"self" | b"super" | b"Self"
            )
        };
        let root = self.edition < Edition::E2018 && !names.first().is_some_and(keyword);
        let global = n.flags & GLOBAL != 0 && !root;
        let mut path = Vec::with_capacity(names.len() + 1);
        for (i, name) in names.iter().enumerate() {
            let name = ast.get(*name);
            let text = str(name.lo, name.hi);
            let global = global && i == 0;
            if text == "*" {
                if global {
                    path.push(Seg::Name(Name {
                        text: "",
                        alias: None,
                        global: false,
                    }));
                }
                path.push(Seg::Glob);
                continue;
            }
            let bare = |s: &'a str| s.trim_start_matches("r#");
            let alias = (n.flags & REST != 0 && i + 1 == names.len())
                .then(|| str(n.b, n.hi))
                .filter(|a| bare(a) != bare(text));
            path.push(Seg::Name(Name { text, alias, global }));
        }
        if n.flags & PAREN != 0 {
            if global && names.is_empty() {
                path.push(Seg::Name(Name {
                    text: "",
                    alias: None,
                    global: false,
                }));
            }
            if trees.is_empty() && ast.has_comment(n.b, n.hi) {
                path.push(Seg::Note(n.b + 1, n.hi - 1));
                return Tree { path, item };
            }
            let spans: Vec<(u32, u32)> = trees.iter().map(|t| (ast.get(*t).lo, ast.get(*t).hi)).collect();
            let texts = vec![Some(Text::EMPTY); trees.len()];
            let items = self.itemize(&spans, &texts, n.b + 1, n.hi, "}", ",");
            path.push(Seg::List(
                trees
                    .iter()
                    .zip(items)
                    .map(|(t, item)| self.read_use(*t, Some(item)))
                    .collect(),
            ));
        }
        Tree { path, item }
    }

    /// `UseTree::rewrite_result`.
    fn use_text(&mut self, tree: &Tree<'a>, mut shape: Shape) -> R {
        let mut out = Text::EMPTY;
        for (i, seg) in tree.path.iter().enumerate() {
            let sep = if i > 0 { "::" } else { "" };
            let t = match seg {
                Seg::Name(n) => {
                    let (root, link) = (
                        if n.global { "::" } else { "" },
                        if n.alias.is_some() { " as " } else { "" },
                    );
                    self.buf
                        .cat(&[P::S(root), P::S(n.text), P::S(link), P::S(n.alias.unwrap_or(""))])
                }
                Seg::Glob => self.buf.cat(&[P::S("*")]),
                Seg::List(list) => self.use_list(list, shape.offset_left(1)?.sub_width(1)?)?,
                Seg::Note(lo, hi) => self.empty_body(*lo, *hi, shape.indent, Text::EMPTY, "{", "}"),
            };
            if i + 1 < tree.path.len() {
                shape = shape.offset_left(2 + t.len())?;
            }
            out = self.buf.cat(&[P::T(out), P::S(sep), P::T(t)]);
        }
        Some(out)
    }

    /// `rewrite_nested_use_tree`.
    fn use_list(&mut self, list: &[Tree<'a>], shape: Shape) -> R {
        let options = self.cfg.options;
        let inner = if options.visual_imports {
            shape.visual_indent(0)
        } else {
            shape
                .block_indent(self.cfg.tab)
                .with_max_width(self.cfg.max)
                .sub_width(1)?
        };
        let mut items = Vec::with_capacity(list.len());
        for tree in list {
            let text = self.use_text(tree, inner)?;
            items.push(Item {
                text: Some(text),
                ..tree.item.unwrap_or_else(|| Item::new(None))
            });
        }
        let nested = list.iter().any(|t| matches!(t.path.last(), Some(Seg::List(_))));
        let room = if nested { 0 } else { shape.width.saturating_sub(2) };
        let wish = match options.imports_layout {
            ImportsLayout::Mixed => Wish::Mixed,
            ImportsLayout::Vertical => Wish::Vertical,
            ImportsLayout::Horizontal => Wish::Horizontal,
            ImportsLayout::HorizontalVertical => Wish::HorizontalVertical,
        };
        let mut f = Format::new(inner, self.tactic(&items, wish, 2, room));
        f.ends_with_newline = !options.visual_imports && f.tactic != Tactic::Horizontal;
        if f.ends_with_newline {
            f.trailing = self.cfg.trailing;
        }
        f.preserve_newline = true;
        f.nested = nested;
        let t = self.write_list(&items, &f)?;
        if !options.visual_imports && (self.buf.is_multi(t) || t.len() > room || f.tactic == Tactic::Vertical) {
            return Some(
                self.buf
                    .cat(&[P::S("{"), P::N(inner.indent), P::T(t), P::N(shape.indent), P::S("}")]),
            );
        }
        let close = if ends_in_line_comment(self.buf.get(t)) {
            P::N(shape.indent)
        } else {
            P::S("")
        };
        Some(self.buf.cat(&[P::S("{"), P::T(t), close, P::S("}")]))
    }

    /// `rewrite_top_level` without the attributes. An import keeps its source when its layout has no place for a
    /// comment.
    pub(crate) fn import(&mut self, id: Id, tree: &Tree<'a>, shape: Shape) -> R {
        let vis = self.vis(self.ast.item_of(id).vis);
        let t = self.use_text(tree, shape.offset_left(vis.len())?)?;
        let t = self.buf.cat(&[P::T(vis), P::S("use "), P::T(t), P::S(";")]);
        let (lo, hi) = (self.ast.get(id).lo, self.ast.get(self.ast.item_of(id).value).hi);
        let t = self.header_comments(lo, hi, shape.indent, t);
        // A sorted name takes its comments with it, so their order can change.
        let kept = !self.ast.has_comment(lo, hi) || digest(self.ast.text(lo, hi)) == digest(&self.real(t));
        self.lost |= !self.flat_mode && !kept;
        // The caller compares the tokens, because the text has a semicolon that the span does not have.
        if kept {
            return Some(t);
        }
        Some(self.buf.cat(&[P::R(lo, hi), P::S(";")]))
    }

    /// Is the item a `use` declaration?
    pub(crate) fn is_use(&self, id: Id) -> bool {
        self.kind(id) == K::StItem && self.ast.item_of(id).form == Form::Use
    }
}
