//! Compare original coordinates and ordered changes. The stock sources contain close negative cases.
//! The declarations establish the identity of the direct standard operations in each group.

use super::{batches::MACHINE, corpus, same, source_finding, spelling::Finding};
use rsc_lint::clippy::verified::{Group, check, format_macros};
use rsc_syntax::Edition;
use std::collections::BTreeSet;

// Disabling a competing selector can expose a warning or change a proposal.
fn isolated(rule: &str, expected: Vec<Finding>) -> Vec<Finding> {
    let mut rows: Vec<_> = expected.into_iter().filter(|h| h.rule == rule).collect();
    match rule {
        "clippy::manual_unwrap_or" => rows.push(Finding {
            rule: "clippy::manual_unwrap_or",
            range: 427..458,
            message: "this pattern reimplements `Option::unwrap_or`".into(),
            advice: None,
            related: None,
            edits: vec![(427..458, MACHINE, "v.unwrap_or(0)".into())],
        }),
        "clippy::string_add" => rows.insert(
            0,
            Finding {
                rule: "clippy::string_add",
                range: 70..75,
                message: "you added something to a string. Consider using `String::push_str()` instead".into(),
                advice: None,
                related: None,
                edits: vec![],
            },
        ),
        "clippy::must_use_candidate" => {
            for h in &mut rows {
                let start = h.range.start - "pub fn ".len();
                h.edits = vec![(start..start, MACHINE, "#[must_use]\n".into())];
            }
        }
        _ => {}
    }
    rows
}

fn compare(source: &str, group: Group<'_>, expected: fn(bool) -> Vec<Finding>) {
    let rules = expected(true).into_iter().map(|h| h.rule).collect::<BTreeSet<_>>();
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse(source.as_bytes(), edition);
        assert_eq!(tree.diagnostics(), &[]);
        for selected in std::iter::once(None)
            .chain(std::iter::once(Some("")))
            .chain(rules.iter().copied().map(Some))
        {
            let hits = check(tree.root(), group, |rule| selected.is_none_or(|r| r == rule)).expect("valid source");
            let rows = if let Some(rule) = selected {
                isolated(rule, expected(true))
            } else {
                expected(true)
            };
            let actual = hits
                .into_iter()
                .map(|h| (source_finding(h.finding), (h.included, h.locations)));
            let rows = rows.into_iter().map(|row| {
                let context = corpus::context(&row);
                (row, context)
            });
            same(actual.collect(), rows.collect(), &format!("{edition:?} {selected:?}"));
        }
    }
}

/// Attribute and trait changes can move the start of a signature.
#[test]
fn signatures() {
    compare(
        include_str!("../fixtures/stock/signatures.rs"),
        Group::Signatures,
        corpus::signatures,
    );
}

/// Bindings in disjoint blocks must not inflate the single-letter count.
#[test]
fn bindings() {
    compare(
        include_str!("../fixtures/stock/bindings.rs"),
        Group::Bindings(4),
        corpus::bindings,
    );
}

/// A parenthesized operation can lose its outer range or warn twice.
#[test]
fn operators() {
    compare(
        include_str!("../fixtures/stock/operators.rs"),
        Group::Operators(u32::MAX),
        corpus::operators,
    );
}

/// Guards change which match simplifications apply.
#[test]
fn patterns() {
    compare(
        include_str!("../fixtures/stock/patterns.rs"),
        Group::Patterns(u32::MAX),
        corpus::patterns,
    );
}

/// An iterator index can refer to a character or a byte.
#[test]
fn loops() {
    compare(include_str!("../fixtures/stock/loops.rs"), Group::Loops, corpus::loops);
}

/// Nested macro tokens have offsets relative to their own group. The stock driver run did not enable the pedantic
/// `uninlined_format_args`, so the minimum version 1.57 turns it off.
#[test]
fn format() {
    compare(
        include_str!("../fixtures/stock/format.rs"),
        Group::Format {
            minor: 57,
            mixed: true,
            macros: &[],
        },
        corpus::format,
    );
}

/// An included file can also compile as source. Withhold all changes to that file.
#[test]
fn docs() {
    compare(
        include_str!("../fixtures/stock/docs.rs"),
        Group::Docs(Some(("bindings.rs", include_str!("../fixtures/stock/bindings.rs")))),
        corpus::docs,
    );
}

/// A rotation must cover the width of one operand.
#[test]
fn numbers() {
    compare(
        include_str!("../fixtures/stock/numbers.rs"),
        Group::Numbers,
        corpus::numbers,
    );
}

/// An identical branch and a repeated condition have different secondary spans.
#[test]
fn booleans() {
    compare(
        include_str!("../fixtures/stock/booleans.rs"),
        Group::Booleans(u32::MAX),
        corpus::booleans,
    );
}

/// Only a loop range permits the inclusive bound changes here.
#[test]
fn spans() {
    compare(include_str!("../fixtures/stock/spans.rs"), Group::Spans, corpus::spans);
}

/// A previous binding can be a parameter or a local declaration.
#[test]
fn statements() {
    compare(
        include_str!("../fixtures/stock/statements.rs"),
        Group::Statements,
        corpus::statements,
    );
}

/// Allocation changes depend on the subsequent use and the target type.
#[test]
fn storage() {
    compare(
        include_str!("../fixtures/stock/storage.rs"),
        Group::Storage,
        corpus::storage,
    );
}

/// Exports protect names. Private constructors still depend on field order.
#[test]
fn definitions() {
    compare(
        include_str!("../fixtures/stock/definitions.rs"),
        Group::Definitions(u32::MAX),
        corpus::definitions,
    );
}

/// An assignment can suppress the warning on its addition.
#[test]
fn strings() {
    compare(
        include_str!("../fixtures/stock/strings.rs"),
        Group::Strings,
        corpus::strings,
    );
}

/// Unknown identities cannot justify a warning. A replacement must keep the comment on the operand.
#[test]
fn resolution_and_comments() {
    let source = b"fn change(flag:bool){ let _=flag /* keep */ == true; }";
    let tree = rsc_syntax::parse(source, Edition::E2024);
    assert_eq!(tree.diagnostics(), &[]);
    assert!(check(tree.root(), Group::Unknown, |_| true).expect("valid").is_empty());
    let mut hits = check(tree.root(), Group::Booleans(u32::MAX), |_| true).expect("valid");
    assert_eq!(hits.len(), 1);
    let hit = hits.pop().expect("comparison").finding;
    assert_eq!(hit.rule, "clippy::bool_comparison");
    assert!(hit.edits().is_empty());
}

/// Contract: `needless_borrow`, `explicit_auto_deref` and `len_zero` read the types that the crate states, as the
/// pinned driver reads them from the compiler (probes `refs121` and `refs122`, runs 121 and 122).
/// Defect: a borrow of a reference, a dereference before a stated reference type or a length comparison passes
/// without a finding (run 120: 199 such misses in 65 packages). Each control would be a wrong warning: a generic
/// parameter and `dyn` take the borrow as it is, and `&String` to `&str` needs its one dereference.
#[test]
fn borrows_and_lengths_by_the_types_of_the_crate() {
    let source = "use std::collections::HashMap;\npub struct S {\n    pub name: String,\n    pub tag: &'static str,\n    pub map: HashMap<u8, u8>,\n    pub list: Vec<u8>,\n}\npub struct W<'a> {\n    pub glob: &'a str,\n}\nfn takes_str(_: &str) {}\nfn takes_generic<T>(_: &T) {}\nfn takes_dyn(_: &dyn std::fmt::Debug) {}\nimpl S {\n    fn by_ref(&self) -> usize {\n        0\n    }\n    pub fn f<'a>(&'a self, a: &'a str, b: &String, s: &&str) -> W<'a> {\n        takes_str(&a);\n        takes_str(&b);\n        takes_generic(&a);\n        takes_dyn(&a);\n        takes_str(&self.name);\n        takes_str(&self.tag);\n        let _ = (&self.map).len() + (&self).by_ref();\n        takes_str(*s);\n        takes_str(&*self.name);\n        let _ = self.list.len() > 0 || 1 > self.name.len() || self.list.len() > 1;\n        W { glob: &a }\n    }\n}\n";
    let hits = |group: Group<'_>, rule: &'static str| -> Vec<String> {
        let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
        check(tree.root(), group, |r| r == rule)
            .expect("valid source")
            .into_iter()
            .map(|hit| source.get(hit.finding.range).unwrap_or_default().to_owned())
            .collect()
    };
    assert_eq!(
        hits(Group::Spans, "clippy::needless_borrow"),
        ["&a", "&b", "&self.tag", "(&self.map)", "(&self)", "&a"]
    );
    assert_eq!(
        hits(Group::Expressions, "clippy::explicit_auto_deref"),
        ["*s", "&*self.name"]
    );
    assert_eq!(
        hits(Group::Booleans(u32::MAX), "clippy::len_zero"),
        ["self.list.len() > 0", "1 > self.name.len()"]
    );
}

/// Contract: the types follow the names of the crate as the compiler does: a primitive type beside `use std::str`,
/// a prelude type beside a glob import of the standard library, an item in a body, a pattern, a `for` loop, the
/// value of a `match`, the `Deref` of a type of the crate and the fields of an enum variant (probes `refs123` to
/// `refs125`, runs 123 to 125).
/// Defect: one `use std::fmt::*;` or one `use` in a body removed each type of a file, so the rules stayed silent.
#[test]
fn types_follow_names_patterns_and_variants() {
    let source = "use std::fmt::*;\nuse std::str;\npub enum Info<'a> {\n    Static(&'static str),\n    Named { name: &'a str },\n}\npub struct Buf(Vec<u8>);\nimpl std::ops::Deref for Buf {\n    type Target = [u8];\n    fn deref(&self) -> &[u8] {\n        &self.0\n    }\n}\nfn takes_str(_: &str) {}\nfn takes_bytes(_: &[u8]) {}\nimpl<'a> Info<'a> {\n    pub fn f(&self, o: Option<&str>, v: &Vec<&str>, b: &Buf) -> Info<'a> {\n        use std::cmp::min;\n        if let Some(x) = o {\n            takes_str(&x);\n        }\n        for x in v {\n            takes_str(&x);\n        }\n        let s = match o {\n            Some(y) => y,\n            None => return Info::Static(\"\"),\n        };\n        takes_str(&s);\n        takes_bytes(&**b);\n        let _ = min(b.len(), 1) == 0 || b.len() == 0;\n        match self {\n            Info::Static(t) => Info::Static(*t),\n            Info::Named { name } => Info::Named { name: *name },\n        }\n    }\n}\n";
    let hits = |group: Group<'_>, rule: &'static str| -> Vec<String> {
        let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
        check(tree.root(), group, |r| r == rule)
            .expect("valid source")
            .into_iter()
            .map(|hit| source.get(hit.finding.range).unwrap_or_default().to_owned())
            .collect()
    };
    assert_eq!(hits(Group::Spans, "clippy::needless_borrow"), ["&x", "&x", "&s"]);
    assert_eq!(
        hits(Group::Expressions, "clippy::explicit_auto_deref"),
        ["&**b", "*t", "*name"]
    );
    assert_eq!(hits(Group::Booleans(u32::MAX), "clippy::len_zero"), ["b.len() == 0"]);
}

/// Contract: a closure parameter takes its type from the method that calls the closure, and a `for` loop from the
/// items of its iterator, for the standard iterators, `Option` and `Result` (probe `refs130`, run 130).
/// Defect: a name that a closure or an iterator chain binds had no type, so `len_zero` and `needless_borrow` missed it
/// (run 128: yasna, getopts, backtrace). The error value of `map_err` is a `String`, whose borrow is needed.
#[test]
fn closure_parameters_and_iterator_items_have_types() {
    let source = "use std::collections::HashMap;\nfn is_arg(_: &str) -> bool {\n    true\n}\npub fn f(v: &Vec<String>, names: &[&str], r: Result<&str, String>, m: &HashMap<String, Vec<u8>>) -> usize {\n    let mut args = v.iter().peekable();\n    let a = args.peek().map_or(true, |n| is_arg(&n));\n    let b = names.iter().any(|nm| is_arg(&nm));\n    let e = r.map(|s| is_arg(&s)).map_err(|x| is_arg(&x));\n    for (k, list) in m.iter() {\n        let _ = is_arg(&k) || list.len() == 0;\n    }\n    for (_, s) in names.iter().enumerate() {\n        let _ = is_arg(&s);\n    }\n    usize::from(a) + usize::from(b) + usize::from(e.is_ok()) + v.iter().map(|s| s.len() == 0).count()\n}\n";
    let hits = |group: Group<'_>, rule: &'static str| -> Vec<String> {
        let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
        check(tree.root(), group, |r| r == rule)
            .expect("valid source")
            .into_iter()
            .map(|hit| source.get(hit.finding.range).unwrap_or_default().to_owned())
            .collect()
    };
    assert_eq!(
        hits(Group::Spans, "clippy::needless_borrow"),
        ["&n", "&nm", "&s", "&k", "&s"]
    );
    assert_eq!(
        hits(Group::Booleans(u32::MAX), "clippy::len_zero"),
        ["list.len() == 0", "s.len() == 0"]
    );
}

/// Contract: `get_first` reports `get(0)` where the call selects the `get` of a slice or of a `VecDeque`, as the
/// pinned rule reads the implementation of the method (probe `first127`, run 127).
/// Defect: the 12 findings of 10 corpus packages passed without a finding. A map, another index and a type of the
/// crate with its own `get` are the controls.
#[test]
fn get_first_by_the_type_of_the_receiver() {
    let source = "use std::collections::{HashMap, VecDeque};\npub struct Own(Vec<u8>);\nimpl Own {\n    pub fn get(&self, i: usize) -> Option<&u8> {\n        self.0.get(i)\n    }\n}\npub struct S {\n    pub tokens: Vec<u8>,\n    pub map: HashMap<usize, u8>,\n}\nimpl S {\n    pub fn f(&self, a: &[u8], d: &VecDeque<u8>, o: &Own) -> Option<u8> {\n        let _ = a.get(0);\n        let _ = d.get(0);\n        let _ = o.get(0);\n        let _ = self.map.get(&0);\n        let _ = a.get(1);\n        self.tokens.get(0).copied()\n    }\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let hits: Vec<_> = check(tree.root(), Group::Iterators(u32::MAX), |r| r == "clippy::get_first")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let text = source.get(hit.finding.range.clone()).unwrap_or_default().to_owned();
            (text, hit.finding.edits())
        })
        .collect();
    let edit = |at: &str, to: &str| {
        let start = source.find(at).unwrap_or_default();
        (at.to_owned(), vec![(start..start + at.len(), MACHINE, to.to_owned())])
    };
    assert_eq!(
        hits,
        [
            edit("a.get(0)", "a.first()"),
            edit("d.get(0)", "d.front()"),
            edit("self.tokens.get(0)", "self.tokens.first()"),
        ]
    );
}

/// Contract: `clone_on_copy` reports `x.clone()` where the call selects `Clone::clone` and the value is `Copy`: a
/// primitive type, a tuple, an `Option`, a type that derives or implements `Copy`, and a generic parameter or `Self`
/// with a `Copy` bound. The message prints the type as the driver does, and the edit dereferences a borrowed receiver
/// (probe `copy132`, run 132).
/// Defect: the 29 findings of 13 corpus packages passed without a finding. A type that is not `Copy`, a receiver behind
/// two references, a borrow of the result, a `let ref` and a method that borrows the result are the controls.
#[test]
fn clone_on_copy_by_the_type_of_the_receiver() {
    let source = "#[derive(Clone, Copy)]\npub struct Span {\n    pub end: usize,\n}\nimpl Span {\n    pub fn width(self) -> usize {\n        self.end\n    }\n    pub fn wide(&self) -> bool {\n        self.end > 1\n    }\n}\n#[derive(Clone, Copy)]\npub struct Stream<'a>(&'a str);\n#[derive(Clone)]\npub struct Owned(Vec<u8>);\npub struct Scale<T, U>(T, U);\nimpl<T: Clone, U: Clone> Clone for Scale<T, U> {\n    fn clone(&self) -> Self {\n        Scale(self.0.clone(), self.1.clone())\n    }\n}\nimpl<T: Copy, U: Copy> Copy for Scale<T, U> {}\npub trait Interval: Clone + Copy {\n    fn twice(&self) -> Self {\n        self.clone()\n    }\n}\npub fn f(span: &Span, n: usize, m: &mut u32, s: Stream<'_>, o: &Owned, t: &(u8, u16), r: &&Span) -> usize {\n    let _ = (span.clone(), n.clone(), m.clone(), s.clone(), o.clone(), t.clone(), r.clone());\n    let _ = (&span.clone(), span.clone().wide(), Some(n).clone());\n    let ref z = n.clone();\n    let p = (span.clone());\n    span.clone().end + span.clone().width() + *z + p.end\n}\npub fn g<T: Copy>(x: Scale<T, u8>, v: &T, w: Scale<String, u8>) -> T {\n    let _ = (x.clone(), w.clone());\n    v.clone()\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let hits: Vec<_> = check(tree.root(), Group::Spans, |r| r == "clippy::clone_on_copy")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let text = source.get(hit.finding.range.clone()).unwrap_or_default().to_owned();
            let message = hit.finding.message.to_string();
            let edit = hit.finding.edits().into_iter().map(|(_, _, to)| to).collect::<Vec<_>>();
            (text, message, edit)
        })
        .collect();
    let hit = |at: &str, ty: &str, to: &str| {
        (
            at.to_owned(),
            format!("using `clone` on type `{ty}` which implements the `Copy` trait"),
            vec![to.to_owned()],
        )
    };
    assert_eq!(
        hits,
        [
            hit("self.clone()", "Self", "*self"),
            hit("span.clone()", "Span", "*span"),
            hit("n.clone()", "usize", "n"),
            hit("m.clone()", "u32", "*m"),
            hit("s.clone()", "Stream<'_>", "s"),
            hit("t.clone()", "(u8, u16)", "*t"),
            hit("Some(n).clone()", "Option<usize>", "Some(n)"),
            hit("(span.clone())", "Span", "*span"),
            hit("span.clone()", "Span", "(*span)"),
            hit("span.clone()", "Span", "(*span)"),
            hit("x.clone()", "Scale<T, u8>", "x"),
            hit("v.clone()", "T", "*v"),
        ]
    );
}

