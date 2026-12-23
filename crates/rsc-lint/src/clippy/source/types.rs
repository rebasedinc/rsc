//! Compare authored standard container types. Resolve all paths and export visibility before calling.
//! These predicates do not infer layout, public reachability or the effects of changing a borrow.

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};
use std::ops::Range;

use super::{REVIEW, SourceMatch, UNSPECIFIED, text};

/// Effective package settings for types and signatures.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Skip changes that would break an exported API.
    pub avoid_breaking_exported_api: bool,
    /// Maximum permitted score for one outer type.
    pub complexity: u64,
    /// Size in bytes at which an element may stay boxed.
    pub vec_box: u64,
}

fn inner(ty: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    let first = ty.child_nodes().next()?;
    match first.kind() {
        N::Type => Some(first),
        N::Path => first
            .child_nodes()
            .find(|n| n.kind() == N::Generics)?
            .child_nodes()
            .find(|n| n.kind() == N::Type),
        _ => None,
    }
}

// References do not increase nesting. Limit the stack to the actual nesting of type nodes.
fn score(ty: SyntaxNode<'_>) -> u64 {
    let mut ends = Vec::new();
    let mut score = 0u64;
    for node in ty.descendants().filter(|n| n.kind() == N::Type) {
        while ends.last().is_some_and(|end| *end <= node.range().start) {
            ends.pop();
        }
        let text = node.text();
        // A binder `for<'a>` holds the function type as its child (pyo3, yoke). The trait of `<X as Trait>::Y`, a
        // const argument in capitals such as `LIMBS` (crypto-bigint) and a function pointer of another ABI
        // (libgit2-sys: `extern "C" fn`) add nothing. Their parts still count.
        let before = ty
            .source()
            .get(..node.range().start)
            .unwrap_or_default()
            .trim_ascii_end();
        let constant = text.len() > 1
            && text.iter().any(u8::is_ascii_uppercase)
            && text
                .iter()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_');
        let foreign = (text.starts_with(b"extern \"") || text.starts_with(b"unsafe extern \""))
            && !text.windows(6).any(|w| w == b"\"Rust\"");
        if (text.starts_with(b"for<")
            && node
                .child_nodes()
                .any(|c| c.kind() == N::Type && c.range().end == node.range().end))
            || before
                .strip_suffix(b"as")
                .and_then(|b| b.last())
                .is_some_and(u8::is_ascii_whitespace)
            || constant
            || foreign
        {
            continue;
        }
        let nest = u64::try_from(ends.len() + 1).expect("type depth fits the syntax index");
        // As the pinned visitor: `impl Trait` and `!` add nothing, and a trait object without lifetime parameters adds
        // 20 at its own depth. Lifetime parameters, also the implicit ones of `&` in `Fn(..)`, make it a function type.
        let sugar = [b"Fn(".as_slice(), b"FnMut(", b"FnOnce("]
            .iter()
            .any(|f| text.windows(f.len()).any(|w| w == *f));
        let bound = text.windows(4).any(|w| w == b"for<") || (sugar && text.contains(&b'&'));
        if text.starts_with(b"&") || text.starts_with(b"*") || text == b"_" {
            score += 1;
        } else if text.starts_with(b"dyn ") && !bound {
            score += 20 * nest;
        } else if !text.starts_with(b"impl ") && text != b"!" {
            let function = [b"fn(".as_slice(), b"unsafe fn(", b"extern \"Rust\" fn(", b"for<"]
                .iter()
                .any(|f| text.starts_with(f));
            let weight = if function || text.starts_with(b"dyn ") { 50 } else { 10 };
            ends.push(node.range().end);
            score += weight * nest;
        }
    }
    score
}

