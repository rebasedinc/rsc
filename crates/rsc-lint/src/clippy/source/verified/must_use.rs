//! The pinned rules for `#[must_use]` on a function: `double_must_use`, `must_use_unit`, `must_use_without_reason` and
//! `must_use_candidate`.

use super::*;
use rsc_analysis::{SelfKind, Ty};
use rsc_resolve::Named;

/// The most aliases, definitions and implementations that the answers for one function enter.
const SCOPES: usize = 512;

const UNIT: &str = "this unit-returning function has a `#[must_use]` attribute";
const DOUBLE: &str = "this function has a `#[must_use]` attribute with no message, but returns a type already considered as `#[must_use]`";

/// The stable types and traits of the standard library with `#[must_use]`, by their module below the crate.
const MARKED: [(&str, &[&str]); 27] = [
    ("ascii", &["EscapeDefault"]),
    ("backtrace", &["Backtrace"]),
    ("collections::binary_heap", &["Iter"]),
    (
        "collections::btree_map",
        &[
            "ExtractIf",
            "IntoKeys",
            "IntoValues",
            "Iter",
            "IterMut",
            "Keys",
            "Range",
            "RangeMut",
            "Values",
            "ValuesMut",
        ],
    ),
    (
        "collections::btree_set",
        &[
            "Difference",
            "ExtractIf",
            "Intersection",
            "Iter",
            "Range",
            "SymmetricDifference",
            "Union",
        ],
    ),
    ("collections::hash_map", &["ExtractIf"]),
    (
        "collections::hash_set",
        &[
            "Difference",
            "ExtractIf",
            "Intersection",
            "SymmetricDifference",
            "Union",
        ],
    ),
    ("collections::linked_list", &["ExtractIf", "Iter", "IterMut"]),
    ("env", &["Args", "ArgsOs", "SplitPaths"]),
    (
        "fmt",
        &["DebugList", "DebugMap", "DebugSet", "DebugStruct", "DebugTuple"],
    ),
    ("fs", &["FileTimes"]),
    ("future", &["Future", "Pending", "PollFn", "Ready"]),
    ("io", &["StderrLock", "StdinLock", "StdoutLock"]),
    (
        "iter",
        &[
            "Chain",
            "Cloned",
            "Copied",
            "Cycle",
            "Empty",
            "Enumerate",
            "Filter",
            "FilterMap",
            "FlatMap",
            "Flatten",
            "Fuse",
            "Inspect",
            "Iterator",
            "Map",
            "MapWhile",
            "Peekable",
            "Rev",
            "Scan",
            "Skip",
            "SkipWhile",
            "StepBy",
            "Take",
            "TakeWhile",
            "Zip",
        ],
    ),
    ("net", &["Incoming"]),
    (
        "ops",
        &[
            "AsyncFn",
            "AsyncFnMut",
            "AsyncFnOnce",
            "ControlFlow",
            "Fn",
            "FnMut",
            "FnOnce",
        ],
    ),
    ("os::unix::net", &["Incoming"]),
    ("path", &["Ancestors", "Components", "Iter"]),
    ("process", &["CommandArgs", "CommandEnvs", "ExitCode"]),
    ("result", &["Result"]),
    (
        "slice",
        &[
            "ArrayWindows",
            "ChunkBy",
            "ChunkByMut",
            "Chunks",
            "ChunksExact",
            "ChunksExactMut",
            "ChunksMut",
            "EscapeAscii",
            "Iter",
            "IterMut",
            "RChunks",
            "RChunksExact",
            "RChunksExactMut",
            "RChunksMut",
            "RSplit",
            "RSplitMut",
            "RSplitN",
            "RSplitNMut",
            "Split",
            "SplitInclusive",
            "SplitInclusiveMut",
            "SplitMut",
            "SplitN",
            "SplitNMut",
            "Windows",
        ],
    ),
    (
        "str",
        &["Bytes", "CharIndices", "Chars", "Lines", "LinesAny", "Utf8Chunks"],
    ),
    ("string", &["IntoChars"]),
    ("sync", &["MutexGuard", "RwLockReadGuard", "RwLockWriteGuard"]),
    ("task", &["Poll"]),
    ("thread", &["Builder"]),
    ("vec", &["ExtractIf"]),
];

