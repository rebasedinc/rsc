//! The types of the expressions of one function, from what the crate states: the types of parameters, locals, fields,
//! constants and function results, the literals, and a table of methods of the standard library. `rsc-resolve` names
//! each path. An answer is the type that rustc gives, or none. A rule that needs a type stays silent without one.

use core::ops::Range;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use rsc_resolve::{Crate, Named, Owner};
use rsc_syntax::{Edition, Element, Kind, NodeKind as N, SyntaxNode};

use crate::{INTEGERS, Local, Locals};

mod coerce;
mod drops;
mod traits;

/// The deepest chain of locals, aliases and operands that one answer follows.
const DEPTH: usize = 16;

const PRIMITIVES: [&str; 17] = [
    "bool", "char", "str", "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
    "f32", "f64",
];

/// The types of the standard prelude.
const PRELUDE: [&str; 5] = ["String", "Vec", "Box", "Option", "Result"];

/// The macros of the standard prelude whose value is the unit value.
const UNIT_MACROS: [&str; 10] = [
    "print",
    "println",
    "eprint",
    "eprintln",
    "assert",
    "assert_eq",
    "assert_ne",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
];

/// The other macros of the standard prelude whose value has one type. The table gives the reference around the type.
const VALUE_MACROS: [(&str, bool, &str); 11] = [
    ("cfg", false, "bool"),
    ("column", false, "u32"),
    ("concat", true, "str"),
    ("env", true, "str"),
    ("file", true, "str"),
    ("format", false, "String"),
    ("include_str", true, "str"),
    ("line", false, "u32"),
    ("matches", false, "bool"),
    ("module_path", true, "str"),
    ("stringify", true, "str"),
];

/// The standard types that the analysis names, by their path below `std`, `core` or `alloc`.
const STANDARD: [(&str, &str); 34] = [
    ("string::String", "String"),
    ("io::Result", "Result"),
    ("vec::Vec", "Vec"),
    ("boxed::Box", "Box"),
    ("option::Option", "Option"),
    ("result::Result", "Result"),
    ("collections::HashMap", "HashMap"),
    ("collections::hash_map::HashMap", "HashMap"),
    ("collections::HashSet", "HashSet"),
    ("collections::hash_set::HashSet", "HashSet"),
    ("collections::BTreeMap", "BTreeMap"),
    ("collections::btree_map::BTreeMap", "BTreeMap"),
    ("collections::BTreeSet", "BTreeSet"),
    ("collections::btree_set::BTreeSet", "BTreeSet"),
    ("collections::VecDeque", "VecDeque"),
    ("collections::vec_deque::VecDeque", "VecDeque"),
    ("collections::BinaryHeap", "BinaryHeap"),
    ("collections::binary_heap::BinaryHeap", "BinaryHeap"),
    ("rc::Rc", "Rc"),
    ("sync::Arc", "Arc"),
    ("path::Path", "Path"),
    ("path::PathBuf", "PathBuf"),
    ("ffi::OsStr", "OsStr"),
    ("ffi::OsString", "OsString"),
    ("ffi::CStr", "CStr"),
    ("ffi::CString", "CString"),
    ("borrow::Cow", "Cow"),
    ("mem::ManuallyDrop", "ManuallyDrop"),
    ("num::NonZero", "NonZero"),
    ("fs::File", "File"),
    ("fs::Metadata", "Metadata"),
    ("fs::Permissions", "Permissions"),
    ("time::Duration", "Duration"),
    ("time::Instant", "Instant"),
];

/// A type. `Unknown` stands for each part that the analysis cannot state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Ty {
    /// `&T`, or `&mut T` with `true`.
    Ref(bool, Box<Ty>),
    /// `[T]`.
    Slice(Box<Ty>),
    /// `[T; N]`, with `N` when a literal states it.
    Array(Box<Ty>, Option<u128>),
    /// A tuple. The unit type has no part.
    Tuple(Vec<Ty>),
    /// A primitive type or a type of the standard library by its name, such as `str`, `u8`, `String` or `HashMap`.
    Std(&'static str, Vec<Ty>),
    /// A struct, an enum or a union of the crate: the index of its file, the start of its item and its arguments.
    Local(usize, usize, Vec<Ty>),
    /// A generic parameter of the item around the expression.
    Param(String),
    /// A type that the analysis cannot state.
    Unknown,
}

impl Ty {
    /// Whether the type is `&T` or `&mut T`.
    #[must_use]
    pub fn is_ref(&self) -> bool {
        matches!(self, Self::Ref(..))
    }

    /// The item of a standard iterator: the marker type `Iterator`, or a range of the language.
    #[must_use]
    pub fn items(&self) -> Option<&Self> {
        match self {
            Self::Std("Iterator" | "Range" | "RangeInclusive" | "RangeFrom", item) => item.first(),
            _ => None,
        }
    }

    /// The type under each `&` and `&mut`.
    #[must_use]
    pub fn peeled(&self) -> &Self {
        let mut at = self;
        while let Self::Ref(_, inner) = at {
            at = inner;
        }
        at
    }

    fn std(name: &'static str) -> Self {
        Self::Std(name, Vec::new())
    }

    fn shared(inner: Self) -> Self {
        Self::Ref(false, Box::new(inner))
    }
}

/// How a method takes its receiver.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelfKind {
    /// `self`.
    Value,
    /// `&self`.
    Shared,
    /// `&mut self`.
    Exclusive,
}

impl SelfKind {
    /// How a `self` parameter takes the receiver. A typed `self` and another parameter give none.
    #[must_use]
    pub fn of(parameter: SyntaxNode<'_>) -> Option<Self> {
        let all: Vec<&str> = parameter
            .tokens()
            .filter(|(kind, _)| {
                !matches!(
                    kind,
                    Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_) | Kind::Lifetime
                )
            })
            .filter_map(|(_, range)| str::from_utf8(parameter.source().get(range)?).ok())
            .collect();
        match all.as_slice() {
            ["self"] | ["mut", "self"] => Some(Self::Value),
            ["&", "self"] => Some(Self::Shared),
            ["&", "mut", "self"] => Some(Self::Exclusive),
            _ => None,
        }
    }
}

/// The type that a definition states for an expression: the parameter that takes it, the field that a struct
/// expression sets, the type of its `let`, or the result of the function that returns it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Expected {
    /// The stated type. A generic parameter of the called function is `Unknown`.
    pub ty: Ty,
    /// The function returns the expression.
    pub returned: bool,
    /// The place takes its type by inference from the type around it, as the value of `Some(x)`. The pinned Clippy
    /// finds no stated type there.
    pub inferred: bool,
    /// The type as the definition writes it. Each generic parameter of a called function and of its implementation
    /// is unknown here, also when the receiver of the call states it.
    declared: Ty,
}

impl Expected {
    /// Whether the pinned Clippy treats an automatic dereference to this type as stable: a reference to a type
    /// that needs no inference.
    #[must_use]
    pub fn deref_stable(&self) -> bool {
        let Ty::Ref(_, inner) = &self.declared else {
            return false;
        };
        if self.inferred {
            return false;
        }
        match inner.peeled() {
            Ty::Unknown => false,
            Ty::Param(_) => self.returned,
            Ty::Std(_, args) | Ty::Local(_, _, args) => args.iter().all(|a| known(a, self.returned)),
            Ty::Slice(_) | Ty::Array(..) | Ty::Tuple(_) | Ty::Ref(..) => true,
        }
    }
}

// No part is unknown. A generic parameter counts as known only in the result of its own function.
fn known(ty: &Ty, params: bool) -> bool {
    match ty {
        Ty::Unknown => false,
        Ty::Param(_) => params,
        Ty::Ref(_, inner) | Ty::Slice(inner) | Ty::Array(inner, _) => known(inner, params),
        Ty::Tuple(parts) | Ty::Std(_, parts) | Ty::Local(_, _, parts) => parts.iter().all(|p| known(p, params)),
    }
}

/// The names that a signature can use: the scope of its item, `Self` and the generic parameters with their types.
#[derive(Clone, Debug)]
struct Scope<'a> {
    file: usize,
    item: usize,
    own: Ty,
    params: Vec<(&'a str, Ty)>,
}

/// A function of the crate with the scope of its signature.
#[derive(Clone, Debug)]
struct Callee<'a> {
    item: SyntaxNode<'a>,
    scope: Scope<'a>,
}

