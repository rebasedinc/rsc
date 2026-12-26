//! What can complete a name in a draft, for an editor. The host reads the crate from the outline of each file without the
//! [`code`] of its functions. An edit in a function then changes no outline, so the definitions of the crate stay, and
//! only the body of one item gets new types.

use std::ops::Range;

use rsc_syntax::{
    Edition, NodeKind as N, SyntaxNode, SyntaxTree,
    ast::{Ast, Id, K as A, NONE, Node, pos},
    parse,
};

use crate::{
    Source,
    body::*,
    lower::*,
    method::Holders,
    outline::outline,
    store::*,
    typed::{
        syntax::{child, has},
        ty::{Print, given, text},
    },
};

/// The name that stands for the one at the cursor. No crate defines it.
const CURSOR: &str = "__at_the_cursor";

/// The code in the functions of a file, without the items in it.
#[must_use]
pub fn code(tree: &SyntaxTree<'_>) -> Vec<Range<usize>> {
    let (mut out, mut open) = (Vec::new(), Vec::<Range<usize>>::new());
    for item in tree.root().descendants().filter(|n| n.kind() == N::Item) {
        let Range { start, end } = item.range();
        while let Some(done) = open.pop_if(|body| body.end <= start) {
            out.push(done);
        }
        if let Some(around) = open.last_mut().filter(|body| body.start <= start) {
            out.push(around.start..start);
            around.start = end;
        }
        open.extend(child(item, N::Block).filter(|_| has(item, "fn")).map(|body| {
            let Range { start, end } = body.range();
            start + 1..end - usize::from(body.text().ends_with(b"}"))
        }));
    }
    out.extend(open.into_iter().rev());
    out.retain(|part| part.start < part.end);
    out
}

/// Whether each syntax error of a file is in the body of a function. Else the items can have other places, such as behind
/// a function whose bracket is still open.
#[must_use]
pub fn whole(tree: &SyntaxTree<'_>) -> bool {
    let functions = || {
        tree.root()
            .descendants()
            .filter(|n| n.kind() == N::Item && has(*n, "fn"))
    };
    let bodies = || functions().filter_map(|item| Some(child(item, N::Block)?.range()));
    let mut errors = tree.diagnostics().iter().map(|e| e.range.start);
    errors.all(|at| bodies().any(|body| body.start < at && at < body.end))
}

/// One item of a draft, with the place of the cursor.
#[derive(Clone, Debug)]
pub struct Draft {
    path: String,
    /// The first byte of the item in the file.
    start: usize,
    text: String,
    cursor: u32,
    /// The length of the name at the cursor: in the file, then in the text.
    name: (usize, usize),
    /// The first byte of the item and of each item in it, and the bytes in the outline up to the code of the item.
    places: Vec<(u32, Range<usize>)>,
    /// The outline of the file.
    outline: Vec<u8>,
    /// [`whole`].
    whole: bool,
}

