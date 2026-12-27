//! The definitions of the crate, from its typed trees and the names of `rsc-resolve`.

use std::{ops::Range, rc::Rc};

use rsc_resolve::{
    Crate, Named, Visibility,
    expand::{Call, Span, Tokens},
};
use rsc_syntax::{
    Edition,
    ast::{self as a, Ast, Form, Id, K as N, NONE, word},
};

use crate::{solve::*, store::*};

/// The source of one crate as the type engine reads it. The answers have their places in the source before expansion.
#[derive(Clone, Debug)]
pub struct Source<'a> {
    pub(crate) krate: &'a Crate<'a>,
    /// The tree of each file. It is empty when more than 256 expressions and types nest.
    pub(crate) files: Rc<[Ast<'a>]>,
    pub(crate) edition: Edition,
    /// The number of the source of each file. Files with one path have one number.
    numbers: Rc<[u32]>,
    /// The tokens of each expanded file.
    pub(crate) tokens: Rc<[Option<Tokens<'a>>]>,
    /// The macro calls that the source writes: the file, the first and the last byte.
    calls: Rc<[[usize; 3]]>,
    /// The file after these files.
    pub(crate) draft: Slot<'a>,
}

/// An item with another body than in its crate, as a file of its own.
#[derive(Clone, Debug, Default)]
pub(crate) struct Slot<'a> {
    pub(crate) ast: Rc<Ast<'a>>,
    /// The code whose `cfg` is not true.
    pub(crate) conditions: Rc<[(Range<usize>, Option<bool>)]>,
    /// The first byte of each item here, with its file and its first byte in the crate.
    pub(crate) places: Rc<[(u32, (usize, usize))]>,
    /// The scope of each other item here: that of the module around it.
    pub(crate) scope: Option<usize>,
}

/// The macro calls of the expansion of a crate.
fn calls<'a>(krate: &'a Crate<'_>) -> &'a [Call] {
    krate.expansion().map_or(&[], |e| e.calls())
}

impl<'a> Source<'a> {
    /// The typed trees of a crate, before or after the expansion of its macros.
    #[must_use]
    pub fn new(krate: &'a Crate<'a>) -> Self {
        let written = calls(krate).iter().filter(|c| c.site.context == 0);
        let mut calls: Vec<_> = written
            .map(|c| [c.site.file, c.site.range.start, c.site.range.end])
            .collect();
        calls.sort_unstable();
        let tokens = |path| krate.expansion()?.tokens(path);
        let mut source = Self {
            krate,
            files: krate.files().map(|(_, t)| Ast::new(t).unwrap_or_default()).collect(),
            edition: krate.files().next().map_or(Edition::E2024, |(_, t)| t.edition()),
            numbers: Rc::new([]),
            tokens: krate.files().map(|(path, _)| tokens(path)).collect(),
            calls: calls.into(),
            draft: Slot::default(),
        };
        source.numbers = krate
            .files()
            .map(|(path, _)| source.number(path).unwrap_or(NO))
            .collect();
        source
    }

    /// The path of each file of the crate, also of one that only a macro call declares.
    pub fn files(&self) -> impl Iterator<Item = &'a str> {
        self.krate.files().map(|(path, _)| path)
    }

    /// The number of a source file.
    pub(crate) fn number(&self, path: &str) -> Option<u32> {
        let own = || self.krate.files().position(|(p, _)| p == path);
        self.krate.expansion().map_or_else(own, |e| e.file(path)).map(row)
    }

    /// The place in the source that gives a token. See [`rsc_resolve::expand::Expanded::outer`].
    pub(crate) fn outer<'s>(&'s self, place: &'s Span) -> Option<&'s Span> {
        self.krate.expansion().map_or(Some(place), |e| e.outer(place))
    }

    /// Where the source writes the code at a range of a file: the number of the source file and the range. Code of a
    /// macro has no place. `near` is the first token of the last code.
    pub(crate) fn written(&self, file: u32, lo: u32, hi: u32, near: &mut usize) -> Option<(u32, u32, u32)> {
        let Some(tokens) = self.tokens(file) else {
            return Some((self.numbers[file as usize], lo, hi));
        };
        let (index, at, first) = tokens.at(lo as usize, *near)?;
        *near = index;
        let (_, _, last) = tokens.at((hi as usize).checked_sub(1)?, index)?;
        let own = if first.context == 0 { &first } else { &last };
        // Code that starts or ends inside an expansion starts or ends with the call in the source.
        let call = |place| {
            self.outer(place)
                .filter(|site| site.file == own.file)
                .map(|site| &site.range)
        };
        let start = match first.context {
            // A name in a format string is a part of one token.
            0 => first.range.start + (lo as usize).saturating_sub(at),
            _ => call(&first)?.start,
        };
        let end = match last.context {
            // The delimiters around an expansion have the place of the path of the call.
            0 => {
                let path = [last.file, last.range.start];
                let call = self.calls.binary_search_by_key(&path, |c| [c[0], c[1]]);
                call.map_or(last.range.end, |i| self.calls[i][2])
            }
            _ => call(&last)?.end,
        };
        let one = first.file == last.file || first.context != last.context;
        (own.context == 0 && one && start < end).then(|| (row(own.file), row(start), row(end)))
    }

    /// The names of the macros that the crate defines.
    pub(crate) fn macros(&self) -> Vec<&'a str> {
        let all = (0..).zip(&*self.files);
        let defs = |(file, ast): (u32, &Ast<'a>)| {
            let defs = ast.items.iter().filter(|i| i.form == Form::MacroDef);
            defs.map(|i| self.text(file, i.name)).collect::<Vec<_>>()
        };
        all.flat_map(defs).collect()
    }

    pub(crate) fn ast(&self, file: u32) -> &Ast<'a> {
        self.files.get(file as usize).unwrap_or(&self.draft.ast)
    }

    /// The tokens of an expanded file.
    fn tokens(&self, file: u32) -> Option<Tokens<'a>> {
        self.tokens.get(file as usize).copied().flatten()
    }

    /// The scope that has the names of a place.
    pub(crate) fn names(&self, at: At) -> Option<usize> {
        if (at.file as usize) < self.files.len() {
            return self.krate.scope(at.file as usize, at.start as usize);
        }
        let place = self.draft.places.iter().find(|(start, _)| *start == at.start);
        place.map_or(self.draft.scope, |(_, (file, start))| self.krate.scope(*file, *start))
    }

    /// A name without the `r#` of a raw one.
    pub(crate) fn text(&self, file: u32, (lo, hi): (u32, u32)) -> &'a str {
        let text = str::from_utf8(self.ast(file).text(lo, hi)).unwrap_or("");
        text.strip_prefix("r#").unwrap_or(text)
    }

    /// The name in `a..b` of a node.
    pub(crate) fn name(&self, file: u32, id: Id) -> &'a str {
        let n = self.ast(file).get(id);
        self.text(file, (n.a, n.b))
    }

    /// The first byte in the source of the token at a place. A token of a macro has none.
    pub(crate) fn place(&self, file: u32, at: u32) -> u32 {
        let Some(tokens) = self.tokens(file) else {
            return at;
        };
        let token = tokens.at(at as usize, 0).filter(|(.., span)| span.context == 0);
        token.map_or(NO, |(.., span)| row(span.range.start))
    }

    /// Whether a name can mean a local of its scope. The names that a macro writes and those of its caller are different.
    pub(crate) fn means(&self, file: u32, local: u32, name: u32) -> bool {
        self.tokens(file).is_none()
            || local == NO
            || (self.krate).local_visible(file as usize, local as usize, name as usize)
    }

    /// The integer type of `#[repr(..)]`.
    pub(crate) fn repr(&self, file: u32, id: Id) -> Option<T> {
        let attrs = self.ast(file).attrs(id).iter().map(|x| self.text(file, (x.lo, x.hi)));
        let words = attrs
            .filter(|t| t.contains("repr"))
            .flat_map(|t| t.split(|c: char| !c.is_alphanumeric()));
        words
            .filter_map(primitive)
            .find(|p| (I8..=USIZE).contains(p))
            .map(Terms::prim)
    }

    /// The flags that the attributes of an item give: [`HIDDEN`].
    fn marks(&self, file: u32, id: Id) -> u32 {
        let mut attrs = self.ast(file).attrs(id).iter().filter(|x| x.role == a::Role::Other);
        let hidden = attrs.any(|x| {
            let text = self.text(file, (x.lo, x.hi));
            attribute(text) == "doc" && text.contains("hidden")
        });
        if hidden { HIDDEN } else { 0 }
    }

    /// The attribute that boxes the future of each `async` function of an item.
    fn boxes(&self, file: u32, id: Id) -> Option<&'a str> {
        let attrs = self.ast(file).attrs(id).iter().filter(|x| x.role != a::Role::Doc);
        let mut attrs = attrs.map(|x| self.text(file, (x.lo, x.hi)));
        attrs.find(|text| {
            matches!(
                attribute(text).rsplit("::").next(),
                Some("async_trait" | "async_recursion")
            )
        })
    }

    /// Whether code at a place can name a definition.
    pub(crate) fn sees(&self, at: At, to: Site) -> bool {
        let to = (self.krate).item_at(to.file as usize, self.ast(to.file).lo(to.id) as usize);
        let from = self.names(at).and_then(|scope| self.krate.normal(scope));
        to.zip(from)
            .is_none_or(|(to, from)| self.krate.accessible(from, to.nominal))
    }

    /// The start of the item whose scope has the names of a block with these statements.
    pub(crate) fn scope(&self, at: At, statements: &[Id]) -> Option<u32> {
        let ast = self.ast(at.file);
        let items = statements
            .iter()
            .filter(|k| ast.get(**k).kind == N::StItem && self.on(at.file, **k));
        items.map(|k| ast.lo(*k)).find(|start| {
            let (start, known) = (*start, self.draft.places.iter().any(|(own, _)| own == start));
            (known || (at.file as usize) < self.files.len()) && self.names(At { start, ..at }).is_some()
        })
    }

    /// Whether the statement that ends at a byte has a `;`. The one that the expansion writes after an output does not
    /// count.
    pub(crate) fn ended(&self, file: u32, end: u32) -> bool {
        let last = end as usize - 1;
        self.ast(file).text(end - 1, end) == b";" && !self.tokens(file).is_some_and(|tokens| tokens.ends(last))
    }

    /// Whether the code of a node is active.
    pub(crate) fn on(&self, file: u32, id: Id) -> bool {
        let (n, file) = (self.ast(file).get(id), file as usize);
        let conditions = if file < self.files.len() {
            self.krate.conditional(file)
        } else {
            &self.draft.conditions
        };
        rsc_resolve::active(conditions, &(n.lo as usize..n.hi as usize)) != Some(false)
    }
}