/// The definitions of one crate that the types of its expressions read.
#[derive(Debug)]
pub struct Types<'a> {
    facts: &'a Crate<'a>,
    /// Each item by the index of its file and its start.
    items: BTreeMap<(usize, usize), SyntaxNode<'a>>,
    /// The inherent implementations of each type of the crate, with the index of their file.
    impls: BTreeMap<(usize, usize), Vec<(usize, SyntaxNode<'a>)>>,
    /// The trait implementations of each type of the crate, with the index of their file.
    traits: BTreeMap<(usize, usize), Vec<(usize, SyntaxNode<'a>)>>,
    /// The type of the crate that each implementation is for.
    owners: BTreeMap<(usize, usize), (usize, usize)>,
    /// The only `Deref` implementation of a type of the crate, with the index of its file.
    derefs: BTreeMap<(usize, usize), (usize, SyntaxNode<'a>)>,
    /// The names of the macros that the crate defines.
    macros: BTreeSet<&'a str>,
    /// A trait of the crate declares a method with the name `clone`.
    clone: bool,
}

fn text(node: SyntaxNode<'_>) -> &str {
    str::from_utf8(node.text()).unwrap_or_default()
}

// The direct tokens of a node without white space and comments.
fn words(node: SyntaxNode<'_>) -> impl Iterator<Item = (Kind, &str)> {
    node.children().filter_map(move |c| match c {
        Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) | Element::Node(_) => None,
        Element::Token(kind, range) => Some((kind, str::from_utf8(node.source().get(range)?).ok()?)),
    })
}

fn has(node: SyntaxNode<'_>, word: &str) -> bool {
    words(node).any(|(_, w)| w == word)
}

fn child(node: SyntaxNode<'_>, kind: N) -> Option<SyntaxNode<'_>> {
    node.child_nodes().find(|c| c.kind() == kind)
}

// The first identifier among the direct tokens: the name of an item or a field.
fn named(node: SyntaxNode<'_>) -> Option<&str> {
    words(node).find_map(|(kind, w)| matches!(kind, Kind::Ident | Kind::RawIdent).then_some(w))
}

fn macro_name(item: SyntaxNode<'_>) -> Option<&str> {
    let mut tokens = words(item);
    let (_, "macro" | "macro_rules") = tokens.next()? else {
        return None;
    };
    tokens.find_map(|(kind, name)| matches!(kind, Kind::Ident | Kind::RawIdent).then_some(name))
}

// Whether a path names this item of the standard library, which stands after the name of its crate.
fn library(whole: &str, path: &str) -> bool {
    ["core::", "std::"]
        .into_iter()
        .any(|c| whole.strip_prefix(c) == Some(path))
}

// The names of the type parameters that an item declares.
fn generics(item: SyntaxNode<'_>) -> Vec<&str> {
    child(item, N::Generics)
        .into_iter()
        .flat_map(|g| g.child_nodes().filter(|c| c.kind() == N::TypeParameter).map(text))
        .collect()
}

// The names of a path and the generic arguments of its last name. A path with `<T as Trait>`, a leading `::` or
// arguments before its last name gives none.
fn segments(path: SyntaxNode<'_>) -> Option<(Vec<&str>, Option<SyntaxNode<'_>>)> {
    let mut names = Vec::new();
    let mut arguments = None;
    let mut separated = true;
    for c in path.children() {
        match c {
            Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => {}
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, range) if separated && arguments.is_none() => {
                names.push(str::from_utf8(path.source().get(range)?).ok()?);
                separated = false;
            }
            Element::Token(Kind::Punct(b':'), _) if !names.is_empty() => separated = true,
            Element::Node(g) if g.kind() == N::Generics && arguments.is_none() && !names.is_empty() => {
                arguments = Some(g);
            }
            _ => return None,
        }
    }
    (!names.is_empty()).then_some((names, arguments))
}

impl<'a> Types<'a> {
    /// The definitions of the crate with these module facts.
    #[must_use]
    pub fn new(facts: &'a Crate<'a>) -> Self {
        let mut types = Self {
            facts,
            items: BTreeMap::new(),
            impls: BTreeMap::new(),
            traits: BTreeMap::new(),
            owners: BTreeMap::new(),
            derefs: BTreeMap::new(),
            macros: BTreeSet::new(),
            clone: false,
        };
        for (file, (_, tree)) in facts.files().enumerate() {
            for item in tree.root().descendants().filter(|n| n.kind() == N::Item) {
                types.items.insert((file, item.range().start), item);
            }
        }
        let implementations: Vec<_> = types
            .items
            .iter()
            .filter(|(_, item)| has(**item, "impl"))
            .filter_map(|(&(file, start), &item)| {
                let own = item.child_nodes().filter(|c| c.kind() == N::Type).last()?;
                let scope = Scope {
                    file,
                    item: start,
                    own: Ty::Unknown,
                    params: generics(item).into_iter().map(|g| (g, Ty::Unknown)).collect(),
                };
                match types.lower(own, &scope, DEPTH) {
                    Ty::Local(f, s, _) => Some(((f, s), file, start, item)),
                    _ => None,
                }
            })
            .collect();
        let mut several = Vec::new();
        for (key, file, start, item) in implementations {
            types.owners.insert((file, start), key);
            if !has(item, "for") {
                types.impls.entry(key).or_default().push((file, item));
                continue;
            }
            types.traits.entry(key).or_default().push((file, item));
            // The trait is the first type of the implementation.
            let deref = child(item, N::Type)
                .and_then(|t| child(t, N::Path))
                .and_then(segments)
                .and_then(|(names, _)| facts.named(file, start, &names, false))
                .is_some_and(|n| matches!(n, Named::Foreign(p) if p == "std::ops::Deref" || p == "core::ops::Deref"));
            if deref && types.derefs.insert(key, (file, item)).is_some() {
                several.push(key);
            }
        }
        for key in several {
            types.derefs.remove(&key);
        }
        types.macros = types.items.values().filter_map(|i| macro_name(*i)).collect();
        types.clone = types.items.values().any(|i| {
            has(*i, "trait")
                && i.child_nodes()
                    .any(|m| m.kind() == N::Item && has(m, "fn") && named(m) == Some("clone"))
        });
        types
    }

    // A type of the crate with its arguments. A list that does not state each type parameter leaves each one unknown.
    fn local(&self, file: usize, start: usize, args: Vec<Ty>) -> Ty {
        let wanted = self.items.get(&(file, start)).map_or(0, |i| generics(*i).len());
        let args = if args.len() == wanted {
            args
        } else {
            vec![Ty::Unknown; wanted]
        };
        Ty::Local(file, start, args)
    }

    // The type that a type node states in a scope.
    fn lower(&self, ty: SyntaxNode<'a>, scope: &Scope<'a>, depth: usize) -> Ty {
        let Some(depth) = depth.checked_sub(1) else {
            return Ty::Unknown;
        };
        let parts: Vec<_> = ty.child_nodes().collect();
        let lowered = |part: &SyntaxNode<'a>| self.lower(*part, scope, depth);
        match (ty.text().first(), parts.as_slice()) {
            (Some(b'&'), [inner]) if inner.kind() == N::Type => Ty::Ref(has(ty, "mut"), Box::new(lowered(inner))),
            (Some(b'['), [inner, ..]) if inner.kind() == N::Type => {
                let element = Box::new(lowered(inner));
                if has(ty, ";") {
                    Ty::Array(element, parts.get(1).and_then(|n| count(*n)))
                } else {
                    Ty::Slice(element)
                }
            }
            (Some(b'('), [inner]) if inner.kind() == N::Type && !has(ty, ",") => lowered(inner),
            (Some(b'('), all) if all.iter().all(|p| p.kind() == N::Type) => {
                Ty::Tuple(all.iter().map(lowered).collect())
            }
            (_, [path]) if path.kind() == N::Path && path.range() == ty.range() => self.path(*path, scope, depth),
            (_, bounds) if has(ty, "impl") => {
                let iterator = bounds.iter().find_map(|bound| self.iterator(*bound, scope, depth));
                iterator.unwrap_or(Ty::Unknown)
            }
            _ => Ty::Unknown,
        }
    }

    // The marker type of an iterator with the item that the bound `Iterator<Item = T>` states.
    fn iterator(&self, bound: SyntaxNode<'a>, scope: &Scope<'a>, depth: usize) -> Option<Ty> {
        let (names, Some(arguments)) = segments(bound)? else {
            return None;
        };
        let known = ["Iterator", "DoubleEndedIterator", "ExactSizeIterator"];
        let library = match self.facts.named(scope.file, scope.item, &names, false)? {
            Named::Free | Named::Glob(true) => matches!(names[..], [name] if known.contains(&name)),
            Named::Foreign(whole) => known.iter().any(|name| library(&whole, &format!("iter::{name}"))),
            _ => false,
        };
        let [name, item] = arguments.child_nodes().collect::<Vec<_>>()[..] else {
            return None;
        };
        (library && text(name) == "Item" && has(arguments, "="))
            .then(|| Ty::Std("Iterator", vec![self.lower(item, scope, depth)]))
    }

    // The type that a path names in a scope, with its written arguments.
    fn path(&self, path: SyntaxNode<'a>, scope: &Scope<'a>, depth: usize) -> Ty {
        let Some((names, arguments)) = segments(path) else {
            return Ty::Unknown;
        };
        let args: Vec<Ty> = arguments
            .into_iter()
            .flat_map(|g| g.child_nodes().filter(|c| c.kind() == N::Type))
            .map(|a| self.lower(a, scope, depth))
            .collect();
        if let [name] = names.as_slice() {
            if *name == "Self" {
                return scope.own.clone();
            }
            if let Some((_, ty)) = scope.params.iter().find(|(p, _)| p == name) {
                return if arguments.is_none() { ty.clone() } else { Ty::Unknown };
            }
        }
        let found = self.facts.named(scope.file, scope.item, &names, false);
        if let [name] = names.as_slice() {
            // A module of the same name, as `std::str`, does not hide a primitive type.
            let free = match &found {
                Some(Named::Free | Named::Glob(_)) => true,
                Some(Named::Foreign(whole)) => ["std::", "core::"]
                    .into_iter()
                    .any(|c| whole.strip_prefix(c) == Some(*name)),
                Some(Named::Local(file, start)) => self.items.get(&(*file, *start)).is_some_and(|i| has(*i, "mod")),
                None => false,
            };
            if let Some(primitive) = PRIMITIVES.iter().find(|p| *p == name).filter(|_| free) {
                return Ty::Std(primitive, Vec::new());
            }
            if let Some(known) = PRELUDE.iter().find(|p| *p == name)
                && prelude(found.as_ref(), name)
            {
                return Ty::Std(known, args);
            }
        }
        match found {
            Some(Named::Local(file, start)) => {
                let Some(&item) = self.items.get(&(file, start)) else {
                    return Ty::Unknown;
                };
                if has(item, "struct") || has(item, "enum") || has(item, "union") {
                    return self.local(file, start, args);
                }
                let alias = Scope {
                    file,
                    item: start,
                    own: Ty::Unknown,
                    params: bind(&generics(item), &args),
                };
                match child(item, N::Type) {
                    Some(target) if has(item, "type") => self.lower(target, &alias, depth),
                    _ => Ty::Unknown,
                }
            }
            Some(Named::Foreign(whole)) => match c_type(&whole) {
                // `c_int` and `c_uint` have 16 bits on a target with 16-bit pointers.
                Some(("i32" | "u32", _)) if self.facts.pointer().is_none_or(|p| p < 4) => Ty::Unknown,
                Some((primitive, _)) => Ty::Std(primitive, Vec::new()),
                None => nonzero(&whole)
                    .or_else(|| standard_name(&whole).map(|name| Ty::Std(name, args)))
                    .unwrap_or(Ty::Unknown),
            },
            _ => Ty::Unknown,
        }
    }

    // The type that `*value` gives for a value of this type: the target of a reference, of a standard owner, or of
    // the only `Deref` implementation of a type of the crate.
    fn deref(&self, ty: &Ty, depth: usize) -> Ty {
        match ty {
            Ty::Ref(_, inner) => (**inner).clone(),
            Ty::Std("Box" | "Rc" | "Arc" | "Cow" | "ManuallyDrop", args) => {
                args.first().cloned().unwrap_or(Ty::Unknown)
            }
            Ty::Std("String", _) => Ty::std("str"),
            Ty::Std("PathBuf", _) => Ty::std("Path"),
            Ty::Std("OsString", _) => Ty::std("OsStr"),
            Ty::Std("CString", _) => Ty::std("CStr"),
            Ty::Std("Vec", args) => Ty::Slice(Box::new(args.first().cloned().unwrap_or(Ty::Unknown))),
            Ty::Local(file, start, _) => {
                let Some(&(f, implementation)) = self.derefs.get(&(*file, *start)) else {
                    return Ty::Unknown;
                };
                let scope = self.members(f, implementation, ty);
                implementation
                    .child_nodes()
                    .find(|m| m.kind() == N::Item && has(*m, "type") && named(*m) == Some("Target"))
                    .and_then(|m| child(m, N::Type))
                    .map_or(Ty::Unknown, |t| self.lower(t, &scope, depth))
            }
            _ => Ty::Unknown,
        }
    }

    // Whether a trait implementation of the crate gives a type of the crate a function with this name.
    fn implemented(&self, file: usize, start: usize, name: &str) -> bool {
        self.traits.get(&(file, start)).into_iter().flatten().any(|(_, i)| {
            i.child_nodes()
                .any(|m| m.kind() == N::Item && has(m, "fn") && named(m) == Some(name))
        })
    }

    /// Whether the crate defines a `macro_rules!` macro with this name.
    #[must_use]
    pub fn defines_macro(&self, name: &str) -> bool {
        self.macros.contains(name)
    }

    /// Whether a type of the crate implements a trait of the standard library: it derives the trait, or an
    /// implementation of the crate names it. The trait stands after the name of its crate, as in `default::Default`.
    #[must_use]
    pub fn implements(&self, ty: &Ty, path: &str) -> bool {
        self.derived(ty, path).is_some() || !self.implementations(ty, path).is_empty()
    }

    /// The range of a trait of the standard library in the `derive` lists of a type of the crate.
    #[must_use]
    pub fn derived(&self, ty: &Ty, path: &str) -> Option<Range<usize>> {
        let (file, item) = self.declaration(ty)?;
        let (_, name) = path.rsplit_once("::")?;
        let lists = item
            .child_nodes()
            .filter(|a| a.kind() == N::Attribute && text(*a).starts_with("#[derive("));
        lists.filter_map(|a| child(a, N::TokenTree)).find_map(|list| {
            // Each entry is a path between the parentheses and the commas.
            let mut entries: Vec<Vec<Range<usize>>> = vec![Vec::new()];
            for (kind, range) in list.tokens() {
                match kind {
                    Kind::Punct(b',') => entries.push(Vec::new()),
                    Kind::Ident => entries.last_mut()?.push(range),
                    _ => {}
                }
            }
            entries.into_iter().find_map(|entry| {
                let names: Vec<_> = entry
                    .iter()
                    .filter_map(|r| str::from_utf8(list.source().get(r.clone())?).ok())
                    .collect();
                let foreign = match names.as_slice() {
                    // Only an import can give another macro this name. A trait of the crate cannot.
                    [only] if *only == name => matches!(
                        self.facts.named(file, item.range().start, &names, false),
                        Some(Named::Foreign(whole)) if !library(&whole, path)
                    ),
                    _ => !library(&names.join("::"), path),
                };
                (!foreign).then_some(entry.first()?.start..entry.last()?.end)
            })
        })
    }

    /// Each implementation of a trait of the standard library that the crate writes for a type of the crate, with the
    /// index of its file.
    #[must_use]
    pub fn implementations(&self, ty: &Ty, path: &str) -> Vec<(usize, SyntaxNode<'a>)> {
        let Ty::Local(file, start, _) = ty else {
            return Vec::new();
        };
        let all = self.traits.get(&(*file, *start)).into_iter().flatten();
        all.filter(|(f, i)| self.of_trait(*f, *i, path)).copied().collect()
    }

    /// Whether an implementation of the crate names a trait of the standard library.
    #[must_use]
    pub fn of_trait(&self, file: usize, implementation: SyntaxNode<'_>, path: &str) -> bool {
        let names = child(implementation, N::Type)
            .filter(|_| has(implementation, "for"))
            .and_then(|t| child(t, N::Path))
            .and_then(segments);
        names.is_some_and(
            |(names, _)| match self.facts.named(file, implementation.range().start, &names, false) {
                Some(Named::Free | Named::Glob(true)) => path.rsplit_once("::").is_some_and(|(_, n)| names == [n]),
                Some(Named::Foreign(whole)) => library(&whole, path),
                _ => false,
            },
        )
    }

    /// The item of a type of the crate, with the index of its file.
    #[must_use]
    pub fn declaration(&self, ty: &Ty) -> Option<(usize, SyntaxNode<'a>)> {
        let Ty::Local(file, start, _) = ty else { return None };
        Some((*file, *self.items.get(&(*file, *start))?))
    }

    /// The type of the crate whose implementation starts at byte `start` of file `file`. Its arguments are unknown.
    #[must_use]
    pub fn implementor(&self, file: usize, start: usize) -> Option<Ty> {
        let &(f, s) = self.owners.get(&(file, start))?;
        Some(self.local(f, s, Vec::new()))
    }

    /// Each function with this name in the inherent implementations of a type of the crate, with the index of its
    /// file.
    #[must_use]
    pub fn associated(&self, ty: &Ty, name: &str) -> Vec<(usize, SyntaxNode<'a>)> {
        let Ty::Local(file, start, _) = ty else {
            return Vec::new();
        };
        self.impls
            .get(&(*file, *start))
            .into_iter()
            .flatten()
            .flat_map(|(f, i)| i.child_nodes().map(move |m| (*f, m)))
            .filter(|(_, m)| m.kind() == N::Item && has(*m, "fn") && named(*m) == Some(name))
            .collect()
    }

    /// The type of each field of a struct of the crate, in the order of the source.
    #[must_use]
    pub fn fields(&self, ty: &Ty) -> Vec<Ty> {
        let (Ty::Local(file, start, args), Some((_, item))) = (ty, self.declaration(ty)) else {
            return Vec::new();
        };
        let scope = Scope {
            file: *file,
            item: *start,
            own: ty.clone(),
            params: bind(&generics(item), args),
        };
        item.child_nodes()
            .filter(|c| c.kind() == N::Field)
            .map(|f| child(f, N::Type).map_or(Ty::Unknown, |t| self.lower(t, &scope, DEPTH)))
            .collect()
    }

    // Whether a bound names the trait `Copy` of the standard library in the scope of the item at `item`.
    fn marker(&self, file: usize, item: usize, bound: SyntaxNode<'_>) -> bool {
        let Some((names, None)) = segments(bound) else {
            return false;
        };
        match self.facts.named(file, item, &names, false) {
            Some(Named::Free | Named::Glob(true)) => names == ["Copy"],
            Some(Named::Foreign(whole)) => whole == "core::marker::Copy" || whole == "std::marker::Copy",
            _ => false,
        }
    }

    // Whether a type of the crate is `Copy` with these arguments, where `copied` tells it for each argument. A derive
    // of `Copy` bounds each type parameter by `Copy`. The only implementation of `Copy` in the crate holds when each
    // argument that it bounds is `Copy`. It must write the type with its parameters and bound them by `Copy` only.
    fn copy_local(&self, file: usize, start: usize, args: &[Ty], copied: &dyn Fn(&Ty) -> bool) -> bool {
        let Some(&item) = self.items.get(&(file, start)) else {
            return false;
        };
        let derived = item.child_nodes().any(|a| {
            a.kind() == N::Attribute
                && text(a).starts_with("#[derive(")
                && a.tokens()
                    .any(|(kind, range)| kind == Kind::Ident && a.source().get(range).is_some_and(|w| w == b"Copy"))
        });
        if derived {
            let prelude = matches!(
                self.facts.named(file, start, &["Copy"], false),
                Some(Named::Free | Named::Glob(true))
            );
            return prelude && args.iter().all(copied);
        }
        let mut found = self.traits.get(&(file, start)).into_iter().flatten().filter(|(f, i)| {
            child(*i, N::Type)
                .and_then(|t| child(t, N::Path))
                .is_some_and(|p| self.marker(*f, i.range().start, p))
        });
        let (Some(&(f, implementation)), None) = (found.next(), found.next()) else {
            return false;
        };
        let names = generics(implementation);
        let written: Vec<&str> = implementation
            .child_nodes()
            .filter(|c| c.kind() == N::Type)
            .last()
            .and_then(|t| child(t, N::Path))
            .and_then(|p| child(p, N::Generics))
            .into_iter()
            .flat_map(|g| g.child_nodes().filter(|c| c.kind() == N::Type).map(text))
            .collect();
        // Each argument names another parameter of the implementation.
        if written.len() != args.len() || written.len() != names.len() || !names.iter().all(|n| written.contains(n)) {
            return false;
        }
        let scope = self.members(f, implementation, &Ty::Local(file, start, args.to_vec()));
        let stated = bounds(implementation);
        let key = implementation.range().start;
        stated
            .iter()
            .all(|(name, bound)| names.contains(name) && self.marker(f, key, *bound))
            && scope
                .params
                .iter()
                .all(|(name, ty)| !stated.iter().any(|(n, _)| n == name) || copied(ty))
    }

    // The type as rustc prints it with forced trimmed paths.
    fn display(&self, ty: &Ty, depth: usize) -> Option<String> {
        let depth = depth.checked_sub(1)?;
        let list = |parts: &[Ty]| -> Option<Vec<String>> { parts.iter().map(|p| self.display(p, depth)).collect() };
        let applied = |name: &str, all: Vec<String>| {
            if all.is_empty() {
                name.to_owned()
            } else {
                format!("{name}<{}>", all.join(", "))
            }
        };
        Some(match ty {
            Ty::Ref(mutable, inner) => {
                format!("&{}{}", if *mutable { "mut " } else { "" }, self.display(inner, depth)?)
            }
            Ty::Slice(inner) => format!("[{}]", self.display(inner, depth)?),
            Ty::Tuple(parts) => match list(parts)?.as_slice() {
                [one] => format!("({one},)"),
                all => format!("({})", all.join(", ")),
            },
            Ty::Std(name, args) if ty.items().is_none() => applied(name, list(args)?),
            Ty::Local(file, start, args) => {
                let item = *self.items.get(&(*file, *start))?;
                let declared = child(item, N::Generics);
                // rustc prints the value of a const parameter, and it omits an argument that equals its default.
                if declared.is_some_and(|g| has(g, "const") || has(g, "=")) {
                    return None;
                }
                let lifetimes = declared.map_or(0, |g| {
                    g.child_nodes().filter(|c| c.kind() == N::LifetimeParameter).count()
                });
                let name = words(item)
                    .skip_while(|(_, w)| !matches!(*w, "struct" | "enum" | "union"))
                    .nth(1)
                    .filter(|(kind, _)| *kind == Kind::Ident)?
                    .1;
                let mut all = vec!["'_".to_owned(); lifetimes];
                all.extend(list(args)?);
                applied(name, all)
            }
            Ty::Param(name) => name.clone(),
            Ty::Array(inner, Some(length)) => format!("[{}; {length}]", self.display(inner, depth)?),
            Ty::Array(_, None) | Ty::Std(..) | Ty::Unknown => return None,
        })
    }

    // The scope of the members of an implementation of `own`. A generic parameter of the implementation takes the
    // argument of `own` at its place, when the implementation states its type as `Name<A, B>` with its parameters.
    fn members(&self, file: usize, implementation: SyntaxNode<'a>, own: &Ty) -> Scope<'a> {
        let names = generics(implementation);
        let written: Vec<&str> = implementation
            .child_nodes()
            .filter(|c| c.kind() == N::Type)
            .last()
            .and_then(|t| child(t, N::Path))
            .and_then(|p| child(p, N::Generics))
            .into_iter()
            .flat_map(|g| g.child_nodes().filter(|c| c.kind() == N::Type).map(text))
            .collect();
        let args = match own {
            Ty::Local(_, _, args) if args.len() == written.len() => args.as_slice(),
            _ => &[],
        };
        let params = names
            .into_iter()
            .map(|name| {
                let at = written.iter().position(|w| *w == name);
                (name, at.and_then(|i| args.get(i)).cloned().unwrap_or(Ty::Unknown))
            })
            .collect();
        Scope {
            file,
            item: implementation.range().start,
            own: own.clone(),
            params,
        }
    }

    // The only inherent function with this name of a type of the crate. A second one, as under `cfg`, gives none.
    fn member(&self, own: &Ty, name: &str) -> Option<Callee<'a>> {
        let Ty::Local(file, start, _) = own else { return None };
        let mut found = self
            .impls
            .get(&(*file, *start))
            .into_iter()
            .flatten()
            .flat_map(|(f, i)| i.child_nodes().map(move |m| (*f, *i, m)))
            .filter(|(_, _, m)| m.kind() == N::Item && has(*m, "fn") && named(*m) == Some(name));
        let (f, implementation, item) = found.next()?;
        if found.next().is_some() {
            return None;
        }
        let mut scope = self.members(f, implementation, own);
        scope
            .params
            .extend(generics(item).into_iter().map(|g| (g, Ty::Unknown)));
        Some(Callee { item, scope })
    }

    // The method with this name in the trait implementations of a type of the crate, when only one of them has it. A
    // trait that the standard library implements for each type can also have the method.
    fn provided(&self, own: &Ty, name: &str) -> Option<Callee<'a>> {
        let Ty::Local(file, start, _) = own else { return None };
        if matches!(name, "borrow" | "borrow_mut" | "into" | "try_into" | "type_id") {
            return None;
        }
        let all = self.traits.get(&(*file, *start)).into_iter().flatten();
        let mut found = all
            .flat_map(|(f, i)| i.child_nodes().map(move |m| (*f, *i, m)))
            .filter(|(_, _, m)| m.kind() == N::Item && has(*m, "fn") && named(*m) == Some(name));
        let (Some((f, implementation, item)), None) = (found.next(), found.next()) else {
            return None;
        };
        let mut scope = self.members(f, implementation, own);
        scope
            .params
            .extend(generics(item).into_iter().map(|g| (g, Ty::Unknown)));
        Some(Callee { item, scope })
    }

    // The enum of the crate that holds the variant at `start` of file `file`.
    fn variant(&self, file: usize, start: usize) -> Option<(usize, usize)> {
        let (&key, &item) = self.items.range((file, 0)..=(file, start)).next_back()?;
        let holds = item
            .child_nodes()
            .any(|v| v.kind() == N::Field && v.range().start == start);
        (has(item, "enum") && holds).then_some(key)
    }

    // The type of a field of a struct, of a union or of a variant of an enum of the crate, by its name or its
    // position.
    fn field(&self, own: &Ty, variant: Option<&str>, name: &str, depth: usize) -> Ty {
        if let (Ty::Tuple(parts), Ok(index)) = (own, name.parse::<usize>()) {
            return parts.get(index).cloned().unwrap_or(Ty::Unknown);
        }
        let Ty::Local(file, start, args) = own else {
            return Ty::Unknown;
        };
        let Some(&item) = self.items.get(&(*file, *start)) else {
            return Ty::Unknown;
        };
        // A struct or a union holds the fields. An enum holds them in the only variant with this name.
        let holder = if has(item, "struct") || has(item, "union") {
            Some(item)
        } else {
            let mut same = item
                .child_nodes()
                .filter(|v| v.kind() == N::Field && variant.is_some() && named(*v) == variant);
            same.next().filter(|_| has(item, "enum") && same.next().is_none())
        };
        let Some(holder) = holder else {
            return Ty::Unknown;
        };
        let fields: Vec<_> = holder.child_nodes().filter(|c| c.kind() == N::Field).collect();
        let found = match name.parse::<usize>() {
            Ok(index) => fields.get(index).copied().filter(|_| has(holder, "(")),
            Err(_) => {
                let mut same = fields.iter().filter(|f| named(**f) == Some(name));
                same.next().copied().filter(|_| same.next().is_none())
            }
        };
        let scope = Scope {
            file: *file,
            item: *start,
            own: own.clone(),
            params: bind(&generics(item), args),
        };
        found
            .and_then(|f| child(f, N::Type))
            .map_or(Ty::Unknown, |t| self.lower(t, &scope, depth))
    }

    // The type of field `name` of a value of type `own`, as a field access reads it: under each reference, each
    // standard owner, and the `Deref` of a type of the crate without a field of that name.
    fn reach(&self, mut own: Ty, name: &str, depth: usize) -> Ty {
        for _ in 0..DEPTH {
            own = match &own {
                Ty::Ref(..) | Ty::Std("Box" | "Rc" | "Arc" | "Cow" | "ManuallyDrop", _) => self.deref(&own, depth),
                Ty::Local(..) if !self.holds(&own, name) => self.deref(&own, depth),
                _ => break,
            };
        }
        self.field(&own, None, name, depth)
    }

    // Whether a struct or a union of the crate declares a field with this name or position.
    fn holds(&self, own: &Ty, name: &str) -> bool {
        let Ty::Local(file, start, _) = own else {
            return false;
        };
        let Some(&item) = self.items.get(&(*file, *start)) else {
            return false;
        };
        let fields: Vec<_> = item.child_nodes().filter(|c| c.kind() == N::Field).collect();
        if has(item, "enum") {
            return false;
        }
        match name.parse::<usize>() {
            Ok(index) => index < fields.len() && has(item, "("),
            Err(_) => fields.iter().any(|f| named(*f) == Some(name)),
        }
    }

    // The result of a function: its stated type, or the unit type. An `async` function gives a future.
    fn result(&self, callee: &Callee<'a>, depth: usize) -> Ty {
        if has(callee.item, "async") {
            return Ty::Unknown;
        }
        child(callee.item, N::Type).map_or_else(|| Ty::Tuple(Vec::new()), |t| self.lower(t, &callee.scope, depth))
    }

    // The type of parameter `index` of a function, without `self`.
    fn parameter(&self, callee: &Callee<'a>, index: usize, depth: usize) -> Ty {
        callee
            .item
            .child_nodes()
            .filter(|c| c.kind() == N::Parameter && child(*c, N::Pattern).is_some())
            .nth(index)
            .and_then(|p| child(p, N::Type))
            .map_or(Ty::Unknown, |t| self.lower(t, &callee.scope, depth))
    }
}