impl Draft {
    /// The innermost item around the name at `cursor` in the text of a file. An empty cursor stands where a name can come
    /// next, or behind the end of an expression.
    #[must_use]
    pub fn new(path: &str, source: &str, cursor: Range<usize>, edition: Edition) -> Option<Self> {
        let (before, after) = (source.get(..cursor.start)?, source.get(cursor.end..)?);
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let ended = cursor.is_empty() && before.trim_end().ends_with(|c| word(c) || ")]}?\"'".contains(c));
        // A name at the end of a line stands before the `;` that nobody wrote yet.
        let line = after.trim_start_matches([' ', '\t', '\r']);
        let ends = line.starts_with('\n') && line.trim_start().starts_with(word);
        let name = match (ended, ends) {
            (true, _) => String::new(),
            (_, true) => [CURSOR, ";"].concat(),
            _ => CURSOR.to_owned(),
        };
        let text = [before, &name, after].concat();
        let tree = parse(text.as_bytes(), edition);
        let (mut item, mut node) = (None, tree.root());
        let holds = |n: &Range<usize>| n.start <= cursor.start && cursor.end < n.end;
        while let Some(next) = node.child_nodes().find(|n| holds(&n.range())) {
            node = next;
            item = Some(node).filter(|n| n.kind() == N::Item).or(item);
        }
        let item = item?;
        let Range { start, end } = item.range();
        // The name is not a part of the file.
        let place = |at: usize| {
            if at <= cursor.start {
                at
            } else {
                at + cursor.len() - name.len()
            }
        };
        let code: Vec<_> = code(&tree)
            .iter()
            .map(|part| place(part.start)..place(part.end))
            .collect();
        let kept = |at: usize| {
            at - code
                .iter()
                .take_while(|part| part.end <= at)
                .map(ExactSizeIterator::len)
                .sum::<usize>()
        };
        let head = |n: SyntaxNode<'_>| {
            let Range { start, end } = n.range();
            let to = child(n, N::Block).map_or(end, |body| body.range().start);
            (row(start - item.range().start), kept(place(start))..kept(place(to)))
        };
        Some(Self {
            path: path.to_owned(),
            start,
            name: (cursor.len(), name.len()),
            cursor: row(cursor.start - start),
            places: item.descendants().filter(|n| n.kind() == N::Item).map(head).collect(),
            outline: outline(source.as_bytes(), &code),
            whole: whole(&tree),
            text: text.get(start..end)?.to_owned(),
        })
    }

    /// The place in the file of a byte of the text.
    fn place(&self, at: u32) -> usize {
        let moved = if at > self.cursor { self.name } else { (0, 0) };
        self.start + at as usize + moved.0 - moved.1
    }

    /// The file without the code in its functions, when it is [`whole`]. The answers are complete when [`Drafts`] has the
    /// same one.
    #[must_use]
    pub fn outline(&self) -> Option<&[u8]> {
        self.whole.then_some(&self.outline)
    }
}

/// A name that can complete the one at the cursor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Offer {
    /// The name.
    pub name: String,
    /// The kind of its definition.
    pub kind: Kind,
    /// Whether it is a function with a `self` parameter.
    pub method: bool,
    /// Whether a trait declares it.
    pub of_trait: bool,
    /// The path of its definition from the root of its crate. A field of a tuple has none.
    pub path: String,
    /// The number of `Deref` steps from the receiver to the type that has it.
    pub steps: usize,
    /// The path of the trait that the code must import first.
    pub import: Option<String>,
    /// The place takes its value, or the value that it returns.
    pub fits: bool,
    /// The place has the same name: a field, a `let` or a parameter of a function of the crate.
    pub named: bool,
}

/// A definition that an answer names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Defined {
    /// Its path from the root of its crate.
    pub path: String,
    /// Its file and the first byte of its name in the outline of that file. A definition of another crate or of a macro
    /// has none.
    pub place: Option<(String, usize)>,
}

/// The function, the struct or the variant that a call names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Called {
    /// The callee, when its type is known.
    pub callee: Option<Defined>,
    /// The bytes of its name in the file.
    pub name: Range<usize>,
    /// Whether the call gives the receiver before a `.`.
    pub method: bool,
    /// The number of arguments before the one at the cursor.
    pub active: usize,
}

/// The definitions of a crate, for the changed items of its files.
#[expect(missing_debug_implementations, reason = "a closure of the host has no text")]
pub struct Drafts<'a> {
    source: &'a Source<'a>,
    cfg: &'a dyn Fn(&str, Option<&str>) -> Option<bool>,
    world: Option<World<'a>>,
    /// The names of the macros that the crate defines.
    macros: Vec<&'a str>,
    /// Each item by the number of its file and its first byte in the source: its place in the engine.
    places: Map<(u32, u32), (usize, usize)>,
    names: Holders,
}

