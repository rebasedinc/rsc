use super::*;

fn safety(n: Node<'_>) -> Option<Span> {
    let prefix = slice(n, 0..n.range().start).trim_end();
    let last = prefix.lines().next_back()?.trim_start();
    if !last.starts_with("// SAFETY:") {
        return None;
    }
    Some(prefix.len() - last.len() + 3..prefix.len())
}
// A safety comment above the line of `at`, below the line that opens the body.
// Clippy accepts blank lines and attributes between the comment and the code.
fn documented(source: &str, floor: usize, at: usize) -> bool {
    let line = source.get(..at).and_then(|s| s.rfind('\n')).map_or(0, |i| i + 1);
    let Some((_, text)) = source.get(floor..line).and_then(|s| s.split_once('\n')) else {
        return false;
    };
    let attribute = |l: &str| (l.starts_with("#[") || l.starts_with("#![")) && l.trim_end().ends_with(']');
    let marked = |s: &str| s.to_ascii_uppercase().contains("SAFETY:");
    let mut lines = text
        .lines()
        .rev()
        .map(str::trim_start)
        .filter(|l| !(l.is_empty() || attribute(l)));
    let Some(last) = lines.next() else { return false };
    if last.starts_with("//") {
        return std::iter::once(last)
            .chain(lines)
            .take_while(|l| l.starts_with("//"))
            .any(marked);
    }
    // A comment after code on the line above.
    let trailing = [last.find("//"), last.find("/*")].into_iter().flatten().min();
    if trailing.and_then(|i| last.get(i + 2..)).is_some_and(|rest| {
        rest.trim_start()
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("SAFETY:"))
    }) {
        return true;
    }
    // A block comment that starts a line and ends the text above.
    text.rmatch_indices("/*")
        .find(|(i, _)| {
            text.get(..*i)
                .is_some_and(|before| before.rsplit('\n').next().is_some_and(|l| l.trim().is_empty()))
        })
        .and_then(|(i, _)| text.get(i..)?.split_once("*/"))
        .is_some_and(|(comment, after)| marked(comment) && after.trim().is_empty())
}

// Clippy reports an unsafe block without a safety comment above it, above its statement or at its start.
fn undocumented(function: Node<'_>, block: Node<'_>, out: &mut Output) {
    let Ok(source) = str::from_utf8(block.source()) else {
        return;
    };
    let branchy = |n: Node<'_>| ["if", "match", "loop", "while", "for"].iter().any(|k| word(n, k));
    let at = block.range();
    let around = |n: &Node<'_>| n.range().start <= at.start && at.end <= n.range().end && n.range() != at;
    let inner = src(block)
        .strip_prefix("unsafe")
        .and_then(|s| s.trim_start().strip_prefix('{'))
        .map(str::trim_start)
        .and_then(|s| s.strip_prefix("//").or_else(|| s.strip_prefix("/*")))
        .is_some_and(|s| s.trim_start().to_ascii_uppercase().starts_with("SAFETY:"));
    // The search starts below the line that opens the nearest function body.
    let owner = function
        .descendants()
        .filter(|n| n.kind() == N::Item && around(n))
        .last()
        .unwrap_or(function);
    let floor = child(owner, N::Block).unwrap_or(owner).range().start;
    // The comment can stand above the statement. A match arm, a struct field and a branch keep it at the block.
    let statement = owner
        .descendants()
        .filter(|n| n.kind() == N::Statement && around(n))
        .last()
        .filter(|s| {
            (word(*s, "let") || !one(*s).is_some_and(branchy))
                && !s.descendants().skip(1).filter(around).any(|n| {
                    n.kind() == N::Aggregate && src(n).ends_with('}')
                        || word(n, "match") && !first(n).is_some_and(|scrutinee| around(&scrutinee))
                })
        });
    if inner
        || documented(source, floor, at.start)
        || statement.is_some_and(|s| documented(source, floor, s.range().start))
    {
        return;
    }
    let end = src(block).find('\n').map_or(at.end, |i| at.start + i);
    out.add(
        "clippy::undocumented_unsafe_blocks",
        "unsafe block missing a safety comment",
        at.start..end,
    );
}