impl Limits {
    /// Compare the outer type of a field, local or argument. Supply the layout of a boxed vector element if sized.
    /// Use direct standard names, default allocators and authored types free of comments.
    ///
    /// # Errors
    /// Return the range of a malformed type or invalid text.
    pub fn check(
        self,
        ty: SyntaxNode<'_>,
        exported: bool,
        element_bytes: Option<u64>,
    ) -> Result<Option<SourceMatch<'static>>, Range<usize>> {
        if ty.kind() != N::Type {
            return Err(ty.range());
        }
        let range = ty.range();
        let hit = |rule, message: &'static str| SourceMatch::new(rule, range.clone(), message);
        if score(ty) > self.complexity {
            return Ok(Some(hit(
                "clippy::type_complexity",
                "very complex type used. Consider factoring parts into `type` definitions",
            )));
        }
        let Some(child) = inner(ty) else { return Ok(None) };
        let name = text(ty)?;
        let content = text(child)?;
        let outer = name.split('<').next();
        let nested = content.split('<').next();
        let leaf = inner(child);
        if name.starts_with('&') {
            let prefix = name.strip_suffix(content).ok_or_else(|| range.clone())?;
            if prefix.ends_with("mut ") {
                if let Some(value) = leaf
                    && content.starts_with('&')
                    && content.strip_suffix(text(value)?).is_some_and(|s| s.ends_with("mut "))
                {
                    return Ok(Some(
                        SourceMatch::new(
                            "clippy::mut_mut",
                            range.start..value.range().start,
                            "multiple successive mutable references",
                        )
                        .suggest(child.range().start..value.range().start, REVIEW, ""),
                    ));
                }
                return Ok(None);
            }
            return Ok(match (nested, leaf) {
                (Some("Box"), Some(value)) => borrowed_box(prefix, value)?.map(|edit| {
                    hit("clippy::borrowed_box", "you seem to be trying to use `&Box<T>`").replace(UNSPECIFIED, edit)
                }),
                (Some("Option"), Some(value)) if value.text().starts_with(b"&") && !text(value)?.contains("mut ") => {
                    Some(
                        hit(
                            "clippy::ref_option_ref",
                            "since `&` implements the `Copy` trait, `&Option<&T>` can be simplified to `Option<&T>`",
                        )
                        .replace(REVIEW, content.to_owned()),
                    )
                }
                _ => None,
            });
        }
        if exported && self.avoid_breaking_exported_api {
            return Ok(None);
        }
        if let Some(outer @ ("Box" | "Rc" | "Arc")) = outer {
            let usage = || {
                SourceMatch::new(
                    "clippy::redundant_allocation",
                    range.clone(),
                    format!("usage of `{name}`"),
                )
            };
            if content.starts_with('&') {
                return Ok(Some(usage().replace(REVIEW, content.to_owned())));
            }
            // A second pointer to a value without a size makes the first pointer thin.
            if let Some(within @ ("Box" | "Rc" | "Arc")) = nested
                && let Some(value) = leaf
                && sized(ty.source(), text(value)?)
            {
                return Ok(Some(if outer == within {
                    usage().replace(REVIEW, format!("{outer}<{}>", text(value)?))
                } else {
                    usage()
                }));
            }
        }
        Ok(match (outer, nested) {
            (Some("Box"), Some("Vec")) => Some(hit(
                "clippy::box_collection",
                "you seem to be trying to use `Box<Vec<..>>`. Consider using just `Vec<..>`",
            )),
            (Some("Option"), Some("Option")) => Some(hit("clippy::option_option", "use of `Option<Option<T>>`")),
            (Some("LinkedList"), _) => Some(hit(
                "clippy::linkedlist",
                "you seem to be using a `LinkedList`! Perhaps you meant some other data structure?",
            )),
            (Some("Rc"), Some("String")) => Some(
                hit("clippy::rc_buffer", "usage of `Rc<T>` when `T` is a buffer type").suggest(
                    child.range(),
                    UNSPECIFIED,
                    "str",
                ),
            ),
            (Some("Rc"), Some("Mutex")) => Some(hit("clippy::rc_mutex", "usage of `Rc<Mutex<_>>`")),
            (Some("Cow"), Some("String")) => Some(
                SourceMatch::new("clippy::owned_cow", child.range(), "needlessly owned Cow type")
                    .replace(UNSPECIFIED, "str"),
            ),
            (Some("Vec"), Some("Box")) if element_bytes.is_some_and(|n| n < self.vec_box) => {
                let value = leaf.ok_or_else(|| ty.range())?;
                Some(
                    hit(
                        "clippy::vec_box",
                        "`Vec<T>` is already on the heap, the boxing is unnecessary",
                    )
                    .replace(UNSPECIFIED, format!("Vec<{}>", text(value)?)),
                )
            }
            _ => None,
        })
    }

    /// Check a free function with a body and directly named standard types.
    /// For the vector argument check, the caller proves that the body needs only slice operations.
    ///
    /// # Errors
    /// Return the range of invalid text or an incomplete declaration.
    pub fn signature(self, item: SyntaxNode<'_>, exported: bool) -> Result<Vec<SourceMatch<'static>>, Range<usize>> {
        let mut out = Vec::new();
        if item.kind() != N::Item {
            return Err(item.range());
        }
        if let Some(result) = item.child_nodes().find(|n| n.kind() == N::Type)
            && exported
            && text(result)?.starts_with("Result<")
            && let Some(params) = result
                .child_nodes()
                .next()
                .and_then(|path| path.child_nodes().find(|n| n.kind() == N::Generics))
            && params
                .child_nodes()
                .nth(1)
                .is_some_and(|ty| ty.kind() == N::Type && ty.text() == b"()")
        {
            // The pinned span starts after the attributes and the docs (once_cell).
            let start = item
                .children()
                .find_map(|c| match c {
                    Element::Node(n) if n.kind() != N::Attribute => Some(n.range().start),
                    Element::Token(k, r)
                        if !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)) =>
                    {
                        Some(r.start)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| item.range().start);
            out.push(SourceMatch::new(
                "clippy::result_unit_err",
                start..result.range().end,
                "this returns a `Result<_, ()>`",
            ));
        }
        let parameters = || {
            item.child_nodes()
                .filter(|n| n.kind() == N::Parameter)
                .filter_map(|p| p.child_nodes().find(|n| n.kind() == N::Type))
        };
        for ty in parameters() {
            out.extend(self.check(ty, exported, None)?);
        }
        let body = item.child_nodes().find(|n| n.kind() == N::Block);
        for p in item.child_nodes().filter(|n| n.kind() == N::Parameter) {
            let Some(ty) = p.child_nodes().find(|n| n.kind() == N::Type) else {
                continue;
            };
            let Some(container) = inner(ty) else { continue };
            let Some(arg) = inner(container) else { continue };
            let value = text(arg)?;
            // The pinned rule compares the adjusted type of a use with the slice type of the signature. A lifetime in
            // the element type is bound there and erased in the use, so only an index, `len`, `is_empty` and
            // `as_ptr` pass (fancy-regex `&Vec<&Info<'_>>`). A type of the file can hide a lifetime.
            let methods = if value.contains(['&', '\'']) || hides_lifetime(p.source(), value) {
                SHADOWING
            } else {
                SLICE_METHODS
            };
            if text(ty)?.starts_with("&Vec<") && slice_uses(p, body, methods) {
                out.push(
                    SourceMatch::new(
                        "clippy::ptr_arg",
                        ty.range(),
                        "writing `&Vec` instead of `&[_]` involves a new object where a slice will do",
                    )
                    .replace(UNSPECIFIED, format!("&[{value}]")),
                );
            } else if !(exported && self.avoid_breaking_exported_api)
                && text(ty)?.starts_with("&Option<")
                && !value.starts_with('&')
            {
                out.push(
                    SourceMatch::new(
                        "clippy::ref_option",
                        item.range(),
                        "it is more idiomatic to use `Option<&T>` instead of `&Option<T>`",
                    )
                    .suggest(ty.range(), UNSPECIFIED, format!("Option<&{value}>")),
                );
            }
        }
        Ok(out)
    }
}

