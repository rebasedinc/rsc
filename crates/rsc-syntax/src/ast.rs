//! The compact tree that the layout rules read.
//!
//! One pass over the syntax tree gives each expression, pattern, type and statement one node with its children.
//! Whitespace and comments are not in the tree. The comments of the file are in one sorted list.

mod attrs;
mod calls;
mod items;
mod short;

use crate::{Doc, Element, Kind, Literal, NodeKind, SyntaxNode, SyntaxTree};
use alloc::vec::Vec;
use attrs::attrs_at;
pub use attrs::{Attr, Role};
use core::ops::Range;
pub use items::{Form, Item, word};
use short::Short;

/// A position in the source, or an index of the tree.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the tree of a source has 32-bit positions, and the formatter keeps its buffer below 2^31 bytes"
)]
#[must_use]
pub const fn pos(n: usize) -> u32 {
    n as u32
}

/// Is this comment documentation?
#[must_use]
pub fn is_doc(comment: &[u8]) -> bool {
    match comment {
        [b'/', b'/' | b'*', b'!', ..] => true,
        [b'/', b'/', b'/', rest @ ..] => rest.first() != Some(&b'/'),
        [b'/', b'*', b'*', rest @ ..] => !matches!(rest.first(), Some(b'*' | b'/')),
        _ => false,
    }
}

/// The index of a node.
pub type Id = u32;
/// No node.
pub const NONE: Id = u32::MAX;

/// The expressions and types that can stand in each other. The rules call themselves for each level, so the limit keeps
/// them on the 2 MiB stack of a thread. The files of 1,783 published crates need 65 levels at most.
const MOST_NESTED: usize = 256;

/// The expressions on the left side of each other whose rules can call themselves. A longer list uses a loop.
pub const SHORT_LIST: usize = 16;

/// The kind of a node. The comment gives its children and the meaning of `a` and `b`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[repr(u8)]
pub enum K {
    /// A literal token. `a`: 1 for a string that can hold a line end, 2 for a raw string.
    Lit,
    /// Segments. `a`: the type of `<T as ..>` or `NONE`. `b`: the number of segments inside the brackets.
    Path,
    /// `a..b`: the name. With `ANGLE` the children are the arguments, with `PAREN` they are the output or `NONE`, then
    /// the inputs.
    Seg,
    /// `!x`, `-x`, `*x`: `[x]`.
    Unary,
    /// `&x`, `&mut x`, `&raw const x`: `[x]`. `a..b`: the operator.
    Ref,
    /// `[lhs, rhs]`. `a..b`: the operator.
    Binary,
    /// `[lhs, rhs]`.
    Assign,
    /// `[lhs, rhs]`. `a..b`: the operator.
    AssignOp,
    /// `[value, type]`.
    Cast,
    /// `[lhs or NONE, rhs or NONE]`. `a..b`: the operator.
    Range,
    /// `let pat = expr` in a condition: `[pat, expr]`.
    Let,
    /// `[receiver]`. `a..b`: the name.
    Field,
    /// `[receiver]`. `a..b`: the number.
    TupleField,
    /// `[receiver]`.
    Await,
    /// `[receiver]`.
    Try,
    /// `[inner]`.
    Paren,
    /// `[receiver, segment, arguments..]`. `a..b`: the parentheses.
    MethodCall,
    /// `[callee, arguments..]`. `a..b`: the parentheses.
    Call,
    /// `[base, index]`. `a`: the bracket.
    Index,
    /// Elements.
    Tup,
    /// Elements.
    Array,
    /// `[element, length]`.
    Repeat,
    /// `[path, fields..]`. `a`: the brace.
    Struct,
    /// `[value or NONE]`. `a..b`: the name.
    FieldInit,
    /// `..base`: `[base]`.
    FieldBase,
    /// `..`
    FieldRest,
    /// `[condition, block, else or NONE]`.
    If,
    /// `[condition, block]`. `b`: the end of the label or 0.
    While,
    /// `[pattern, iterator, block]`. `b`: the end of the label or 0.
    For,
    /// `[block]`. `b`: the end of the label or 0.
    Loop,
    /// `[scrutinee, arms..]`. `a`: the brace.
    Match,
    /// `[pattern, guard or NONE, body]`. `a`: the arrow. `b`: the comma or 0.
    Arm,
    /// Statements. `a`: the brace. `b`: the end of the label or 0.
    Block,
    /// `try bikeshed T {}`: `[type, block]`.
    TryAs,
    /// `[body, output or NONE, parameters..]`. `a..b`: the bars. With `GLOBAL` it has a binder, see `Ast::binder_of`.
    Closure,
    /// `[pattern, type or NONE]`.
    Param,
    /// `[value or NONE]`.
    Ret,
    /// `[value or NONE]`.
    Yield,
    /// `[value or NONE]`.
    Become,
    /// `[value or NONE]`. `a..b`: the label, or two equal numbers.
    Break,
    /// `a..b`: the label, or two equal numbers.
    Continue,
    /// Arguments, when `PARSED` is set. `a`: the open delimiter. `b`: the end of the path. With `REST` the call is
    /// `vec![x; n]`, with `ITEMS` each argument is an item. With `LAZY` the children are `FieldDef`, with `SELECT`
    /// `SelectArm`. In a tree of [`SyntaxTree::open`], a standard macro has the arguments that it declares, such as
    /// `[value, ArgPat, ArgWord, condition]` for `matches!(value, pattern if condition)`.
    Mac,
    /// An argument of a macro call that is a type: `[type]`.
    ArgType,
    /// `[pattern]`.
    ArgPat,
    /// `[StItem]`.
    ArgItem,
    /// One reserved word.
    ArgWord,
    /// An arm of `cfg_select!`: `[meta item or NONE, body]`. `a`: the arrow. `b`: the comma or 0.
    SelectArm,
    /// A meta item. `a..b`: the path. With `PAREN` the children are the items of the list, with `REST` the value.
    Meta,
    /// `_`
    Underscore,

    /// `[pattern, type or NONE, value or NONE, else block or NONE]`.
    StLet,
    /// `[expression]`, with `SEMI`.
    StExpr,
    /// `;`
    StEmpty,
    /// An item. `a`: its index in the items. The children are its parameters, fields, variants or items.
    StItem,
    /// A branch of a macro definition: `[body]`. `a`: the end of the matcher.
    Branch,
    /// A file: its items.
    File,
    /// A variant. `a`: its index in the items. The children are its fields.
    Variant,
    /// `[visibility or NONE, type, value or NONE]`. `a..b`: the name, or two equal numbers.
    FieldDef,
    /// `[pattern or NONE, type]`.
    FnParam,
    /// `&'a mut self`, `self: T`: `[type or NONE]`. `a..b`: the lifetime, or two equal numbers.
    SelfParam,
    /// One path in an import: names, then the items of its list. `a`: the number of names. With `PAREN`, `b` is the
    /// brace of the list. With `REST`, `b..` is the new name.
    UseTree,
    /// One name in an import, or `*`.
    UseName,
    /// Parameters.
    Generics,
    /// `[bounds or NONE, type of a constant or NONE, default or NONE]`. `a..b`: the name.
    GenParam,
    /// Predicates.
    Where,
    /// `[type or lifetime, parameters of a binder.., bounds..]`. `a`: the number of parameters.
    Pred,
    /// `[Mac]`, with `SEMI`.
    StMac,

    /// `a..b`: the name. `[pattern or NONE]`.
    PatIdent,
    /// `_`.
    PatWild,
    /// `..`.
    PatRest,
    /// `[expression]`.
    PatExpr,
    /// `[path]`.
    PatPath,
    /// Patterns in parentheses, with a comma or a `..`.
    PatTup,
    /// `[path, patterns..]`. `a..b`: the parentheses.
    PatTupStruct,
    /// `[path, fields..]`. `a`: the brace. With `REST` a `..` ends the fields.
    PatStruct,
    /// `[pattern or NONE]`. `a..b`: the name.
    PatField,
    /// Patterns in brackets.
    PatSlice,
    /// `[pattern]`.
    PatRef,
    /// The alternatives between `|`.
    PatOr,
    /// `[lhs or NONE, rhs or NONE]`. `a..b`: the operator.
    PatRange,
    /// `[inner]`.
    PatParen,

    /// `[type]`. `a..b`: the lifetime, or two equal numbers.
    TyRef,
    /// `[type]`.
    TyPtr,
    /// `[type]`.
    TySlice,
    /// `[type, length]`.
    TyArray,
    /// Types in parentheses, with a comma or without a type.
    TyTup,
    /// `[type]`.
    TyParen,
    /// `!`.
    TyNever,
    /// `_`.
    TyInfer,
    /// `[output or NONE, parameters..]`. `a..b`: the ABI string, or two equal numbers.
    TyFn,
    /// `...`.
    TyVariadic,
    /// `unsafe<..> T`: `[type, parameters..]`.
    TyUnsafe,
    /// Bounds.
    TyDyn,
    /// Bounds.
    TyImpl,
    /// Bounds without a keyword.
    TyBounds,
    /// `[path, parameters of a binder..]`. `a..b`: the modifiers, or two equal numbers.
    Bound,
    /// `use<..>`: arguments.
    BoundUse,
    /// A lifetime.
    Lifetime,
    /// `[name, type]`.
    BindEq,
    /// `[name, bounds..]`.
    BindBound,
    /// `[expression]`.
    ConstArg,

    /// A construct without a rule. It keeps its source. A `match` up to an arm without a body also keeps the children of a
    /// [`K::Match`].
    Raw,
    /// An expression or a type inside 256 others. Only the tree of [`Ast::partial`] has one.
    Deep,
}

/// `&mut`, `ref mut`, `*mut`.
pub const MUT: u16 = 1;
/// A trailing `;`.
pub const SEMI: u16 = 1 << 1;
/// `unsafe`.
pub const UNSAFE: u16 = 1 << 2;
/// `const`.
pub const CONST: u16 = 1 << 3;
/// `async`.
pub const ASYNC: u16 = 1 << 4;
/// `move`.
pub const MOVE: u16 = 1 << 5;
/// `gen`.
pub const GEN: u16 = 1 << 6;
/// `try`.
pub const TRY: u16 = 1 << 7;
/// Arguments in `<>`.
pub const ANGLE: u16 = 1 << 8;
/// Arguments in `()`.
pub const PAREN: u16 = 1 << 9;
/// A path starts with `::`, a segment has `::` in front of `<`.
pub const GLOBAL: u16 = 1 << 10;
/// `ref`.
pub const REF: u16 = 1 << 11;
/// A `..` ends the fields.
pub const REST: u16 = 1 << 12;
/// `static` closure.
pub const STATIC: u16 = 1 << 13;
/// `x.match {}`.
pub const POSTFIX: u16 = REF;
/// `pin` behind `&` or `ref`.
pub const PIN: u16 = STATIC;
/// `extern`, or `await` in a `for await` loop.
pub const EXTERN: u16 = 1 << 14;
/// `use` closure, or `|` in front of a pattern.
pub const USE: u16 = 1 << 15;
/// The arguments of a macro call are in the tree.
pub const PARSED: u16 = 1;
/// Each argument of a macro call is an item.
pub const ITEMS: u16 = 1 << 1;
/// The elements of `lazy_static!`.
pub const LAZY: u16 = 1 << 2;
/// The arms of `cfg_select!`.
pub const SELECT: u16 = 1 << 3;