/// Contract: `needless_range_loop` reports a range loop whose body indexes one sequence with the loop variable alone,
/// as the pinned visitor reads the body: through a field, a static, an index in a macro group, a `vec!` local and the
/// length of an array. A use outside an index gives the `enumerate` form (probe `ranges134`, run 134).
/// Defect: the 22 findings of 16 corpus packages passed without a finding. Another use of the sequence, an index with
/// arithmetic and a sequence declared in the loop are the controls.
#[test]
fn needless_range_loop_by_the_body_of_the_loop() {
    let source = "static NAMES: [&str; 3] = [\"a\", \"b\", \"c\"];\npub struct S {\n    pub v: Vec<u8>,\n    pub t: [u32; 4],\n}\nimpl S {\n    pub fn f(&mut self, w: &[u8], k: usize) -> usize {\n        let mut total = 0;\n        for i in 0..4 {\n            total += self.t[i] as usize;\n        }\n        for i in 1..NAMES.len() {\n            if NAMES[i] == \"b\" {\n                total += i;\n            }\n        }\n        for i in k..k + 3 {\n            println!(\"{}\", w[i]);\n        }\n        let flags = vec![false; k];\n        for i in 0..k {\n            if flags[i] {\n                total += 1;\n            }\n        }\n        for i in 0..k {\n            self.v[i] += 1;\n        }\n        for i in 0..w.len() {\n            total += w[i] as usize + w.len() + w[(i + 2) % 3] as usize;\n        }\n        for i in 0..k {\n            let local = [1u8, 2];\n            total += local[i] as usize;\n        }\n        total\n    }\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let hits: Vec<_> = check(tree.root(), Group::Loops, |r| r == "clippy::needless_range_loop")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let text = source.get(hit.finding.range.clone()).unwrap_or_default().to_owned();
            let message = hit.finding.message.to_string();
            let edit = hit.finding.edits().into_iter().map(|(_, _, to)| to).collect::<Vec<_>>();
            (text, message, edit)
        })
        .collect();
    let hit = |at: &str, form: &str, name: &str, edit: [&str; 2]| {
        (
            at.to_owned(),
            format!("the loop variable `i` is {form} index `{name}`"),
            edit.map(str::to_owned).to_vec(),
        )
    };
    assert_eq!(
        hits,
        [
            hit("0..4", "only used to", "self.t", ["<item>", "&self.t"]),
            hit(
                "1..NAMES.len()",
                "used to",
                "NAMES",
                ["(i, <item>)", "NAMES.iter().enumerate().skip(1)"]
            ),
            hit("k..k + 3", "only used to", "w", ["<item>", "w.iter().skip(k).take(3)"]),
            hit("0..k", "only used to", "flags", ["<item>", "flags.iter().take(k)"]),
            hit(
                "0..k",
                "only used to",
                "self.v",
                ["<item>", "self.v.iter_mut().take(k)"]
            ),
        ]
    );
}

/// Contract: `assign_op_pattern` reports `a = a op b`, and `a = b op a` for a commutative operator, where the
/// operands are primitive numbers and the value holds `a` once. A shift takes each integer on its right (probe
/// `assign136`, run 136).
/// Defect: the findings of fnv, globset and seahash passed without a finding, because the check read `+` alone. A
/// second use of the target, a constant function and the method of the assign operator, also with a type argument
/// as in `AddAssign<Duration>` (quanta, run 137), are the controls.
#[test]
fn assign_op_pattern_by_the_types_of_the_operands() {
    let source = "pub struct Fnv(pub u64);\npub struct Pair(pub u32);\nimpl std::ops::AddAssign<Pair> for Pair {\n    fn add_assign(&mut self, other: Pair) {\n        self.0 = self.0 + other.0;\n    }\n}\nimpl Fnv {\n    pub fn write(&mut self, bytes: &[u8]) {\n        let Fnv(mut hash) = *self;\n        for byte in bytes.iter() {\n            hash = hash ^ (*byte as u64);\n        }\n        self.0 = self.0 ^ u64::from(bytes.len() as u8);\n    }\n}\npub const fn konst(mut x: u32) -> u32 {\n    x = x + 1;\n    x\n}\npub fn f(buf: &[u8], mut b: bool, c: bool, y: u16) -> usize {\n    let mut e = buf.len() % 32;\n    e = 2 * e;\n    e = e >> y;\n    b = b & c;\n    e = e + e;\n    e + usize::from(b)\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let edits: Vec<_> = check(tree.root(), Group::Operators(u32::MAX), |r| {
        r == "clippy::assign_op_pattern"
    })
    .expect("valid source")
    .into_iter()
    .flat_map(|hit| hit.finding.edits().into_iter().map(|(_, _, to)| to))
    .collect();
    assert_eq!(
        edits,
        [
            "hash ^= (*byte as u64)",
            "self.0 ^= u64::from(bytes.len() as u8)",
            "e *= 2",
            "e >>= y",
            "b &= c"
        ]
    );
}

/// Contract: `unwrap_or_default` reports `unwrap_or(F())` and `unwrap_or_else(F)` on an `Option` or a `Result`, where
/// `F` is `T::default` or a `new` whose type implements `Default`, as the pinned rule reads it (probe `defaults138`,
/// run 138). A `Result` needs Rust 1.16.
/// Defect: the findings of git2, dirs-sys and proptest passed without a finding. A `new` of a type without `Default`
/// is the control.
#[test]
fn unwrap_or_default_by_the_type_of_the_value() {
    let source = "#[derive(Default)]\npub struct Options;\npub struct Callbacks;\nimpl Callbacks {\n    pub fn new() -> Callbacks {\n        Callbacks\n    }\n}\nimpl Default for Callbacks {\n    fn default() -> Self {\n        Self::new()\n    }\n}\npub struct Plain;\nimpl Plain {\n    pub fn new() -> Plain {\n        Plain\n    }\n}\npub fn f(a: Option<Callbacks>, b: Option<Options>, c: Option<Vec<u8>>, e: Option<Plain>, g: Result<String, ()>) {\n    let _ = a.unwrap_or_else(Callbacks::new);\n    let _ = b.unwrap_or_else(Options::default);\n    let _ = c.unwrap_or(Vec::new());\n    let _ = e.unwrap_or_else(Plain::new);\n    let _ = g.unwrap_or(String::new());\n}\n";
    let hits = |minor: u32| -> Vec<String> {
        let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
        check(tree.root(), Group::Iterators(minor), |r| {
            r == "clippy::unwrap_or_default"
        })
        .expect("valid source")
        .into_iter()
        .map(|hit| source.get(hit.finding.range).unwrap_or_default().to_owned())
        .collect()
    };
    assert_eq!(
        hits(16),
        [
            "unwrap_or_else(Callbacks::new)",
            "unwrap_or_else(Options::default)",
            "unwrap_or(Vec::new())",
            "unwrap_or(String::new())"
        ]
    );
    assert_eq!(hits(15).len(), 3);
}

/// Contract: `chunks_exact_to_as_chunks` reports a constant chunk size on a slice from Rust 1.88, as the pinned driver
/// does (probe `chunks124`, run 124). Defect: the 15 findings of 9 corpus packages passed without a finding. A size
/// from a variable and an older minimum Rust version are the controls.
#[test]
fn chunks_exact_with_a_constant_size() {
    let source = "const SIZE: usize = 4;\npub fn f(a: &[u8], n: usize) -> usize {\n    let mut total = 0;\n    for chunk in a.chunks_exact(SIZE) {\n        total += chunk.len();\n    }\n    total + a.chunks_exact(2).count() + a.chunks_exact(n).count()\n}\n";
    let hits = |minor: u32| -> Vec<String> {
        let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
        check(tree.root(), Group::Iterators(minor), |r| {
            r == "clippy::chunks_exact_to_as_chunks"
        })
        .expect("valid source")
        .into_iter()
        .map(|hit| source.get(hit.finding.range).unwrap_or_default().to_owned())
        .collect()
    };
    assert_eq!(hits(88), ["chunks_exact(SIZE)", "chunks_exact(2)"]);
    assert!(hits(87).is_empty());
}

/// The package limit counts visible names. Leaking a sibling scope or counting a shadow changes the spans.
#[test]
fn binding_thresholds() {
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse(include_bytes!("../fixtures/stock/bindings.rs"), edition);
        let names = |limit| {
            check(tree.root(), Group::Bindings(limit), |rule| {
                rule == "clippy::many_single_char_names"
            })
            .expect("valid bindings")
            .into_iter()
            .map(|hit| {
                std::iter::once(hit.finding.range.start)
                    .chain(hit.locations.into_iter().map(|r| r.start))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
        };
        assert_eq!(
            names(3),
            [
                vec![28, 35, 42, 59, 74, 89, 104],
                vec![201, 207, 225, 236],
                vec![201, 207, 255, 266]
            ]
        );
        assert!(names(7).is_empty());
    }
}

/// A source comment also forms a paragraph in an included file. Preserve its own byte range and suppress edits.
#[test]
fn included_paragraphs() {
    let source = br#"#[doc = include_str!("more.rs")] pub struct More;"#;
    let text = "// Renamed input\n\n// Done.\n\n// Last\n";
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse(source, edition);
        assert_eq!(tree.diagnostics(), &[]);
        let reports = check(tree.root(), Group::Docs(Some(("more.rs", text))), |rule| {
            rule == "clippy::doc_paragraphs_missing_punctuation"
        })
        .expect("valid source");
        let spans = reports
            .into_iter()
            .map(|hit| {
                assert!(hit.included);
                let span = hit.finding.range.clone();
                assert!(hit.finding.edits().is_empty());
                span
            })
            .collect::<Vec<_>>();
        assert_eq!(spans, [16..16, 35..35]);
    }
}

/// The pinned rule sums the marker widths of the open list items. A nested item's text column is not overindented,
/// and a lazy line gets the missing spaces. Before, each continuation with more than two spaces was overindented.
/// An item indented before its marker counts those spaces too. The forms come from async-broadcast 0.7.2 and
/// anyhow 1.0.105 (corpus runs 58 and 62).
#[test]
fn nested_doc_lists() {
    let source = "//! * outer item\n//!   text of the outer item\n//!   - nested item\n//!     text of the nested item\n//!       overindented text\n//!   lazy text\n//!\n//! 1. ordered item\n//!      overindented text\n//!\n//!   - indented item\n//!     text of the indented item\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let rows: Vec<_> = check(tree.root(), Group::Docs(None), |rule| {
        matches!(
            rule,
            "clippy::doc_lazy_continuation" | "clippy::doc_overindented_list_items"
        )
    })
    .expect("valid source")
    .into_iter()
    .map(|hit| {
        let (rule, range) = (hit.finding.rule, hit.finding.range.clone());
        let edits: Vec<_> = hit
            .finding
            .edits()
            .into_iter()
            .map(|(at, _, text)| (at, text))
            .collect();
        (rule, range, edits)
    })
    .collect();
    let at = |text: &str| source.find(text).unwrap_or_default();
    let ordered = source.rfind("     overindented").unwrap_or_default();
    let (over, lazy) = (at("      overindented"), at("  lazy"));
    assert_eq!(
        rows,
        [
            (
                "clippy::doc_overindented_list_items",
                over..over + 6,
                vec![(over..over + 6, "    ".to_owned())]
            ),
            (
                "clippy::doc_lazy_continuation",
                lazy..lazy + 2,
                vec![(lazy + 2..lazy + 2, "  ".to_owned())]
            ),
            (
                "clippy::doc_overindented_list_items",
                ordered..ordered + 5,
                vec![(ordered..ordered + 5, "   ".to_owned())]
            ),
        ]
    );
}

/// The pinned rules skip `self.len() == 0` in the body of `is_empty`, a doctest with more than its `fn main`, and a
/// `#[test]` in a `no_run` block. Before, each one gave a finding (corpus run 59: aho-corasick, backtrace).
#[test]
fn pinned_doc_and_length_exceptions() {
    let source = "struct S;\nimpl S {\n    fn len(&self) -> usize {\n        0\n    }\n    fn is_empty(&self) -> bool {\n        self.len() == 0\n    }\n    fn other(&self) -> bool {\n        self.len() == 0\n    }\n}\n/// ```\n/// use std::fmt;\n/// fn main() {}\n/// ```\n///\n/// ```no_run\n/// #[test]\n/// fn t() {}\n/// ```\n///\n/// ```\n/// fn main() {\n/// }\n/// ```\npub fn f() {}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let selected = |rule: &str| {
        matches!(
            rule,
            "clippy::len_zero" | "clippy::needless_doctest_main" | "clippy::test_attr_in_doctest"
        )
    };
    let rows: Vec<_> = [Group::Booleans(u32::MAX), Group::Docs(None)]
        .into_iter()
        .flat_map(|group| check(tree.root(), group, selected).expect("valid source"))
        .map(|hit| {
            (
                hit.finding.rule,
                source.get(hit.finding.range.clone()).unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("clippy::len_zero", "self.len() == 0"),
            ("clippy::needless_doctest_main", "fn main")
        ]
    );
}

/// A fence in a doc attribute opens a code block, and its `not(..)` twin is the same fence. The code is no prose.
/// Before, `doc_markdown` reported the words of the code (corpus run 62: encode_unicode, pbkdf2).
#[test]
fn fence_in_doc_attributes() {
    let source = "//! Text.\n//!\n#![cfg_attr(feature = \"std\", doc = \"```\")]\n#![cfg_attr(not(feature = \"std\"), doc = \"```ignore\")]\n//! use encode_unicode::{IterExt, StrExt};\n//! ```\n//!\n//! A word like hex_literal here.\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let rows: Vec<_> = check(tree.root(), Group::Docs(None), |rule| rule == "clippy::doc_markdown")
        .expect("valid source")
        .into_iter()
        .map(|hit| source.get(hit.finding.range).unwrap_or_default())
        .collect();
    assert_eq!(rows, ["hex_literal"]);
}

/// Without types and resolved calls, the pinned rules give no finding for these forms:
/// - a trait method that calls `self.name()`, which can be an inherent method;
/// - an `unsafe` or `const` block as a condition;
/// - a typed `let`, which can coerce;
/// - a closure with `?`, which can return early;
/// - an `iter` method whose result can implement `Iterator`.
///
/// Before, each one gave a native finding (corpus run 64: arrow-array, bytes, arrow-select, object, arrow-buffer).
/// One control for each rule keeps its finding.
#[test]
fn pinned_flow_exceptions() {
    let source = "impl S {\n    fn walk(&self, n: u8) { if n > 0 { self.walk(n - 1) } }\n    fn slice(&self) -> u8 { 1 }\n    fn iter(&self) -> u8 { 1 }\n}\nimpl R {\n    fn iter(&self) -> RowsIter<'_> { todo!() }\n}\nimpl A for S {\n    fn slice(&self) -> u8 { self.slice() }\n}\nfn f(p: &u8) -> Option<u8> {\n    if unsafe { g() } {}\n    if const { true } {}\n    if { g() } {}\n    let a = 1;\n    let a = a;\n    let p: &dyn Any = p;\n    let _ = (|x: u8| x)(1);\n    let _ = (|| -> Option<u8> { Some(h()?) })();\n    None\n}\nstruct S;\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let selected = |rule: &str| {
        matches!(
            rule,
            "clippy::self_only_used_in_recursion"
                | "clippy::iter_not_returning_iterator"
                | "clippy::blocks_in_conditions"
                | "clippy::redundant_locals"
                | "clippy::redundant_closure_call"
        )
    };
    let mut rows: Vec<_> = [
        Group::Flow(&[]),
        Group::Iterators(u32::MAX),
        Group::Branches,
        Group::Statements,
        Group::Expressions,
    ]
    .into_iter()
    .flat_map(|group| check(tree.root(), group, selected).expect("valid source"))
    .map(|hit| {
        let line = source
            .get(..hit.finding.range.start)
            .unwrap_or_default()
            .matches('\n')
            .count()
            + 1;
        (hit.finding.rule, line)
    })
    .collect();
    rows.sort_unstable();
    assert_eq!(
        rows,
        [
            ("clippy::blocks_in_conditions", 15),
            ("clippy::iter_not_returning_iterator", 4),
            ("clippy::redundant_closure_call", 19),
            ("clippy::redundant_locals", 17),
            ("clippy::self_only_used_in_recursion", 2),
        ]
    );
}