/// Where a path is written: the start of the item for the names, and the item whose parameters are in scope.
#[derive(Clone, Copy, Debug)]
pub(crate) struct At {
    pub(crate) file: u32,
    pub(crate) start: u32,
    pub(crate) d: D,
}

/// The node of a definition of the crate, and the start of its item. An impl of a derive has the node `NONE`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Site {
    pub(crate) d: D,
    pub(crate) file: u32,
    pub(crate) id: Id,
    pub(crate) start: u32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Res {
    Def(D),
    Type(T),
    None,
}

#[derive(Debug)]
pub(crate) struct World<'a> {
    pub(crate) cx: Cx,
    pub(crate) src: &'a Source<'a>,
    /// One for each definition of the crate, from the definition `first`, its root module.
    pub(crate) sites: Vec<Site>,
    first: D,
    /// The definition of each module.
    pub(crate) modules: Map<usize, D>,
    /// The definition of an item or a variant, by file and first byte.
    at: Map<u64, D>,
    /// The parameter or the opaque type of each `impl Trait`, by file and node.
    hidden: Map<u64, T>,
    /// The module whose names each module has.
    pub(crate) prelude: D,
    /// The current code is a body, so an omitted type is a new variable.
    pub(crate) infer: bool,
    /// The types that the code names since the last body, by file and node.
    pub(crate) types: Vec<(u32, Id, T)>,
    /// The function whose output the current type is a part of.
    owner: D,
    /// The flags of each item in the current one: [`FOREIGN`].
    around: u32,
    /// The clauses that give `T::Item` a meaning.
    pub(crate) scope: Rc<[T]>,
    /// The traits of each scope.
    pub(crate) scopes: Map<u64, (Rc<[D]>, bool)>,
}

impl<'a> World<'a> {
    /// The definitions of a crate over the store of the other crates.
    pub(crate) fn new(store: Store, src: &'a Source<'a>) -> Self {
        let mut cx = Cx::new(store);
        let first = cx.s.start();
        let year = ["2015", "2018", "2021", "2024"][src.edition as usize];
        let root = src.krate.library().unwrap_or("std");
        let mut w = Self {
            prelude: cx.s.path(&format!("{root}::prelude::rust_{year}"), false),
            first,
            cx,
            src,
            sites: Vec::new(),
            modules: Map::default(),
            at: Map::default(),
            hidden: Map::default(),
            infer: false,
            types: Vec::new(),
            owner: NO,
            around: 0,
            scope: Rc::new([]),
            scopes: Map::default(),
        };
        w.read();
        w
    }

    /// The same definitions over another source with the same files.
    pub(crate) fn over<'b>(self, src: &'b Source<'b>) -> World<'b> {
        World {
            cx: self.cx,
            src,
            sites: self.sites,
            first: self.first,
            modules: self.modules,
            at: self.at,
            hidden: self.hidden,
            prelude: self.prelude,
            infer: self.infer,
            types: self.types,
            owner: self.owner,
            around: self.around,
            scope: self.scope,
            scopes: self.scopes,
        }
    }

    pub(crate) fn site(&self, d: D) -> Option<Site> {
        self.sites
            .get(d.checked_sub(self.first)? as usize)
            .copied()
            .filter(|s| s.id != NONE)
    }

    /// Use the where clauses of an item.
    pub(crate) fn enter(&mut self, d: D) {
        self.cx.enter(d);
        self.scope = self.cx.env.clone();
    }

    pub(crate) fn make(&mut self, kind: K, raw: &[u32], args: &[T]) -> T {
        self.cx.s.t.make(kind, raw, args)
    }

    pub(crate) fn tuple(&mut self, parts: &[T]) -> T {
        self.make(K::Tuple, &[], parts)
    }

    fn read(&mut self) {
        let src = self.src;
        for (module, name) in std::iter::once((0, "crate")).chain(src.krate.modules()) {
            let parent = src.krate.parent(module).and_then(|m| self.modules.get(&m));
            let mut def = Def::new(Kind::Mod, self.cx.s.names.add(name), parent.copied().unwrap_or(NO));
            def.flags = LOCAL;
            let d = self.define(def, 0, NONE, 0);
            self.modules.insert(module, d);
        }
        for (file, ast) in (0..).zip(&*src.files) {
            let blocks = (0..a::pos(ast.nodes.len())).filter(|id| matches!(ast.get(*id).kind, N::Block | N::File));
            blocks
                .flat_map(|id| ast.kids(id))
                .for_each(|item| self.collect(file, *item, NO));
        }
        let all = self.modules.len()..self.sites.len();
        all.clone().for_each(|i| self.parameters(self.sites[i]));
        // `T::Item` needs the clauses of `T`, so each round reads one more level.
        for _ in 0..3 {
            all.clone().for_each(|i| self.header(self.sites[i]));
        }
        // A derive needs the types of the fields, which come after their type.
        all.rev().for_each(|i| self.facts(self.sites[i]));
        self.cx.s.index();
    }

    fn define(&mut self, def: Def, file: u32, id: Id, start: u32) -> D {
        let d = self.cx.s.define(def);
        self.sites.push(Site { d, file, id, start });
        d
    }

    /// Add an item, a member, a field or a variant. Without a parent, its module holds it.
    fn add(&mut self, kind: Kind, file: u32, name: (u32, u32), parent: D, id: Id, start: u32) -> D {
        let mut def = Def::new(kind, self.cx.s.names.add(self.src.text(file, name)), parent);
        (def.flags, def.place) = (LOCAL | self.around, self.src.place(file, name.0));
        let (krate, at) = (self.src.krate, (file as usize, self.src.ast(file).lo(id) as usize));
        if krate
            .item_at(at.0, at.1)
            .is_some_and(|item| item.nominal == Visibility::Public)
        {
            def.flags |= PUBLIC;
        }
        if parent == NO {
            let module = krate.scope(at.0, at.1).and_then(|scope| krate.normal(scope));
            def.parent = module.map_or(NO, |module| self.modules.get(&module).copied().unwrap_or(NO));
        }
        self.define(def, file, id, start)
    }

