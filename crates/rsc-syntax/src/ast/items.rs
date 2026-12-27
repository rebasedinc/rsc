//! Items: functions, types, traits, implementations, modules and macros.

use super::attrs::attrs_at;
use super::{Ast, CONST, El, GLOBAL, Id, K, Kids, MUT, N, NONE, PAREN, PIN, REF, REST, pos};
use crate::{Kind, NodeKind};
use alloc::vec::Vec;

/// The form of an item.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Form {
    /// A function. Its children are the parameters.
    Fn,
    /// A struct or a union. The open delimiter tells the form of its fields.
    Struct,
    /// A variant of an enum. Its children are the fields.
    Variant,
    /// An enum. Its children are the variants.
    Enum,
    /// An implementation. Its children are the items.
    Impl,
    /// A trait. Its children are the items.
    Trait,
    /// `trait A = B;`.
    TraitAlias,
    /// A type alias or an associated type.
    TypeAlias,
    /// `const` and `static`.
    Const,
    /// `const { .. }`.
    ConstBlock,
    /// An import. `value` is its tree.
    Use,
    /// `extern crate a as b;`.
    ExternCrate,
    /// A module. Its children are the items when it has a body.
    Mod,
    /// `extern { .. }`. Its children are the items.
    Foreign,
    /// `macro_rules!` and `macro`.
    MacroDef,
    /// A macro call. `value` is the call.
    MacroCall,
    /// An item without a rule.
    Opaque,
}

/// The words in front of the keyword of an item, and other single tokens.
pub mod word {
    /// `default`.
    pub const DEFAULT: u16 = 1;
    /// `const`.
    pub const CONST: u16 = 1 << 1;
    /// `async`.
    pub const ASYNC: u16 = 1 << 2;
    /// `gen`.
    pub const GEN: u16 = 1 << 3;
    /// `unsafe`.
    pub const UNSAFE: u16 = 1 << 4;
    /// `safe`.
    pub const SAFE: u16 = 1 << 5;
    /// `extern`.
    pub const EXTERN: u16 = 1 << 6;
    /// `auto`.
    pub const AUTO: u16 = 1 << 7;
    /// `static mut`.
    pub const MUT: u16 = 1 << 8;
    /// `impl !Trait`.
    pub const NOT: u16 = 1 << 9;
}

/// An item. A range that the item does not have is `(0, 0)`, a node is `NONE`.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// The first node of the item. The nodes from this one to the node of the item are its parts.
    pub first: Id,
    /// The form.
    pub form: Form,
    /// The visibility and an `impl` restriction.
    pub vis: (u32, u32),
    /// The words of [`word`].
    pub words: u16,
    /// The string behind `extern`. The new name of an `extern crate`.
    pub abi: (u32, u32),
    /// The word that gives the form.
    pub keyword: (u32, u32),
    /// The name.
    pub name: (u32, u32),
    /// The generic parameters.
    pub generics: Id,
    /// The predicates in front of the body, or in front of `=`.
    pub preds: Id,
    /// The predicates behind the type of an alias.
    pub preds_after: Id,
    /// The supertraits, or the bounds of an associated type.
    pub bounds: Id,
    /// The output, the type, or the type of an implementation.
    pub ty: Id,
    /// The trait of an implementation.
    pub of: Id,
    /// The value, or the macro call.
    pub value: Id,
    /// The block of a function or a constant.
    pub body: Id,
    /// The open delimiter of the parameters, fields or items, or the `=`. 0 when there is none.
    pub open: u32,
    /// The end of the close delimiter.
    pub close: u32,
}

impl Item {
    const fn new(first: Id) -> Self {
        Self {
            first,
            form: Form::Opaque,
            vis: (0, 0),
            words: 0,
            abi: (0, 0),
            keyword: (0, 0),
            name: (0, 0),
            generics: NONE,
            preds: NONE,
            preds_after: NONE,
            bounds: NONE,
            ty: NONE,
            of: NONE,
            value: NONE,
            body: NONE,
            open: 0,
            close: 0,
        }
    }

