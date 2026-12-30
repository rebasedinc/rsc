//! What can complete a name in a draft, for an editor. The host reads the crate from the outline of each file without the
//! [`code`] of its functions. An edit in a function then changes no outline, so the definitions of the crate stay, and
//! only the body of one item gets new types.

mod named;
mod offers;

use std::{borrow::Cow, cell::OnceCell, ops::Range, sync::OnceLock};

use rsc_syntax::{
    Edition, Element, Kind as Token, NodeKind as N, OwnedRevision, ParseRevision, SyntaxNode, SyntaxTree,
    ast::{Ast, Id, K as A, NONE, Node, pos},
    parse,
};

use crate::{
    LocalKind, Locals, Source,
    body::*,
    lower::*,
    outline::join,
    solve::Cx,
    store::*,
    typed::{
        syntax::{child, has, words},
        ty::{Print, given, text},
    },
};

pub use named::Named;
use offers::Listing;
pub use offers::{IMPORTS, Offer, What};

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

/// Map source bytes to the outline. A position inside a removed body maps to its first byte.
/// Item heads usually follow source order. An enclosing item can end after the next head starts.
fn positions(ends: &[(usize, usize)]) -> impl FnMut(usize) -> usize {
    let mut passed = 0;
    move |at| {
        while passed < ends.len() && ends[passed].0 <= at {
            passed += 1;
        }
        let mut n = passed;
        if n > 0 && ends[n - 1].0 > at {
            n = ends[..n].partition_point(|&(end, _)| end <= at);
        }
        let kept = if n == 0 { at } else { at - ends[n - 1].1 };
        ends.get(n).map_or(kept, |&(end, removed)| kept.min(end - removed))
    }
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

/// The innermost function around a byte.
fn function<'t>(tree: &'t SyntaxTree<'_>, at: usize) -> Option<SyntaxNode<'t>> {
    let items = tree
        .root()
        .descendants()
        .filter(|n| n.kind() == N::Item && has(*n, "fn"));
    items.filter(|n| n.range().contains(&at)).last()
}

/// Whether a name can have a letter.
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The bytes of the code of an item: the block of a function, or what the braces of an item with other items hold.
fn inner(item: SyntaxNode<'_>) -> Option<usize> {
    if has(item, "fn") {
        return child(item, N::Block).map(|body| body.range().start);
    }
    let holds = ["mod", "impl", "trait", "extern"].iter().any(|word| has(item, word));
    let mut children = item.children().filter(|_| holds);
    children.find_map(|c| match c {
        Element::Token(Token::Punct(b'{'), range) => Some(range.start),
        _ => None,
    })
}

/// The names of the path that ends before byte `at` of an item, also through the groups of a `use` item. `None` without a
/// `.` or a `::` there. A path that has more than names gives none, and so does a `.`. An empty name stands for each crate:
/// nothing comes before the `::`.
fn path(item: SyntaxNode<'_>, at: usize) -> Option<Vec<&str>> {
    let tokens = item.tokens().rev().skip_while(|(_, range)| range.end > at);
    let trivia = |kind| matches!(kind, Token::Whitespace | Token::LineComment(_) | Token::BlockComment(_));
    let named = |kind, text| match kind {
        Token::Ident | Token::RawIdent => true,
        _ => matches!(text, "crate" | "self" | "super" | "Self"),
    };
    let mut before = tokens
        .filter(|(kind, _)| !trivia(*kind))
        .filter_map(|(kind, range)| item.slice(range).map(|text| (named(kind, text), text)));
    let mut names = Vec::new();
    loop {
        let mut tail = before.clone();
        match (tail.next(), tail.next(), tail.next()) {
            (Some((_, ".")), Some((_, ".")), _) => return None,
            (Some((_, ".")), _, _) => return Some(names),
            (Some((_, ":")), Some((_, ":")), Some((true, name))) => {
                names.push(name.trim_start_matches("r#"));
                before = tail;
            }
            (Some((_, ":")), Some((_, ":")), Some((_, ">"))) => return Some(Vec::new()),
            (Some((_, ":")), Some((_, ":")), _) if names.is_empty() => return Some(vec![""]),
            // The path before the group that holds the name.
            _ if has(item, "use") => {
                let mut depth = 0;
                let open = before.any(|(_, word)| {
                    depth += i32::from(word == "}") - i32::from(word == "{");
                    depth < 0
                });
                if !open || before.clone().take(2).map(|(_, word)| word).ne([":", ":"]) {
                    break;
                }
            }
            _ => break,
        }
    }
    names.reverse();
    (!names.is_empty()).then_some(names)
}

/// What the code around a name takes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Place {
    /// A `(` follows.
    Call,
    /// A `!` follows.
    Macro,
    /// A `::` follows.
    Path,
    Type,
    Bound,
    Pattern,
    Value,
    /// A `use` item, an attribute or a visibility. No import helps a name there.
    Any,
}

