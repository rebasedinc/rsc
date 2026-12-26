use super::*;

// Whether a safety comment stands on the line above a node.
fn safety(n: Node<'_>) -> bool {
    let last = slice(n, 0..n.range().start).trim_end().lines().next_back();
    last.is_some_and(|l| l.trim_start().starts_with("// SAFETY:"))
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
fn undocumented<'a>(cx: &Cx<'a>, block: Node<'a>, out: &mut Output) {
    // The comment above a constant counts for its value, so the rule reads only functions.
    let Some(owner) = cx.item.filter(|_| cx.inner.is_some()) else {
        return;
    };
    if !word(block, "unsafe") || child(block, N::Block).is_none() {
        return;
    }
    let source = src(cx.root);
    let branchy = |n: Node<'_>| ["if", "match", "loop", "while", "for"].iter().any(|k| word(n, k));
    let at = block.range();
    let inner = src(block)
        .strip_prefix("unsafe")
        .and_then(|s| s.trim_start().strip_prefix('{'))
        .map(str::trim_start)
        .and_then(|s| s.strip_prefix("//").or_else(|| s.strip_prefix("/*")))
        .is_some_and(|s| s.trim_start().to_ascii_uppercase().starts_with("SAFETY:"));
    // The search starts below the line that opens the nearest function body.
    let floor = child(owner, N::Block).unwrap_or(owner).range().start;
    // The comment can stand above the statement. A match arm, a struct field and a branch keep it at the block.
    let mut within = Vec::new();
    let statement = cx.between(owner, block).find(|n| {
        within.push(*n);
        n.kind() == N::Statement && n.range() != at
    });
    let held = |(i, n): (usize, &Node<'a>)| {
        let scrutinee = |s: Node<'_>| i > 0 && within.get(i - 1).is_some_and(|n| n.range() == s.range());
        n.kind() == N::Aggregate && src(*n).ends_with('}') || word(*n, "match") && !first(*n).is_some_and(scrutinee)
    };
    let statement = statement
        .filter(|s| (word(*s, "let") || !one(*s).is_some_and(branchy)) && !within.iter().enumerate().any(held));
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
fn transmutes<'a>(body: &Body<'a>, c: Node<'a>, out: &mut Output) {
    let Some(callee) = first(c).filter(|p| p.kind() == N::Path) else {
        return;
    };
    let named = |whole| body.foreign(callee, whole);
    // The rule does not read constants yet.
    if !function(body.function) || !(named("mem::transmute") || named("intrinsics::transmute")) || !body.active(c) {
        return;
    }
    let types = body.typed;
    let (base, generics) = src(callee)
        .split_once("::<")
        .map_or_else(|| (src(callee), None), |(b, g)| (b, Some(g)));
    // The pinned `useless_transmute` wins: a transmute from a type to the same type, where neither holds a lifetime. The
    // other transmute rules skip such a call. Two equal written type arguments state it.
    let written: Option<Vec<&str>> =
        generics.map(|g| g.trim_end().trim_end_matches('>').split(',').map(str::trim).collect());
    if let Some(value) = arg(c)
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
        return;
    }
    // The type of a `let` states the type of its value. The result of the innermost function or closure states the type
    // of its tail, and so does the type of a constant.
    let stated = body.parents(c).find(|s| s.kind() == N::Statement && word(*s, "let"));
    let holds = body.parents(c).find(|n| closure(*n) || n.kind() == N::Item);
    let tail = |n: Node<'a>| {
        if function(n) {
            child(n, N::Block)
        } else {
            n.child_nodes().last()
        }
    };
    if generics.is_some_and(|g| !g.trim_end_matches('>').split(',').any(|a| a.trim() == "_"))
        || stated
            .filter(|s| child(*s, N::Type).is_some_and(|t| src(t) != "_"))
            .and_then(binding)
            .is_some_and(|(_, v)| peeled(v).range() == c.range())
        || holds
            .and_then(tail)
            .is_some_and(|body| peeled(body).range() == c.range())
    {
        return;
    }
    let start = callee.range().start + base.rfind("::").map_or(0, |i| i + 2);
    out.add(
        "clippy::missing_transmute_annotations",
        "transmute used without annotations",
        start..callee.range().end,
    );
}