/// The pinned `manual_range_contains` compares one local with two constants in opposite directions. It reads `&&`,
/// `||` and chains of one operator. It skips a const context, a field, and `||` on floats, where NaN differs.
/// Before, the native rule read only `x >= lo && x < hi`: it missed 143 findings of the driver and reported a
/// `const fn` and a field (corpus run 64: aho-corasick, http, zlib-rs). The condition of `assert!` and `debug_assert!`
/// is authored code, and the driver checks it too (corpus run 114: cesu8, snap, yasna).
#[test]
fn range_contains_forms() {
    let source = "const fn c(b: u8) -> bool { b >= 32 && b < 127 }\nfn f(b: u8, x: f64, h: H, ok: bool) -> bool {\n    b'a' <= b && b <= b'f'\n        || x < 1.0 || x > 2.0\n        || b < 3 || b > 9\n        || h.val >= 0x20 && h.val < 0x7f\n        || ok && b >= 1 && b < 4\n}\nfn g(b: u8) {\n    assert!(b == 0 || (b'0' <= b && b <= b'9'), \"bad\");\n    debug_assert!(1 <= b && b <= 64 && b != 7);\n}\nconst fn k(b: u8) {\n    assert!(1 <= b && b <= 2);\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let mut rows: Vec<_> = check(tree.root(), Group::Numbers, |rule| {
        rule == "clippy::manual_range_contains"
    })
    .expect("valid source")
    .into_iter()
    .map(|hit| {
        let text = source.get(hit.finding.range.clone()).unwrap_or_default();
        let message = hit.finding.message.to_string();
        let edits: Vec<_> = hit.finding.edits().into_iter().map(|(_, _, edit)| edit).collect();
        (text, message, edits)
    })
    .collect();
    rows.sort_unstable();
    let row = |text, kind: &str, edit: &str| {
        (
            text,
            format!("manual `{kind}::contains` implementation"),
            vec![edit.to_owned()],
        )
    };
    assert_eq!(
        rows,
        [
            row(
                "(b'0' <= b && b <= b'9')",
                "RangeInclusive",
                "(b'0'..=b'9').contains(&b)"
            ),
            row("1 <= b && b <= 64", "RangeInclusive", "(1..=64).contains(&b)"),
            row("b < 3 || b > 9", "!RangeInclusive", "!(3..=9).contains(&b)"),
            row("b >= 1 && b < 4", "Range", "(1..4).contains(&b)"),
            row("b'a' <= b && b <= b'f'", "RangeInclusive", "(b'a'..=b'f').contains(&b)"),
        ]
    );
}

/// The pinned `legacy_numeric_constants` reports a path to a constant of a legacy module, `max_value` and
/// `min_value` on an integer type, and an import of a legacy module or constant, also in a group and outside a
/// function. `std::f64` is no legacy module, because it also holds `consts` (approx, corpus run 68).
/// Before, the native rule read only `std::u*::MAX` in a function (corpus run 64: aho-corasick).
#[test]
fn legacy_numeric_forms() {
    let source = "use std::u32;\nuse core::{cmp, f64, u16, usize};\nuse std::f32;\nuse std::f64::EPSILON;\nconst A: u32 = std::u32::MAX;\nfn f() -> i64 {\n    let _ = core::f64::NAN;\n    i64::max_value() + ::std::i64::MIN\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let mut rows: Vec<_> = check(tree.root(), Group::Arithmetic(u32::MAX), |rule| {
        rule == "clippy::legacy_numeric_constants"
    })
    .expect("valid source")
    .into_iter()
    .map(|hit| {
        let range = hit.finding.range.clone();
        let message = hit.finding.message.to_string();
        let edits: Vec<_> = hit.finding.edits().into_iter().map(|(_, _, edit)| edit).collect();
        (range.start, source.get(range).unwrap_or_default(), message, edits)
    })
    .collect();
    rows.sort_unstable();
    let modules = "importing legacy numeric constants";
    let usage = "usage of a legacy numeric constant";
    let found: Vec<_> = rows
        .iter()
        .map(|(_, text, message, edits)| (*text, message.as_str(), edits.join("")))
        .collect();
    assert_eq!(
        found,
        [
            ("std::u32", modules, String::new()),
            ("u16", modules, String::new()),
            ("usize", modules, String::new()),
            (
                "std::f64::EPSILON",
                "importing a legacy numeric constant",
                String::new()
            ),
            ("std::u32::MAX", usage, "u32::MAX".to_owned()),
            ("core::f64::NAN", usage, "f64::NAN".to_owned()),
            (
                "i64::max_value()",
                "usage of a legacy numeric method",
                "i64::MAX".to_owned()
            ),
            ("::std::i64::MIN", usage, "i64::MIN".to_owned()),
        ]
    );
}

/// The pinned rules skip another ABI for `too_many_arguments`, a `return` with an attribute for `needless_return`
/// and an arm with `?` or a const function for `manual_map`, because a closure cannot return from the function and
/// `Option::map` is not const (bumpalo). Before, each one gave a
/// native finding (corpus run 64: wasip2, critical-section, ciborium). One control for each rule keeps its finding.
#[test]
fn pinned_return_and_signature_exceptions() {
    let source = "extern \"C\" fn c(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) {}\nfn r(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) {}\nfn n() -> u8 {\n    #[cfg(unix)]\n    return 1;\n}\nfn m() -> u8 {\n    return 2;\n}\nfn p(x: Option<u8>) -> Option<Option<u8>> {\n    let _ = match x {\n        Some(v) => Some(v + 1),\n        None => None,\n    };\n    Some(match x {\n        Some(v) => Some(g(v)?),\n        None => None,\n    })\n}\nconst fn q(x: Option<u8>) -> Option<u8> {\n    match x {\n        Some(v) => Some(v + 1),\n        None => None,\n    }\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let selected = |rule: &str| {
        matches!(
            rule,
            "clippy::too_many_arguments" | "clippy::needless_return" | "clippy::manual_map"
        )
    };
    let mut rows: Vec<_> = [Group::Signatures, Group::Statements, Group::Patterns(u32::MAX)]
        .into_iter()
        .flat_map(|group| check(tree.root(), group, selected).expect("valid source"))
        .map(|hit| {
            let line = source
                .get(..hit.finding.range.start)
                .unwrap_or_default()
                .matches('\n')
                .count()
                + 1;
            (hit.finding.rule, line)
        })
        .collect();
    rows.sort_unstable();
    assert_eq!(
        rows,
        [
            ("clippy::manual_map", 11),
            ("clippy::needless_return", 8),
            ("clippy::too_many_arguments", 2)
        ]
    );
}

/// The pinned `unnecessary_cast` reports a literal cast to a primitive of its kind without type facts. It writes the
/// literal with the target as suffix, and keeps the parentheses of a negated literal before a method call. It skips
/// zero and an integer wider than the mantissa for a float, another suffix, and a character literal. Like rustc,
/// the span of a parenthesized cast holds its parentheses (fiat-crypto, corpus run 68).
/// Before, the native rules gave none of the 3,817 literal findings of the driver (corpus run 66).
/// A byte literal and a parameter cast to their own stated type get the same-type message (corpus run 89).
#[test]
fn literal_casts() {
    let source = "fn f(x: u32) {\n    let _ = (1 as u32, 0xff as u8, -1 as i32, 1.0 as f32, 1. as f64, 1 as f64, 1_000u32 as u32);\n    let _ = (-1 as i32).abs();\n    let _ = (0 as f64, 16777217 as f32, 1u8 as u32, b'a' as u8, x as u32, 1f64 as f64);\n    let _ = x & ((1 as u32));\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let rows: Vec<_> = check(tree.root(), Group::Numbers, |rule| rule == "clippy::unnecessary_cast")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let (text, message) = (
                source.get(hit.finding.range.clone()).unwrap_or_default(),
                hit.finding.message.to_string(),
            );
            let edits: Vec<_> = hit.finding.edits().into_iter().map(|(_, _, edit)| edit).collect();
            (text, message, edits.join(""))
        })
        .collect();
    let row = |text, kind: &str, to: &str, edit: &str| {
        (
            text,
            format!("casting {kind} literal to `{to}` is unnecessary"),
            edit.to_owned(),
        )
    };
    assert_eq!(
        rows,
        [
            row("1 as u32", "integer", "u32", "1_u32"),
            row("0xff as u8", "integer", "u8", "0xff_u8"),
            row("-1 as i32", "integer", "i32", "-1_i32"),
            row("1.0 as f32", "float", "f32", "1.0_f32"),
            row("1. as f64", "float", "f64", "1_f64"),
            row("1 as f64", "integer", "f64", "1_f64"),
            row("1_000u32 as u32", "integer", "u32", "1_000_u32"),
            row("(-1 as i32)", "integer", "i32", "(-1_i32)"),
            (
                "b'a' as u8",
                "casting to the same type is unnecessary (`u8` -> `u8`)".to_owned(),
                "b'a'".to_owned(),
            ),
            (
                "x as u32",
                "casting to the same type is unnecessary (`u32` -> `u32`)".to_owned(),
                "x".to_owned(),
            ),
            row("((1 as u32))", "integer", "u32", "1_u32"),
        ]
    );
}

/// The pinned `needless_return` reads the tail of the body: both branches of an `if`, each arm of a `match` and a
/// nested block. The edit removes `return` and each semicolon on the way with the spaces on its line. A bare
/// `return` also removes the spaces before it, and a block-like left operand gets parentheses. Before, the native rule read only the last statement and also
/// removed the line break before the closing brace (corpus run 69: alloc-no-stdlib, 72 missed findings and 52 edits).
#[test]
fn tail_returns() {
    let source = "fn a(x: u8) -> u8 {\n    if x > 1 {\n        return 1;\n    } else if x > 0 {\n        return 2 ;\n    } else {\n        match x {\n            0 => return 3,\n            _ => { return 4; }\n        }\n    }\n}\nfn b() {\n    work();\n    return;\n}\nfn c() -> u8 {\n    return 5;\n}\nfn e(x: bool) -> u8 {\n    return if x { 1 } else { 2 } + 1;\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let text = |range: std::ops::Range<usize>| source.get(range).unwrap_or_default();
    let rows: Vec<_> = check(tree.root(), Group::Statements, |rule| rule == "clippy::needless_return")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let at = text(hit.finding.range.clone());
            let edits: Vec<_> = hit
                .finding
                .edits()
                .into_iter()
                .map(|(r, _, edit)| (text(r), edit))
                .collect();
            (at, edits)
        })
        .collect();
    let row =
        |at, edits: &[(&'static str, &str)]| (at, edits.iter().map(|(r, e)| (*r, (*e).to_owned())).collect::<Vec<_>>());
    assert_eq!(
        rows,
        [
            row("return 1", &[("return 1", "1"), (";", "")]),
            row("return 2", &[("return 2", "2"), (" ;", "")]),
            row("return 3", &[("return 3", "3")]),
            row("return 4", &[("return 4", "4"), ("; ", "")]),
            row("return", &[("\n    return", ""), (";", "")]),
            row("return 5", &[("return 5", "5"), (";", "")]),
            row(
                "return if x { 1 } else { 2 } + 1",
                &[
                    ("return if x { 1 } else { 2 } + 1", "(if x { 1 } else { 2 } + 1)"),
                    (";", "")
                ]
            ),
        ]
    );
}

/// The pinned `needless_return` reads the body of a closure as it reads a function body, also the tail of a closure in
/// a call (yasna `read_sequence(|reader| { ..; return Ok(..); })`, 34 missed findings in corpus run 99). A `return`
/// before the tail keeps its place. A bare `return` as the whole body becomes `{}` (probe returns100).
#[test]
fn closure_returns() {
    let source = "fn f(r: R) -> u8 {\n    r.read(|x| {\n        if x > 9 {\n            return Err(());\n        }\n        return Ok(x);\n    });\n    let g = |y: u8| return y + 1;\n    let h = || return;\n    0\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let rows: Vec<_> = check(tree.root(), Group::Statements, |rule| rule == "clippy::needless_return")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let edits: Vec<_> = hit.finding.edits().into_iter().map(|(_, _, edit)| edit).collect();
            edits.join("|")
        })
        .collect();
    assert_eq!(rows, ["Ok(x)|", "y + 1", "{}"]);
}

/// The pinned `io_other_error` from Rust 1.74 replaces `io::Error::new(io::ErrorKind::Other, e)` with
/// `io::Error::other(e)` when the paths name `std::io`, written in full or through the `use` items of the module (git2
/// and wasip2 in corpus run 99). A local `Error` type in a module without the import, another kind and a minimum
/// version below 1.74 give no finding. The driver results are in probe io101.
#[test]
fn io_other_errors() {
    let source = "use std::io;\nuse std::io::{Error, ErrorKind};\nfn f() {\n    let _ = io::Error::new(io::ErrorKind::Other, \"bad\");\n    let _ = Error::new(ErrorKind::Other, e);\n    let _ = std::io::Error::new(std::io::ErrorKind::NotFound, \"x\");\n}\nmod m {\n    struct Error;\n    fn g() {\n        let _ = Error::new(ErrorKind::Other, 1);\n    }\n}\n";
    let fixed = |minor| {
        let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
        let hits = check(tree.root(), Group::Standard(minor), |r| r == "clippy::io_other_error").expect("valid source");
        let (count, mut text) = (hits.len(), source.to_owned());
        for hit in hits.into_iter().rev() {
            for (range, _, edit) in hit.finding.edits().into_iter().rev() {
                text.replace_range(range, &edit);
            }
        }
        (count, text)
    };
    let expected = source
        .replacen("io::Error::new(io::ErrorKind::Other, ", "io::Error::other(", 1)
        .replacen("Error::new(ErrorKind::Other, e)", "Error::other(e)", 1);
    assert_eq!(fixed(u32::MAX), (2, expected));
    assert_eq!(fixed(73).0, 0);
}

/// A let chain needs Rust 2024 and Rust 1.88. The pinned `collapsible_if` keeps an inner `if let` below Rust 1.88.
/// Before, the native rule read the edition only (corpus run 69: scc, clap_builder and pyo3 state Rust 1.85).
#[test]
fn let_chain_version() {
    let source = "fn f(a: bool, b: Option<u8>) {\n    if a {\n        if let Some(x) = b {\n            g(x);\n        }\n    }\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2024);
    let count = |minor| {
        check(tree.root(), Group::Booleans(minor), |rule| {
            rule == "clippy::collapsible_if"
        })
        .expect("valid source")
        .len()
    };
    assert_eq!((count(87), count(88), count(u32::MAX)), (0, 1, 1));
}

/// The pinned `needless_lifetimes` keeps a lifetime that elision cannot replace: a lifetime of the enclosing `impl`
/// in the signature, and a lifetime of the function inside `impl Trait`, in a `where` clause or in the body.
/// Before, the native rule reported such lifetimes (corpus run 69: aws-smithy-xml, arrow-buffer). The control keeps
/// its finding.
#[test]
fn kept_lifetimes() {
    let source = "impl<'inp> D<'inp> {\n    fn a<'a>(&'a mut self) -> Option<E<'inp>> { None }\n}\nfn b<'a>(x: impl Iterator<Item = &'a u8>) {}\nfn c<'a>(x: &'a u8) where u8: 'a {}\nfn d<'a>(x: &'a u8) { let _: &'a u8 = x; }\nfn e<'a>(x: &'a u8) -> u8 { *x }\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let selected = |rule: &str| {
        matches!(
            rule,
            "clippy::needless_lifetimes" | "clippy::elidable_lifetime_names" | "clippy::extra_unused_lifetimes"
        )
    };
    let rows: Vec<_> = check(tree.root(), Group::Lifetimes, selected)
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let line = source
                .get(..hit.finding.range.start)
                .unwrap_or_default()
                .matches('\n')
                .count()
                + 1;
            (hit.finding.rule, line)
        })
        .collect();
    assert_eq!(rows, [("clippy::needless_lifetimes", 7)]);
}