/// A range of `Ast::ids`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Span {
    /// The first index.
    pub start: u32,
    /// The number of children.
    pub len: u32,
}

/// One node.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    /// The kind, which gives the meaning of the other fields.
    pub kind: K,
    /// `Ast::attrs` can have attributes of this node.
    has_attrs: bool,
    /// The words and marks of the node, such as [`MUT`].
    pub flags: u16,
    /// The start in the source, without outer attributes.
    pub lo: u32,
    /// The end in the source.
    pub hi: u32,
    /// The children.
    pub kids: Span,
    /// A number that the kind explains.
    pub a: u32,
    /// A number that the kind explains.
    pub b: u32,
}

/// The tree of one file with the arguments of its macro calls. The default one has no node.
#[derive(Debug, Default)]
pub struct Ast<'a> {
    /// The source.
    pub src: &'a [u8],
    /// The node of the file.
    pub root: Id,
    /// Each node. A child stands in front of its parent.
    pub nodes: Vec<Node>,
    /// The items and variants. The field `a` of their node is the index.
    pub items: Vec<Item>,
    /// The children of all nodes.
    ids: Vec<Id>,
    /// The attributes in the order of their nodes.
    attrs: Vec<Attr>,
    /// Each comment: start, end, `true` for a line comment.
    pub comments: Vec<(u32, u32, bool)>,
    /// A literal holds `//` or `/*`.
    pub quoted_marks: bool,
    /// The expressions and types around the current one.
    depth: usize,
    /// The tree has a [`K::Deep`].
    too_deep: bool,
    /// An expression has more than [`SHORT_LIST`] others on its left side.
    pub has_long_list: bool,
    /// The finished left side of the next expression.
    left: Option<Id>,
}

/// A node of a syntax tree. The tree of a macro argument starts at the source position `base`.
#[derive(Clone, Copy)]
struct N<'t> {
    node: SyntaxNode<'t>,
    base: u32,
}

impl<'t> N<'t> {
    fn kind(self) -> NodeKind {
        self.node.kind()
    }

    fn range(self) -> Range<usize> {
        let r = self.node.range();
        r.start + self.base as usize..r.end + self.base as usize
    }

    fn lo(self) -> u32 {
        pos(self.node.range().start) + self.base
    }

    fn hi(self) -> u32 {
        pos(self.node.range().end) + self.base
    }

    fn span(self) -> (u32, u32) {
        (self.lo(), self.hi())
    }

    fn text(self) -> &'t [u8] {
        self.node.text()
    }

    fn single_token(self) -> Option<Kind> {
        self.node.single_token()
    }

    fn children(self) -> impl Iterator<Item = El<'t>> {
        let base = self.base;
        self.node.children().map(move |c| match c {
            Element::Node(node) => El::N(N { node, base }),
            Element::Token(k, r) => El::T(k, pos(r.start) + base, pos(r.end) + base),
        })
    }

    /// The children without white space and comments.
    fn parts(self) -> impl Iterator<Item = El<'t>> {
        self.children().filter(|c| {
            !matches!(
                c,
                El::T(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), ..)
            )
        })
    }

    /// Does a documentation comment stand among the children? Rustc reads it as tokens.
    fn has_doc(self) -> bool {
        self.children()
            .any(|c| matches!(c, El::T(Kind::LineComment(d) | Kind::BlockComment(d), ..) if d != Doc::None))
    }

    /// The left side of an operator, a call or a field, when it is one of these also.
    fn left(self) -> Option<Self> {
        let is_list = |n: Self| matches!(n.kind(), NodeKind::Binary | NodeKind::LetChain | NodeKind::Postfix);
        if !is_list(self) {
            return None;
        }
        let mut parts = self.parts();
        let El::N(mut left) = parts.next()? else { return None };
        if left.method().is_some() && matches!(parts.next(), Some(El::T(Kind::Punct(b'('), ..))) {
            let El::N(receiver) = left.parts().next()? else {
                return None;
            };
            left = receiver;
        }
        is_list(left).then_some(left)
    }

    /// The place of the name of a method in this node. A method call holds its receiver and its name in one more node.
    fn method(self) -> Option<usize> {
        if self.kind() != NodeKind::Postfix {
            return None;
        }
        let mut parts = self.parts().enumerate();
        parts.find(|(_, e)| matches!(e, El::N(o) if o.kind() == NodeKind::Operator && o.text() == b"."))?;
        // The number in `x.0. f()` holds the dot of the method.
        let mut parts = parts.skip_while(|(_, e)| matches!(e, El::T(Kind::Literal(_), ..)));
        let (i, El::T(Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::ForcedKeyword, lo, hi)) = parts.next()?
        else {
            return None;
        };
        let name = &self.text()[(lo - self.lo()) as usize..(hi - self.lo()) as usize];
        // Rust 2015 has a method with this name.
        (name != b"await" || parts.next().is_some()).then_some(i)
    }
}

#[derive(Clone, Copy)]
enum El<'a> {
    N(N<'a>),
    T(Kind, u32, u32),
}

/// The parts of a syntax node. Most nodes have few.
type Els<'t> = Short<El<'t>>;
/// The children of a node.
type Kids = Short<Id>;

/// The filler of a short list.
impl Default for El<'_> {
    fn default() -> Self {
        Self::T(Kind::Whitespace, 0, 0)
    }
}

impl El<'_> {
    fn lo(&self) -> u32 {
        match self {
            El::N(n) => n.lo(),
            El::T(_, lo, _) => *lo,
        }
    }

    fn hi(&self) -> u32 {
        match self {
            El::N(n) => n.hi(),
            El::T(_, _, hi) => *hi,
        }
    }
}

/// 1 for a string that can hold a line end, 2 for a raw string.
fn lit_class(kind: Option<Kind>) -> u32 {
    match kind {
        Some(Kind::Literal(Literal::Str | Literal::ByteStr | Literal::CStr)) => 1,
        Some(Kind::Literal(Literal::RawStr | Literal::RawByteStr | Literal::RawCStr)) => 2,
        _ => 0,
    }
}

impl<'a> Ast<'a> {
    /// The tree of a file, also after [`SyntaxTree::open`]. Nothing when more than 256 expressions and types nest.
    #[must_use]
    pub fn new(tree: &SyntaxTree<'a>) -> Option<Self> {
        let ast = Self::partial(tree);
        (!ast.too_deep).then_some(ast)
    }

    /// The same tree for a reader of [`K::Deep`].
    #[must_use]
    pub fn partial(tree: &SyntaxTree<'a>) -> Self {
        let mut ast = Self {
            src: tree.source(),
            ..Self::default()
        };
        let node = tree.root();
        for (kind, r) in node.tokens() {
            match kind {
                Kind::LineComment(_) => ast.comments.push((pos(r.start), pos(r.end), true)),
                Kind::BlockComment(_) => ast.comments.push((pos(r.start), pos(r.end), false)),
                Kind::Literal(_) => {
                    let text = &tree.source()[r];
                    ast.quoted_marks |= text.windows(2).any(|w| w == b"//" || w == b"/*");
                }
                _ => {}
            }
        }
        ast.root = ast.file(N { node, base: 0 });
        ast
    }

    /// The node of an index.
    pub fn get(&self, id: Id) -> Node {
        self.nodes[id as usize]
    }

    /// The children of a node.
    pub fn kids(&self, id: Id) -> &[Id] {
        let s = self.nodes[id as usize].kids;
        &self.ids[s.start as usize..(s.start + s.len) as usize]
    }

    /// The child `i` of a node.
    pub fn kid(&self, id: Id, i: usize) -> Id {
        self.kids(id)[i]
    }