// Whether an item of the standard library has the attribute. The path starts below its crate.
fn standard(path: &str) -> bool {
    path.rsplit_once("::")
        .is_some_and(|(module, name)| MARKED.iter().any(|(m, names)| *m == module && names.contains(&name)))
}

// The path of a name of the standard prelude, below its crate. A name without a meaning for these rules has no module.
fn prelude(name: &str) -> Option<String> {
    let module = match name {
        "AsyncFn" | "AsyncFnMut" | "AsyncFnOnce" | "Fn" | "FnMut" | "FnOnce" => "ops",
        "Box" => "boxed",
        "DoubleEndedIterator" | "ExactSizeIterator" | "Iterator" => "iter",
        "Future" => "future",
        "Result" => "result",
        _ if name == "IntoFuture" || rsc_resolve::PRELUDE.contains(&name) => return Some(name.to_owned()),
        _ => return None,
    };
    Some(format!("{module}::{name}"))
}

/// The `#[must_use]` attribute of an item.
struct Mark {
    range: Span,
    reason: bool,
    /// The attribute does not stand in a `cfg_attr`.
    alone: bool,
}

// The attribute that the configuration keeps.
fn mark(item: Node<'_>, exports: Exports<'_>) -> Option<Mark> {
    let mut attributes = item.child_nodes().filter(|a| a.kind() == N::Attribute);
    attributes.find_map(|a| {
        let alone = match src(child(a, N::Path)?) {
            "must_use" => true,
            "cfg_attr" => false,
            _ => return None,
        };
        let list = if alone { a } else { child(a, N::TokenTree)? };
        let parts: Vec<(Span, &str)> = list
            .children()
            .filter_map(|c| match c {
                Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => None,
                Element::Token(_, r) => Some((r.clone(), slice(list, r))),
                Element::Node(n) => Some((n.range(), src(n))),
            })
            .collect();
        let at = (1..parts.len()).find(|i| parts[*i].1 == "must_use" && (alone || parts[i - 1].1 == ","))?;
        let reason = parts.get(at + 1).is_some_and(|(_, t)| *t == "=" || t.starts_with('('));
        let last = parts.get(at + 2).filter(|_| reason).unwrap_or(&parts[at]);
        let range = if alone {
            a.range()
        } else {
            parts[at].0.start..last.0.end
        };
        exports.active(a).then_some(Mark { range, reason, alone })
    })
}

/// The rule that asks for a reason in the attribute.
pub(super) const REASON: &str = "clippy::must_use_without_reason";