    /// Has the item this word of [`word`]?
    pub fn has(&self, bit: u16) -> bool {
        self.words & bit != 0
    }
}

/// A position in the children of a node.
struct Cur<'x, 't> {
    els: &'x [El<'t>],
    i: usize,
}

impl<'t> Cur<'_, 't> {
    fn punct(&mut self, b: u8) -> Option<u32> {
        match self.els.get(self.i) {
            Some(El::T(Kind::Punct(p), lo, _)) if *p == b => {
                self.i += 1;
                Some(*lo)
            }
            _ => None,
        }
    }

    fn node(&mut self, kind: NodeKind) -> Option<N<'t>> {
        match self.els.get(self.i) {
            Some(El::N(n)) if n.kind() == kind => {
                self.i += 1;
                Some(*n)
            }
            _ => None,
        }
    }

    /// A name, a keyword or a literal.
    fn token(&mut self) -> Option<(u32, u32)> {
        let at = self.peek_token()?;
        self.i += 1;
        Some(at)
    }

    /// A name or `_`.
    fn name(&mut self) -> Option<(u32, u32)> {
        match self.punct(b'_') {
            Some(at) => Some((at, at + 1)),
            None => self.token(),
        }
    }

    fn peek_token(&self) -> Option<(u32, u32)> {
        match self.els.get(self.i) {
            Some(El::T(k, lo, hi)) if !matches!(k, Kind::Punct(_)) => Some((*lo, *hi)),
            _ => None,
        }
    }

    fn attrs(&mut self) -> Vec<N<'t>> {
        attrs_at(self.els, &mut self.i)
    }

    /// The end of the parentheses of a restriction.
    fn group(&mut self) -> Option<u32> {
        self.punct(b'(')?;
        loop {
            if let Some(at) = self.punct(b')') {
                return Some(at + 1);
            }
            self.els.get(self.i)?;
            self.i += 1;
        }
    }

    fn lo(&self) -> Option<u32> {
        Some(match self.els.get(self.i)? {
            El::N(n) => n.lo(),
            El::T(_, lo, _) => *lo,
        })
    }
}

impl<'a> Ast<'a> {
    /// The item of a `StItem` or `Variant` node.
    pub fn item_of(&self, id: Id) -> &Item {
        &self.items[self.get(id).a as usize]
    }

    /// Lower a file: its inner attributes and its items.
    pub(super) fn file(&mut self, n: N<'_>) -> Id {
        let mut inner = Vec::new();
        let mut kids = Kids::new();
        for c in n.children() {
            match c {
                El::N(a) if a.kind() == NodeKind::Attribute => inner.push(a),
                El::N(x) => {
                    let id = self.item(x);
                    kids.push(id);
                }
                El::T(..) => {}
            }
        }
        let id = self.push(K::File, (0, pos(self.src.len())), &kids, 0, 0, 0);
        self.set_attrs(id, &inner, true);
        id
    }

    /// Lower one item.
    pub(super) fn item(&mut self, n: N<'_>) -> Id {
        let (mut lo, hi) = n.span();
        let els = self.els(n);
        let mut cur = Cur { els: &els, i: 0 };
        let mut found = Vec::new();
        let mut it = Item::new(pos(self.nodes.len()));
        let mut kids = Kids::new();
        let mut inner = Vec::new();
        if n.kind() == NodeKind::Item {
            found = cur.attrs();
            lo = cur.lo().unwrap_or(lo);
            if let Some(v) = cur.node(NodeKind::Visibility) {
                it.vis = v.span();
            }
            if self.item_parts(&mut cur, &mut it, &mut kids, &mut inner).is_none() {
                it = Item {
                    vis: it.vis,
                    ..Item::new(it.first)
                };
                kids.clear();
                inner.clear();
            }
        }
        self.items.push(it);
        let index = pos(self.items.len()) - 1;
        let id = self.push(K::StItem, (lo, hi), &kids, index, 0, 0);
        self.set_attrs(id, &found, false);
        self.set_attrs(id, &inner, true);
        id
    }