    /// The source in `lo..hi`.
    pub fn text(&self, lo: u32, hi: u32) -> &'a [u8] {
        &self.src[lo as usize..hi as usize]
    }

    /// The text in front of `at` in its row.
    pub fn row_front(&self, at: u32) -> &[u8] {
        self.src[..at as usize]
            .rsplit(|b| *b == b'\n')
            .next()
            .unwrap_or_default()
    }

    /// The start of the first comment in `lo..hi`.
    pub fn first_comment(&self, lo: u32, hi: u32) -> Option<u32> {
        let i = self.comments.partition_point(|c| c.1 <= lo);
        self.comments.get(i).map(|c| c.0).filter(|start| *start < hi)
    }

    /// Is there a comment in `lo..hi`?
    pub fn has_comment(&self, lo: u32, hi: u32) -> bool {
        self.first_comment(lo, hi).is_some()
    }

    /// Is there a comment in `lo..hi` that is no documentation?
    pub fn has_plain_comment(&self, lo: u32, hi: u32) -> bool {
        let first = self.comments.partition_point(|c| c.1 <= lo);
        let mut comments = self.comments[first..].iter().take_while(|c| c.0 < hi);
        comments.any(|c| !is_doc(self.text(c.0, c.1)))
    }

    /// The end of the comments behind `at` in its row. It is `at` when other text follows them in that row.
    pub fn row_comments(&self, at: u32) -> u32 {
        let first = self.comments.partition_point(|c| c.1 <= at);
        let mut end = at;
        for c in &self.comments[first..] {
            let gap = self.text(end, c.0);
            if gap.contains(&b'\n') || !gap.trim_ascii().is_empty() || is_doc(self.text(c.0, c.1)) {
                break;
            }
            end = c.1;
        }
        let rest = &self.src[end as usize..];
        let row = &rest[..rest.iter().position(|b| *b == b'\n').unwrap_or(rest.len())];
        if row.trim_ascii().is_empty() { end } else { at }
    }

    /// Does a `break` inside this node have a value?
    pub fn breaks_with_value(&self, id: Id) -> bool {
        let lo = self.nodes[id as usize].lo;
        // The parts of a node are directly in front of it.
        let mut parts = self.nodes[..id as usize].iter().rev().take_while(|n| n.lo >= lo);
        parts.any(|n| n.kind == K::Break && self.ids[n.kids.start as usize] != NONE)
    }

    /// The attributes of a node, outer and inner.
    pub fn attrs(&self, id: Id) -> &[Attr] {
        if !self.nodes[id as usize].has_attrs {
            return &[];
        }
        let start = self.attrs.partition_point(|a| a.id < id);
        let len = self.attrs[start..].partition_point(|a| a.id == id);
        &self.attrs[start..start + len]
    }

    /// Does an attribute or a documentation comment stand in front of the node?
    pub fn has_outer_attr(&self, id: Id) -> bool {
        self.attrs(id).iter().any(|a| !a.inner)
    }

    /// Does the node hold an inner attribute or an inner documentation comment?
    pub fn has_inner_attr(&self, id: Id) -> bool {
        self.attrs(id).iter().any(|a| a.inner)
    }

    /// The start of a node with its outer attributes.
    pub fn lo(&self, id: Id) -> u32 {
        let lo = self.nodes[id as usize].lo;
        self.attrs(id).iter().find(|a| !a.inner).map_or(lo, |a| a.lo.min(lo))
    }

    fn push(&mut self, kind: K, (lo, hi): (u32, u32), kids: &[Id], a: u32, b: u32, flags: u16) -> Id {
        let start = pos(self.ids.len());
        self.ids.extend_from_slice(kids);
        let id = pos(self.nodes.len());
        self.nodes.push(Node {
            kind,
            has_attrs: false,
            flags,
            lo,
            hi,
            kids: Span {
                start,
                len: pos(kids.len()),
            },
            a,
            b,
        });
        id
    }

    fn raw(&mut self, n: N<'_>) -> Id {
        self.push(K::Raw, n.span(), &[], 0, 0, 0)
    }

    fn els<'t>(&self, n: N<'t>) -> Els<'t> {
        n.parts().collect()
    }

    /// Lower a part that can hold itself.
    fn nested(&mut self, n: N<'_>, lower: fn(&mut Self, N<'_>) -> Id) -> Id {
        if self.depth == MOST_NESTED {
            self.too_deep = true;
            return self.push(K::Deep, n.span(), &[], 0, 0, 0);
        }
        self.depth += 1;
        let id = lower(self, n);
        self.depth -= 1;
        id
    }

    /// An expression with its attributes and its label.
    fn unit(&mut self, els: &[El<'_>], i: &mut usize) -> Id {
        if let Some(id) = self.left.take() {
            *i += 1;
            return id;
        }
        let found = attrs_at(els, i);
        let mut label = None;
        if let (Some(El::T(Kind::Lifetime | Kind::RawLifetime, lo, _)), Some(El::T(Kind::Punct(b':'), _, end))) =
            (els.get(*i), els.get(*i + 1))
        {
            label = Some((*lo, *end));
            *i += 2;
        }
        let Some(El::N(n)) = els.get(*i) else {
            // A token where an expression must be: keep it.
            let (lo, hi) = match els.get(*i) {
                Some(El::T(_, lo, hi)) => (*lo, *hi),
                _ => (0, 0),
            };
            *i += 1;
            return self.push(K::Raw, (lo, hi), &[], 0, 0, 0);
        };
        *i += 1;
        let id = self.expr(*n);
        if let Some((lo, end)) = label {
            let node = &mut self.nodes[id as usize];
            node.lo = lo;
            node.b = end;
        }
        if !found.is_empty() {
            self.set_attrs(id, &found, false);
        }
        id
    }

    /// Lower one expression.
    fn expr(&mut self, n: N<'_>) -> Id {
        self.nested(n, Self::expr_list)
    }

    /// A list of operators, calls or fields nests on its left side, so a loop reads that side.
    fn expr_list(&mut self, mut n: N<'_>) -> Id {
        let mut outer = Vec::new();
        while let Some(left) = n.left() {
            outer.push(n);
            n = left;
        }
        self.has_long_list |= outer.len() > SHORT_LIST;
        let mut id = self.expr_rule(n);
        while let Some(n) = outer.pop() {
            self.left = Some(id);
            id = self.expr_rule(n);
        }
        id
    }

    fn expr_rule(&mut self, n: N<'_>) -> Id {
        let (lo, hi) = n.span();
        match n.kind() {
            NodeKind::Literal => self.push(K::Lit, (lo, hi), &[], lit_class(n.single_token()), 0, 0),
            NodeKind::Path => self.path(n),
            NodeKind::Block => self.block(n, lo, 0, 0),
            NodeKind::Prefix => {
                let els = self.els(n);
                let Some(El::N(op)) = els.first() else {
                    return self.raw(n);
                };
                let op = op.range();
                let kind = if self.src[op.start] == b'&' { K::Ref } else { K::Unary };
                let mut i = 1;
                let x = self.unit(&els, &mut i);
                self.push(kind, (lo, hi), &[x], pos(op.start), pos(op.end), 0)
            }
            NodeKind::Binary => {
                let els = self.els(n);
                let mut i = 0;
                let lhs = self.unit(&els, &mut i);
                let Some(El::N(op)) = els.get(i) else {
                    return self.raw(n);
                };
                i += 1;
                let text = op.text();
                let or = op.range();
                let (a, b) = (pos(or.start), pos(or.end));
                if text == b"as" {
                    let Some(El::N(ty)) = els.get(i) else {
                        return self.raw(n);
                    };
                    let ty = self.ty(*ty);
                    return self.push(K::Cast, (lo, hi), &[lhs, ty], a, b, 0);
                }
                let rhs = self.unit(&els, &mut i);
                let kind = match text {
                    b"=" => K::Assign,
                    b"==" | b"<=" | b">=" | b"!=" => K::Binary,
                    _ if text.ends_with(b"=") => K::AssignOp,
                    _ => K::Binary,
                };
                self.push(kind, (lo, hi), &[lhs, rhs], a, b, 0)
            }
            NodeKind::LetChain => {
                let els = self.els(n);
                let mut i = 0;
                let lhs = self.unit(&els, &mut i);
                let Some(El::N(op)) = els.get(i) else {
                    return self.raw(n);
                };
                i += 1;
                let or = op.range();
                let rhs = self.unit(&els, &mut i);
                self.push(K::Binary, (lo, hi), &[lhs, rhs], pos(or.start), pos(or.end), 0)
            }
            NodeKind::Let => {
                let els = self.els(n);
                let mut i = 1;
                let pat = self.pats(&els, &mut i);
                if !matches!(els.get(i), Some(El::T(Kind::Punct(b'='), ..))) {
                    return self.raw(n);
                }
                i += 1;
                let x = self.unit(&els, &mut i);
                self.push(K::Let, (lo, hi), &[pat, x], 0, 0, 0)
            }
            NodeKind::Range => {
                let els = self.els(n);
                let mut i = 0;
                let is_op = |e: Option<&El<'_>>| matches!(e, Some(El::N(o)) if o.kind() == NodeKind::Operator);
                let lhs = if is_op(els.first()) {
                    NONE
                } else {
                    self.unit(&els, &mut i)
                };
                let Some(El::N(op)) = els.get(i) else {
                    return self.raw(n);
                };
                let or = op.range();
                i += 1;
                let rhs = if i < els.len() { self.unit(&els, &mut i) } else { NONE };
                self.push(K::Range, (lo, hi), &[lhs, rhs], pos(or.start), pos(or.end), 0)
            }
            NodeKind::Postfix => self.postfix(n),
            NodeKind::Aggregate => self.aggregate(n),
            NodeKind::Expression => self.keyword(n),
            NodeKind::Condition => {
                let els = self.els(n);
                self.unit(&els, &mut 0)
            }
            _ => self.raw(n),
        }
    }

    /// The parts of a list in delimiters, from `*i` behind the open delimiter to the close delimiter.
    fn list(&mut self, els: &[El<'_>], i: &mut usize, close: u8, out: &mut Kids) {
        while let Some(e) = els.get(*i) {
            match e {
                El::T(Kind::Punct(p), ..) if *p == close => break,
                El::T(Kind::Punct(b','), ..) => *i += 1,
                _ => {
                    let id = self.unit(els, i);
                    out.push(id);
                }
            }
        }
    }

    fn postfix(&mut self, n: N<'_>) -> Id {
        let id = self.postfix_rule(n);
        self.raise_attrs(id);
        id
    }

    /// Attributes in front of a call, a field or an index belong to the whole expression.
    fn raise_attrs(&mut self, id: Id) {
        if let Some(&recv) = self.kids(id).first()
            && self.has_outer_attr(recv)
        {
            let start = self.nodes[recv as usize].lo;
            let mut moved = Vec::new();
            self.attrs.retain(|a| {
                let own = a.id == recv && !a.inner;
                if own {
                    moved.push(Attr { id, ..*a });
                }
                !own
            });
            self.nodes[id as usize].lo = start;
            for a in moved {
                self.put_attr(a);
            }
        }
    }

    /// The tuple fields of `id` in the literals from `*i`: `0`, `0.1`, or `0.` in front of the next field.
    fn numbers(&mut self, els: &[El<'_>], i: &mut usize, mut id: Id) -> Id {
        let lo = self.get(id).lo;
        while let Some(El::T(Kind::Literal(_), a, b)) = els.get(*i) {
            *i += 1;
            let mut start = *a;
            for part in self.text(*a, *b).split(|c| *c == b'.') {
                let end = start + pos(part.len());
                if !part.is_empty() {
                    id = self.push(K::TupleField, (lo, end), &[id], start, end, 0);
                    self.raise_attrs(id);
                }
                start = end + 1;
            }
        }
        id
    }

    fn postfix_rule(&mut self, n: N<'_>) -> Id {
        let (lo, hi) = n.span();
        let els = self.els(n);
        let mut i = 0;
        let found = attrs_at(&els, &mut i);
        if let (Some(El::N(member)), Some(El::T(Kind::Punct(b'('), open, _))) = (els.get(i), els.get(i + 1))
            && let Some(name) = member.method()
        {
            let inner = self.els(*member);
            let mut at = 0;
            let recv = self.unit(&inner, &mut at);
            if !found.is_empty() {
                self.set_attrs(recv, &found, false);
            }
            let recv = self.numbers(&inner, &mut (at + 1), recv);
            let seg = self.name_with_args(&inner, name);
            let mut kids = Kids::of(&[recv, seg]);
            i += 2;
            self.list(&els, &mut i, b')', &mut kids);
            return self.push(K::MethodCall, (lo, hi), &kids, *open, hi, 0);
        }
        let mut i = 0;
        let recv = self.unit(&els, &mut i);
        match els.get(i) {
            Some(El::T(Kind::Punct(b'('), open, _)) => {
                let mut kids = Kids::of(&[recv]);
                i += 1;
                self.list(&els, &mut i, b')', &mut kids);
                self.push(K::Call, (lo, hi), &kids, *open, hi, 0)
            }
            Some(El::T(Kind::Punct(b'['), open, _)) => {
                i += 1;
                let index = self.unit(&els, &mut i);
                self.push(K::Index, (lo, hi), &[recv, index], *open, hi, 0)
            }
            Some(El::N(op)) if op.text() == b"?" => self.push(K::Try, (lo, hi), &[recv], 0, 0, 0),
            Some(El::N(op)) if op.text() == b"." => {
                i += 1;
                let recv = self.numbers(&els, &mut i, recv);
                match els.get(i) {
                    None => recv,
                    Some(El::T(_, a, b)) if els.len() == i + 1 => {
                        if self.text(*a, *b) == b"await" {
                            self.push(K::Await, (lo, hi), &[recv], 0, 0, 0)
                        } else {
                            self.push(K::Field, (lo, hi), &[recv], *a, *b, 0)
                        }
                    }
                    _ => self.raw(n),
                }
            }
            _ => self.raw(n),
        }
    }

    /// One segment: a name, then its arguments in `els`.
    fn name_with_args(&mut self, els: &[El<'_>], at: usize) -> Id {
        let Some(El::T(_, a, b)) = els.get(at) else {
            return self.push(K::Raw, (0, 0), &[], 0, 0, 0);
        };
        let (a, b) = (*a, *b);
        let mut i = at + 1;
        self.seg_args(els, &mut i, a, b)
    }

    fn seg_args(&mut self, els: &[El<'_>], i: &mut usize, a: u32, b: u32) -> Id {
        let mut flags = 0;
        let mut j = *i;
        if matches!(els.get(j), Some(El::T(Kind::Punct(b':'), ..)))
            && matches!(els.get(j + 1), Some(El::T(Kind::Punct(b':'), ..)))
        {
            j += 2;
            flags |= GLOBAL;
        }
        match els.get(j) {
            Some(El::N(g)) if g.kind() == NodeKind::Generics => {
                let g = *g;
                *i = j + 1;
                let kids = self.generic_args(g);
                self.push(K::Seg, (a, g.hi()), &kids, a, b, flags | ANGLE)
            }
            Some(El::T(Kind::Punct(b'('), ..)) => {
                j += 1;
                let mut kids = Kids::of(&[NONE]);
                let mut end = b;
                // `(..)` has no types.
                if let (
                    Some(El::T(Kind::Punct(b'.'), lo, _)),
                    Some(El::T(Kind::Punct(b'.'), ..)),
                    Some(El::T(Kind::Punct(b')'), ..)),
                ) = (els.get(j), els.get(j + 1), els.get(j + 2))
                {
                    let id = self.push(K::Raw, (*lo, *lo + 2), &[], 0, 0, 0);
                    kids.push(id);
                    j += 2;
                }
                self.inputs(els, &mut j, &mut kids);
                if let Some(El::T(_, _, hi)) = els.get(j.wrapping_sub(1)) {
                    end = *hi;
                }
                if matches!(els.get(j), Some(El::T(Kind::Punct(b'-'), ..)))
                    && let Some(El::N(t)) = els.get(j + 2)
                {
                    end = t.hi();
                    kids[0] = self.ty(*t);
                    j += 3;
                }
                *i = j;
                self.push(K::Seg, (a, end), &kids, a, b, flags | PAREN)
            }
            _ => self.push(K::Seg, (a, b), &[], a, b, 0),
        }
    }

    /// The constant argument at `i`, which starts at `lo`, and its end.
    fn const_arg(&mut self, els: &[El<'_>], i: &mut usize, lo: u32) -> (Id, u32) {
        let (value, hi) = if let Some(El::N(b)) = els.get(*i + 1)
            && b.kind() == NodeKind::Block
        {
            // `const { .. }`
            *i += 2;
            (self.block(*b, lo, 0, CONST), b.hi())
        } else {
            // A literal, `-` and a literal, or a token of a construct without a rule.
            let mut hi = lo;
            while let Some(El::T(k, _, end)) = els.get(*i)
                && !matches!(k, Kind::Punct(b',' | b'>'))
            {
                hi = *end;
                *i += 1;
            }
            (self.push(K::Lit, (lo, hi), &[], 0, 0, 0), hi)
        };
        (self.push(K::ConstArg, (lo, hi), &[value], 0, 0, 0), hi)
    }

    fn generic_args(&mut self, g: N<'_>) -> Kids {
        let els = self.els(g);
        let mut kids = Kids::new();
        let mut i = 1;
        while let Some(e) = els.get(i) {
            match e {
                El::T(Kind::Punct(b'>' | b','), ..) => i += 1,
                El::T(Kind::Lifetime | Kind::RawLifetime, lo, hi) => {
                    let id = self.push(K::Lifetime, (*lo, *hi), &[], 0, 0, 0);
                    kids.push(id);
                    i += 1;
                }
                El::T(_, lo, _) => {
                    let (id, _) = self.const_arg(&els, &mut i, *lo);
                    kids.push(id);
                }
                El::N(n) if n.kind() == NodeKind::Type => {
                    let lo = n.lo();
                    let first = self.ty(*n);
                    i += 1;
                    match els.get(i) {
                        Some(El::T(Kind::Punct(b'='), ..)) => {
                            i += 1;
                            let (value, hi) = match els.get(i) {
                                Some(El::N(t)) => {
                                    i += 1;
                                    let value = if t.kind() == NodeKind::Type {
                                        self.ty(*t)
                                    } else {
                                        let x = self.expr(*t);
                                        self.push(K::ConstArg, t.span(), &[x], 0, 0, 0)
                                    };
                                    (value, t.hi())
                                }
                                Some(El::T(_, lo, _)) => self.const_arg(&els, &mut i, *lo),
                                None => (NONE, lo),
                            };
                            let id = self.push(K::BindEq, (lo, hi), &[first, value], 0, 0, 0);
                            kids.push(id);
                        }
                        Some(El::T(Kind::Punct(b':'), _, end)) => {
                            i += 1;
                            let mut all = Kids::of(&[first]);
                            let hi = self.bounds(&els, &mut i, &mut all).unwrap_or(*end);
                            let id = self.push(K::BindBound, (lo, hi), &all, 0, 0, 0);
                            kids.push(id);
                        }
                        _ => kids.push(first),
                    }
                }
                El::N(n) if n.kind() == NodeKind::LifetimeParameter => {
                    let (lo, hi) = n.span();
                    kids.push(self.push(K::Lifetime, (lo, hi), &[], 0, 0, 0));
                    i += 1;
                }
                El::N(n) => {
                    let (lo, hi) = n.span();
                    let x = self.expr(*n);
                    let id = self.push(K::ConstArg, (lo, hi), &[x], 0, 0, 0);
                    kids.push(id);
                    i += 1;
                }
            }
        }
        kids
    }

    /// Bounds joined by `+`. Returns the end of the last bound.
    fn bounds(&mut self, els: &[El<'_>], i: &mut usize, out: &mut Kids) -> Option<u32> {
        let mut end = None;
        loop {
            match els.get(*i) {
                Some(El::T(Kind::Lifetime | Kind::RawLifetime, lo, hi)) => {
                    let id = self.push(K::Lifetime, (*lo, *hi), &[], 0, 0, 0);
                    out.push(id);
                    end = Some(*hi);
                    *i += 1;
                }
                Some(El::T(Kind::Punct(b'+'), ..)) => *i += 1,
                Some(El::T(k, lo, _)) if Self::bound_start(*k, self.src, *lo) => {
                    let (id, hi) = self.bound(els, i, *lo);
                    out.push(id);
                    end = Some(hi);
                }
                Some(El::N(p)) if p.kind() == NodeKind::Path => {
                    let lo = p.lo();
                    let (id, hi) = self.bound(els, i, lo);
                    out.push(id);
                    end = Some(hi);
                }
                _ => return end,
            }
        }
    }

    fn bound_start(kind: Kind, src: &[u8], lo: u32) -> bool {
        let rest = &src[lo as usize..];
        match kind {
            Kind::Punct(b'?' | b'~' | b'(' | b'!' | b'[') => true,
            _ => {
                rest.starts_with(b"for")
                    || rest.starts_with(b"const")
                    || rest.starts_with(b"async")
                    || rest.starts_with(b"use")
            }
        }
    }

    fn bound(&mut self, els: &[El<'_>], i: &mut usize, lo: u32) -> (Id, u32) {
        let mut flags = 0;
        let mut kids = Kids::of(&[NONE]);
        let mut hi = lo;
        let mut modifiers = (0, 0);
        while let Some(e) = els.get(*i) {
            match e {
                El::T(Kind::Punct(b'('), ..) if flags & PAREN == 0 => flags |= PAREN,
                El::T(Kind::Punct(b')'), _, end) if flags & PAREN != 0 => {
                    hi = *end;
                    *i += 1;
                    break;
                }
                El::T(_, a, b) => match self.text(*a, *b) {
                    b"for" => {}
                    b"use" => {
                        if let Some(El::N(g)) = els.get(*i + 1) {
                            hi = g.hi();
                            *i += 2;
                            // Rustc rejects a modifier of a capture.
                            if modifiers.0 != modifiers.1 {
                                return (self.push(K::Raw, (lo, hi), &[], 0, 0, 0), hi);
                            }
                            let args = self.generic_args(*g);
                            let id = self.push(K::BoundUse, (lo, hi), &args, 0, 0, 0);
                            return (id, hi);
                        }
                    }
                    b"?" | b"~" | b"!" | b"[" | b"]" | b"const" | b"async" => {
                        if modifiers.0 == modifiers.1 {
                            modifiers = (*a, *b);
                        } else {
                            modifiers.1 = *b;
                        }
                    }
                    // Rustc rejects a modifier of a lifetime. The bound keeps its source.
                    _ => {
                        *i += 1;
                        return (self.push(K::Raw, (lo, *b), &[], 0, 0, 0), *b);
                    }
                },
                El::N(g) if g.kind() == NodeKind::Generics => kids.extend_from_slice(&self.binder_params(*g)),
                El::N(p) if p.kind() == NodeKind::Path => {
                    kids[0] = self.path(*p);
                    hi = p.hi();
                    if flags & PAREN == 0 {
                        *i += 1;
                        break;
                    }
                }
                El::N(_) => break,
            }
            *i += 1;
        }
        let id = self.push(K::Bound, (lo, hi), &kids, modifiers.0, modifiers.1, flags);
        (id, hi)
    }

    /// A path that is one name.
    fn name(&mut self, lo: u32, hi: u32) -> Id {
        let seg = self.push(K::Seg, (lo, hi), &[], lo, hi, 0);
        self.push(K::Path, (lo, hi), &[seg], NONE, 0, 0)
    }

    /// Lower one path.
    fn path(&mut self, n: N<'_>) -> Id {
        let (lo, hi) = n.span();
        let els = self.els(n);
        // Most paths are one name.
        if let [El::T(_, a, b)] = els[..] {
            return self.name(a, b);
        }
        let mut segs = Kids::new();
        let mut flags = 0;
        let mut qself = NONE;
        let mut inside = 0;
        let mut i = 0;
        if matches!(els.first(), Some(El::T(Kind::Punct(b'<'), ..))) {
            let Some(El::N(t)) = els.get(1) else { return self.raw(n) };
            qself = self.ty(*t);
            i = 2;
            if let Some(El::T(Kind::Keyword, ..)) = els.get(i) {
                let Some(El::N(p)) = els.get(i + 1) else {
                    return self.raw(n);
                };
                let p = self.path(*p);
                segs.extend_from_slice(self.kids(p));
                flags |= self.get(p).flags & GLOBAL;
                inside = pos(segs.len());
                i += 2;
            }
            // `>`, `:`, `:`
            i += 3;
        } else if matches!(els.first(), Some(El::T(Kind::Punct(b':'), ..))) {
            flags |= GLOBAL;
            i = 2;
        }
        while let Some(e) = els.get(i) {
            match e {
                El::T(Kind::Punct(b':'), ..) => i += 1,
                // `$name` outside a macro definition is no Rust, but the parser accepts it.
                El::T(Kind::Punct(b'$'), ..) => return self.raw(n),
                El::T(_, a, b) => {
                    let (a, b) = (*a, *b);
                    i += 1;
                    let seg = self.seg_args(&els, &mut i, a, b);
                    segs.push(seg);
                }
                El::N(_) => return self.raw(n),
            }
        }
        self.push(K::Path, (lo, hi), &segs, qself, inside, flags)
    }

    fn aggregate(&mut self, n: N<'_>) -> Id {
        let (lo, hi) = n.span();
        let els = self.els(n);
        match els.first() {
            Some(El::T(Kind::Punct(b'('), ..)) => {
                let mut kids = Kids::new();
                let mut i = 1;
                self.list(&els, &mut i, b')', &mut kids);
                let comma = els[..i].iter().any(|e| matches!(e, El::T(Kind::Punct(b','), ..)));
                let kind = if kids.len() == 1 && !comma { K::Paren } else { K::Tup };
                self.push(kind, (lo, hi), &kids, 0, 0, 0)
            }
            Some(El::T(Kind::Punct(b'['), ..)) => {
                let mut kids = Kids::new();
                let mut i = 1;
                while let Some(e) = els.get(i) {
                    match e {
                        El::T(Kind::Punct(b']'), ..) => break,
                        El::T(Kind::Punct(b','), ..) => i += 1,
                        El::T(Kind::Punct(b';'), ..) => {
                            i += 1;
                            let len = self.unit(&els, &mut i);
                            kids.push(len);
                            return self.push(K::Repeat, (lo, hi), &kids, 0, 0, 0);
                        }
                        _ => {
                            let id = self.unit(&els, &mut i);
                            kids.push(id);
                        }
                    }
                }
                self.push(K::Array, (lo, hi), &kids, 0, 0, 0)
            }
            Some(El::N(p)) if p.kind() == NodeKind::Path => {
                let path = self.path(*p);
                let Some(El::T(Kind::Punct(b'{'), brace, _)) = els.get(1) else {
                    return self.raw(n);
                };
                let mut kids = Kids::of(&[path]);
                let mut i = 2;
                while let Some(e) = els.get(i) {
                    match e {
                        El::T(Kind::Punct(b'}'), ..) => break,
                        // The text has no `}` yet.
                        El::N(e) if e.kind() == NodeKind::Error => break,
                        El::T(Kind::Punct(b','), ..) => i += 1,
                        El::T(Kind::Punct(b'.'), dots, _) => {
                            let dots = *dots;
                            i += 2;
                            let id = if matches!(els.get(i), Some(El::T(Kind::Punct(b'}'), ..))) {
                                self.push(K::FieldRest, (dots, dots + 2), &[], 0, 0, 0)
                            } else {
                                let base = self.unit(&els, &mut i);
                                let end = self.get(base).hi;
                                self.push(K::FieldBase, (dots, end), &[base], 0, 0, 0)
                            };
                            kids.push(id);
                        }
                        _ => {
                            let found = attrs_at(&els, &mut i);
                            // Rustc rejects an attribute in front of `..`.
                            let (a, b) = match els.get(i) {
                                Some(El::T(kind, a, b)) if *kind != Kind::Punct(b'.') => (*a, *b),
                                _ => return self.raw(n),
                            };
                            i += 1;
                            let id = if matches!(els.get(i), Some(El::T(Kind::Punct(b':'), ..))) {
                                i += 1;
                                let x = self.unit(&els, &mut i);
                                let end = self.get(x).hi;
                                self.push(K::FieldInit, (a, end), &[x], a, b, 0)
                            } else {
                                self.push(K::FieldInit, (a, b), &[NONE], a, b, 0)
                            };
                            self.set_attrs(id, &found, false);
                            kids.push(id);
                        }
                    }
                }
                self.push(K::Struct, (lo, hi), &kids, *brace, 0, 0)
            }
            _ => self.raw(n),
        }
    }

    /// An expression that starts with a keyword, a closure or a macro call.
    fn keyword(&mut self, n: N<'_>) -> Id {
        let (lo, hi) = n.span();
        let els = self.els(n);
        match els.first() {
            Some(El::N(_)) if matches!(els.get(2), Some(El::T(Kind::Keyword, a, b)) if self.text(*a, *b) == b"match") =>
            {
                let subject = self.unit(&els, &mut 0);
                self.match_arms(n, &els, 3, subject, POSTFIX)
            }
            Some(El::N(p)) if p.kind() == NodeKind::Path => {
                if let Some(El::N(group)) = els.get(2)
                    && group.kind() == NodeKind::TokenTree
                {
                    return self.mac(lo, hi, p.hi(), *group);
                }
                self.raw(n)
            }
            Some(El::T(_, a, b)) => {
                let word = self.text(*a, *b);
                match word {
                    b"_" => self.push(K::Underscore, (lo, hi), &[], 0, 0, 0),
                    b"if" => self.if_list(n, els),
                    b"while" => {
                        let mut i = 1;
                        let cond = self.unit(&els, &mut i);
                        let body = self.unit(&els, &mut i);
                        self.push(K::While, (lo, hi), &[cond, body], 0, 0, 0)
                    }
                    b"loop" => {
                        let body = self.unit(&els, &mut 1);
                        self.push(K::Loop, (lo, hi), &[body], 0, 0, 0)
                    }
                    b"for" if !matches!(els.get(1), Some(El::N(g)) if g.kind() == NodeKind::Generics) => {
                        let mut i = 1;
                        let mut flags = 0;
                        if matches!(els.get(i), Some(El::T(..))) {
                            flags = EXTERN;
                            i += 1;
                        }
                        let pat = self.pats(&els, &mut i);
                        if !matches!(els.get(i), Some(El::T(_, a, b)) if self.text(*a, *b) == b"in") {
                            // `for a if b in c`: a pattern with a guard has no rule.
                            return self.raw(n);
                        }
                        i += 1;
                        let iter = self.unit(&els, &mut i);
                        let body = self.unit(&els, &mut i);
                        self.push(K::For, (lo, hi), &[pat, iter, body], 0, 0, flags)
                    }
                    b"match" => self.match_(n, &els),
                    b"k#format_args" | b"k#format_args_nl" => {
                        let (end, mut kids) = (*b, Kids::new());
                        for (i, e) in els.iter().enumerate() {
                            let El::N(x) = e else { continue };
                            let parts = self.els(*x);
                            kids.push(match &parts[..] {
                                [El::T(_, a, b), _, ..] if x.kind() == NodeKind::Field => {
                                    let value = self.unit(&parts, &mut 2);
                                    self.push(K::FieldInit, x.span(), &[value], *a, *b, 0)
                                }
                                _ => self.unit(&els, &mut { i }),
                            });
                        }
                        self.push(K::Mac, (lo, hi), &kids, end, end, PARSED)
                    }
                    b"return" | b"yield" | b"become" => {
                        let x = if els.len() > 1 { self.unit(&els, &mut 1) } else { NONE };
                        let kind = match word {
                            b"return" => K::Ret,
                            b"yield" => K::Yield,
                            _ => K::Become,
                        };
                        self.push(kind, (lo, hi), &[x], 0, 0, 0)
                    }
                    b"break" | b"continue" => {
                        let mut i = 1;
                        let mut label = (0, 0);
                        if let Some(El::T(Kind::Lifetime | Kind::RawLifetime, a, b)) = els.get(1)
                            && !matches!(els.get(2), Some(El::T(Kind::Punct(b':'), ..)))
                        {
                            label = (*a, *b);
                            i = 2;
                        }
                        if word == b"continue" {
                            return self.push(K::Continue, (lo, hi), &[], label.0, label.1, 0);
                        }
                        let x = if i < els.len() { self.unit(&els, &mut i) } else { NONE };
                        self.push(K::Break, (lo, hi), &[x], label.0, label.1, 0)
                    }
                    _ => self.prefixed(n, &els),
                }
            }
            _ => self.raw(n),
        }
    }

    /// An `if` and each `else if` behind it.
    fn if_list<'t>(&mut self, mut n: N<'t>, mut els: Els<'t>) -> Id {
        let mut list = Vec::new();
        let mut other = loop {
            let mut i = 1;
            let cond = self.unit(&els, &mut i);
            let then = self.unit(&els, &mut i);
            list.push((n.span(), cond, then));
            i += 1;
            match els.get(i) {
                Some(El::N(next)) if next.kind() == NodeKind::Expression => {
                    n = *next;
                    els = self.els(n);
                }
                Some(_) => break self.unit(&els, &mut i),
                None => break NONE,
            }
        };
        while let Some((span, cond, then)) = list.pop() {
            other = self.push(K::If, span, &[cond, then, other], 0, 0, 0);
        }
        other
    }

    /// A block with keywords in front, or a closure.
    fn prefixed(&mut self, n: N<'_>, els: &[El<'_>]) -> Id {
        let (lo, hi) = n.span();
        let mut flags = 0;
        let mut i = 0;
        let mut binder: Option<Kids> = None;
        while let Some(e) = els.get(i) {
            match e {
                El::T(Kind::Punct(b'|'), open, _) => {
                    let open = *open;
                    i += 1;
                    let mut params = Kids::new();
                    let mut close = open;
                    while let Some(e) = els.get(i) {
                        match e {
                            El::T(Kind::Punct(b'|'), _, end) => {
                                close = *end;
                                i += 1;
                                break;
                            }
                            El::N(p) => {
                                let p = self.param(*p);
                                params.push(p);
                                i += 1;
                            }
                            El::T(..) => i += 1,
                        }
                    }
                    let mut ret = NONE;
                    if matches!(els.get(i), Some(El::T(Kind::Punct(b'-'), ..)))
                        && let Some(El::N(t)) = els.get(i + 2)
                        && t.kind() == NodeKind::Type
                    {
                        ret = self.ty(*t);
                        i += 3;
                    }
                    let body = self.unit(els, &mut i);
                    let mut kids = Kids::of(&[body, ret]);
                    kids.extend_from_slice(&params);
                    let Some(binder) = binder else {
                        return self.push(K::Closure, (lo, hi), &kids, open, close, flags);
                    };
                    kids.extend_from_slice(&binder);
                    let id = self.push(K::Closure, (lo, hi), &kids, open, close, flags | GLOBAL);
                    self.binders(id, pos(binder.len()));
                    return id;
                }
                El::T(_, a, b) => match self.text(*a, *b) {
                    b"unsafe" => flags |= UNSAFE,
                    b"const" => flags |= CONST,
                    b"async" => flags |= ASYNC,
                    b"move" => flags |= MOVE,
                    b"gen" => flags |= GEN,
                    b"try" => flags |= TRY,
                    b"static" => flags |= STATIC,
                    b"use" => flags |= USE,
                    b"for" => {}
                    b"bikeshed" if flags == TRY => {
                        let (Some(El::N(t)), Some(El::N(b))) = (els.get(i + 1), els.get(i + 2)) else {
                            return self.raw(n);
                        };
                        let kids = [self.ty(*t), self.block(*b, b.lo(), 0, 0)];
                        return self.push(K::TryAs, (lo, hi), &kids, 0, 0, 0);
                    }
                    _ => return self.raw(n),
                },
                El::N(g) if g.kind() == NodeKind::Generics => binder = Some(self.binder_params(*g)),
                // `const`, `unsafe` and `try` stand alone in front of a block.
                El::N(b)
                    if b.kind() == NodeKind::Block
                        && i + 1 == els.len()
                        && binder.is_none()
                        && (flags & (CONST | UNSAFE | TRY) == 0 || flags.is_power_of_two()) =>
                {
                    return self.block(*b, lo, 0, flags);
                }
                El::N(_) => return self.raw(n),
            }
            i += 1;
        }
        self.raw(n)
    }

    fn param(&mut self, n: N<'_>) -> Id {
        let (mut lo, hi) = n.span();
        let els = self.els(n);
        let mut i = 0;
        let found = attrs_at(&els, &mut i);
        let pat = self.pats(&els, &mut i);
        if pat != NONE {
            lo = self.get(pat).lo;
        }
        let ty = match (els.get(i), els.get(i + 1)) {
            (Some(El::T(Kind::Punct(b':'), ..)), Some(El::N(t))) => self.ty(*t),
            _ => NONE,
        };
        let id = self.push(K::Param, (lo, hi), &[pat, ty], 0, 0, 0);
        self.set_attrs(id, &found, false);
        id
    }

    fn match_(&mut self, n: N<'_>, els: &[El<'_>]) -> Id {
        let mut i = 1;
        let subject = self.unit(els, &mut i);
        self.match_arms(n, els, i, subject, 0)
    }

    /// The braces of a `match` at `i`. A person can write its head first.
    fn match_arms(&mut self, n: N<'_>, els: &[El<'_>], mut i: usize, subject: Id, flags: u16) -> Id {
        let (lo, hi) = n.span();
        let brace = match els.get(i) {
            Some(El::T(Kind::Punct(b'{'), brace, _)) => *brace,
            Some(El::N(e)) if e.kind() == NodeKind::Error => hi,
            _ => return self.raw(n),
        };
        i += 1;
        let mut inner = Vec::new();
        while let Some(El::N(a)) = els.get(i)
            && a.kind() == NodeKind::Attribute
            && matches!(a.parts().nth(1), Some(El::T(Kind::Punct(b'!'), ..)))
        {
            inner.push(*a);
            i += 1;
        }
        let mut kids = Kids::of(&[subject]);
        while i < els.len() {
            if matches!(els.get(i), Some(El::T(Kind::Punct(b'}'), ..))) {
                break;
            }
            let found = attrs_at(els, &mut i);
            // A leading pipe is a part of the arm, but not of its pattern.
            let start = els.get(i).map_or(lo, El::lo);
            let pat = self.pats(els, &mut i);
            if pat == NONE {
                return self.raw(n);
            }
            let mut guard = NONE;
            if let Some(El::T(Kind::Keyword, ..)) = els.get(i) {
                i += 1;
                guard = self.unit(els, &mut i);
            }
            let Some(El::T(Kind::Punct(b'='), arrow, _)) = els.get(i) else {
                kids.push(self.push(K::Arm, (start, hi), &[pat, guard, NONE], hi, 0, 0));
                return self.push(K::Raw, (lo, hi), &kids, 0, 0, 0);
            };
            i += 2;
            let body = self.unit(els, &mut i);
            let mut comma = 0;
            if let Some(El::T(Kind::Punct(b','), at, _)) = els.get(i) {
                comma = *at;
                i += 1;
            }
            let id = self.push(
                K::Arm,
                (start, self.get(body).hi),
                &[pat, guard, body],
                *arrow,
                comma,
                0,
            );
            self.set_attrs(id, &found, false);
            kids.push(id);
        }
        let id = self.push(K::Match, (lo, hi), &kids, brace, 0, flags);
        self.set_attrs(id, &inner, true);
        id
    }

    /// Lower a block. `lo` is the start of its first keyword.
    fn block(&mut self, n: N<'_>, lo: u32, label: u32, flags: u16) -> Id {
        let hi = n.hi();
        let mut kids = Kids::new();
        let mut inner = Vec::new();
        let mut brace = lo;
        for c in n.children() {
            match c {
                El::N(c) if c.kind() == NodeKind::Statement => {
                    let id = self.stmt(c);
                    kids.push(id);
                }
                El::N(c) if c.kind() == NodeKind::Attribute => {
                    inner.push(c);
                }
                El::N(c) => {
                    let id = self.item(c);
                    kids.push(id);
                }
                El::T(Kind::Punct(b'{'), start, _) => brace = start,
                El::T(..) => {}
            }
        }
        let id = self.push(K::Block, (lo, hi), &kids, brace, label, flags);
        self.set_attrs(id, &inner, true);
        id
    }

    fn stmt(&mut self, n: N<'_>) -> Id {
        let (mut lo, hi) = n.span();
        let els = self.els(n);
        let mut i = 0;
        let found = attrs_at(&els, &mut i);
        let is_super = matches!(els.get(i), Some(El::T(Kind::Keyword, a, b)) if self.text(*a, *b) == b"super")
            && matches!(els.get(i + 1), Some(El::T(Kind::Keyword, a, b)) if self.text(*a, *b) == b"let");
        match els.get(i + usize::from(is_super)) {
            Some(El::T(Kind::Punct(b';'), ..)) => self.push(K::StEmpty, (lo, hi), &[], 0, 0, 0),
            Some(El::T(Kind::Keyword, a, b)) if self.text(*a, *b) == b"let" => {
                lo = els[i].lo();
                i += 1 + usize::from(is_super);
                let pat = self.pats(&els, &mut i);
                let mut kids = [pat, NONE, NONE, NONE];
                let mut eq = 0;
                if let (Some(El::T(Kind::Punct(b':'), ..)), Some(El::N(t))) = (els.get(i), els.get(i + 1)) {
                    kids[1] = self.ty(*t);
                    i += 2;
                }
                if let Some(El::T(Kind::Punct(b'='), at, _)) = els.get(i) {
                    eq = *at;
                    i += 1;
                    kids[2] = self.unit(&els, &mut i);
                    if let (Some(El::T(Kind::Keyword, ..)), Some(El::N(b))) = (els.get(i), els.get(i + 1)) {
                        let at = b.lo();
                        kids[3] = self.block(*b, at, 0, 0);
                    }
                }
                let id = self.push(K::StLet, (lo, hi), &kids, eq, u32::from(is_super), SEMI);
                self.set_attrs(id, &found, false);
                id
            }
            Some(_) => {
                let x = self.unit(&els, &mut i);
                let semi = matches!(els.get(i), Some(El::T(Kind::Punct(b';'), ..)));
                let node = self.get(x);
                let braces = node.kind == K::Mac && self.src[node.hi as usize - 1] == b'}';
                let kind = if node.kind == K::Mac && (semi || braces) {
                    K::StMac
                } else {
                    K::StExpr
                };
                let id = self.push(kind, (node.lo, hi), &[x], 0, 0, if semi { SEMI } else { 0 });
                if kind == K::StMac {
                    self.set_attrs(id, &found, false);
                } else {
                    self.set_attrs(x, &found, false);
                }
                id
            }
            None => self.raw(n),
        }
    }

    /// One pattern, or alternatives that the tree keeps as siblings. `NONE` when there is no pattern.
    fn pats(&mut self, els: &[El<'_>], i: &mut usize) -> Id {
        let mut all = Kids::new();
        let (mut lo, mut hi) = (0, 0);
        while let Some(El::N(p)) = els.get(*i)
            && p.kind() == NodeKind::Pattern
        {
            if all.is_empty() {
                lo = p.lo();
            }
            hi = p.hi();
            let p = self.pat(*p);
            if self.get(p).kind == K::PatOr {
                all.extend_from_slice(self.kids(p));
            } else {
                all.push(p);
            }
            *i += 1;
        }
        match all[..] {
            [] => NONE,
            [one] => one,
            _ => self.push(K::PatOr, (lo, hi), &all, 0, 0, 0),
        }
    }

    /// Lower one pattern.
    fn pat(&mut self, n: N<'_>) -> Id {
        let (lo, hi) = n.span();
        let els = self.els(n);
        let mut i = 0;
        // `| A` and `A | B`.
        if matches!(els.first(), Some(El::T(Kind::Punct(b'|'), ..)))
            || els.len() > 1
                && matches!(els.first(), Some(El::N(p)) if p.kind() == NodeKind::Pattern)
                && matches!(els.get(1), Some(El::T(Kind::Punct(b'|'), ..)))
            || els.len() > 1
                && matches!(els.first(), Some(El::N(p)) if p.kind() == NodeKind::Pattern)
                && matches!(els.get(1), Some(El::N(p)) if p.kind() == NodeKind::Pattern)
        {
            let mut all = Kids::new();
            for e in els.iter() {
                if let El::N(p) = e {
                    let p = self.pat(*p);
                    if self.get(p).kind == K::PatOr {
                        all.extend_from_slice(self.kids(p));
                    } else {
                        all.push(p);
                    }
                }
            }
            return match all[..] {
                [one] => one,
                _ => self.push(K::PatOr, (lo, hi), &all, 0, 0, 0),
            };
        }
        match els.first() {
            Some(El::N(p)) if p.kind() == NodeKind::Pattern && els.len() == 1 => self.pat(*p),
            Some(El::N(p)) if p.kind() == NodeKind::Path => match els.get(1) {
                None => {
                    let path = self.path(*p);
                    let one = self.kids(path).len() == 1
                        && self.get(path).a == NONE
                        && self.get(path).flags & GLOBAL == 0
                        && self.get(self.kid(path, 0)).flags & (ANGLE | PAREN) == 0;
                    if one {
                        return self.push(K::PatIdent, (lo, hi), &[NONE], lo, hi, 0);
                    }
                    self.push(K::PatPath, (lo, hi), &[path], 0, 0, 0)
                }
                Some(El::T(Kind::Punct(b'@'), ..)) => {
                    let name = p.range();
                    i = 2;
                    let sub = self.pats(&els, &mut i);
                    self.push(K::PatIdent, (lo, hi), &[sub], pos(name.start), pos(name.end), 0)
                }
                Some(El::T(Kind::Punct(b'('), open, _)) => {
                    let path = self.path(*p);
                    let mut kids = Kids::of(&[path]);
                    if !self.pat_list(&els[2..], &mut kids) {
                        return self.raw(n);
                    }
                    self.push(K::PatTupStruct, (lo, hi), &kids, *open, hi, 0)
                }
                Some(El::T(Kind::Punct(b'{'), open, _)) => {
                    let path = self.path(*p);
                    let mut kids = Kids::of(&[path]);
                    let mut flags = 0;
                    for e in &els[2..] {
                        if let El::N(f) = e {
                            if f.text().starts_with(b"..") {
                                flags = REST;
                            } else if f.kind() == NodeKind::PatternField {
                                let f = self.pat_field(*f);
                                if self.get(f).kind == K::Raw {
                                    return self.raw(n);
                                }
                                kids.push(f);
                            } else {
                                return self.raw(n);
                            }
                        }
                    }
                    self.push(K::PatStruct, (lo, hi), &kids, *open, 0, flags)
                }
                Some(El::T(Kind::Punct(b'!'), ..)) => {
                    if let Some(El::N(group)) = els.get(2)
                        && group.kind() == NodeKind::TokenTree
                    {
                        return self.mac(lo, hi, p.hi(), *group);
                    }
                    self.raw(n)
                }
                Some(El::T(Kind::Punct(b'.'), ..)) => self.pat_range(n, &els),
                _ => self.raw(n),
            },
            Some(El::N(l)) if l.kind() == NodeKind::Literal => {
                if els.len() == 1 {
                    let x = self.expr(*l);
                    return self.push(K::PatExpr, (lo, hi), &[x], 0, 0, 0);
                }
                self.pat_range(n, &els)
            }
            Some(El::T(Kind::Punct(b'-'), minus, end)) => {
                if els.len() == 2
                    && let Some(El::N(l)) = els.get(1)
                {
                    let x = self.expr(*l);
                    let x = self.push(K::Unary, (lo, hi), &[x], *minus, *end, 0);
                    return self.push(K::PatExpr, (lo, hi), &[x], 0, 0, 0);
                }
                self.pat_range(n, &els)
            }
            Some(El::T(Kind::Punct(b'.'), ..)) => {
                if els.len() == 2 {
                    return self.push(K::PatRest, (lo, hi), &[], 0, 0, 0);
                }
                self.pat_range(n, &els)
            }
            Some(El::T(Kind::Punct(b'('), ..)) => {
                let mut kids = Kids::new();
                if !self.pat_list(&els[1..], &mut kids) {
                    return self.raw(n);
                }
                let comma = els.iter().any(|e| matches!(e, El::T(Kind::Punct(b','), ..)));
                let rest = kids.len() == 1 && self.get(kids[0]).kind == K::PatRest;
                let kind = if kids.len() == 1 && !comma && !rest {
                    K::PatParen
                } else {
                    K::PatTup
                };
                self.push(kind, (lo, hi), &kids, 0, 0, 0)
            }
            Some(El::T(Kind::Punct(b'['), ..)) => {
                let mut kids = Kids::new();
                if !self.pat_list(&els[1..], &mut kids) {
                    return self.raw(n);
                }
                self.push(K::PatSlice, (lo, hi), &kids, 0, 0, 0)
            }
            Some(El::T(Kind::Punct(b'&'), ..)) => {
                i = 1;
                let mut flags = 0;
                while let Some(El::T(_, a, b)) = els.get(i) {
                    match self.text(*a, *b) {
                        b"mut" => flags |= MUT,
                        b"pin" => flags |= PIN,
                        b"const" if flags & PIN != 0 => {}
                        _ => return self.raw(n),
                    }
                    i += 1;
                }
                let inner = self.pats(&els, &mut i);
                if inner == NONE || i != els.len() {
                    return self.raw(n);
                }
                self.push(K::PatRef, (lo, hi), &[inner], 0, 0, flags)
            }
            Some(El::T(_, a, b)) => match self.text(*a, *b) {
                b"_" if els.len() == 1 => self.push(K::PatWild, (lo, hi), &[], 0, 0, 0),
                b"const" => {
                    if let Some(El::N(block)) = els.get(1) {
                        let x = self.block(*block, lo, 0, CONST);
                        return self.push(K::PatExpr, (lo, hi), &[x], 0, 0, 0);
                    }
                    self.raw(n)
                }
                _ => {
                    // `ref mut name @ sub`, `mut name`.
                    let mut flags = 0;
                    let mut name = (0, 0);
                    while let Some(El::T(k, a, b)) = els.get(i) {
                        match (self.text(*a, *b), k) {
                            (b"ref", _) => flags |= REF,
                            (b"mut", _) => flags |= if flags & REF == 0 { MOVE } else { MUT },
                            (b"pin", _) if matches!(els.get(i + 1), Some(El::T(Kind::Keyword, ..))) => flags |= PIN,
                            (b"const", _) if flags & PIN != 0 => {}
                            (_, Kind::Punct(b'@')) => {
                                i += 1;
                                break;
                            }
                            (_, Kind::Ident | Kind::RawIdent | Kind::Keyword) if name == (0, 0) => name = (*a, *b),
                            _ => return self.raw(n),
                        }
                        i += 1;
                    }
                    let sub = if i < els.len() { self.pats(&els, &mut i) } else { NONE };
                    if name == (0, 0) || i != els.len() {
                        return self.raw(n);
                    }
                    self.push(K::PatIdent, (lo, hi), &[sub], name.0, name.1, flags)
                }
            },
            _ => self.raw(n),
        }
    }

    /// The patterns in front of a closing delimiter. An element with a guard, `(a if b)`, has no rule.
    fn pat_list(&mut self, els: &[El<'_>], out: &mut Kids) -> bool {
        let mut i = 0;
        while let Some(e) = els.get(i) {
            match e {
                El::T(Kind::Punct(b')' | b']'), ..) => return true,
                El::T(Kind::Punct(b','), ..) => i += 1,
                El::N(p) if p.kind() == NodeKind::Pattern => {
                    let id = self.pats(els, &mut i);
                    out.push(id);
                }
                _ => return false,
            }
        }
        true
    }

    fn pat_field(&mut self, n: N<'_>) -> Id {
        let (mut lo, hi) = n.span();
        let els = self.els(n);
        let mut found = Vec::new();
        let mut flags = 0;
        let mut name = (0, 0);
        let mut i = 0;
        let mut sub = NONE;
        let mut first = true;
        while let Some(e) = els.get(i) {
            match e {
                El::N(a) if a.kind() == NodeKind::Attribute => {
                    found.push(*a);
                }
                El::T(Kind::Punct(b':'), ..) => {
                    i += 1;
                    sub = self.pats(&els, &mut i);
                    break;
                }
                // Rustc rejects an attribute in front of `..`.
                El::T(Kind::Punct(b'.'), ..) => return self.raw(n),
                El::T(_, a, b) => {
                    if first {
                        lo = *a;
                        first = false;
                    }
                    match self.text(*a, *b) {
                        b"ref" => flags |= REF,
                        b"mut" => flags |= if flags & REF == 0 { MOVE } else { MUT },
                        _ => name = (*a, *b),
                    }
                }
                El::N(_) => return self.raw(n),
            }
            i += 1;
        }
        let id = self.push(K::PatField, (lo, hi), &[sub], name.0, name.1, flags);
        self.set_attrs(id, &found, false);
        id
    }

    fn pat_range(&mut self, n: N<'_>, els: &[El<'_>]) -> Id {
        let (lo, hi) = n.span();
        let mut sides = [NONE, NONE];
        let mut side = 0;
        let mut op = (0, 0);
        let mut minus = None;
        let mut i = 0;
        while let Some(e) = els.get(i) {
            match e {
                El::T(Kind::Punct(b'.' | b'='), a, b) => {
                    if side == 0 {
                        op.0 = *a;
                        side = 1;
                    }
                    op.1 = *b;
                }
                El::T(Kind::Punct(b'-'), a, b) => minus = Some((*a, *b)),
                El::N(x) if matches!(x.kind(), NodeKind::Literal | NodeKind::Path) => {
                    let x = self.expr(*x);
                    sides[side] = match minus.take() {
                        Some((a, b)) => {
                            let end = self.get(x).hi;
                            self.push(K::Unary, (a, end), &[x], a, b, 0)
                        }
                        None => x,
                    };
                }
                _ => return self.raw(n),
            }
            i += 1;
        }
        self.push(K::PatRange, (lo, hi), &sides, op.0, op.1, 0)
    }

    /// Lower one type.
    fn ty(&mut self, n: N<'_>) -> Id {
        self.nested(n, Self::ty_rule)
    }

    fn ty_rule(&mut self, n: N<'_>) -> Id {
        let (lo, hi) = n.span();
        let els = self.els(n);
        match els.first() {
            Some(El::N(p)) if p.kind() == NodeKind::Path => match els.get(1) {
                None => self.path(*p),
                Some(El::T(Kind::Punct(b'!'), ..)) => {
                    // Rustc rejects a bound behind a macro.
                    if let [_, _, El::N(group)] = els[..]
                        && group.kind() == NodeKind::TokenTree
                    {
                        return self.mac(lo, hi, p.hi(), group);
                    }
                    self.raw(n)
                }
                Some(El::T(Kind::Punct(b'+'), ..)) => {
                    let mut kids = Kids::new();
                    self.bounds(&els, &mut 0, &mut kids);
                    self.push(K::TyBounds, (lo, hi), &kids, 0, 0, 0)
                }
                _ => self.raw(n),
            },
            Some(El::N(t)) if t.kind() == NodeKind::Type && els.len() == 1 => self.ty(*t),
            Some(El::T(Kind::Punct(b'&'), ..)) => {
                let mut i = 1;
                let mut flags = 0;
                let mut life = (0, 0);
                while let Some(El::T(k, a, b)) = els.get(i) {
                    match self.text(*a, *b) {
                        _ if matches!(k, Kind::Lifetime | Kind::RawLifetime) => life = (*a, *b),
                        b"mut" => flags |= MUT,
                        b"pin" => flags |= PIN,
                        b"const" if flags & PIN != 0 => {}
                        _ => return self.raw(n),
                    }
                    i += 1;
                }
                let Some(El::N(t)) = els.get(i) else { return self.raw(n) };
                let t = self.ty(*t);
                self.push(K::TyRef, (lo, hi), &[t], life.0, life.1, flags)
            }
            Some(El::T(Kind::Punct(b'*'), ..)) => {
                let (Some(El::T(_, a, b)), Some(El::N(t))) = (els.get(1), els.get(2)) else {
                    return self.raw(n);
                };
                let flags = if self.text(*a, *b) == b"mut" { MUT } else { 0 };
                let t = self.ty(*t);
                self.push(K::TyPtr, (lo, hi), &[t], 0, 0, flags)
            }
            Some(El::T(Kind::Punct(b'['), ..)) => {
                let Some(El::N(t)) = els.get(1) else { return self.raw(n) };
                let t = self.ty(*t);
                if matches!(els.get(2), Some(El::T(Kind::Punct(b';'), ..))) {
                    let mut i = 3;
                    let len = self.unit(&els, &mut i);
                    return self.push(K::TyArray, (lo, hi), &[t, len], 0, 0, 0);
                }
                self.push(K::TySlice, (lo, hi), &[t], 0, 0, 0)
            }
            Some(El::T(Kind::Punct(b'('), ..)) => {
                let mut kids = Kids::new();
                let mut comma = false;
                for e in &els[1..] {
                    match e {
                        El::N(t) => {
                            let t = self.ty(*t);
                            kids.push(t);
                        }
                        El::T(Kind::Punct(b','), ..) => comma = true,
                        El::T(Kind::Punct(b')'), ..) => {}
                        El::T(..) => return self.raw(n),
                    }
                }
                let kind = if kids.len() == 1 && !comma {
                    K::TyParen
                } else {
                    K::TyTup
                };
                self.push(kind, (lo, hi), &kids, 0, 0, 0)
            }
            Some(El::T(Kind::Punct(b'!'), ..)) if els.len() == 1 => self.push(K::TyNever, (lo, hi), &[], 0, 0, 0),
            Some(El::T(Kind::Lifetime | Kind::Punct(b'?' | b'~'), ..)) => {
                let mut kids = Kids::new();
                self.bounds(&els, &mut 0, &mut kids);
                self.push(K::TyBounds, (lo, hi), &kids, 0, 0, 0)
            }
            Some(El::T(_, a, b)) => match self.text(*a, *b) {
                b"_" => self.push(K::TyInfer, (lo, hi), &[], 0, 0, 0),
                word @ (b"dyn" | b"impl") => {
                    let mut kids = Kids::new();
                    let mut i = 1;
                    self.bounds(&els, &mut i, &mut kids);
                    if i != els.len() || kids.is_empty() {
                        return self.raw(n);
                    }
                    let kind = if word == b"dyn" { K::TyDyn } else { K::TyImpl };
                    self.push(kind, (lo, hi), &kids, 0, 0, 0)
                }
                b"for" => {
                    let (Some(El::N(g)), Some(El::N(t))) = (els.get(1), els.get(2)) else {
                        return self.raw(n);
                    };
                    if t.kind() != NodeKind::Type {
                        // `for<'a> Trait<'a>` without a keyword.
                        let mut kids = Kids::new();
                        self.bounds(&els, &mut 0, &mut kids);
                        return self.push(K::TyBounds, (lo, hi), &kids, 0, 0, 0);
                    }
                    let params = self.binder_params(*g);
                    let f = self.ty(*t);
                    let node = self.get(f);
                    if node.kind != K::TyFn {
                        return self.raw(n);
                    }
                    let mut kids = Kids::of(self.kids(f));
                    let count = pos(params.len());
                    kids.extend_from_slice(&params);
                    let id = self.push(K::TyFn, (lo, hi), &kids, node.a, node.b, node.flags | GLOBAL);
                    self.binders(id, count);
                    id
                }
                b"unsafe" if matches!(els.get(1), Some(El::N(g)) if g.kind() == NodeKind::Generics) => {
                    let (Some(El::N(g)), Some(El::N(t))) = (els.get(1), els.get(2)) else {
                        return self.raw(n);
                    };
                    let mut kids = Kids::of(&[self.ty(*t)]);
                    kids.extend_from_slice(&self.binder_params(*g));
                    self.push(K::TyUnsafe, (lo, hi), &kids, 0, 0, 0)
                }
                _ => self.fn_ptr(n, &els),
            },
            _ => self.raw(n),
        }
    }

    /// The parameters of a binder are the last children of a node. Keep their number behind the children, so that a
    /// node needs no other field.
    fn binders(&mut self, id: Id, count: u32) {
        let node = self.nodes[id as usize];
        self.ids.push(count);
        debug_assert_eq!(pos(self.ids.len()), node.kids.start + node.kids.len + 1);
    }

    /// The parameters of `for<..>` of a function pointer or a closure, and the other children.
    pub fn binder_of(&self, id: Id) -> (&[Id], &[Id]) {
        let node = self.get(id);
        let kids = self.kids(id);
        if node.flags & GLOBAL == 0 {
            return (&[], kids);
        }
        let count = self.ids[(node.kids.start + node.kids.len) as usize] as usize;
        let (rest, binder) = kids.split_at(kids.len() - count);
        (binder, rest)
    }

    fn fn_ptr(&mut self, n: N<'_>, els: &[El<'_>]) -> Id {
        let (lo, hi) = n.span();
        let mut flags = 0;
        let mut abi = (0, 0);
        let mut i = 0;
        loop {
            match els.get(i) {
                Some(El::T(Kind::Literal(_), a, b)) => abi = (*a, *b),
                Some(El::T(Kind::Punct(b'('), ..)) => break,
                Some(El::T(_, a, b)) => match self.text(*a, *b) {
                    b"unsafe" => flags |= UNSAFE,
                    b"extern" => flags |= EXTERN,
                    b"fn" => {}
                    _ => return self.raw(n),
                },
                _ => return self.raw(n),
            }
            i += 1;
        }
        i += 1;
        let mut kids = Kids::of(&[NONE]);
        self.inputs(els, &mut i, &mut kids);
        if matches!(els.get(i), Some(El::T(Kind::Punct(b'-'), ..)))
            && let Some(El::N(t)) = els.get(i + 2)
        {
            kids[0] = self.ty(*t);
        }
        self.push(K::TyFn, (lo, hi), &kids, abi.0, abi.1, flags)
    }

    /// The parameters of a function type and its `)`.
    fn inputs(&mut self, els: &[El<'_>], i: &mut usize, kids: &mut Kids) {
        while let Some(e) = els.get(*i) {
            match e {
                El::T(Kind::Punct(b')'), ..) => {
                    *i += 1;
                    return;
                }
                El::T(Kind::Punct(b','), ..) => *i += 1,
                _ => {
                    let found = attrs_at(els, i);
                    let rest = &els[*i..];
                    let end = |e: &El<'_>| matches!(e, El::T(Kind::Punct(b',' | b')'), ..));
                    let len = rest.iter().position(end).unwrap_or(rest.len());
                    *i += len;
                    let id = self.input(&rest[..len], &found);
                    kids.push(id);
                }
            }
        }
    }

    /// One parameter: a type, or `FnParam` with a name or attributes. Another form keeps its source.
    fn input(&mut self, part: &[El<'_>], found: &[N<'_>]) -> Id {
        let span = |part: &[El<'_>]| match part {
            [first, .., last] => (first.lo(), last.hi()),
            [one] => (one.lo(), one.hi()),
            [] => (0, 0),
        };
        let (name, value) = match part.iter().position(|e| matches!(e, El::T(Kind::Punct(b':'), ..))) {
            Some(colon) => (&part[..colon], &part[colon + 1..]),
            None => (&[][..], part),
        };
        let (name, ty) = match value {
            [El::N(t)] if t.kind() == NodeKind::Type => (name, self.ty(*t)),
            [
                El::T(Kind::Punct(b'.'), ..),
                El::T(Kind::Punct(b'.'), ..),
                El::T(Kind::Punct(b'.'), ..),
            ] => (name, self.push(K::TyVariadic, span(value), &[], 0, 0, 0)),
            _ => (&[][..], self.push(K::Raw, span(part), &[], 0, 0, 0)),
        };
        let name = match name {
            [] => NONE,
            [El::T(Kind::Ident | Kind::RawIdent, a, b)] => self.push(K::PatIdent, (*a, *b), &[NONE], *a, *b, 0),
            _ => self.push(K::Raw, span(name), &[], 0, 0, 0),
        };
        if name == NONE && found.is_empty() && self.get(ty).kind != K::TyVariadic {
            return ty;
        }
        let t = self.get(ty);
        let start = if name == NONE { t.lo } else { self.get(name).lo };
        let id = self.push(K::FnParam, (start, t.hi), &[name, ty], 0, 0, 0);
        self.set_attrs(id, found, false);
        id
    }
}