/// The findings of one function. `holder` is the item whose body holds the function, `reason` tells that
/// `must_use_without_reason` is on, and `candidate` that `must_use_candidate` is.
pub(super) fn check<'a>(
    f: Node<'a>,
    holder: Option<Node<'a>>,
    exports: Exports<'a>,
    [reason, candidate]: [bool; 2],
    out: &mut Output,
) {
    let holder = holder.filter(|h| !word(*h, "mod"));
    let method = holder.is_some_and(|h| word(h, "impl") || word(h, "trait"));
    // Another language defines the functions of an `extern` block.
    if holder.is_some() && !method {
        return;
    }
    let mark = mark(f, exports);
    // The compiler warns about each unused future.
    if mark.is_none() && !(candidate && exports.public(f) && !word(f, "async")) {
        return;
    }
    let output = child(f, N::Type);
    let nothing = !word(f, "async")
        && match output.map(Form::of) {
            None | Some(Some(Form::Never)) => true,
            Some(Some(Form::Tuple(all))) => all.is_empty(),
            _ => false,
        };
    let mut reader = Reader::new(f, holder, exports);
    let start = declared(f).start;
    let Some(mark) = mark else {
        if !nothing
            && output.and_then(|t| reader.used(t, 0)) == Some(false)
            && !params(f).any(|p| reader.passes(p) != Some(false))
            && pure(f, holder, exports)
        {
            let Some(id) = ident(f) else { return };
            let kind = if method { "method" } else { "function" };
            let line = slice(f, 0..start).rsplit('\n').next().unwrap_or_default();
            let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
            // An attribute without a reason is a finding of the other rule.
            let (mode, text) = if exports.on(REASON, start).unwrap_or(reason) {
                (PLACEHOLDERS, "#[must_use = \"<REASON>\"]")
            } else {
                (MACHINE, "#[must_use]")
            };
            out.add(
                "clippy::must_use_candidate",
                format!("this {kind} could have a `#[must_use]` attribute"),
                id,
            )
            .edit(start..start, mode, format!("{text}\n{indent}"));
        }
        return;
    };
    let close = f.children().filter_map(|c| match c {
        Element::Token(Kind::Punct(b')'), r) => Some(r.end),
        _ => None,
    });
    let Some(end) = output.map(|t| t.range().end).or_else(|| close.last()) else {
        return;
    };
    let hit = if nothing {
        out.add("clippy::must_use_unit", UNIT, start..end)
    } else if mark.reason {
        return;
    } else if output.and_then(|t| reader.used(t, 0)) == Some(true) {
        out.add("clippy::double_must_use", DOUBLE, start..end)
    } else {
        let message = "`#[must_use]` attribute without a reason";
        let hit = out.add(REASON, message, mark.range.clone());
        if mark.alone {
            hit.edit(mark.range, PLACEHOLDERS, "#[must_use = \"<REASON>\"]");
        }
        return;
    };
    if mark.alone {
        // Another attribute or documentation can follow. Remove only this attribute and its line break.
        let rest = slice(f, mark.range.end..f.range().end);
        hit.edit(
            mark.range.start..mark.range.end + rest.len() - rest.trim_start().len(),
            MACHINE,
            "",
        );
    }
}

// Whether a caller has a use for the attribute: no foreign code calls the function, and nothing outside it changes.
fn pure(f: Node<'_>, holder: Option<Node<'_>>, exports: Exports<'_>) -> bool {
    let Some(body) = child(f, N::Block) else { return false };
    // A trait fixes the attributes of its functions.
    if holder.is_some_and(|h| word(h, "impl") && word(h, "for")) {
        return false;
    }
    let called = ["no_mangle", "proc_macro", "proc_macro_attribute", "proc_macro_derive"];
    let mut attributes = f.child_nodes().filter(|a| a.kind() == N::Attribute);
    if attributes.any(|a| called.iter().any(|name| token(a, name).is_some())) {
        return false;
    }
    let entry = exports.file == 0 && name(f) == Some("main") && holder.is_none();
    !entry && !outside(f, body, exports)
}

// Whether the body can change a value that is not a local: it assigns to a static, borrows one as mutable, or passes
// one that can change to a call. A function counts as such an argument. The pinned rule does not read closures.
fn outside(f: Node<'_>, body: Node<'_>, exports: Exports<'_>) -> bool {
    let typed = exports.typed(f);
    let own = |path: Node<'_>| {
        let start = path.range().start;
        typed.as_ref().is_some_and(|t| t.locals().at(start).is_some())
    };
    // The static or the constant whose field or element an expression names.
    let global = |mut e: Node<'_>| {
        loop {
            e = unwrapped(e);
            match e.kind() {
                N::Path => return !own(e),
                N::Postfix if !word(e, "(") && !word(e, "?") && !word(e, "await") => match first(e) {
                    Some(value) => e = value,
                    None => return false,
                },
                _ => return false,
            }
        }
    };
    let changes = |e: Node<'_>| !typed.as_ref().and_then(|t| t.ty(e)).is_some_and(|ty| fixed(&ty));
    let closures: Vec<Span> = nodes(body, N::Expression)
        .filter(|e| word(*e, "|") || word(*e, "async"))
        .map(|e| e.range())
        .collect();
    body.descendants_pruned(|k| k == N::Item)
        .filter(|n| {
            !closures
                .iter()
                .any(|c| c.start <= n.range().start && n.range().end <= c.end)
        })
        .any(|n| match n.kind() {
            N::Binary => binary(n).is_some_and(|[target, operator, _]| equal::assigns(operator) && global(target)),
            N::Prefix => references::prefix(n).is_some_and(|(operator, target)| {
                operator.starts_with('&') && operator.ends_with("mut") && global(target)
            }),
            N::Postfix if word(n, "(") => {
                let receiver = n.method_receiver();
                let mut arguments = receiver.into_iter().chain(n.child_nodes().skip(1));
                arguments.any(|e| global(e) && changes(unwrapped(e)))
            }
            _ => false,
        })
}

