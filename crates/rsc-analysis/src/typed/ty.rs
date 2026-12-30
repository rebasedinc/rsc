//! The types as the rules read them, and the terms of the engine behind them.

use super::*;

/// The standard types and variants that the rules name, by their path below `std`. rustc prints this path.
const STANDARD: [(&str, &str); 75] = [
    ("string::String", "String"),
    ("vec::Vec", "Vec"),
    ("boxed::Box", "Box"),
    ("option::Option", "Option"),
    ("option::Option::Some", "Some"),
    ("option::Option::None", "None"),
    ("result::Result", "Result"),
    ("result::Result::Ok", "Ok"),
    ("result::Result::Err", "Err"),
    ("collections::HashMap", "HashMap"),
    ("collections::HashSet", "HashSet"),
    ("collections::BTreeMap", "BTreeMap"),
    ("collections::BTreeSet", "BTreeSet"),
    ("collections::VecDeque", "VecDeque"),
    ("collections::BinaryHeap", "BinaryHeap"),
    ("collections::LinkedList", "LinkedList"),
    ("rc::Rc", "Rc"),
    ("rc::Weak", "Weak"),
    ("sync::Arc", "Arc"),
    ("sync::Weak", "ArcWeak"),
    ("sync::Mutex", "Mutex"),
    ("sync::RwLock", "RwLock"),
    ("cell::Cell", "Cell"),
    ("cell::RefCell", "RefCell"),
    ("cell::Ref", "Ref"),
    ("cell::RefMut", "RefMut"),
    ("sync::MutexGuard", "MutexGuard"),
    ("sync::RwLockReadGuard", "RwLockReadGuard"),
    ("sync::RwLockWriteGuard", "RwLockWriteGuard"),
    ("path::Path", "Path"),
    ("path::PathBuf", "PathBuf"),
    ("ffi::OsStr", "OsStr"),
    ("ffi::OsString", "OsString"),
    ("ffi::CStr", "CStr"),
    ("ffi::CString", "CString"),
    ("borrow::Cow", "Cow"),
    ("mem::ManuallyDrop", "ManuallyDrop"),
    ("mem::MaybeUninit", "MaybeUninit"),
    ("ptr::NonNull", "NonNull"),
    ("num::NonZero", "NonZero"),
    ("num::Saturating", "Saturating"),
    ("num::Wrapping", "Wrapping"),
    ("num::ParseFloatError", "ParseFloatError"),
    ("num::ParseIntError", "ParseIntError"),
    ("str::ParseBoolError", "ParseBoolError"),
    ("char::ParseCharError", "ParseCharError"),
    ("sync::PoisonError", "PoisonError"),
    ("io::BufReader", "BufReader"),
    ("io::Lines", "Lines"),
    ("io::Stdin", "Stdin"),
    ("fs::File", "File"),
    ("fs::FileType", "FileType"),
    ("fs::OpenOptions", "OpenOptions"),
    ("fs::Metadata", "Metadata"),
    ("fs::Permissions", "Permissions"),
    ("net::IpAddr", "IpAddr"),
    ("net::Ipv4Addr", "Ipv4Addr"),
    ("net::Ipv6Addr", "Ipv6Addr"),
    ("net::TcpStream", "TcpStream"),
    ("time::Duration", "Duration"),
    ("time::Instant", "Instant"),
    ("process::Command", "Command"),
    ("task::Context", "Context"),
    ("task::Poll", "Poll"),
    ("task::Waker", "Waker"),
    ("collections::hash_map::Entry", "Entry"),
    ("collections::btree_map::Entry", "BTreeEntry"),
    ("ops::Range", "Range"),
    ("ops::RangeInclusive", "RangeInclusive"),
    ("ops::RangeFrom", "RangeFrom"),
    ("ops::RangeTo", "RangeTo"),
    ("ops::RangeToInclusive", "RangeToInclusive"),
    ("ops::RangeFull", "RangeFull"),
    ("fmt::Arguments", "Arguments"),
    ("cmp::Ordering", "Ordering"),
];

/// The integer types.
pub const INTEGERS: [&str; 12] = [
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
];

/// The most items of iterators in items of iterators that a type shows.
const NESTED: u8 = 8;

