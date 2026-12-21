//! Independent controls for local macro arguments. Stock Clippy remains the provider.

use rsc_analysis::{Locals, Ty, Types};
use rsc_lint::{
    Level,
    clippy::expressions::{ExpressionError, Refusal, expanded_identity},
};
use rsc_resolve::{
    Input,
    expand::{Contribution, Expanded},
};
use rsc_syntax::{Edition, NodeKind as N};
use std::collections::BTreeSet;

fn read(src: &str, debug: bool) -> Expanded<'_> {
    let cfg: &dyn Fn(&str, Option<&str>) -> Option<bool> = if debug {
        &|k, _| Some(k == "debug_assertions")
    } else {
        &|_, _| Some(false)
    };
    let input = Input {
        edition: Edition::E2018,
        crates: &[],
        cfg,
    };
    Expanded::read(
        "kernel",
        "lib.rs",
        input,
        |path| match path {
            "lib.rs" => Some(src.as_bytes()),
            "loops.rs" => Some(LOOPS.as_bytes()),
            _ => None,
        },
        || false,
    )
    .expect("bounded local crate")
}

const LOOPS: &str = r#"
#[cfg(debug_assertions)]
macro_rules! loop4 { ($i:ident, $e:expr) => { for $i in 0..4 { $e } } }
#[cfg(not(debug_assertions))]
macro_rules! loop4 { ($i:ident, $e:expr) => {{
    let $i = 0; $e;
    let $i = 1; $e;
    let $i = 2; $e;
    let $i = 3; $e;
}} }
"#;

const KERNEL: &str = r#"
#[macro_use] mod loops;
fn kernel(c: *const f64, rsc: isize, csc: isize) {
    macro_rules! c { ($i:expr, $j:expr) => (c.offset(rsc * $i as isize + csc * $j as isize)); }
    let mut c11 = [0.; 4];
    unsafe {
        loop4!(i, c11[i] = vld1q_f64(c![i + 0, 0]));
    }
}
unsafe fn vld1q_f64(p: *const f64) -> f64 { *p }
"#;

/// A repeated index has one physical range and distinct bindings. Grouping by the range loses three checks.
#[test]
fn repeated_index() {
    let at = KERNEL.find("i + 0").expect("index");
    for (debug, count) in [(true, 1), (false, 4)] {
        let view = read(KERNEL, debug);
        assert_eq!(view.gaps(), &[]);
        let facts = view.facts();
        let types = Types::new(&facts);
        let uses = view.uses("lib.rs", 0, at).collect::<Vec<_>>();
        assert_eq!(uses.len(), count);
        let mut seen = BTreeSet::new();
        let root = facts.files().next().expect("root").1;
        for (i, copy) in uses.iter().enumerate() {
            assert_eq!(view.origin("lib.rs", copy.range.start).as_ref(), Some(copy));
            assert_eq!(copy.step.contribution, Contribution::Capture("i".into()));
            let c = &view.calls()[copy.step.call];
            let outer = &view.calls()[c.parent.expect("parent")];
            assert_eq!(
                (&*c.name, c.arm, &*outer.name, outer.arm),
                ("c", Some(0), "loop4", Some(0))
            );
            assert_eq!(
                copy.step.previous.as_ref().expect("outer").contribution,
                Contribution::Capture("e".into())
            );
            assert_eq!(
                c.captures.iter().find(|a| a.name == "i").expect("i").inputs[0].range,
                at..at + 1
            );
            let local = types.local_use(0, &copy.range).expect("bound local");
            assert_eq!(local.ty, Some(Ty::Std("usize", vec![])));
            assert!(seen.insert(local.binding.start));
            let after = std::str::from_utf8(&root.source()[local.binding.end..]).expect("text");
            if debug {
                assert!(after.trim_start().starts_with("in 0..4"));
            } else {
                assert!(after.trim_start().starts_with(&format!("= {i}")));
            }
        }
        let result = expanded_identity(
            &facts,
            "lib.rs",
            KERNEL.as_bytes(),
            at..at + 5,
            |_| Some(Level::Warn),
            || false,
        )
        .expect("checked")
        .expect("finding");
        assert_eq!(result.level, Level::Warn);
        assert_eq!(result.finding.message, "this operation has no effect");
        assert_eq!(result.bindings.iter().map(|r| r.start).collect::<BTreeSet<_>>(), seen);
        assert_eq!(result.finding.edits(), [(at..at + 5, "MachineApplicable", "i".into())]);
        let mut left = count;
        let failed = expanded_identity(
            &facts,
            "lib.rs",
            KERNEL.as_bytes(),
            at..at + 5,
            |_| {
                left -= 1;
                (left != 0).then_some(Level::Warn)
            },
            || false,
        );
        assert!(matches!(failed, Err(ExpressionError::Policy)));
    }
}

