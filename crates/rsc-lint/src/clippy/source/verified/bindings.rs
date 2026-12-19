use super::*;

#[derive(Default)]
struct Names<'a> {
    single: Vec<(&'a str, Span)>,
    other: Vec<(&'a str, Span)>,
}

impl<'a> Names<'a> {
    fn bind(&mut self, p: Node<'a>, out: &mut Output) {
        let Some(span) = p.tokens().find_map(|(k, r)| (k == Kind::Ident).then_some(r)) else {
            return;
        };
        let value = slice(p, span.clone());
        if value.starts_with('_') || value.chars().any(char::is_uppercase) {
            return;
        }
        if value.chars().count() == 1 {
            if !self.single.iter().any(|old| old.0 == value) {
                self.single.push((value, span));
            }
        } else if value.len() >= 3 && value.is_ascii() {
            if let Some(q) = self.other.iter().find(|old| similar(old.0, value)) {
                out.add(
                    "clippy::similar_names",
                    "binding's name is too similar to existing binding",
                    span.clone(),
                )
                .also(q.1.clone());
            }
            self.other.push((value, span));
        }
    }
    fn finish(&mut self, counts: (usize, usize), limit: u64, out: &mut Output) {
        if let Some((head, rest)) = self.single.split_first()
            && self.single.len() > counts.0
            && self.single.len() as u64 > limit
        {
            let report = out.add(
                "clippy::many_single_char_names",
                format!("{} bindings with single-character names in scope", self.single.len()),
                head.1.clone(),
            );
            report.locations.extend(rest.iter().map(|n| n.1.clone()));
        }
        self.single.truncate(counts.0);
        self.other.truncate(counts.1);
    }
}

pub(super) fn run(root: Node<'_>, limit: u64, out: &mut Output) {
    for item in items(root) {
        let Some(body) = child(item, N::Block) else { continue };
        if item
            .child_nodes()
            .any(|n| n.kind() == N::Attribute && src(n) == "#[test]")
        {
            continue;
        }
        let mut names = Names::default();
        for p in params(item).filter_map(|p| child(p, N::Pattern)) {
            names.bind(p, out);
        }
        // Process each initializer before its binding. Restore the visible names on block exit.
        let mut stack = vec![(body, false)];
        let mut scopes = Vec::new();
        while let Some((n, exit)) = stack.pop() {
            if exit {
                if let Some(counts) = scopes.pop() {
                    names.finish(counts, limit, out);
                }
            } else if n.kind() == N::Pattern {
                names.bind(n, out);
            } else if matches!(n.kind(), N::Block | N::Statement) {
                if n.kind() == N::Block {
                    let counts = if n.range() == body.range() {
                        (0, 0)
                    } else {
                        (names.single.len(), names.other.len())
                    };
                    scopes.push(counts);
                    stack.push((n, true));
                } else if let Some(p) = child(n, N::Pattern) {
                    stack.push((p, false));
                }
                let start = stack.len();
                stack.extend(
                    n.child_nodes()
                        .filter(|c| matches!(c.kind(), N::Block | N::Statement))
                        .map(|c| (c, false)),
                );
                stack[start..].reverse();
            }
        }
    }
}

// The pinned `equal_length_strs_not_similar` for two names with the same first letter. Digits count as equal
// (schemars: `schema_obj1`, `schema_obj2`), two names of three letters stay apart, and so do `foo_x` and `foo_y`.
fn similar(a: &str, b: &str) -> bool {
    let same = |(x, y): (u8, u8)| x == y || (x.is_ascii_digit() && y.is_ascii_digit());
    let pairs: Vec<(u8, u8)> = a.bytes().zip(b.bytes()).collect();
    let [first, middle @ .., last] = pairs.as_slice() else {
        return false;
    };
    if a.len() != b.len() || a.len() <= 3 || first.0 != first.1 {
        return false;
    }
    if same(*last) {
        middle.iter().filter(|p| !same(**p)).count() == 1
    } else {
        let [inner @ .., second] = middle else {
            return false;
        };
        same(*second) && second.0 != b'_' && inner.iter().all(|p| same(*p))
    }
}