impl Place {
    /// The place of a name, by the code after it and the syntax `around` it.
    fn of(after: &str, around: Self) -> Self {
        let after = after.trim_start_matches(word);
        match after.as_bytes() {
            _ if around == Self::Any => around,
            [b'(', ..] | [b':', b':', b'<', ..] => Self::Call,
            [b'!', next, ..] if *next != b'=' => Self::Macro,
            [b':', b':', ..] => Self::Path,
            _ => around,
        }
    }

    /// Whether the place takes what a name names.
    fn takes(self, what: What) -> bool {
        use What::{Crate, Generic, Item, Keyword, Local, Primitive};
        let path = matches!(what, Crate | Item(Kind::Mod | Kind::Other));
        let ty = matches!(what, Generic | Primitive | Keyword)
            || matches!(
                what,
                Item(Kind::Struct | Kind::Union | Kind::Enum | Kind::Type | Kind::Trait)
            );
        match self {
            Self::Call => matches!(
                what,
                Local | Keyword | Item(Kind::Fn | Kind::Struct | Kind::Variant | Kind::Other)
            ),
            Self::Macro => matches!(what, Item(Kind::Macro | Kind::Other)),
            Self::Path | Self::Type => path || ty,
            Self::Bound => path || what == Item(Kind::Trait),
            Self::Pattern => !matches!(what, Local | Generic | Item(Kind::Fn | Kind::Trait)),
            Self::Value => what != Generic,
            Self::Any => true,
        }
    }
}

/// The source of a draft. A revision supplies both the exact bytes and their edition.
#[derive(Clone, Copy, Debug)]
pub enum File<'a> {
    /// Parse fresh text without keeping a revision.
    Text(&'a str, Edition),
    /// Borrow the syntax of an open file. A temporary cursor edit leaves this revision unchanged.
    Revision(&'a OwnedRevision),
}

/// One item of a draft. Its text and names borrow the source during the callback.
#[derive(Clone, Debug)]
pub struct Draft<'a> {
    path: &'a str,
    /// The first byte of the item in the file. Without an item, that of the cursor.
    start: usize,
    item: Option<SyntaxNode<'a>>,
    cursor: u32,
    /// The length of the name at the cursor: in the file, then in the text.
    name: (usize, usize),
    /// The first byte of the item and of each item in it, and the bytes in the outline up to the code of the item.
    places: Vec<(u32, Range<usize>)>,
    /// Borrow the visible bytes until a caller needs a new contiguous outline.
    source: &'a [u8],
    /// Each body end and the cumulative number of removed bytes there.
    ends: &'a [(usize, usize)],
    outline: OnceLock<Vec<u8>>,
    /// [`whole`].
    whole: bool,
    /// The bytes in the outline of the item that the user writes now. An item whose code holds the cursor has none.
    open: Range<usize>,
    /// The names of the inline modules around the cursor, the outer one first.
    inside: Vec<&'a str>,
    /// The type parameters around the cursor, and `Self`.
    generics: Vec<&'a str>,
    /// [`path`] before the name at the cursor.
    before: Option<Vec<&'a str>>,
    /// The next name of the path that the name at the cursor starts.
    next: Option<&'a str>,
    place: Place,
}