pub(super) const ROWS: &[Row] = &[
    Row(
        &["clippy::missing_transmute_annotations", "clippy::useless_transmute"],
        Check::Body(&[Form::Call], transmutes),
    ),
    Row(
        &[
            "clippy::inline_asm_x86_att_syntax",
            "clippy::inline_asm_x86_intel_syntax",
            "clippy::undocumented_unsafe_blocks",
        ],
        Check::Node(&[Form::Macro], called_macro),
    ),
    Row(
        &["clippy::macro_metavars_in_unsafe"],
        Check::Node(&[Form::MacroRules], |cx, i, out| {
            for r in unsafe_groups(i).filter(|_| cx.item.is_none()) {
                out.add(
                    "clippy::macro_metavars_in_unsafe",
                    "this macro expands metavariables in an unsafe block",
                    r,
                );
            }
        }),
    ),
    Row(
        &[
            "clippy::mut_from_ref",
            "clippy::no_mangle_with_rust_abi",
            "clippy::uninhabited_references",
        ],
        Check::Node(&[Form::Fn], signatures),
    ),
    Row(
        &["clippy::undocumented_unsafe_blocks"],
        Check::Node(&[Form::Expression], undocumented),
    ),
    Row(
        &[
            "clippy::multiple_unsafe_ops_per_block",
            "clippy::pointers_in_nomem_asm_block",
        ],
        Check::Node(&[Form::Expression], unsafe_block),
    ),
    Row(
        &["clippy::uninit_vec", "clippy::unnecessary_safety_comment"],
        Check::Node(&[Form::Statement], statement),
    ),
    Row(
        &[
            "clippy::from_raw_with_void_ptr",
            "clippy::nonnull_unchecked_on_box_ptr",
            "clippy::strlen_on_c_strings",
            "clippy::swap_ptr_to_ref",
            "clippy::volatile_composites",
        ],
        Check::Node(&[Form::Call], call),
    ),
];

// The content of each `unsafe` block with a metavariable in the text of a macro.
fn unsafe_groups(definition: Node<'_>) -> impl Iterator<Item = Span> {
    nodes(definition, N::TokenTree)
        .filter(|n| src(*n).starts_with("{unsafe {") && src(*n).contains('$'))
        .map(|n| n.range().start + 1..n.range().end - 1)
}

fn called_macro<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(key) = called(n) else { return };
    if src(n).starts_with("asm!(") {
        let (rule, message) = if token(n, "att_syntax").is_some() {
            ("clippy::inline_asm_x86_att_syntax", "AT&T x86 assembly syntax used")
        } else {
            ("clippy::inline_asm_x86_intel_syntax", "Intel x86 assembly syntax used")
        };
        out.add(rule, message, n.range());
    }
    // The block of a local macro counts at each call in a function.
    let named = |i: &Node<'_>| form(*i) == Form::MacroRules && title(*i).is_some_and(|r| slice(*i, r) == key);
    if let Some(r) = items(cx.root)
        .filter(|_| cx.inner.is_some())
        .filter(named)
        .flat_map(unsafe_groups)
        .next()
    {
        out.add(
            "clippy::undocumented_unsafe_blocks",
            "unsafe block missing a safety comment",
            r,
        );
    }
}

fn signatures<'a>(cx: &Cx<'a>, i: Node<'a>, out: &mut Output) {
    let Some(b) = child(i, N::Block) else { return };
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
    let Some(t) = child(i, N::Type) else { return };
    // The pinned `check_mut_from_ref` needs an `unsafe` function or an `unsafe` block in the body (bumpalo).
    // A method of a trait impl takes its signature from the trait, and the pinned rule skips it (pyo3).
    if let Some(result) = mut_from_ref(i, t)
        && (word(i, "unsafe") || b.tokens().any(|(k, r)| k == Kind::Keyword && slice(b, r) == "unsafe"))
        && !cx.item.is_some_and(|m| form(m) == Form::Impl && word(m, "for"))
    {
        out.add("clippy::mut_from_ref", "mutable borrow from immutable input(s)", result);
    }
    if src(t).starts_with('&') && src(t).ends_with("::Infallible") {
        out.add(
            "clippy::uninhabited_references",
            "dereferencing a reference to an uninhabited type would be undefined behavior",
            t.range(),
        );
    }
}