// Whether nothing can change through a value of the type.
fn fixed(ty: &Ty) -> bool {
    match ty {
        Ty::Ref(mutable, inner) => !mutable && fixed(inner),
        Ty::Slice(inner) | Ty::Array(inner, _) => fixed(inner),
        Ty::Tuple(all) => all.iter().all(fixed),
        Ty::Std(name, all) => (FROZEN.contains(name) || INLINE.contains(name)) && all.iter().all(fixed),
        _ => false,
    }
}

/// The form of a written type.
enum Form<'a> {
    Never,
    /// A tuple, or the unit type without an element.
    Tuple(Vec<Node<'a>>),
    /// The element and the length of an array.
    Array(Node<'a>, Node<'a>),
    Slice(Node<'a>),
    /// The target of a reference or of a pointer. With `true`, a user can change the target.
    Pointer(Node<'a>, bool),
    Function,
    /// The traits of an `impl` type or, without `true`, of a `dyn` type.
    Traits(Vec<Node<'a>>, bool),
    Path(Node<'a>),
}

impl<'a> Form<'a> {
    // A macro or a placeholder has no form.
    fn of(mut ty: Node<'a>) -> Option<Self> {
        while src(ty).starts_with('(')
            && !word(ty, ",")
            && let Some(inner) = child(ty, N::Type)
        {
            ty = inner;
        }
        let part = |c: Element<'a>| match c {
            Element::Token(Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_), _) => None,
            Element::Token(_, r) => Some((slice(ty, r), None)),
            Element::Node(n) => Some((src(n), Some(n))),
        };
        let mut parts = ty.children().filter_map(part);
        let (text, node) = parts.next()?;
        Some(match text {
            "!" => Self::Never,
            "(" => Self::Tuple(ty.child_nodes().filter(|c| c.kind() == N::Type).collect()),
            "[" if word(ty, ";") => Self::Array(first(ty)?, arg(ty)?),
            "[" => Self::Slice(first(ty)?),
            "&" | "*" => Self::Pointer(child(ty, N::Type)?, word(ty, "mut")),
            "impl" | "dyn" => Self::Traits(paths(ty), text == "impl"),
            "fn" | "unsafe" | "extern" => Self::Function,
            "for" if child(ty, N::Type).is_some() => Self::Function,
            _ => Self::Path(node.filter(|n| n.kind() == N::Path && parts.next().is_none())?),
        })
    }
}

/// The names that a written type can use.
#[derive(Clone, Copy)]
struct Scope<'a> {
    exports: Exports<'a>,
    /// The item whose scope binds the names, with its generic parameters.
    item: Node<'a>,
    /// The implementation or the trait around a function.
    holder: Option<Node<'a>>,
    /// The path that names the item, and the scope that writes this path.
    by: Option<(Node<'a>, usize)>,
}

/// What a path in a type names.
enum Target<'a> {
    /// A generic parameter, or `Self` in a trait.
    Parameter,
    /// The `type` item of `Self::Name` in the trait or the implementation around the function.
    Associated(Node<'a>),
    /// The type that stands for a parameter or for `Self`, with its scope.
    Type(Node<'a>, usize),
    /// An item of the crate, by its own scope.
    Item(usize),
    /// An item of the standard library, by its path below the crate.
    Standard(String),
    /// The name of an item of another crate.
    Foreign(String),
}

/// Reads the written types of one function. Each unknown name gives no answer.
struct Reader<'a> {
    scopes: Vec<Scope<'a>>,
}

impl<'a> Reader<'a> {
    fn new(f: Node<'a>, holder: Option<Node<'a>>, exports: Exports<'a>) -> Self {
        let scope = Scope {
            exports,
            item: f,
            holder,
            by: None,
        };
        Self { scopes: vec![scope] }
    }

    // The index of a new scope, unless the answer has entered too many.
    fn enter(&mut self, scope: Scope<'a>) -> Option<usize> {
        self.scopes.push(scope);
        (self.scopes.len() <= SCOPES).then_some(self.scopes.len() - 1)
    }

    fn target(&mut self, path: Node<'a>, at: usize) -> Option<Target<'a>> {
        let scope = *self.scopes.get(at)?;
        let Scope {
            exports,
            item,
            holder,
            by,
        } = scope;
        let names = defaults::words(path);
        // A path such as `<T as Trait>::Name` has no plain name.
        let (&head, rest) = names.split_first().filter(|_| !word(path, "<"))?;
        if let Some((index, default)) = parameter(item, head) {
            return match by.filter(|_| rest.is_empty()) {
                None => rest.is_empty().then_some(Target::Parameter),
                Some((path, outer)) => match arguments(path).get(index) {
                    Some(ty) => Some(Target::Type(*ty, outer)),
                    None => default.map(|ty| Target::Type(ty, at)),
                },
            };
        }
        if holder.is_some_and(|h| parameter(h, head).is_some()) {
            return rest.is_empty().then_some(Target::Parameter);
        }
        if head == "Self" {
            return match rest {
                [] => self.receiver(at),
                [key] => items(holder?)
                    .find(|i| word(*i, "type") && name(*i) == Some(key))
                    .map(Target::Associated),
                _ => None,
            };
        }
        match exports.facts.named(exports.file, item.range().start, &names, false)? {
            Named::Local(file, start) => {
                let types = exports
                    .types
                    .and_then(|t| t.declaration(&Ty::Local(file, start, Vec::new())));
                let item = types.map(|(_, i)| i).or_else(|| exports.definition(file, start))?;
                let scope = Scope {
                    exports: Exports { file, ..exports },
                    item,
                    holder: None,
                    by: Some((path, at)),
                };
                self.enter(scope).map(Target::Item)
            }
            Named::Foreign(whole) => match whole.split_once("::") {
                Some(("std" | "core" | "alloc", rest)) => Some(Target::Standard(rest.to_owned())),
                _ => Some(Target::Foreign(whole)),
            },
            Named::Free | Named::Glob(true) if rest.is_empty() => prelude(head).map(Target::Standard),
            _ => None,
        }
    }

    // The type `Self`.
    fn receiver(&mut self, at: usize) -> Option<Target<'a>> {
        let scope = *self.scopes.get(at)?;
        let holder = scope.holder?;
        if word(holder, "trait") {
            return Some(Target::Parameter);
        }
        let own = holder.child_nodes().filter(|c| c.kind() == N::Type).last()?;
        let scope = Scope {
            item: holder,
            holder: None,
            ..scope
        };
        Some(Target::Type(own, self.enter(scope)?))
    }

    /// Whether the compiler warns about an unused value of the type.
    fn used(&mut self, ty: Node<'a>, at: usize) -> Option<bool> {
        // A type without a value counts as trivial, also with the attribute.
        if self.empty(ty, at)? {
            return Some(false);
        }
        match Form::of(ty)? {
            Form::Never | Form::Slice(_) | Form::Pointer(..) | Form::Function => Some(false),
            Form::Tuple(all) => any(all.into_iter().map(|t| self.used(t, at))),
            // The length must be a number. An array without an element has nothing to use.
            Form::Array(element, length) if length.kind() == N::Literal => match integer(length)? {
                0 => Some(false),
                _ => self.used(element, at),
            },
            Form::Array(..) => Some(false),
            Form::Traits(traits, above) => self.bounded(&traits, at, above),
            Form::Path(path) => match self.target(path, at)? {
                Target::Parameter => Some(false),
                Target::Type(ty, scope) => self.used(ty, scope),
                Target::Item(own) => {
                    let item = self.scopes[own].item;
                    if word(item, "type") {
                        return self.used(child(item, N::Type)?, own);
                    }
                    self.marked(own)
                }
                // The compiler reads the bounds in the trait, not the type in an implementation.
                Target::Associated(item) if child(item, N::Type).is_none() => self.bounded(&paths(item), at, true),
                Target::Associated(_) | Target::Foreign(_) => None,
                Target::Standard(whole) => {
                    let all = arguments(path);
                    // `Result<T, E>` without a value of `E` is a `T`, and `ControlFlow<B, C>` without a `B` is a `C`.
                    let (value, other) = match whole.as_str() {
                        "boxed::Box" | "pin::Pin" => return self.used(*all.first()?, at),
                        "result::Result" => (all.first(), all.get(1)),
                        "ops::ControlFlow" => (all.get(1), all.first()),
                        // An alias of `Result` with an error that has a value.
                        "io::Result"
                        | "fmt::Result"
                        | "thread::Result"
                        | "sync::LockResult"
                        | "sync::TryLockResult" => {
                            return Some(true);
                        }
                        _ => return Some(standard(&whole)),
                    };
                    match other {
                        Some(other) if self.empty(*other, at)? => value.map_or(Some(false), |v| self.used(*v, at)),
                        _ => Some(true),
                    }
                }
            },
        }
    }

    // Whether an item of the crate has the attribute. An attribute that the host cannot decide gives no answer.
    fn marked(&self, own: usize) -> Option<bool> {
        let Scope { exports, item, .. } = *self.scopes.get(own)?;
        let undecided = |a: Node<'_>| {
            a.kind() == N::Attribute
                && token(a, "must_use").is_some()
                && exports.facts.active(exports.file, &a.range()).is_none()
        };
        if mark(item, exports).is_some() {
            return Some(true);
        }
        (!item.child_nodes().any(undecided)).then_some(false)
    }

    // Whether one of the traits has the attribute. With `above`, the traits that a trait requires count too.
    fn bounded(&mut self, traits: &[Node<'a>], at: usize, above: bool) -> Option<bool> {
        any(traits.iter().map(|path| match self.target(*path, at)? {
            Target::Item(own) => {
                let item = self.scopes[own].item;
                match self.marked(own)? {
                    false if above => {
                        // A bound of `Self` in the `where` clause is a required trait too.
                        if child(item, N::Where).is_some_and(|w| token(w, "Self").is_some()) {
                            return None;
                        }
                        self.bounded(&paths(item), own, true)
                    }
                    found => Some(found),
                }
            }
            Target::Standard(whole) => {
                let iterator = [
                    "iter::DoubleEndedIterator",
                    "iter::ExactSizeIterator",
                    "iter::FusedIterator",
                ];
                Some(standard(&whole) || above && iterator.contains(&whole.as_str()))
            }
            _ => None,
        }))
    }

    /// Whether the type has no value, such as `!` or an enum without variants.
    fn empty(&mut self, ty: Node<'a>, at: usize) -> Option<bool> {
        match Form::of(ty)? {
            Form::Never => Some(true),
            Form::Tuple(all) => any(all.into_iter().map(|t| self.empty(t, at))),
            Form::Array(element, length) => match (self.empty(element, at)?, length.kind()) {
                (false, _) => Some(false),
                (true, N::Literal) => Some(integer(length)? > 0),
                _ => None,
            },
            Form::Slice(_) | Form::Pointer(..) | Form::Function | Form::Traits(..) => Some(false),
            Form::Path(path) => match self.target(path, at)? {
                Target::Parameter => Some(false),
                Target::Type(ty, scope) => self.empty(ty, scope),
                Target::Associated(item) => child(item, N::Type).map_or(Some(false), |ty| self.empty(ty, at)),
                Target::Item(own) => self.vacant(own),
                Target::Standard(whole) => match whole.as_str() {
                    "convert::Infallible" | "string::ParseError" => Some(true),
                    "result::Result" | "ops::ControlFlow" => match arguments(path).as_slice() {
                        [a, b] => Some(self.empty(*a, at)? && self.empty(*b, at)?),
                        _ => Some(false),
                    },
                    _ => Some(false),
                },
                // The usual names of an empty type.
                Target::Foreign(whole) => {
                    let name = whole.rsplit("::").next().unwrap_or_default();
                    (!["Infallible", "Never", "Uninhabited", "Void"].contains(&name)).then_some(false)
                }
            },
        }
    }

    // Whether a definition of the crate has no value.
    fn vacant(&mut self, own: usize) -> Option<bool> {
        let item = self.scopes.get(own)?.item;
        if word(item, "type") {
            return self.empty(child(item, N::Type)?, own);
        }
        if word(item, "enum") {
            let mut found = Some(true);
            for variant in self.parts(item, own) {
                match any(self
                    .parts(variant, own)
                    .into_iter()
                    .map(|x| self.empty(child(x, N::Type)?, own)))
                {
                    Some(true) => {}
                    Some(false) => return Some(false),
                    None => found = None,
                }
            }
            return found;
        }
        let parts = if word(item, "struct") {
            self.parts(item, own)
        } else {
            Vec::new()
        };
        // Another module cannot see that a private field has no value.
        any(parts.into_iter().map(|x| self.empty(child(x, N::Type)?, own))).filter(|empty| !empty)
    }

    // The active fields or variants of a definition.
    fn parts(&self, n: Node<'a>, at: usize) -> Vec<Node<'a>> {
        let exports = self.scopes.get(at).map(|s| s.exports);
        fields(n).filter(|x| exports.is_some_and(|e| e.active(*x))).collect()
    }

    /// Whether a function can change a value of its caller through a parameter. A parameter `_` has no use.
    fn passes(&mut self, parameter: Node<'a>) -> Option<bool> {
        if child(parameter, N::Pattern).is_some_and(|p| src(p) == "_") {
            return Some(false);
        }
        if let Some(ty) = child(parameter, N::Type) {
            return self.changes(ty, 0);
        }
        match (SelfKind::of(parameter)?, self.receiver(0)?) {
            (SelfKind::Exclusive, _) | (_, Target::Parameter) => Some(true),
            (_, Target::Type(own, scope)) => self.changes(own, scope),
            _ => None,
        }
    }

    // Whether a user can change something through a value of the type. A call has an effect of its own.
    fn changes(&mut self, ty: Node<'a>, at: usize) -> Option<bool> {
        match Form::of(ty)? {
            Form::Never | Form::Function | Form::Traits(..) | Form::Pointer(_, true) => Some(true),
            Form::Tuple(all) => any(all.into_iter().map(|t| self.changes(t, at))),
            Form::Array(inner, _) | Form::Slice(inner) | Form::Pointer(inner, false) => self.changes(inner, at),
            Form::Path(path) => match self.target(path, at)? {
                Target::Parameter | Target::Associated(_) => Some(true),
                Target::Type(ty, scope) => self.changes(ty, scope),
                Target::Item(own) if word(self.scopes[own].item, "type") => {
                    self.changes(child(self.scopes[own].item, N::Type)?, own)
                }
                Target::Standard(whole) if matches!(whole.as_str(), "rc::Rc" | "sync::Arc") => {
                    any(arguments(path).into_iter().map(|t| self.changes(t, at)))
                }
                _ => self.cell(ty, at),
            },
        }
    }

    // Whether the memory of a value of the type can hold a cell. The target of a pointer is other memory.
    fn cell(&mut self, ty: Node<'a>, at: usize) -> Option<bool> {
        match Form::of(ty)? {
            Form::Never | Form::Function | Form::Pointer(..) => Some(false),
            Form::Traits(..) => Some(true),
            Form::Tuple(all) => any(all.into_iter().map(|t| self.cell(t, at))),
            Form::Array(inner, _) | Form::Slice(inner) => self.cell(inner, at),
            Form::Path(path) => match self.target(path, at)? {
                Target::Parameter => Some(true),
                Target::Type(ty, scope) => self.cell(ty, scope),
                Target::Item(own) => {
                    let item = self.scopes[own].item;
                    if word(item, "type") {
                        return self.cell(child(item, N::Type)?, own);
                    }
                    let mut parts = self.parts(item, own);
                    if word(item, "enum") {
                        parts = parts.into_iter().flat_map(|v| self.parts(v, own)).collect();
                    }
                    any(parts.into_iter().map(|x| self.cell(child(x, N::Type)?, own)))
                }
                Target::Standard(whole) => {
                    let name = whole.rsplit("::").next().unwrap_or_default();
                    if FROZEN.contains(&name) {
                        return Some(false);
                    }
                    let inline = INLINE.contains(&name).then(|| arguments(path))?;
                    any(inline.into_iter().map(|t| self.cell(t, at)))
                }
                Target::Associated(_) | Target::Foreign(_) => None,
            },
        }
    }
}

/// The standard types without a cell in their own memory, for each argument.
const FROZEN: [&str; 44] = [
    "Arc",
    "BTreeMap",
    "BTreeSet",
    "BinaryHeap",
    "Box",
    "CStr",
    "CString",
    "Duration",
    "HashMap",
    "HashSet",
    "Instant",
    "LinkedList",
    "NonNull",
    "Ordering",
    "OsStr",
    "OsString",
    "Path",
    "PathBuf",
    "PhantomData",
    "Rc",
    "String",
    "SystemTime",
    "Vec",
    "VecDeque",
    "Weak",
    "bool",
    "char",
    "f128",
    "f16",
    "f32",
    "f64",
    "i128",
    "i16",
    "i32",
    "i64",
    "i8",
    "isize",
    "str",
    "u128",
    "u16",
    "u32",
    "u64",
    "u8",
    "usize",
];

/// The standard types that hold a value of each argument in their own memory.
const INLINE: [&str; 9] = [
    "ControlFlow",
    "Cow",
    "NonZero",
    "Option",
    "Poll",
    "Range",
    "Result",
    "Reverse",
    "Wrapping",
];

// Whether one of the answers is `true`. An unknown answer counts only without such an answer.
fn any(answers: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let mut found = Some(false);
    for answer in answers {
        match answer {
            Some(true) => return answer,
            None => found = None,
            Some(false) => {}
        }
    }
    found
}

// The bounds of a trait or of an associated type.
fn paths(item: Node<'_>) -> Vec<Node<'_>> {
    item.child_nodes().filter(|c| c.kind() == N::Path).collect()
}

// The generic arguments of a path, without its lifetimes.
fn arguments(path: Node<'_>) -> Vec<Node<'_>> {
    let list = path.child_nodes().filter(|c| c.kind() == N::Generics).last();
    list.into_iter().flat_map(|l| l.child_nodes()).collect()
}

// The position of a generic parameter of an item among its types and constants, with its default.
fn parameter<'a>(item: Node<'a>, name: &str) -> Option<(usize, Option<Node<'a>>)> {
    let all = parameters::parameters(child(item, N::Generics)?);
    let mut own = all.into_iter().filter(|p| !p.name.starts_with('\'')).enumerate();
    own.find(|(_, p)| p.name == name).map(|(i, p)| (i, p.default))
}
