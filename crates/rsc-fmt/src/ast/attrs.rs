//! Attributes: what the rules do with them, and their meta items.

use super::{Ast, El, Id, K, Kids, N, NONE, PAREN, REST, lit_class};
use crate::observable::inert;
use crate::text::{LEXED_AS, pos};
use alloc::vec::Vec;
use rsc_syntax::{Kind, NodeKind};

/// What a rule does with an attribute.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Role {
    /// A documentation comment.
    Doc,
    Derive,
    /// `rustfmt::skip`: the node keeps its source.
    Skip,
    /// `rustfmt::skip::macros(..)`: calls of these macros keep their source.
    SkipMacros,
    /// `rustfmt::skip::attributes(..)`: these attributes keep their source.
    SkipAttributes,
    MacroUse,
    Other,
}

/// One attribute of a node.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Attr {
    pub(crate) id: Id,
    pub(crate) lo: u32,
    pub(crate) hi: u32,
    pub(crate) inner: bool,
    /// `unsafe(..)` around the meta item.
    pub(crate) is_unsafe: bool,
    pub(crate) role: Role,
    /// Only the compiler reads the item of this attribute.
    pub(crate) inert: bool,
    /// The meta item, or `NONE` when the input has another form.
    pub(crate) meta: Id,
}

/// The attributes at `*i`.
pub(super) fn attrs_at<'t>(els: &[El<'t>], i: &mut usize) -> Vec<N<'t>> {
    let mut found = Vec::new();
    while let Some(El::N(n)) = els.get(*i)
        && n.kind() == NodeKind::Attribute
    {
        found.push(*n);
        *i += 1;
    }
    found
}

/// A path without comments and white space.
fn plain(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for t in rsc_syntax::lex(s, LEXED_AS) {
        if !matches!(t.kind, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)) {
            out.extend_from_slice(&s[t.range]);
        }
    }
    out
}