/// A lower bound of the layout of a type on one target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Size {
    /// rustc gives the type at least this size in bytes.
    pub bytes: u64,
    /// rustc gives the type at least this alignment in bytes.
    pub align: u64,
    /// False only when each bit pattern of each part is valid, so an enum around the type needs a tag of its own.
    pub niche: bool,
}

const UNSIZED: Size = Size {
    bytes: 0,
    align: 1,
    niche: true,
};

impl Size {
    // Parts side by side, without padding.
    fn join(parts: impl Iterator<Item = Self>) -> Self {
        let empty = Self {
            bytes: 0,
            align: 1,
            niche: false,
        };
        parts.fold(empty, |all, p| Self {
            bytes: all.bytes.saturating_add(p.bytes),
            align: all.align.max(p.align),
            niche: all.niche || p.niche,
        })
    }

    fn padded(self) -> Self {
        Self {
            bytes: self.bytes.checked_next_multiple_of(self.align).unwrap_or(u64::MAX),
            ..self
        }
    }
}

impl<'a> Types<'a> {
    /// A lower bound of the layout of `ty` on a target with pointers of `pointer` bytes. Each unknown part counts as
    /// empty.
    #[must_use]
    pub fn size(&self, ty: &Ty, pointer: u64) -> Size {
        self.sized(ty, pointer, DEPTH)
    }

    /// The largest sum of the field sizes of one variant of `ty`, an enum of the crate, as the pinned
    /// `AdtVariantInfo` counts it. Each size is a lower bound.
    #[must_use]
    pub fn largest_variant(&self, ty: &Ty, pointer: u64) -> Option<u64> {
        let Ty::Local(file, start, args) = ty else {
            return None;
        };
        let item = self.items.get(&(*file, *start)).filter(|i| has(**i, "enum"))?;
        let variants = self.variants(*item, (*file, *start), args, pointer, DEPTH);
        Some(variants.iter().map(|v| v.bytes).max().unwrap_or(0))
    }

    // The fields of each variant of a struct or an enum of the crate, side by side.
    fn variants(
        &self,
        item: SyntaxNode<'a>,
        key: (usize, usize),
        args: &[Ty],
        pointer: u64,
        depth: usize,
    ) -> Vec<Size> {
        let scope = Scope {
            file: key.0,
            item: key.1,
            own: Ty::Unknown,
            params: bind(&generics(item), args),
        };
        let fields = |holder: SyntaxNode<'a>| {
            Size::join(holder.child_nodes().filter(|c| c.kind() == N::Field).map(|f| {
                child(f, N::Type).map_or(UNSIZED, |t| self.sized(&self.lower(t, &scope, depth), pointer, depth))
            }))
        };
        if has(item, "enum") {
            item.child_nodes()
                .filter(|v| v.kind() == N::Field)
                .map(fields)
                .collect()
        } else {
            vec![fields(item)]
        }
    }

    fn sized(&self, ty: &Ty, pointer: u64, depth: usize) -> Size {
        let Some(depth) = depth.checked_sub(1) else {
            return UNSIZED;
        };
        // A scalar of 64 bits has an alignment of 4 on some 32-bit targets.
        let scalar = |bytes: u64, niche| Size {
            bytes,
            align: bytes.min(pointer).max(1),
            niche,
        };
        // A pointer to a slice holds its length too.
        let wide = |inner: Option<&Ty>| {
            matches!(
                inner,
                Some(Ty::Slice(_) | Ty::Std("str" | "Path" | "OsStr" | "CStr", _))
            )
        };
        match ty {
            Ty::Ref(_, inner) if wide(Some(&**inner)) => Size {
                bytes: 2 * pointer,
                ..scalar(pointer, true)
            },
            Ty::Std("Box" | "Rc" | "Arc", args) if wide(args.first()) => Size {
                bytes: 2 * pointer,
                ..scalar(pointer, true)
            },
            Ty::Ref(..) | Ty::Std("Box" | "Rc" | "Arc", _) => scalar(pointer, true),
            Ty::Array(element, Some(n)) => {
                let element = self.sized(element, pointer, depth);
                Size {
                    bytes: element.bytes.saturating_mul(u64::try_from(*n).unwrap_or(u64::MAX)),
                    niche: element.niche && *n > 0,
                    ..element
                }
            }
            Ty::Tuple(parts) => Size::join(parts.iter().map(|p| self.sized(p, pointer, depth))).padded(),
            Ty::Std("Option", args) => args.first().map_or(UNSIZED, |a| {
                // Without a niche in its value, `Some` needs a tag beside it.
                let value = self.sized(a, pointer, depth);
                Size {
                    bytes: value.bytes.saturating_add(u64::from(!value.niche)),
                    niche: true,
                    ..value
                }
                .padded()
            }),
            Ty::Std("NonZero", args) => args.first().map_or(UNSIZED, |a| Size {
                niche: true,
                ..self.sized(a, pointer, depth)
            }),
            Ty::Std(name, _) => match *name {
                "bool" => scalar(1, true),
                "char" => scalar(4, true),
                "u8" | "i8" => scalar(1, false),
                "u16" | "i16" => scalar(2, false),
                "u32" | "i32" | "f32" => scalar(4, false),
                "u64" | "i64" | "f64" => scalar(8, false),
                "u128" | "i128" => scalar(16, false),
                "usize" | "isize" => scalar(pointer, false),
                "String" | "Vec" | "PathBuf" | "OsString" => Size {
                    bytes: 3 * pointer,
                    ..scalar(pointer, true)
                },
                _ => UNSIZED,
            },
            Ty::Local(file, start, args) => {
                let Some(&item) = self.items.get(&(*file, *start)).filter(|i| !has(**i, "union")) else {
                    return UNSIZED;
                };
                let variants = self.variants(item, (*file, *start), args, pointer, depth);
                let mut all = Size {
                    bytes: variants.iter().map(|v| v.bytes).max().unwrap_or(0),
                    ..Size::join(variants.iter().copied())
                };
                // A `packed` representation removes the padding.
                if item
                    .child_nodes()
                    .any(|a| a.kind() == N::Attribute && text(a).contains("packed"))
                {
                    all.align = 1;
                }
                // An enum whose fields have no niche keeps its tag beside the largest variant.
                if has(item, "enum") && variants.len() > 1 {
                    all.bytes = all.bytes.saturating_add(u64::from(!all.niche));
                    all.niche = true;
                }
                all.padded()
            }
            _ => UNSIZED,
        }
    }
}

/// The bounds that the generic parameters and the `where` clause of an item state: each path after the name of a
/// parameter or after a bounded type, up to the next `,`, with that name or type.
#[must_use]
pub fn bounds(item: SyntaxNode<'_>) -> Vec<(&str, SyntaxNode<'_>)> {
    let mut found = Vec::new();
    for (list, kind) in [
        (child(item, N::Generics), N::TypeParameter),
        (child(item, N::Where), N::Type),
    ] {
        let mut current = None;
        for c in list.iter().flat_map(|l| l.children()) {
            match c {
                Element::Node(n) if n.kind() == kind => current = Some(text(n)),
                Element::Node(n) if n.kind() == N::Path => found.extend(current.map(|name| (name, n))),
                Element::Node(_) | Element::Token(Kind::Punct(b','), _) => current = None,
                Element::Token(..) => {}
            }
        }
    }
    found
}

// The index of the file and the start of the item of a type of the crate.
fn own_key(ty: &Ty) -> Option<(usize, usize)> {
    match ty {
        Ty::Local(file, start, _) => Some((*file, *start)),
        _ => None,
    }
}

// Whether a single name names its item of the standard prelude. Nothing binds it, or only a glob import of the
// standard library can. Such an import gives no other `String`, `Vec`, `Box`, `Option`, `Some` or `format`, but
// `std::fmt` and `std::io` give another `Result`.
fn prelude(found: Option<&Named>, name: &str) -> bool {
    match found {
        Some(Named::Free) => true,
        Some(Named::Glob(true)) => name != "Result",
        _ => false,
    }
}

// A C type alias of the standard library whose primitive is the same on each target with 32-bit or 64-bit pointers,
// with its name, such as `std::os::raw::c_uint`. `c_char` and `c_long` depend on the target.
fn c_type(whole: &str) -> Option<(&'static str, &'static str)> {
    const C: [(&str, &str); 10] = [
        ("i8", "c_schar"),
        ("u8", "c_uchar"),
        ("i16", "c_short"),
        ("u16", "c_ushort"),
        ("i32", "c_int"),
        ("u32", "c_uint"),
        ("i64", "c_longlong"),
        ("u64", "c_ulonglong"),
        ("f32", "c_float"),
        ("f64", "c_double"),
    ];
    let (module, name) = whole.rsplit_once("::")?;
    ["std::os::raw", "core::ffi", "std::ffi"]
        .contains(&module)
        .then(|| C.into_iter().find(|(_, c)| *c == name))
        .flatten()
}

// The type that an alias of the standard library names, such as `NonZeroU32` for `NonZero<u32>`.
fn nonzero(whole: &str) -> Option<Ty> {
    let name = ["std::num::NonZero", "core::num::NonZero"]
        .into_iter()
        .find_map(|c| whole.strip_prefix(c))?;
    let integer = crate::INTEGERS.iter().find(|i| i.eq_ignore_ascii_case(name))?;
    Some(Ty::Std("NonZero", vec![Ty::std(integer)]))
}

// The name of a standard type in the table, from its whole path.
fn standard_name(whole: &str) -> Option<&'static str> {
    let below = ["std::", "core::", "alloc::"]
        .into_iter()
        .find_map(|c| whole.strip_prefix(c))?;
    STANDARD.iter().find(|(p, _)| *p == below).map(|(_, name)| *name)
}

// The result of a function that reads the metadata of a file.
fn status() -> Ty {
    Ty::Std("Result", vec![Ty::std("Metadata"), Ty::Unknown])
}

// The standard collection that a constructor gives. `from` of an array gives the type of the elements.
fn collection(name: &'static str, constructor: &str, argument: impl FnOnce() -> Ty) -> Ty {
    let map = matches!(name, "HashMap" | "BTreeMap");
    if !map && !matches!(name, "Vec" | "VecDeque" | "HashSet" | "BTreeSet" | "BinaryHeap") {
        return Ty::Unknown;
    }
    let parts = match (constructor, map) {
        ("new" | "with_capacity" | "default", _) => None,
        ("from", _) => match argument() {
            Ty::Array(element, _) => match *element {
                Ty::Tuple(parts) if map => Some(parts).filter(|p| p.len() == 2),
                element => (!map).then(|| vec![element]),
            },
            _ => None,
        },
        _ => return Ty::Unknown,
    };
    Ty::Std(
        name,
        parts.unwrap_or_else(|| vec![Ty::Unknown; if map { 2 } else { 1 }]),
    )
}

// Each generic parameter with its argument. A list of another length gives no argument.
fn bind<'a>(names: &[&'a str], args: &[Ty]) -> Vec<(&'a str, Ty)> {
    let known = names.len() == args.len();
    names
        .iter()
        .enumerate()
        .map(|(i, name)| (*name, args.get(i).filter(|_| known).cloned().unwrap_or(Ty::Unknown)))
        .collect()
}

fn literal(text: &str) -> Ty {
    if matches!(text, "true" | "false") {
        Ty::std("bool")
    } else if text.starts_with('"') || text.starts_with("r\"") || text.starts_with("r#") {
        Ty::shared(Ty::std("str"))
    } else if text.starts_with("b\"") || text.starts_with("br") {
        Ty::shared(Ty::Array(Box::new(Ty::std("u8")), None))
    } else if text.starts_with('\'') {
        Ty::std("char")
    } else if text.starts_with("b'") {
        Ty::std("u8")
    } else if text.starts_with(|c: char| c.is_ascii_digit()) {
        // The longest suffix wins, so that `1usize` is no `u8`.
        PRIMITIVES
            .iter()
            .filter(|p| text.ends_with(*p) && !(text.starts_with("0x") && p.starts_with('f')))
            .max_by_key(|p| p.len())
            .map_or(Ty::Unknown, |p| Ty::std(p))
    } else {
        Ty::Unknown
    }
}

// A number literal without a type suffix, also after `-`. Its type comes from the code around it.
fn unsuffixed(node: SyntaxNode<'_>) -> bool {
    let node = match node.child_nodes().last() {
        Some(operand) if node.kind() == N::Prefix && text(node).starts_with('-') => operand,
        _ => node,
    };
    node.kind() == N::Literal
        && text(node).starts_with(|c: char| c.is_ascii_digit())
        && literal(text(node)) == Ty::Unknown
}

// The value of an integer literal without a suffix of another type, such as the length of an array.
fn count(node: SyntaxNode<'_>) -> Option<u128> {
    if node.kind() != N::Literal {
        return None;
    }
    let digits = text(node).replace('_', "");
    let digits = digits.strip_suffix("usize").unwrap_or(&digits);
    match digits.strip_prefix("0x") {
        Some(hex) => u128::from_str_radix(hex, 16).ok(),
        None => digits.parse().ok(),
    }
}

// The value of an integer literal of each base, with or without a suffix of an integer type.
fn integer(source: &str) -> Option<u128> {
    let digits = source.replace('_', "");
    let digits = INTEGERS.iter().find_map(|t| digits.strip_suffix(t)).unwrap_or(&digits);
    let (digits, radix) = [("0x", 16), ("0o", 8), ("0b", 2)]
        .into_iter()
        .find_map(|(prefix, radix)| Some((digits.strip_prefix(prefix)?, radix)))
        .unwrap_or((digits, 10));
    u128::from_str_radix(digits, radix).ok()
}

// The receiver and the result of a method of the standard library on a type under its references. `inherent` tells
// a method of the type or of the type that it dereferences to, which wins over each trait method.
#[derive(Debug)]
struct Standard {
    kind: SelfKind,
    inherent: bool,
    result: Ty,
}