impl<'a> Drafts<'a> {
    /// The definitions of a crate over the store of the other crates.
    #[must_use]
    pub fn new(source: &'a Source<'a>, store: Store, cfg: &'a dyn Fn(&str, Option<&str>) -> Option<bool>) -> Self {
        let mut world = World::new(store, source);
        world.types = Vec::new();
        let (mut places, mut near) = (Map::default(), 0);
        for (file, ast) in (0..).zip(&*source.files) {
            for id in (0..pos(ast.nodes.len())).filter(|id| ast.get(*id).kind == A::StItem) {
                let lo = ast.lo(id);
                if let Some((from, at, _)) = source.written(file, lo, lo + 1, &mut near) {
                    places.entry((from, at)).or_insert((file as usize, lo as usize));
                }
            }
        }
        Self {
            source,
            cfg,
            names: world.holders(),
            world: Some(world),
            macros: source.macros(),
            places,
        }
    }

    /// Give the item of a draft its types and ask about them.
    fn read<R>(&mut self, draft: &Draft, ask: impl FnOnce(&mut World<'_>, &Answers, At) -> R) -> Option<R> {
        let file = self.source.number(&draft.path)?;
        let (own, new) = (self.source.krate.expansion()?.source(&draft.path)?, &draft.outline[..]);
        // An edit of the outline moves the items behind it. An item with another head has no place.
        let equal = |(a, b): &(&u8, &u8)| a == b;
        let same = own.iter().zip(new).take_while(equal).count();
        let (old, moved) = (own[same..].iter().rev(), new[same..].iter().rev());
        let tail = new.len() - old.zip(moved).take_while(equal).count();
        let place = |(at, head): &(u32, Range<usize>)| {
            let moved = || (head.start >= tail).then(|| head.start + own.len() - new.len());
            let from = if head.end <= same { head.start } else { moved()? };
            Some((*at, *self.places.get(&(file, row(from)))?))
        };
        let places: Vec<_> = draft.places.iter().filter_map(place).collect();
        let tree = parse(draft.text.as_bytes(), self.source.edition);
        let tree = tree.open_at(draft.cursor as usize, |name| {
            !self.macros.iter().any(|own| own.as_bytes() == name)
        });
        let ast = Ast::new(&tree)?;
        let (start, (from, lo)) = *places.first()?;
        let item = |id: &Id| ast.get(*id).kind == A::StItem && ast.lo(*id) == start;
        let id = (0..pos(ast.nodes.len())).find(item)?;
        let world = self.world.take()?;
        let d = world.local(from, lo);
        let nodes = ast.nodes.len();
        let mut source: Source<'_> = self.source.clone();
        source.draft = Slot {
            ast: ast.into(),
            conditions: rsc_resolve::conditions(&tree, self.cfg).into(),
            places: places.into(),
        };
        let mut world = world.over(&source);
        let file = row(source.files.len());
        let mut answers = Answers::default();
        answers.ty.resize(source.files.len(), Vec::new());
        answers.ty.push(vec![NO; nodes]);
        let at = At { file, start, d };
        let answer = (d != NO).then(|| {
            infer_one(&mut world, Site { d, file, id, start }, &self.macros, &mut answers);
            world.cx.clear();
            ask(&mut world, &answers, at)
        });
        world.cx.clear();
        world.types.clear();
        self.world = Some(world.over(self.source));
        answer
    }

    /// The names after the `.` or the `::` before the cursor. `wanted` selects them by the typed letters. With `far`, a
    /// method can need the import of its trait. No answer when the type before the cursor is not known.
    pub fn members(&mut self, draft: &Draft, wanted: &dyn Fn(&str) -> bool, far: bool) -> Option<Vec<Offer>> {
        let names = std::mem::take(&mut self.names);
        let offers = self.read(draft, |w, answers, at| {
            let ast = w.src.ast(at.file);
            let named = |id: &Id| matches!(ast.get(*id).kind, A::Field | A::Seg) && ast.get(*id).a == draft.cursor;
            let id = (0..pos(ast.nodes.len())).find(named)?;
            let up = if ast.get(id).kind == A::Seg {
                parent(ast, id)?
            } else {
                id
            };
            let at = w.within(at, up);
            let list = |id| Listing {
                wanted,
                far,
                want: w.wanted(at.file, id, answers),
                name: w.place_name(at.file, id, answers),
                names: &names,
            };
            match ast.get(up).kind {
                A::Field | A::MethodCall => {
                    let recv = answers.ty[at.file as usize][ast.kid(up, 0) as usize];
                    let list = list(up);
                    w.after_dot(at, recv, &list)
                }
                A::Path => {
                    // A call takes the value that the function returns.
                    let call = parent(ast, up).filter(|call| ast.get(*call).kind == A::Call && ast.kid(*call, 0) == up);
                    let before = ast.kids(up).iter().position(|seg| *seg == id)?;
                    let list = list(call.unwrap_or(up));
                    if let Some(of) = w.prefix_trait(at, up, before) {
                        return Some(w.after_trait(of, &list));
                    }
                    let ty = w.prefix_ty(at, up, before);
                    w.after_type(at, ty, &list)
                }
                _ => None,
            }
        });
        self.names = names;
        offers.flatten()
    }

    /// The innermost call whose parentheses hold the cursor. An argument of several lines hides its call. No answer for a
    /// callee without a name.
    pub fn call(&mut self, draft: &Draft) -> Option<Called> {
        let called = self.read(draft, |w, answers, at| {
            let (ast, cursor) = (w.src.ast(at.file), draft.cursor);
            let holds = |id: &Id| {
                let n = ast.get(*id);
                matches!(n.kind, A::Call | A::MethodCall) && n.a < cursor && cursor < n.hi
            };
            let id = (0..pos(ast.nodes.len())).find(holds)?;
            let method = ast.get(id).kind == A::MethodCall;
            let given = &ast.kids(id)[if method { 2 } else { 1 }..];
            let before = given.iter().filter(|arg| ast.lo(**arg) <= cursor).count();
            let argument = before.checked_sub(1).map(|last| ast.get(given[last]));
            if argument.is_some_and(|n| n.kind != A::Struct && ast.text(n.lo, n.hi).contains(&b'\n')) {
                return None;
            }
            let callee = if method { id } else { ast.kid(id, 0) };
            let name = ast.get(match ast.get(callee).kind {
                A::MethodCall => ast.kid(id, 1),
                A::Path => *ast.kids(callee).last()?,
                _ => return None,
            });
            Some(Called {
                callee: answers.callee.get(&pair(at.file, callee)).map(|c| w.defined(c.0)),
                name: draft.place(name.a)..draft.place(name.b),
                method,
                active: before.saturating_sub(1),
            })
        });
        called.flatten()
    }

    /// The type of each local of the item with the bytes of its name in the file. A local without a known type has none.
    pub fn locals(&mut self, draft: &Draft) -> Option<Vec<(Range<usize>, String)>> {
        self.read(draft, |w, answers, at| {
            let named = |n: &&Node| matches!(n.kind, A::PatIdent | A::PatField);
            let typed = w.src.ast(at.file).nodes.iter().filter(named).filter_map(|n| {
                let t = *answers.names.get(&(at.file, n.a))?;
                Some((draft.place(n.a)..draft.place(n.b), text(w, t, Print::Editor)?))
            });
            typed.collect()
        })
    }

    /// Each definition in the type of the name before the cursor, the outer one first. A function has the type that it
    /// returns, and a struct has its own. No answer when the type is not known.
    pub fn types(&mut self, draft: &Draft) -> Option<Vec<Defined>> {
        let types = self.read(draft, |w, answers, at| {
            let t = w.type_before(at, draft.cursor, answers)?;
            let t = w.cx.normal(t);
            let t = w.cx.settle(t);
            let mut found = Vec::new();
            w.names_in(at.d, t, false, &mut found);
            (t != Terms::ERROR).then(|| found.into_iter().map(|d| w.defined(d)).collect())
        });
        types.flatten()
    }
}

/// The node that holds a node. It comes later in the tree.
fn parent(ast: &Ast<'_>, id: Id) -> Option<Id> {
    (id + 1..pos(ast.nodes.len())).find(|up| ast.kids(*up).contains(&id))
}

/// What a list of names needs.
pub(crate) struct Listing<'l> {
    pub(crate) wanted: &'l dyn Fn(&str) -> bool,
    pub(crate) far: bool,
    pub(crate) want: T,
    pub(crate) name: Option<&'l str>,
    pub(crate) names: &'l Holders,
}