/// The pinned `needless_borrowed_reference` reads a tuple, tuple-struct, struct or slice pattern behind `&` whose
/// elements are `ref` bindings or `_`. It skips an or-pattern and an element bound by value. Before, the native rule
/// read only `&ref x` (corpus run 69: cpp_demangle, 70 findings).
#[test]
fn borrowed_reference_patterns() {
    let source = "fn f(x: &Option<u8>, y: &(u8, u8), z: &S, w: &[u8]) {\n    match x { &Some(ref a) => {}, &None => {} }\n    let &(ref a, _) = y;\n    let &S { ref b, c: ref d, .. } = z;\n    let &[ref e, .., ref f] = w;\n    if let &Some(ref g) | &Some(ref g) = x {}\n    let &(ref h, i) = y;\n    let &ref j = x;\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let text = |range: std::ops::Range<usize>| source.get(range).unwrap_or_default();
    let rows: Vec<_> = check(tree.root(), Group::Branches, |rule| {
        rule == "clippy::needless_borrowed_reference"
    })
    .expect("valid source")
    .into_iter()
    .map(|hit| {
        let (at, message) = (text(hit.finding.range.clone()), hit.finding.message.to_string());
        let edits: Vec<_> = hit.finding.edits().into_iter().map(|(r, _, _)| text(r)).collect();
        (at, message, edits.join("|"))
    })
    .collect();
    let tuple = "dereferencing a tuple pattern where every element takes a reference";
    let row = |at, message: &str, edits: &str| (at, message.to_owned(), edits.to_owned());
    assert_eq!(
        rows,
        [
            row("&Some(ref a)", tuple, "ref |&"),
            row("&(ref a, _)", tuple, "ref |&"),
            row(
                "&S { ref b, c: ref d, .. }",
                "dereferencing a struct pattern where every field's pattern takes a reference",
                "ref |ref |&"
            ),
            row(
                "&[ref e, .., ref f]",
                "dereferencing a slice pattern where every element takes a reference",
                "ref |ref |&"
            ),
            row(
                "&ref j",
                "this pattern takes a reference on something that is being dereferenced",
                "&ref "
            ),
        ]
    );
}

/// A code span can hold line breaks. pulldown-cmark gives no soft break inside it, so the pinned
/// `doc_lazy_continuation` does not read those lines. An unmatched backtick is text and opens no code span (ignore).
/// The controls keep their findings.
/// Before, the native rule reported each line of the code span (corpus run 71: opentelemetry-semantic-conventions).
#[test]
fn code_span_lines() {
    let source = "//! - `[\n//!  \"a\",\n//! ]` text\n//! lazy\n//!\n//! - `unclosed\n//! lazy\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let lines: Vec<_> = check(tree.root(), Group::Docs(None), |rule| {
        rule == "clippy::doc_lazy_continuation"
    })
    .expect("valid source")
    .into_iter()
    .map(|hit| {
        source
            .get(..hit.finding.range.start)
            .unwrap_or_default()
            .matches('\n')
            .count()
            + 1
    })
    .collect();
    assert_eq!(lines, [4, 7]);
}

// The rule, the line and the text of each finding of the selected rules.
fn found(source: &str, group: Group<'_>, rules: &[&str]) -> Vec<(String, usize, String)> {
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    check(tree.root(), group, |rule| rules.contains(&rule))
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let range = hit.finding.range.clone();
            let line = source.get(..range.start).unwrap_or_default().matches('\n').count() + 1;
            let rule = hit.finding.rule.trim_start_matches("clippy::").to_owned();
            (rule, line, source.get(range).unwrap_or_default().to_owned())
        })
        .collect()
}

/// rustdoc removes the smallest indentation of the doc lines, so after `//!text` the line `//!    use a::B;` is code.
/// An HTML block, a link destination with parentheses or on the next line, and an emphasis run that splits
/// `1_+` and `self._x` hold no word for the pinned `doc_markdown`. The control `foo_bar` keeps its finding.
/// Before, the native rule reported them (corpus run 74: colored, lexical, criterion, heapless, lexical-util).
#[test]
fn documentation_word_forms() {
    let source = "//!Coloring text.\n//!\n//!    use colored::Colorize;\n//!\n//! <div class=\"warning\">\n//! .info_warning::before {}\n//! </div>\n//!\n//! See [x](http://e.org/A_(b)#Case_resampling) and 1_+ and self._x.\n//! Based on [the page](\n//!   https://web.archive.org/web/1/https://example.com/a_b\n//! ).\n//!\n//! Control: foo_bar.\n";
    let rows = found(source, Group::Docs(None), &["clippy::doc_markdown"]);
    assert_eq!(rows, [("doc_markdown".to_owned(), 14, "foo_bar".to_owned())]);
}

/// A list item interrupts a paragraph only with text and, when ordered, with the number 1, so `2016.` continues the
/// paragraph (secp256k1, h2). An HTML comment in a list item is no text (libc). The driver skips the docs of a
/// `#[doc(hidden)]` item (mockall, heapless) and docs with a macro value other than `include_str!` (pyo3).
/// The control keeps its lazy line.
#[test]
fn documentation_lists() {
    let source = "/// Text before\n/// 2016. It should\n/// go on.\n///\n/// 1. item\n///\n///    <!-- a comment\n///         more -->\n///\n/// * The `#[x]` and\n/// lazy line.\npub fn f() {}\n/// - item\n/// lazy.\n#[doc(hidden)]\npub fn g() {}\n/// - item\n/// lazy.\n#[doc = concat!(\"x\")]\npub fn h() {}\n";
    let rules = ["clippy::doc_lazy_continuation", "clippy::doc_overindented_list_items"];
    let rows = found(source, Group::Docs(None), &rules);
    assert_eq!(rows, [("doc_lazy_continuation".to_owned(), 11, String::new())]);
}

/// The pinned `missing_safety_doc` reads each exported unsafe function, also without docs, and each `unsafe trait`.
/// It accepts `# SAFETY` and omits an item inside a `#[doc(hidden)]` item. Before, the native rule read only
/// documented functions (corpus run 74: aligned-vec, bytes) and reported hidden modules (pyo3, windows-core).
/// The span of a trait reaches its bounds, and the span of a function its `where` clause (driver probe docs75).
#[test]
fn safety_sections() {
    let source = "pub unsafe fn a() {}\n/// Docs.\n///\n/// # SAFETY\n///\n/// Wait.\npub unsafe fn b() {}\n/// Docs.\npub unsafe trait C {}\n#[doc(hidden)]\npub mod m {\n    pub unsafe fn d() {}\n}\npub unsafe trait E: Sized {}\npub unsafe fn w<T>(x: T) where T: Copy {}\n";
    let rows = found(source, Group::Docs(None), &["clippy::missing_safety_doc"]);
    let row = |line, text: &str| ("missing_safety_doc".to_owned(), line, text.to_owned());
    assert_eq!(
        rows,
        [
            row(1, "pub unsafe fn a()"),
            row(9, "pub unsafe trait C"),
            row(14, "pub unsafe trait E: Sized"),
            row(15, "pub unsafe fn w<T>(x: T) where T: Copy")
        ]
    );
}

/// The pinned `decimal_bitwise_operands` reads both operands of `&`, `|`, `^` and their assignments, through
/// parentheses, prefix operators and casts. It skips a single digit, a power of two and one less than one.
/// The span is the literal without its parentheses (driver probe ops75).
/// Before, the native rule read the right operand only and reported `63` (corpus run 74: zune-jpeg, 14 findings).
#[test]
fn decimal_operands() {
    let source = "fn f(x: u32) {\n    let _ = x & 63;\n    let _ = x & 224;\n    let _ = 224 | x;\n    let _ = x ^ (100);\n    let _ = x & (12 as u32);\n    let mut y = x;\n    y &= 255;\n    y |= 1000;\n    let _ = x & 0xe0;\n    let _ = x & 9;\n}\n";
    let rows = found(
        source,
        Group::Operators(u32::MAX),
        &["clippy::decimal_bitwise_operands"],
    );
    let lines: Vec<_> = rows.iter().map(|(_, line, text)| (*line, text.as_str())).collect();
    assert_eq!(lines, [(3, "224"), (4, "224"), (5, "100"), (6, "12"), (9, "1000")]);
}

/// The pinned `wildcard_in_or_patterns` reads the or-pattern of each arm. `S(a, _)` holds `_` as a field.
/// Before, the native rule reported it (corpus run 74: fraction, 11 findings) and read single-arm matches only.
/// `Kind` can be a `#[non_exhaustive]` type of another crate, which the driver skips.
#[test]
fn wildcard_alternatives() {
    let source = "fn f(x: S, k: Kind) {\n    match x {\n        S(a, _) => {}\n        S(_, 1) | _ => {}\n    }\n    match k {\n        Kind::A | _ => {}\n    }\n}\nstruct S(u8, u8);\n";
    let rows = found(source, Group::Patterns(u32::MAX), &["clippy::wildcard_in_or_patterns"]);
    assert_eq!(
        rows,
        [("wildcard_in_or_patterns".to_owned(), 4, "S(_, 1) | _".to_owned())]
    );
}

/// Two spaces give a hard break only between two lines of text. At the end of a paragraph or before a blank line
/// the driver gives none (jsonptr, arrow-array). The control keeps its finding.
#[test]
fn hard_breaks() {
    let source = "/// Ends here.  \n///\n/// Breaks here.  \n/// Next line.\n/// Last.  \npub fn f() {}\n";
    let rows = found(
        source,
        Group::Docs(None),
        &["clippy::doc_comment_double_space_linebreaks"],
    );
    assert_eq!(
        rows,
        [("doc_comment_double_space_linebreaks".to_owned(), 3, "  ".to_owned())]
    );
}

/// rustdoc renders a lazy line in its list item also when the docs mix `///` with a `doc` attribute. The pinned driver
/// gives no finding there: `source_span_for_markdown_range` maps no empty range in such docs (driver probe docs75).
/// The native rule keeps the finding and its edit, as documented in the differences from Clippy.
#[test]
fn unmapped_lazy_lines() {
    let source = "/// - item\n/// lazy.\n#[doc = \"raw\"]\npub fn mixed() {}\n";
    let rows = found(source, Group::Docs(None), &["clippy::doc_lazy_continuation"]);
    assert_eq!(rows, [("doc_lazy_continuation".to_owned(), 2, String::new())]);
}

/// rustdoc reads a block doc comment as the pinned `beautify_doc_string` gives it: without its first line, and without
/// a column of `*` that starts each line with text. `/***` is no doc comment. A line without `>` continues a quote
/// lazily, and the pinned rule inserts the marker. Before, the native docs pass read only `///` and `//!` lines and no
/// quotes (corpus run 94: 85 findings in aho-corasick, memchr and regex-syntax; nohash-hasher, walkdir, zune-jpeg).
/// The driver results are in probe blockdocs95.
#[test]
fn block_doc_comments() {
    let source = "/*!\n* item one\nlazy crate line.\n  - nested\n     overindented text.\n\n> A quote that\ngoes on lazily.\n*/\n/**\n * - item\n * lazy star line.\n */\npub fn stars() {}\n/**\n * Star text\n - item\n lazy without a star\n */\npub fn broken_column() {}\n/***\n * - plain\n * lazy\n */\npub fn plain() {}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let rows: Vec<_> = check(tree.root(), Group::Docs(None), |rule| {
        matches!(
            rule,
            "clippy::doc_lazy_continuation" | "clippy::doc_overindented_list_items"
        )
    })
    .expect("valid source")
    .into_iter()
    .map(|hit| {
        let (message, range) = (hit.finding.message.to_string(), hit.finding.range.clone());
        let edits: Vec<_> = hit
            .finding
            .edits()
            .into_iter()
            .map(|(at, _, text)| (at, text))
            .collect();
        (message, range, edits)
    })
    .collect();
    let at = |text: &str| source.find(text).unwrap_or_default();
    let (lazy, over, quote, star, column) = (
        at("lazy crate"),
        at("     overindented"),
        at("goes on"),
        at("lazy star"),
        at("lazy without"),
    );
    let row = |message: &str, range: std::ops::Range<usize>, text: &str| {
        (message.to_owned(), range.clone(), vec![(range, text.to_owned())])
    };
    let list = "doc list item without indentation";
    assert_eq!(
        rows,
        [
            row(list, lazy..lazy, "  "),
            row("doc list item overindented", over..over + 5, "    "),
            row("doc quote line without `>` marker", quote..quote, "> "),
            row(list, star..star, "  "),
            row(list, column..column, "  "),
        ]
    );
}

/// The pinned `uninlined_format_args` (pedantic, ron and zune-jpeg in corpus run 94) moves each argument that is a plain
/// identifier or `self` into its placeholder, and removes the argument with the comma and the name before it. A number
/// repeats the name at each use, and a name that the string holds already does not stop the rule. An argument with a
/// field stops it while mixed forms are allowed. The driver gives no finding in `assert!` and in `unimplemented!`,
/// which pass the string through a second formatting call (probe format95, colored in corpus run 96), but it reports
/// `assert_eq!` (probe format95, run 97). A minimum version below 1.58 gives no finding.
#[test]
fn uninlined_arguments() {
    let piece = |text: &str| ["{", text].concat();
    let source = "fn f(w: &mut W, a: u8, b: &str, s: S) {\n    let _ = write!(w, \"{} and DEBUG\", a, b);\n    println!(\"ZERO ZERO\", a);\n    println!(\"{} {}\", a, s.x);\n    println!(\"{a} {}\", b);\n    let _ = format!(\"{x}\", x = a);\n    assert!(a > 0, \"{}\", a);\n    unimplemented!(\"{}\", a);\n    assert_eq!(a, 1, \"{}\", a);\n}\nimpl S {\n    fn g(&self) -> String {\n        format!(\"{}\", self)\n    }\n}\n"
        .replace("DEBUG", &piece(":?}"))
        .replace("ZERO", &piece("0}"));
    let fixed = |minor| {
        let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
        let group = Group::Format {
            minor,
            mixed: true,
            macros: &[],
        };
        let hits = check(tree.root(), group, |r| r == "clippy::uninlined_format_args").expect("valid source");
        let (mut text, mut lines) = (source.clone(), Vec::new());
        for hit in hits.into_iter().rev() {
            lines.insert(
                0,
                source
                    .get(..hit.finding.range.start)
                    .unwrap_or_default()
                    .matches('\n')
                    .count()
                    + 1,
            );
            for (range, _, edit) in hit.finding.edits().into_iter().rev() {
                text.replace_range(range, &edit);
            }
        }
        (lines, text)
    };
    let expected = "fn f(w: &mut W, a: u8, b: &str, s: S) {\n    let _ = write!(w, \"{a} and BDEBUG\");\n    println!(\"{a} {a}\");\n    println!(\"{} {}\", a, s.x);\n    println!(\"{a} {b}\");\n    let _ = format!(\"{a}\");\n    assert!(a > 0, \"{}\", a);\n    unimplemented!(\"{}\", a);\n    assert_eq!(a, 1, \"{a}\");\n}\nimpl S {\n    fn g(&self) -> String {\n        format!(\"{self}\")\n    }\n}\n"
        .replace("BDEBUG", &piece("b:?}"));
    assert_eq!(fixed(u32::MAX), (vec![2, 3, 5, 6, 9, 13], expected));
    assert_eq!(fixed(57).0, Vec::<usize>::new());
}

/// A `\u{..}` escape has braces that belong to no placeholder. The pinned driver reports each of these calls, and its
/// edit replaces the white space of an implicit placeholder. A reader of the raw bytes skips every such string.
#[test]
fn escaped_format_strings() {
    let source = r#"fn f(x: u8) {
    let _ = format!("\u{e9} {}", x);
    let _ = format!("\u{e9} { }", x);
    let _ = format!("\u{e9}");
    let _ = format!("\u{e9} {}", &x);
}
"#;
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2024);
    let group = Group::Format {
        minor: u32::MAX,
        mixed: true,
        macros: &[],
    };
    let found: Vec<_> = check(tree.root(), group, |_| true)
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let (rule, mut text) = (hit.finding.rule, source.to_owned());
            let line = source
                .get(..hit.finding.range.start)
                .expect("site")
                .matches('\n')
                .count();
            for (range, _, edit) in hit.finding.edits().into_iter().rev() {
                text.replace_range(range, &edit);
            }
            (rule, text.lines().nth(line).expect("line").trim().to_owned())
        })
        .collect();
    let row = |rule, text: &str| (rule, text.to_owned());
    assert_eq!(
        found,
        [
            row("clippy::uninlined_format_args", r#"let _ = format!("\u{e9} {x}");"#),
            row("clippy::uninlined_format_args", r#"let _ = format!("\u{e9} {x}");"#),
            row("clippy::useless_format", r#"let _ = "\u{e9}".to_string();"#),
            row(
                "clippy::useless_borrows_in_formatting",
                r#"let _ = format!("\u{e9} {}", x);"#
            ),
        ]
    );
}

/// The pinned driver treats a call of a macro that `#[clippy::format_args]` marks as a call of `format_args!`: a local
/// macro, and a macro of a dependency, written with its path, bound by a `use` item (also renamed or by a glob) or by a
/// `#[macro_use] extern crate`. The host supplies the dependency macros that `format_macros` reads. The message names
/// the macro itself. The format string is the one literal whose arguments match its placeholders, so an `ensure!`
/// condition goes first. Before, a `log` call gave no finding (24 in cbindgen, corpus run 94).
#[test]
fn marked_format_macros() {
    let dependency = "#[macro_export]\n#[clippy::format_args]\nmacro_rules! info {\n    ($($t:tt)*) => {};\n}\n#[clippy::format_args]\nmacro_rules! hidden {\n    () => {};\n}\n#[macro_export]\nmacro_rules! plain {\n    () => {};\n}\n";
    assert_eq!(format_macros(dependency.as_bytes()), ["info"]);
    assert_eq!(format_macros(b"macro_rules! info { () => {} }"), Vec::<String>::new());
    let source = "#[macro_use]\nextern crate anyhow;\nuse log::{info, warn as w};\nuse other::*;\n#[clippy::format_args]\nmacro_rules! say {\n    ($($t:tt)*) => {};\n}\nfn f(a: u8, b: &str) -> Result<(), E> {\n    info!(\"{} {}\", &a, b);\n    w!(\"{}\", &a);\n    log::error!(\"{}\", &a);\n    say!(\"{}\", &a);\n    debug!(\"{}\", &a);\n    tracing::info!(\"{}\", &a);\n    ensure!(b == \"x\", \"{}\", &a);\n    trace!(\"{}\", &a);\n    Ok(())\n}\n";
    let macros = [
        "log::info",
        "log::warn",
        "log::error",
        "log::debug",
        "anyhow::ensure",
        "other::trace",
    ];
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let group = Group::Format {
        minor: u32::MAX,
        mixed: true,
        macros: &macros,
    };
    let rows: Vec<_> = check(tree.root(), group, |r| r == "clippy::useless_borrows_in_formatting")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let line = source
                .get(..hit.finding.range.start)
                .unwrap_or_default()
                .matches('\n')
                .count()
                + 1;
            (line, hit.finding.message.to_string())
        })
        .collect();
    let row = |line, name: &str| (line, format!("redundant reference in `{name}!` argument"));
    assert_eq!(
        rows,
        [
            row(10, "info"),
            row(11, "warn"),
            row(12, "error"),
            row(13, "say"),
            row(16, "ensure"),
            row(17, "trace"),
        ]
    );
}