fn standard(own: &Ty, name: &str) -> Option<Standard> {
    let method = |kind, result| {
        Some(Standard {
            kind,
            inherent: true,
            result,
        })
    };
    let Ty::Std(ty, args) = (match own {
        Ty::Slice(e) | Ty::Array(e, _) => Ty::Std("Vec", vec![(**e).clone()]),
        other => other.clone(),
    }) else {
        return None;
    };
    let element = || args.first().cloned().unwrap_or(Ty::Unknown);
    let second = || args.get(1).cloned().unwrap_or(Ty::Unknown);
    // A method of the trait `Iterator`. The marker type `Iterator` stands for each standard iterator with its item.
    let adapter = |result| {
        let advances = [
            "next",
            "next_back",
            "nth",
            "find",
            "rfind",
            "find_map",
            "any",
            "all",
            "position",
            "rposition",
            "by_ref",
            "peek",
        ];
        Some(Standard {
            kind: if advances.contains(&name) {
                SelfKind::Exclusive
            } else {
                SelfKind::Value
            },
            inherent: false,
            result,
        })
    };
    let items = |item| Ty::Std("Iterator", vec![item]);
    let option = |value| Ty::Std("Option", vec![value]);
    let result = |value, error| Ty::Std("Result", vec![value, error]);
    let exclusive = |ty| Ty::Ref(true, Box::new(ty));
    let iterator = own.items().is_some();
    let integer = INTEGERS.contains(&ty);
    let map = matches!(ty, "HashMap" | "BTreeMap");
    let string = matches!(ty, "String" | "str");
    let list = matches!(ty, "Vec" | "VecDeque");
    let keyed = matches!(ty, "HashMap" | "HashSet" | "BTreeMap" | "BTreeSet");
    let heap = ty == "BinaryHeap";
    let os = matches!(ty, "OsStr" | "OsString");
    let path = matches!(ty, "Path" | "PathBuf");
    let wrapper = matches!(ty, "Option" | "Result");
    match name {
        "len" if string || list || keyed || heap || os => method(SelfKind::Shared, Ty::std("usize")),
        "is_empty" if string || list || keyed || heap || os => method(SelfKind::Shared, Ty::std("bool")),
        "iter" if map => method(
            SelfKind::Shared,
            items(Ty::Tuple(vec![Ty::shared(element()), Ty::shared(second())])),
        ),
        "iter" if list || keyed || heap || wrapper => method(SelfKind::Shared, items(Ty::shared(element()))),
        "iter_mut" if list || wrapper => method(SelfKind::Exclusive, items(exclusive(element()))),
        "iter_mut" if map => method(
            SelfKind::Exclusive,
            items(Ty::Tuple(vec![Ty::shared(element()), exclusive(second())])),
        ),
        "keys" if map => method(SelfKind::Shared, items(Ty::shared(element()))),
        "values" if map => method(SelfKind::Shared, items(Ty::shared(second()))),
        "values_mut" if map => method(SelfKind::Exclusive, items(exclusive(second()))),
        "into_keys" if map => method(SelfKind::Value, items(element())),
        "into_values" if map => method(SelfKind::Value, items(second())),
        "drain" if map => method(SelfKind::Exclusive, items(Ty::Tuple(vec![element(), second()]))),
        "drain" if list || keyed || heap => method(SelfKind::Exclusive, items(element())),
        "drain" if ty == "String" => method(SelfKind::Exclusive, items(Ty::std("char"))),
        "chars" if string => method(SelfKind::Shared, items(Ty::std("char"))),
        "bytes" if string => method(SelfKind::Shared, items(Ty::std("u8"))),
        "lines"
        | "split"
        | "rsplit"
        | "splitn"
        | "rsplitn"
        | "split_terminator"
        | "rsplit_terminator"
        | "split_inclusive"
        | "split_whitespace"
        | "split_ascii_whitespace"
        | "matches"
        | "rmatches"
            if string =>
        {
            method(SelfKind::Shared, items(Ty::shared(Ty::std("str"))))
        }
        "chunks" | "chunks_exact" | "rchunks" | "rchunks_exact" | "windows" if ty == "Vec" => {
            method(SelfKind::Shared, items(Ty::shared(Ty::Slice(Box::new(element())))))
        }
        "char_indices" if string => method(
            SelfKind::Shared,
            items(Ty::Tuple(vec![Ty::std("usize"), Ty::std("char")])),
        ),
        "as_ref" if ty == "Option" => method(SelfKind::Shared, option(Ty::shared(element()))),
        "as_ref" if ty == "Result" => method(SelfKind::Shared, result(Ty::shared(element()), Ty::shared(second()))),
        "as_mut" if ty == "Option" => method(SelfKind::Exclusive, option(exclusive(element()))),
        "take" | "replace" if ty == "Option" => method(SelfKind::Exclusive, own.clone()),
        "pop" if ty == "Vec" || heap => method(SelfKind::Exclusive, option(element())),
        "pop_front" | "pop_back" if ty == "VecDeque" => method(SelfKind::Exclusive, option(element())),
        "get" if map => method(SelfKind::Shared, option(Ty::shared(second()))),
        "get" if matches!(ty, "HashSet" | "BTreeSet" | "VecDeque") => {
            method(SelfKind::Shared, option(Ty::shared(element())))
        }
        // An index gives an element, and a range gives a slice.
        "get" if ty == "Vec" => method(SelfKind::Shared, option(Ty::Unknown)),
        "get_mut" if map => method(SelfKind::Exclusive, option(exclusive(second()))),
        "get_mut" if list => method(SelfKind::Exclusive, option(Ty::Unknown)),
        "find" | "rfind" if string => method(SelfKind::Shared, option(Ty::std("usize"))),
        "strip_prefix" | "strip_suffix" if string => method(SelfKind::Shared, option(Ty::shared(Ty::std("str")))),
        "parse" if string => method(SelfKind::Shared, result(Ty::Unknown, Ty::Unknown)),
        "then" | "then_some" if ty == "bool" => method(SelfKind::Value, option(Ty::Unknown)),
        "checked_add" | "checked_sub" | "checked_mul" | "checked_div" | "checked_rem" | "checked_pow" if integer => {
            method(SelfKind::Value, option(own.clone()))
        }
        "ok" if ty == "Result" => method(SelfKind::Value, option(element())),
        "err" if ty == "Result" => method(SelfKind::Value, option(second())),
        "enumerate" if iterator => adapter(items(Ty::Tuple(vec![Ty::std("usize"), element()]))),
        "zip" if iterator => adapter(items(Ty::Tuple(vec![element(), Ty::Unknown]))),
        // The item depends on an argument or on a trait of the item.
        "map" | "filter_map" | "flat_map" | "flatten" | "map_while" | "scan" if iterator => adapter(items(Ty::Unknown)),
        "rev" | "skip" | "take" | "peekable" | "filter" | "skip_while" | "take_while" | "step_by" | "fuse"
        | "inspect" | "chain" | "cycle" | "by_ref"
            if iterator =>
        {
            adapter(items(element()))
        }
        "cloned" | "copied" if iterator || ty == "Option" => match element() {
            Ty::Ref(false, item) if iterator => adapter(items(*item)),
            Ty::Ref(false, item) => method(SelfKind::Value, option(*item)),
            _ => None,
        },
        "next" | "next_back" | "last" | "max" | "min" | "max_by" | "min_by" | "max_by_key" | "min_by_key" | "nth"
        | "find" | "rfind" | "reduce"
            if iterator =>
        {
            adapter(option(element()))
        }
        "find_map" if iterator => adapter(option(Ty::Unknown)),
        "peek" if iterator => adapter(option(Ty::shared(element()))),
        "peek" if heap => method(SelfKind::Shared, option(Ty::shared(element()))),
        "front" | "back" if ty == "VecDeque" => method(SelfKind::Shared, option(Ty::shared(element()))),
        "count" if iterator => adapter(Ty::std("usize")),
        "position" | "rposition" if iterator => adapter(option(Ty::std("usize"))),
        "any" | "all" if iterator => adapter(Ty::std("bool")),
        "first" | "last" if ty == "Vec" => method(SelfKind::Shared, Ty::Std("Option", vec![Ty::shared(element())])),
        "as_slice" if ty == "Vec" && !matches!(own, Ty::Slice(_)) => {
            method(SelfKind::Shared, Ty::shared(Ty::Slice(Box::new(element()))))
        }
        "to_vec" if ty == "Vec" => method(SelfKind::Shared, Ty::Std("Vec", vec![element()])),
        "as_str" if ty == "String" => method(SelfKind::Shared, Ty::shared(Ty::std("str"))),
        "as_bytes" if string => method(SelfKind::Shared, Ty::shared(Ty::Slice(Box::new(Ty::std("u8"))))),
        "trim" | "trim_start" | "trim_end" if string => method(SelfKind::Shared, Ty::shared(Ty::std("str"))),
        "to_lowercase" | "to_uppercase" if string => method(SelfKind::Shared, Ty::std("String")),
        "clear" if ty == "String" || list || keyed || heap => method(SelfKind::Exclusive, Ty::Tuple(Vec::new())),
        "push_str" if ty == "String" => method(SelfKind::Exclusive, Ty::Tuple(Vec::new())),
        "as_path" if ty == "PathBuf" => method(SelfKind::Shared, Ty::shared(Ty::std("Path"))),
        "to_path_buf" | "join" | "with_extension" | "with_file_name" if path => {
            method(SelfKind::Shared, Ty::std("PathBuf"))
        }
        "file_name" | "file_stem" | "extension" if path => {
            method(SelfKind::Shared, option(Ty::shared(Ty::std("OsStr"))))
        }
        "parent" if path => method(SelfKind::Shared, option(Ty::shared(Ty::std("Path")))),
        "to_str" if path || os => method(SelfKind::Shared, option(Ty::shared(Ty::std("str")))),
        "to_string_lossy" if path || os => method(SelfKind::Shared, Ty::Std("Cow", vec![Ty::std("str")])),
        "exists" | "is_file" | "is_dir" | "is_symlink" | "is_absolute" | "is_relative" if path => {
            method(SelfKind::Shared, Ty::std("bool"))
        }
        "metadata" if path || ty == "File" => method(SelfKind::Shared, status()),
        "symlink_metadata" if path => method(SelfKind::Shared, status()),
        "permissions" if ty == "Metadata" => method(SelfKind::Shared, Ty::std("Permissions")),
        "get" if ty == "NonZero" => method(SelfKind::Value, element()),
        "leading_zeros" | "trailing_zeros" | "ilog2" | "ilog10" if ty == "NonZero" => {
            method(SelfKind::Value, Ty::std("u32"))
        }
        "is_power_of_two" | "is_positive" | "is_negative" if ty == "NonZero" => {
            method(SelfKind::Value, Ty::std("bool"))
        }
        "as_os_str" if path || ty == "OsString" => method(SelfKind::Shared, Ty::shared(Ty::std("OsStr"))),
        "to_os_string" if os => method(SelfKind::Shared, Ty::std("OsString")),
        "as_c_str" if ty == "CString" => method(SelfKind::Shared, Ty::shared(Ty::std("CStr"))),
        "is_some" | "is_none" if ty == "Option" => method(SelfKind::Shared, Ty::std("bool")),
        "is_ok" | "is_err" if ty == "Result" => method(SelfKind::Shared, Ty::std("bool")),
        "contains" if string || list || matches!(ty, "HashSet" | "BTreeSet") => {
            method(SelfKind::Shared, Ty::std("bool"))
        }
        "contains_key" if map => method(SelfKind::Shared, Ty::std("bool")),
        "contains" | "is_empty" if matches!(ty, "Range" | "RangeInclusive") => {
            method(SelfKind::Shared, Ty::std("bool"))
        }
        "starts_with" | "ends_with" if string || ty == "Vec" || path => method(SelfKind::Shared, Ty::std("bool")),
        "unwrap" | "expect" | "unwrap_or" | "unwrap_or_else" | "unwrap_or_default" | "unwrap_unchecked" if wrapper => {
            method(SelfKind::Value, element())
        }
        "unwrap_err" | "expect_err" if ty == "Result" => method(SelfKind::Value, second()),
        "is_some_and" | "is_none_or" if ty == "Option" => method(SelfKind::Value, Ty::std("bool")),
        "is_ok_and" | "is_err_and" if ty == "Result" => method(SelfKind::Value, Ty::std("bool")),
        "filter" | "xor" | "or" | "or_else" | "inspect" if ty == "Option" => method(SelfKind::Value, own.clone()),
        // A part of the result depends on an argument.
        "map" | "and" | "and_then" if ty == "Option" => method(SelfKind::Value, option(Ty::Unknown)),
        "map" | "and" | "and_then" if ty == "Result" => method(SelfKind::Value, result(Ty::Unknown, second())),
        "map_err" | "or" | "or_else" if ty == "Result" => method(SelfKind::Value, result(element(), Ty::Unknown)),
        "map_or" | "map_or_else" if wrapper => method(SelfKind::Value, Ty::Unknown),
        "ok_or" | "ok_or_else" if ty == "Option" => method(SelfKind::Value, result(element(), Ty::Unknown)),
        // `ToString` is a trait of the prelude.
        "to_string" if string => Some(Standard {
            kind: SelfKind::Shared,
            inherent: false,
            result: Ty::std("String"),
        }),
        _ => None,
    }
}

/// The types of the expressions of one function.
#[derive(Debug)]
pub struct Typed<'t, 'a> {
    types: &'t Types<'a>,
    function: SyntaxNode<'a>,
    /// The implementation or the trait that holds the function directly.
    owner: Option<SyntaxNode<'a>>,
    scope: Scope<'a>,
    locals: Locals,
    /// The items in the body. Their code has other locals and another `self`, so it has no types here.
    inner: Vec<Range<usize>>,
    /// Each block of the body that holds items, the innermost last, with the start of one of those items. The
    /// block is a scope of its own for names.
    blocks: Vec<(Range<usize>, usize)>,
}

impl<'t, 'a> Typed<'t, 'a> {
    /// The types of the function item at `range` in the file with index `file`. A function without module facts or
    /// with a partial walk of its locals has none.
    #[must_use]
    pub fn of(types: &'t Types<'a>, file: usize, range: &Range<usize>) -> Option<Self> {
        let function = *types.items.get(&(file, range.start))?;
        let locals = Locals::in_crate(function, types.facts, file);
        let body = child(function, N::Block)?;
        if locals.partial() {
            return None;
        }
        let inner: Vec<Range<usize>> = body
            .descendants()
            .filter(|n| n.kind() == N::Item)
            .map(|n| n.range())
            .collect();
        let mut blocks = Vec::new();
        for block in body.descendants().filter(|n| n.kind() == N::Block) {
            // A definition of a macro adds no name of a type or a value.
            let mut held = block
                .child_nodes()
                .filter(|c| c.kind() == N::Item && macro_name(*c).is_none())
                .peekable();
            let nested = |i: &Range<usize>| i.start < block.range().start && block.range().end <= i.end;
            if held.peek().is_some() && !inner.iter().any(nested) {
                // The module facts hold the scope of the block under each of its items, but a macro call has none.
                let keyed = held.find(|i| types.facts.item(file, *i).is_some())?;
                blocks.push((block.range(), keyed.range().start));
            }
        }
        // The item around the function is its implementation or its trait, when it holds the function directly.
        let owner = types
            .items
            .range((file, 0)..(file, function.range().start))
            .rev()
            .map(|(_, item)| *item)
            .find(|item| function.range().end <= item.range().end)
            .filter(|item| {
                (has(*item, "impl") || has(*item, "trait")) && item.child_nodes().any(|m| m.range() == function.range())
            });
        let mut scope = Scope {
            file,
            item: function.range().start,
            own: Ty::Unknown,
            params: Vec::new(),
        };
        if let Some(owner) = owner {
            scope.params = generics(owner)
                .into_iter()
                .map(|g| (g, Ty::Param(g.to_owned())))
                .collect();
            scope.own = if has(owner, "impl") {
                let own = owner.child_nodes().filter(|c| c.kind() == N::Type).last()?;
                let outer = Scope {
                    item: owner.range().start,
                    ..scope.clone()
                };
                types.lower(own, &outer, DEPTH)
            } else {
                Ty::Param("Self".to_owned())
            };
        }
        scope
            .params
            .extend(generics(function).into_iter().map(|g| (g, Ty::Param(g.to_owned()))));
        Some(Self {
            types,
            function,
            owner,
            scope,
            locals,
            inner,
            blocks,
        })
    }

    // The start of the definition whose scope names a path at this offset: an item of the innermost block with
    // items around the offset, else the function.
    fn key(&self, at: usize) -> usize {
        let block = self.blocks.iter().rev().find(|(block, _)| block.contains(&at));
        block.map_or(self.scope.item, |(_, item)| *item)
    }

    // The scope of the function for a type or a path at this offset.
    fn here(&self, at: usize) -> Cow<'_, Scope<'a>> {
        let item = self.key(at);
        if item == self.scope.item {
            Cow::Borrowed(&self.scope)
        } else {
            Cow::Owned(Scope {
                item,
                ..self.scope.clone()
            })
        }
    }

    // The node of the function with the range and the kind of `node`, outside each item of the body.
    fn own(&self, node: SyntaxNode<'_>) -> Option<SyntaxNode<'a>> {
        let range = node.range();
        if self.inner.iter().any(|i| i.start <= range.start && range.end <= i.end) {
            return None;
        }
        self.node(&range, Some(node.kind()))
    }

    /// The definitions of the crate that hold the function.
    #[must_use]
    pub fn types(&self) -> &'t Types<'a> {
        self.types
    }

    /// The result type that the function states, or the unit type.
    #[must_use]
    pub fn result(&self) -> Ty {
        child(self.function, N::Type).map_or_else(|| Ty::Tuple(Vec::new()), |t| self.types.lower(t, &self.scope, DEPTH))
    }

    /// The type of an expression of the function. `None` when a part of the type at its top is unknown.
    #[must_use]
    pub fn ty(&self, expr: SyntaxNode<'_>) -> Option<Ty> {
        let expr = self.own(expr)?;
        Some(self.typed(expr, DEPTH)).filter(|t| *t != Ty::Unknown)
    }

    // The first node of the function that spans `range` exactly, with this kind when one is given.
    fn node(&self, range: &Range<usize>, kind: Option<N>) -> Option<SyntaxNode<'a>> {
        let mut at = self.function;
        // Each step enters a child, so the depth of the tree bounds the loop.
        loop {
            if at.range() == *range && kind.is_none_or(|k| at.kind() == k) {
                return Some(at);
            }
            at = at
                .child_nodes()
                .find(|c| c.range().start <= range.start && range.end <= c.range().end)?;
        }
    }

