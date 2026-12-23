//! The types that the syntax of one function states: the type of a parameter, a `let`, a constant, a static, a field
//! or a function result, the suffix of a literal and the target of a cast. Nothing is inferred. An expression whose
//! type the syntax does not state has none, so a rule that needs the type stays silent on it.

use core::ops::Range;

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use crate::Locals;

/// The deepest chain of locals and operands that one answer follows.
const DEPTH: usize = 16;

/// The integer types. `usize` and `isize` depend on the target.
pub const INTEGERS: [&str; 12] = [
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
];

/// The type of an expression as the syntax states it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Type<'a> {
    /// A type spelled in the source or a primitive name, such as `u64`, `&[u8]` or `Span`.
    Stated(&'a str),
    /// An integer literal without a suffix: an integer type that the context selects.
    Integer,
    /// A float literal without a suffix.
    Float,
}

impl Type<'_> {
    /// Whether the type is an integer type.
    #[must_use]
    pub fn integral(self) -> bool {
        match self {
            Self::Stated(name) => INTEGERS.contains(&name),
            Self::Integer => true,
            Self::Float => false,
        }
    }
}

/// The stated types of the expressions of one function item.
#[derive(Debug)]
pub struct Declared<'a> {
    root: SyntaxNode<'a>,
    function: SyntaxNode<'a>,
    /// The `impl` or `trait` item that holds the function.
    owner: Option<SyntaxNode<'a>>,
    locals: Locals,
}

impl<'a> Declared<'a> {
    /// The stated types of `function`, a function item of the file with the root `root`. `locals` are its local names.
    #[must_use]
    pub fn of(root: SyntaxNode<'a>, function: SyntaxNode<'a>, locals: Locals) -> Self {
        let inside =
            |n: &SyntaxNode<'_>| n.range().start < function.range().start && function.range().end <= n.range().end;
        let owner = root
            .descendants()
            .filter(|n| n.kind() == N::Item && inside(n) && (keyword(*n, b"impl") || keyword(*n, b"trait")))
            .last();
        Self {
            root,
            function,
            owner,
            locals,
        }
    }

    /// The local names of the function.
    #[must_use]
    pub fn locals(&self) -> &Locals {
        &self.locals
    }