    fn members(&mut self, d: D, items: &[D]) {
        self.cx.s.change(d).items = self.cx.s.add_list(items);
        if matches!(self.cx.s.kind(d), Kind::Enum | Kind::Trait) {
            self.cx.s.name_items(d);
        }
    }

    fn fields(&mut self, file: u32, id: Id, d: D, start: u32) {
        let src = self.src;
        let (ast, mut items) = (src.ast(file), Vec::new());
        for (i, &f) in ast.kids(id).iter().enumerate().filter(|(_, f)| src.on(file, **f)) {
            let n = ast.get(f);
            let field = self.add(Kind::Field, file, (n.a, n.b), d, f, start);
            if n.a == n.b {
                self.cx.s.change(field).name = self.cx.s.names.add(&i.to_string());
            }
            items.push(field);
        }
        self.cx.s.change(d).flags |= match ast.item_of(id).open {
            0 => UNIT,
            open if ast.text(open, open + 1) == b"(" => TUPLE,
            _ => 0,
        };
        self.members(d, &items);
    }

    fn collect(&mut self, file: u32, id: Id, parent: D) {
        let (src, around) = (self.src, self.around);
        if src.ast(file).get(id).kind == N::StItem && src.on(file, id) {
            self.collect_item(file, id, parent);
            self.around = around;
        }
    }

    fn collect_item(&mut self, file: u32, id: Id, parent: D) {
        let src = self.src;
        let ast = src.ast(file);
        let (it, start, kids) = (ast.item_of(id), ast.lo(id), ast.kids(id));
        let kind = match it.form {
            Form::Fn => Kind::Fn,
            Form::Struct if ast.text(it.keyword.0, it.keyword.1) == b"union" => Kind::Union,
            Form::Struct => Kind::Struct,
            Form::Enum => Kind::Enum,
            Form::Impl => Kind::Impl,
            Form::Trait | Form::TraitAlias => Kind::Trait,
            Form::TypeAlias => Kind::Type,
            Form::Const => Kind::Const,
            Form::MacroDef => Kind::Macro,
            Form::Mod | Form::Foreign => {
                let module = (src.krate).module_at(file as usize, start as usize);
                if let Some(&d) = module.and_then(|module| self.modules.get(&module)) {
                    self.cx.s.change(d).flags |= src.marks(file, id);
                }
                self.around |= if it.form == Form::Foreign { FOREIGN } else { 0 };
                return kids.iter().for_each(|k| self.collect(file, *k, NO));
            }
            _ => return,
        };
        let d = self.add(kind, file, it.name, parent, id, start);
        self.cx.s.change(d).flags |= src.marks(file, id);
        self.at.insert(pair(file, start), d);
        let gains = matches!(kind, Kind::Struct | Kind::Union | Kind::Enum | Kind::Trait);
        // A derive marks its type later, and `async_trait` adds no impl.
        let unknown = src.krate.rewritten().get(&(file as usize, start as usize));
        let open = gains && unknown.is_some_and(|(_, derive)| !derive) && src.boxes(file, id).is_none();
        self.cx.s.change(d).flags |= if open { OPEN } else { 0 };
        match kind {
            Kind::Struct | Kind::Union => self.fields(file, id, d, start),
            Kind::Enum => {
                let mut items = Vec::new();
                for &v in kids.iter().filter(|v| src.on(file, **v)) {
                    let variant = self.add(Kind::Variant, file, ast.item_of(v).name, d, v, start);
                    self.at.insert(pair(file, ast.lo(v)), variant);
                    self.fields(file, v, variant, start);
                    items.push(variant);
                }
                self.members(d, &items);
            }
            Kind::Impl | Kind::Trait => {
                let mut items = Vec::new();
                for &k in kids {
                    let next = self.cx.s.count();
                    self.collect(file, k, d);
                    items.extend((self.cx.s.count() > next).then_some(next));
                }
                self.members(d, &items);
            }
            Kind::Fn if kids.first().is_some_and(|k| ast.get(*k).kind == N::SelfParam) => {
                self.cx.s.change(d).flags |= METHOD;
            }
            _ => {}
        }
    }

    /// Each `impl Trait` below some nodes. An inner one comes first.
    fn impls(ast: &Ast<'_>, list: &[Id], out: &mut Vec<Id>) {
        for &id in list.iter().filter(|id| **id != NONE) {
            Self::impls(ast, ast.kids(id), out);
            out.extend((ast.get(id).kind == N::TyImpl).then_some(id));
        }
    }

