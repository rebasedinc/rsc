//! The pinned rule `manual_strip`: the text after a prefix or before a suffix that the condition of an `if` tests.

use super::*;
use references::prefix;
use rsc_analysis::{Ty, Typed};
use rsc_syntax::Literal;

/// The methods that only read a string.
const READS: [&str; 45] = [
    "as_bytes",
    "as_ptr",
    "as_ref",
    "as_str",
    "bytes",
    "capacity",
    "char_indices",
    "chars",
    "clone",
    "cmp",
    "contains",
    "ends_with",
    "eq",
    "eq_ignore_ascii_case",
    "find",
    "get",
    "is_char_boundary",
    "is_empty",
    "len",
    "lines",
    "match_indices",
    "matches",
    "ne",
    "parse",
    "repeat",
    "replace",
    "replacen",
    "rfind",
    "rsplit",
    "rsplit_once",
    "rsplitn",
    "split",
    "split_at",
    "split_once",
    "split_whitespace",
    "splitn",
    "starts_with",
    "strip_prefix",
    "strip_suffix",
    "to_lowercase",
    "to_owned",
    "to_string",
    "to_uppercase",
    "trim",
    "trim_end",
];

pub(super) fn run(root: Node<'_>, exports: Exports<'_>, out: &mut Output) {
    for f in nodes(root, N::Item).filter(|f| function(*f)) {
        let tests = |b: &Node<'_>| src(*b).contains("starts_with(") || src(*b).contains("ends_with(");
        let Some(body) = child(f, N::Block).filter(tests) else {
            continue;
        };
        let Some(typed) = exports.typed(f) else { continue };
        for n in body.descendants_pruned(|k| k == N::Item) {
            if let Some((condition, then, _)) = branches(n) {
                check(f, n.range().start..then.range().start, condition, then, &typed, out);
            }
        }
    }
}

// The condition with the text before it from the `if` on, and the block that runs when it holds.
fn check(f: Node<'_>, test: Span, condition: Node<'_>, then: Node<'_>, typed: &Typed<'_, '_>, out: &mut Output) {
    let condition = unwrapped(condition);
    let (Some(kind), Some(target), Some(pattern)) = (
        match method_name(condition) {
            Some("starts_with") => Some("prefix"),
            Some("ends_with") => Some("suffix"),
            _ => None,
        },
        condition.method_receiver().map(unwrapped),
        arg(condition),
    ) else {
        return;
    };
    let Some(sized) = string(typed, target).filter(|_| target.kind() == N::Path) else {
        return;
    };
    let strip = Strip {
        typed,
        target,
        local: typed.locals().at(target.range().start),
        sized,
        pattern,
        suffix: kind == "suffix",
    };
    let mut found = Vec::new();
    strip.find(then, 0, User::Other, &mut found);
    found.sort_by_key(|r| r.start);
    let Some(first) = found.first().cloned().filter(|_| !strip.changed(then)) else {
        return;
    };
    let hit = out
        .add("clippy::manual_strip", format!("stripping a {kind} manually"), first)
        .also(test.clone());
    let head = |name: &str| format!("if let Some({name}) = {}.strip_{kind}({}) ", src(target), src(pattern));
    // The `if let` binds the name of the first `let`. Without one, a new name must be free.
    let (name, mode, mut parts) = match strip.reused(then, &found) {
        Some((name, statement)) => {
            found.remove(0);
            (name, MACHINE, vec![(test, head(name)), (statement, String::new())])
        }
        None if !src(f).contains("stripped") => ("stripped", REVIEW, vec![(test, head("stripped"))]),
        None => ("<stripped>", PLACEHOLDERS, vec![(test, head("<stripped>"))]),
    };
    parts.extend(found.into_iter().map(|r| (r, name.to_owned())));
    hit.parts(mode, parts);
}

// Whether `str::len` gives the length of a text: its type is `str` under references and owners. `String` has a `len`
// of its own, which the pinned rule does not read. Another type gives none.
fn string(typed: &Typed<'_, '_>, n: Node<'_>) -> Option<bool> {
    let mut ty = typed.ty(n)?;
    // The type names each owner, so its depth bounds the loop.
    loop {
        ty = match ty.peeled() {
            Ty::Std("str", _) => return Some(true),
            Ty::Std("String", _) => return Some(false),
            own @ Ty::Std("Box" | "Rc" | "Arc" | "Cow", _) => typed.deref(own),
            _ => return None,
        };
    }
}

// The number of bytes of a literal string or character.
fn bytes(n: Node<'_>) -> Option<u64> {
    let Some(Kind::Literal(literal)) = n.single_token() else {
        return None;
    };
    let value = match (literal, src(n)) {
        (Literal::Char, "'\"'") => return Some(1),
        (Literal::Char, text) => {
            let text = text.strip_prefix('\'')?.strip_suffix('\'')?;
            Literal::Str.string_value(&format!("\"{text}\""))?
        }
        (literal, text) => literal.string_value(text)?,
    };
    u64::try_from(value.len()).ok()
}

// What the code around an expression does with it.
#[derive(Clone, Copy)]
enum User {
    // A method, an index or a macro borrows it.
    Borrows,
    // The pinned rule does not count `&text[..]` beside a comparison operator.
    Compares,
    Other,
}

struct Strip<'a, 'n> {
    typed: &'a Typed<'a, 'a>,
    // The text that the condition tests, and its local.
    target: Node<'n>,
    local: Option<usize>,
    // `str::len` gives its length.
    sized: bool,
    pattern: Node<'n>,
    suffix: bool,
}

