//! The input of macro calls: expressions, types, patterns, items, and the elements of two known macros.
//!
//! An open group ([`crate::SyntaxTree::open`]) holds the arguments that its standard macro declares. Rustfmt does not
//! know them. It reads the pattern of `matches!` as an expression, and it reads no guard and no `std::vec![x; n]`. So
//! the input of each other group is what rustfmt reads.

use super::{Ast, El, ITEMS, Id, K, Kids, LAZY, N, NONE, PARSED, REST, SELECT, lit_class};
use crate::stream::Fragment;
use crate::{Element, Fragments, Kind, NodeKind, SyntaxNode};

/// Read arguments. Each one is the first of expression, type, pattern and item that the input can be.
fn arguments(p: &mut Fragments<'_, '_>, is_vec: bool) -> Option<()> {
    let mut count = 0;
    loop {
        let word = matches!(p.peek()?.0, Kind::Keyword | Kind::Punct(b'_')) && matches!(p.following(), b"" | b",");
        let mut item = false;
        if word {
            p.bump();
        } else if !(p.read(Fragment::Expr) || p.read(Fragment::Ty) || p.read(Fragment::PatParam)) {
            if !p.read(Fragment::Item) {
                return None;
            }
            item = true;
        }
        count += 1;
        if p.at_end() {
            return Some(());
        }
        if p.eat(",") {
            if p.at_end() {
                return Some(());
            }
        } else if is_vec && count == 1 && p.eat(";") {
            let read = p.read(Fragment::Expr) || p.read(Fragment::Ty) || p.read(Fragment::PatParam);
            return (read && p.at_end()).then_some(());
        } else if !item {
            return None;
        }
    }
}

/// Read `pub static ref NAME: Type = value;` elements.
fn statics(p: &mut Fragments<'_, '_>) -> Option<()> {
    while !p.at_end() {
        p.read(Fragment::Vis);
        if !(p.eat("static") && p.eat("ref") && matches!(p.peek()?.0, Kind::Ident | Kind::RawIdent)) {
            return None;
        }
        p.bump();
        let read = p.eat(":") && p.read(Fragment::Ty) && p.eat("=") && p.read(Fragment::Expr) && p.eat(";");
        if !read {
            return None;
        }
    }
    Some(())
}

/// Read `predicate => expression` arms.
fn arms(p: &mut Fragments<'_, '_>) -> Option<()> {
    while !p.at_end() {
        let known = matches!(p.peek()?.1, b"_" | b"true" | b"false");
        if known {
            p.bump();
        } else if !p.read(Fragment::Meta) {
            return None;
        }
        if !(p.eat("=>") && p.read(Fragment::Expr)) {
            return None;
        }
        p.eat(",");
    }
    Some(())
}

/// Is there a `$` outside the input of a nested macro? Rustc reads no such argument.
fn free_dollar(n: SyntaxNode<'_>) -> bool {
    n.text().contains(&b'$')
        && n.kind() != NodeKind::TokenTree
        && n.children().any(|e| match e {
            Element::Node(c) => free_dollar(c),
            Element::Token(kind, _) => kind == Kind::Punct(b'$'),
        })
}

impl<'a> Ast<'a> {
    /// A macro call: its path ends at `path_end`.
    pub(super) fn mac(&mut self, lo: u32, hi: u32, path_end: u32, group: N<'_>) -> Id {
        let open = group.lo();
        let base = open + 1;
        let name = self.text(lo, path_end);
        let mut kids = Kids::new();
        let mut flags = 0;
        if name == b"lazy_static"
            && !self.has_comment(lo, hi)
            && let Some(tree) = group.node.parse_fragments(statics)
        {
            flags = PARSED | LAZY;
            let els = self.els(N {
                node: tree.root(),
                base,
            });
            self.statics(&els, &mut kids);
        } else if name.ends_with(b"cfg_select")
            && let Some(tree) = group.node.parse_fragments(arms)
        {
            let els = self.els(N {
                node: tree.root(),
                base,
            });
            if self.arms(&els, &mut kids).is_some() {
                flags = PARSED | SELECT;
            } else {
                kids.clear();
            }
        }
        let is_vec = name == b"vec";
        let is_part =
            |c: SyntaxNode<'_>| !matches!(c.kind(), NodeKind::TokenTree | NodeKind::Argument | NodeKind::Error);
        if flags == 0 && group.node.child_nodes().any(is_part) {
            let els = self.els(group);
            flags = PARSED | self.arguments(&els[1..els.len() - 1], &mut kids);
        } else if flags == 0 && (self.src[open as usize] != b'{' || is_vec) {
            let read = group.node.parse_fragments(|p| arguments(p, is_vec));
            if let Some(tree) = read.filter(|t| !free_dollar(t.root())) {
                let els = self.els(N {
                    node: tree.root(),
                    base,
                });
                flags = PARSED | self.arguments(&els, &mut kids);
            }
        }
        self.push(K::Mac, (lo, hi), &kids, open, path_end, flags)
    }