    // The nodes from the function down to the parent of `expr`.
    fn above(&self, expr: SyntaxNode<'a>) -> Vec<SyntaxNode<'a>> {
        let (mut chain, mut at) = (Vec::new(), self.function);
        while (at.kind(), at.range()) != (expr.kind(), expr.range()) {
            chain.push(at);
            let Some(next) = at
                .child_nodes()
                .find(|c| c.range().start <= expr.range().start && expr.range().end <= c.range().end)
            else {
                return Vec::new();
            };
            at = next;
        }
        chain
    }

    fn typed(&self, expr: SyntaxNode<'a>, depth: usize) -> Ty {
        let Some(depth) = depth.checked_sub(1) else {
            return Ty::Unknown;
        };
        let source = text(expr);
        let parts: Vec<_> = expr.child_nodes().collect();
        match expr.kind() {
            N::Literal => literal(source),
            N::Path => self.path(expr, depth),
            N::Aggregate if source.starts_with('(') => match parts.as_slice() {
                [inner] if !has(expr, ",") => self.typed(*inner, depth),
                all => Ty::Tuple(all.iter().map(|p| self.settled(*p, depth)).collect()),
            },
            N::Aggregate if source.starts_with('[') => {
                let element = parts.first().map_or(Ty::Unknown, |p| self.settled(*p, depth));
                let length = if has(expr, ";") {
                    parts.get(1).and_then(|n| count(*n))
                } else {
                    u128::try_from(parts.len()).ok()
                };
                Ty::Array(Box::new(element), length)
            }
            N::Aggregate => match parts.first() {
                Some(path) if path.kind() == N::Path && has(expr, "{") => {
                    self.constructed(*path).map_or(Ty::Unknown, |(ty, _)| ty)
                }
                _ => Ty::Unknown,
            },
            N::Prefix => {
                let Some(inner) = parts.last() else { return Ty::Unknown };
                let operator = source
                    .get(..inner.range().start - expr.range().start)
                    .map_or("", str::trim);
                let operand = self.typed(*inner, depth);
                match operator {
                    "&" => Ty::shared(operand),
                    "&mut" => Ty::Ref(true, Box::new(operand)),
                    "*" => self.types.deref(&operand, depth),
                    "-" | "!" if matches!(&operand, Ty::Std(p, _) if PRIMITIVES.contains(p)) => operand,
                    _ => Ty::Unknown,
                }
            }
            // A range with a start gives items. Its item has the type of a bound.
            N::Range => {
                let name = match parts.as_slice() {
                    [_, operator, _] if text(*operator) == "..=" => "RangeInclusive",
                    [_, _, _] => "Range",
                    [_, operator] if operator.kind() == N::Operator => "RangeFrom",
                    _ => return Ty::Unknown,
                };
                let mut bounds = parts.iter().map(|bound| self.typed(*bound, depth));
                let item = bounds.find(|t| matches!(t, Ty::Std(p, _) if PRIMITIVES.contains(p)));
                Ty::Std(name, vec![item.unwrap_or(Ty::Unknown)])
            }
            N::Binary => match parts.as_slice() {
                [a, operator, b] => match text(*operator) {
                    "as" if b.kind() == N::Type => self.types.lower(*b, &self.here(b.range().start), depth),
                    "==" | "!=" | "<" | ">" | "<=" | ">=" | "&&" | "||" => Ty::std("bool"),
                    // A number literal without a suffix takes the type of the other operand.
                    "+" | "-" | "*" | "/" | "%" | "&" | "|" | "^" => {
                        let (left, right) = (self.typed(*a, depth), self.typed(*b, depth));
                        let number = |t: &Ty| matches!(t, Ty::Std(p, _) if PRIMITIVES.contains(p) && !matches!(*p, "str" | "char"));
                        match (number(&left), number(&right)) {
                            (true, _) if left == right || unsuffixed(*b) => left,
                            (false, true) if unsuffixed(*a) => right,
                            _ => Ty::Unknown,
                        }
                    }
                    // A shift has the type of its left operand.
                    "<<" | ">>" => match self.typed(*a, depth) {
                        Ty::Std(p, _) if INTEGERS.contains(&p) => Ty::std(p),
                        _ => Ty::Unknown,
                    },
                    // An assignment, also a compound one.
                    assignment if assignment.ends_with('=') => Ty::Tuple(Vec::new()),
                    _ => Ty::Unknown,
                },
                _ => Ty::Unknown,
            },
            N::Postfix => self.postfix(expr, &parts, depth),
            // The value of a block is its last expression without `;`.
            N::Block => match self.tail(&parts) {
                Some(last) if last.kind() == N::Statement && !text(last).ends_with(';') && !has(last, "let") => {
                    last.child_nodes().last().map_or(Ty::Unknown, |v| self.typed(v, depth))
                }
                // A block that can end without a value has the unit type. One that never ends takes each type.
                _ if !self.endless(expr) => Ty::Tuple(Vec::new()),
                _ => Ty::Unknown,
            },
            // The `for` of a closure such as `for<'a> |x: &'a u8| -> u8 { *x }` binds its lifetimes.
            N::Expression if (has(expr, "for") || has(expr, "while")) && !has(expr, "|") => Ty::Tuple(Vec::new()),
            N::Expression if has(expr, "unsafe") && parts.len() == 1 => self.typed(parts[0], depth),
            N::Expression if has(expr, "match") || has(expr, "if") => {
                // The branches: each arm of `match` after its value, or the blocks of `if`.
                let matched = has(expr, "match");
                let branches: Vec<_> = parts
                    .iter()
                    .skip(usize::from(matched))
                    .filter(|p| !matches!(p.kind(), N::Pattern | N::Condition | N::Attribute))
                    .collect();
                // An `if` without `else` has the unit type.
                if !matched && branches.len() < 2 {
                    return Ty::Tuple(Vec::new());
                }
                // The first branch that stays in the expression gives the type. A later branch gives it when its
                // type takes no coercion.
                let (mut first, mut unread) = (true, false);
                let (mut unit, mut loose) = (None, None);
                for branch in branches {
                    let ty = self.typed(*branch, depth);
                    if ty == Ty::Tuple(Vec::new()) {
                        // Another branch with a value shows that control never reaches the end of this one.
                        unit = unit.or(Some(*branch));
                        continue;
                    }
                    let plain = !matches!(ty, Ty::Unknown | Ty::Ref(..) | Ty::Std("Box" | "Rc" | "Arc", _));
                    if ty == Ty::Std("Option", vec![Ty::Unknown]) {
                        // Another branch can state the type in the `Option`.
                        loose = loose.or(Some(ty));
                    } else if plain || (first && ty != Ty::Unknown) {
                        return ty;
                    }
                    first &= leaves(*branch);
                    unread |= !leaves(*branch);
                }
                if let Some(branch) = unit.filter(|_| loose.is_none())
                    && !(unread && self.unread(branch, depth))
                {
                    return Ty::Tuple(Vec::new());
                }
                loose.unwrap_or(Ty::Unknown)
            }
            // A macro of the standard prelude, unless the crate defines or imports a macro of that name.
            N::Expression
                if child(expr, N::TokenTree).is_some()
                    && parts.first().is_some_and(|p| {
                        p.kind() == N::Path
                            && text(*p) != "vec"
                            && !self.types.macros.contains(text(*p))
                            && self.free(text(*p), false, expr.range().start)
                    }) =>
            {
                let name = parts.first().map_or("", |p| text(*p));
                match VALUE_MACROS.iter().find(|(macro_name, _, _)| *macro_name == name) {
                    Some((_, true, ty)) => Ty::shared(Ty::std(ty)),
                    Some((_, false, ty)) => Ty::std(ty),
                    None if name == "option_env" => Ty::Std("Option", vec![Ty::shared(Ty::std("str"))]),
                    None if UNIT_MACROS.contains(&name) => Ty::Tuple(Vec::new()),
                    None => Ty::Unknown,
                }
            }
            // `vec!` gives a `Vec`, unless the crate defines or imports a macro of that name. A literal that forms the
            // first element alone gives the type of the elements.
            N::Expression
                if parts.first().is_some_and(|p| p.kind() == N::Path && text(*p) == "vec")
                    && !self.types.macros.contains("vec")
                    && self.vec(expr.range().start) =>
            {
                let Some(group) = child(expr, N::TokenTree) else {
                    return Ty::Unknown;
                };
                let mut tokens = words(group).skip(1);
                let element = match (tokens.next(), tokens.next()) {
                    (Some((Kind::Literal(_) | Kind::Keyword, value)), Some((_, "," | ";" | "]"))) => literal(value),
                    // The name of a struct before its fields.
                    (Some((Kind::Ident, name)), Some((_, "," | ";" | "]"))) if fielded(group) => {
                        self.owner(expr.range().start, &[name])
                    }
                    _ => Ty::Unknown,
                };
                Ty::Std("Vec", vec![element])
            }
            _ => Ty::Unknown,
        }
    }

    // The last statement of a block in this build.
    fn tail(&self, statements: &[SyntaxNode<'a>]) -> Option<SyntaxNode<'a>> {
        let removed = |s: SyntaxNode<'_>| self.types.facts.active(self.scope.file, &s.range()) == Some(false);
        statements.iter().rev().copied().find(|s| !removed(*s))
    }

    // Whether a block can stop control before its end: it holds a jump, a `loop`, a panic macro, a macro with an unknown
    // expansion, or a call of a function that never returns. The answer is also yes when only one branch does that.
    fn endless(&self, block: SyntaxNode<'a>) -> bool {
        block.descendants_pruned(|k| k == N::Item).any(|n| match n.kind() {
            N::Expression if child(n, N::TokenTree).is_some() => !self.passes(n),
            N::Expression => leaves(n) || has(n, "loop"),
            N::Postfix => n
                .child_nodes()
                .next()
                .filter(|p| p.kind() == N::Path)
                .is_some_and(|path| {
                    let last = segments(path).and_then(|(names, _)| names.last().copied());
                    matches!(
                        last,
                        Some("exit" | "abort" | "panic_any" | "resume_unwind" | "unreachable_unchecked")
                    ) || self
                        .callee(path)
                        .is_some_and(|c| child(c.item, N::Type).is_some_and(|t| text(t) == "!"))
                }),
            _ => false,
        })
    }

    // Whether a macro call of the standard prelude gives control back, as far as its arguments hold no jump.
    fn passes(&self, call: SyntaxNode<'a>) -> bool {
        let name = child(call, N::Path).map_or("", text);
        (UNIT_MACROS.contains(&name)
            || VALUE_MACROS.iter().any(|(known, _, _)| *known == name)
            || matches!(name, "dbg" | "format_args" | "option_env" | "vec" | "write" | "writeln"))
            && !self.types.macros.contains(name)
            && (self.free(name, false, call.range().start) || name == "vec" && self.vec(call.range().start))
            && !words(call).any(|(_, w)| {
                matches!(
                    w,
                    "return" | "break" | "continue" | "panic" | "todo" | "unimplemented" | "unreachable"
                )
            })
    }

    // Whether a statement of a block calls a function whose result is unknown. Such a function can have the type `!`.
    fn unread(&self, block: SyntaxNode<'a>, depth: usize) -> bool {
        block
            .descendants_pruned(|k| k == N::Item)
            .filter(|s| s.kind() == N::Statement && text(*s).ends_with(';'))
            .filter_map(|s| s.child_nodes().last())
            .any(|v| v.kind() == N::Postfix && text(v).ends_with(')') && self.typed(v, depth) == Ty::Unknown)
    }

    // The type of a part that its place can coerce, such as an argument of `Some` or a part of a tuple. A reference
    // there can take the type that the place expects, so it has no type of its own. One to an unsized type keeps it.
    fn settled(&self, expr: SyntaxNode<'a>, depth: usize) -> Ty {
        match self.typed(expr, depth) {
            Ty::Ref(false, target)
                if matches!(*target, Ty::Slice(_) | Ty::Std("str" | "Path" | "OsStr" | "CStr", _)) =>
            {
                Ty::Ref(false, target)
            }
            Ty::Ref(..) => Ty::Unknown,
            other => other,
        }
    }

    // Whether a name at this offset names its item of the standard prelude. A struct with the name of a value gives it a
    // constructor.
    fn free(&self, name: &str, value: bool, at: usize) -> bool {
        let named = |value| self.types.facts.named(self.scope.file, self.key(at), &[name], value);
        prelude(named(value).as_ref(), name) && (!value || prelude(named(false).as_ref(), name))
    }

    // Whether `vec` at this offset names the macro of the standard library: nothing binds it, or the module that
    // exports the macro, as `use alloc::vec;` imports both.
    fn vec(&self, at: usize) -> bool {
        match self.types.facts.named(self.scope.file, self.key(at), &["vec"], false) {
            Some(Named::Free | Named::Glob(true)) => true,
            Some(Named::Foreign(whole)) => whole == "alloc::vec" || whole == "std::vec",
            _ => false,
        }
    }

    // The type of `self`, a local, a constant, a static, a unit struct or a variant without fields.
    fn path(&self, expr: SyntaxNode<'a>, depth: usize) -> Ty {
        if text(expr) == "self" {
            return self.receiver();
        }
        if let Some(local) = self.locals.at(expr.range().start).and_then(|i| self.locals.get(i)) {
            let ty = self.binding(local, depth);
            if ty == Ty::Unknown && self.types.facts.expansion().is_some() && self.array_index(local) {
                return Ty::std("usize");
            }
            return ty;
        }
        let Some((names, arguments)) = segments(expr) else {
            return Ty::Unknown;
        };
        if names == ["None"] && self.free("None", true, expr.range().start) {
            let stated = arguments.and_then(|a| child(a, N::Type));
            let value = stated.map_or(Ty::Unknown, |t| self.types.lower(t, &self.here(t.range().start), depth));
            return Ty::Std("Option", vec![value]);
        }
        if arguments.is_some() {
            return Ty::Unknown;
        }
        if let [owner, constant] = names.as_slice()
            && let Some(primitive) = PRIMITIVES.iter().find(|p| *p == owner)
            && self.free(owner, false, expr.range().start)
        {
            return match *constant {
                "MAX" | "MIN" | "EPSILON" | "INFINITY" | "NEG_INFINITY" | "NAN" | "MIN_POSITIVE" => Ty::std(primitive),
                "BITS" => Ty::std("u32"),
                _ => Ty::Unknown,
            };
        }
        self.stated(expr.range().start, &names, depth)
            .or_else(|| self.unit(expr))
            .unwrap_or(Ty::Unknown)
    }

    // The type of a path that names a unit struct or a variant without fields.
    fn unit(&self, path: SyntaxNode<'a>) -> Option<Ty> {
        let (own, variant) = self.constructed(path)?;
        let (_, item) = self.types.declaration(&own)?;
        let definition = match variant {
            Some(name) => item
                .child_nodes()
                .find(|v| v.kind() == N::Field && named(*v) == Some(name))?,
            None => item,
        };
        (!has(definition, "(") && !has(definition, "{")).then_some(own)
    }

    // In compiler-validated code an integer that directly indexes an array must be usize.
    // Require a literal array initializer. A user-defined Index implementation proves nothing.
    fn array_index(&self, local: &Local) -> bool {
        if local.ty.is_some() {
            return false;
        }
        let integer = |n| count(n).is_some() && unsuffixed(n);
        let numeric = if let Some(value) = &local.value {
            self.node(value, None).is_some_and(integer)
        } else if let Some(iterator) = &local.iterator {
            self.node(iterator, Some(N::Range)).is_some_and(|range| {
                let mut bounds = range.child_nodes().filter(|n| n.kind() != N::Operator);
                bounds.next().is_some_and(integer) && bounds.all(integer)
            })
        } else {
            false
        };
        if !numeric {
            return false;
        }
        let Some(index) = self.locals.at(local.name.start) else {
            return false;
        };
        self.locals.names(index).any(|use_site| {
            let Some(path) = self.node(&use_site, Some(N::Path)) else {
                return false;
            };
            let Some(parent) = self
                .above(path)
                .last()
                .copied()
                .filter(|p| p.kind() == N::Postfix && has(*p, "["))
            else {
                return false;
            };
            let mut children = parent.child_nodes();
            let Some(base) = children.next().filter(|b| b.kind() == N::Path) else {
                return false;
            };
            if children.next().is_none_or(|i| i.range() != use_site) {
                return false;
            }
            let Some(array) = self.locals.at(base.range().start).and_then(|i| self.locals.get(i)) else {
                return false;
            };
            array.ty.is_none()
                && array
                    .value
                    .as_ref()
                    .and_then(|v| self.node(v, Some(N::Aggregate)))
                    .is_some_and(|a| text(a).starts_with('['))
        })
    }

    // The type of `self`.
    fn receiver(&self) -> Ty {
        let kind = self
            .function
            .child_nodes()
            .find(|c| c.kind() == N::Parameter)
            .and_then(SelfKind::of);
        match kind {
            Some(SelfKind::Value) => self.scope.own.clone(),
            Some(SelfKind::Shared) => Ty::shared(self.scope.own.clone()),
            Some(SelfKind::Exclusive) => Ty::Ref(true, Box::new(self.scope.own.clone())),
            None => Ty::Unknown,
        }
    }

    // The type of a local: its stated type, its value or the value that its pattern takes.
    fn binding(&self, local: &Local, depth: usize) -> Ty {
        if let Some(stated) = &local.ty {
            let stated = self.node(stated, Some(N::Type));
            return stated.map_or(Ty::Unknown, |t| self.types.lower(t, &self.here(t.range().start), depth));
        }
        match &local.value {
            Some(value) => self.node(value, None).map_or(Ty::Unknown, |v| self.typed(v, depth)),
            None => self.bound(&local.name, depth),
        }
    }

    // The stated type of the constant or the static of the crate that a path names at byte `at`.
    fn stated(&self, at: usize, names: &[&str], depth: usize) -> Option<Ty> {
        let Some(Named::Local(file, start)) = self.types.facts.named(self.scope.file, self.key(at), names, true) else {
            return None;
        };
        let scope = Scope {
            file,
            item: start,
            own: Ty::Unknown,
            params: Vec::new(),
        };
        let item = *self.types.items.get(&(file, start))?;
        ((has(item, "const") || has(item, "static")) && !has(item, "fn"))
            .then(|| child(item, N::Type).map_or(Ty::Unknown, |t| self.types.lower(t, &scope, depth)))
    }

    // The type of a name that a pattern binds, from the type of the value that the pattern takes: the value or the
    // stated type of a `let`, the value of an `if let` or a `while let`, the value of a `match`, the item of a `for`
    // loop or the stated type of a parameter. A pattern that is no binding and no `&` pattern looks through each
    // reference of its value, and its names then bind by reference, as the language states.
    fn bound(&self, name: &Range<usize>, depth: usize) -> Ty {
        // The patterns from the outermost one down to the one that holds the name.
        let mut chain = vec![self.function];
        // Each step enters a child, so the depth of the tree bounds the loop.
        while let Some(next) = chain.last().and_then(|at| {
            at.child_nodes()
                .find(|c| c.range().start <= name.start && name.end <= c.range().end)
        }) {
            chain.push(next);
        }
        if chain.last().is_some_and(|n| n.kind() == N::Path) {
            chain.pop();
        }
        let first = chain
            .iter()
            .rposition(|n| !matches!(n.kind(), N::Pattern | N::PatternField))
            .map_or(0, |i| i + 1);
        let (Some(context), Some(patterns)) = (first.checked_sub(1).and_then(|i| chain.get(i)), chain.get(first..))
        else {
            return Ty::Unknown;
        };
        let Some(top) = patterns.first() else {
            return Ty::Unknown;
        };
        let parts: Vec<_> = context.child_nodes().collect();
        let stated = child(*context, N::Type).map(|t| self.types.lower(t, &self.here(t.range().start), depth));
        let mut ty = match (context.kind(), parts.as_slice()) {
            (N::Statement, [_, value, ..]) if has(*context, "let") => {
                stated.unwrap_or_else(|| self.typed(*value, depth))
            }
            (N::Let, [_, value]) => self.typed(*value, depth),
            (N::Expression, [value, ..]) if has(*context, "match") && value.range() != top.range() => {
                self.typed(*value, depth)
            }
            (N::Expression, [_, iterator, ..]) if has(*context, "for") => self.item(*iterator, depth),
            (N::Parameter, _) => {
                stated.unwrap_or_else(|| self.closure_parameter(chain.get(..first).unwrap_or_default(), depth))
            }
            _ => Ty::Unknown,
        };
        // `None` binds by value. `Some(true)` binds by `&mut`.
        let mut mode: Option<bool> = None;
        for (i, pattern) in patterns.iter().enumerate() {
            let Some(next) = patterns.get(i + 1) else {
                let by_reference = has(*pattern, "ref");
                return match (by_reference, mode) {
                    (true, None) => Ty::Ref(has(*pattern, "mut"), Box::new(ty)),
                    (false, None) => ty,
                    (false, Some(mutable)) => Ty::Ref(mutable, Box::new(ty)),
                    (true, Some(_)) => Ty::Unknown,
                };
            };
            let source = text(*pattern);
            let inside: Vec<_> = pattern.child_nodes().collect();
            // The place of the next pattern among the parts before a `..`.
            let place = |list: &[SyntaxNode<'a>]| {
                let at = list.iter().position(|k| k.range() == next.range())?;
                list.get(..at)?.iter().all(|k| text(*k) != "..").then_some(at)
            };
            let passes = pattern.kind() == N::PatternField
                || has(*pattern, "|")
                || has(*pattern, "@")
                || (source.starts_with('(') && inside.len() == 1 && !has(*pattern, ","));
            if passes {
                continue;
            }
            if source.starts_with('&') {
                ty = match (ty, mode) {
                    (Ty::Ref(_, inner), None) => *inner,
                    _ => return Ty::Unknown,
                };
                continue;
            }
            while let Ty::Ref(mutable, inner) = ty {
                mode = Some(mutable && mode.unwrap_or(true));
                ty = *inner;
            }
            let head = inside.first().filter(|k| k.kind() == N::Path);
            // The last name of the path names the variant of an enum.
            let variant = head.and_then(|path| text(*path).rsplit("::").next()).map(str::trim);
            ty = match (head, &ty) {
                (None, Ty::Tuple(tuple)) if source.starts_with('(') => place(&inside)
                    .and_then(|at| tuple.get(at))
                    .cloned()
                    .unwrap_or(Ty::Unknown),
                (Some(_), Ty::Local(..)) if next.kind() == N::PatternField => {
                    named(*next).map_or(Ty::Unknown, |field| self.types.field(&ty, variant, field, depth))
                }
                (Some(_), Ty::Local(..)) => inside
                    .get(1..)
                    .and_then(place)
                    .map_or(Ty::Unknown, |at| self.types.field(&ty, variant, &at.to_string(), depth)),
                (Some(path), Ty::Std(owner, args)) if inside.len() == 2 => {
                    let at = match (*owner, text(*path)) {
                        ("Option", "Some") | ("Result", "Ok") => Some(0),
                        ("Result", "Err") => Some(1),
                        _ => None,
                    };
                    at.filter(|_| self.free(text(*path), true, path.range().start))
                        .and_then(|at| args.get(at))
                        .cloned()
                        .unwrap_or(Ty::Unknown)
                }
                _ => Ty::Unknown,
            };
            if ty == Ty::Unknown {
                return ty;
            }
        }
        Ty::Unknown
    }

    // The type of the items of a `for` loop over an expression: a range, a standard sequence or its `iter()`.
    fn item(&self, iterator: SyntaxNode<'a>, depth: usize) -> Ty {
        let Some(depth) = depth.checked_sub(1) else {
            return Ty::Unknown;
        };
        let element = |own: &Ty| match own {
            Ty::Slice(e) | Ty::Array(e, _) => Some((**e).clone()),
            Ty::Std("Vec" | "VecDeque", args) => args.first().cloned(),
            _ => None,
        };
        let own = self.typed(iterator, depth);
        if let Some(item) = own.items() {
            return item.clone();
        }
        match own {
            Ty::Ref(mutable, inner) => element(&inner).map_or(Ty::Unknown, |e| Ty::Ref(mutable, Box::new(e))),
            own @ (Ty::Array(..) | Ty::Std("Vec" | "VecDeque", _)) => element(&own).unwrap_or(Ty::Unknown),
            _ => Ty::Unknown,
        }
    }

    // The type of a parameter of a closure without a stated type, where the closure is an argument of a method of
    // `Iterator`, `Option` or `Result`. `above` ends with the call, the closure and the parameter.
    fn closure_parameter(&self, above: &[SyntaxNode<'a>], depth: usize) -> Ty {
        let [.., call, closure, parameter] = above else {
            return Ty::Unknown;
        };
        let (Some(name), Some(receiver)) = (crate::method_name(*call), call.method_receiver()) else {
            return Ty::Unknown;
        };
        let index = closure
            .child_nodes()
            .filter(|c| c.kind() == N::Parameter)
            .position(|c| c.range() == parameter.range());
        if !call.child_nodes().any(|c| c.range() == closure.range()) {
            return Ty::Unknown;
        }
        let own = self.typed(receiver, depth).peeled().clone();
        let iterator = own.items().is_some();
        let (owner, args) = match own {
            Ty::Std(_, args) if iterator => ("Iterator", args),
            Ty::Std(owner, args) => (owner, args),
            Ty::Slice(item) | Ty::Array(item, _) => ("Vec", vec![*item]),
            _ => return Ty::Unknown,
        };
        let Some(index) = index else { return Ty::Unknown };
        let value = || args.first().cloned().unwrap_or(Ty::Unknown);
        match (owner, name, index) {
            (
                "Iterator",
                "map" | "for_each" | "filter_map" | "flat_map" | "any" | "all" | "position" | "rposition" | "find_map"
                | "map_while",
                0,
            )
            | ("Iterator", "fold", 1)
            | ("Option", "map" | "and_then" | "map_or" | "map_or_else" | "is_some_and" | "is_none_or", 0)
            | ("Result", "map" | "and_then" | "is_ok_and", 0) => value(),
            (
                "Iterator",
                "filter" | "find" | "rfind" | "take_while" | "skip_while" | "inspect" | "max_by_key" | "min_by_key"
                | "partition",
                0,
            )
            | ("Iterator", "max_by" | "min_by", _)
            | (
                "Vec",
                "sort_by"
                | "sort_unstable_by"
                | "sort_by_key"
                | "sort_unstable_by_key"
                | "sort_by_cached_key"
                | "retain",
                _,
            )
            | ("Option", "filter" | "inspect", 0) => Ty::shared(value()),
            ("Result", "map_err" | "or_else" | "unwrap_or_else" | "is_err_and", 0) => {
                args.get(1).cloned().unwrap_or(Ty::Unknown)
            }
            _ => Ty::Unknown,
        }
    }

    fn postfix(&self, expr: SyntaxNode<'a>, parts: &[SyntaxNode<'a>], depth: usize) -> Ty {
        let Some(&first) = parts.first() else {
            return Ty::Unknown;
        };
        if let Some(name) = crate::method_name(expr) {
            let Some(receiver) = expr.method_receiver() else {
                return Ty::Unknown;
            };
            return self
                .method(&self.typed(receiver, depth), name, depth)
                .map_or(Ty::Unknown, |m| m.2);
        }
        let rest = text(expr)
            .get(first.range().end - expr.range().start..)
            .map_or("", str::trim_start);
        let base = || self.typed(first, depth);
        if rest.starts_with('(') {
            return self.call(first, parts, depth);
        }
        if rest == "?" {
            return match base() {
                Ty::Std("Option" | "Result", args) => args.first().cloned().unwrap_or(Ty::Unknown),
                _ => Ty::Unknown,
            };
        }
        if let Some(name) = rest.strip_prefix('.') {
            return self.types.reach(base(), name.trim(), depth);
        }
        if rest.starts_with('[') {
            let ranged = parts.get(1).is_some_and(|i| i.kind() == N::Range);
            return match (base().peeled(), ranged) {
                (Ty::Slice(e) | Ty::Array(e, _), true) => Ty::Slice(e.clone()),
                (Ty::Std("Vec", args), true) => Ty::Slice(Box::new(args.first().cloned().unwrap_or(Ty::Unknown))),
                (Ty::Std("String" | "str", _), true) => Ty::std("str"),
                (Ty::Slice(e) | Ty::Array(e, _), false) => (**e).clone(),
                (Ty::Std("Vec", args), false) => args.first().cloned().unwrap_or(Ty::Unknown),
                _ => Ty::Unknown,
            };
        }
        Ty::Unknown
    }

    // The function of the crate that a call path names: a function of a module, or an inherent function of a type.
    fn callee(&self, path: SyntaxNode<'a>) -> Option<Callee<'a>> {
        let (names, _) = segments(path)?;
        if let Some((name, prefix)) = names.split_last().filter(|(_, prefix)| !prefix.is_empty())
            && let Some(found) = self.types.member(&self.owner(path.range().start, prefix), name)
        {
            return Some(found);
        }
        let key = self.key(path.range().start);
        let Named::Local(file, start) = self.types.facts.named(self.scope.file, key, &names, true)? else {
            return None;
        };
        let item = *self.types.items.get(&(file, start))?;
        let module = self
            .types
            .facts
            .item(file, item)
            .is_some_and(|i| i.owner == Owner::Module);
        (has(item, "fn") && module).then(|| Callee {
            item,
            scope: Scope {
                file,
                item: start,
                own: Ty::Unknown,
                params: generics(item).into_iter().map(|g| (g, Ty::Unknown)).collect(),
            },
        })
    }

    // The struct, the union or the enum of the crate that the path of a constructor names, and the variant of the enum. The
    // arguments of the type are inferred, so each generic parameter is unknown. `Self` keeps its arguments.
    fn constructed(&self, path: SyntaxNode<'a>) -> Option<(Ty, Option<&'a str>)> {
        let (names, _) = segments(path)?;
        let (last, prefix) = names.split_last()?;
        // `Self` names the struct, and `Self::Name` a variant of the enum.
        let own = match &self.scope.own {
            Ty::Local(file, start, _) => self.types.items.get(&(*file, *start)),
            _ => None,
        };
        if names == ["Self"] {
            return own
                .filter(|i| has(**i, "struct"))
                .map(|_| (self.scope.own.clone(), None));
        }
        if *prefix == ["Self"] {
            let variant = |v: SyntaxNode<'a>| v.kind() == N::Field && named(v) == Some(*last);
            return own
                .filter(|i| has(**i, "enum") && i.child_nodes().any(variant))
                .map(|_| (self.scope.own.clone(), Some(*last)));
        }
        let key = self.key(path.range().start);
        let Named::Local(file, start) = self.types.facts.named(self.scope.file, key, &names, false)? else {
            return None;
        };
        match self.types.items.get(&(file, start)) {
            Some(item) => {
                (has(*item, "struct") || has(*item, "union")).then(|| (self.types.local(file, start, Vec::new()), None))
            }
            None => {
                let (f, s) = self.types.variant(file, start)?;
                Some((self.types.local(f, s, Vec::new()), Some(*last)))
            }
        }
    }

    // The type that the names before the last one of a path give at byte `at`: `Self`, a type of the crate, or a
    // standard type. The arguments of the type are unknown, but `Self` keeps its own.
    fn owner(&self, at: usize, names: &[&str]) -> Ty {
        if names == ["Self"] {
            return self.scope.own.clone();
        }
        match self.types.facts.named(self.scope.file, self.key(at), names, false) {
            Some(Named::Local(file, start))
                if self
                    .types
                    .items
                    .get(&(file, start))
                    .is_some_and(|i| has(*i, "struct") || has(*i, "enum") || has(*i, "union")) =>
            {
                self.types.local(file, start, Vec::new())
            }
            Some(Named::Foreign(whole)) => nonzero(&whole)
                .or_else(|| standard_name(&whole).map(Ty::std))
                .unwrap_or(Ty::Unknown),
            found => match names {
                [one] if prelude(found.as_ref(), one) => PRELUDE
                    .iter()
                    .chain(&PRIMITIVES)
                    .find(|p| *p == one)
                    .map_or(Ty::Unknown, |p| Ty::std(p)),
                _ => Ty::Unknown,
            },
        }
    }

    // The result of a call of a path: a function of the crate, a constructor of the crate, `Some`, or a standard
    // constructor.
    fn call(&self, path: SyntaxNode<'a>, parts: &[SyntaxNode<'a>], depth: usize) -> Ty {
        if path.kind() != N::Path {
            return Ty::Unknown;
        }
        if let Some(callee) = self.callee(path) {
            return self.types.result(&self.instance(callee, path, parts, depth), depth);
        }
        if let Some((ty, _)) = self.constructed(path) {
            return ty;
        }
        let Some((names, generics)) = segments(path) else {
            return self.stated_collection(path, depth);
        };
        let argument = || parts.get(1).map_or(Ty::Unknown, |a| self.settled(*a, depth));
        let at = path.range().start;
        // A type that the path states, as in `Ok::<u8, Error>(1)`. The argument gives the type for `_`.
        let stated = |index: usize| {
            let mut types = generics
                .into_iter()
                .flat_map(|g| g.child_nodes().filter(|t| t.kind() == N::Type));
            types
                .nth(index)
                .map_or(Ty::Unknown, |t| self.types.lower(t, &self.here(at), depth))
        };
        let part = |index: usize, holds: bool| match stated(index) {
            Ty::Unknown if holds => argument(),
            ty => ty,
        };
        match names.as_slice() {
            ["Some"] if self.free("Some", true, at) => Ty::Std("Option", vec![part(0, true)]),
            ["Ok"] if self.free("Ok", true, at) => Ty::Std("Result", vec![part(0, true), part(1, false)]),
            ["Err"] if self.free("Err", true, at) => Ty::Std("Result", vec![part(0, false), part(1, true)]),
            ["String", "new" | "from" | "with_capacity"] if self.free("String", false, at) => Ty::std("String"),
            ["Vec", constructor] if self.free("Vec", false, at) => collection("Vec", constructor, argument),
            ["Box", "new"] if self.free("Box", false, at) => Ty::Std("Box", vec![argument()]),
            // `T::default()` is the trait function, because `callee` found no function of the type with that name.
            [owner @ .., "default"] if !owner.is_empty() => match self.owner(at, owner) {
                ty @ Ty::Local(..) if self.types.implements(&ty, "default::Default") => ty,
                Ty::Std(name, _) if PRIMITIVES.contains(&name) && name != "str" => Ty::std(name),
                Ty::Std(name @ ("String" | "PathBuf" | "OsString" | "Duration"), _) => Ty::std(name),
                Ty::Std(name, _) => collection(name, "default", argument),
                _ => Ty::Unknown,
            },
            [.., "metadata" | "symlink_metadata"]
                if matches!(
                    self.types.facts.named(self.scope.file, self.key(at), &names, true),
                    Some(Named::Foreign(whole)) if whole.starts_with("std::fs::")
                ) =>
            {
                status()
            }
            [owner @ .., constructor] if !owner.is_empty() => {
                let named = match self.types.facts.named(self.scope.file, self.key(at), owner, false) {
                    Some(Named::Foreign(whole)) => standard_name(&whole),
                    _ => None,
                };
                if let [owner] = owner
                    && let Some(primitive) = PRIMITIVES.iter().copied().find(|p| p == owner)
                    && *constructor == "from"
                    && self.free(owner, false, at)
                {
                    return Ty::std(primitive);
                }
                if *constructor == "new"
                    && let Ty::Std("NonZero", args) = self.owner(at, owner)
                {
                    let integer = args.into_iter().next().unwrap_or_else(argument);
                    return Ty::Std("Option", vec![Ty::Std("NonZero", vec![integer])]);
                }
                // A path call of a method of the table passes the receiver first.
                if let Ty::Std(owner, _) = self.owner(at, owner)
                    && let Some(receiver) = parts.get(1).map(|r| self.typed(*r, depth))
                    && matches!(receiver.peeled(), Ty::Std(own, _) if *own == owner)
                    && let Some((_, true, result)) = self.method(&receiver, constructor, depth)
                {
                    return result;
                }
                match (named, *constructor) {
                    (Some("PathBuf"), "new" | "from") => Ty::std("PathBuf"),
                    (Some(name @ ("Path" | "OsStr")), "new") => Ty::shared(Ty::std(name)),
                    (Some("OsString"), "new" | "from") => Ty::std("OsString"),
                    (Some("CString"), "new") => Ty::Std("Result", vec![Ty::std("CString"), Ty::Unknown]),
                    (Some("CStr"), "from_bytes_with_nul" | "from_bytes_until_nul") => {
                        Ty::Std("Result", vec![Ty::shared(Ty::std("CStr")), Ty::Unknown])
                    }
                    // `Cow::from` of a reference to an unsized type borrows it.
                    (Some("Cow"), "from") => match parts.get(1).map(|a| self.typed(*a, depth)) {
                        Some(Ty::Ref(false, target))
                            if matches!(*target, Ty::Slice(_) | Ty::Std("str" | "Path" | "OsStr" | "CStr", _)) =>
                        {
                            Ty::Std("Cow", vec![*target])
                        }
                        _ => Ty::Unknown,
                    },
                    (Some(name @ ("Rc" | "Arc")), "new") => Ty::Std(name, vec![argument()]),
                    (Some("Duration"), "new" | "from_secs" | "from_millis" | "from_micros" | "from_nanos") => {
                        Ty::std("Duration")
                    }
                    (Some("Instant"), "now") => Ty::std("Instant"),
                    (Some("File"), "open" | "create" | "create_new") => {
                        Ty::Std("Result", vec![Ty::std("File"), Ty::Unknown])
                    }
                    (Some(name), constructor) => collection(name, constructor, argument),
                    _ => Ty::Unknown,
                }
            }
            _ => Ty::Unknown,
        }
    }

    // The function with the generic parameters that a call states: by the arguments of its path, or by the first value
    // for a parameter `x: T`.
    fn instance(
        &self,
        mut callee: Callee<'a>,
        path: SyntaxNode<'a>,
        parts: &[SyntaxNode<'a>],
        depth: usize,
    ) -> Callee<'a> {
        let names = generics(callee.item);
        let written: Vec<_> = segments(path)
            .and_then(|(_, arguments)| arguments)
            .into_iter()
            .flat_map(|g| g.child_nodes().filter(|a| a.kind() == N::Type))
            .collect();
        for (at, name) in names.iter().enumerate() {
            let stated = match written.get(at).filter(|_| written.len() == names.len()) {
                Some(ty) => self.types.lower(*ty, &self.here(ty.range().start), depth),
                None => {
                    let mut parameters = callee.item.child_nodes().filter(|c| c.kind() == N::Parameter);
                    let index = parameters.position(|p| child(p, N::Type).is_some_and(|t| text(t) == *name));
                    let value = index.and_then(|i| parts.get(i + 1));
                    value.map_or(Ty::Unknown, |v| self.settled(*v, depth))
                }
            };
            if let Some((_, ty)) = callee.scope.params.iter_mut().rev().find(|(n, _)| n == name) {
                *ty = stated;
            }
        }
        callee
    }

    // The value that a path with the arguments of its standard type gives, as `HashMap::<u8, u8>::new()`.
    fn stated_collection(&self, path: SyntaxNode<'a>, depth: usize) -> Ty {
        let at = path.range().start;
        let mut names = Vec::new();
        let mut arguments = None;
        for c in path.children() {
            match c {
                Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, range) => {
                    names.extend(path.source().get(range).and_then(|t| str::from_utf8(t).ok()));
                }
                Element::Node(g) if g.kind() == N::Generics && arguments.is_none() => {
                    arguments = Some((g, names.len()))
                }
                Element::Node(_) => return Ty::Unknown,
                Element::Token(..) => {}
            }
        }
        // One name, the constructor, stands after the arguments.
        let (Some((generics, count)), Some((constructor, owner))) = (arguments, names.split_last()) else {
            return Ty::Unknown;
        };
        let Ty::Std(name, _) = self.owner(at, owner) else {
            return Ty::Unknown;
        };
        if count != owner.len() {
            return Ty::Unknown;
        }
        let stated: Vec<_> = generics
            .child_nodes()
            .filter(|t| t.kind() == N::Type)
            .map(|t| self.types.lower(t, &self.here(at), depth))
            .collect();
        match collection(name, constructor, || Ty::Unknown) {
            Ty::Std(name, parts) => Ty::Std(name, if stated.len() == parts.len() { stated } else { parts }),
            _ if (name, *constructor) == ("NonZero", "new") => Ty::Std("Option", vec![Ty::Std(name, stated)]),
            _ => Ty::Unknown,
        }
    }

    // The receiver kind, whether the method is inherent, and the result of a method on a type: an inherent method of
    // a type of the crate, or a method of the table of the standard library. `clone` on a standard type gives it.
    fn method(&self, receiver: &Ty, name: &str, depth: usize) -> Option<(SelfKind, bool, Ty)> {
        let mut own = receiver.peeled().clone();
        if name == "clone" && !matches!(own, Ty::Local(..)) {
            return cloned(receiver).map(|result| (SelfKind::Shared, false, result));
        }
        // `ToOwned` of an unsized type gives its owner, and of another type its clone.
        if name == "to_owned" && !matches!(own, Ty::Local(..)) {
            let owner = |ty: &Ty| match ty {
                Ty::Slice(item) => Some(Ty::Std("Vec", vec![(**item).clone()])),
                Ty::Std("str", _) => Some(Ty::std("String")),
                Ty::Std("Path", _) => Some(Ty::std("PathBuf")),
                Ty::Std("OsStr", _) => Some(Ty::std("OsString")),
                Ty::Std("CStr", _) => Some(Ty::std("CString")),
                _ => None,
            };
            let owned = match receiver {
                Ty::Ref(_, inner) => owner(inner),
                other => owner(other),
            };
            return owned
                .or_else(|| cloned(receiver))
                .map(|result| (SelfKind::Shared, false, result));
        }
        // The value becomes a reference to its `Deref` target, and the error a reference to itself.
        if let ("as_deref" | "as_deref_mut", Ty::Std(wrapper @ ("Option" | "Result"), args)) = (name, &own) {
            let exclusive = name == "as_deref_mut";
            let part = |(i, ty): (usize, &Ty)| {
                let target = if i == 0 {
                    self.types.deref(ty, depth)
                } else {
                    ty.clone()
                };
                Ty::Ref(exclusive, Box::new(target))
            };
            let kind = if exclusive {
                SelfKind::Exclusive
            } else {
                SelfKind::Shared
            };
            return Some((
                kind,
                true,
                Ty::Std(wrapper, args.iter().enumerate().map(part).collect()),
            ));
        }
        // `IntoIterator` of a standard sequence gives its elements by value, or by the reference of the receiver.
        if name == "into_iter" {
            if own.items().is_some() {
                return Some((SelfKind::Value, false, own));
            }
            let part = |ty: &Ty, exclusive: bool| match receiver {
                Ty::Ref(mutable, _) => Ty::Ref(*mutable && exclusive, Box::new(ty.clone())),
                _ => ty.clone(),
            };
            let item = match &own {
                _ if matches!(receiver, Ty::Ref(_, inner) if inner.is_ref()) => return None,
                // Before the edition 2021, an array gives references.
                Ty::Array(e, _) if !receiver.is_ref() && self.function.edition() < Edition::E2021 => {
                    Ty::shared((**e).clone())
                }
                Ty::Slice(e) | Ty::Array(e, _) => part(e, true),
                Ty::Std("HashMap" | "BTreeMap", args) => {
                    let [key, value] = args.as_slice() else { return None };
                    Ty::Tuple(vec![part(key, false), part(value, true)])
                }
                Ty::Std("HashSet" | "BTreeSet" | "BinaryHeap", args) => part(args.first()?, false),
                Ty::Std("Vec" | "VecDeque" | "Option" | "Result", args) => part(args.first()?, true),
                _ => return None,
            };
            return Some((SelfKind::Value, false, Ty::Std("Iterator", vec![item])));
        }
        // A trait method of `&T` wins on `&&T`, and one of an owner wins on its target. So the entry of a trait method
        // holds for at most one reference and no other dereference.
        let mut direct = !matches!(receiver, Ty::Ref(_, inner) if inner.is_ref());
        for _ in 0..DEPTH {
            if let Some(callee) = self.types.member(&own, name) {
                let kind = callee
                    .item
                    .child_nodes()
                    .find(|c| c.kind() == N::Parameter)
                    .and_then(SelfKind::of)?;
                return Some((kind, true, self.types.result(&callee, depth)));
            }
            if let Some(found) = standard(&own, name).filter(|m| m.inherent || direct) {
                return Some((found.kind, found.inherent, found.result));
            }
            if let Some(callee) = self.types.provided(&own, name) {
                let kind = child(callee.item, N::Parameter).and_then(SelfKind::of)?;
                return Some((kind, false, self.types.result(&callee, depth)));
            }
            // A method of the target of `Deref`. A trait implementation of the type with that name wins.
            own = match &own {
                Ty::Std("Box" | "Rc" | "Arc" | "Cow" | "ManuallyDrop", _) => self.types.deref(&own, depth),
                Ty::Local(file, start, _) if !self.types.implemented(*file, *start, name) => {
                    self.types.deref(&own, depth)
                }
                _ => return None,
            }
            .peeled()
            .clone();
            direct = false;
        }
        None
    }

    /// How the inherent method `name` takes a receiver of type `receiver`: a method of a type of the crate, or of a
    /// standard type in the table. Another method, such as a trait method, gives none.
    #[must_use]
    pub fn inherent(&self, receiver: &Ty, name: &str) -> Option<SelfKind> {
        self.method(receiver, name, DEPTH)
            .and_then(|(kind, inherent, _)| inherent.then_some(kind))
    }

    /// How a method takes its receiver, also a method of a trait.
    #[must_use]
    pub fn receives(&self, receiver: &Ty, name: &str) -> Option<SelfKind> {
        self.method(receiver, name, DEPTH).map(|(kind, ..)| kind)
    }

    /// The type that a path names before its last name, as `String` in `String::as_str`.
    #[must_use]
    pub fn qualifier(&self, path: SyntaxNode<'_>) -> Ty {
        let names = self.own(path).filter(|p| p.kind() == N::Path).and_then(segments);
        let owner = names.as_ref().and_then(|(names, _)| names.split_last());
        owner.map_or(Ty::Unknown, |(_, owner)| self.owner(path.range().start, owner))
    }

    /// Whether the function that a path names gives the default value of its type, as the pinned `unwrap_or_default`
    /// reads it: `T::default` where `T` has no inherent `default`, or a `new` whose result implements `Default`. A
    /// standard collection, `String`, `PathBuf` and `OsString` implement it, and so does a type of the crate that
    /// derives `Default` or implements it.
    #[must_use]
    pub fn default_function(&self, path: SyntaxNode<'_>) -> bool {
        let Some(path) = self.own(path).filter(|p| p.kind() == N::Path) else {
            return false;
        };
        let Some((names, None)) = segments(path) else {
            return false;
        };
        let Some((last, prefix)) = names.split_last().filter(|(_, prefix)| !prefix.is_empty()) else {
            return false;
        };
        if prefix == ["Default"] && self.free("Default", false, path.range().start) {
            return *last == "default";
        }
        let own = self.owner(path.range().start, prefix);
        match *last {
            "default" => match &own {
                Ty::Std(..) => true,
                Ty::Local(..) => self.types.member(&own, "default").is_none(),
                _ => false,
            },
            "new" => match &own {
                Ty::Std(name, _) => matches!(
                    *name,
                    "String"
                        | "Vec"
                        | "VecDeque"
                        | "HashMap"
                        | "HashSet"
                        | "BTreeMap"
                        | "BTreeSet"
                        | "BinaryHeap"
                        | "PathBuf"
                        | "OsString"
                ),
                Ty::Local(..) => self.types.member(&own, "new").is_some_and(|callee| {
                    let result = self.types.result(&callee, DEPTH);
                    matches!(&result, Ty::Local(f, s, _) if Some((*f, *s)) == own_key(&own))
                        && self.types.implements(&result, "default::Default")
                }),
                _ => false,
            },
            _ => false,
        }
    }

    /// The method that gives the first element, where `get(0)` on this type selects the `get` of a slice or of a
    /// `VecDeque`: `first` or `front`. A type of the crate with a `get` of its own has none.
    #[must_use]
    pub fn first_element(&self, ty: &Ty) -> Option<&'static str> {
        let mut own = ty.peeled().clone();
        for _ in 0..DEPTH {
            own = match &own {
                Ty::Slice(_) | Ty::Array(..) | Ty::Std("Vec", _) => return Some("first"),
                Ty::Std("VecDeque", _) => return Some("front"),
                Ty::Std("Box" | "Rc" | "Arc" | "Cow" | "ManuallyDrop", _) => self.types.deref(&own, DEPTH),
                Ty::Local(file, start, _)
                    if self.types.member(&own, "get").is_none() && !self.types.implemented(*file, *start, "get") =>
                {
                    self.types.deref(&own, DEPTH)
                }
                _ => return None,
            }
            .peeled()
            .clone();
        }
        None
    }

    /// Whether a value of this type is `Copy`, by what the crate states: a primitive type other than `str`, a
    /// `Duration`, an `Instant`, a `NonZero`, a shared reference, a tuple or an array of such types, an `Option` of one,
    /// a type of the crate that derives `Copy` or implements it with `Copy` bounds only, or a generic parameter with a
    /// `Copy` bound. Each other type is not.
    #[must_use]
    pub fn copy(&self, ty: &Ty) -> bool {
        self.copied(ty, DEPTH)
    }

    fn copied(&self, ty: &Ty, depth: usize) -> bool {
        let Some(depth) = depth.checked_sub(1) else {
            return false;
        };
        match ty {
            Ty::Ref(mutable, _) => !mutable,
            Ty::Std("Option", args) => args.len() == 1 && args.iter().all(|a| self.copied(a, depth)),
            Ty::Std("Result", args) => args.len() == 2 && args.iter().all(|a| self.copied(a, depth)),
            Ty::Std("Duration" | "Instant" | "NonZero", _) => true,
            Ty::Std(name, _) => *name != "str" && PRIMITIVES.contains(name),
            Ty::Tuple(parts) => parts.iter().all(|p| self.copied(p, depth)),
            Ty::Array(element, _) => self.copied(element, depth),
            Ty::Local(file, start, args) => self.types.copy_local(*file, *start, args, &|a| self.copied(a, depth)),
            Ty::Param(name) => self.bounded(name),
            Ty::Slice(_) | Ty::Unknown => false,
        }
    }

    // Whether the function or the item that holds it bounds the generic parameter `name` by `Copy`. A trait bounds
    // `Self` by its supertraits.
    fn bounded(&self, name: &str) -> bool {
        [Some(self.function), self.owner].into_iter().flatten().any(|item| {
            let key = item.range().start;
            let marker = |b: SyntaxNode<'_>| self.types.marker(self.scope.file, key, b);
            let supertrait =
                name == "Self" && has(item, "trait") && item.child_nodes().any(|b| b.kind() == N::Path && marker(b));
            supertrait || bounds(item).into_iter().any(|(n, b)| n == name && marker(b))
        })
    }

    /// The `Copy` type that `clone` gives on a receiver of this type, with the number of dereferences that the receiver
    /// takes before its borrow, when the call selects `Clone::clone`. The receiver is the type or one reference to
    /// it. Behind two references, the call clones the inner reference. An inherent `clone` of the type and a trait of
    /// the crate with a method `clone` give none.
    #[must_use]
    pub fn copied_clone(&self, receiver: &Ty) -> Option<(Ty, usize)> {
        let (ty, derefs) = match receiver {
            Ty::Ref(_, inner) if inner.is_ref() => return None,
            Ty::Ref(_, inner) => ((**inner).clone(), 1),
            other => (other.clone(), 0),
        };
        let selected = !self.types.clone && self.types.member(&ty, "clone").is_none();
        (selected && self.copy(&ty)).then_some((ty, derefs))
    }

    /// The type as rustc prints it in a diagnostic with forced trimmed paths: each type by its name without its path,
    /// and each lifetime as `'_`. `None` when a part has no known text, such as the length of an array, the value of
    /// a const argument or an argument that rustc omits because it equals its default.
    #[must_use]
    pub fn display(&self, ty: &Ty) -> Option<String> {
        self.types.display(ty, DEPTH)
    }

    /// The locals of the function.
    #[must_use]
    pub fn locals(&self) -> &Locals {
        &self.locals
    }

    /// What the names of a path name at byte `at` of the file: a type or, with `value`, a function or a constant.
    #[must_use]
    pub fn named(&self, at: usize, names: &[&str], value: bool) -> Option<Named> {
        self.types.facts.named(self.scope.file, self.key(at), names, value)
    }

    /// The function of the crate that a path names, by the index of its file and its start: a function of a module or
    /// of a block, or the only inherent function with its name of a type of the crate. A local gives none.
    #[must_use]
    pub fn function(&self, path: SyntaxNode<'_>) -> Option<(usize, usize)> {
        let path = self.own(path).filter(|p| p.kind() == N::Path)?;
        if self.locals.at(path.range().start).is_some() {
            return None;
        }
        let callee = self.callee(path)?;
        Some((callee.scope.file, callee.item.range().start))
    }

    /// Whether the single name `name` at byte `at` of the file names a constant or a static of the crate.
    #[must_use]
    pub fn global(&self, at: usize, name: &str) -> bool {
        self.locals.at(at).is_none() && self.stated(at, &[name], DEPTH).is_some()
    }

    /// The type of a place that the function writes, also in a macro group: `self`, the local or the constant or
    /// static of the crate named `name` at byte `at` of the file, then each field in `fields`, under references and
    /// standard owners. `None` when a part of the type at its top is unknown.
    #[must_use]
    pub fn place(&self, at: usize, name: &str, fields: &[&str]) -> Option<Ty> {
        let mut own = if name == "self" {
            self.receiver()
        } else if let Some(local) = self.locals.at(at).and_then(|i| self.locals.get(i)) {
            self.binding(local, DEPTH)
        } else {
            self.stated(at, &[name], DEPTH)?
        };
        for field in fields {
            own = self.types.reach(own, field, DEPTH);
        }
        Some(own).filter(|t| *t != Ty::Unknown)
    }

    /// Whether a path names a constant of the crate. A local, a static and a const parameter are none.
    #[must_use]
    pub fn constant(&self, path: SyntaxNode<'_>) -> bool {
        let Some(path) = self.own(path).filter(|p| p.kind() == N::Path) else {
            return false;
        };
        let Some((names, None)) = segments(path) else {
            return false;
        };
        self.locals.at(path.range().start).is_none()
            && matches!(
                self.types.facts.named(self.scope.file, self.key(path.range().start), &names, true),
                Some(Named::Local(file, start))
                    if self.types.items.get(&(file, start)).is_some_and(|i| has(*i, "const") && !has(*i, "fn"))
            )
    }

    /// The expression that gives an expression its value: itself, or the value of the local without a stated type that
    /// it names.
    #[must_use]
    pub fn origin(&self, expr: SyntaxNode<'_>) -> Option<SyntaxNode<'a>> {
        let mut at = self.own(expr)?;
        for _ in 0..DEPTH {
            at = match at.kind() {
                N::Aggregate if text(at).starts_with('(') && !has(at, ",") => at.child_nodes().next()?,
                N::Path if let Some(local) = self.locals.at(at.range().start).and_then(|i| self.locals.get(i)) => {
                    let Some(value) = local.value.as_ref().filter(|_| local.ty.is_none()) else {
                        break;
                    };
                    self.node(value, None)?
                }
                _ => break,
            };
        }
        Some(at)
    }

    /// The number literal that gives an expression its value, also after `-`. The function does not have to state the
    /// type of such a value.
    #[must_use]
    pub fn digits(&self, expr: SyntaxNode<'_>) -> Option<&'a str> {
        let mut at = self.origin(expr)?;
        if at.kind() == N::Prefix && text(at).starts_with('-') {
            at = self.origin(at.child_nodes().last()?)?;
        }
        Some(text(at)).filter(|t| at.kind() == N::Literal && t.starts_with(|c: char| c.is_ascii_digit()))
    }

    /// The value of a constant expression of integers: literals, the operators on them, and the constants of the crate.
    /// Another expression has none.
    #[must_use]
    pub fn value(&self, expr: SyntaxNode<'_>) -> Option<u128> {
        let expr = self.own(expr)?;
        self.evaluate(expr, None, DEPTH)
    }

    // The value in the function, or in the constant item at `item`: its file and its start.
    fn evaluate(&self, expr: SyntaxNode<'a>, item: Option<(usize, usize)>, depth: usize) -> Option<u128> {
        let depth = depth.checked_sub(1)?;
        let parts: Vec<_> = expr.child_nodes().collect();
        match (expr.kind(), parts.as_slice()) {
            (N::Literal, _) => integer(text(expr)),
            (N::Aggregate, [inner]) if text(expr).starts_with('(') && !has(expr, ",") => {
                self.evaluate(*inner, item, depth)
            }
            (N::Path, _) => {
                let (value, place) = self.initializer(expr, item)?;
                self.evaluate(value, Some(place), depth)
            }
            (N::Binary, [a, operator, b]) => {
                let (a, b) = (self.evaluate(*a, item, depth)?, self.evaluate(*b, item, depth)?);
                match text(*operator) {
                    "+" => a.checked_add(b),
                    "-" => a.checked_sub(b),
                    "*" => a.checked_mul(b),
                    "/" => a.checked_div(b),
                    "%" => a.checked_rem(b),
                    "<<" => a.checked_shl(u32::try_from(b).ok()?),
                    ">>" => a.checked_shr(u32::try_from(b).ok()?),
                    "&" => Some(a & b),
                    "|" => Some(a | b),
                    "^" => Some(a ^ b),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    // The value of the constant of the crate that a path names, with the index of its file and its start. The path stands
    // in the function, or in the constant item at `item`.
    fn initializer(
        &self,
        path: SyntaxNode<'a>,
        item: Option<(usize, usize)>,
    ) -> Option<(SyntaxNode<'a>, (usize, usize))> {
        let (names, None) = segments(path)? else { return None };
        let at = path.range().start;
        let (file, start) = match item {
            Some(place) => place,
            None if self.locals.at(at).is_some() => return None,
            None => (self.scope.file, self.key(at)),
        };
        let Some(Named::Local(file, start)) = self.types.facts.named(file, start, &names, true) else {
            return None;
        };
        let found = *self.types.items.get(&(file, start))?;
        let value = found.child_nodes().last()?;
        (has(found, "const") && !has(found, "fn") && has(found, "=")).then_some((value, (file, start)))
    }

    /// The value of a constant expression of type `bool`: `true`, `false`, the operators `!`, `&&` and `||` on them, and
    /// the constants of the crate, also in blocks without statements. Another expression has none.
    #[must_use]
    pub fn truth(&self, expr: SyntaxNode<'_>) -> Option<bool> {
        let expr = self.own(expr)?;
        self.decide(expr, None, DEPTH)
    }

    fn decide(&self, expr: SyntaxNode<'a>, item: Option<(usize, usize)>, depth: usize) -> Option<bool> {
        let depth = depth.checked_sub(1)?;
        let parts: Vec<_> = expr.child_nodes().collect();
        match (expr.kind(), parts.as_slice()) {
            (N::Literal, _) => match text(expr) {
                "true" => Some(true),
                "false" => Some(false),
                _ => None,
            },
            (N::Aggregate, [inner]) if text(expr).starts_with('(') && !has(expr, ",") => {
                self.decide(*inner, item, depth)
            }
            (N::Block, [value]) if value.kind() == N::Statement && !has(*value, ";") && !has(*value, "let") => {
                self.decide(value.child_nodes().next()?, item, depth)
            }
            (N::Path, _) => {
                let (value, place) = self.initializer(expr, item)?;
                self.decide(value, Some(place), depth)
            }
            (N::Prefix, [operator, value]) if text(*operator) == "!" => Some(!self.decide(*value, item, depth)?),
            (N::Binary, [a, operator, b]) => {
                let sides = || Some((self.decide(*a, item, depth)?, self.decide(*b, item, depth)?));
                match text(*operator) {
                    "&&" => sides().map(|(a, b)| a && b),
                    "||" => sides().map(|(a, b)| a || b),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The type that `*value` gives for a value of this type: the target of a reference, of a standard owner, or of
    /// the `Deref` implementation of a type of the crate. `Unknown` when there is none or its target is unknown.
    #[must_use]
    pub fn deref(&self, ty: &Ty) -> Ty {
        self.types.deref(ty, DEPTH)
    }

    /// Whether the elements of the array or vector that `expr` names are literals. Such a value has a `Copy` type, also
    /// when the function does not state which one.
    #[must_use]
    pub fn literals(&self, expr: SyntaxNode<'_>) -> bool {
        let Some(mut at) = self.own(expr) else {
            return false;
        };
        // `a[i][j]` names a part of the value of `a`. Each step enters a child, so the depth of the tree bounds the loop.
        while at.kind() == N::Postfix && has(at, "[") {
            let Some(base) = at.child_nodes().next() else {
                return false;
            };
            at = base;
        }
        let local = self.locals.at(at.range().start).and_then(|i| self.locals.get(i));
        let mut value = local
            .filter(|l| l.ty.is_none())
            .and_then(|l| self.node(l.value.as_ref()?, None));
        // Each element has the type of the first one.
        while let Some(at) = value {
            value = match at.kind() {
                N::Literal => return true,
                N::Aggregate if text(at).starts_with('[') => at.child_nodes().next(),
                N::Expression => {
                    let mut tokens = child(at, N::TokenTree).into_iter().flat_map(words).skip(1);
                    let first = matches!(tokens.next(), Some((Kind::Literal(_), _)));
                    return first
                        && matches!(tokens.next(), Some((_, "," | ";" | "]")))
                        && matches!(self.typed(at, DEPTH), Ty::Std("Vec", _));
                }
                _ => return false,
            };
        }
        false
    }

    /// Whether a value of this type is `Clone`, by what the crate states: each `Copy` type, an owned standard type with
    /// such arguments, a tuple or an array of such types, or a type of the crate that derives or implements `Clone`,
    /// with such arguments.
    #[must_use]
    pub fn cloneable(&self, ty: &Ty) -> bool {
        self.cloned(ty, DEPTH)
    }

    fn cloned(&self, ty: &Ty, depth: usize) -> bool {
        let Some(depth) = depth.checked_sub(1) else {
            return false;
        };
        let all = |parts: &[Ty]| parts.iter().all(|p| self.cloned(p, depth));
        match ty {
            Ty::Ref(mutable, _) => !mutable,
            Ty::Std(name, args) => {
                !matches!(*name, "str" | "Path" | "OsStr" | "CStr" | "Iterator" | "File") && all(args)
            }
            Ty::Tuple(parts) => all(parts),
            Ty::Array(element, _) => self.cloned(element, depth),
            Ty::Local(_, _, args) => self.types.implements(ty, "clone::Clone") && all(args),
            Ty::Param(_) => self.copied(ty, depth),
            Ty::Slice(_) | Ty::Unknown => false,
        }
    }

    /// Whether a type has the `is_empty` method that the pinned `len_zero` needs: a slice, an array, `str`, a standard
    /// collection, or a type of the crate with an inherent `is_empty(self)`, also behind `Deref`.
    #[must_use]
    pub fn has_is_empty(&self, ty: &Ty) -> bool {
        let mut own = ty.peeled().clone();
        for _ in 0..DEPTH {
            own = match own {
                Ty::Slice(_) | Ty::Array(..) => return true,
                Ty::Std("Box" | "Rc" | "Arc" | "Cow" | "ManuallyDrop", _) => {
                    self.types.deref(&own, DEPTH).peeled().clone()
                }
                Ty::Std(name, _) => {
                    return matches!(
                        name,
                        "str"
                            | "String"
                            | "Vec"
                            | "VecDeque"
                            | "HashMap"
                            | "HashSet"
                            | "BTreeMap"
                            | "BTreeSet"
                            | "BinaryHeap"
                            | "OsStr"
                            | "OsString"
                    );
                }
                Ty::Local(..) => {
                    let inherent = self.types.member(&own, "is_empty").is_some_and(|callee| {
                        callee.item.child_nodes().filter(|p| p.kind() == N::Parameter).count() == 1
                    });
                    if inherent {
                        return true;
                    }
                    self.types.deref(&own, DEPTH).peeled().clone()
                }
                _ => return false,
            };
        }
        false
    }

    // The outermost expression that gives the value of `expr` as its own, after the nodes from the function down to its
    // parent.
    fn outlet(&self, expr: SyntaxNode<'a>) -> Option<(Vec<SyntaxNode<'a>>, SyntaxNode<'a>)> {
        let mut chain = self.above(expr);
        // The value of the last expression of a block, of a branch of `if` and of an arm of `match` goes where the
        // value of that block, `if` or `match` goes.
        let (mut at, mut depth) = (expr, chain.len());
        while let Some(parent) = depth.checked_sub(1).and_then(|i| chain.get(i)).copied() {
            let around = depth.checked_sub(2).and_then(|i| chain.get(i)).copied();
            let through = match parent.kind() {
                N::Statement => {
                    !text(parent).ends_with(';')
                        && !has(parent, "let")
                        && around.filter(|b| b.kind() == N::Block).is_some_and(|b| {
                            let tail = self.tail(&b.child_nodes().collect::<Vec<_>>());
                            tail.is_some_and(|l| l.range() == parent.range())
                        })
                }
                N::Block => at.kind() == N::Statement && around.is_some_and(|a| a.range() != self.function.range()),
                N::Expression if has(parent, "match") => {
                    !matches!(at.kind(), N::Pattern | N::Condition)
                        && parent.child_nodes().next().is_some_and(|s| s.range() != at.range())
                }
                N::Expression if has(parent, "if") => at.kind() != N::Condition,
                // An `unsafe` block and a bare block give the value of their last expression.
                N::Expression => {
                    at.kind() == N::Block && (text(parent).starts_with("unsafe") || text(parent).starts_with('{'))
                }
                _ => false,
            };
            if !through {
                break;
            }
            (at, depth) = (parent, depth - 1);
        }
        chain.truncate(depth);
        Some((chain, at))
    }

    /// The type that a definition states for an expression of the function: the parameter of the function of the
    /// crate that takes it, the field that a struct expression sets, the type of its `let`, or the result of the
    /// function for a `return` and for the last expression of the body.
    #[must_use]
    pub fn expected(&self, expr: SyntaxNode<'_>) -> Option<Expected> {
        let (chain, at) = self.outlet(self.own(expr)?)?;
        let parent = *chain.last()?;
        let same = |n: &SyntaxNode<'a>| n.range() == at.range();
        let stated = |ty: Ty| {
            Some(Expected {
                declared: ty.clone(),
                ty,
                returned: false,
                inferred: false,
            })
        };
        // The parameter of a function with the types of this call, and as the function writes it.
        let parameter = |callee: &Callee<'a>, index: usize| {
            let mut written = callee.clone();
            for (_, ty) in &mut written.scope.params {
                *ty = Ty::Unknown;
            }
            if let Ty::Local(_, _, args) = &mut written.scope.own {
                args.fill(Ty::Unknown);
            }
            Some(Expected {
                ty: self.types.parameter(callee, index, DEPTH),
                declared: self.types.parameter(&written, index, DEPTH),
                returned: false,
                inferred: false,
            })
        };
        let result = || {
            let callee = Callee {
                item: self.function,
                scope: self.scope.clone(),
            };
            let ty = self.types.result(&callee, DEPTH);
            Some(Expected {
                declared: ty.clone(),
                ty,
                returned: true,
                inferred: false,
            })
        };
        // A closure and an `async` block have a result of their own.
        let closed = chain.iter().any(|n| {
            let first = n.tokens().next().and_then(|(_, r)| n.source().get(r));
            n.kind() == N::Expression && matches!(first, Some(b"|" | b"move" | b"async"))
        });
        match parent.kind() {
            N::Postfix if text(parent).ends_with(')') => {
                let index = parent.child_nodes().position(|c| same(&c))?.checked_sub(1)?;
                let callee = match (crate::method_name(parent), parent.method_receiver()) {
                    (Some(name), Some(receiver)) => {
                        let own = self.typed(receiver, DEPTH).peeled().clone();
                        if own == Ty::std("String") && name == "push_str" && index == 0 {
                            return stated(Ty::shared(Ty::std("str")));
                        }
                        self.types.member(&own, name)?
                    }
                    _ => {
                        let path = parent.child_nodes().next().filter(|p| p.kind() == N::Path)?;
                        // `Some(x)` takes the type that the place of `Some(x)` states for its value.
                        if text(path) == "Some" && self.free("Some", true, path.range().start) {
                            return match self.expected(parent)?.ty {
                                Ty::Std("Option", mut args) if args.len() == 1 => Some(Expected {
                                    declared: Ty::Unknown,
                                    ty: args.remove(0),
                                    returned: false,
                                    inferred: true,
                                }),
                                _ => None,
                            };
                        }
                        let Some(callee) = self.callee(path) else {
                            let (own, variant) = self.constructed(path)?;
                            return stated(self.types.field(&own, variant, &index.to_string(), DEPTH));
                        };
                        // A path call of a method passes the receiver first.
                        let first = callee.item.child_nodes().find(|c| c.kind() == N::Parameter);
                        let offset = usize::from(first.is_some_and(|p| child(p, N::Pattern).is_none()));
                        return parameter(&callee, index.checked_sub(offset)?);
                    }
                };
                parameter(&callee, index)
            }
            N::Aggregate if has(parent, "{") => {
                let (own, variant) = self.constructed(parent.child_nodes().next().filter(|p| p.kind() == N::Path)?)?;
                // The name and the `:` before the value.
                let (mut name, mut colon) = (None, false);
                for c in parent.children() {
                    match c {
                        Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => {}
                        Element::Token(Kind::Ident | Kind::RawIdent, range) => {
                            (name, colon) = (str::from_utf8(parent.source().get(range)?).ok(), false);
                        }
                        Element::Token(kind, _) => colon = kind == Kind::Punct(b':'),
                        Element::Node(n) if same(&n) => break,
                        Element::Node(_) => (name, colon) = (None, false),
                    }
                }
                let name = name.filter(|_| colon);
                stated(self.types.field(&own, variant, name?, DEPTH))
            }
            N::Statement if has(parent, "let") && parent.child_nodes().last().is_some_and(|v| same(&v)) => {
                let ty = child(parent, N::Type)?;
                stated(self.types.lower(ty, &self.here(ty.range().start), DEPTH))
            }
            N::Expression if has(parent, "return") && !closed => result(),
            // The last statement of the body of the function.
            N::Block if at.kind() == N::Statement && chain.len() == 2 => result(),
            _ => None,
        }
    }
}

// Whether the first element of a macro group is a struct expression, as `[Point { x: 1 }]`.
fn fielded(group: SyntaxNode<'_>) -> bool {
    let mut inside = group
        .children()
        .skip(1)
        .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
    matches!(
        (inside.next(), inside.next()),
        (Some(Element::Token(Kind::Ident, _)), Some(Element::Node(fields))) if text(fields).starts_with('{')
    )
}

// Whether an expression leaves its place: `return`, `break`, `continue`, a panic macro, or a block that ends in one.
// The depth of the tree bounds the recursion.
fn leaves(node: SyntaxNode<'_>) -> bool {
    match node.kind() {
        N::Block => node
            .child_nodes()
            .last()
            .and_then(|s| s.child_nodes().next())
            .is_some_and(leaves),
        N::Expression => {
            let first = node.tokens().next().and_then(|(_, r)| node.source().get(r));
            let called = node
                .child_nodes()
                .next()
                .filter(|_| child(node, N::TokenTree).is_some());
            matches!(first, Some(b"return" | b"break" | b"continue"))
                || called.is_some_and(|p| matches!(text(p), "panic" | "unreachable" | "todo" | "unimplemented"))
        }
        _ => false,
    }
}

// The result of `clone` on a receiver of a standard type: the type under one reference when it implements `Clone`,
// or the shared reference itself when its target is unsized.
fn cloned(receiver: &Ty) -> Option<Ty> {
    fn cloneable(ty: &Ty) -> bool {
        match ty {
            Ty::Ref(mutable, _) => !mutable,
            Ty::Std(name, args) => {
                !matches!(*name, "str" | "Path" | "OsStr" | "CStr" | "File") && args.iter().all(cloneable)
            }
            Ty::Tuple(parts) => parts.iter().all(cloneable),
            Ty::Array(element, _) => cloneable(element),
            Ty::Slice(_) | Ty::Local(..) | Ty::Param(_) | Ty::Unknown => false,
        }
    }
    let unsized_target = |ty: &Ty| matches!(ty, Ty::Slice(_) | Ty::Std("str" | "Path" | "OsStr" | "CStr", _));
    match receiver {
        Ty::Ref(_, inner) if cloneable(inner) => Some((**inner).clone()),
        Ty::Ref(false, inner) if unsized_target(inner) => Some(receiver.clone()),
        Ty::Ref(..) => None,
        owned => (owned.items().is_some() || cloneable(owned)).then(|| owned.clone()),
    }
}

/// A local use in its actual function and syntax context. Indices belong only to this function.
#[derive(Debug)]
pub struct LocalUse<'a> {
    /// The path in the expanded tree.
    pub path: SyntaxNode<'a>,
    /// Its immediate enclosing binary operation, if any.
    pub operation: Option<SyntaxNode<'a>>,
    /// Whether this operation supplies a value to a cast, return or simple binding.
    pub value: bool,
    /// Declaration range in the expanded file.
    pub binding: Range<usize>,
    /// Local number in the containing function.
    pub local: usize,
    /// The type of the path.
    pub ty: Option<Ty>,
    /// The type of the operation.
    pub result: Option<Ty>,
}

impl<'a> Types<'a> {
    /// Find a use of a local in the exact function that owns this expanded range.
    /// A declaration or unverified binding gives no answer.
    pub fn local_use(&self, file: usize, range: &Range<usize>) -> Option<LocalUse<'a>> {
        let (_, function) = self
            .items
            .range((file, 0)..=(file, range.start))
            .rev()
            .find(|(_, f)| f.range().contains(&range.start) && has(**f, "fn"))?;
        if self.facts.expansion()?.gaps().iter().any(|g| {
            g.output
                .as_ref()
                .is_none_or(|(f, r)| *f == file && function.range().contains(&r.start))
        }) {
            return None;
        }
        let typed = Typed::of(self, file, &function.range())?;
        let path = typed.node(range, Some(N::Path))?;
        let local = typed.locals.at(range.start)?;
        let binding = typed.locals.get(local)?.name.clone();
        if binding == *range {
            return None;
        }
        let mut above = typed.above(path);
        let operation = above.pop().filter(|p| p.kind() == N::Binary);
        let parent = above
            .iter()
            .rev()
            .copied()
            .find(|n| n.kind() != N::Aggregate || !text(*n).starts_with('(') || has(*n, ","));
        let value = parent.is_some_and(|n| match n.kind() {
            N::Statement => !has(n, "let") || child(n, N::Pattern).is_some_and(|p| p.tokens().count() == 1),
            N::Binary => child(n, N::Operator).is_some_and(|op| text(op) == "as"),
            _ => false,
        });
        Some(LocalUse {
            path,
            operation,
            value,
            binding,
            local,
            ty: typed.ty(path),
            result: operation.and_then(|op| typed.ty(op)),
        })
    }
}
