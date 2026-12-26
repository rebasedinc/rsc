//! The pinned rules on the written type of a field and of a parameter. They read the names of the standard library as the
//! source spells them.

use super::*;

pub(super) const ROWS: &[Row] = &[
    Row(
        "borrowed_box box_collection linkedlist mut_mut option_option owned_cow rc_buffer rc_mutex \
         redundant_allocation ref_option_ref type_complexity",
        Check::Node(&[Form::Field, Form::Parameter], container),
    ),
    Row("ptr_arg ref_option", Check::Node(&[Form::Parameter], borrowed)),
    Row("result_unit_err", Check::Node(&[Form::Fn], unit_error)),
];

// Whether another crate can name the item, the field or the function.
fn reachable(cx: &Cx<'_>, n: Node<'_>) -> bool {
    let level = cx.facts(n).and_then(|i| i.effective);
    level.is_some_and(|e| e.reachable == rsc_resolve::Visibility::Public)
}

// A function with a body whose signature no trait decides.
fn own(cx: &Cx<'_>, f: Node<'_>) -> bool {
    let implements = |i| form(i) == Form::Impl && word(i, "for");
    child(f, N::Block).is_some() && !cx.parents(f).any(implements)
}

// The function whose parameter `p` is. A closure has parameters of its own.
fn taker<'a>(cx: &Cx<'a>, p: Node<'a>) -> Option<Node<'a>> {
    cx.parents(p).next().filter(|f| function(*f) && own(cx, *f))
}

// The type behind a reference, or the first type argument.
fn within(ty: Node<'_>) -> Option<Node<'_>> {
    let first = first(ty)?;
    match first.kind() {
        N::Type => Some(first),
        N::Path => child(child(first, N::Generics)?, N::Type),
        _ => None,
    }
}

// The score of the pinned visitor. A reference adds one and does not nest its target.
fn score(n: Node<'_>, nest: usize) -> usize {
    let parts = |nest| n.child_nodes().map(|c| score(c, nest)).sum::<usize>();
    if n.kind() != N::Type {
        return parts(nest);
    }
    let text = src(n);
    // The function type behind a binder `for<'a>`, the trait of `<X as Trait>::Y`, a constant such as `LIMBS` and a
    // function pointer of another ABI add nothing of their own.
    let binder = text.starts_with("for<") && child(n, N::Type).is_some_and(|c| c.range().end == n.range().end);
    let before = slice(n, 0..n.range().start).trim_end().strip_suffix("as");
    let constant = text.len() > 1
        && text.contains(|c: char| c.is_ascii_uppercase())
        && text
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    let external = ["extern \"", "unsafe extern \""].iter().any(|p| text.starts_with(p));
    if binder
        || before.is_some_and(|b| b.ends_with(char::is_whitespace))
        || constant
        || external && !text.contains("\"Rust\"")
    {
        return parts(nest);
    }
    // A trait object with lifetime parameters, also the implicit ones of `&` in `Fn(..)`, counts as a function.
    let called = ["Fn(", "FnMut(", "FnOnce("].iter().any(|f| text.contains(f));
    let bound = text.contains("for<") || called && text.contains('&');
    let functions = ["fn(", "unsafe fn(", "extern \"Rust\" fn(", "for<", "dyn "];
    if text.starts_with(['&', '*']) || text == "_" {
        1 + parts(nest)
    } else if text.starts_with("dyn ") && !bound {
        20 * nest + parts(nest)
    } else if text == "!" {
        0
    } else if text.starts_with("impl ") {
        // A type parameter: its bounds do not count.
        10 * nest
    } else if functions.iter().any(|f| text.starts_with(f)) {
        50 * nest + parts(nest + 1)
    } else {
        10 * nest + parts(nest + 1)
    }
}

fn container<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let owner = if n.kind() == N::Field { Some(n) } else { taker(cx, n) };
    let (Some(owner), Some(ty)) = (owner, child(n, N::Type)) else {
        return;
    };
    if score(ty, 1) > cx.limit("type-complexity-threshold") {
        out.add(
            "clippy::type_complexity",
            "very complex type used. Consider factoring parts into `type` definitions",
            ty.range(),
        );
        return;
    }
    let Some(content) = within(ty) else { return };
    let (text, held) = (src(ty), src(content));
    let name = |t: &'a str| t.split('<').next().unwrap_or(t);
    let leaf = within(content);
    if text.starts_with('&') {
        reference(ty, content, out);
        return;
    }
    if reachable(cx, owner) && cx.config.boolean("avoid-breaking-exported-api") != Some(false) {
        return;
    }
    let pointer = |t| matches!(t, "Arc" | "Box" | "Rc");
    let (outer, nested) = (name(text), name(held));
    if pointer(outer) {
        let rule = "clippy::redundant_allocation";
        let message = format!("usage of `{text}`");
        if held.starts_with('&') {
            out.add(rule, message, ty.range()).replace(REVIEW, held.to_owned());
            return;
        }
        // A second pointer to a value without a size makes the first pointer thin.
        if let Some(value) = leaf.map(src).filter(|v| pointer(nested) && sized(ty, v)) {
            let hit = out.add(rule, message, ty.range());
            if outer == nested {
                hit.replace(REVIEW, format!("{outer}<{value}>"));
            }
            return;
        }
    }
    let (rule, message, span) = match (outer, nested) {
        ("Box", "Vec") => (
            "clippy::box_collection",
            "you seem to be trying to use `Box<Vec<..>>`. Consider using just `Vec<..>`",
            ty.range(),
        ),
        ("Option", "Option") => ("clippy::option_option", "use of `Option<Option<T>>`", ty.range()),
        ("LinkedList", _) => (
            "clippy::linkedlist",
            "you seem to be using a `LinkedList`! Perhaps you meant some other data structure?",
            ty.range(),
        ),
        ("Rc", "String") => (
            "clippy::rc_buffer",
            "usage of `Rc<T>` when `T` is a buffer type",
            ty.range(),
        ),
        ("Rc", "Mutex") => ("clippy::rc_mutex", "usage of `Rc<Mutex<_>>`", ty.range()),
        ("Cow", "String") => ("clippy::owned_cow", "needlessly owned Cow type", content.range()),
        _ => return,
    };
    let hit = out.add(rule, message, span);
    if nested == "String" {
        hit.edit(content.range(), UNSPECIFIED, "str");
    }
}