/// A type. `Unknown` stands for each part that the analysis cannot state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Ty {
    /// `&T`, or `&mut T` with `true`.
    Ref(bool, Box<Ty>),
    /// `[T]`.
    Slice(Box<Ty>),
    /// `[T; N]`, with `N` when the crate states its value.
    Array(Box<Ty>, Option<u128>),
    /// A tuple. The unit type has no part.
    Tuple(Vec<Ty>),
    /// A primitive type, a raw pointer or a type of the standard library by its name, such as `str`, `u8`, `String` or
    /// `HashMap`. The never type is `!`. An iterator of another crate is `Iterator` with its item and the type itself.
    /// The last arguments that have their default value are not there.
    Std(&'static str, Vec<Ty>),
    /// A struct, an enum or a union of the crate: the index of its file, the start of its item and its arguments.
    Local(usize, usize, Vec<Ty>),
    /// A generic parameter of the item around the expression.
    Param(String),
    /// Another type that the analysis knows, such as a closure, a `dyn` type or a type of another crate.
    Other(T),
    /// A type that the analysis cannot state.
    Unknown,
}

impl Ty {
    /// Whether the type is `&T` or `&mut T`.
    #[must_use]
    pub fn is_ref(&self) -> bool {
        matches!(self, Self::Ref(..))
    }

    /// The item of a standard iterator.
    #[must_use]
    pub fn items(&self) -> Option<&Self> {
        match self {
            Self::Std("Iterator" | "Lines" | "Range" | "RangeInclusive" | "RangeFrom", item) => item.first(),
            _ => None,
        }
    }

    /// The path of the definition of a standard type, such as `std::collections::HashMap`, or the name of a primitive
    /// type, such as `str`. An array has the path of its slice.
    #[must_use]
    pub fn path(&self) -> Option<String> {
        match self {
            Self::Slice(_) | Self::Array(..) => Some("slice".to_owned()),
            Self::Std(name, _) => {
                let path = STANDARD.iter().find(|(_, n)| n == name);
                Some(path.map_or_else(|| (*name).to_owned(), |(path, _)| format!("std::{path}")))
            }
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
        let words = parameter.tokens().filter(|(kind, _)| {
            !matches!(
                kind,
                Token::Whitespace | Token::LineComment(_) | Token::BlockComment(_) | Token::Lifetime
            )
        });
        let words = words.filter_map(|(_, range)| parameter.slice(range));
        match words.collect::<Vec<_>>()[..] {
            ["self"] | ["mut", "self"] => Some(Self::Value),
            ["&", "self"] => Some(Self::Shared),
            ["&", "mut", "self"] => Some(Self::Exclusive),
            _ => None,
        }
    }
}

/// The method that a call selects.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    /// The type that has the method, without references. A method of a slice, a `str` or a path has the owner that
    /// gives it, such as `Vec`.
    pub own: Ty,
    /// How the method takes its receiver.
    pub kind: SelfKind,
    /// The method is no method of a trait.
    pub inherent: bool,
    /// The library alone has the method. No `Deref` of another crate runs before it, and no trait that is not known can
    /// win over it.
    pub library: bool,
    /// The type of the result.
    pub result: Ty,
}