/// The pinned `redundant_closure` replaces `|| vec![]` with `std::vec::Vec::new`, and a closure that passes its
/// parameter to `Some` or to a local tuple constructor with the constructor (git2 and ignore in corpus run 94). The
/// syntax cannot prove the conditions of the driver for a reference field, a function or an adapter with a
/// higher-ranked closure input, so these stay silent. In an item with a type parameter, `Some` and a generic
/// constructor stay silent, but a constructor without parameters keeps its finding (git2 in run 96, probe closures95).
#[test]
fn constructor_closures() {
    let source = "pub struct Wrap(u32);\npub struct Borrowing(&'static str);\npub enum Kind {\n    Num(u32),\n}\nfn f(x: Option<&'static str>, r: Result<u32, ()>, o: Option<u8>) {\n    let _ = x.map(|s| Some(s));\n    let _ = r.map(|v| Wrap(v));\n    let _ = r.map(|v| Kind::Num(v));\n    let _ = x.map(|s| Borrowing(s));\n    let _ = o.map_or_else(|| vec![], |v| vec![v]);\n    let _ = x.filter(|s| keep(s));\n}\nfn g<T>(x: Option<T>) -> Option<Option<T>> {\n    x.map(|v| Some(v))\n}\npub struct Generic<T>(T);\nfn h<S: Into<u32>>(r: Result<u32, ()>, x: Option<S>) {\n    let _ = r.map(|v| Wrap(v));\n    let _ = x.map(|v| Generic(v));\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let rows: Vec<_> = check(tree.root(), Group::Expressions, |r| r == "clippy::redundant_closure")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let text = source.get(hit.finding.range.clone()).unwrap_or_default().to_owned();
            let edits: Vec<_> = hit.finding.edits().into_iter().map(|(_, _, edit)| edit).collect();
            (text, edits.join(""))
        })
        .collect();
    let row = |text: &str, edit: &str| (text.to_owned(), edit.to_owned());
    assert_eq!(
        rows,
        [
            row("|s| Some(s)", "Some"),
            row("|v| Wrap(v)", "Wrap"),
            row("|v| Kind::Num(v)", "Kind::Num"),
            row("|| vec![]", "std::vec::Vec::new"),
            row("|v| Wrap(v)", "Wrap"),
        ]
    );
}

/// The pinned `needless_lifetimes` counts each input lifetime, also the hidden one of `&mut` and `'_`. A lifetime that
/// occurs once can go when it is the only input lifetime or the output does not use it, so `'b` goes alone and a type
/// parameter stays. The declaration of a named type decides whether the type hides a lifetime, as `Stream` does.
/// Before, the native rule counted only named lifetimes (corpus run 74: toml_parser, zlib-rs, 12 wrong findings) and
/// skipped functions with a type parameter or with a second lifetime (249 missed findings).
#[test]
fn elided_lifetimes() {
    let source = "fn a<'a, 'b>(x: &'a str, y: &'b str) -> &'a str { x }\nfn b<'a>(read: &mut &'a str) -> &'a str { read }\nfn c<'a>(s: &'a mut Stream) -> &'a mut u8 { todo() }\nfn d<'a, T>(x: &'a T) -> &'a T { x }\nfn e<'a>(x: &'a Any<'_>) -> &'a [u8] { x.0 }\nfn f<'a>(x: &'a u8, y: u32) -> &'a u8 { x }\nfn g<'a>(s: &'a mut Plain) -> &'a mut u8 { &mut s.0 }\nstruct Stream<'s>(&'s u8);\nstruct Plain(u8);\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let selected = |rule: &str| matches!(rule, "clippy::needless_lifetimes" | "clippy::elidable_lifetime_names");
    let rows: Vec<_> = check(tree.root(), Group::Lifetimes, selected)
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let line = source
                .get(..hit.finding.range.start)
                .unwrap_or_default()
                .matches('\n')
                .count()
                + 1;
            // `edits` consumes the finding, so read the message first.
            let message = hit.finding.message.to_string();
            let mut edits: Vec<_> = hit
                .finding
                .edits()
                .into_iter()
                .map(|(r, _, _)| source.get(r).unwrap_or_default())
                .collect();
            edits.sort_unstable();
            (message, line, edits.join("|"))
        })
        .collect();
    let row = |name: &str, line, edits: &str| {
        (
            format!("the following explicit lifetimes could be elided: {name}"),
            line,
            edits.to_owned(),
        )
    };
    assert_eq!(
        rows,
        [
            row("'b", 1, "'b |, 'b"),
            row("'a", 4, "'a |'a |'a, "),
            row("'a", 6, "'a |'a |<'a>"),
            row("'a", 7, "'a |'a |<'a>")
        ]
    );
}

/// The pinned `borrow_deref_ref` reads a shared reference only. For `x: &mut T`, `&*x` is a shared reborrow that the
/// code needs. Before, the native rule reported it (corpus run 76: num-bigint-dig, matrixmultiply, 11 findings).
#[test]
fn shared_reborrows() {
    let source = "fn f(a: &u8, b: &mut u8, c: &'static u8) {\n    g(&*a);\n    g(&*b);\n    g(&*c);\n}\n";
    let rows = found(source, Group::Spans, &["clippy::borrow_deref_ref"]);
    let row = |line, text: &str| ("borrow_deref_ref".to_owned(), line, text.to_owned());
    assert_eq!(rows, [row(2, "&*a"), row(4, "&*c")]);
}

/// The pinned `report_elidable_impl_lifetimes` removes an impl lifetime that the impl uses once, in its header and
/// outside a bound. `'b` of the second impl also stands in a method, and `'a` of the last one in a bound. An impl
/// lifetime without a use is unused. Before, the native rule read no impl (corpus run 78: num-bigint-dig, fiat-crypto).
#[test]
fn impl_lifetimes() {
    let source = "impl<'a> Not for &'a B {}\nimpl<'a, 'b> BitAnd<&'b B> for &'a B { fn f(self, o: &'b B) {} }\nimpl<'a> W<'a> {}\nimpl<'a> T for C {}\nimpl<'a, X: 'a> T for &'a X {}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let selected = |rule: &str| {
        matches!(
            rule,
            "clippy::needless_lifetimes" | "clippy::elidable_lifetime_names" | "clippy::extra_unused_lifetimes"
        )
    };
    let rows: Vec<_> = check(tree.root(), Group::Lifetimes, selected)
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let line = source
                .get(..hit.finding.range.start)
                .unwrap_or_default()
                .matches('\n')
                .count()
                + 1;
            let rule = hit.finding.rule;
            let mut edits: Vec<_> = hit
                .finding
                .edits()
                .into_iter()
                .map(|(r, _, text)| format!("{}>{text}", source.get(r).unwrap_or_default()))
                .collect();
            edits.sort_unstable();
            (rule, line, edits.join("|"))
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("clippy::needless_lifetimes", 1, "'a >|<'a>>".to_owned()),
            ("clippy::needless_lifetimes", 2, "'a >|'a, >".to_owned()),
            ("clippy::elidable_lifetime_names", 3, "'a>'_|<'a>>".to_owned()),
            ("clippy::extra_unused_lifetimes", 4, String::new()),
        ]
    );
}

/// The edit removes an elidable lifetime with the comma before it, and keeps the bound of the parameter before it.
/// The pinned driver measures that parameter without its bound, so its edit also removes `: 'a` (corpus run 79: ron).
/// The native edit is documented as a difference from Clippy.
#[test]
fn bounded_parameter_edit() {
    let source = "impl<'a, 'b: 'a, 'c> D<'b> for &'c mut E<'a, 'b> {}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let edits: Vec<_> = check(tree.root(), Group::Lifetimes, |rule| {
        rule == "clippy::needless_lifetimes"
    })
    .expect("valid source")
    .into_iter()
    .flat_map(|hit| hit.finding.edits())
    .map(|(r, _, _)| source.get(r).unwrap_or_default())
    .collect();
    assert_eq!(edits, [", 'c", "'c "]);
}