fn punct(els: &[El<'_>], i: usize, b: u8) -> bool {
    matches!(els.get(i), Some(El::T(Kind::Punct(p), ..)) if *p == b)
}

fn colons(els: &[El<'_>], i: usize) -> bool {
    matches!(
        (els.get(i), els.get(i + 1)),
        (Some(El::T(Kind::Punct(b':'), _, a)), Some(El::T(Kind::Punct(b':'), b, _))) if a == b
    )
}

/// The path of an attribute or a meta item.
fn meta_path(els: &[El<'_>], i: &mut usize) -> Option<(u32, u32)> {
    let lo = match els.get(*i)? {
        El::N(p) if p.kind() == NodeKind::Path => {
            *i += 1;
            return Some(p.span());
        }
        El::N(_) => return None,
        El::T(_, lo, _) => *lo,
    };
    if colons(els, *i) {
        *i += 2;
    }
    loop {
        let El::T(kind, _, end) = els.get(*i)? else { return None };
        let word = Kind::Ident == *kind
            || matches!(
                kind,
                Kind::RawIdent | Kind::Keyword | Kind::ForcedKeyword | Kind::Punct(b'_')
            );
        if !word {
            return None;
        }
        *i += 1;
        if !colons(els, *i) {
            return Some((lo, *end));
        }
        *i += 2;
    }
}

impl<'a> Ast<'a> {
    pub(super) fn set_attrs(&mut self, id: Id, found: &[N<'_>], inner: bool) {
        for n in found {
            let a = self.attr(*n, id, inner);
            self.put_attr(a);
        }
    }

    /// The parent of a node is lowered after its children. The list stays sorted by id.
    pub(super) fn put_attr(&mut self, a: Attr) {
        self.nodes[a.id as usize].has_attrs = true;
        let at = self.attrs.partition_point(|x| x.id <= a.id);
        self.attrs.insert(at, a);
    }

    fn attr(&mut self, n: N<'_>, id: Id, inner: bool) -> Attr {
        let r = n.range();
        let mut a = Attr {
            id,
            lo: pos(r.start),
            hi: pos(r.end),
            inner,
            is_unsafe: false,
            role: Role::Other,
            inert: true,
            meta: NONE,
        };
        if self.src[r.start] == b'/' {
            a.role = Role::Doc;
            return a;
        }
        let els = self.els(n);
        let mut i = 1 + els
            .iter()
            .position(|e| matches!(e, El::T(Kind::Punct(b'['), ..)))
            .unwrap_or(els.len());
        if let Some(El::T(Kind::Keyword, lo, hi)) = els.get(i)
            && self.text(*lo, *hi) == b"unsafe"
            && punct(&els, i + 1, b'(')
        {
            a.is_unsafe = true;
            i += 2;
        }
        a.inert = self.inert(&els, i);
        let meta = self.meta(&els, &mut i);
        if let Some(meta) = meta
            && i + 1 + usize::from(a.is_unsafe) == els.len()
        {
            a.meta = meta;
            a.role = self.role(meta);
        }
        a
    }

    /// Does only the compiler read an attribute with this path and input? Its value can be a macro call, which has no
    /// meta item.
    fn inert(&self, els: &[El<'_>], mut i: usize) -> bool {
        let Some((lo, hi)) = meta_path(els, &mut i) else {
            return false;
        };
        let name = self.text(lo, hi);
        if name != b"cfg_attr" {
            return inert(name);
        }
        let Some(El::N(input)) = els.get(i) else { return false };
        let list = self.els(*input);
        let Some(list) = list.get(1..list.len().saturating_sub(1)) else {
            return false;
        };
        list.split(|e| matches!(e, El::T(Kind::Punct(b','), ..)))
            .skip(1)
            .filter(|part| !part.is_empty())
            .all(|part| meta_path(part, &mut 0).is_some_and(|(lo, hi)| inert(self.text(lo, hi))))
    }

    /// Is the path of a meta item this text?
    pub(crate) fn meta_is(&self, meta: Id, path: &str) -> bool {
        let n = self.get(meta);
        let s = self.text(n.a, n.b);
        n.kind == K::Meta
            && (s == path.as_bytes()
                || s.iter().filter(|b| !b.is_ascii_whitespace()).eq(path.as_bytes())
                || s.contains(&b'/') && plain(s) == path.as_bytes())
    }

    fn role(&self, meta: Id) -> Role {
        let list = self.get(meta).flags & PAREN != 0;
        if self.is_skip(meta) {
            Role::Skip
        } else if self.meta_is(meta, "derive") {
            Role::Derive
        } else if self.meta_is(meta, "macro_use") {
            Role::MacroUse
        } else if list && self.meta_is(meta, "rustfmt::skip::macros") {
            Role::SkipMacros
        } else if list && self.meta_is(meta, "rustfmt::skip::attributes") {
            Role::SkipAttributes
        } else {
            Role::Other
        }
    }

    fn is_skip(&self, meta: Id) -> bool {
        let n = self.get(meta);
        if n.kind != K::Meta || n.flags & REST != 0 {
            return false;
        }
        if n.flags & PAREN == 0 {
            return self.meta_is(meta, "rustfmt::skip") || self.meta_is(meta, "rustfmt_skip");
        }
        n.kids.len == 2 && self.meta_is(meta, "cfg_attr") && self.is_skip(self.kid(meta, 1))
    }

    /// An item of a list: a literal or a meta item.
    pub(super) fn meta_item(&mut self, els: &[El<'_>], i: &mut usize) -> Option<Id> {
        self.meta_lit(els, i).or_else(|| self.meta(els, i))
    }

    fn meta_lit(&mut self, els: &[El<'_>], i: &mut usize) -> Option<Id> {
        let id = match els.get(*i)? {
            El::N(n) if n.kind() == NodeKind::Literal => self.expr(*n),
            El::T(kind @ Kind::Literal(_), lo, hi) => self.push(K::Lit, (*lo, *hi), &[], lit_class(Some(*kind)), 0, 0),
            El::T(Kind::Keyword, lo, hi) if matches!(self.text(*lo, *hi), b"true" | b"false") => {
                self.push(K::Lit, (*lo, *hi), &[], 0, 0, 0)
            }
            _ => return None,
        };
        *i += 1;
        Some(id)
    }

    /// `path`, `path(items)` or `path = literal`.
    pub(super) fn meta(&mut self, els: &[El<'_>], i: &mut usize) -> Option<Id> {
        let (lo, end) = meta_path(els, i)?;
        let mut hi = end;
        let mut kids = Kids::new();
        let mut flags = 0;
        match els.get(*i) {
            Some(El::N(t)) if t.kind() == NodeKind::TokenTree => {
                // The compiler reads no meta item with documentation inside.
                if t.text().first() != Some(&b'(') || t.has_doc() {
                    return None;
                }
                *i += 1;
                hi = t.hi();
                flags = PAREN;
                let list = self.els(*t);
                let mut j = 1;
                while j + 1 < list.len() {
                    kids.push(self.meta_item(&list, &mut j)?);
                    if j + 1 < list.len() {
                        if !punct(&list, j, b',') {
                            return None;
                        }
                        j += 1;
                    }
                }
            }
            Some(El::T(Kind::Punct(b'='), ..)) if !punct(els, *i + 1, b'>') => {
                *i += 1;
                flags = REST;
                let lit = self.meta_lit(els, i)?;
                hi = self.get(lit).hi;
                kids.push(lit);
            }
            _ => {}
        }
        Some(self.push(K::Meta, (lo, hi), &kids, lo, end, flags))
    }
}