impl<'n> Strip<'_, 'n> {
    // Add the range of each stripping under a node of the tree that starts at byte `base` of the file. A closure runs at
    // another time.
    fn find(&self, root: Node<'_>, base: usize, user: User, found: &mut Vec<Span>) {
        let mut work: Vec<_> = root.child_nodes().map(|n| (n, user)).collect();
        while let Some((outer, user)) = work.pop() {
            let n = unwrapped(outer);
            let reference = prefix(n).filter(|(o, _)| *o == "&").map(|(_, v)| unwrapped(v));
            let text = match user {
                User::Borrows => reference.or(Some(n)),
                User::Compares => None,
                User::Other => reference,
            };
            if text.is_some_and(|v| self.strips(v, base)) {
                found.push(base + outer.range().start..base + outer.range().end);
                continue;
            }
            let own = n.kind() == N::Item || n.kind() == N::Expression && (word(n, "|") || word(n, "async"));
            if let Some(arguments) = child(n, N::TokenTree) {
                let known = called(n).filter(|m| equal::MACROS.contains(m));
                if let Some((name, tree)) = known.zip(arguments.parse_expression()) {
                    let user = if name.contains("assert") {
                        User::Other
                    } else {
                        User::Borrows
                    };
                    self.find(tree.root(), base + arguments.range().start, user, found);
                }
            } else if !own {
                let reads = n.kind() == N::Postfix && !word(n, "(");
                let compares =
                    binary(n).is_some_and(|[_, o, _]| matches!(src(o), "==" | "!=" | "<" | "<=" | ">" | ">="));
                work.extend(n.child_nodes().enumerate().map(|(i, c)| {
                    let user = match i {
                        0 if reads => User::Borrows,
                        _ if compares => User::Compares,
                        _ => User::Other,
                    };
                    (c, user)
                }));
            }
        }
    }

    // `target[length..]` for a prefix, or `target[..target.len() - length]` for a suffix.
    fn strips(&self, n: Node<'_>, base: usize) -> bool {
        let (true, Some(range)) = (word(n, "["), arg(n).map(unwrapped)) else {
            return false;
        };
        if range.kind() != N::Range || !first(n).is_some_and(|t| self.names(t, base)) {
            return false;
        }
        let parts: Vec<_> = range.child_nodes().collect();
        match (self.suffix, parts.as_slice()) {
            (false, [length, o]) => src(*o) == ".." && self.length(*length),
            (true, [o, end]) => {
                let whole = |n| self.sized && method(unwrapped(n), "len").is_some_and(|t| self.names(t, base));
                src(*o) == ".."
                    && op(unwrapped(*end), "-").is_some_and(|(all, length)| whole(all) && self.length(length))
            }
            _ => false,
        }
    }

    // Whether an expression names the tested text.
    fn names(&self, n: Node<'_>, base: usize) -> bool {
        let n = unwrapped(n);
        n.kind() == N::Path
            && src(n) == src(self.target)
            && self.typed.locals().at(base + n.range().start) == self.local
    }

    // Whether an expression gives the length of the pattern: the number for a literal, or its `len`.
    fn length(&self, n: Node<'_>) -> bool {
        let n = unwrapped(n);
        if let Some(number) = integer(n) {
            return bytes(unwrapped(self.pattern)) == Some(number);
        }
        method(n, "len")
            .is_some_and(|p| equal::value(p, self.pattern) && string(self.typed, self.pattern) == Some(true))
    }

    // Whether the block can change the tested text. Only a `mut` local or a mutable reference lets it.
    fn changed(&self, then: Node<'_>) -> bool {
        let Some(local) = self.local.and_then(|i| self.typed.locals().get(i)) else {
            return false;
        };
        let exclusive = matches!(self.typed.ty(self.target), Some(Ty::Ref(true, _)));
        if !exclusive && !slice(then, 0..local.name.start).trim_end().ends_with("mut") {
            return false;
        }
        unwraps::mutated(then, self.target, self.typed)
            || nodes(then, N::Postfix).any(|n| {
                let changes = |r| self.names(r, 0) && !READS.contains(&method_name(n).unwrap_or_default());
                n.method_receiver().is_some_and(changes)
                    || exclusive && word(n, "(") && n.child_nodes().skip(1).any(|a| self.names(a, 0))
            })
    }

    // The name of the `let` whose value is the first stripping, and the range of this statement with the space after
    // it. The block must bind the name only once. Outside of the strippings, it must not read another local with this
    // name.
    fn reused(&self, then: Node<'n>, found: &[Span]) -> Option<(&'n str, Span)> {
        let (statement, pattern) = nodes(then, N::Statement).find_map(|s| {
            let (pattern, value) = binding(s)?;
            (Some(&value.range()) == found.first()).then_some((s, pattern))
        })?;
        let name = child(pattern, N::Path).filter(|p| identifier(*p) && p.range() == pattern.range())?;
        let locals = self.typed.locals();
        let mut others = (0..).map_while(|i| Some((i, locals.get(i)?.name.clone())));
        let kept = |r: &Span| then.range().contains(&r.start) && !found.iter().any(|s| s.contains(&r.start));
        let shared = others.any(|(i, declared)| {
            declared != name.range() && slice(then, declared) == src(name) && locals.names(i).any(|r| kept(&r))
        });
        let end = statement.range().end;
        let rest = slice(then, end..then.range().end);
        (!shared).then(|| {
            (
                src(name),
                statement.range().start..end + rest.len() - rest.trim_start().len(),
            )
        })
    }
}