    /// The type that the syntax states for `expr`, an expression of the function.
    #[must_use]
    pub fn ty(&self, expr: SyntaxNode<'a>) -> Option<Type<'a>> {
        if self.locals.partial() {
            return None;
        }
        self.typed(expr, DEPTH)
    }

    fn typed(&self, expr: SyntaxNode<'a>, depth: usize) -> Option<Type<'a>> {
        let depth = depth.checked_sub(1)?;
        let text = str::from_utf8(expr.text()).ok()?;
        let nodes: Vec<_> = expr.child_nodes().collect();
        match expr.kind() {
            N::Literal => literal(text),
            N::Path => self.path(expr, text, depth),
            N::Aggregate if text.starts_with('(') => match nodes.as_slice() {
                [inner] if !text.trim_end_matches(')').trim_end().ends_with(',') => self.typed(*inner, depth),
                _ => None,
            },
            N::Prefix => {
                let inner = *nodes.last()?;
                match text.as_bytes().first()? {
                    b'-' | b'!' => self.typed(inner, depth),
                    b'*' => match self.typed(inner, depth)? {
                        Type::Stated(t) => referent(t).map(Type::Stated),
                        _ => None,
                    },
                    _ => None,
                }
            }
            N::Binary => {
                let [a, op, b] = nodes.as_slice() else { return None };
                match op.text() {
                    b"as" => Some(Type::Stated(str::from_utf8(b.text()).ok()?.trim())),
                    b"<<" | b">>" => self.typed(*a, depth).filter(|t| t.integral()),
                    b"==" | b"!=" | b"<" | b">" | b"<=" | b">=" | b"&&" | b"||" => Some(Type::Stated("bool")),
                    b"+" | b"-" | b"*" | b"/" | b"%" | b"&" | b"|" | b"^" => {
                        combine(self.typed(*a, depth)?, self.typed(*b, depth)?)
                    }
                    _ => None,
                }
            }
            N::Postfix => self.postfix(expr, text, &nodes, depth),
            _ => None,
        }
    }

    // A local, `self`, a constant or a static of the file, or an associated constant of a primitive.
    fn path(&self, expr: SyntaxNode<'a>, text: &'a str, depth: usize) -> Option<Type<'a>> {
        if text == "self" {
            return self.own().map(Type::Stated);
        }
        let single = text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'#');
        if single
            && let Some(index) = self.locals.at(expr.range().start)
            && let Some(local) = self.locals.get(index)
        {
            if let Some(ty) = &local.ty {
                return slice(expr, ty).map(Type::Stated);
            }
            if let Some(value) = &local.value {
                return self.typed(self.node(value)?, depth);
            }
            // The item of a `for` loop over a range has the type of its bounds.
            let range = self.node(local.iterator.as_ref()?)?;
            if range.kind() != N::Range {
                return None;
            }
            let bounds: Vec<_> = range.child_nodes().filter_map(|b| self.typed(b, depth)).collect();
            return bounds
                .iter()
                .copied()
                .find(|t| matches!(t, Type::Stated(_)))
                .or_else(|| bounds.first().copied());
        }
        if let Some((ty, name)) = text.rsplit_once("::") {
            return match (ty, name) {
                (t, "MAX" | "MIN") if INTEGERS.contains(&t) || matches!(t, "f32" | "f64") => Some(Type::Stated(t)),
                (t, "BITS") if INTEGERS.contains(&t) => Some(Type::Stated("u32")),
                ("Self", name) => self.owner.and_then(|o| stated(o, name, &["const"])),
                _ => None,
            };
        }
        stated(self.root, text, &["const", "static"])
    }