impl<'a> Types<'a> {
    /// The definitions of the standard types with their names.
    pub(super) fn standard(s: &Store) -> Map<D, &'static str> {
        let all = STANDARD
            .iter()
            .map(|(path, name)| (s.path(&format!("std::{path}"), false), *name));
        all.filter(|(d, _)| *d != NO).collect()
    }

    /// A type as the rules read it. The where clauses in use give the values of its associated types. A rule can hold it
    /// longer than the solver holds its variables, so none stays in it.
    pub(super) fn show(&self, w: &mut World<'a>, t: T) -> Ty {
        let t = w.cx.normal(t);
        let t = w.cx.settle(t);
        self.shown(w, t, 0)
    }

    fn shown(&self, w: &mut World<'a>, t: T, depth: u8) -> Ty {
        let terms = &w.cx.s.t;
        let (kind, args) = (terms.kind(t), terms.args(t).to_vec());
        let all = |w: &mut World<'a>, args: &[T]| args.iter().map(|a| self.shown(w, *a, depth)).collect();
        match kind {
            K::Error => Ty::Unknown,
            K::Prim => Ty::Std(PRIMS[terms.def(t) as usize], Vec::new()),
            K::Ref => Ty::Ref(terms.def(t) == 1, Box::new(self.shown(w, args[0], depth))),
            K::Ptr => Ty::Std(if terms.def(t) == 1 { "*mut" } else { "*const" }, all(w, &args)),
            K::Slice => Ty::Slice(Box::new(self.shown(w, args[0], depth))),
            K::Array => {
                let length = terms.number_of(args[1]);
                Ty::Array(Box::new(self.shown(w, args[0], depth)), length)
            }
            K::Tuple => Ty::Tuple(all(w, &args)),
            K::Param if w.cx.s.names.text(terms.word(t, 1)) != "impl Trait" => {
                Ty::Param(w.cx.s.names.text(terms.word(t, 1)).to_owned())
            }
            K::Adt if let Some(&(file, start)) = self.places.get(&terms.def(t)) => {
                let args = given(w, t);
                Ty::Local(file, start, all(w, &args))
            }
            K::Adt if let Some(&name) = self.standard.get(&terms.def(t)).filter(|name| **name != "Lines") => {
                let args = given(w, t);
                Ty::Std(name, all(w, &args))
            }
            _ => {
                let own = if terms.has(t, ERROR) { Ty::Unknown } else { Ty::Other(t) };
                let (of, item) = (w.cx.k.iterator, w.cx.k.iterator_item);
                let lines = kind == K::Adt && self.standard.contains_key(&terms.def(t));
                let iterates = matches!(kind, K::Adt | K::Alias | K::Param) && depth < NESTED && of != NO && {
                    let goal = w.cx.is(of, &[t]);
                    w.cx.can(goal) == Ans::Yes
                };
                if !iterates {
                    return own;
                }
                let item = w.cx.assoc(item, &[t]);
                let item = w.cx.settle(item);
                Ty::Std(
                    if lines { "Lines" } else { "Iterator" },
                    vec![self.shown(w, item, depth + 1), own],
                )
            }
        }
    }

    /// The term of a type that a rule holds. The item `d` gives the generic parameters their places.
    pub(super) fn term(&self, w: &mut World<'a>, ty: &Ty, d: D) -> T {
        let list = |w: &mut World<'a>, list: &[Ty]| list.iter().map(|t| self.term(w, t, d)).collect::<Vec<T>>();
        match ty {
            Ty::Unknown => Terms::ERROR,
            Ty::Other(t) => *t,
            Ty::Ref(mutable, t) => {
                let t = self.term(w, t, d);
                w.cx.s.t.reference(*mutable, t)
            }
            Ty::Slice(t) => {
                let t = self.term(w, t, d);
                w.make(K::Slice, &[], &[t])
            }
            Ty::Array(t, length) => {
                let length = length.map_or(Terms::ERROR, |n| w.cx.s.t.value(n));
                let t = self.term(w, t, d);
                w.make(K::Array, &[], &[t, length])
            }
            Ty::Tuple(parts) => {
                let parts = list(w, parts);
                w.tuple(&parts)
            }
            Ty::Param(name) => w.param(d, name).unwrap_or_else(|| {
                let name = w.cx.s.names.add(name);
                w.make(K::Param, &[NO, name], &[])
            }),
            Ty::Std(kind @ ("*mut" | "*const"), args) => {
                let args = list(w, args);
                w.make(K::Ptr, &[(*kind == "*mut").into()], &args)
            }
            Ty::Std("Iterator" | "Lines", args) => args.get(1).map_or(Terms::ERROR, |t| self.term(w, t, d)),
            Ty::Std(name, args) => match primitive(name) {
                Some(p) => Terms::prim(p),
                None => {
                    let found = self.standard.iter().find(|(_, n)| *n == name).map_or(NO, |(d, _)| *d);
                    let args = list(w, args);
                    applied(w, found, args)
                }
            },
            Ty::Local(file, start, args) => {
                let args = list(w, args);
                applied(w, self.definition(*file, *start), args)
            }
        }
    }
}

/// How the text of a type names its parts.
#[derive(Clone, Copy)]
pub(crate) enum Print<'p> {
    /// Each type by its name.
    Names,
    /// Each type by its path. A source edit has a place where local names can resolve.
    Paths(&'p OnceCell<Paths>, Option<At>),
    /// Each type by its name, for an editor, in the code of an item. A function pointer has no ABI.
    Editor(D),
}