impl Draft<'_> {
    /// Give `take` the innermost item and the file tree with a placeholder for the name at `cursor`.
    /// An empty cursor can follow an expression or start a name. Each surrounding `cfg` counts as true.
    /// Invalid UTF-8 or an invalid cursor range gives no draft.
    pub fn read<R>(
        path: &str,
        file: File<'_>,
        cursor: Range<usize>,
        cfg: &dyn Fn(&str, Option<&str>) -> Option<bool>,
        take: impl FnOnce(&Draft<'_>, &SyntaxTree<'_>) -> R,
    ) -> Option<R> {
        let original;
        let (source, edition, base) = match file {
            File::Text(source, edition) => (source, edition, None),
            File::Revision(revision) => {
                let base = revision.as_file();
                original = base.as_ref().map_or_else(|| revision.tree(), ParseRevision::snapshot);
                let source = original.root().slice(0..original.source().len())?;
                (source, original.edition(), base)
            }
        };
        let (before, rest) = source.split_at_checked(cursor.start)?;
        let (_, after) = rest.split_at_checked(cursor.end.checked_sub(cursor.start)?)?;
        let ended = cursor.is_empty() && before.trim_end().ends_with(|c| word(c) || ")]}?\"'".contains(c));
        // A name at the end of a line stands before the `;` that nobody wrote yet.
        let line = after.trim_start_matches([' ', '\t', '\r']);
        let ends = line.starts_with('\n') && line.trim_start().starts_with(word);
        let (mut text, len) = if ended {
            (Cow::Borrowed(source.as_bytes()), 0)
        } else {
            let end = if ends { ";" } else { "" };
            (
                Cow::Owned([before, CURSOR, end, after].concat().into_bytes()),
                CURSOR.len() + end.len(),
            )
        };
        let in_macro = |file: &ParseRevision<'_>| {
            std::iter::successors(Some(file.tree().root()), |n| {
                n.child_nodes().find(|child| child.range().contains(&cursor.start))
            })
            .any(|n| n.kind() == N::TokenTree)
        };
        let mut tree = match base.as_ref() {
            Some(file) if ended => file.snapshot(),
            Some(file) if !in_macro(file) => file.update(&text).snapshot(),
            _ => parse(&text, edition),
        };
        // Each pass removes at least one attribute before the cursor. Parse the masked text from scratch.
        loop {
            let hidden = rsc_resolve::hiding(&tree, cursor.start, cfg);
            if hidden.is_empty() {
                break;
            }
            drop(tree);
            for part in hidden {
                text.to_mut().get_mut(part)?.fill(b' ');
            }
            tree = parse(&text, edition);
        }
        let (mut item, mut node) = (None, tree.root());
        let (mut inside, mut generics, mut place) = (Vec::new(), Vec::new(), Place::Value);
        // The replacement starts at the same byte. Its end can move.
        while let Some(next) = node.child_nodes().find(|n| n.range().contains(&cursor.start)) {
            place = match next.kind() {
                N::Attribute | N::Visibility => Place::Any,
                _ if place == Place::Any || has(next, "use") => Place::Any,
                N::Path => place,
                N::Type => Place::Type,
                N::Generics | N::Where => Place::Bound,
                N::Pattern | N::PatternField => Place::Pattern,
                _ => Place::Value,
            };
            if next.kind() == N::Item {
                // Only a member of an impl or a trait has the parameters of the item around it.
                if !(node.kind() == N::Item && (has(node, "impl") || has(node, "trait"))) {
                    generics.clear();
                }
                let list = child(next, N::Generics).into_iter().flat_map(SyntaxNode::descendants);
                let names = list.filter(|n| n.kind() == N::TypeParameter);
                generics.extend(names.filter_map(|n| n.slice(n.range())));
                let own = ["impl", "trait", "struct", "enum", "union"]
                    .iter()
                    .any(|word| has(next, word));
                generics.extend(own.then_some("Self"));
                let name = words(next).map(|word| word.1).skip_while(|word| *word != "mod").nth(1);
                inside.extend(name);
                item = Some(next);
            }
            node = next;
        }
        let around = item.map_or(cursor.start..cursor.start, SyntaxNode::range);
        let start = around.start;
        let mut hidden = 0;
        let ends: Vec<_> = code(&tree)
            .into_iter()
            .map(|part| {
                hidden += part.len();
                (part.end, hidden)
            })
            .collect();
        let mut kept = positions(&ends);
        let head = |n: SyntaxNode<'_>| {
            let Range { start, end } = n.range();
            let to = child(n, N::Block).map_or(end, |body| body.range().start);
            (row(start - around.start), kept(start)..kept(to))
        };
        let open = match item {
            Some(item) if inner(item).is_none_or(|at| cursor.start <= at) => around.clone(),
            _ => cursor.start..cursor.start,
        };
        let draft = Draft {
            path,
            start,
            name: (cursor.len(), len),
            cursor: row(cursor.start - start),
            places: (item.into_iter().flat_map(SyntaxNode::descendants))
                .filter(|n| n.kind() == N::Item)
                .map(head)
                .collect(),
            source: &text,
            ends: &ends,
            outline: OnceLock::new(),
            whole: whole(&tree),
            item,
            open: kept(open.start)..kept(open.end),
            inside,
            generics,
            before: self::path(item.unwrap_or_else(|| tree.root()), before.trim_end_matches(word).len()),
            next: after.trim_start_matches(word).strip_prefix("::").and_then(|rest| {
                rest.trim_start_matches("r#")
                    .split(|c| !word(c))
                    .next()
                    .filter(|name| !name.is_empty())
            }),
            place: Place::of(after, place),
        };
        Some(take(&draft, &tree))
    }

    /// The place in the file of a byte of the text.
    fn place(&self, at: u32) -> usize {
        let moved = if at > self.cursor { self.name } else { (0, 0) };
        self.start + at as usize + moved.0 - moved.1
    }

    /// The file without the code in its functions, when it is [`whole`]. One name stands for each name at the cursor, so
    /// the next letter of it changes nothing. The answers are complete when [`Drafts`] has the same outline.
    #[must_use]
    pub fn outline(&self) -> Option<&[u8]> {
        self.whole.then(|| self.bytes())
    }

    fn parts(&self) -> impl Iterator<Item = &[u8]> + Clone {
        let last = (self.source.len(), self.ends.last().map_or(0, |end| end.1));
        let (mut start, mut hidden) = (0, 0);
        self.ends.iter().copied().chain([last]).map(move |(end, removed)| {
            let visible = &self.source[start..end - (removed - hidden)];
            (start, hidden) = (end, removed);
            visible
        })
    }

    fn bytes(&self) -> &[u8] {
        self.outline.get_or_init(|| join(self.parts()))
    }

    /// Keep the old outline when all visible ranges match, including the end of the file.
    fn compared<'a>(&'a self, held: &'a [u8]) -> &'a [u8] {
        if let Some(bytes) = self.outline.get() {
            return bytes;
        }
        let rest = self.parts().try_fold(held, |rest, part| rest.strip_prefix(part));
        if matches!(rest, Some([])) { held } else { self.bytes() }
    }

    /// Whether definitions from the outline `held` of the file can have an answer: the file differs from it only in the item
    /// that the user writes now, or the file is not [`whole`].
    #[must_use]
    pub fn continues(&self, held: &[u8]) -> bool {
        if !self.whole {
            return true;
        }
        let outline = self.compared(held);
        let (before, after) = (&outline[..self.open.start], &outline[self.open.end..]);
        let rest = held.len() >= before.len() + after.len();
        rest && held.starts_with(before) && held.ends_with(after)
    }
}