impl<'a> World<'a> {
    fn defined(&self, d: D) -> Defined {
        let (site, at) = (self.site(d), self.cx.s.def(d).place);
        let file = site
            .filter(|_| at != NO)
            .and_then(|site| self.src.krate.files().nth(site.file as usize));
        Defined {
            path: self.cx.s.names_to(d),
            place: file.map(|(path, _)| (path.to_owned(), at as usize)),
        }
    }

    /// The scope of a node: that of the innermost block with items around it.
    fn within(&self, at: At, id: Id) -> At {
        let ast = self.src.ast(at.file);
        let around = std::iter::successors(Some(id), |id| parent(ast, *id));
        let mut blocks = around.filter(|id| ast.get(*id).kind == A::Block);
        let start = blocks.find_map(|block| self.src.scope(at, ast.kids(block)));
        At {
            start: start.unwrap_or(at.start),
            ..at
        }
    }

    /// The type of the name that ends at `end`.
    fn type_before(&mut self, at: At, end: u32, answers: &Answers) -> Option<T> {
        let (src, ty) = (self.src, &answers.ty[at.file as usize]);
        let ast = src.ast(at.file);
        // A pattern comes after the path that it was before the parser knew more.
        let id = (0..pos(ast.nodes.len())).rfind(|id| match ast.get(*id).kind {
            A::PatIdent | A::PatField | A::Field | A::FieldInit | A::FieldDef | A::Seg => ast.get(*id).b == end,
            A::StItem => ast.item_of(*id).name.1 == end,
            _ => false,
        })?;
        let (n, at) = (ast.get(id), self.within(at, id));
        let t = match n.kind {
            A::PatIdent | A::PatField => *answers.names.get(&(at.file, n.a))?,
            A::Field => ty[id as usize],
            // `S { x }` has no other expression.
            A::FieldInit => ty[if ast.kid(id, 0) == NONE { id } else { ast.kid(id, 0) } as usize],
            A::FieldDef => self.ty(at, ast.kid(id, 1)),
            A::StItem if matches!(self.cx.s.kind(at.d), Kind::Struct | Kind::Union | Kind::Enum) => {
                self.cx.adt_of(at.d)
            }
            A::StItem => self.cx.s.def(at.d).ty,
            _ => {
                let up = parent(ast, id)?;
                let call = parent(ast, up).filter(|call| ast.get(*call).kind == A::Call && ast.kid(*call, 0) == up);
                let count = ast.kids(up).iter().position(|seg| *seg == id)? + 1;
                match (ast.get(up).kind, ty[call.unwrap_or(up) as usize]) {
                    (A::MethodCall, t) => t,
                    (A::Path, t) if t != NO && count == ast.kids(up).len() => t,
                    (A::Path, _) => self.prefix_ty(at, up, count),
                    _ => return None,
                }
            }
        };
        let signature = match (t != NO).then(|| self.cx.s.t.kind(t))? {
            K::FnDef => self.cx.signature(t)?,
            K::FnPtr if n.kind == A::StItem => t,
            _ => return Some(t),
        };
        Some(self.cx.s.t.arg(signature, 0))
    }