    fn word_at(&self, at: Option<(u32, u32)>) -> &'a [u8] {
        at.map_or(b"", |(lo, hi)| self.text(lo, hi))
    }

    fn item_parts<'t>(
        &mut self,
        cur: &mut Cur<'_, 't>,
        it: &mut Item,
        kids: &mut Kids,
        inner: &mut Vec<N<'t>>,
    ) -> Option<()> {
        if let Some(p) = cur.node(NodeKind::Path) {
            cur.punct(b'!')?;
            let group = cur.node(NodeKind::TokenTree)?;
            let (lo, path_end) = p.span();
            it.close = group.span().1;
            it.value = self.mac(lo, it.close, path_end, group);
            it.form = Form::MacroCall;
            return Some(());
        }
        loop {
            let at = cur.token()?;
            let next = self.word_at(cur.peek_token());
            let bit = match self.text(at.0, at.1) {
                b"default" => word::DEFAULT,
                b"async" => word::ASYNC,
                b"gen" => word::GEN,
                b"unsafe" => word::UNSAFE,
                b"safe" => word::SAFE,
                b"impl" if matches!(cur.els.get(cur.i), Some(El::T(Kind::Punct(b'('), ..))) => {
                    let lo = if it.vis.0 == it.vis.1 { at.0 } else { it.vis.0 };
                    it.vis = (lo, cur.group()?);
                    0
                }
                b"auto" => word::AUTO,
                b"const"
                    if matches!(
                        next,
                        b"fn" | b"async" | b"gen" | b"unsafe" | b"safe" | b"extern" | b"trait" | b"impl" | b"auto"
                    ) =>
                {
                    word::CONST
                }
                b"extern" if next != b"crate" => {
                    if next.starts_with(b"\"") || next.starts_with(b"r") {
                        it.abi = cur.token()?;
                    }
                    word::EXTERN
                }
                _ => {
                    it.keyword = at;
                    break;
                }
            };
            // The layout writes the words in this order, and rustc rejects another one.
            (bit == 0 || bit > it.words).then_some(())?;
            it.words |= bit;
            if bit == word::EXTERN && matches!(cur.els.get(cur.i), Some(El::T(Kind::Punct(b'{'), ..))) {
                it.form = Form::Foreign;
                return self.item_body(cur, it, kids, inner);
            }
        }
        match self.text(it.keyword.0, it.keyword.1) {
            b"fn" => {
                it.form = Form::Fn;
                it.name = cur.token()?;
                it.generics = self.opt_generics(cur)?;
                it.open = cur.punct(b'(')?;
                loop {
                    if let Some(at) = cur.punct(b')') {
                        it.close = at + 1;
                        break;
                    }
                    if cur.punct(b',').is_none() {
                        let p = cur.node(NodeKind::Parameter)?;
                        let p = self.fn_param(p)?;
                        kids.push(p);
                    }
                }
                if cur.punct(b'-').is_some() {
                    cur.punct(b'>')?;
                    let t = cur.node(NodeKind::Type)?;
                    it.ty = self.ty(t);
                }
                it.preds = self.opt_where(cur)?;
                if let Some(b) = cur.node(NodeKind::Block) {
                    it.body = self.block(b, b.span().0, 0, 0);
                } else {
                    cur.punct(b';')?;
                }
            }
            b"struct" | b"union" => {
                it.form = Form::Struct;
                it.name = cur.token()?;
                it.generics = self.opt_generics(cur)?;
                it.preds = self.opt_where(cur)?;
                self.fields(cur, it, kids)?;
                if it.preds == NONE {
                    it.preds = self.opt_where(cur)?;
                }
            }
            b"enum" => {
                it.form = Form::Enum;
                it.name = cur.token()?;
                it.generics = self.opt_generics(cur)?;
                it.preds = self.opt_where(cur)?;
                it.open = cur.punct(b'{')?;
                loop {
                    if let Some(at) = cur.punct(b'}') {
                        it.close = at + 1;
                        break;
                    }
                    if cur.punct(b',').is_none() {
                        let v = cur.node(NodeKind::Field)?;
                        let v = self.variant(v)?;
                        kids.push(v);
                    }
                }
            }
            b"impl" => {
                it.form = Form::Impl;
                it.generics = self.opt_generics(cur)?;
                if cur.punct(b'!').is_some() {
                    it.words |= word::NOT;
                }
                let t = cur.node(NodeKind::Type)?;
                it.ty = self.ty(t);
                if self.word_at(cur.peek_token()) == b"for" {
                    cur.i += 1;
                    it.of = it.ty;
                    let t = cur.node(NodeKind::Type)?;
                    it.ty = self.ty(t);
                }
                it.preds = self.opt_where(cur)?;
                self.item_body(cur, it, kids, inner)?;
            }
            b"trait" => {
                it.form = Form::Trait;
                it.name = cur.token()?;
                it.generics = self.opt_generics(cur)?;
                if cur.punct(b'=').is_some() {
                    it.form = Form::TraitAlias;
                    it.bounds = self.bounds_node(cur);
                    it.preds = self.opt_where(cur)?;
                    cur.punct(b';')?;
                    return Some(());
                }
                if cur.punct(b':').is_some() {
                    it.bounds = self.bounds_node(cur);
                }
                it.preds = self.opt_where(cur)?;
                self.item_body(cur, it, kids, inner)?;
            }
            b"type" => {
                it.form = Form::TypeAlias;
                it.name = cur.token()?;
                it.generics = self.opt_generics(cur)?;
                if cur.punct(b':').is_some() {
                    it.bounds = self.bounds_node(cur);
                }
                it.preds = self.opt_where(cur)?;
                if let Some(at) = cur.punct(b'=') {
                    it.open = at;
                    let t = cur.node(NodeKind::Type)?;
                    it.ty = self.ty(t);
                    it.preds_after = self.opt_where(cur)?;
                }
                cur.punct(b';')?;
            }
            b"const" | b"static" => {
                it.form = Form::Const;
                if let Some(b) = cur.node(NodeKind::Block) {
                    // Rustc rejects another word in front of such a block.
                    (it.words == 0).then_some(())?;
                    it.form = Form::ConstBlock;
                    it.body = self.block(b, it.keyword.0, 0, CONST);
                    return Some(());
                }
                if self.word_at(cur.peek_token()) == b"mut" {
                    cur.i += 1;
                    it.words |= word::MUT;
                }
                it.name = cur.name()?;
                it.generics = self.opt_generics(cur)?;
                cur.punct(b':')?;
                let t = cur.node(NodeKind::Type)?;
                it.ty = self.ty(t);
                if let Some(at) = cur.punct(b'=') {
                    it.open = at;
                    it.value = self.unit(cur.els, &mut cur.i);
                }
                cur.punct(b';')?;
            }
            b"use" => {
                it.form = Form::Use;
                it.value = self.use_tree(cur, 0, false)?;
                cur.punct(b';')?;
            }
            b"extern" => {
                it.form = Form::ExternCrate;
                cur.token()?;
                it.name = cur.token()?;
                if self.word_at(cur.peek_token()) == b"as" {
                    cur.i += 1;
                    it.abi = cur.name()?;
                }
                cur.punct(b';')?;
            }
            b"mod" => {
                it.form = Form::Mod;
                it.name = cur.token()?;
                if cur.punct(b';').is_none() {
                    self.item_body(cur, it, kids, inner)?;
                }
            }
            b"macro_rules" => {
                it.form = Form::MacroDef;
                cur.punct(b'!')?;
                it.name = cur.token()?;
                let tree = cur.node(NodeKind::TokenTree)?;
                (it.open, it.close) = tree.span();
                self.branches(tree, it, kids, true);
            }
            b"macro" => {
                it.form = Form::MacroDef;
                it.name = cur.token()?;
                let tree = cur.node(NodeKind::TokenTree)?;
                (it.open, it.close) = tree.span();
                if let Some(body) = cur.node(NodeKind::TokenTree) {
                    let id = self.branch(tree, body, body.span().1);
                    kids.push(id);
                } else {
                    self.branches(tree, it, kids, false);
                }
            }
            _ => return None,
        }
        Some(())
    }

    fn branch(&mut self, args: N<'_>, body: N<'_>, hi: u32) -> Id {
        let (open, close) = body.span();
        let body = self.push(K::Raw, (open, close), &[], 0, 0, 0);
        self.push(K::Branch, (args.span().0, hi), &[body], args.span().1, 0, 0)
    }

    /// The branches of a macro definition. `close` becomes zero when one of them has another form. A semicolon stands
    /// between two branches of `macro_rules!`, and a `macro` has none.
    fn branches(&mut self, tree: N<'_>, it: &mut Item, kids: &mut Kids, rules: bool) {
        // Rustc rejects a documentation comment between two rules.
        if tree.has_doc() {
            it.close = 0;
            return;
        }
        let els = self.els(tree);
        let mut cur = Cur { els: &els, i: 1 };
        while cur.i + 1 < els.len() {
            let parts = (|| {
                let args = cur.node(NodeKind::TokenTree)?;
                let arrow = cur.punct(b'=')?;
                (cur.punct(b'>')? == arrow + 1).then_some(())?;
                let body = cur.node(NodeKind::TokenTree)?;
                let end = cur.punct(b';');
                let last = cur.i + 1 >= els.len();
                (last || end.is_some() == rules).then_some((args, body, end))
            })();
            let Some((args, body, end)) = parts else {
                it.close = 0;
                kids.clear();
                return;
            };
            let hi = end.map_or_else(|| body.hi(), |at| at + 1);
            let id = self.branch(args, body, hi);
            kids.push(id);
        }
        if kids.is_empty() {
            it.body = self.push(K::Block, (it.open, it.close), &[], it.open, 0, 0);
        }
    }

    /// `::a::b as c`, `a::*`, `a::{..}`. `joined` says that a path stands in front of the tree.
    fn use_tree(&mut self, cur: &mut Cur<'_, '_>, depth: usize, joined: bool) -> Option<Id> {
        // The parser bounds the depth of a tree. The rules use the stack for each level.
        if depth > 64 {
            return None;
        }
        let El::T(_, lo, _) = *cur.els.get(cur.i)? else {
            return None;
        };
        let mut flags = 0;
        if cur.punct(b':').is_some() {
            cur.punct(b':')?;
            flags |= GLOBAL;
            // Rust rejects a path to the root behind another path. No layout can join the two.
            (!joined).then_some(())?;
        }
        let mut kids = Kids::new();
        loop {
            let names = pos(kids.len());
            if let Some(open) = cur.punct(b'{') {
                let close = loop {
                    if let Some(at) = cur.punct(b'}') {
                        break at;
                    }
                    let tree = self.use_tree(cur, depth + 1, joined || flags != 0 || names > 0)?;
                    kids.push(tree);
                    if cur.punct(b',').is_none() {
                        break cur.punct(b'}')?;
                    }
                };
                return Some(self.push(K::UseTree, (lo, close + 1), &kids, names, open, flags | PAREN));
            }
            let glob = cur.punct(b'*').map(|at| (at, at + 1));
            let name = glob.or_else(|| cur.token())?;
            kids.push(self.push(K::UseName, (name.0, name.1), &[], 0, 0, 0));
            if cur.punct(b':').is_some() {
                cur.punct(b':')?;
                continue;
            }
            if self.word_at(cur.peek_token()) == b"as" {
                cur.i += 1;
                let new = cur.punct(b'_').map(|at| (at, at + 1)).or_else(|| cur.token())?;
                return Some(self.push(K::UseTree, (lo, new.1), &kids, names + 1, new.0, flags | REST));
            }
            return Some(self.push(K::UseTree, (lo, name.1), &kids, names + 1, 0, flags));
        }
    }

    /// `{`, inner attributes, items, `}`.
    fn item_body<'t>(
        &mut self,
        cur: &mut Cur<'_, 't>,
        it: &mut Item,
        kids: &mut Kids,
        inner: &mut Vec<N<'t>>,
    ) -> Option<()> {
        it.open = cur.punct(b'{')?;
        inner.extend(cur.attrs());
        loop {
            if let Some(at) = cur.punct(b'}') {
                it.close = at + 1;
                return Some(());
            }
            let Some(El::N(n)) = cur.els.get(cur.i) else {
                return None;
            };
            cur.i += 1;
            let id = self.item(*n);
            kids.push(id);
        }
    }

    /// The bounds behind a colon. Rust also accepts a colon without a bound.
    fn bounds_node(&mut self, cur: &mut Cur<'_, '_>) -> Id {
        let mut all = Kids::new();
        let hi = self.bounds(cur.els, &mut cur.i, &mut all);
        match (all.first(), hi) {
            (Some(first), Some(hi)) => {
                let lo = self.get(*first).lo;
                self.push(K::TyBounds, (lo, hi), &all, 0, 0, 0)
            }
            _ => NONE,
        }
    }

    /// The generic parameters, or `NONE`.
    fn opt_generics(&mut self, cur: &mut Cur<'_, '_>) -> Option<Id> {
        let Some(g) = cur.node(NodeKind::Generics) else {
            return Some(NONE);
        };
        let kids = self.gen_params(g)?;
        let (lo, hi) = g.span();
        Some(self.push(K::Generics, (lo, hi), &kids, 0, 0, 0))
    }

    /// The parameters of a binder. A list without a rule is one node with the source between the angle brackets.
    pub(super) fn binder_params(&mut self, g: N<'_>) -> Kids {
        self.gen_params(g).unwrap_or_else(|| {
            let (lo, hi) = g.span();
            Kids::of(&[self.push(K::Raw, (lo + 1, hi - 1), &[], 0, 0, 0)])
        })
    }

    fn gen_params(&mut self, g: N<'_>) -> Option<Kids> {
        let els = self.els(g);
        let mut cur = Cur { els: &els, i: 1 };
        let mut kids = Kids::new();
        while cur.punct(b'>').is_none() {
            if cur.punct(b',').is_some() {
                continue;
            }
            let found = cur.attrs();
            let lo = cur.lo()?;
            let mut parts = [NONE; 3];
            let mut flags = 0;
            let name = if let Some(n) = cur.node(NodeKind::TypeParameter) {
                n.span()
            } else if let Some(n) = cur.node(NodeKind::LifetimeParameter) {
                n.span()
            } else {
                if self.word_at(cur.token()) != b"const" {
                    return None;
                }
                flags = CONST;
                cur.token()?
            };
            let mut hi = name.1;
            if let Some(at) = cur.punct(b':') {
                hi = at + 1;
                if flags == CONST {
                    let t = cur.node(NodeKind::Type)?;
                    hi = t.span().1;
                    parts[1] = self.ty(t);
                } else {
                    parts[0] = self.bounds_node(&mut cur);
                    if parts[0] != NONE {
                        hi = self.get(parts[0]).hi;
                    }
                }
            }
            if cur.punct(b'=').is_some() {
                if flags == CONST {
                    parts[2] = self.const_value(&mut cur)?;
                    hi = self.get(parts[2]).hi;
                } else {
                    let t = cur.node(NodeKind::Type)?;
                    hi = t.span().1;
                    parts[2] = self.ty(t);
                }
            }
            let id = self.push(K::GenParam, (lo, hi), &parts, name.0, name.1, flags);
            self.set_attrs(id, &found, false);
            kids.push(id);
        }
        Some(kids)
    }

    /// The value of a constant parameter.
    fn const_value(&mut self, cur: &mut Cur<'_, '_>) -> Option<Id> {
        if let Some(El::N(n)) = cur.els.get(cur.i) {
            cur.i += 1;
            return Some(self.expr(*n));
        }
        let lo = cur.lo()?;
        let mut hi = lo;
        while let Some(El::T(k, _, end)) = cur.els.get(cur.i) {
            if matches!(k, Kind::Punct(b',' | b'>')) {
                break;
            }
            hi = *end;
            cur.i += 1;
        }
        Some(self.push(K::Lit, (lo, hi), &[], 0, 0, 0))
    }

    /// The predicates behind `where`, or `NONE`.
    fn opt_where(&mut self, cur: &mut Cur<'_, '_>) -> Option<Id> {
        let Some(w) = cur.node(NodeKind::Where) else {
            return Some(NONE);
        };
        let els = self.els(w);
        let mut cur = Cur { els: &els, i: 1 };
        let mut kids = Kids::new();
        while cur.i < els.len() {
            if cur.punct(b',').is_some() {
                continue;
            }
            let found = cur.attrs();
            let lo = cur.lo()?;
            let mut all = Kids::of(&[NONE]);
            if self.word_at(cur.peek_token()) == b"for" {
                cur.i += 1;
                let g = cur.node(NodeKind::Generics)?;
                all.extend_from_slice(&self.binder_params(g));
            }
            let count = pos(all.len()) - 1;
            if let Some(t) = cur.node(NodeKind::Type) {
                all[0] = self.ty(t);
            } else {
                let (a, b) = cur.token()?;
                // Rustc rejects a binder in front of a lifetime.
                if self.src[a as usize] != b'\'' || count > 0 {
                    return None;
                }
                all[0] = self.push(K::Lifetime, (a, b), &[], 0, 0, 0);
            }
            let mut hi = cur.punct(b':')? + 1;
            if let Some(end) = self.bounds(cur.els, &mut cur.i, &mut all) {
                hi = end;
            }
            // The last mark can stand behind a comment.
            if let Some(El::T(Kind::Punct(b'+'), _, end)) = cur.els.get(cur.i - 1) {
                hi = *end;
            }
            let id = self.push(K::Pred, (lo, hi), &all, count, 0, 0);
            self.set_attrs(id, &found, false);
            kids.push(id);
        }
        if kids.is_empty() {
            return Some(NONE);
        }
        let (lo, hi) = w.span();
        Some(self.push(K::Where, (lo, hi), &kids, 0, 0, 0))
    }

    /// Fields in `{}` or `()`, when there are any.
    fn fields(&mut self, cur: &mut Cur<'_, '_>, it: &mut Item, kids: &mut Kids) -> Option<()> {
        let close = if let Some(at) = cur.punct(b'{') {
            it.open = at;
            b'}'
        } else if let Some(at) = cur.punct(b'(') {
            it.open = at;
            b')'
        } else {
            return Some(());
        };
        loop {
            if let Some(at) = cur.punct(close) {
                it.close = at + 1;
                return Some(());
            }
            if cur.punct(b',').is_none() {
                let f = cur.node(NodeKind::Field)?;
                let f = self.field_def(f)?;
                kids.push(f);
            }
        }
    }

    fn field_def(&mut self, n: N<'_>) -> Option<Id> {
        let els = self.els(n);
        let mut cur = Cur { els: &els, i: 0 };
        let found = cur.attrs();
        let lo = cur.lo()?;
        let mut end = lo;
        if let Some(v) = cur.node(NodeKind::Visibility) {
            end = v.span().1;
        }
        while matches!(self.word_at(cur.peek_token()), b"mut" | b"unsafe") {
            end = cur.token()?.1;
            end = cur.group().unwrap_or(end);
        }
        let vis = if end == lo {
            NONE
        } else {
            self.push(K::Raw, (lo, end), &[], 0, 0, 0)
        };
        let mut name = (0, 0);
        if let Some(at) = cur.token() {
            name = at;
            cur.punct(b':')?;
        }
        let t = cur.node(NodeKind::Type)?;
        let hi = t.span().1;
        let ty = self.ty(t);
        let mut value = NONE;
        if cur.punct(b'=').is_some() {
            value = self.unit(cur.els, &mut cur.i);
        }
        let id = self.push(K::FieldDef, (lo, hi), &[vis, ty, value], name.0, name.1, 0);
        self.set_attrs(id, &found, false);
        Some(id)
    }

    fn variant(&mut self, n: N<'_>) -> Option<Id> {
        let els = self.els(n);
        let mut cur = Cur { els: &els, i: 0 };
        let found = cur.attrs();
        let lo = cur.lo()?;
        let mut it = Item::new(pos(self.nodes.len()));
        it.form = Form::Variant;
        // A variant with a visibility has no rule.
        it.name = cur.token()?;
        it.keyword = it.name;
        let mut kids = Kids::new();
        self.fields(&mut cur, &mut it, &mut kids)?;
        if cur.punct(b'=').is_some() {
            it.value = self.unit(cur.els, &mut cur.i);
        }
        self.items.push(it);
        let index = pos(self.items.len()) - 1;
        let id = self.push(K::Variant, (lo, n.span().1), &kids, index, 0, 0);
        self.set_attrs(id, &found, false);
        Some(id)
    }

    fn fn_param(&mut self, n: N<'_>) -> Option<Id> {
        let els = self.els(n);
        let hi = n.span().1;
        let mut cur = Cur { els: &els, i: 0 };
        let found = cur.attrs();
        let lo = cur.lo()?;
        let id = if let Some(p) = cur.node(NodeKind::Pattern) {
            let p = self.pat(p);
            let t = match cur.punct(b':') {
                Some(_) => self.param_type(&mut cur)?,
                // An anonymous parameter of Rust 2015 can have the form of a pattern.
                None => NONE,
            };
            self.push(K::FnParam, (lo, hi), &[p, t], 0, 0, 0)
        } else if matches!(cur.els.get(cur.i), Some(El::N(_) | El::T(Kind::Punct(b'.'), ..))) {
            let t = self.param_type(&mut cur)?;
            self.push(K::FnParam, (lo, hi), &[NONE, t], 0, 0, 0)
        } else {
            let mut flags = 0;
            let mut life = (0, 0);
            if cur.punct(b'&').is_some() {
                flags = REF;
            }
            loop {
                let at = cur.token()?;
                match self.text(at.0, at.1) {
                    b"mut" => flags |= MUT,
                    b"self" => break,
                    b"pin" if flags & REF != 0 => flags |= PIN,
                    b"const" if flags & PIN != 0 => {}
                    [b'\'', ..] if flags == REF => life = at,
                    _ => return None,
                }
            }
            let mut ty = NONE;
            if cur.punct(b':').is_some() {
                let t = cur.node(NodeKind::Type)?;
                ty = self.ty(t);
            }
            self.push(K::SelfParam, (lo, hi), &[ty], life.0, life.1, flags)
        };
        self.set_attrs(id, &found, false);
        (cur.i == els.len()).then_some(id)
    }

    fn param_type(&mut self, cur: &mut Cur<'_, '_>) -> Option<Id> {
        if let Some(t) = cur.node(NodeKind::Type) {
            return Some(self.ty(t));
        }
        let lo = cur.punct(b'.')?;
        cur.punct(b'.')?;
        cur.punct(b'.')?;
        Some(self.push(K::TyVariadic, (lo, lo + 3), &[], 0, 0, 0))
    }
}