fn reference(ty: Node<'_>, content: Node<'_>, out: &mut Output) {
    let Some(leaf) = within(content) else { return };
    let mutable = |r: Node<'_>, target: Node<'_>| {
        src(r).starts_with('&') && slice(r, r.range().start..target.range().start).ends_with("mut ")
    };
    let (held, value) = (src(content), src(leaf));
    if mutable(ty, content) {
        if mutable(content, leaf) {
            let end = leaf.range().start;
            out.add(
                "clippy::mut_mut",
                "multiple successive mutable references",
                ty.range().start..end,
            )
            .edit(content.range().start..end, REVIEW, "");
        }
    } else if held.split('<').next() == Some("Option") && value.starts_with('&') && !value.contains("mut ") {
        out.add(
            "clippy::ref_option_ref",
            "since `&` implements the `Copy` trait, `&Option<&T>` can be simplified to `Option<&T>`",
            ty.range(),
        )
        .replace(REVIEW, held.to_owned());
    } else if held.split('<').next() == Some("Box") {
        let mut leaf = leaf;
        // Each step enters a child, so the depth of the tree bounds the loop.
        while src(leaf).starts_with('(')
            && let Some(part) = child(leaf, N::Type).filter(|_| !word(leaf, ","))
        {
            leaf = part;
        }
        // `downcast` needs a box of `dyn Any`.
        let any = |p: Node<'_>| p.kind() == N::Path && src(p).rsplit(':').next() == Some("Any");
        if src(leaf).starts_with("dyn ") && leaf.child_nodes().any(any) {
            return;
        }
        let lifetime = match slice(ty, ty.range().start..content.range().start).trim_matches(['&', ' ']) {
            "" | "'_" => String::new(),
            named => format!("{named} "),
        };
        let value = if word(leaf, "+") {
            format!("({})", src(leaf))
        } else {
            src(leaf).to_owned()
        };
        out.add(
            "clippy::borrowed_box",
            "you seem to be trying to use `&Box<T>`",
            ty.range(),
        )
        .replace(UNSPECIFIED, format!("&{lifetime}{value}"));
    }
}

// The type has a size: no slice, no trait object, no type of the standard library without a size, no parameter with a
// `?Sized` bound and no struct of the file whose last field has none.
fn sized(ty: Node<'_>, value: &str) -> bool {
    let fat = |t: &str| {
        t.starts_with("dyn ")
            || t.starts_with('[') && !t.contains(';')
            || matches!(t.rsplit("::").next(), Some("str" | "Path" | "OsStr" | "CStr" | "Self"))
    };
    let name = value.split('<').next().unwrap_or(value).trim();
    let file = slice(ty, 0..ty.source().len());
    let last = file.split(&format!("struct {name}")).nth(1).and_then(|rest| {
        let fields = rest.split(['}', ';']).next()?.trim_end().trim_end_matches([')', ',']);
        fields.rsplit([':', ',', '(']).next()
    });
    let bound = [":", " :"].iter().any(|colon| {
        file.split(&format!("{name}{colon}"))
            .skip(1)
            .filter_map(|rest| rest.split([',', '>', '{', ';', ')']).next())
            .any(|bounds| bounds.contains("?Sized"))
    });
    !fat(value) && !last.is_some_and(|t| fat(t.trim())) && !bound
}