// The names that call `mem::transmute` in this file: the full paths, `mem::transmute` after an import of `mem`, and
// each imported name, also under an alias such as `use core::mem::transmute as t;`.
fn transmute_names(root: Node<'_>) -> Vec<String> {
    let mut names: Vec<String> = ["std", "core", "::std", "::core"]
        .iter()
        .flat_map(|c| [format!("{c}::mem::transmute"), format!("{c}::intrinsics::transmute")])
        .collect();
    for u in nodes(root, N::Item).filter(|i| word(*i, "use")) {
        let text = src(u).split_whitespace().collect::<Vec<_>>().join(" ");
        let Some(tree) = text.split_once("use ").map(|(_, t)| t.trim_end_matches(';').trim()) else {
            continue;
        };
        let tree = tree.trim_start_matches("::");
        let entry = |e: &str, names: &mut Vec<String>| {
            let e = e.trim();
            if e == "transmute" {
                names.push("transmute".into());
            } else if let Some(alias) = e.strip_prefix("transmute as ") {
                names.push(alias.trim().into());
            }
        };
        for krate in ["std::", "core::"] {
            let Some(rest) = tree.strip_prefix(krate) else { continue };
            for module in ["mem::", "intrinsics::"] {
                if let Some(leaf) = rest.strip_prefix(module) {
                    match leaf.strip_prefix('{').and_then(|l| l.strip_suffix('}')) {
                        Some(list) => list.split(',').for_each(|e| entry(e, &mut names)),
                        None => entry(leaf, &mut names),
                    }
                }
            }
            // `use std::mem;`, `use std::mem::{self, ..}` and `use std::{mem, ..}` name the module `mem`.
            let module = rest == "mem"
                || rest
                    .strip_prefix("mem::{")
                    .is_some_and(|l| l.split([',', '}']).any(|e| e.trim() == "self"))
                || rest
                    .strip_prefix('{')
                    .is_some_and(|l| l.split([',', '}']).any(|e| e.trim() == "mem"));
            if module {
                names.push("mem::transmute".into());
            }
        }
    }
    names
}