    /// Add each definition in a type of the item `d`, but no argument with its default value. The bounds of a generic
    /// parameter are not a part of the type that has it as an `argument`.
    fn names_in(&mut self, d: D, t: T, argument: bool, out: &mut Vec<D>) {
        let (kind, of) = (self.cx.s.t.kind(t), self.cx.s.t.def(t));
        let mut parts = self.cx.s.t.args(t).to_vec();
        match kind {
            K::Adt => parts = given(self, t),
            K::Alias if self.cx.s.kind(of) == Kind::Opaque => {
                let bounds = self.cx.s.list(self.cx.s.def(of).bounds).to_vec();
                parts = bounds.into_iter().map(|c| self.cx.s.t.subst(c, t)).collect();
            }
            K::Alias => parts.clear(),
            K::Gives => parts.truncate(1),
            K::Is => _ = parts.remove(0),
            K::Param if !argument => {
                let mut up = d;
                while up != NO {
                    let clauses = self.cx.s.list(self.cx.s.def(up).clauses);
                    parts.extend(clauses.iter().filter(|c| self.cx.s.t.arg(**c, 0) == t));
                    up = self.cx.holder(up);
                }
            }
            K::FnDef | K::Closure => return,
            _ => {}
        }
        let named = matches!(kind, K::Adt | K::Is) || kind == K::Alias && self.cx.s.kind(of) != Kind::Opaque;
        if named && of != self.cx.k.sized && !out.contains(&of) {
            out.push(of);
        }
        for part in parts {
            self.names_in(d, part, argument || kind == K::Adt, out);
        }
    }