fn borrowed<'a>(cx: &Cx<'a>, p: Node<'a>, out: &mut Output) {
    let Some((f, ty)) = taker(cx, p).zip(child(p, N::Type)) else {
        return;
    };
    let Some(value) = within(ty).and_then(within).map(src) else {
        return;
    };
    // The pinned rule compares the adjusted type of a use with the slice type of the signature. A lifetime in the element
    // type is bound there and erased in the use, so only `len`, `is_empty`, `as_ptr` and an index pass. A type of the
    // file can hide a lifetime.
    let bound = || value.contains(['&', '\'']) || hides_lifetime(ty, value);
    if src(ty).starts_with("&Vec<") {
        if slices(p, f, if bound() { SHADOWING } else { METHODS }) {
            out.add(
                "clippy::ptr_arg",
                "writing `&Vec` instead of `&[_]` involves a new object where a slice will do",
                ty.range(),
            )
            .replace(UNSPECIFIED, format!("&[{value}]"));
        }
    } else if src(ty).starts_with("&Option<")
        && !value.starts_with('&')
        && !(reachable(cx, f) && cx.config.boolean("avoid-breaking-exported-api") != Some(false))
    {
        out.add(
            "clippy::ref_option",
            "it is more idiomatic to use `Option<&T>` instead of `&Option<T>`",
            f.range(),
        )
        .edit(ty.range(), UNSPECIFIED, format!("Option<&{value}>"));
    }
}

// The methods that a slice has. A call of one of them on `&Vec<T>` works on the slice.
const METHODS: &[&str] = &[
    "iter",
    "len",
    "is_empty",
    "first",
    "last",
    "get",
    "contains",
    "starts_with",
    "ends_with",
    "to_vec",
    "windows",
    "chunks",
    "chunks_exact",
    "split_at",
    "split_first",
    "split_last",
    "binary_search",
    "join",
    "concat",
    "as_ptr",
    "repeat",
];

// The methods of `Vec` that a slice also has. The pinned rule accepts them before it compares types.
const SHADOWING: &[&str] = &["len", "is_empty", "as_ptr"];

// A type of the file that has the name of the element type and takes a lifetime parameter.
fn hides_lifetime(ty: Node<'_>, value: &str) -> bool {
    let name = value
        .split('<')
        .next()
        .and_then(|v| v.rsplit("::").next())
        .unwrap_or(value)
        .trim();
    let file = slice(ty, 0..ty.source().len());
    ["struct", "enum", "union", "type"]
        .iter()
        .any(|kind| file.contains(&format!("{kind} {name}<'")))
}

// Each use of the parameter works on a slice, as the pinned `check_ptr_arg_usage` reads it: an index, or a call of one of
// `methods`. Another use, such as `for x in v`, `f(v)` or a field value `x: v`, needs the `Vec`. A name that starts with
// `_` stays.
fn slices(p: Node<'_>, f: Node<'_>, methods: &[&str]) -> bool {
    let Some(name) = child(p, N::Pattern).map(src).filter(|n| !n.starts_with('_')) else {
        return false;
    };
    let words: Vec<_> = child(f, N::Block)
        .into_iter()
        .flat_map(tokens)
        .map(|(w, _)| w)
        .collect();
    let plain = name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let mut uses = words.iter().enumerate().filter(|(_, w)| **w == name);
    plain
        && uses.all(|(at, _)| {
            let (before, after) = words.split_at(at);
            // A field or a segment of a path with the same name is no use of the parameter.
            matches!(before, [.., "."] | [.., ":", ":"])
                || match after {
                    [_, "[", ..] => true,
                    [_, ".", method, "(", ..] => methods.contains(method),
                    _ => false,
                }
        })
}

fn unit_error<'a>(cx: &Cx<'a>, f: Node<'a>, out: &mut Output) {
    let Some(result) = child(f, N::Type).filter(|t| src(*t).starts_with("Result<")) else {
        return;
    };
    let error = first(result).and_then(|p| child(p, N::Generics)).and_then(arg);
    if error.is_some_and(|e| src(e) == "()") && own(cx, f) && reachable(cx, f) {
        // `core` has the trait `Error` from this version.
        let since = if cx.krate.no_std == Some(false) { 0 } else { 81 };
        out.add(
            "clippy::result_unit_err",
            "this returns a `Result<_, ()>`",
            declared(f).start..result.range().end,
        )
        .since(since);
    }
}