// The tail value of a block or a block expression, through nested blocks such as `unsafe { .. }`.
fn peeled(n: Node<'_>) -> Node<'_> {
    let mut n = n;
    for _ in 0..64 {
        // A block expression after its attributes, such as `#[allow(..)] unsafe { .. }`.
        let text = slice(n, declared(n));
        let block = if n.kind() == N::Block {
            Some(n)
        } else if n.kind() == N::Expression && (text.starts_with("unsafe") || text.starts_with('{')) {
            child(n, N::Block)
        } else {
            None
        };
        let Some(last) = block.and_then(|b| b.child_nodes().last()) else {
            return n;
        };
        if src(last).ends_with(';')
            || block.is_some_and(|b| slice(b, last.range().end..b.range().end).trim_start().starts_with(';'))
        {
            return n;
        }
        // A statement holds its attributes before its expression.
        n = if last.kind() == N::Statement {
            last.child_nodes()
                .filter(|c| c.kind() != N::Attribute)
                .last()
                .unwrap_or(last)
        } else {
            last
        };
    }
    n
}

// The pinned `missing_transmute_annotations`: a call of `mem::transmute` without type arguments, or with `_`. A `let`
// with a stated type, or the tail of the function body, states the types. The suggested arguments need the source and
// destination types, which the syntax does not state, so the native finding has no edit.
// Code that the configuration of the host removes, or cannot decide, stays silent: the driver sees only active code.
fn transmutes(root: Node<'_>, out: &mut Output, exports: Exports<'_>) {
    let names = transmute_names(root);
    for f in functions(root) {
        let Some(body) = child(f, N::Block) else { continue };
        let types = exports.typed(f);
        let typed: Vec<Span> = nodes(body, N::Statement)
            .filter(|s| word(*s, "let") && child(*s, N::Type).is_some_and(|t| src(t) != "_"))
            .filter_map(|s| binding(s).map(|(_, v)| peeled(v).range()))
            .collect();
        for c in nodes(body, N::Postfix) {
            let Some(callee) = first(c).filter(|p| p.kind() == N::Path) else {
                continue;
            };
            if !slice(c, callee.range().end..c.range().end).starts_with('(') {
                continue;
            }
            let path = src(callee);
            let (base, generics) = path.split_once("::<").map_or((path, None), |(b, g)| (b, Some(g)));
            if !names.iter().any(|n| n == base.trim()) || !exports.active(c) {
                continue;
            }
            // The pinned `useless_transmute` wins: a transmute from a type to the same type, where neither holds a
            // lifetime. The other transmute rules skip such a call. Two equal written type arguments state it.
            let written: Option<Vec<&str>> =
                generics.map(|g| g.trim_end().trim_end_matches('>').split(',').map(str::trim).collect());
            if let (Some(types), Some(value)) = (&types, arg(c))
                && c.child_nodes().nth(2).is_none()
                && let Some(from) = types.ty(value)
                && match written.as_deref() {
                    None => types.expected(c).is_some_and(|e| e.ty == from),
                    Some([a, b]) => a == b && !a.contains(['<', '_']),
                    Some(_) => false,
                }
                && let Some(shown) = types.display(&from).filter(|t| !t.contains(['\'', '&']))
            {
                out.add(
                    "clippy::useless_transmute",
                    format!("transmute from a type (`{shown}`) to itself"),
                    c.range(),
                );
                continue;
            }
            if generics.is_some_and(|g| !g.trim_end_matches('>').split(',').any(|a| a.trim() == "_"))
                || typed.contains(&c.range())
            {
                continue;
            }
            // The result type of the innermost function or closure states the type of its tail, and so does the type of
            // a constant.
            let holds = ancestors(f, c)
                .into_iter()
                .rev()
                .find_map(|n| match n.kind() {
                    N::Item if function(n) => child(n, N::Block),
                    N::Item => n.child_nodes().last(),
                    N::Expression if closure(n) => n.child_nodes().last(),
                    _ => None,
                })
                .is_some_and(|body| peeled(body).range() == c.range());
            if holds {
                continue;
            }
            let start = callee.range().start + base.rfind("::").map_or(0, |i| i + 2);
            out.add(
                "clippy::missing_transmute_annotations",
                "transmute used without annotations",
                start..callee.range().end,
            );
        }
    }
}

pub(super) fn run(root: Node<'_>, out: &mut Output, exports: Exports<'_>) {
    transmutes(root, out, exports);
    for n in nodes(root, N::Expression).filter(|x| src(*x).starts_with("asm!(")) {
        if token(n, "att_syntax").is_some() {
            out.add(
                "clippy::inline_asm_x86_att_syntax",
                "AT&T x86 assembly syntax used",
                n.range(),
            );
        } else {
            out.add(
                "clippy::inline_asm_x86_intel_syntax",
                "Intel x86 assembly syntax used",
                n.range(),
            );
        }
    }
    let mut macros = Vec::new();
    for i in items(root) {
        if let Some((_, def)) = src(i).split_once("macro_rules! ")
            && let Some(key) = def.split_whitespace().next()
        {
            for block in nodes(i, N::TokenTree).filter(|n| src(*n).starts_with("{unsafe {") && src(*n).contains('$')) {
                macros.push((key, block.range().start + 1..block.range().end - 1));
            }
        }
    }
    // Each function, also a method. A scan of its body reaches the functions inside it.
    for i in functions(root) {
        let Some(b) = child(i, N::Block) else { continue };
        if src(i).starts_with("#[unsafe(no_mangle)]")
            && !word(i, "extern")
            && let Some(v) = child(i, N::Visibility)
        {
            out.add(
                "clippy::no_mangle_with_rust_abi",
                "`#[unsafe(no_mangle)]` set on a function with the default (`Rust`) ABI",
                v.range().start..signature(i).end,
            );
        }
        if let Some(t) = child(i, N::Type) {
            // The pinned `check_mut_from_ref` needs an `unsafe` function or an `unsafe` block in the body (bumpalo).
            // A method of a trait impl takes its signature from the trait, and the pinned rule skips it (pyo3).
            if let Some((result, shared)) = mut_from_ref(i, t)
                && (word(i, "unsafe") || b.tokens().any(|(k, r)| k == Kind::Keyword && slice(b, r) == "unsafe"))
                && !nodes(root, N::Item).any(|m| {
                    word(m, "impl")
                        && word(m, "for")
                        && m.range().start < i.range().start
                        && i.range().end <= m.range().end
                })
            {
                let hit = out.add("clippy::mut_from_ref", "mutable borrow from immutable input(s)", result);
                for r in shared {
                    hit.also(r);
                }
            }
            if src(t).starts_with('&') && src(t).ends_with("::Infallible") {
                out.add(
                    "clippy::uninhabited_references",
                    "dereferencing a reference to an uninhabited type would be undefined behavior",
                    t.range(),
                );
            }
        }
        for pair in b.child_nodes().collect::<Vec<_>>().windows(2) {
            if let Some((p, v)) = binding(pair[0])
                && method_name(v).is_none()
                && src(v).contains("::with_capacity(")
                && src(v).starts_with("Vec::")
                && let Some(call) = one(pair[1])
                && let Some(dst) = method(call, "set_len")
                && src(p).strip_prefix("mut ") == Some(src(dst))
            {
                out.add(
                    "clippy::uninit_vec",
                    "calling `set_len()` immediately after reserving a buffer creates uninitialized values",
                    pair[0].range(),
                )
                .also(call.range());
            }
        }
        let mut sole_call = None;
        for n in b.descendants() {
            if n.kind() == N::Expression {
                if word(n, "unsafe") {
                    if child(n, N::Block).is_some() {
                        undocumented(i, n, out);
                    }
                    unsafe_block(i, n, out);
                    sole_call = child(n, N::Block)
                        .and_then(inner)
                        .filter(|_| token(n, ";").is_none())
                        .map(|v| (v.range(), n));
                }
                if let Some((key, _)) = src(n).split_once('!')
                    && let Some((_, r)) = macros.iter().find(|(k, _)| *k == key)
                {
                    out.add(
                        "clippy::undocumented_unsafe_blocks",
                        "unsafe block missing a safety comment",
                        r.clone(),
                    );
                }
            }
            if let Some((_, v)) = binding(n)
                && v.kind() == N::Literal
                && let Some(r) = safety(n)
            {
                out.add(
                    "clippy::unnecessary_safety_comment",
                    "statement has unnecessary safety comment",
                    n.range(),
                )
                .also(r);
            }
            if let Some(receiver) = direct_call(n, "libc::strlen")
                .and_then(|x| method(x, "as_ptr"))
                .filter(|x| ty(i, src(*x)) == Some("&std::ffi::CStr"))
            {
                let block = sole_call
                    .as_ref()
                    .filter(|(call, _)| *call == n.range())
                    .map(|(_, block)| *block);
                let hit = out.add(
                    "clippy::strlen_on_c_strings",
                    "using `libc::strlen` on a `CStr` value",
                    block.unwrap_or(n).range(),
                );
                // Remove only an entire block with no other operations or safety comment.
                if let Some(block) = block
                    && safety(block).is_none()
                {
                    hit.replace(MACHINE, format!("{}.count_bytes()", src(receiver)));
                }
            }
            if let Some(v) = direct_call(n, "Box::from_raw")
                && src(v).ends_with("::c_void")
            {
                out.add(
                    "clippy::from_raw_with_void_ptr",
                    "creating a `Box` from a void raw pointer",
                    n.range(),
                )
                .also(v.range());
            }
            if let Some(value) =
                direct_call(n, "std::ptr::NonNull::new_unchecked").and_then(|v| direct_call(v, "Box::into_raw"))
            {
                let hit = out.add(
                    "clippy::nonnull_unchecked_on_box_ptr",
                    "use of `NonNull::new_unchecked` with `Box::into_raw`",
                    n.range(),
                );
                if ty(i, src(value)).is_some_and(|t| t.starts_with("Box<")) {
                    hit.replace(MACHINE, format!("Box::into_non_null({})", src(value)));
                }
            }
            // The pinned rule needs a raw pointer under `&mut *`. A guard or a box derefs to a place (aws-config).
            if let Some(left) = direct_call(n, "std::mem::swap").and_then(|x| src(x).strip_prefix("&mut *"))
                && ty(i, left).is_some_and(|t| t.starts_with("*mut ") || t.starts_with("*const "))
            {
                let hit = out.add(
                    "clippy::swap_ptr_to_ref",
                    "call to `core::mem::swap` with a parameter derived from a raw pointer",
                    n.range(),
                );
                if let Some(right) = n.child_nodes().nth(2).and_then(|x| src(x).strip_prefix("&mut *"))
                    && let Some(t) = ty(i, left)
                    && t.starts_with("*mut ")
                    && ty(i, right) == Some(t)
                {
                    hit.replace(MACHINE, format!("core::ptr::swap({left}, {right})"));
                }
            }
            if direct_call(n, "std::ptr::read_volatile").is_some_and(|p| ty(i, src(p)) == Some("*const (u8,u8)")) {
                out.add(
                    "clippy::volatile_composites",
                    "type `(u8, u8)` is not volatile-compatible",
                    n.range(),
                );
            }
        }
    }
    for (_, r) in macros {
        out.add(
            "clippy::macro_metavars_in_unsafe",
            "this macro expands metavariables in an unsafe block",
            r,
        );
    }
}
fn unsafe_block(f: Node<'_>, n: Node<'_>, out: &mut Output) {
    let reads = nodes(n, N::Postfix)
        .filter(|c| method(*c, "read").is_some_and(|v| ty(f, src(v)).is_some_and(|t| t.starts_with('*'))))
        .map(|v| v.range())
        .collect::<Vec<_>>();
    let count = reads.len();
    if count > 1 {
        out.add(
            "clippy::multiple_unsafe_ops_per_block",
            format!(
                "this `unsafe` block contains {} unsafe operations, expected only one",
                count
            ),
            n.range(),
        )
        .locations = reads;
    }
    for a in nodes(n, N::Expression).filter(|x| src(*x).starts_with("asm!(") && token(*x, "nomem").is_some()) {
        for p in params(f)
            .filter(|p| child(*p, N::Type).is_some_and(|t| src(t).starts_with('*')))
            .filter_map(first)
        {
            if let Some(r) = sub(a, &format!("in(reg) {}", src(p))) {
                out.add(
                    "clippy::pointers_in_nomem_asm_block",
                    "passing pointers to nomem asm block",
                    r,
                );
            }
        }
    }
}

// The first `&mut` of the result `t` and the shared references among the inputs that give its lifetime, as the pinned
// `check_mut_from_ref` reads them. An input that gives the lifetime to `&mut` or to another type ends the check. An
// elided lifetime comes from `&self`, else from the one lifetime of the inputs.
fn mut_from_ref(i: Node<'_>, t: Node<'_>) -> Option<(Span, Vec<Span>)> {
    let words = |n: Node<'_>| {
        n.tokens()
            .filter(|(k, _)| !matches!(k, Kind::Whitespace | Kind::LineComment(_) | Kind::BlockComment(_)))
            .collect::<Vec<_>>()
    };
    let result = words(t);
    let word_at = |k: usize| result.get(k).map(|(_, r)| slice(t, r.clone()));
    // The arguments of `Fn(..)` sugar have their own lifetimes (hashbrown: `impl FnMut(&mut Self)`).
    let mut sugar = Vec::new();
    let mut inside = vec![false; result.len()];
    for (k, open) in inside.iter_mut().enumerate() {
        match word_at(k) {
            Some("(") => sugar.push(
                k.checked_sub(1)
                    .and_then(word_at)
                    .is_some_and(|w| matches!(w, "Fn" | "FnMut" | "FnOnce")),
            ),
            Some(")") => {
                sugar.pop();
            }
            _ => {}
        }
        *open = sugar.contains(&true);
    }
    let at = (0..result.len()).find(|k| {
        !inside.get(*k).copied().unwrap_or_default()
            && word_at(*k) == Some("&")
            && (word_at(k + 1) == Some("mut") || word_at(k + 2) == Some("mut"))
    })?;
    let life = result
        .get(at + 1)
        .filter(|(k, _)| *k == Kind::Lifetime)
        .map(|(_, r)| slice(t, r.clone()));
    if life == Some("'static") {
        return None;
    }
    let start = result.get(at)?.1.start;
    let r = nodes(t, N::Type).find(|r| r.range().start == start)?;
    let mut shared = Vec::new();
    let mut positions = 0;
    for p in params(i) {
        let tokens = words(p);
        let text = |k: usize| tokens.get(k).map(|(_, r)| slice(p, r.clone()));
        for (k, (kind, range)) in tokens.iter().enumerate() {
            let here = slice(p, range.clone());
            let lifetime = *kind == Kind::Lifetime && here != "'static";
            let counts = match life {
                Some(l) => lifetime && here == l,
                None => lifetime || (here == "&" && text(k + 1).is_none_or(|n| !n.starts_with('\''))),
            };
            if !counts {
                continue;
            }
            positions += 1;
            // A lifetime gives a reference after `&`. The next token marks `&mut`.
            let borrow = !lifetime || k.checked_sub(1).and_then(text) == Some("&");
            if !borrow || text(k + 1) == Some("mut") {
                return None;
            }
            shared.push(child(p, N::Type).map_or_else(|| p.range(), |x| x.range()));
        }
    }
    // An elided result takes the lifetime of `&self`, else needs exactly one input lifetime.
    let own = params(i)
        .next()
        .filter(|p| src(*p).trim_start_matches('&').trim_start().ends_with("self"));
    if life.is_none()
        && let Some(p) = own
    {
        let text = src(p);
        return (text.starts_with('&') && !text.contains("mut ")).then(|| (r.range(), vec![p.range()]));
    }
    (!shared.is_empty() && (life.is_some() || positions == 1)).then(|| (r.range(), shared))
}