/// A value can stay equal while its string changes. The same source range alone cannot authorize an edit.
#[test]
fn observed_spelling() {
    for (body, reason) in [
        ("$e", None),
        ("($e, stringify!($e))", Some(Refusal::Spelling)),
        ("&($e)", Some(Refusal::Context)),
    ] {
        let source =
            format!("macro_rules! m {{ ($e:expr) => {{ {body} }} }} fn f() {{let n = 7u32; let pair = m!(n + 0);}}");
        let view = read(&source, true);
        assert_eq!(view.gaps(), &[]);
        let facts = view.facts();
        let at = source.find("n + 0").expect("input");
        let result = expanded_identity(
            &facts,
            "lib.rs",
            source.as_bytes(),
            at..at + 5,
            |_| Some(Level::Warn),
            || false,
        )
        .expect("checked")
        .expect("finding");
        assert_eq!(result.refusal, reason);
        if reason == Some(Refusal::Spelling) {
            let tree = facts.files().next().expect("file").1;
            let combined = view
                .uses("lib.rs", 0, at)
                .find(|c| c.step.contribution == Contribution::Combined)
                .expect("string");
            assert_eq!(&tree.source()[combined.range], b"\"n + 0\"");
        }
        let want = if reason.is_none() {
            vec![(at..at + 5, "MachineApplicable", "n".to_owned())]
        } else {
            vec![]
        };
        assert_eq!(result.finding.edits(), want);
        assert!(matches!(
            expanded_identity(&facts, "lib.rs", b"", at..at + 5, |_| Some(Level::Warn), || false),
            Err(ExpressionError::Stale)
        ));
    }
}

/// A generated local reads its definition site. Only the spelling read of the edited argument blocks the edit.
#[test]
fn local_declarations() {
    let source = r"
        #![feature(decl_macro,macro_metavar_expr_concat)]
        fn values() {
            let n=9u32;
            let key_red=11u32;
            macro report($x:expr) { ($x, n, stringify!($x)) }
            macro pass($x:expr, $k:ident) {{ let value=$x; (value, ${concat(key_,$k)}) }}
            let n=7u32;
            let key_red=13u32;
            let a=pass!(n + 0, red);
            let b=report!(n + 0);
        }
    ";
    let view = read(source, true);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let name = view
        .uses("lib.rs", 0, source.find(", red").expect("operand") + 2)
        .next()
        .expect("generated name");
    assert_eq!(name.step.contribution, Contribution::Combined);
    let binding = Types::new(&facts)
        .local_use(0, &name.range)
        .expect("definition site")
        .binding;
    let text = facts.files().next().expect("file").1.source();
    assert!(text[binding.end..].starts_with(b"=11u32"));
    for (at, refusal) in [
        (source.find("n + 0").expect("pass"), None),
        (source.rfind("n + 0").expect("report"), Some(Refusal::Spelling)),
    ] {
        let result = expanded_identity(
            &facts,
            "lib.rs",
            source.as_bytes(),
            at..at + 5,
            |_| Some(Level::Warn),
            || false,
        )
        .expect("typed argument")
        .expect("finding");
        assert_eq!(result.refusal, refusal);
        if refusal.is_none() {
            assert_eq!(result.finding.edits(), [(at..at + 5, "MachineApplicable", "n".into())]);
        } else {
            assert!(result.finding.edits().is_empty());
        }
    }
}