    // A call of a function of the file, a method of the owner, a field, an element or a method of the standard library.
    fn postfix(&self, expr: SyntaxNode<'a>, text: &'a str, nodes: &[SyntaxNode<'a>], depth: usize) -> Option<Type<'a>> {
        let first = *nodes.first()?;
        let rest = text.get(first.text().len()..)?.trim_start();
        if let Some(name) = crate::method_name(expr) {
            let receiver = expr.method_receiver()?;
            if receiver.text() == b"self"
                && let Some(owner) = self.owner
                && let Some(t) = result(owner, name)
            {
                return self.own_for(t);
            }
            let Type::Stated(t) = self.typed(receiver, depth)? else {
                return None;
            };
            let base = referent(t).unwrap_or(t);
            return match name {
                "len" if base.starts_with('[') || base == "str" || base.starts_with("Vec<") || base == "String" => {
                    Some(Type::Stated("usize"))
                }
                "count_ones" | "count_zeros" | "leading_zeros" | "trailing_zeros" if INTEGERS.contains(&base) => {
                    Some(Type::Stated("u32"))
                }
                "wrapping_add" | "wrapping_sub" | "wrapping_mul" | "rotate_left" | "rotate_right" | "swap_bytes"
                | "reverse_bits" | "to_be" | "to_le" | "saturating_add" | "saturating_sub"
                    if INTEGERS.contains(&base) =>
                {
                    Some(Type::Stated(base))
                }
                _ => None,
            };
        }
        if rest.starts_with('(') {
            let callee = str::from_utf8(first.text()).ok()?;
            let t = match callee.split_once("::") {
                Some(("Self", name)) => result(self.owner?, name)?,
                Some(_) => return None,
                None => {
                    // A free function: no method of an `impl` or a `trait` answers a call by a bare name.
                    let owners: Vec<_> = items(self.root, b"impl")
                        .chain(items(self.root, b"trait"))
                        .map(|o| o.range())
                        .collect();
                    let mut found = items(self.root, b"fn").filter(|f| {
                        named(*f) == Some(callee)
                            && !owners
                                .iter()
                                .any(|o| o.start < f.range().start && f.range().end <= o.end)
                    });
                    let one = found.next()?;
                    if found.next().is_some() {
                        return None;
                    }
                    result(one, callee)?
                }
            };
            return self.own_for(t);
        }
        // `?` gives the value of a `Result` or an `Option`.
        if rest == "?" {
            let Type::Stated(t) = self.typed(first, depth)? else {
                return None;
            };
            let inner = t
                .strip_prefix("Result<")
                .or_else(|| t.strip_prefix("Option<"))?
                .strip_suffix('>')?;
            return argument(inner).map(Type::Stated);
        }
        if let Some(field) = rest.strip_prefix('.') {
            let Type::Stated(t) = self.typed(first, depth)? else {
                return None;
            };
            let base = referent(t).unwrap_or(t);
            let name = if base == "Self" { self.own()? } else { base };
            let mut structures = items(self.root, b"struct").filter(|s| named(*s) == Some(name));
            let structure = structures.next()?;
            if structures.next().is_some() || structure.child_nodes().any(|n| n.kind() == N::Generics) {
                return None;
            }
            let mut fields = structure.child_nodes().filter(|n| n.kind() == N::Field);
            let found = match field.trim().parse::<usize>() {
                Ok(index) => fields.nth(index),
                Err(_) => fields.find(|f| named(*f) == Some(field.trim())),
            }?;
            return type_of(found).map(Type::Stated);
        }
        if rest.starts_with('[') && nodes.get(1).is_some_and(|i| i.kind() != N::Range) {
            let Type::Stated(t) = self.typed(first, depth)? else {
                return None;
            };
            return element(referent(t).unwrap_or(t)).map(Type::Stated);
        }
        None
    }

    // A result type of `Self` names the type of the owner.
    fn own_for(&self, t: &'a str) -> Option<Type<'a>> {
        let t = if t == "Self" { self.own()? } else { t };
        Some(Type::Stated(t))
    }

    // The type of the `impl` that holds the function.
    fn own(&self) -> Option<&'a str> {
        let owner = self.owner.filter(|o| keyword(*o, b"impl"))?;
        let ty = owner.child_nodes().filter(|n| n.kind() == N::Type).last()?;
        str::from_utf8(ty.text()).ok().map(str::trim)
    }

    /// The deepest node of the function that spans `range` exactly, such as the value of a local.
    #[must_use]
    pub fn node(&self, range: &Range<usize>) -> Option<SyntaxNode<'a>> {
        let mut at = self.function;
        while let Some(next) = at
            .child_nodes()
            .find(|c| c.range().start <= range.start && range.end <= c.range().end)
        {
            at = next;
        }
        (at.range() == *range).then_some(at)
    }
}

fn keyword(node: SyntaxNode<'_>, word: &[u8]) -> bool {
    node.children()
        .any(|c| matches!(c, Element::Token(Kind::Keyword, range) if node.source().get(range.clone()) == Some(word)))
}

// The first identifier among the direct tokens: the name of an item or a field.
fn named(node: SyntaxNode<'_>) -> Option<&str> {
    node.children().find_map(|c| match c {
        Element::Token(Kind::Ident | Kind::RawIdent, range) => str::from_utf8(node.source().get(range)?).ok(),
        _ => None,
    })
}

fn items<'a>(root: SyntaxNode<'a>, word: &'a [u8]) -> impl Iterator<Item = SyntaxNode<'a>> {
    root.descendants()
        .filter(move |n| n.kind() == N::Item && keyword(*n, word))
}

fn type_of(node: SyntaxNode<'_>) -> Option<&str> {
    let ty = node.child_nodes().find(|n| n.kind() == N::Type)?;
    str::from_utf8(ty.text()).ok().map(str::trim)
}

fn slice<'a>(node: SyntaxNode<'a>, range: &Range<usize>) -> Option<&'a str> {
    str::from_utf8(node.source().get(range.clone())?).ok().map(str::trim)
}