/// Each assertion keeps one form that the pinned driver reports and drops a form that it accepts (corpus run 82).
/// Before, the native rules reported these accepted forms:
/// - a parameter that a `let` shadows (strsim) and a `&'a mut` parameter (toml);
/// - the result of a call as a checked option (axum-macros) and an inherent `next` with an argument (petgraph);
/// - `mod union;` (arrow-data) and a result type that is already `#[must_use]` (fluent-uri, ron);
/// - a `String` push (pest) and a borrow that only a coercion accepts, which `map` cannot do (sqlx-sqlite);
/// - a rebuilt tuple of bindings (hashbrown) and the full slice of an array reference (constant_time_eq);
/// - a saturating subtraction of a field or of calls (roxmltree, sqlx-sqlite);
/// - `if let` blocks that name different values with the same text (yasna), and a match arm guard (heapless);
/// - a parameter in a format string (arrow-ipc) and an index of a local with the name of the function (base64);
/// - a parameter inside an argument of an impl type (arrow-ipc) and a tuple loop binding for `find` (scc);
/// - a field of `Box` or of an external type, or an element of a field, after `default()` (miniz_oxide, aws-runtime,
///   poly1305), and a clone into a type without its own `clone_from` (arrow-schema);
/// - `_x` before `x` in the parameters (siphasher);
/// - a prefix strip of a target that the block assigns (chrono) and a vector that a later `pop` uses as a stack
///   (serde_yaml);
/// - `len() == 0` on `self` of a type without `is_empty` and on a generic parameter (arrayvec, arrow-ord);
/// - a `default` method with an attribute (fxhash) and an impl of a local trait named `Ord` (typenum);
/// - a tuple `let` or a comment before the returned binding (hashbrown, servo_arc) and a `__name` binding (pyo3);
/// - a footnote form in a code span (regex-syntax) and a legacy constant below Rust 1.43 (sharded-slab).
///
/// The driver reports a legacy constant in parentheses with the span of the parentheses (futures-intrusive), and a
/// `len` method without its docs and attributes (aho-corasick).
#[test]
fn accepted_forms() {
    let hits = |group: Group<'_>, rule: &'static str, source: &str| -> Vec<String> {
        let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
        check(tree.root(), group, |r| r == rule)
            .expect("valid source")
            .into_iter()
            .map(|hit| source.get(hit.finding.range).unwrap_or_default().to_owned())
            .collect()
    };
    let shadowed = "struct A;\nfn g(a: &A) {}\nfn f(a: &A, b: &A) {\n    let a = A;\n    g(&a);\n    g(&b);\n}\n";
    assert_eq!(hits(Group::Spans, "clippy::needless_borrow", shadowed), ["&b"]);
    let named = "fn g<'a>(a: &'a mut A) {}\nfn h(a: &A) {}\nfn f(mut a: A) {\n    g(&mut a);\n    h(&mut a);\n}\n";
    assert_eq!(hits(Group::Spans, "clippy::unnecessary_mut_passed", named), ["&mut a"]);
    let call = "fn f(x: Option<u8>, s: S) {\n    if x.is_some() {\n        x.unwrap();\n    }\n    if s.get().is_some() {\n        s.get().unwrap();\n    }\n}\n";
    assert_eq!(hits(Group::Options, "clippy::unnecessary_unwrap", call), ["x.unwrap()"]);
    let layout = Group::Layout {
        frames: &[],
        array: 512_000,
        stack: 512_000,
        by_value: 256,
        variant: 200,
    };
    let union = "mod union;\nuse union::f;\nunion U {\n    a: u8,\n}\n";
    assert_eq!(
        hits(layout, "clippy::default_union_representation", union),
        ["union U {\n    a: u8,\n}"]
    );
    // `Iterator::next` needs a stated iterator and an irrefutable pattern. `Q` can have an inherent `next`.
    let next = "fn f(mut it: impl Iterator<Item = u8>, mut d: D, mut q: Q) {\n    while let Some(x) = it.next() {\n        g(x);\n    }\n    while let Some(x) = d.next(0) {\n        g(x);\n    }\n    while let Some(x) = q.next() {\n        g(x);\n    }\n    while let Some(Ok(x)) = it.next() {\n        g(x);\n    }\n}\n";
    assert_eq!(
        hits(Group::Loops, "clippy::while_let_on_iterator", next),
        ["while let Some(x) = it.next()"]
    );
    let marked = "#[must_use]\npub struct M;\nimpl M {\n    pub fn new() -> Self {\n        M\n    }\n}\npub fn r() -> SpannedResult<u8> {\n    Ok(1)\n}\npub fn n() -> u8 {\n    1\n}\n";
    assert_eq!(hits(Group::Signatures, "clippy::must_use_candidate", marked), ["n"]);
    let push = "fn f(mut s: String) {\n    let mut v = Vec::new();\n    for _ in 0..3 {\n        v.push(1);\n    }\n    for _ in 0..3 {\n        s.push(' ');\n    }\n}\n";
    assert_eq!(hits(Group::Loops, "clippy::same_item_push", push), ["v"]);
    let map = "fn f(x: Option<A>) -> Option<&B> {\n    match x {\n        Some(v) => Some(&v.b),\n        None => None,\n    }\n}\nfn g(x: Option<u8>) -> Option<u8> {\n    match x {\n        Some(v) => Some(v + 1),\n        None => None,\n    }\n}\n";
    assert_eq!(hits(Group::Patterns(u32::MAX), "clippy::manual_map", map).len(), 1);
    let slicing =
        "fn f(a: &[u8; 4], b: &[u8], c: &mut [u8]) {\n    g(&a[..]);\n    g(&b[..]);\n    g(&mut c[..]);\n}\n";
    assert_eq!(hits(Group::Spans, "clippy::redundant_slicing", slicing), ["&b[..]"]);
    let same = "fn f(t: u8, o: Option<u8>) -> u8 {\n    let a = if let Some(t) = o { t } else { t };\n    if o.is_some() { t } else { t }\n}\n";
    assert_eq!(
        hits(Group::Booleans(u32::MAX), "clippy::if_same_then_else", same),
        ["{ t }"]
    );
    let saturating = "fn f(mut n: u32, s: &mut S, a: &[u8], b: &[u8]) -> usize {\n    if n > 0 {\n        n -= 1;\n    }\n    if s.n > 0 {\n        s.n -= 1;\n    }\n    if a.len() > b.len() { a.len() - b.len() } else { 0 }\n}\n";
    assert_eq!(
        hits(Group::Numbers, "clippy::implicit_saturating_sub", saturating),
        ["if n > 0 {\n        n -= 1;\n    }"]
    );
    // The pinned `doc_suspicious_footnotes` reads a footnote with digits only.
    let footnote = "/// `[^1]` is code.\n/// See [^b] and [^2].\npub fn f() {}\n";
    assert_eq!(
        hits(Group::Docs(None), "clippy::doc_suspicious_footnotes", footnote),
        ["[^2]"]
    );
    let identity = "fn f(x: Option<&(u8, u8)>, y: Option<u8>) {\n    let _ = match x {\n        Some((a, b)) => Some((a, b)),\n        None => None,\n    };\n    let _ = match y {\n        Some(t) => Some(t),\n        None => None,\n    };\n}\n";
    assert_eq!(
        hits(Group::Patterns(u32::MAX), "clippy::needless_match", identity),
        ["match y {\n        Some(t) => Some(t),\n        None => None,\n    }"]
    );
    let recursion = "fn f(n: u8, s: &str) -> u8 {\n    if n == 0 {\n        let _ = format!(\"{s}\");\n        0\n    } else {\n        f(n - 1, s)\n    }\n}\nfn g(n: u8, s: &str) -> u8 {\n    if n == 0 { 0 } else { g(n - 1, s) }\n}\nfn h(t: &[u8]) -> [u8; 2] {\n    let mut h = [0; 2];\n    h[t[0] as usize] = 1;\n    h\n}\n";
    assert_eq!(
        hits(Group::Flow(&[]), "clippy::only_used_in_recursion", recursion),
        ["s"]
    );
    let len = "pub struct D;\nimpl D {\n    /// Count.\n    #[inline]\n    pub fn len(&self) -> usize {\n        0\n    }\n}\n";
    assert_eq!(
        hits(Group::Definitions(u32::MAX), "clippy::len_without_is_empty", len),
        ["pub fn len(&self) -> usize"]
    );
    let order = "struct F<A, B>(A, B);\nimpl<A, B> F<B, A> {}\nimpl<A> F<W<A>, u8> {}\n";
    assert_eq!(
        hits(Group::Lifetimes, "clippy::mismatching_type_param_order", order),
        ["B", "A"]
    );
    let reassign = "#[derive(Default)]\nstruct R {\n    a: u8,\n    v: [u8; 2],\n}\nfn f() {\n    let mut r = R::default();\n    r.a = 1;\n    let mut b = Box::<R>::default();\n    b.a = 2;\n    let mut e = E::default();\n    e.a = 3;\n    let mut i = R::default();\n    i.v[0] = 4;\n}\n";
    assert_eq!(
        hits(Group::Members, "clippy::field_reassign_with_default", reassign).len(),
        1
    );
    let clones = "fn f(mut s: String, mut d: D, t: &String, e: &D) {\n    s = t.clone();\n    d = e.clone();\n}\n";
    assert_eq!(
        hits(Group::Borrows, "clippy::assigning_clones", clones),
        ["s = t.clone()"]
    );
    let underscore = "fn f(x: u8, _x: u8) {}\nfn g(_y: u8, y: u8) {}\n";
    assert_eq!(
        hits(Group::Signatures, "clippy::duplicate_underscore_argument", underscore),
        ["x"]
    );
    let strip = "fn f(mut line: &str, s: &str) -> usize {\n    if line.starts_with(\"!\") {\n        line = &line[1..];\n    }\n    if s.starts_with(\"!\") {\n        let t = &s[1..];\n        return t.len();\n    }\n    line.len()\n}\n";
    assert_eq!(
        hits(Group::Standard(u32::MAX), "clippy::manual_strip", strip),
        ["&s[1..]"]
    );
    let stack = "fn f() -> Vec<u8> {\n    let mut s = Vec::new();\n    s.push(1);\n    while let Some(x) = s.pop() {\n        g(x);\n    }\n    let mut v = Vec::new();\n    v.push(1);\n    v\n}\n";
    assert_eq!(
        hits(Group::Storage, "clippy::vec_init_then_push", stack),
        ["let mut v = Vec::new();\n    v.push(1);"]
    );
    let empty = "struct I;\nimpl I {\n    fn len(&self) -> usize {\n        0\n    }\n    fn f(&self) -> bool {\n        self.len() == 0\n    }\n}\nfn g<T: L>(l: T, b: &[u8]) -> bool {\n    l.len() == 0 || b.len() == 0\n}\n";
    assert_eq!(
        hits(Group::Booleans(u32::MAX), "clippy::len_zero", empty),
        ["b.len() == 0"]
    );
    let derivable = "struct A {\n    x: u8,\n}\nimpl Default for A {\n    fn default() -> A {\n        A { x: 0 }\n    }\n}\nstruct B {\n    x: u8,\n}\nimpl Default for B {\n    #[inline]\n    fn default() -> B {\n        B { x: 0 }\n    }\n}\n";
    assert_eq!(
        hits(Group::Definitions(u32::MAX), "clippy::derivable_impls", derivable).len(),
        1
    );
    // A crate can declare its own trait `Ord` (typenum).
    let ord = "mod own {\n    pub trait Ord {\n        fn to_ordering();\n    }\n    #[derive(PartialEq, Eq, PartialOrd, Ord)]\n    struct G;\n    impl Ord for G {\n        fn to_ordering() {}\n    }\n}\n#[derive(PartialEq, Eq, PartialOrd)]\nstruct H;\nimpl Ord for H {\n    fn cmp(&self, o: &Self) -> Ordering {\n        Ordering::Equal\n    }\n}\n";
    assert_eq!(hits(Group::Traits, "clippy::derive_ord_xor_partial_ord", ord).len(), 1);
    let tail = "fn f() -> u8 {\n    let a = 1;\n    // Forward.\n    a\n}\nfn g() -> (u8, u8) {\n    let (a, b) = (1, 2);\n    (a, b)\n}\nfn h() -> u8 {\n    let c = 1;\n    c\n}\n";
    assert_eq!(hits(Group::Statements, "clippy::let_and_return", tail), ["c"]);
    let dunder = "fn f() -> u8 {\n    let __a = 1;\n    let _b = 2;\n    let c = __a + _b;\n    c\n}\n";
    assert_eq!(
        hits(Group::Statements, "clippy::used_underscore_binding", dunder),
        ["_b"]
    );
    let guard = "fn f(x: Option<u8>, b: bool) -> Option<u8> {\n    match x {\n        None => None,\n        Some(0) if b => None,\n        Some(v) => Some(v),\n    }\n}\n";
    assert_eq!(
        hits(Group::Booleans(u32::MAX), "clippy::if_same_then_else", guard),
        Vec::<String>::new()
    );
    let find = "fn f(v: &[u8]) -> Option<&u8> {\n    for x in v {\n        if *x == 1 {\n            return Some(x);\n        }\n    }\n    None\n}\nfn g(v: &[(u8, u8)]) -> Option<(&u8, &u8)> {\n    for (a, b) in v {\n        if *a == 1 {\n            return Some((a, b));\n        }\n    }\n    None\n}\nfn h(v: &[u8], c: bool) -> Option<&u8> {\n    if c {\n        for x in v {\n            if *x == 1 {\n                return Some(x);\n            }\n        }\n    }\n    None\n}\n";
    assert_eq!(hits(Group::Loops, "clippy::manual_find", find).len(), 1);
    let legacy = "fn f() -> usize {\n    (core::isize::MAX) as usize\n}\n";
    assert_eq!(
        hits(Group::Arithmetic(42), "clippy::legacy_numeric_constants", legacy),
        Vec::<String>::new()
    );
    assert_eq!(
        hits(Group::Arithmetic(43), "clippy::legacy_numeric_constants", legacy),
        ["(core::isize::MAX)"]
    );
    // Corpus run 102: each form below gave a wrong warning, and each control keeps its finding.
    // A string guard can compare `Ident` or `String` through `PartialEq<str>`, so it needs the binding type (thiserror).
    let guards = "fn f(x: Option<u8>, i: Option<Ident>) {\n    match x {\n        Some(v) if v == 3 => {}\n        _ => {}\n    }\n    match i {\n        Some(v) if v == \"as\" => {}\n        _ => {}\n    }\n}\n";
    assert_eq!(
        hits(Group::Patterns(u32::MAX), "clippy::redundant_guards", guards),
        ["v == 3"]
    );
    // Only a stated `&str` parameter is a coercion site. The `&Rhs` of `partial_cmp` needs the deref (http).
    let deref = "fn take(x: &str) {}\nfn f(s: &&str, t: &&str) -> bool {\n    take(*s);\n    \"a\".partial_cmp(*t).is_some()\n}\n";
    assert_eq!(hits(Group::Expressions, "clippy::explicit_auto_deref", deref), ["*s"]);
    // A `Deref` target can supply `iter` (arrow), and `&mut T` needs `iter_mut` (sdd).
    let iters = "pub struct A(Vec<u8>);\nimpl std::ops::Deref for A {\n    type Target = [u8];\n    fn deref(&self) -> &[u8] {\n        &self.0\n    }\n}\nimpl<'a> IntoIterator for &'a A {\n    type Item = &'a u8;\n    type IntoIter = std::slice::Iter<'a, u8>;\n    fn into_iter(self) -> Self::IntoIter {\n        self.0.iter()\n    }\n}\npub struct B(Vec<u8>);\nimpl B {\n    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, u8> {\n        self.0.iter_mut()\n    }\n}\nimpl<'a> IntoIterator for &'a mut B {\n    type Item = &'a mut u8;\n    type IntoIter = std::slice::IterMut<'a, u8>;\n    fn into_iter(self) -> Self::IntoIter {\n        self.iter_mut()\n    }\n}\nimpl<'a> IntoIterator for &'a B {\n    type Item = &'a u8;\n    type IntoIter = std::slice::Iter<'a, u8>;\n    fn into_iter(self) -> Self::IntoIter {\n        self.0.iter()\n    }\n}\n";
    let found = hits(Group::Iterators(u32::MAX), "clippy::into_iter_without_iter", iters);
    assert_eq!(found.len(), 1);
    assert!(found.iter().all(|h| h.starts_with("impl<'a> IntoIterator for &'a B {")));
    // A signed divisor also fails on `MIN / -1` (ndarray), and a call can change between the test and the division.
    let division = "fn f(a: u32, b: u32, c: isize, d: isize) {\n    if b != 0 {\n        let _ = a / b;\n    }\n    if d != 0 {\n        let _ = c / d;\n    }\n    if g() != 0 {\n        let _ = a / g();\n    }\n}\n";
    assert_eq!(
        hits(Group::Arithmetic(u32::MAX), "clippy::manual_checked_ops", division),
        ["b != 0"]
    );
    // A rebuilt reference needs a coercion: a borrowed scrutinee (aws-smithy-types) or a `&mut` reborrow (sqlx).
    // The driver gives no `manual_map` for a field of `self` in the value (signal-hook-registry).
    let rebuilt = "struct S {\n    a: Option<Vec<u8>>,\n    b: Vec<u8>,\n}\nimpl S {\n    fn f(&self) -> Option<&[u8]> {\n        match &self.a {\n            Some(v) => Some(v),\n            None => None,\n        }\n    }\n    fn g(m: &mut Vec<Option<u8>>) -> Option<&mut Option<u8>> {\n        match m.get_mut(0) {\n            Some(v) => Some(v),\n            None => None,\n        }\n    }\n    fn h(&mut self, o: Option<usize>) -> Option<usize> {\n        match o {\n            Some(i) => Some(self.b.len() + i),\n            None => None,\n        }\n    }\n    fn k(o: Option<usize>) -> Option<usize> {\n        match o {\n            Some(i) => Some(i + 1),\n            None => None,\n        }\n    }\n}\n";
    assert_eq!(
        hits(Group::Patterns(u32::MAX), "clippy::manual_map", rebuilt),
        ["match o {\n            Some(i) => Some(i + 1),\n            None => None,\n        }"]
    );
    assert_eq!(
        hits(Group::Patterns(u32::MAX), "clippy::needless_match", rebuilt),
        Vec::<String>::new()
    );
    // Clippy checks the words of a table only when a later paragraph ends in the same comment (bindgen, probe tables).
    let table = "/// | Decl | foo_bar |\n/// |------|---------|\n///\npub fn a() {}\n/// | Decl | foo_baz |\n/// |------|---------|\n///\n/// After the table.\npub fn b() {}\n";
    assert_eq!(hits(Group::Docs(None), "clippy::doc_markdown", table), ["foo_baz"]);
    // `needless_ifs` checks an expression statement with an empty block. A comment, an `else if` and an initializer
    // keep the branch (h2, opentelemetry_sdk).
    let ifs = "fn f(a: bool, b: bool) {\n    if a {}\n    if b {\n        // later\n    }\n    if a {\n        g();\n    } else if b {\n    }\n    let _ = if a {};\n}\n";
    assert_eq!(
        hits(Group::Booleans(u32::MAX), "clippy::needless_ifs", ifs),
        ["if a {}"]
    );
    // `needless_question_mark` needs a `?` that closes the whole argument of `Some` (ttf-parser, object).
    let question = "fn f(a: Option<u8>, b: Option<u8>) -> Option<u8> {\n    Some(a? - b?)\n}\nfn g(a: Option<u8>) -> Option<u8> {\n    Some(a?)\n}\n";
    assert_eq!(
        hits(Group::Options, "clippy::needless_question_mark", question),
        ["Some(a?)"]
    );
    // `BuildHasher::hash_one` is stable since Rust 1.71 (dashmap declares 1.65).
    let hash = "fn f<S: BuildHasher>(s: &S, k: &u8) -> u64 {\n    let mut h = s.build_hasher();\n    k.hash(&mut h);\n    h.finish()\n}\n";
    assert!(hits(Group::Iterators(70), "clippy::manual_hash_one", hash).is_empty());
    assert_eq!(
        hits(Group::Iterators(71), "clippy::manual_hash_one", hash),
        ["h.finish()"]
    );
    // `enum_variant_names` compares camel-case words. A one-word variant ends the check (ron), and a name that ends
    // without a lowercase letter is one word (termcolor). The finding starts after the attributes.
    let variants = "#[derive(Debug)]\nenum A {\n    Range,\n    RangeFrom,\n    RangeTo,\n}\nenum B {\n    InvalidName,\n    InvalidAnsi256,\n    InvalidRgb,\n}\n#[derive(Debug)]\nenum C {\n    DarkGreen,\n    DarkRed,\n    DarkBlue,\n}\nenum D {\n    ReadError,\n    WriteError,\n    SeekError,\n}\n";
    assert_eq!(
        hits(Group::Definitions(u32::MAX), "clippy::enum_variant_names", variants),
        [
            "enum C {\n    DarkGreen,\n    DarkRed,\n    DarkBlue,\n}",
            "enum D {\n    ReadError,\n    WriteError,\n    SeekError,\n}"
        ]
    );
    // `_0` is a path, not an integer literal (criterion), and a second use of the target keeps the assignment
    // (unicode-segmentation). The pinned rule needs the `AddAssign` trait and one use of the target.
    let assign = "fn f(_0: A, s: &str) {\n    let mut a = _0;\n    a = a + _0;\n    let mut i = 0;\n    i = i + s[i..].len();\n    let mut n = 0;\n    n = n + 1;\n}\n";
    assert_eq!(
        hits(Group::Operators(u32::MAX), "clippy::assign_op_pattern", assign),
        ["n = n + 1"]
    );
    // The collapsed pattern moves the binding, so an inner body that uses it keeps the nesting (slab).
    let nested = "fn f(v: Option<Option<u8>>, w: Option<&mut E>) {\n    if let Some(x) = v {\n        if let Some(t) = x {\n            g(t);\n        }\n    }\n    if let Some(e) = w {\n        if let E::A = e {\n            *e = E::B;\n        }\n    }\n}\n";
    let found = hits(Group::Patterns(u32::MAX), "clippy::collapsible_match", nested);
    assert_eq!(found.len(), 1);
    assert!(found.iter().all(|h| h.starts_with("if let Some(t) = x")));
    // An associated type such as `Self::Result` can be any type (iri-string). `Result` is `#[must_use]`.
    let must = "#[must_use]\npub fn g() -> Result<u8, ()> {\n    Ok(1)\n}\npub trait T: Sized {\n    type Result;\n    #[must_use]\n    fn f(self) -> Self::Result {\n        self.r()\n    }\n    fn r(self) -> Self::Result;\n}\n";
    let found = hits(Group::Signatures, "clippy::double_must_use", must);
    assert_eq!(found.len(), 1);
    assert!(found.iter().all(|h| h.starts_with("pub fn g()")));
    // `needless_return_with_question_mark` checks a statement that does not end the body. A `return` in a match arm
    // keeps the type of its value (plist).
    let early = "fn f(a: bool) -> Result<(), ()> {\n    if a {\n        return Err(())?;\n    }\n    Ok(())\n}\nfn g() -> Result<(), ()> {\n    return Err(())?;\n}\nfn h(a: Option<u8>) -> Result<u8, ()> {\n    let v = match a {\n        Some(v) => v,\n        None => return Err(())?,\n    };\n    Ok(v)\n}\n";
    assert_eq!(
        hits(Group::Options, "clippy::needless_return_with_question_mark", early),
        ["return "]
    );
    // The pinned scan consumes each compared token, so a hidden `#` line right before `#[test]` takes its `#` (config).
    let doctest = "/// ```\n/// #\n/// #[test]\n/// fn t() {}\n/// ```\npub fn a() {}\n/// ```\n/// #[test]\n/// fn t() {}\n/// ```\npub fn b() {}\n";
    assert_eq!(
        hits(Group::Docs(None), "clippy::test_attr_in_doctest", doctest),
        ["#[test]"]
    );
    // An attribute on a `let` stands before its pattern, and the pattern is no use of its own name (sdd).
    let underscore = "fn f() {\n    let _a = 1;\n    #[allow(unused)]\n    let _a = 2;\n    let b = _a;\n}\n";
    assert_eq!(
        hits(Group::Statements, "clippy::used_underscore_binding", underscore),
        ["_a"]
    );
    // `manual_retain` needs a closure. For a map it needs a tuple parameter, not a reference to one (difflib).
    let retain = "fn f(mut v: Vec<u8>, mut m: HashMap<u8, u8>, p: fn(&u8) -> bool) {\n    v = v.into_iter().filter(|x| *x > 1).collect();\n    m = m.into_iter().filter(|&(k, _)| k > 1).collect();\n    v = v.into_iter().filter(p).collect();\n}\n";
    assert_eq!(
        hits(Group::Collections, "clippy::manual_retain", retain),
        ["v = v.into_iter().filter(|x| *x > 1).collect()"]
    );
    // `empty_enums` reports the enum without its documentation (config), and `exhaustive_structs` needs public fields
    // (tinystr: `pub(crate)`).
    let defs = "/// Never.\npub(crate) enum Never {}\npub struct A(pub(crate) u8);\npub struct B(pub u8);\n";
    assert_eq!(
        hits(Group::Definitions(u32::MAX), "clippy::empty_enums", defs),
        ["pub(crate) enum Never {}"]
    );
    assert_eq!(
        hits(Group::Definitions(u32::MAX), "clippy::exhaustive_structs", defs),
        ["pub struct B(pub u8);"]
    );
    // `branches_sharing_code` checks a whole `if` chain from its first `if`, and a shared statement must not change a
    // local of the condition (arrow).
    let shared = "fn f(a: u8, mut n: u8) {\n    if a > 1 {\n        g(1);\n    } else if a > 0 {\n        g(2);\n        h();\n    } else {\n        g(2);\n        k();\n    }\n    if n > 0 {\n        n += 1;\n        h();\n    } else {\n        n += 1;\n        k();\n    }\n    if a > 2 {\n        g(3);\n        h();\n    } else {\n        g(3);\n        k();\n    }\n}\n";
    let found = hits(Group::Branches, "clippy::branches_sharing_code", shared);
    assert_eq!(found.len(), 1);
    assert!(found.iter().all(|h| h.starts_with("if a > 2 {")));
    // `similar_names` reads digits as equal (schemars: `schema_obj1`, `schema_obj2`) and keeps `foo_x` and `foo_y` apart.
    let names = "fn f(schema_obj1: u8, schema_obj2: u8, item_a: u8, item_b: u8, input_size: u8) {\n    let input_side = 1;\n}\n";
    assert_eq!(hits(Group::Bindings(3), "clippy::similar_names", names), ["input_side"]);
    // `swap_ptr_to_ref` needs a raw pointer under `&mut *` (aws-config: a `MutexGuard`).
    let swap = "unsafe fn f(p: *mut u8, q: *mut u8, g: MutexGuard<'_, u8>, mut v: u8) {\n    std::mem::swap(&mut *p, &mut *q);\n    std::mem::swap(&mut *g, &mut v);\n}\n";
    assert_eq!(
        hits(Group::Platform, "clippy::swap_ptr_to_ref", swap),
        ["std::mem::swap(&mut *p, &mut *q)"]
    );
    // `default_constructed_unit_structs` keeps the constructor of a `#[non_exhaustive]` struct (aws-config).
    let unit = "#[non_exhaustive]\n#[derive(Default)]\npub struct A;\n#[derive(Default)]\npub struct B;\nfn f() {\n    let _ = A::default();\n    let _ = B::default();\n}\n";
    assert_eq!(
        hits(
            Group::Definitions(u32::MAX),
            "clippy::default_constructed_unit_structs",
            unit
        )
        .len(),
        1
    );
    // Docs from an included file that the host did not supply can hold the `# Safety` section (radium).
    let included = "#[doc = include_str!(\"../doc/a.md\")]\npub unsafe trait A {}\npub unsafe trait B {}\n";
    assert_eq!(
        hits(Group::Docs(None), "clippy::missing_safety_doc", included),
        ["pub unsafe trait B"]
    );
    // `collapsible_else_if` keeps an `else` block with a comment around the inner `if` (arrow-select).
    let elses = "fn f(a: bool, b: bool) -> u8 {\n    if a {\n        1\n    } else {\n        // why\n        if b { 2 } else { 3 }\n    }\n}\nfn g(a: bool, b: bool) -> u8 {\n    if a {\n        1\n    } else {\n        if b { 2 } else { 3 }\n    }\n}\n";
    assert_eq!(
        hits(Group::Booleans(u32::MAX), "clippy::collapsible_else_if", elses).len(),
        1
    );
    // `neg_multiply` needs a primitive number (fraction: `BigInt`), and `manual_is_infinite` the constants of a float
    // type (sqlx-postgres: `Self::INFINITY`).
    let negative = "impl S {\n    fn f(a: i32, b: BigInt) {\n        let _ = a * -1;\n        let _ = b * -1;\n    }\n    fn g(&self, x: f64) -> bool {\n        let _ = x == f64::INFINITY || x == f64::NEG_INFINITY;\n        *self == Self::INFINITY || *self == Self::NEG_INFINITY\n    }\n}\n";
    assert_eq!(hits(Group::Numbers, "clippy::neg_multiply", negative), ["a * -1"]);
    assert_eq!(
        hits(Group::Numbers, "clippy::manual_is_infinite", negative),
        ["x == f64::INFINITY || x == f64::NEG_INFINITY"]
    );
    // `matches!` is stable since Rust 1.42 (unicode-normalization declares 1.36).
    let like = "fn f(c: char) -> bool {\n    match c {\n        'a' | 'b' => true,\n        _ => false,\n    }\n}\n";
    assert!(hits(Group::Patterns(41), "clippy::match_like_matches_macro", like).is_empty());
    assert_eq!(
        hits(Group::Patterns(42), "clippy::match_like_matches_macro", like).len(),
        1
    );
    // `index_refutable_slice` needs a slice or an array. A `Vec` has no slice pattern (bindgen).
    let refutable = "fn f(a: Option<&[u8]>, b: Option<Vec<u8>>) {\n    if let Some(x) = a {\n        g(x[0]);\n    }\n    if let Some(y) = b {\n        g(y[0]);\n    }\n}\n";
    assert_eq!(hits(Group::Borrows, "clippy::index_refutable_slice", refutable), ["x"]);
    // `needless_range_loop` needs no other use of the local that holds the container (tokio-test: `self.name`). A
    // use of the index in a macro is a use outside an index, as the driver reads the expansion. A field such as `self.v`
    // can be the container (bit-vec).
    let range = "struct S {\n    v: Vec<u8>,\n}\nimpl S {\n    fn f(&self, w: &[u8]) {\n        for i in 0..self.v.len() {\n            g(self.v[i], self.n);\n        }\n        for i in 0..w.len() {\n            g(w[i]);\n            dbg!(i);\n        }\n        for i in 0..w.len() {\n            g(w[i]);\n        }\n    }\n}\n";
    assert_eq!(
        hits(Group::Loops, "clippy::needless_range_loop", range),
        ["0..w.len()", "0..w.len()"]
    );
    let field = "struct S {\n    v: Vec<u8>,\n}\nimpl S {\n    fn h(&self) {\n        for i in 0..self.v.len() {\n            g(self.v[i]);\n        }\n    }\n}\n";
    assert_eq!(
        hits(Group::Loops, "clippy::needless_range_loop", field),
        ["0..self.v.len()"]
    );
    // `bool_comparison` needs a `bool`. A local of another type can compare with `true` (schemars), and so can the
    // result of a method on a type without a known declaration.
    let truth = "fn f(a: bool, s: Schema, t: &str) {\n    let _ = a == true;\n    let _ = s == true;\n    let _ = s.is_empty() == true;\n    let _ = t.is_empty() == true;\n}\n";
    assert_eq!(
        hits(Group::Booleans(u32::MAX), "clippy::bool_comparison", truth),
        ["a == true", "t.is_empty() == true"]
    );
    // `from_over_into` and `non_canonical_partial_ord_impl` read any self type, also a generic one (ahash, arrayvec).
    // `Some(self.cmp(other))` is the canonical body.
    let generic = "pub struct W<T>(Vec<T>);\nimpl<T> Into<Vec<T>> for W<T> {\n    fn into(self) -> Vec<T> {\n        self.0\n    }\n}\npub struct A<const N: usize>([u8; N]);\nimpl<const N: usize> Ord for A<N> {\n    fn cmp(&self, o: &Self) -> std::cmp::Ordering {\n        self.0.cmp(&o.0)\n    }\n}\nimpl<const N: usize> PartialOrd for A<N> {\n    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {\n        self.0.partial_cmp(&o.0)\n    }\n}\npub struct B;\nimpl Ord for B {\n    fn cmp(&self, _: &Self) -> std::cmp::Ordering {\n        std::cmp::Ordering::Equal\n    }\n}\nimpl PartialOrd for B {\n    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {\n        Some(self.cmp(other))\n    }\n}\n";
    assert_eq!(
        hits(Group::Traits, "clippy::from_over_into", generic),
        ["impl<T> Into<Vec<T>> for W<T>"]
    );
    let found = hits(Group::Traits, "clippy::non_canonical_partial_ord_impl", generic);
    assert_eq!(found.len(), 1);
    // A generic `Ord` that needs `T: Ord` does not hold under `T: PartialOrd` (allocator-api2, euclid).
    let bounded = "pub struct L<T>(T);\nimpl<T: Ord> Ord for L<T> {\n    fn cmp(&self, o: &Self) -> std::cmp::Ordering {\n        self.0.cmp(&o.0)\n    }\n}\nimpl<T: PartialOrd> PartialOrd for L<T> {\n    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {\n        self.0.partial_cmp(&o.0)\n    }\n}\n";
    assert!(hits(Group::Traits, "clippy::non_canonical_partial_ord_impl", bounded).is_empty());
    assert!(
        found
            .iter()
            .all(|h| h.starts_with("impl<const N: usize> PartialOrd for A<N>"))
    );
    // `derivable_impls` takes an enum whose `default` gives a unit variant, from Rust 1.62 (`#[default]`).
    let default = "pub enum E<T> {\n    A,\n    B(T),\n}\nimpl<T> Default for E<T> {\n    fn default() -> Self {\n        Self::A\n    }\n}\npub enum F {\n    A(u8),\n}\nimpl Default for F {\n    fn default() -> Self {\n        F::A(0)\n    }\n}\n";
    assert!(hits(Group::Definitions(61), "clippy::derivable_impls", default).is_empty());
    assert_eq!(
        hits(Group::Definitions(62), "clippy::derivable_impls", default),
        ["impl<T> Default for E<T> {\n    fn default() -> Self {\n        Self::A\n    }\n}"]
    );
    // `manual_non_exhaustive` takes a struct whose only closed field is `()` (http: `_priv: ()`) and an enum with one
    // hidden unit variant that the crate never builds (criterion). It reports the item without its attributes.
    let closed = "#[derive(Clone)]\npub struct P {\n    pub a: u8,\n    _priv: (),\n}\npub enum E {\n    A,\n    B,\n    #[doc(hidden)]\n    __Hidden,\n}\npub enum F {\n    A,\n    #[doc(hidden)]\n    __Hidden,\n}\npub fn f() -> F {\n    F::__Hidden\n}\n";
    let found = hits(Group::Members, "clippy::manual_non_exhaustive", closed);
    assert_eq!(found.len(), 2);
    assert!(found.iter().any(|h| h.starts_with("pub struct P {")));
    assert!(found.iter().any(|h| h.starts_with("pub enum E {")));
    // A bare name after `use E::*` builds the variant (tungstenite), and so does a derived `Deserialize`.
    let built = "pub enum C {\n    A,\n    #[doc(hidden)]\n    Tls,\n}\nuse self::C::*;\npub fn f() -> C {\n    Tls\n}\n#[derive(Deserialize)]\npub enum D {\n    A,\n    #[doc(hidden)]\n    #[serde(other)]\n    Unknown,\n}\n";
    assert!(hits(Group::Members, "clippy::manual_non_exhaustive", built).is_empty());
    // `mem_replace_with_default` takes `std::mem::replace` by any path and the empty `vec![]` (proptest), but not an
    // unused call or a primitive destination.
    let replace = "fn f(mut v: Vec<u8>, mut n: u32) {\n    let _ = std::mem::replace(&mut v, vec![]);\n    let _ = core::mem::replace(&mut n, Default::default());\n    std::mem::replace(&mut v, Vec::new());\n}\n";
    assert_eq!(
        hits(Group::Storage, "clippy::mem_replace_with_default", replace),
        ["std::mem::replace(&mut v, vec![])"]
    );
    // A `&mut self` receiver is a destination, and `Z::zero()` is the default when `Default` returns it (num-bigint-dig).
    let zero = "pub struct Z;\nimpl Default for Z {\n    fn default() -> Z {\n        Zero::zero()\n    }\n}\nimpl Z {\n    pub fn f(&mut self) -> Z {\n        std::mem::replace(self, Z::zero())\n    }\n}\n";
    assert_eq!(
        hits(Group::Storage, "clippy::mem_replace_with_default", zero),
        ["std::mem::replace(self, Z::zero())"]
    );
    // `mut_from_ref` reads a `&mut` result whose lifetime comes only from shared inputs such as `&self`, in an `unsafe`
    // function or one with an `unsafe` block (bumpalo). A safe body, `&mut self` and a `&'a mut` input keep it.
    let refs = "pub struct B;\nimpl B {\n    pub fn alloc<T>(&self, v: T) -> &mut T {\n        unsafe { g(v) }\n    }\n    pub fn safe(&self) -> &mut u8 {\n        h()\n    }\n    pub fn own(&mut self) -> &mut u8 {\n        unsafe { h() }\n    }\n}\npub fn two<'a>(a: &'a u8, b: &'a mut u8) -> &'a mut u8 {\n    unsafe { h() }\n}\n";
    assert_eq!(hits(Group::Platform, "clippy::mut_from_ref", refs), ["&mut T"]);
    // The arguments of `Fn(..)` sugar have their own lifetimes (hashbrown), and a trait impl takes its signature from the
    // trait (pyo3).
    let sugar = "pub struct C;\nimpl C {\n    pub fn g(&self) -> Box<dyn FnMut(&mut Self)> {\n        unsafe { h() }\n    }\n}\nimpl T for C {\n    unsafe fn m(&self) -> &mut u8 {\n        unsafe { h() }\n    }\n}\n";
    assert!(hits(Group::Platform, "clippy::mut_from_ref", sugar).is_empty());
    // `missing_safety_doc` reads the methods of an exported trait, also one without a body, which it reports whole
    // (git2, rawpointer). A private trait keeps its methods.
    let methods = "pub trait T {\n    unsafe fn a(&self) -> u8;\n    unsafe fn b(&self) {}\n    /// # Safety\n    ///\n    /// Holds.\n    unsafe fn c(&self);\n}\ntrait P {\n    unsafe fn d(&self);\n}\n";
    assert_eq!(
        hits(Group::Docs(None), "clippy::missing_safety_doc", methods),
        ["unsafe fn a(&self) -> u8;", "unsafe fn b(&self)"]
    );
    // A trait method gives the pinned rule no body to search for a panic, and an `async fn` without a body returns a
    // future (cipher, signature).
    let headers = "pub trait T {\n    fn a(&self) {\n        assert!(true);\n    }\n    async fn b(&self) -> Result<u8, ()>;\n    fn c(&self) -> Result<u8, ()>;\n}\n";
    assert!(hits(Group::Docs(None), "clippy::missing_panics_doc", headers).is_empty());
    assert_eq!(
        hits(Group::Docs(None), "clippy::missing_errors_doc", headers),
        ["fn c(&self) -> Result<u8, ()>;"]
    );
    // `new_without_default` reads a generic type by its name without arguments (futures-intrusive, git2).
    let fresh = "pub struct G<T>(Vec<T>);\nimpl<T> G<T> {\n    pub fn new() -> Self {\n        G(Vec::new())\n    }\n}\npub struct H<T>(Vec<T>);\nimpl<T> H<T> {\n    pub fn new() -> Self {\n        H(Vec::new())\n    }\n}\nimpl<T> Default for H<T> {\n    fn default() -> Self {\n        Self::new()\n    }\n}\n";
    let found = hits(Group::Definitions(u32::MAX), "clippy::new_without_default", fresh);
    assert_eq!(found.len(), 1);
    assert!(
        found
            .iter()
            .all(|h| h.starts_with("pub fn new() -> Self {\n        G("))
    );
    // `manual_div_ceil` takes `(x + y - 1) / y` and `(x + (y - 1)) / y`, and a cast can state the unsigned type
    // (criterion, zune-jpeg). A signed dividend needs an unstable feature.
    let ceil = "fn f(x: u64, y: u64, w: u16, s: i64) {\n    let _ = (x + y - 1) / y;\n    let _ = (x + (y - 1)) / y;\n    let _ = (w as usize + 7) / 8;\n    let _ = (s + 7) / 8;\n}\n";
    assert_eq!(
        hits(Group::Operators(u32::MAX), "clippy::manual_div_ceil", ceil),
        ["(x + y - 1) / y", "(x + (y - 1)) / y", "(w as usize + 7) / 8"]
    );
    // `manual_find` stops at a range in the condition, which rustc writes as a desugaring (probe manualfind, combine).
    let find = "fn f(v: &[usize], h: &[u8]) -> Option<usize> {\n    for i in v.iter().copied() {\n        if h[i + 1..].is_empty() {\n            return Some(i);\n        }\n    }\n    None\n}\nfn g(v: &[usize]) -> Option<usize> {\n    for i in v.iter().copied() {\n        if i > 2 {\n            return Some(i);\n        }\n    }\n    None\n}\n";
    let found = hits(Group::Loops, "clippy::manual_find", find);
    assert_eq!(found.len(), 1);
    assert!(found.iter().all(|h| h.contains("if i > 2")));
    // `legacy_numeric_constants` reads `MANTISSA_DIGITS`, each name of `use core::f64::{..}` and its later uses, and the
    // arguments of a standard macro (oorandom, num-rational, aho-corasick).
    let legacy = "fn f(n: usize) -> u32 {\n    use core::f64::{MANTISSA_DIGITS, RADIX};\n    assert_eq!(RADIX, 2);\n    assert!(n <= core::u16::MAX as usize);\n    MANTISSA_DIGITS\n}\n";
    assert_eq!(
        hits(Group::Arithmetic(43), "clippy::legacy_numeric_constants", legacy),
        ["MANTISSA_DIGITS", "RADIX", "RADIX", "core::u16::MAX", "MANTISSA_DIGITS"]
    );
}