/// A template sees the definition-site local. A capture must ignore the template's same-named binding.
#[test]
fn mixed_site() {
    let source = r#"fn f() {
        let n = 7u32;
        macro_rules! outer { ($id:ident) => { (n, $id) }; }
        macro_rules! inner { ($id:ident) => {{ let n = 9u32; (n, $id) }}; }
        let n = 8u32;
        let _ = outer!(n);
        let _ = inner!(n);
    }"#;
    let view = read(source, true);
    assert_eq!(view.gaps(), &[]);
    let facts = view.facts();
    let function = facts
        .files()
        .next()
        .expect("root")
        .1
        .root()
        .child_nodes()
        .next()
        .expect("function");
    let locals = Locals::in_crate(function, &facts, 0);
    let bindings: Vec<_> = function
        .descendants()
        .filter(|n| n.kind() == N::Path && n.text() == b"n")
        .filter_map(|n| {
            let local = locals.get(locals.at(n.range().start)?)?;
            (local.name != n.range()).then(|| &n.source()[local.value.clone().expect("initializer")])
        })
        .collect();
    assert_eq!(bindings, [b"7u32", b"8u32", b"9u32", b"8u32"]);
}

/// A shorter input can select a different arm. A comment must survive even when the value stays equal.
#[test]
fn candidate_checks() {
    for (argument, expected) in [("n + 0", Refusal::Recheck), ("n /* keep */ + 0", Refusal::Comment)] {
        let source = format!(
            "macro_rules! m {{ ($id:ident) => {{ 9u32 }}; ($e:expr) => {{ $e }} }} fn f() {{ let n=7u32; let r=m!({argument}); }}"
        );
        let view = read(&source, true);
        let facts = view.facts();
        let at = source.find(argument).expect("argument");
        let compare = |level| {
            expanded_identity(
                &facts,
                "lib.rs",
                source.as_bytes(),
                at..at + argument.len(),
                |_| Some(level),
                || false,
            )
        };
        let result = compare(Level::Warn).expect("comparison").expect("finding");
        assert_eq!(result.refusal, Some(expected));
        assert!(result.finding.edits().is_empty());
        assert!(compare(Level::Allow).expect("comparison").is_none());
    }
}

/// A later call can observe the deletion through its column. An unresolved use can hide a spelling observation.
#[test]
fn incomplete_coverage() {
    for (inside, outside) in [("", "const C:u32=column!();"), ("external!(n);", "")] {
        let source = format!(
            "macro_rules! m {{ ($e:expr) => {{ $e }} }} fn f() {{ let n=7u32; let r=m!(n + 0); {inside} }} {outside}"
        );
        let view = read(&source, true);
        let facts = view.facts();
        let at = source.find("n + 0").expect("argument");
        let result = expanded_identity(
            &facts,
            "lib.rs",
            source.as_bytes(),
            at..at + 5,
            |_| Some(Level::Warn),
            || false,
        );
        if inside.is_empty() {
            let report = result.expect("comparison").expect("finding");
            assert_eq!(report.refusal, Some(Refusal::Recheck));
            assert!(report.finding.edits().is_empty());
        } else {
            assert!(matches!(result, Err(ExpressionError::Binding)));
        }
    }
}

/// The default message of an assertion prints its condition. An explicit message does not.
/// Plain forwarding of both would let the edit change the panic text of the first.
#[test]
fn assertion_message() {
    for (message, reason) in [("", Some(Refusal::Spelling)), (", \"sum\"", None)] {
        let source = format!(
            "#[rustc_builtin_macro(assert)] macro_rules! verify {{ ($($t:tt)*) => {{}} }} \
             macro_rules! panic {{ ($($t:tt)*) => {{ loop {{}} }} }} \
             fn f() {{ let n = 7u32; verify!((n + 0) as u64 == 7{message}); }}"
        );
        let view = read(&source, true);
        assert_eq!(view.gaps(), &[]);
        let facts = view.facts();
        let at = source.find("n + 0").expect("input");
        let result = expanded_identity(
            &facts,
            "lib.rs",
            source.as_bytes(),
            at..at + 5,
            |_| Some(Level::Warn),
            || false,
        )
        .expect("checked")
        .expect("finding");
        assert_eq!(result.refusal, reason);
        let tree = facts.files().next().expect("file").1;
        let text = view
            .uses("lib.rs", 0, at)
            .find(|c| c.step.contribution == Contribution::Combined)
            .map(|c| &tree.source()[c.range]);
        if reason.is_some() {
            assert_eq!(text, Some(&b"\"assertion failed: (n + 0) as u64 == 7\""[..]));
            assert!(result.finding.edits().is_empty());
        } else {
            assert_eq!(text, None);
            assert_eq!(result.finding.edits(), [(at..at + 5, "MachineApplicable", "n".into())]);
        }
    }
}