/// The place of a definition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Spot {
    /// A file of the crate, and the first byte of the name in the outline of that file.
    Crate(String, usize),
    /// The record name and definition number in another crate. Use [`Places::find`] to locate the definition.
    Record(String, u32),
}

/// A definition that an answer names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Defined {
    /// Its path from the root of its crate.
    pub path: String,
    /// Its place. A definition of the standard library, or one that a macro of another crate writes, has none.
    pub place: Option<Spot>,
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
    /// The length and capacity of the words of the definitions.
    words: (usize, usize),
    /// Each item by the number of its file and its first byte in the source: its place in the engine.
    places: Map<(u32, u32), (usize, usize)>,
    /// Paths depend on the crates that this source can name.
    paths: OnceCell<Paths>,
}

impl<'a> Drafts<'a> {
    /// The definitions of a crate over the store of the other crates.
    #[must_use]
    pub fn new(source: &'a Source<'a>, store: Store, cfg: &'a dyn Fn(&str, Option<&str>) -> Option<bool>) -> Self {
        let mut world = World::new(store, source).definitions();
        let words = world.cx.s.t.keep();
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
            paths: OnceCell::new(),
            world: Some(world),
            words,
            places,
        }
    }

    /// Give the item of a draft its types and ask about them. An item without a place in the crate has no types.
    fn read<R>(
        &mut self,
        draft: &Draft<'_>,
        ask: impl FnOnce(&mut World<'_>, &Answers, At, &SyntaxTree<'_>) -> R,
    ) -> Option<R> {
        let file = self.source.number(draft.path)?;
        let own = self.source.krate.expansion()?.source(draft.path)?;
        let new = draft.compared(own);
        // An edit of the outline moves the items behind it. An item with another head has no place.
        let equal = |(a, b): &(&u8, &u8)| a == b;
        let same = if own == new {
            own.len()
        } else {
            own.iter().zip(new).take_while(equal).count()
        };
        let (old, moved) = (own[same..].iter().rev(), new[same..].iter().rev());
        let tail = new.len() - old.zip(moved).take_while(equal).count();
        let place = |(at, head): &(u32, Range<usize>)| {
            let moved = || (head.start >= tail).then(|| head.start + own.len() - new.len());
            let from = if head.end <= same { head.start } else { moved()? };
            Some((*at, *self.places.get(&(file, row(from)))?))
        };
        let places: Vec<_> = draft.places.iter().filter_map(place).collect();
        let tree = draft
            .item
            .filter(|n| n.edition() == self.source.edition)
            .and_then(SyntaxNode::item_file)
            .unwrap_or_else(|| parse(draft.item.map_or(&[], SyntaxNode::text), self.source.edition));
        let tree = tree.open_at(draft.cursor as usize, |name| !self.source.krate.defines_macro(name));
        let ast = Ast::new(&tree)?;
        let start = draft.places.first().map_or(0, |place| place.0);
        let item = |id: &Id| ast.get(*id).kind == A::StItem && ast.lo(*id) == start;
        let id = (0..pos(ast.nodes.len())).find(item);
        let world = self.world.take()?;
        let known = places.first().filter(|place| place.0 == start && id.is_some());
        let d = known.map_or(NO, |(_, (from, lo))| world.local(*from, *lo));
        let nodes = ast.nodes.len();
        let krate = self.source.krate;
        let module = krate.files().position(|(path, _)| path == draft.path);
        let mut source: Source<'_> = self.source.clone();
        source.draft = Slot {
            ast: ast.into(),
            conditions: rsc_resolve::conditions(&tree, self.cfg).into(),
            places: places.into(),
            scope: module.and_then(|file| krate.module_in(file, &draft.inside)),
        };
        let mut world = world.over(&source);
        let file = row(source.files.len());
        let mut answers = Answers::default();
        answers.ty.resize(source.files.len(), Vec::new());
        answers.ty.push(vec![NO; nodes]);
        if let Some(id) = id.filter(|_| d != NO) {
            infer_one(&mut world, Site { d, file, id, start }, &mut answers);
            world.cx.clear();
        }
        let answer = ask(&mut world, &answers, At { file, start, d }, &tree);
        let mut world = world.definitions();
        world.cx.s.t.release(self.words);
        self.world = Some(world.over(self.source));
        Some(answer)
    }

    /// The names that can complete the one at the cursor. `wanted` selects the names that the code can use now. `far` gives
    /// the order of a name that needs an import, or none for a name that the list leaves out. The list has the first
    /// [`IMPORTS`] of these. No answer when nothing tells what stands before the cursor.
    pub fn offers(
        &mut self,
        draft: &Draft<'_>,
        wanted: &dyn Fn(&str) -> bool,
        far: &dyn Fn(&str) -> Option<usize>,
    ) -> Option<Vec<Offer>> {
        let paths = std::mem::take(&mut self.paths);
        let offers = self.read(draft, |w, answers, at, tree| {
            let ast = w.src.ast(at.file);
            let at = w.within(at, draft.cursor);
            let named = |id: &Id| {
                let n = ast.get(*id);
                matches!(n.kind, A::Field | A::Seg | A::FieldInit | A::PatField) && n.a == draft.cursor
            };
            let id = (0..pos(ast.nodes.len())).find(named);
            let up = id.and_then(|id| {
                if ast.get(id).kind == A::Seg {
                    parent(ast, id)
                } else {
                    Some(id)
                }
            });
            // A call takes the value that the function returns.
            let called = |up| parent(ast, up).filter(|call| ast.get(*call).kind == A::Call && ast.kid(*call, 0) == up);
            let whole = up.map(|up| called(up).unwrap_or(up));
            let list = Listing {
                wanted,
                far,
                want: whole.map_or(Terms::ERROR, |id| w.wanted(at.file, id, answers)),
                name: whole.and_then(|id| w.place_name(at.file, id, answers)),
                next: draft.next,
                place: draft.place,
                paths: &paths,
            };
            let Some(before) = &draft.before else {
                let field = up.filter(|up| matches!(ast.get(*up).kind, A::FieldInit | A::PatField));
                let fields = field.and_then(|field| w.other_fields(at, (parent(ast, field)?, field), answers, &list));
                if fields.is_some() {
                    return fields;
                }
                let locals = w.bound(at, draft, answers, tree);
                return Some(w.without_path(at, locals, &list));
            };
            let found = up.and_then(|up| match ast.get(up).kind {
                A::Field | A::MethodCall => {
                    let recv = answers.ty[at.file as usize][ast.kid(up, 0) as usize];
                    w.after_dot(at, recv, &list)
                }
                A::Path => {
                    let count = ast.kids(up).iter().position(|seg| Some(*seg) == id)?;
                    if let Some(of) = w.prefix_trait(at, up, count) {
                        return Some(w.after_trait(of, &list));
                    }
                    let ty = w.prefix_ty(at, up, count);
                    w.after_type(at, ty, &list)
                }
                _ => None,
            });
            found.or_else(|| w.after_path(at, before, &list))
        });
        self.paths = paths;
        offers.flatten()
    }

    /// The innermost call whose parentheses hold the cursor. An argument of several lines hides its call. No answer for a
    /// callee without a name.
    pub fn call(&mut self, draft: &Draft<'_>) -> Option<Called> {
        let called = self.read(draft, |w, answers, at, _| {
            if at.d == NO {
                return None;
            }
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
    pub fn locals(&mut self, draft: &Draft<'_>) -> Option<Vec<(Range<usize>, String)>> {
        let locals = self.read(draft, |w, answers, at, _| {
            let named = |n: &&Node| matches!(n.kind, A::PatIdent | A::PatField);
            let typed = w.src.ast(at.file).nodes.iter().filter(named).filter_map(|n| {
                let t = *answers.names.get(&(at.file, n.a))?;
                Some((draft.place(n.a)..draft.place(n.b), text(w, t, Print::Editor(at.d))?))
            });
            (at.d != NO).then(|| typed.collect())
        });
        locals.flatten()
    }

    /// Each definition in the type of the name before the cursor, the outer one first. A function has the type that it
    /// returns, and a struct has its own. No answer when the type is not known.
    pub fn types(&mut self, draft: &Draft<'_>) -> Option<Vec<Defined>> {
        let types = self.read(draft, |w, answers, at, _| {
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

/// The node with the name that ends at a byte. A pattern comes after the path that it was before the parser knew more.
fn name_before(ast: &Ast<'_>, end: u32) -> Option<Id> {
    (0..pos(ast.nodes.len())).rfind(|id| match ast.get(*id) {
        Node {
            kind: A::StItem | A::Variant,
            ..
        } => ast.item_of(*id).name.1 == end,
        Node {
            kind: A::UseTree,
            lo,
            hi,
            ..
        } => lo < end && end <= hi,
        n => {
            let named = matches!(
                n.kind,
                A::PatIdent | A::PatField | A::Field | A::TupleField | A::FieldInit | A::FieldDef
            );
            (named || matches!(n.kind, A::Seg | A::GenParam | A::Mac)) && n.b == end
        }
    })
}

/// The node that holds a node. It comes later in the tree.
fn parent(ast: &Ast<'_>, id: Id) -> Option<Id> {
    (id + 1..pos(ast.nodes.len())).find(|up| ast.kids(*up).contains(&id))
}

impl<'a> World<'a> {
    /// Drop each reference to a temporary term before another draft can use its number.
    fn definitions(mut self) -> Self {
        self.cx = Cx::with(self.cx.s, self.cx.k);
        self.types = Vec::new();
        self.consts = Vec::new();
        self.scope = self.cx.env.clone();
        self.scopes = Map::default();
        self
    }

    fn defined(&self, d: D) -> Defined {
        let s = &self.cx.s;
        let place = match s.recorded(d) {
            (NO, _) => self.spot(d).map(|(file, at)| Spot::Crate(file.to_owned(), at as usize)),
            (record, row) => Some(Spot::Record(s.names.text(record).to_owned(), row)),
        };
        Defined {
            path: s.names_to(d),
            place,
        }
    }

    /// The scope of a byte: that of the innermost block with items around it.
    fn within(&self, at: At, byte: u32) -> At {
        let ast = self.src.ast(at.file);
        // The node that holds a node comes later in the tree.
        let holds = |n: Node| n.kind == A::Block && n.lo < byte && byte <= n.hi;
        let mut blocks = (0..pos(ast.nodes.len())).filter(|id| holds(ast.get(*id)));
        let start = blocks.find_map(|block| self.src.scope(at, ast.kids(block)));
        At {
            start: start.unwrap_or(at.start),
            ..at
        }
    }

    /// The local names in scope at the cursor, the nearest one first, each with its type, and then the type parameters.
    fn bound<'t>(
        &self,
        at: At,
        draft: &Draft<'t>,
        answers: &Answers,
        tree: &'t SyntaxTree<'_>,
    ) -> Vec<(&'t str, What, T)> {
        let cursor = draft.cursor as usize;
        let mut out = Vec::new();
        if let Some(function) = function(tree, cursor) {
            let locals = Locals::scope(function, cursor);
            for local in locals.visible().iter().filter_map(|index| locals.get(*index)) {
                let what = match local.kind {
                    LocalKind::Generic => What::Generic,
                    LocalKind::Parameter | LocalKind::Binding | LocalKind::Label => What::Local,
                };
                let name = tree.root().slice(local.name.clone()).unwrap_or_default();
                let t = answers.names.get(&(at.file, row(local.name.start)));
                out.push((name.trim_start_matches("r#"), what, t.copied().unwrap_or(Terms::ERROR)));
            }
        }
        out.extend(draft.generics.iter().map(|&name| {
            let own = name == "Self";
            let what = if own { What::Keyword } else { What::Generic };
            (name, what, Terms::ERROR)
        }));
        out
    }

    /// The type of the name that ends at `end`.
    fn type_before(&mut self, at: At, end: u32, answers: &Answers) -> Option<T> {
        let (src, ty) = (self.src, &answers.ty[at.file as usize]);
        let ast = src.ast(at.file);
        let id = name_before(ast, end)?;
        let (n, at) = (ast.get(id), self.within(at, ast.get(id).a));
        let t = match n.kind {
            A::PatIdent | A::PatField => *answers.names.get(&(at.file, n.a))?,
            A::Field | A::TupleField | A::Mac => ty[id as usize],
            // `S { x }` has no other expression.
            A::FieldInit => ty[if ast.kid(id, 0) == NONE { id } else { ast.kid(id, 0) } as usize],
            A::FieldDef => self.ty(at, ast.kid(id, 1)),
            A::StItem if at.d == NO => return None,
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

/// A draft keeps only the types of the definitions. A closure in each request used to grow the store without limit.
#[test]
fn release_draft_types() {
    use rsc_resolve::{Input, expand::Expanded};

    let cfg = |_: &str, _: Option<&str>| Some(false);
    let input = Input {
        edition: Edition::E2024,
        crates: &[],
        cfg: &cfg,
    };
    let store = Store::default();
    let load = |_: &str| Some(&b"fn f() {}"[..]);
    let expanded = Expanded::read("case", "lib.rs", input, &store, load, || false).expect("one file");
    let krate = expanded.facts();
    let source = Source::new(&krate);
    let mut drafts = Drafts::new(&source, store, &cfg);
    let retained = |drafts: &Drafts<'_>| {
        let cx = &drafts.world.as_ref().expect("definitions").cx;
        (cx.s.t.size(), cx.closures.len())
    };
    let definitions = retained(&drafts);
    for (value, name, ty) in [
        ("1u8", "a", Some("[u8; 3]")),
        ("1u8", "b", None),
        ("true", "a", Some("[bool; 3]")),
    ] {
        let text = format!("fn f() {{ let a = (|| [{value}; 3])(); {name} }}");
        let expected = ty.map(|t| Named::Local(13..14, Some(t.to_owned())));
        let at = text.len() - 2;
        let answer = Draft::read("lib.rs", File::Text(&text, input.edition), at..at, &cfg, |draft, _| {
            drafts.named(draft, true)
        })
        .expect("valid cursor");
        assert_eq!(answer, expected);
        assert_eq!(retained(&drafts), definitions);
    }
}