/// Two default rules read a type that the syntax states, through `rsc_analysis::Declared` (corpus run 88). The pinned
/// driver reports a mask of all ones of the stated type (fiat-crypto) and an addition of zero, and keeps a mask that is
/// narrower than the type. It reports a cast of a parameter to its own type (byteorder), and skips a local whose value
/// calls a function of another crate, which can return an alias. A type that the syntax does not state gives nothing.
#[test]
fn stated_type_rules() {
    let rows = |rule: &'static str, source: &str| -> Vec<(String, String, String)> {
        let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
        check(tree.root(), Group::Numbers, |r| r == rule)
            .expect("valid source")
            .into_iter()
            .map(|hit| {
                let text = source.get(hit.finding.range.clone()).unwrap_or_default().to_owned();
                let message = hit.finding.message.to_string();
                let edits: Vec<_> = hit.finding.edits().into_iter().map(|(_, _, edit)| edit).collect();
                (text, message, edits.join(""))
            })
            .collect()
    };
    let identity = "fn f(x146: u32, x144: u32) -> u32 {\n    let x206: u32 = ((x144 >> 1) | ((x146 << 31) & 0xffffffff));\n    x206\n}\nfn g(x: u64) -> u64 {\n    (x << 31) & 0xffffffff\n}\nfn h(i: usize) -> usize {\n    i + 0\n}\nfn k(d: Duration) -> Duration {\n    d * 1\n}\n";
    let none = "this operation has no effect".to_owned();
    assert_eq!(
        rows("clippy::identity_op", identity),
        [
            (
                "((x146 << 31) & 0xffffffff)".to_owned(),
                none.clone(),
                "((x146 << 31))".to_owned()
            ),
            ("i + 0".to_owned(), none, "i".to_owned()),
        ]
    );
    let cast = "fn f(n: u64) -> u64 {\n    n as u64\n}\nfn g() -> u64 {\n    let a: u64 = ext();\n    a as u64\n}\nfn h(n: u32) -> u64 {\n    n as u64\n}\n";
    assert_eq!(
        rows("clippy::unnecessary_cast", cast),
        [(
            "n as u64".to_owned(),
            "casting to the same type is unnecessary (`u64` -> `u64`)".to_owned(),
            "n".to_owned()
        )]
    );
}