    /// The type that the context of an expression states, or an unknown one.
    fn wanted(&self, file: u32, id: Id, answers: &Answers) -> T {
        if let Some(t) = answers.adjusted.get(&pair(file, id)) {
            return *t;
        }
        let ast = self.src.ast(file);
        let Some(up) = parent(ast, id) else { return Terms::ERROR };
        let n = ast.get(up);
        match n.kind {
            A::Paren => self.wanted(file, up, answers),
            A::Unary | A::Binary if matches!(ast.text(n.a, n.b), b"!" | b"&&" | b"||") => Terms::prim(BOOL),
            A::Let | A::StLet => {
                // The pattern of `let Some(x) = ..` names the type.
                let pattern = ast.kid(up, 0);
                let path = ast.kids(pattern).first().copied().unwrap_or(NONE);
                let names = matches!(ast.get(pattern).kind, A::PatTupStruct | A::PatStruct | A::PatPath);
                let known = names && path != NONE;
                let t = if known {
                    answers.ty[file as usize][path as usize]
                } else {
                    NO
                };
                if t == NO { Terms::ERROR } else { t }
            }
            _ => Terms::ERROR,
        }
    }

    /// The name of the field, the `let` or the parameter that takes the value of an expression.
    fn place_name(&self, file: u32, id: Id, answers: &Answers) -> Option<&'a str> {
        let ast = self.src.ast(file);
        let up = parent(ast, id)?;
        let bound = |file: u32, pattern: Id| {
            let named = self.src.ast(file).get(pattern).kind == A::PatIdent;
            named.then(|| self.src.name(file, pattern))
        };
        let callee = match ast.get(up).kind {
            A::Ref | A::Try | A::Paren | A::Unary => return self.place_name(file, up, answers),
            A::FieldInit => return Some(self.src.name(file, up)),
            A::StLet => return bound(file, ast.kid(up, 0)),
            A::Call => ast.kid(up, 0),
            A::MethodCall => up,
            _ => return None,
        };
        let site = self.site(answers.callee.get(&pair(file, callee))?.0)?;
        let given = ast.kids(up).iter().skip(if callee == up { 2 } else { 1 });
        let i = given.into_iter().position(|kid| *kid == id)?;
        let ast = self.src.ast(site.file);
        let mut params = ast.kids(site.id).iter().filter(|p| ast.get(**p).kind == A::FnParam);
        bound(site.file, ast.kid(*params.nth(i)?, 0))
    }
}