// Whether the node has a token of its own with this text.
fn holds(node: SyntaxNode<'_>, token: &[u8]) -> bool {
    node.children().any(|c| match c {
        Element::Token(_, r) => node.source().get(r) == Some(token),
        Element::Node(_) => false,
    })
}

// The reference to the content of a box. A box of `dyn Any` stays, because `downcast` needs it. More than one bound
// needs parentheses after `&`.
fn borrowed_box(prefix: &str, content: SyntaxNode<'_>) -> Result<Option<String>, Range<usize>> {
    let mut value = content;
    while value.text().starts_with(b"(")
        && let Some(within) = value.child_nodes().next().filter(|n| n.kind() == N::Type)
        && !holds(value, b",")
    {
        value = within;
    }
    let value_text = text(value)?;
    let any =
        |path: SyntaxNode<'_>| path.kind() == N::Path && path.text().rsplit(|b| *b == b':').next() == Some(b"Any");
    if value_text.starts_with("dyn ") && value.child_nodes().any(any) {
        return Ok(None);
    }
    let lifetime = match prefix.trim_start_matches('&').trim() {
        "" | "'_" => String::new(),
        named => format!("{named} "),
    };
    Ok(Some(if holds(value, b"+") {
        format!("&{lifetime}({value_text})")
    } else {
        format!("&{lifetime}{value_text}")
    }))
}