// The stated type of the only constant or static of that name. Several declarations, as under `cfg`, give none.
fn stated<'a>(scope: SyntaxNode<'a>, name: &str, words: &[&str]) -> Option<Type<'a>> {
    let mut found = scope.descendants().filter(|n| {
        n.kind() == N::Item
            && words.iter().any(|w| keyword(*n, w.as_bytes()))
            && !keyword(*n, b"fn")
            && named(*n) == Some(name)
    });
    let one = found.next()?;
    found.next().is_none().then(|| type_of(one).map(Type::Stated))?
}

// The stated result type of the only function of that name in `scope`, also `scope` itself. A generic function or an
// `impl Trait` result gives none.
fn result<'a>(scope: SyntaxNode<'a>, name: &str) -> Option<&'a str> {
    let mut found = items(scope, b"fn").filter(|f| named(*f) == Some(name));
    let one = found.next()?;
    if found.next().is_some() || one.child_nodes().any(|n| n.kind() == N::Generics) {
        return None;
    }
    type_of(one).filter(|t| !t.starts_with("impl "))
}

// The type behind a shared or mutable reference, without its lifetime.
fn referent(t: &str) -> Option<&str> {
    let rest = t.strip_prefix('&')?.trim_start();
    let rest = match rest.strip_prefix('\'') {
        Some(lifetime) => lifetime
            .trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')
            .trim_start(),
        None => rest,
    };
    Some(rest.strip_prefix("mut ").map_or(rest, str::trim_start))
}

// The element type of an array, a slice or a `Vec`.
fn element(t: &str) -> Option<&str> {
    match t.strip_prefix("Vec<") {
        Some(inner) => argument(inner.strip_suffix('>')?),
        None => argument(t.strip_prefix('[')?.strip_suffix(']')?),
    }
}

// The first part of a list up to a top-level `,` or `;`, such as `u8` of `u8; 4` or `T` of `T, E`.
fn argument(list: &str) -> Option<&str> {
    let mut depth = 0i32;
    let end = list
        .char_indices()
        .find(|(_, c)| {
            depth += i32::from(matches!(c, '[' | '<' | '(')) - i32::from(matches!(c, ']' | '>' | ')'));
            matches!(c, ';' | ',') && depth == 0
        })
        .map_or(list.len(), |(i, _)| i);
    list.get(..end).map(str::trim).filter(|t| !t.is_empty())
}

fn literal(text: &str) -> Option<Type<'static>> {
    if matches!(text, "true" | "false") {
        return Some(Type::Stated("bool"));
    }
    if text.starts_with('\'') {
        return Some(Type::Stated("char"));
    }
    if text.starts_with("b'") {
        return Some(Type::Stated("u8"));
    }
    if !text.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let radix = matches!(text.get(..2), Some("0x" | "0o" | "0b"));
    if let Some(suffix) = INTEGERS.iter().copied().find(|s| text.ends_with(s)) {
        return Some(Type::Stated(suffix));
    }
    if !radix {
        if let Some(suffix) = ["f32", "f64"].into_iter().find(|s| text.ends_with(s)) {
            return Some(Type::Stated(suffix));
        }
        if text.contains(['.', 'e', 'E']) {
            return Some(Type::Float);
        }
    }
    Some(Type::Integer)
}

// The type of an arithmetic or bit operation on two operands of the same type.
fn combine<'a>(a: Type<'a>, b: Type<'a>) -> Option<Type<'a>> {
    let numeric = |t: &str| INTEGERS.contains(&t) || matches!(t, "f32" | "f64" | "bool");
    match (a, b) {
        (Type::Stated(x), Type::Stated(y)) if x == y && numeric(x) => Some(a),
        (Type::Stated(x), Type::Integer) | (Type::Integer, Type::Stated(x)) if INTEGERS.contains(&x) => {
            Some(Type::Stated(x))
        }
        (Type::Stated(x), Type::Float) | (Type::Float, Type::Stated(x)) if matches!(x, "f32" | "f64") => {
            Some(Type::Stated(x))
        }
        (Type::Integer, Type::Integer) | (Type::Float, Type::Float) => Some(a),
        _ => None,
    }
}