// A block has the module of its enclosing item. Walk the definition site only for a type in a block.
fn local_path(w: &World<'_>, d: D, mut name: String, source: Option<At>) -> Option<String> {
    let mut up = w.cx.s.def(d).parent;
    if up == NO {
        return None;
    }
    let facts = w.src.krate;
    if let Some(at) = source {
        let module = w.src.names(at).and_then(|scope| facts.normal(scope))?;
        if w.modules.get(&module) == Some(&up) {
            return Some(name);
        }
    }
    if let Some(site) = w.site(d)
        && let Some(scope) = facts.scope(site.file as usize, site.start as usize)
        && facts.normal(scope) != Some(scope)
    {
        let (file, at) = (site.file as usize, site.start as usize);
        let mut node = facts.files().nth(file)?.1.root();
        let mut prefix = String::new();
        while let Some(next) = node.child_nodes().find(|n| n.range().contains(&at)) {
            node = next;
            if node.kind() == N::Item && has(node, "fn") {
                let function = w.local(file, node.range().start);
                if function == NO {
                    return None;
                }
                prefix.push_str(w.cx.s.text(function));
                prefix.push_str("::");
            }
        }
        name.insert_str(0, &prefix);
    }
    while w.cx.s.def(up).parent != NO {
        name = format!("{}::{name}", w.cx.s.text(up));
        up = w.cx.s.def(up).parent;
    }
    Some(name)
}

/// The text of a type as rustc prints it in a diagnostic, or none for a part that has no known text here.
pub(crate) fn text(w: &mut World<'_>, t: T, by: Print<'_>) -> Option<String> {
    let terms = &w.cx.s.t;
    let (kind, d, args) = (terms.kind(t), terms.def(t), terms.args(t).to_vec());
    let one_of = |other: &str, one: &str| if d == 1 { one } else { other }.to_owned();
    Some(match kind {
        K::Prim => PRIMS[d as usize].to_owned(),
        K::Val => terms.number_of(t)?.to_string(),
        K::Param => match (w.cx.s.names.text(terms.word(t, 1)), by) {
            ("impl Trait", Print::Editor(item)) => w.unnamed(item, t)?,
            ("impl Trait", _) => return None,
            (name, _) => name.to_owned(),
        },
        K::Ref => one_of("&", "&mut ") + &text(w, args[0], by)?,
        K::Ptr => one_of("*const ", "*mut ") + &text(w, args[0], by)?,
        K::Slice | K::Array => format!("[{}]", texts(w, &args, by)?.join("; ")),
        K::Tuple => match &texts(w, &args, by)?[..] {
            [one] => format!("({one},)"),
            all => format!("({})", all.join(", ")),
        },
        K::Adt => {
            let mut name = w.cx.s.text(d).to_owned();
            if let Print::Paths(paths, source) = by {
                if w.cx.s.flag(d, LOCAL) {
                    name = local_path(w, d, name, source)?;
                } else {
                    let names = paths.get_or_init(|| w.paths()).to(&w.cx.s, d);
                    name = (names.len() > 1).then(|| names.join("::"))?;
                }
            }
            let args = given(w, t);
            let args = arguments(w, d, &args, by)?;
            name + &listed(w, d, args)?
        }
        K::FnPtr if matches!(by, Print::Editor(_)) => {
            let parts = texts(w, &args, by)?;
            one_of("fn", "unsafe fn") + &called(&parts[1..], &parts[0])
        }
        K::Dyn if matches!(by, Print::Editor(_)) => "dyn ".to_owned() + &bounds(w, (&args, true), by)?,
        K::Alias if matches!(by, Print::Editor(_)) && w.cx.s.kind(d) == Kind::Opaque => {
            let list = w.cx.s.list(w.cx.s.def(d).bounds).to_vec();
            let list: Vec<T> = list.into_iter().map(|c| w.cx.s.t.subst(c, t)).collect();
            "impl ".to_owned() + &bounds(w, (&list, false), by)?
        }
        _ => return None,
    })
}

fn texts(w: &mut World<'_>, all: &[T], by: Print<'_>) -> Option<Vec<String>> {
    all.iter().map(|t| text(w, *t, by)).collect()
}

