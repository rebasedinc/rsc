//! Imports: the order of the names in a group and the rows of their lists.

use crate::ast::{Form, GLOBAL, Id, K, PAREN, REST};
use crate::lists::{Format, Item, Tactic, Trailing, Wish};
use crate::shape::Shape;
use crate::text::{P, Text};
use crate::{Engine, R};
use alloc::borrow::ToOwned;
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use rsc_syntax::Edition;

/// A name in an import with its new name.
#[derive(Clone, Copy)]
struct Name<'a> {
    text: &'a str,
    alias: Option<&'a str>,
    /// The name has the leading `::` of the path.
    global: bool,
}

enum Seg<'a> {
    Name(Name<'a>),
    Glob,
    List(Vec<Tree<'a>>),
}

/// One import, or one item in the list of an import.
pub(crate) struct Tree<'a> {
    path: Vec<Seg<'a>>,
    /// The comments around the item in its list.
    item: Option<Item>,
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
            Self::List(_) => 5,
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

impl Tree<'_> {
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

    /// `UseTree::normalize`: a list with one name joins its path, and the names of a list are sorted.
    fn normalize(mut self, new: bool) -> Self {
        while let Some(Seg::List(list)) = self.path.last_mut() {
            let one = matches!(&list[..], [one] if !one.is_self() && !one.item.is_some_and(|i| i.has_comment()));
            if one && let Some(one) = list.pop() {
                self.path.pop();
                self.path.extend(one.path);
                continue;
            }
            let mut sorted: Vec<Self> = core::mem::take(list).into_iter().map(|t| t.normalize(new)).collect();
            sorted.sort_by(|a, b| a.order(b, new));
            *list = sorted;
            break;
        }
        self
    }
}

impl<'a> Engine<'a> {
    /// The import `id`, with sorted names when the imports have an order.
    pub(crate) fn use_tree(&mut self, id: Id) -> Tree<'a> {
        let tree = self.read_use(id, None);
        if self.exact || !self.cfg.options.reorder_imports {
            return tree;
        }
        tree.normalize(self.cfg.e24)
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
        let inner = shape
            .block_indent(self.cfg.tab)
            .with_max_width(self.cfg.max)
            .sub_width(1)?;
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
        let mut f = Format::new(inner, self.tactic(&items, Wish::Mixed, 2, room));
        f.ends_with_newline = f.tactic != Tactic::Horizontal;
        f.trailing = if f.ends_with_newline {
            Trailing::Vertical
        } else {
            Trailing::Never
        };
        f.preserve_newline = true;
        f.nested = nested;
        let t = self.write_list(&items, &f)?;
        if self.buf.is_multi(t) || t.len() > room || f.tactic == Tactic::Vertical {
            return Some(
                self.buf
                    .cat(&[P::S("{"), P::N(inner.indent), P::T(t), P::N(shape.indent), P::S("}")]),
            );
        }
        Some(self.buf.cat(&[P::S("{"), P::T(t), P::S("}")]))
    }

    /// `rewrite_top_level` without the attributes. An import keeps its source when its layout has no place for a
    /// comment.
    pub(crate) fn import(&mut self, id: Id, tree: &Tree<'a>, shape: Shape) -> R {
        let vis = self.vis(self.ast.item_of(id).vis);
        let t = self.use_text(tree, shape.offset_left(vis.len())?)?;
        let t = self.buf.cat(&[P::T(vis), P::S("use "), P::T(t), P::S(";")]);
        let (lo, hi) = (self.ast.get(id).lo, self.ast.get(self.ast.item_of(id).value).hi);
        // The caller compares the tokens, because the text has a semicolon that the span does not have.
        if self.keeps_comments(lo, hi, t) {
            return Some(t);
        }
        Some(self.buf.cat(&[P::R(lo, hi), P::S(";")]))
    }

    /// Is the item a `use` declaration?
    pub(crate) fn is_use(&self, id: Id) -> bool {
        self.kind(id) == K::StItem && self.ast.item_of(id).form == Form::Use
    }
}