    /// The generic parameters of an item that are no lifetimes.
    fn generics(&self, file: u32, generics: Id) -> impl Iterator<Item = Id> + use<'a> {
        let (src, ast) = (self.src, self.src.ast(file));
        let list = if generics == NONE { &[] } else { ast.kids(generics) }.iter().copied();
        let real = move |p: Id| ast.get(p).kind == N::GenParam && !src.name(file, p).starts_with('\'');
        list.filter(move |p| real(*p) && src.on(file, *p))
    }

    fn parameters(&mut self, site: Site) {
        let kind = self.cx.s.kind(site.d);
        if kind == Kind::Field {
            return;
        }
        let up = self.cx.holder(site.d);
        let before = if up == NO { 0 } else { row(self.cx.s.arity(up)) };
        let (src, mut list) = (self.src, Vec::new());
        let ast = src.ast(site.file);
        if kind == Kind::Trait {
            list.extend([self.cx.s.names.add("Self"), 0, NO]);
        }
        for p in self.generics(site.file, ast.item_of(site.id).generics) {
            let name = self.cx.s.names.add(src.name(site.file, p));
            list.extend([name, (ast.get(p).flags & a::CONST != 0).into(), NO]);
        }
        if kind == Kind::Fn {
            let (mut found, name) = (Vec::new(), self.cx.s.names.add("impl Trait"));
            Self::impls(ast, ast.kids(site.id), &mut found);
            for id in found {
                let param = self.make(K::Param, &[before + row(list.len() / 3), name], &[]);
                self.hidden.insert(pair(site.file, id), param);
                list.extend([name, 2, NO]);
            }
        }
        let list = self.cx.s.add_list(&list);
        let generics = ast.item_of(site.id).generics;
        let all = if generics == NONE { &[] } else { ast.kids(generics) };
        let names = all
            .iter()
            .map(|p| src.name(site.file, *p))
            .filter(|name| name.starts_with('\''));
        let lifetimes = names
            .filter(|name| kind != Kind::Fn || self.is_early(site, name))
            .count();
        let def = self.cx.s.change(site.d);
        (def.before, def.generics) = (before, list);
        def.flags |= row(lifetimes.min(3)) * LIFETIME;
    }

    /// Whether a bound of a function names a lifetime, or only the result does. rustc counts only such a lifetime as a
    /// generic parameter of the function.
    fn is_early(&self, site: Site, name: &str) -> bool {
        let ast = self.src.ast(site.file);
        let it = ast.item_of(site.id);
        let uses = |id: Id| {
            let n = if id == NONE { return 0 } else { ast.get(id) };
            let parts = self.src.text(site.file, (n.lo, n.hi)).split(name).skip(1);
            parts
                .filter(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
                .count()
        };
        let sum = |kind: N| {
            ast.kids(site.id)
                .iter()
                .filter(|k| ast.get(**k).kind == kind)
                .map(|k| uses(*k))
                .sum::<usize>()
        };
        uses(it.generics) > 1 || sum(N::Where) > 0 || uses(it.ty) > 0 && sum(N::FnParam) + sum(N::SelfParam) == 0
    }

    /// The clauses of an item, and the self type and the trait of an impl.
    fn header(&mut self, site: Site) {
        let (src, kind, d) = (self.src, self.cx.s.kind(site.d), site.d);
        if matches!(kind, Kind::Field | Kind::Variant) {
            return;
        }
        let at = At {
            file: site.file,
            start: site.start,
            d,
        };
        self.scope = self.cx.scope(d);
        let ast = src.ast(site.file);
        let (it, mut out) = (ast.item_of(site.id), Vec::new());
        let above = self.cx.holder(d);
        if kind == Kind::Type && above == NO && it.ty != NONE {
            // An impl can name its type by an alias.
            self.cx.s.change(d).ty = self.ty(at, it.ty);
        }
        if kind == Kind::Impl {
            let ty = self.ty(at, it.ty);
            let alias = self.cx.s.t.kind(ty) == K::Alias && self.cx.holder(self.cx.s.t.def(ty)) == NO;
            let ty = if alias { self.cx.normal(ty) } else { ty };
            self.cx.s.change(d).ty = ty;
            if it.of != NONE {
                self.trait_clauses(at, ty, it.of, &mut out);
                let of = out.first().copied().unwrap_or(NO);
                let def = self.cx.s.change(d);
                def.of = of;
                def.flags |= if it.has(word::NOT) { NEGATIVE } else { 0 } | if of == NO { DARK } else { 0 };
                out.clear();
            }
        }
        let (own, is_trait) = (self.cx.own_args(d), usize::from(kind == Kind::Trait));
        let first = self.cx.s.def(d).before as usize + is_trait;
        let mut relaxed: Vec<T> = Vec::new();
        for ((i, p), &this) in self.generics(site.file, it.generics).enumerate().zip(&own[first..]) {
            let [bounds, _, default] = [0, 1, 2].map(|i| ast.kid(p, i));
            let constant = ast.get(p).flags & a::CONST != 0;
            if constant || bounds != NONE && self.bounds(at, this, ast.kids(bounds), &mut out) {
                relaxed.push(this);
            }
            if default != NONE {
                let default = if constant {
                    self.constant(at, default)
                } else {
                    self.ty(at, default)
                };
                self.cx.s.set_default(d, i + is_trait, default);
            }
        }
        for preds in [it.preds, it.preds_after].into_iter().filter(|p| *p != NONE) {
            for &p in ast.kids(preds).iter().filter(|p| ast.get(**p).kind == N::Pred) {
                let kids = ast.kids(p);
                if ast.get(kids[0]).kind != N::Lifetime {
                    let this = self.ty(at, kids[0]);
                    if self.bounds(at, this, &kids[1 + ast.get(p).a as usize..], &mut out) {
                        relaxed.push(this);
                    }
                }
            }
        }
        if kind == Kind::Fn {
            let mut found = Vec::new();
            Self::impls(ast, ast.kids(site.id), &mut found);
            for id in found {
                let this = self.hidden[&pair(site.file, id)];
                if self.bounds(at, this, ast.kids(id), &mut out) {
                    relaxed.push(this);
                }
            }
        }
        // A trait is not `Sized`. Each other parameter is, without `?Sized`.
        for &p in own.iter().skip(first).filter(|p| !relaxed.contains(p)) {
            out.push(self.cx.is(self.cx.k.sized, &[p]));
        }
        out.retain(|c| !self.cx.s.t.has(self.cx.this_of(*c), ERROR));
        self.cx.s.change(d).clauses = self.cx.s.add_list(&out);
        let this = match kind {
            Kind::Trait => own[0],
            Kind::Type if above != NO && self.cx.s.kind(above) == Kind::Trait => self.make(K::Alias, &[d], &own),
            _ => return,
        };
        let mut list = Vec::new();
        let sized = it.bounds == NONE || !self.bounds(at, this, ast.kids(it.bounds), &mut list);
        if sized && kind == Kind::Type {
            list.push(self.cx.is(self.cx.k.sized, &[this]));
        }
        if kind == Kind::Trait {
            // `where Self: Other` makes `Other` a supertrait.
            list.extend(
                out.into_iter()
                    .filter(|c| self.cx.s.t.kind(*c) == K::Is && self.cx.this_of(*c) == this),
            );
        }
        self.cx.s.change(d).bounds = self.cx.s.add_list(&list);
    }

    /// The types of an item.
    fn facts(&mut self, site: Site) {
        let (src, def) = (self.src, *self.cx.s.def(site.d));
        let ast = src.ast(site.file);
        let mut at = At {
            file: site.file,
            start: site.start,
            d: site.d,
        };
        if def.kind == Kind::Field {
            let up = self.cx.s.def(def.parent);
            at.d = if up.kind == Kind::Variant {
                up.parent
            } else {
                def.parent
            };
            self.scope = self.cx.scope(at.d);
            self.cx.s.change(site.d).ty = self.ty(at, ast.kid(site.id, 1));
            return;
        }
        let it = ast.item_of(site.id);
        self.scope = self.cx.scope(site.d);
        if def.parent != NO && self.cx.s.kind(def.parent) == Kind::Impl {
            let of = self.cx.s.def(def.parent).of;
            if of != NO {
                let of = self.cx.s.t.def(of);
                self.cx.s.change(site.d).of = self.cx.s.children(of, def.name).map_or(NO, |[item, _]| item);
            }
        }
        let default;
        let ty = match def.kind {
            Kind::Type | Kind::Const => {
                default = it.ty != NONE && def.kind == Kind::Type || it.value != NONE;
                if it.ty == NONE { NO } else { self.ty(at, it.ty) }
            }
            Kind::Fn => {
                default = it.body != NONE;
                self.function(site, at)
            }
            Kind::Struct | Kind::Union | Kind::Enum => return self.derives(site, at),
            _ => return,
        };
        let def = self.cx.s.change(site.d);
        def.ty = ty;
        def.flags |= if default { DEFAULT } else { 0 };
    }

    /// The type of a function.
    fn function(&mut self, site: Site, at: At) -> T {
        let (src, ast) = (self.src, self.src.ast(site.file));
        let (it, this) = (ast.item_of(site.id), self.this(site.d));
        let mut parts = vec![Terms::UNIT];
        for &p in ast.kids(site.id).iter().filter(|p| src.on(site.file, **p)) {
            let (n, t) = (ast.get(p), ast.kids(p).last().copied().unwrap_or(NONE));
            parts.push(match n.kind {
                N::SelfParam if t == NONE && n.flags & a::REF != 0 => {
                    self.cx.s.t.reference(n.flags & a::MUT != 0, this)
                }
                N::SelfParam if t == NONE => this,
                N::SelfParam | N::FnParam => self.ty(at, t),
                _ => continue,
            });
        }
        if it.ty != NONE {
            self.owner = site.d;
            parts[0] = self.ty(at, it.ty);
            self.owner = NO;
        }
        if it.has(word::ASYNC) {
            let k = self.cx.k;
            let up = self.site(self.cx.s.def(site.d).parent);
            let boxes = [Some(site), up].into_iter().flatten();
            let boxes = boxes.filter_map(|s| src.boxes(s.file, s.id)).next();
            let (this, d) = if boxes.is_some() {
                (Terms::THIS, NO)
            } else {
                self.opaque(site.d)
            };
            // The clauses of the future that the function gives.
            let mut clauses = vec![
                self.cx.is(k.future, &[this]),
                self.make(K::Gives, &[k.future_output], &[parts[0], this]),
            ];
            parts[0] = if let Some(attribute) = boxes {
                if !attribute.contains("?Send") {
                    let send = self.cx.s.path("core::marker::Send", false);
                    clauses.push(self.cx.is(send, &[this]));
                }
                let (future, global) = (self.object(clauses), self.make(K::Adt, &[k.global], &[]));
                let boxed = self.make(K::Adt, &[k.boxed], &[future, global]);
                self.make(K::Adt, &[k.pin], &[boxed])
            } else {
                clauses.push(self.cx.is(k.sized, &[this]));
                self.cx.s.change(d).bounds = self.cx.s.add_list(&clauses);
                this
            };
        }
        let foreign = self.cx.s.flag(site.d, FOREIGN) && !it.has(word::SAFE);
        self.make(K::FnPtr, &[(it.has(word::UNSAFE) || foreign).into()], &parts)
    }

    /// A new opaque type of a function.
    fn opaque(&mut self, of: D) -> (T, D) {
        let args = self.cx.own_args(of);
        let mut def = Def::new(Kind::Opaque, NO, of);
        (def.flags, def.before) = (LOCAL, row(args.len()));
        let d = self.define(def, 0, NONE, 0);
        (self.make(K::Alias, &[d], &args), d)
    }

    /// The associated types of a parameter in a type, such as `T::Item`.
    fn projections(&self, t: T, out: &mut Vec<T>) {
        if t == NO {
            return;
        }
        let terms = &self.cx.s.t;
        let above = |t: T| {
            let named = terms.kind(t) == K::Alias && self.cx.s.kind(terms.def(t)) == Kind::Type;
            (named && self.cx.holder(terms.def(t)) != NO).then(|| terms.arg(t, 0))
        };
        let root = std::iter::successors(Some(t), |t| above(*t)).last();
        if root != Some(t) && root.is_some_and(|t| terms.kind(t) == K::Param) {
            out.push(t);
        } else {
            terms.args(t).iter().for_each(|t| self.projections(*t, out));
        }
    }

    /// The impls that `#[derive]` adds.
    fn derives(&mut self, site: Site, at: At) {
        let src = self.src;
        let ast = src.ast(site.file);
        let derives = ast
            .attrs(site.id)
            .iter()
            .filter(|x| x.role == a::Role::Derive && x.meta != NONE);
        for &m in derives.flat_map(|x| ast.kids(x.meta)) {
            let names = src.name(site.file, m).split("::").map(str::trim);
            let names: Vec<&str> = names.filter(|n| !n.is_empty()).collect();
            let of = match self.resolve(at, &names, false) {
                (Res::Def(d), n) if n == names.len() && self.cx.s.kind(d) == Kind::Trait => d,
                // The prelude names only the macro of `Debug` and `Hash`.
                _ => match src.krate.named(at.file as usize, at.start as usize, &names, false) {
                    Some(Named::Free | Named::Glob(_)) => {
                        let path = DERIVED.iter().find(|p| p.rsplit("::").next() == names.last().copied());
                        path.map_or(NO, |path| self.cx.s.path(path, false))
                    }
                    _ => NO,
                },
            };
            if of == NO {
                self.cx.s.change(site.d).flags |= OPEN;
                continue;
            }
            let (this, own) = (self.cx.adt_of(site.d), *self.cx.s.def(site.d));
            let mut def = Def::new(Kind::Impl, NO, NO);
            (def.flags, def.generics, def.ty, def.clauses) = (LOCAL, own.generics, this, own.clauses);
            if of == self.cx.s.path("core::cmp::PartialEq", false) {
                let structural = self.cx.s.path("core::marker::StructuralPartialEq", false);
                def.of = self.cx.is(structural, &[this]);
                self.define(def, 0, NONE, 0);
            }
            // Each generic type gets the bound, and each field type such as `T::Item`. A constant has none.
            let generics = self.cx.s.list(own.generics).as_chunks().0.to_vec();
            let params = self.cx.own_args(site.d).into_iter().zip(generics);
            let mut bound: Vec<T> = params.filter(|(_, [_, flag, _])| *flag != 1).map(|p| p.0).collect();
            let parts = (site.d + 1..self.cx.s.count()).map(|d| *self.cx.s.def(d));
            for part in parts.take_while(|part| matches!(part.kind, Kind::Field | Kind::Variant)) {
                self.projections(part.ty, &mut bound);
            }
            let mut clauses = self.cx.s.list(own.clauses).to_vec();
            clauses.extend(bound.into_iter().map(|t| self.cx.is(of, &vec![t; self.cx.s.arity(of)])));
            def.of = self.cx.is(of, &vec![this; self.cx.s.arity(of)]);
            def.clauses = self.cx.s.add_list(&clauses);
            self.define(def, 0, NONE, 0);
        }
    }

    // Names.

    /// The type `Self` in an item.
    pub(crate) fn this(&mut self, mut d: D) -> T {
        while d != NO {
            match self.cx.s.kind(d) {
                Kind::Impl => return self.cx.s.def(d).ty,
                Kind::Trait => return self.cx.own_args(d)[0],
                Kind::Struct | Kind::Union | Kind::Enum => return self.cx.adt_of(d),
                _ => d = self.cx.holder(d),
            }
        }
        Terms::ERROR
    }

    /// The generic parameter with a name of an item or of its holders.
    pub(crate) fn param(&mut self, mut d: D, name: &str) -> Option<T> {
        let name = self.cx.s.names.find(name)?;
        while d != NO {
            let def = *self.cx.s.def(d);
            let mut own = self.cx.s.list(def.generics).iter().step_by(3);
            if let Some(i) = own.position(|n| *n == name) {
                return Some(self.make(K::Param, &[def.before + row(i), name], &[]));
            }
            d = self.cx.holder(d);
        }
        None
    }

    /// The definition of an item or a variant of the crate, by its first byte.
    pub(crate) fn local(&self, file: usize, start: usize) -> D {
        self.at.get(&pair(row(file), row(start))).copied().unwrap_or(NO)
    }

    pub(crate) fn definition(&self, named: &Named) -> D {
        match named {
            Named::Local(f, s) => self.local(*f, *s),
            Named::Foreign(path) => self.cx.s.path(path, false),
            _ => NO,
        }
    }

    /// Each definition that a name of a scope gives, also a module and a macro.
    pub(crate) fn named(&self, named: &Named) -> Vec<D> {
        let module = match named {
            Named::Foreign(path) => return self.cx.s.paths(path),
            Named::Local(file, start) => self.src.krate.module_at(*file, *start),
            _ => None,
        };
        let d = module.map_or_else(|| self.definition(named), |module| self.modules[&module]);
        Some(d).filter(|d| *d != NO).into_iter().collect()
    }

    /// Give each module that another crate can name the names that it can use there.
    fn exports(&mut self) {
        let krate = self.src.krate;
        let (mut queue, mut seen, mut open) = (vec![0], vec![0], krate.open());
        while let Some(module) = queue.pop() {
            let (mut items, mut globs) = (Vec::new(), Vec::new());
            for (name, named) in krate.exports(module) {
                let found = match &named {
                    Named::Foreign(path) if name == "*" => {
                        open |= self.lacks(path);
                        globs.push(self.cx.s.path(path, false));
                        continue;
                    }
                    Named::Local(file, start) => {
                        let module = krate.module_at(*file, *start);
                        if let Some(m) = module.filter(|m| !seen.contains(m)) {
                            seen.push(m);
                            queue.push(m);
                        }
                        let found = self.named(&named);
                        if let [d] = found[..]
                            && self.cx.s.kind(d) == Kind::Macro
                        {
                            let rules = self.site(d).and_then(|site| self.src.rules(site));
                            let rules = rules.map_or(NO, |rules| self.cx.s.names.add(&rules));
                            self.cx.s.change(d).of = rules;
                        }
                        found
                    }
                    named => self.named(named),
                };
                open |= found.is_empty() && matches!(&named, Named::Foreign(path) if self.lacks(path));
                let name = self.cx.s.names.add(name);
                items.extend(found.into_iter().map(|d| [name, d]));
            }
            let own: Vec<S> = items.iter().map(|item| item[0]).collect();
            for glob in globs.into_iter().filter(|d| *d != NO) {
                let all: Vec<[u32; 2]> = match self.cx.s.kind(glob) {
                    Kind::Mod => self.cx.s.items(glob).as_chunks().0.to_vec(),
                    _ => self
                        .cx
                        .s
                        .items(glob)
                        .iter()
                        .map(|d| [self.cx.s.def(*d).name, *d])
                        .collect(),
                };
                items.extend(all.into_iter().filter(|item| !own.contains(&item[0])));
            }
            // A tuple struct is a type and a value.
            items.sort_unstable();
            items.dedup();
            if let Some(&d) = self.modules.get(&module) {
                self.cx.s.change(d).items = self.cx.s.add_list(items.as_flattened());
            }
        }
        self.cx.s.change(self.first).flags |= if open { OPEN } else { 0 };
    }

    /// The record of the crate with a name. It changes no answer of the solver.
    pub(crate) fn record(&mut self, name: &str) -> Result<Vec<u8>, BadRecord> {
        // Only the record gives a module of the crate the names that another crate can use.
        let modules: Vec<_> = self.modules.values().map(|d| (*d, *self.cx.s.def(*d))).collect();
        self.exports();
        let (name, edition) = (self.cx.s.names.add(name), self.src.edition as u32);
        let root = self.cx.s.change(self.first);
        (root.name, root.flags) = (name, root.flags | (edition * LIFETIME));
        let record = self.cx.s.export(self.first);
        modules.into_iter().for_each(|(d, def)| *self.cx.s.change(d) = def);
        record
    }

    /// The longest start of a path that names one thing, with its length.
    pub(crate) fn resolve(&mut self, at: At, names: &[&str], last: bool) -> (Res, usize) {
        let Some(&first) = names.first() else {
            return (Res::None, 0);
        };
        if first == "Self" {
            let this = self.this(at.d);
            return (Res::Type(if self.infer { self.cx.normal(this) } else { this }), 1);
        }
        if let Some(p) = self.param(at.d, first) {
            return (Res::Type(p), 1);
        }
        let (krate, scope) = (self.src.krate, self.src.names(at));
        let look = |path: &[&str], value| krate.named_in(scope?, path, value);
        for n in (1..=names.len()).rev() {
            let (path, value) = (&names[..n], last && n == names.len());
            let mut named = look(path, value);
            if value && !matches!(named, Some(Named::Local(..) | Named::Foreign(_))) {
                // The constructor of a tuple struct has the name of its type.
                let ty = look(path, false);
                let own = match ty {
                    Some(Named::Local(f, s)) => self.local(f, s),
                    _ => NO,
                };
                if own != NO && self.cx.s.flag(own, TUPLE | UNIT) {
                    named = ty;
                }
            }
            let mut known = matches!(named, Some(Named::Local(..) | Named::Free));
            let mut d = match named {
                Some(Named::Local(f, s)) => self.local(f, s),
                // `use alloc::alloc::alloc` names a function, so `alloc::` stays the crate.
                Some(Named::Foreign(path)) => match self.cx.s.path(&path, value) {
                    NO if n > 1 => self.cx.s.path(&names[..n].join("::"), value),
                    d => d,
                },
                Some(Named::Free) => self.cx.s.child(self.prelude, first, value),
                Some(Named::Glob(_)) => {
                    let globs: Vec<D> = krate.globs_in(scope).map(|g| self.cx.s.path(g, false)).collect();
                    // A module that is not known can have the name, so the prelude does not decide it.
                    known = !globs.contains(&NO);
                    let prelude = known.then_some(self.prelude);
                    let mut found = (globs.into_iter().chain(prelude)).map(|m| self.cx.s.child(m, first, value));
                    found.find(|d| *d != NO).unwrap_or(NO)
                }
                None => NO,
            };
            // A name that is not known can be a module such as `std::str`.
            let guess = n == 1 && d == NO && !known && PRIMS.contains(&first);
            if guess {
                d = self.cx.s.path(&format!("std::{first}"), false);
            }
            // A glob import gives only the first module of a path.
            let mut end = n;
            while d != NO
                && self.cx.s.kind(d) == Kind::Mod
                && let Some(name) = names.get(end)
                && let next = self.cx.s.child(d, name, last && end + 1 == names.len())
                && next != NO
            {
                (d, end) = (next, end + 1);
            }
            let primitive = d == NO
                || match self.cx.s.kind(d) {
                    // `use std::str` does not hide the primitive type, but the items of the module come first.
                    Kind::Mod => end == 1 && PRIMS.contains(&first),
                    // `std::i32::MAX` has the type of `i32::MAX`.
                    Kind::Const => guess,
                    _ => false,
                };
            if !primitive {
                return if guess { (Res::None, 0) } else { (Res::Def(d), end) };
            }
        }
        primitive(first).map_or((Res::None, 0), |p| (Res::Type(Terms::prim(p)), 1))
    }

    /// Whether a crate is not known, or can have more items than its record.
    fn lacks(&self, path: &str) -> bool {
        let root = self.cx.s.path(path.split("::").next().unwrap_or(path), false);
        root == NO || self.cx.s.flag(root, OPEN)
    }

    /// Whether a trait that is not known can be in scope at a place, or a trait can have an impl that is not known.
    pub(crate) fn open(&self, at: At) -> bool {
        let (krate, scope) = (self.src.krate, self.src.names(at));
        let unknown = |n: &Named| matches!(n, Named::Foreign(path) if self.definition(n) == NO && self.lacks(path));
        krate.open() || krate.visible(scope).any(unknown) || krate.globs_in(scope).any(|g| self.lacks(g))
    }

    /// The traits that a method call can use.
    pub(crate) fn traits(&self, at: At) -> Vec<D> {
        let (krate, scope) = (self.src.krate, self.src.names(at));
        let mut out: Vec<D> = krate.visible(scope).map(|n| self.definition(n)).collect();
        let globs = krate.globs_in(scope).map(|g| self.cx.s.path(g, false));
        for module in globs.chain([self.prelude]).filter(|m| *m != NO) {
            out.extend(self.cx.s.items(module).iter().skip(1).step_by(2));
        }
        out.retain(|d| *d != NO && self.cx.s.kind(*d) == Kind::Trait);
        out.sort_unstable();
        out.dedup();
        out
    }

    // Types.

    pub(crate) fn ty(&mut self, at: At, id: Id) -> T {
        if id == NONE {
            return Terms::ERROR;
        }
        let t = self.named_ty(at, id);
        self.types.push((at.file, id, t));
        t
    }

    fn named_ty(&mut self, at: At, id: Id) -> T {
        let ast = self.src.ast(at.file);
        let (n, kids) = (ast.get(id), ast.kids(id));
        match n.kind {
            N::Path => self.path_ty(at, id),
            N::TyRef | N::TyPtr => {
                let (kind, inner) = (if n.kind == N::TyRef { K::Ref } else { K::Ptr }, self.ty(at, kids[0]));
                self.make(kind, &[(n.flags & a::MUT != 0).into()], &[inner])
            }
            N::TySlice => {
                let inner = self.ty(at, kids[0]);
                self.make(K::Slice, &[], &[inner])
            }
            N::TyArray => {
                let parts = [self.ty(at, kids[0]), self.constant(at, kids[1])];
                self.make(K::Array, &[], &parts)
            }
            N::TyTup => {
                let parts: Vec<T> = kids.iter().map(|k| self.ty(at, *k)).collect();
                self.tuple(&parts)
            }
            N::TyParen | N::TyUnsafe | N::ArgType => self.ty(at, kids[0]),
            N::TyNever => Terms::prim(NEVER),
            N::TyInfer if self.infer => self.cx.var(),
            N::TyFn => {
                let mut parts = vec![if kids[0] == NONE {
                    Terms::UNIT
                } else {
                    self.ty(at, kids[0])
                }];
                for &p in &ast.binder_of(id).1[1..] {
                    let p = if ast.get(p).kind == N::FnParam {
                        ast.kid(p, 1)
                    } else {
                        p
                    };
                    if ast.get(p).kind != N::TyVariadic {
                        parts.push(self.ty(at, p));
                    }
                }
                self.make(K::FnPtr, &[(n.flags & a::UNSAFE != 0).into()], &parts)
            }
            N::TyDyn | N::TyBounds => {
                let mut out = Vec::new();
                self.bounds(at, Terms::THIS, kids, &mut out);
                // Each bound that is no lifetime gives a clause, or the type is not known.
                let bounds = kids.iter().filter(|k| ast.get(**k).kind != N::Lifetime).count();
                let known = out.iter().filter(|c| self.cx.s.t.kind(**c) == K::Is).count();
                if known < bounds { Terms::ERROR } else { self.object(out) }
            }
            N::TyImpl => {
                let key = pair(at.file, id);
                if let Some(t) = self.hidden.get(&key) {
                    return *t;
                }
                if self.owner == NO {
                    return Terms::ERROR;
                }
                let (alias, d) = self.opaque(self.owner);
                self.hidden.insert(key, alias);
                let mut out = Vec::new();
                if !self.bounds(at, alias, kids, &mut out) {
                    out.push(self.cx.is(self.cx.k.sized, &[alias]));
                }
                self.cx.s.change(d).bounds = self.cx.s.add_list(&out);
                alias
            }
            _ => Terms::ERROR,
        }
    }

    /// A `dyn` type: the principal trait, the values, then the auto traits.
    fn object(&mut self, mut clauses: Vec<T>) -> T {
        let s = &self.cx.s;
        clauses.sort_by_key(|c| {
            let d = s.t.def(*c);
            let rank = match s.t.kind(*c) {
                K::Gives => 1,
                _ if s.flag(d, AUTO) => 2,
                _ => 0,
            };
            (rank, d)
        });
        clauses.dedup();
        if clauses.is_empty() {
            Terms::ERROR
        } else {
            self.make(K::Dyn, &[], &clauses)
        }
    }

    /// Add the clauses of some bounds. The result is true for `?Sized`.
    fn bounds(&mut self, at: At, this: T, list: &[Id], out: &mut Vec<T>) -> bool {
        let ast = self.src.ast(at.file);
        let mut relaxed = false;
        for &b in list {
            let n = ast.get(b);
            match n.kind {
                N::TyBounds => relaxed |= self.bounds(at, this, ast.kids(b), out),
                N::Bound if ast.text(n.a, n.b).contains(&b'?') => relaxed = true,
                N::Bound => self.trait_clauses(at, this, ast.kid(b, 0), out),
                N::Path => self.trait_clauses(at, this, b, out),
                _ => {}
            }
        }
        relaxed
    }

    /// The names of a path.
    pub(crate) fn names(&self, file: u32, path: Id) -> Vec<&'a str> {
        self.src
            .ast(file)
            .kids(path)
            .iter()
            .map(|s| self.src.name(file, *s))
            .collect()
    }

    fn trait_clauses(&mut self, at: At, this: T, path: Id, out: &mut Vec<T>) {
        let ast = self.src.ast(at.file);
        if ast.get(path).kind != N::Path {
            return;
        }
        let names = self.names(at.file, path);
        let (Res::Def(of), n) = self.resolve(at, &names, false) else {
            return;
        };
        if n < names.len() || self.cx.s.kind(of) != Kind::Trait {
            return;
        }
        let seg = ast.kid(path, n - 1);
        let args = self.args(at, of, seg, vec![this], false);
        let clause = self.cx.is(of, &args);
        out.push(clause);
        if ast.get(seg).flags & a::PAREN != 0 && !self.cx.calls_async(of) {
            let output = ast.kid(seg, 0);
            let output = if output == NONE {
                Terms::UNIT
            } else {
                self.ty(at, output)
            };
            out.push(self.make(K::Gives, &[self.cx.k.fn_output], &[output, args[0], args[1]]));
        }
        for &b in ast.kids(seg).iter().filter(|b| **b != NONE) {
            let kind = ast.get(b).kind;
            if !matches!(kind, N::BindEq | N::BindBound) {
                continue;
            }
            let name = ast.kid(b, 0);
            let name = if ast.get(name).kind == N::Path {
                ast.kid(name, 0)
            } else {
                name
            };
            let Some((item, args)) = self.item(&[clause], NO, self.src.name(at.file, name)) else {
                continue;
            };
            let args = self.args(at, item, name, args, false);
            if kind == N::BindEq {
                let (value, constant) = (ast.kid(b, 1), self.cx.s.kind(item) == Kind::Const);
                let mut parts = vec![if constant {
                    self.constant(at, value)
                } else {
                    self.ty(at, value)
                }];
                parts.extend(&args);
                out.push(self.make(K::Gives, &[item], &parts));
            } else {
                let alias = self.make(K::Alias, &[item], &args);
                self.bounds(at, alias, &ast.kids(b)[1..], out);
            }
        }
    }

    /// The associated item with a name in the traits that hold for `this`, with the arguments of its trait. `this` is
    /// `NO` for each self type.
    pub(crate) fn item(&mut self, clauses: &[T], this: T, name: &str) -> Option<(D, Vec<T>)> {
        let name = self.cx.s.names.find(name)?;
        let clauses = self.cx.elaborate(clauses.to_vec());
        let t = &self.cx.s.t;
        let mut holds = clauses
            .into_iter()
            .filter(|c| t.kind(*c) == K::Is && (this == NO || t.arg(*c, 0) == this));
        holds.find_map(|c| Some((self.cx.s.children(t.def(c), name)?[0], t.args(c).to_vec())))
    }

    /// The arguments of a definition. `args` has those of its parents, or the self type of a trait. A value path
    /// without arguments gets new variables.
    pub(crate) fn args(&mut self, at: At, d: D, seg: Id, mut args: Vec<T>, value: bool) -> Vec<T> {
        let ast = self.src.ast(at.file);
        let n = ast.get(seg);
        let named = |k: &&Id| **k != NONE && !matches!(ast.get(**k).kind, N::Lifetime | N::BindEq | N::BindBound);
        let given: Vec<Id> = match n.flags & a::ANGLE {
            0 => Vec::new(),
            _ => ast.kids(seg).iter().filter(named).copied().collect(),
        };
        let mut inputs = None;
        if n.flags & a::PAREN != 0 {
            let parts: Vec<T> = ast.kids(seg)[1..].iter().map(|t| self.ty(at, *t)).collect();
            inputs = Some(self.tuple(&parts));
        }
        // An import can name an item of a trait. The arguments of the trait are then unknown.
        let def = *self.cx.s.def(d);
        args.resize(args.len().max(def.before as usize), Terms::ERROR);
        let own = self.cx.s.list(def.generics).as_chunks::<3>().0.to_vec();
        for (i, [_, flag, default]) in own
            .into_iter()
            .skip((self.cx.s.kind(d) == Kind::Trait).into())
            .enumerate()
        {
            let arg = match (inputs.take(), given.get(i)) {
                (Some(inputs), _) => inputs,
                (_, Some(k)) if flag == 1 => self.constant(at, *k),
                (_, Some(k)) => self.ty(at, *k),
                _ if flag == 2 || value && given.is_empty() => self.cx.var(),
                _ if default != NO => {
                    let by = self.tuple(&args);
                    self.cx.s.t.subst(default, by)
                }
                _ if self.infer => self.cx.var(),
                _ => Terms::ERROR,
            };
            args.push(arg);
        }
        args
    }

    pub(crate) fn path_ty(&mut self, at: At, id: Id) -> T {
        self.prefix_ty(at, id, self.src.ast(at.file).kids(id).len())
    }

    /// The type that the first `count` segments of a path name.
    pub(crate) fn prefix_ty(&mut self, at: At, id: Id, count: usize) -> T {
        let ast = self.src.ast(at.file);
        let (n, segs) = (ast.get(id), &ast.kids(id)[..count]);
        let mut names = self.names(at.file, id);
        names.truncate(count);
        let (mut t, mut i) = (Terms::ERROR, segs.len());
        if n.a != NONE {
            t = self.ty(at, n.a);
            i = n.b as usize;
            if i > 0 {
                let (Res::Def(of), used) = self.resolve(at, &names[..i], false) else {
                    return Terms::ERROR;
                };
                if used < i || self.cx.s.kind(of) != Kind::Trait || i >= segs.len() {
                    return Terms::ERROR;
                }
                let args = self.args(at, of, segs[i - 1], vec![t], false);
                let clause = self.cx.is(of, &args);
                let Some((item, args)) = self.item(&[clause], NO, names[i]) else {
                    return Terms::ERROR;
                };
                let args = self.args(at, item, segs[i], args, false);
                t = self.make(K::Alias, &[item], &args);
                i += 1;
            }
        } else {
            match self.resolve(at, &names, false) {
                (Res::Type(this), used) => (t, i) = (this, used),
                (Res::Def(d), used) => {
                    let args = self.args(at, d, segs[used - 1], Vec::new(), false);
                    i = used;
                    t = match self.cx.s.kind(d) {
                        Kind::Struct | Kind::Union | Kind::Enum => self.make(K::Adt, &[d], &args),
                        Kind::Type => self.make(K::Alias, &[d], &args),
                        // Since 2021, a trait is no type, so a macro without rules has made a type with its name.
                        Kind::Trait if self.src.edition < Edition::E2021 => {
                            let mut out = Vec::new();
                            self.trait_clauses(at, Terms::THIS, id, &mut out);
                            self.object(out)
                        }
                        _ => return Terms::ERROR,
                    };
                }
                _ => {}
            }
        }
        while i < segs.len() {
            t = self.assoc_ty(at, t, segs[i], i == 1 && names[0] == "Self");
            i += 1;
        }
        if self.infer { self.cx.normal(t) } else { t }
    }

    /// The trait that the first `count` names of a path name, also in `<T as Trait>::name`.
    pub(crate) fn prefix_trait(&mut self, at: At, id: Id, count: usize) -> Option<D> {
        let (n, names) = (self.src.ast(at.file).get(id), self.names(at.file, id));
        let whole = count > 0 && (n.a == NONE || n.b as usize == count);
        match self.resolve(at, names.get(..count).filter(|_| whole)?, false) {
            (Res::Def(d), used) if used == count && self.cx.s.kind(d) == Kind::Trait => Some(d),
            _ => None,
        }
    }

    /// `t::Item` in a body.
    pub(crate) fn member(&mut self, at: At, t: T, seg: Id, own: bool) -> T {
        let t = self.assoc_ty(at, t, seg, own);
        self.cx.normal(t)
    }

    /// `t::Item`. With `own`, the code writes `Self`, so the trait of the impl comes first.
    fn assoc_ty(&mut self, at: At, t: T, seg: Id, own: bool) -> T {
        let name = self.src.name(at.file, seg);
        let mut lists = vec![self.scope.to_vec()];
        if self.cx.s.t.kind(t) == K::Alias {
            let bounds = self.cx.s.list(self.cx.s.def(self.cx.s.t.def(t)).bounds).to_vec();
            lists.push(bounds.into_iter().map(|c| self.cx.s.t.subst(c, t)).collect());
        }
        let mut d = if own { at.d } else { NO };
        while d != NO {
            let def = self.cx.s.def(d);
            if def.kind == Kind::Impl && def.of != NO && def.ty == t {
                lists.insert(0, vec![def.of]);
            }
            d = self.cx.holder(d);
        }
        for list in lists {
            if let Some((item, args)) = self.item(&list, t, name) {
                let args = self.args(at, item, seg, args, false);
                return self.make(K::Alias, &[item], &args);
            }
        }
        Terms::ERROR
    }

    // Constants.

    pub(crate) fn constant(&mut self, at: At, id: Id) -> T {
        if id == NONE {
            return Terms::ERROR;
        }
        let ast = self.src.ast(at.file);
        match (ast.get(id).kind, ast.kids(id)) {
            (N::ConstArg | N::Paren, kids) => return self.constant(at, kids[0]),
            (N::Underscore | N::TyInfer, _) if self.infer => return self.cx.var(),
            (N::Path, [seg]) => {
                if let Some(p) = self.param(at.d, self.src.name(at.file, *seg)) {
                    return p;
                }
            }
            _ => {}
        }
        match self.number(at, id, 0) {
            Some(n) => self.cx.s.t.value(n),
            None => Terms::ERROR,
        }
    }

    /// The value of a constant expression.
    fn number(&mut self, at: At, id: Id, depth: u32) -> Option<u128> {
        if id == NONE || depth > 16 {
            return None;
        }
        let src = self.src;
        let ast = src.ast(at.file);
        let (n, kids) = (ast.get(id), ast.kids(id));
        match (n.kind, kids) {
            (N::Lit, _) => match src.text(at.file, (n.lo, n.hi)) {
                "true" => Some(1),
                "false" => Some(0),
                text => integer(text).map(|(n, _)| n),
            },
            (N::Paren | N::ConstArg | N::Cast | N::StExpr, [x, ..]) => self.number(at, *x, depth + 1),
            (N::Block, kids) => {
                let mut active = kids.iter().filter(|k| src.on(at.file, **k));
                active
                    .next()
                    .filter(|_| active.next().is_none())
                    .and_then(|x| self.number(at, *x, depth + 1))
            }
            (N::Binary, [x, y]) => {
                let (x, y) = (self.number(at, *x, depth + 1)?, self.number(at, *y, depth + 1)?);
                match ast.text(n.a, n.b) {
                    b"+" => x.checked_add(y),
                    b"-" => x.checked_sub(y),
                    b"*" => x.checked_mul(y),
                    b"/" => x.checked_div(y),
                    b"%" => x.checked_rem(y),
                    b"<<" => x.checked_shl(u32::try_from(y).ok()?),
                    b">>" => x.checked_shr(u32::try_from(y).ok()?),
                    b"&" => Some(x & y),
                    b"|" => Some(x | y),
                    _ => None,
                }
            }
            (N::Path, _) => {
                let names = self.names(at.file, id);
                let d = match (self.resolve(at, &names, true), &names[..]) {
                    ((Res::Def(d), used), _) if used == names.len() => d,
                    ((Res::Type(t), 1), [_, name]) => match (*name, self.cx.s.t.number(t)) {
                        ("BITS", Some(p @ I8..=USIZE)) => return self.bits(p).map(u128::from),
                        ("MAX", Some(p @ I8..=USIZE)) => {
                            return u128::MAX.checked_shr(128 - self.bits(p)? + u32::from(p <= ISIZE));
                        }
                        _ => self.inherent_const(t, name),
                    },
                    _ => return None,
                };
                self.value(d, depth)
            }
            _ => None,
        }
    }

    /// The value of a constant of the crate, or the discriminant of a variant.
    fn value(&mut self, d: D, depth: u32) -> Option<u128> {
        let site = self.site(d)?;
        let value = self.src.ast(site.file).item_of(site.id).value;
        let variants = if self.cx.s.kind(d) == Kind::Variant {
            self.cx.s.items(self.cx.s.def(d).parent)
        } else {
            &[]
        };
        match (value, variants.iter().position(|v| *v == d)) {
            (NONE, Some(0)) => Some(0),
            (NONE, Some(i)) => self.value(variants[i - 1], depth)?.checked_add(1),
            _ => self.number(
                At {
                    file: site.file,
                    start: site.start,
                    d,
                },
                value,
                depth + 1,
            ),
        }
    }

    /// The number of bits of an integer type.
    fn bits(&self, p: u32) -> Option<u32> {
        match p {
            ISIZE | USIZE => u32::try_from(self.src.krate.pointer()? * 8).ok(),
            _ => Some(8 << ((p - I8) % 6)),
        }
    }

    /// The constant of an impl of the crate for a type.
    fn inherent_const(&self, t: T, name: &str) -> D {
        let (s, key) = (&self.cx.s, self.cx.s.key(t));
        let found = self.sites.iter().map(|site| site.d).find(|d| {
            let def = s.def(*d);
            let up = if def.parent == NO { NO } else { s.def(def.parent).ty };
            def.kind == Kind::Const && up != NO && s.key(up) == key && s.text(*d) == name
        });
        found.unwrap_or(NO)
    }
}