    fn arguments(&mut self, els: &[El<'_>], kids: &mut Kids) -> u16 {
        let mut flags = 0;
        let mut i = 0;
        while let Some(e) = els.get(i) {
            let (kind, inner) = match *e {
                El::N(n) if n.kind() == NodeKind::Type => (K::ArgType, self.ty(n)),
                El::N(n) if n.kind() == NodeKind::Pattern => (K::ArgPat, self.pat(n)),
                El::N(n) if n.kind() == NodeKind::Item => (K::ArgItem, self.item(n)),
                El::N(_) => {
                    kids.push(self.unit(els, &mut i));
                    continue;
                }
                El::T(kind, lo, hi) => {
                    i += 1;
                    let id = match kind {
                        Kind::Punct(b',') => continue,
                        // Only `vec!` can have `;` between its two arguments.
                        Kind::Punct(b';') => {
                            flags = REST;
                            continue;
                        }
                        // The format string of an open group.
                        Kind::Literal(_) => self.push(K::Lit, (lo, hi), &[], lit_class(Some(kind)), 0, 0),
                        // `name = value` in an open group.
                        Kind::Ident | Kind::RawIdent => {
                            let name = self.name(lo, hi);
                            let (a, b) = els.get(i).map_or((hi, hi), |eq| (eq.lo(), eq.hi()));
                            i += 1;
                            let value = self.unit(els, &mut i);
                            self.push(K::Assign, (lo, self.get(value).hi), &[name, value], a, b, 0)
                        }
                        _ => self.push(K::ArgWord, (lo, hi), &[], 0, 0, 0),
                    };
                    kids.push(id);
                    continue;
                }
            };
            i += 1;
            let (lo, hi) = (self.lo(inner), self.get(inner).hi);
            kids.push(self.push(kind, (lo, hi), &[inner], 0, 0, 0));
        }
        if !kids.is_empty() && kids.iter().all(|k| self.get(*k).kind == K::ArgItem) {
            flags |= ITEMS;
        }
        flags
    }

    fn statics(&mut self, els: &[El<'_>], kids: &mut Kids) {
        let mut i = 0;
        let mut vis = NONE;
        while let Some(e) = els.get(i) {
            match e {
                El::N(v) if v.kind() == NodeKind::Visibility => {
                    vis = if v.text().is_empty() { NONE } else { self.raw(*v) };
                    i += 1;
                }
                El::T(..) => {
                    // `static`, `ref`, the name, `:`, the type, `=`, the value, `;`.
                    let (Some(El::T(_, a, b)), Some(El::N(ty))) = (els.get(i + 2), els.get(i + 4)) else {
                        return;
                    };
                    let ty = self.ty(*ty);
                    let mut at = i + 6;
                    let value = self.unit(els, &mut at);
                    let hi = self.get(value).hi;
                    kids.push(self.push(K::FieldDef, (*a, hi), &[vis, ty, value], *a, *b, 0));
                    vis = NONE;
                    i = at + 1;
                }
                El::N(_) => return,
            }
        }
    }

    fn arms(&mut self, els: &[El<'_>], kids: &mut Kids) -> Option<()> {
        let mut i = 0;
        while let Some(e) = els.get(i) {
            let (lo, predicate) = match e {
                El::T(Kind::Punct(b'_'), lo, _) => {
                    i += 1;
                    (*lo, NONE)
                }
                _ => {
                    let meta = self.meta_item(els, &mut i)?;
                    (self.get(meta).lo, meta)
                }
            };
            let Some(El::T(Kind::Punct(b'='), arrow, _)) = els.get(i) else {
                return None;
            };
            i += 2;
            let body = self.unit(els, &mut i);
            // A group in braces is the complete branch.
            let braced = self.src[self.lo(body) as usize] == b'{';
            (!braced || self.get(body).kind == K::Block).then_some(())?;
            let mut hi = self.get(body).hi;
            let mut comma = 0;
            if let Some(El::T(Kind::Punct(b','), at, end)) = els.get(i) {
                (comma, hi) = (*at, *end);
                i += 1;
            }
            kids.push(self.push(K::SelectArm, (lo, hi), &[predicate, body], *arrow, comma, 0));
        }
        Some(())
    }
}