/// The arguments for the own parameters of a type or a trait. The type of its parameter decides the text of a constant.
fn arguments(w: &mut World<'_>, d: D, all: &[T], by: Print<'_>) -> Option<Vec<String>> {
    let parameters = w.cx.s.list(w.cx.s.def(d).generics).as_chunks::<3>().0.to_vec();
    let one = |(t, [_, flag, _]): (&T, [u32; 3])| match w.cx.s.t.number_of(*t) {
        Some(n) => w.printed(n, constant_type(flag)?),
        None => text(w, *t, by),
    };
    all.iter().zip(parameters).map(one).collect()
}

/// The inputs and the output of a function.
fn called(inputs: &[String], output: &str) -> String {
    let output = if output == "()" {
        String::new()
    } else {
        format!(" -> {output}")
    };
    format!("({}){output}", inputs.join(", "))
}

/// The arguments of a path. rustc prints each lifetime, so more than two of them are not known.
fn listed(w: &World<'_>, d: D, args: Vec<String>) -> Option<String> {
    let lifetimes = w.cx.s.lifetimes(d);
    let mut parts = vec!["'_".to_owned(); lifetimes as usize];
    parts.extend(args);
    (lifetimes <= 2).then(|| {
        if parts.is_empty() {
            String::new()
        } else {
            format!("<{}>", parts.join(", "))
        }
    })
}

/// The bounds of a type. A trait has the values of its own associated types. The auto traits of a `dyn` come last, in the
/// order of their names.
fn bounds(w: &mut World<'_>, (clauses, dynamic): (&[T], bool), by: Print<'_>) -> Option<String> {
    let (k, mut out) = (w.cx.k, Vec::new());
    let values: Vec<(D, T)> = (clauses.iter())
        .filter(|c| w.cx.s.t.kind(**c) == K::Gives)
        .map(|c| (w.cx.s.t.def(*c), w.cx.s.t.arg(*c, 0)))
        .collect();
    for &c in clauses {
        let (of, args) = (w.cx.s.t.def(c), w.cx.s.t.args(c).to_vec());
        if w.cx.s.t.kind(c) != K::Is || of == k.sized {
            continue;
        }
        let name = w.cx.s.text(of).to_owned();
        if [k.fn_, k.fn_mut, k.fn_once].contains(&of) {
            let output = values.iter().find(|(d, _)| *d == k.fn_output)?.1;
            let inputs = w.cx.s.t.args(*args.get(1)?).to_vec();
            out.push((false, name + &called(&texts(w, &inputs, by)?, &text(w, output, by)?)));
            continue;
        }
        let mut parts = arguments(w, of, &args[1..], by)?;
        for &(d, value) in &values {
            if w.cx.s.def(d).parent == of {
                let value = text(w, value, by)?;
                parts.push(format!("{} = {value}", w.cx.s.text(d)));
            }
        }
        out.push((w.cx.s.flag(of, AUTO), name + &listed(w, of, parts)?));
    }
    if dynamic {
        out.sort();
    }
    let out: Vec<String> = out.into_iter().map(|(_, text)| text).collect();
    (!out.is_empty()).then(|| out.join(" + "))
}

/// The arguments of a struct, an enum or a union without the last ones that have their default value.
pub(crate) fn given(w: &mut World<'_>, t: T) -> Vec<T> {
    let mut args = w.cx.s.t.args(t).to_vec();
    let generics = w.cx.s.def(w.cx.s.t.def(t)).generics;
    while let Some(i) = args.len().checked_sub(1) {
        let default = w.cx.s.list(generics).get(i * 3 + 2).copied().unwrap_or(NO);
        if default == NO {
            break;
        }
        let default = w.cx.s.t.subst(default, t);
        if w.cx.normal(default) != args[i] {
            break;
        }
        args.pop();
    }
    args
}

/// A struct, an enum or a union with these arguments. A missing one has its default value, or it is not known.
fn applied(w: &mut World<'_>, d: D, mut args: Vec<T>) -> T {
    if d == NO {
        return Terms::ERROR;
    }
    let generics = w.cx.s.list(w.cx.s.def(d).generics).to_vec();
    for parameter in generics.as_chunks::<3>().0.iter().skip(args.len()) {
        let default = match parameter[2] {
            NO => Terms::ERROR,
            default => {
                let by = w.tuple(&args);
                let default = w.cx.s.t.subst(default, by);
                w.cx.normal(default)
            }
        };
        args.push(default);
    }
    w.make(K::Adt, &[d], &args)
}