/// The path of an attribute.
fn attribute(text: &str) -> &str {
    let text = text.trim_start_matches(['#', '!', '[', ' ']);
    let text = text.strip_prefix("unsafe(").unwrap_or(text);
    text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
        .next()
        .unwrap_or("")
}

/// The standard traits that a derive names.
const DERIVED: [&str; 9] = [
    "core::clone::Clone",
    "core::marker::Copy",
    "core::fmt::Debug",
    "core::default::Default",
    "core::cmp::Eq",
    "core::hash::Hash",
    "core::cmp::Ord",
    "core::cmp::PartialEq",
    "core::cmp::PartialOrd",
];

/// The value and the suffix of an integer literal.
pub fn integer(text: &str) -> Option<(u128, &str)> {
    let (radix, digits) = match text.split_at_checked(2) {
        Some(("0x", rest)) => (16, rest),
        Some(("0o", rest)) => (8, rest),
        Some(("0b", rest)) => (2, rest),
        _ => (10, text),
    };
    let end = digits
        .find(|c: char| c != '_' && !c.is_digit(radix))
        .unwrap_or(digits.len());
    let (number, suffix) = digits.split_at_checked(end)?;
    Some((u128::from_str_radix(&number.replace('_', ""), radix).ok()?, suffix))
}