/// Check an unannotated local initialized by the resolved standard mutex constructor.
/// Supply the primitive argument type on targets that support the corresponding atomic operation.
///
/// # Errors
/// Return the affected range if the argument is absent or invalid.
pub fn mutex(call: SyntaxNode<'_>, primitive: &str) -> Result<Option<SourceMatch<'static>>, Range<usize>> {
    if call.kind() != N::Postfix || !call.text().starts_with(b"Mutex::new(") {
        return Ok(None);
    }
    let rule = match primitive {
        "bool" | "usize" | "isize" => "clippy::mutex_atomic",
        "i8" | "u8" | "i16" | "u16" | "i32" | "u32" | "i64" | "u64" => "clippy::mutex_integer",
        _ => return Ok(None),
    };
    let value = text(call.child_nodes().nth(1).ok_or_else(|| call.range())?)?;
    let mut ty = primitive.to_owned();
    ty.get_mut(..1).ok_or_else(|| call.range())?.make_ascii_uppercase();
    Ok(Some(
        SourceMatch::new(rule, call.range(), "using a `Mutex` where an atomic would do")
            .replace(REVIEW, format!("std::sync::atomic::Atomic{ty}::new({value})")),
    ))
}

// The methods that a slice has. A call of one of them on `&Vec<T>` works on the slice.
const SLICE_METHODS: &[&[u8]] = &[
    b"iter",
    b"len",
    b"is_empty",
    b"first",
    b"last",
    b"get",
    b"contains",
    b"starts_with",
    b"ends_with",
    b"to_vec",
    b"windows",
    b"chunks",
    b"chunks_exact",
    b"split_at",
    b"split_first",
    b"split_last",
    b"binary_search",
    b"join",
    b"concat",
    b"as_ptr",
    b"repeat",
];

// The methods of `Vec` that a slice also has. The pinned rule accepts them before it compares types.
const SHADOWING: &[&[u8]] = &[b"len", b"is_empty", b"as_ptr"];

// A struct, enum, union or alias of the file that names the element type and takes a lifetime parameter.
fn hides_lifetime(source: &[u8], value: &str) -> bool {
    let name = value
        .split('<')
        .next()
        .unwrap_or(value)
        .rsplit("::")
        .next()
        .unwrap_or(value)
        .trim();
    ["struct", "enum", "union", "type"].iter().any(|k| {
        let pattern = format!("{k} {name}<'");
        source.windows(pattern.len()).any(|w| w == pattern.as_bytes())
    })
}

// The type has a size: no slice, no trait object, no type of the standard library without a size, no parameter with a
// `?Sized` bound and no struct of the file whose last field has none.
fn sized(source: &[u8], value: &str) -> bool {
    let fat = |t: &str| {
        let name = t.rsplit("::").next().unwrap_or(t);
        t.starts_with("dyn ")
            || t.starts_with('[') && !t.contains(';')
            || matches!(name, "str" | "Path" | "OsStr" | "CStr" | "Self")
    };
    let name = value.split('<').next().unwrap_or(value).trim();
    let source = str::from_utf8(source).unwrap_or_default();
    let last = source.split(&format!("struct {name}")).nth(1).and_then(|rest| {
        let fields = rest.split(['}', ';']).next()?.trim_end().trim_end_matches([')', ',']);
        fields.rsplit([':', ',', '(']).next()
    });
    let bound = [":", " :"].iter().any(|colon| {
        source.split(&format!("{name}{colon}")).skip(1).any(|rest| {
            rest.split([',', '>', '{', ';', ')'])
                .next()
                .is_some_and(|b| b.contains("?Sized"))
        })
    });
    !fat(value) && !last.is_some_and(|t| fat(t.trim())) && !bound
}

// Each use of the parameter works on a slice, as the pinned `check_ptr_arg_usage` reads it: an index, or a call of
// one of `methods`. Another use, such as `for x in v`, `f(v)` or a field value `x: v`, needs the `Vec` (ipnet,
// wasm-bindgen). A name that starts with `_` stays.
fn slice_uses(p: SyntaxNode<'_>, body: Option<SyntaxNode<'_>>, methods: &[&[u8]]) -> bool {
    let Some(name) = p
        .child_nodes()
        .next()
        .filter(|n| n.kind() == N::Pattern)
        .map(|n| n.text())
    else {
        return false;
    };
    if name.starts_with(b"_") || !name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_') {
        return false;
    }
    let Some(body) = body else { return true };
    let words: Vec<&[u8]> = body
        .tokens()
        .filter(|(k, _)| !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
        .filter_map(|(_, r)| body.source().get(r))
        .collect();
    words.iter().enumerate().filter(|(_, w)| **w == name).all(|(k, _)| {
        let before = |d: usize| k.checked_sub(d).and_then(|k| words.get(k)).copied();
        let next = |d: usize| words.get(k + d).copied();
        let colon = Some(b":".as_slice());
        // A field or a path segment `a::name` of the same name is no use of the parameter.
        before(1) == Some(b".".as_slice())
            || (before(1) == colon && before(2) == colon)
            || next(1) == Some(b"[".as_slice())
            || (next(1) == Some(b".".as_slice())
                && next(2).is_some_and(|m| methods.contains(&m))
                && next(3) == Some(b"(".as_slice()))
    })
}