fn statement<'a>(cx: &Cx<'a>, s: Node<'a>, out: &mut Output) {
    let Some((p, v)) = binding(s) else { return };
    if v.kind() == N::Literal && safety(s) {
        out.add(
            "clippy::unnecessary_safety_comment",
            "statement has unnecessary safety comment",
            s.range(),
        );
    }
    if src(v).starts_with("Vec::")
        && src(v).contains("::with_capacity(")
        && method_name(v).is_none()
        && let Some((_, block)) = cx.owner(s)
        && let Some(next) = block.child_nodes().find(|n| n.range().start >= s.range().end)
        && let Some(dst) = one(next).and_then(|call| method(call, "set_len"))
        && src(p).strip_prefix("mut ") == Some(src(dst))
    {
        out.add(
            "clippy::uninit_vec",
            "calling `set_len()` immediately after reserving a buffer creates uninitialized values",
            s.range(),
        );
    }
}

fn call<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(f) = cx.inner else { return };
    if let Some(receiver) = direct_call(n, "libc::strlen")
        .and_then(|x| method(x, "as_ptr"))
        .filter(|x| ty(f, src(*x)) == Some("&std::ffi::CStr"))
    {
        // An `unsafe` block that holds only the call.
        let block = cx.parents(n).nth(2).filter(|b| {
            let sole = child(*b, N::Block)
                .and_then(inner)
                .is_some_and(|v| v.range() == n.range());
            word(*b, "unsafe") && sole && token(*b, ";").is_none()
        });
        let hit = out.add(
            "clippy::strlen_on_c_strings",
            "using `libc::strlen` on a `CStr` value",
            block.unwrap_or(n).range(),
        );
        // Remove only an entire block with no other operations or safety comment.
        if block.is_some_and(|b| !safety(b)) {
            hit.replace(MACHINE, format!("{}.count_bytes()", src(receiver)));
        }
    }
    if direct_call(n, "Box::from_raw").is_some_and(|v| src(v).ends_with("::c_void")) {
        out.add(
            "clippy::from_raw_with_void_ptr",
            "creating a `Box` from a void raw pointer",
            n.range(),
        );
    }
    if let Some(value) =
        direct_call(n, "std::ptr::NonNull::new_unchecked").and_then(|v| direct_call(v, "Box::into_raw"))
    {
        let hit = out.add(
            "clippy::nonnull_unchecked_on_box_ptr",
            "use of `NonNull::new_unchecked` with `Box::into_raw`",
            n.range(),
        );
        if ty(f, src(value)).is_some_and(|t| t.starts_with("Box<")) {
            hit.replace(MACHINE, format!("Box::into_non_null({})", src(value)));
        }
    }
    // The pinned rule needs a raw pointer under `&mut *`. A guard or a box derefs to a place (aws-config).
    if let Some(left) = direct_call(n, "std::mem::swap").and_then(|x| src(x).strip_prefix("&mut *"))
        && ty(f, left).is_some_and(|t| t.starts_with("*mut ") || t.starts_with("*const "))
    {
        let hit = out.add(
            "clippy::swap_ptr_to_ref",
            "call to `core::mem::swap` with a parameter derived from a raw pointer",
            n.range(),
        );
        if let Some(right) = n.child_nodes().nth(2).and_then(|x| src(x).strip_prefix("&mut *"))
            && let Some(t) = ty(f, left)
            && t.starts_with("*mut ")
            && ty(f, right) == Some(t)
        {
            hit.replace(MACHINE, format!("core::ptr::swap({left}, {right})"));
        }
    }
    if direct_call(n, "std::ptr::read_volatile").is_some_and(|p| ty(f, src(p)) == Some("*const (u8,u8)")) {
        out.add(
            "clippy::volatile_composites",
            "type `(u8, u8)` is not volatile-compatible",
            n.range(),
        );
    }
}

fn unsafe_block<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let Some(f) = cx.inner.filter(|_| word(n, "unsafe")) else {
        return;
    };
    let reads = nodes(n, N::Postfix)
        .filter(|c| method(*c, "read").is_some_and(|v| ty(f, src(v)).is_some_and(|t| t.starts_with('*'))))
        .count();
    if reads > 1 {
        out.add(
            "clippy::multiple_unsafe_ops_per_block",
            format!("this `unsafe` block contains {reads} unsafe operations, expected only one"),
            n.range(),
        );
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

// The first `&mut` of the result `t` when shared references among the inputs give its lifetime, as the pinned
// `check_mut_from_ref` reads them. An input that gives the lifetime to `&mut` or to another type ends the check. An
// elided lifetime comes from `&self`, else from the one lifetime of the inputs.
fn mut_from_ref(i: Node<'_>, t: Node<'_>) -> Option<Span> {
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
        return (text.starts_with('&') && !text.contains("mut ")).then(|| r.range());
    }
    (positions == 1 || positions > 1 && life.is_some()).then(|| r.range())
}