/// The pinned `wrong_self_convention` checks the receiver that a name prefix suggests: on each method of a trait
/// declaration (aho-corasick `as_usize(self)`), and on a method of an inherent impl that the crate does not export
/// (asn1-rs-derive `from_*`, aho-corasick `to_*` of a `Copy` type). The default `avoid-breaking-exported-api` keeps
/// an exported method, and a method of a trait impl follows its trait (corpus run 88). `self` by value counts as a
/// reference for a `Copy` type, also a `Copy` supertrait (arrow-buffer, run 90). A derive on a generic type gives
/// `Copy` only for `Copy` parameters, so `to_*` of it stays silent (unicase).
#[test]
fn self_conventions() {
    let source = "pub trait T {\n    fn as_u(self) -> usize;\n    fn is_x(&self) -> bool;\n}\n/// A trait: with a `Copy` supertrait.\npub trait K: Copy {\n    fn as_k(self) -> u8;\n}\n#[derive(Clone, Copy)]\npub struct C;\nimpl C {\n    fn as_c(self) -> u8 {\n        0\n    }\n    fn to_n(&self) -> u8 {\n        0\n    }\n    fn from_n(&self) -> u8 {\n        0\n    }\n    pub fn into_n(&self) -> u8 {\n        0\n    }\n}\nimpl From<u8> for C {\n    fn from(_: u8) -> Self {\n        C\n    }\n}\n#[derive(Clone, Copy)]\npub struct U<S>(pub S);\nimpl<S> U<S> {\n    fn to_s(&self) -> u8 {\n        0\n    }\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let found: Vec<_> = check(tree.root(), Group::Members, |r| r == "clippy::wrong_self_convention")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let text = source.get(hit.finding.range.clone()).unwrap_or_default().to_owned();
            (text, hit.finding.message.to_string())
        })
        .collect();
    assert_eq!(
        found,
        [
            (
                "self".to_owned(),
                "methods called `as_*` usually take `self` by reference or `self` by mutable reference".to_owned()
            ),
            (
                "&self".to_owned(),
                "methods with the following characteristics: (`to_*` and `self` type is `Copy`) usually take `self` by value"
                    .to_owned()
            ),
            ("&self".to_owned(), "methods called `from_*` usually take no `self`".to_owned()),
        ]
    );
}

/// The pinned `missing_transmute_annotations` reports a call of `mem::transmute` without type arguments, also under an
/// alias such as `use core::mem::transmute as t;` (vsimd), and a turbofish with `_`. A `let` with a stated type and
/// the tail of the function body state the types, also through an attribute on the tail (allocator-api2). Code under
/// `cfg` stays silent, because the driver sees only the
/// active configuration. The suggestion needs the types, so the finding has no edit (corpus run 88).
#[test]
fn transmute_annotations() {
    let source = "use core::mem::transmute as t;\nuse std::mem;\nfn a(x: u32) -> f32 {\n    let y = t(x);\n    y\n}\nfn b(x: u32) -> f32 {\n    unsafe { mem::transmute(x) }\n}\nfn c(x: u32) -> f32 {\n    let y: f32 = unsafe { t(x) };\n    y\n}\nfn d(x: u32) -> f32 {\n    let y = std::mem::transmute::<u32, f32>(x);\n    let z = std::mem::transmute::<_, f32>(x);\n    y + z\n}\nfn e(x: u32) -> f32 {\n    #[cfg(unix)]\n    let y = t(x);\n    y\n}\nfn g(x: u32) -> f32 {\n    #[allow(clippy::useless_transmute)]\n    unsafe {\n        mem::transmute(x)\n    }\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let found: Vec<_> = check(tree.root(), Group::Platform, |r| {
        r == "clippy::missing_transmute_annotations"
    })
    .expect("valid source")
    .into_iter()
    .map(|hit| source.get(hit.finding.range).unwrap_or_default().to_owned())
    .collect();
    assert_eq!(found, ["t", "transmute::<_, f32>"]);
}

/// The pinned `useless_borrows_in_formatting` reports a `&` before an argument of a `Display` or `Debug` placeholder
/// of each standard formatting macro, also a named argument (ansi_term `write!`, corpus run 91). A pointer placeholder
/// and a borrow of an unsized value, such as a range index or an unsized field (ron), keep the `&`. The driver gives no
/// finding in `panic!("{}", value)` (wiremock, run 93), because the compiler writes that form without a format string.
#[test]
fn formatting_borrows() {
    // A placeholder with a format spec comes in pieces: this file holds no format string outside a macro.
    let source = "fn f(w: &mut W, n: u8, s: &String, v: &[u8]) {\n    let _ = write!(w, \"{} DEBUG POINTER\", &n, &s, &n);\n    println!(\"{x}\", x = &n);\n    println!(\"{}\", &*s);\n    println!(\"{}\", &v[1..]);\n    assert_eq!(n, 1, \"{}\", &n);\n    panic!(\"{}\", &n);\n}\nstruct R {\n    ron: str,\n}\nfn g(r: &R) {\n    let _ = format_args!(\"{}\", &r.ron);\n}\n"
        .replace("DEBUG", &["{", ":?}"].concat())
        .replace("POINTER", &["{", ":p}"].concat());
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let group = Group::Format {
        minor: u32::MAX,
        mixed: true,
        macros: &[],
    };
    let found: Vec<_> = check(tree.root(), group, |r| r == "clippy::useless_borrows_in_formatting")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let text = source.get(hit.finding.range.clone()).unwrap_or_default().to_owned();
            let message = hit.finding.message.to_string();
            let edits: Vec<_> = hit.finding.edits().into_iter().map(|(_, _, edit)| edit).collect();
            (text, message, edits.join(""))
        })
        .collect();
    let row = |text: &str, name: &str, edit: &str| {
        (
            text.to_owned(),
            format!("redundant reference in `{name}!` argument"),
            edit.to_owned(),
        )
    };
    assert_eq!(
        found,
        [
            row("&n", "write", "n"),
            row("&s", "write", "s"),
            row("&n", "println", "n"),
            row("&*s", "println", "*s"),
            row("&n", "assert_eq", "n"),
        ]
    );
}

/// Contract: `useless_transmute` reports a transmute from a type to the same type where neither holds a lifetime: a
/// cast or a stated alias on one side, the result of the function or a typed `let` on the other, also through an
/// `unsafe` block, and two equal written type arguments (probe `transmute149`, run 149: the driver gives these 4).
/// Defect: the 30 corpus findings in linux-raw-sys passed without a finding. A reference, a different type and a
/// `let` without a type are the controls.
#[test]
fn transmutes_to_the_same_type() {
    let source = "//! Probe: useless_transmute from the types of the crate (run 149).\n#![allow(dead_code, clippy::missing_safety_doc)]\npub mod ctypes {\n    pub type c_uint = u32;\n}\npub type Word = ctypes::c_uint;\npub struct S {\n    bits: u64,\n}\nimpl S {\n    fn get(&self) -> u64 {\n        self.bits\n    }\n    pub fn p00(&self) -> crate::ctypes::c_uint {\n        unsafe { ::core::mem::transmute(self.get() as u32) }\n    }\n    pub fn p01(&mut self, val: Word) {\n        unsafe {\n            let val: u32 = ::core::mem::transmute(val);\n            self.bits = val as u64;\n        }\n    }\n    pub fn p02(&self) -> i32 {\n        unsafe { core::mem::transmute(self.get() as u32) }\n    }\n    pub fn p03(&self, x: &u32) -> &u32 {\n        unsafe { std::mem::transmute(x) }\n    }\n    pub fn p04(&self, x: [u8; 4]) -> [u8; 4] {\n        unsafe { std::mem::transmute::<[u8; 4], [u8; 4]>(x) }\n    }\n    pub fn p05(&self, x: u32) -> u32 {\n        let y: u32 = unsafe { core::mem::transmute(x) };\n        y\n    }\n    pub fn p06(&self, x: f32) -> u32 {\n        let y = unsafe { core::mem::transmute::<f32, u32>(x) };\n        y\n    }\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let hits: Vec<(String, String)> = check(tree.root(), Group::Platform, |r| r == "clippy::useless_transmute")
        .expect("valid source")
        .into_iter()
        .map(|hit| {
            let message = hit.finding.message.to_string();
            (source.get(hit.finding.range).unwrap_or_default().to_owned(), message)
        })
        .collect();
    let hit = |at: &str, ty: &str| (at.to_owned(), format!("transmute from a type (`{ty}`) to itself"));
    assert_eq!(
        hits,
        [
            hit("::core::mem::transmute(self.get() as u32)", "u32"),
            hit("::core::mem::transmute(val)", "u32"),
            hit("std::mem::transmute::<[u8; 4], [u8; 4]>(x)", "[u8; 4]"),
            hit("core::mem::transmute(x)", "u32"),
        ]
    );
}

/// Contract: `manual_map` reports `if let Some(b) = x { Some(v) } else { None }` and the same `match`, with the edit
/// `x.map(..)`: a function path for a call that passes the binding alone and a block for an `else if` (probe `map149`,
/// run 149: the driver gives these 5). The driver edit of the first form deletes its `// SAFETY:` comment, so the native
/// finding withholds that edit. Defect: the 16 corpus findings of the `if let` form passed without a finding.
/// Controls (probe `mapsite151`, run 152): a pattern other than a binding in `if let`, whose `else` is a wildcard arm,
/// and a value of a reference type, which rustc reborrows (git2, integer-encoding, serde_qs gave wrong warnings).
#[test]
fn manual_maps_in_if_let() {
    let source = "//! Probe: manual_map in `if let` and `match` forms (run 149).\n#![allow(dead_code, clippy::missing_safety_doc)]\npub struct Raw;\nimpl Raw {\n    pub fn try_lock(&self) -> Option<u8> {\n        Some(1)\n    }\n}\npub struct M {\n    raw: Raw,\n}\npub struct G(u8);\nimpl M {\n    unsafe fn make(&self, g: u8) -> G {\n        G(g)\n    }\n    pub fn p00(&self) -> Option<G> {\n        if let Some(guard) = self.raw.try_lock() {\n            // SAFETY: The lock is held, as required.\n            Some(unsafe { self.make(guard) })\n        } else {\n            None\n        }\n    }\n    pub fn p01(&self) -> Option<u16> {\n        if let Some(x) = self.raw.try_lock() { Some(u16::from(x)) } else { None }\n    }\n}\nfn size(x: u8) -> Option<u8> {\n    if x > 0 { Some(x) } else { None }\n}\npub fn p02() -> Option<u8> {\n    if let Some(s) = size(1) {\n        Some(s)\n    } else if let Some(s) = size(2) {\n        Some(s)\n    } else {\n        None\n    }\n}\npub fn p03(v: &str) -> Option<(u8, usize)> {\n    match size(v.len() as u8) {\n        Some(d) => Some((1, usize::from(d))),\n        None => None,\n    }\n}\npub fn p04(x: Option<String>) -> Option<usize> {\n    if let Some(s) = x { Some(s.len()) } else { None }\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let hits: Vec<Vec<String>> = check(tree.root(), Group::Patterns(u32::MAX), |r| r == "clippy::manual_map")
        .expect("valid source")
        .into_iter()
        .map(|hit| hit.finding.edits().into_iter().map(|(_, _, to)| to).collect())
        .collect();
    assert_eq!(
        hits,
        [
            vec![],
            vec!["self.raw.try_lock().map(u16::from)"],
            vec!["{ size(2).map(|s| s) }"],
            vec!["size(v.len() as u8).map(|d| (1, usize::from(d)))"],
            vec!["x.map(|s| s.len())"],
        ]
    );
    let source = "//! Probe: two `if let` forms where the driver gives no manual_map (run 151).\n#![allow(dead_code, clippy::missing_safety_doc)]\nuse std::path::Path;\npub trait VarInt: Sized {\n    fn decode_var(src: &[u8]) -> Option<(Self, usize)>;\n}\nfn zigzag_decode(from: u64) -> i64 {\n    from as i64\n}\nimpl VarInt for u64 {\n    fn decode_var(src: &[u8]) -> Option<(Self, usize)> {\n        Some((u64::from(src[0]), 1))\n    }\n}\nimpl VarInt for i64 {\n    fn decode_var(src: &[u8]) -> Option<(Self, usize)> {\n        if let Some((result, size)) = u64::decode_var(src) {\n            Some((zigzag_decode(result), size))\n        } else {\n            None\n        }\n    }\n}\nfn pair(src: &[u8]) -> Option<(u64, usize)> {\n    Some((u64::from(src[0]), 1))\n}\npub fn p01(src: &[u8]) -> Option<(i64, usize)> {\n    if let Some((result, size)) = pair(src) {\n        Some((zigzag_decode(result), size))\n    } else {\n        None\n    }\n}\npub fn p02(src: &[u8]) -> Option<i64> {\n    if let Some(result) = src.first() {\n        Some(i64::from(*result))\n    } else {\n        None\n    }\n}\nunsafe fn opt_bytes<'a, T>(_anchor: &'a T, c: *const u8) -> Option<&'a [u8]> {\n    if c.is_null() { None } else { Some(&[]) }\n}\nfn bytes2path(b: &[u8]) -> &Path {\n    Path::new(std::str::from_utf8(b).unwrap_or(\"\"))\n}\npub struct H {\n    raw: *const u8,\n}\nimpl H {\n    pub fn p03(&self) -> Option<&Path> {\n        unsafe {\n            if let Some(bytes) = opt_bytes(self, self.raw) {\n                Some(bytes2path(bytes))\n            } else {\n                None\n            }\n        }\n    }\n    pub fn p04(&self) -> Option<&Path> {\n        if let Some(bytes) = unsafe { opt_bytes(self, self.raw) } {\n            Some(bytes2path(bytes))\n        } else {\n            None\n        }\n    }\n    pub fn p05(&self) -> Option<usize> {\n        unsafe {\n            if let Some(bytes) = opt_bytes(self, self.raw) {\n                Some(bytes.len())\n            } else {\n                None\n            }\n        }\n    }\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let hits: Vec<Vec<String>> = check(tree.root(), Group::Patterns(u32::MAX), |r| r == "clippy::manual_map")
        .expect("valid source")
        .into_iter()
        .map(|hit| hit.finding.edits().into_iter().map(|(_, _, to)| to).collect())
        .collect();
    assert_eq!(
        hits,
        [
            ["src.first().map(|result| i64::from(*result))"],
            ["opt_bytes(self, self.raw).map(|bytes| bytes.len())"],
        ]
    );
}
