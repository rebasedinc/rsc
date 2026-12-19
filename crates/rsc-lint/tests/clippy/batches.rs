//! Independent facts from the declarations in each fixture. No compiler output enters the native predicates.

use rsc_lint::clippy::{SourceMatch, calls, casts, conversions, macros, types};
use rsc_syntax::{Edition, NodeKind as N, SyntaxNode};

use super::{batches, source_finding, spelling::Finding};

fn compare(source: &str, expected: &[Finding], collect: impl Fn(SyntaxNode<'_>) -> Vec<SourceMatch<'static>>) {
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse(source.as_bytes(), edition);
        assert_eq!(tree.diagnostics(), &[]);
        let actual = collect(tree.root()).into_iter().map(source_finding).collect::<Vec<_>>();
        assert_eq!(actual, expected, "{edition:?}");
    }
}

fn text(node: SyntaxNode<'_>) -> &str {
    str::from_utf8(node.text()).expect("UTF-8 fixture")
}

fn cast_inputs(node: SyntaxNode<'_>) -> (casts::Operand<'_>, &str) {
    use casts::Operand::{Constructor, Extremum, Function, Nan, Value, Variant};
    let input = text(node.child_nodes().next().expect("operand"));
    let operand = match input {
        "s" | "s.abs()" => Value("i32"),
        "t" => Value("u32"),
        "b" | "a" => Value("u8"),
        "d" => Value("f64"),
        "f32::NAN" => Nan("f32"),
        "'A'" | "'B'" => Value("char"),
        "0" => Value("i32"),
        "r" | "&n" => Value("&u8"),
        "p" | "bytes.as_ptr()" => Value("*const u8"),
        "q" => Value("*const u32"),
        "wide" => Value("*const [u32]"),
        "item" | "f" => Function,
        "Data::Item" => Constructor,
        "u16::max" => Extremum("u16"),
        "Code::Low" => Variant(255),
        "Code::High" => Variant(256),
        "std::slice::from_raw_parts(p, len)" => Value("&[u8]"),
        other => return (Value(other), ""),
    };
    let target = match text(node.child_nodes().nth(2).expect("target")) {
        "_" => "u32",
        "*const _" => "*const u8",
        explicit => explicit,
    };
    (operand, target)
}

fn cast_body(root: SyntaxNode<'_>, selected: impl Fn(&'static str) -> bool) -> Vec<SourceMatch<'static>> {
    let mut out = Vec::new();
    for item in root.child_nodes().filter(|n| n.kind() == N::Item) {
        // The body pass examines all uses of each local before the expression pass.
        for statement in item
            .descendants()
            .filter(|n| n.kind() == N::Statement && n.text().starts_with(b"let ") && !n.text().starts_with(b"let _"))
        {
            let ty = statement
                .child_nodes()
                .find(|n| n.kind() == N::Type)
                .expect("binding type");
            let hit = if statement.text().starts_with(b"let a:") {
                casts::binding(ty, 7, &[Some("i32")])
            } else {
                casts::binding(ty, 8, &[None, Some("i32")])
            };
            out.extend(hit.filter(|m| selected(m.rule)));
        }
        for node in item.descendants() {
            let inputs = if node.kind() == N::Binary {
                cast_inputs(node)
            } else if rsc_analysis::method_name(node) == Some("cast") {
                (casts::Operand::Value("*const u8"), "*const u32")
            } else {
                continue;
            };
            out.extend(casts::check(node, inputs.0, inputs.1, 64, &selected).expect("cast facts"));
        }
    }
    out
}

/// Preserve independent cast warnings, width boundaries and the binding pass. A second use can invalidate the edit.
/// Disabling the borrow warning restores a reference warning on the same expression.
#[test]
fn casts() {
    let expected = batches::casts(true);
    compare(batches::CASTS, &expected, |root| cast_body(root, |_| true));
    let mut only: Vec<_> = expected
        .into_iter()
        .filter(|m| m.rule == "clippy::ref_as_ptr")
        .collect();
    let start = batches::CASTS.find("&n as *const u8").expect("borrow");
    let span = start..start + "&n as *const u8".len();
    only.insert(
        1,
        Finding {
            rule: "clippy::ref_as_ptr",
            range: span.clone(),
            message: "reference as raw pointer".into(),
            advice: None,
            related: None,
            edits: vec![(span, "MachineApplicable", "std::ptr::from_ref::<u8>(&n)".into())],
        },
    );
    compare(batches::CASTS, &only, |root| {
        cast_body(root, |rule| rule == "clippy::ref_as_ptr")
    });
}

/// A type annotation, compatible element layout or lazy closure must not produce the corresponding transmute warning.
/// A null reference must retain both warnings without suggesting an unchecked dereference.
#[test]
fn conversions() {
    use conversions::Layout::{RustStruct, Scalar, Unsigned, Vector};
    compare(batches::CONVERSIONS, &batches::conversions(true), |root| {
        let mut out = Vec::new();
        for parent in root.descendants() {
            for call in parent
                .child_nodes()
                .filter(|n| n.kind() == N::Postfix && n.text().starts_with(b"transmute"))
            {
                let path = call.child_nodes().next().expect("callee");
                let (from, to) = if let Some(params) = path.child_nodes().next() {
                    let mut types = params.child_nodes().map(text);
                    let from = types.next().expect("source");
                    let to = types.next().expect("target");
                    (from, if to == "NonZeroU32" { "NonZero<u32>" } else { to })
                } else {
                    ("u32", "i32")
                };
                let layout = match (from, to) {
                    ("Vec<u8>", "Vec<u32>") => Vector((1, 1), (4, 4)),
                    ("Pair", "u32") => RustStruct(2),
                    ("u8", "Bit") => Unsigned(255, 1),
                    _ => Scalar,
                };
                out.extend(conversions::check(call, parent, from, to, layout).expect("transmute facts"));
            }
        }
        out
    });
}

/// Keep private and exported types distinct. A vector at the size threshold must keep its boxes.
/// The return error span stops before the body. A parameter change uses the whole declaration.
#[test]
fn types() {
    let limits = types::Limits {
        avoid_breaking_exported_api: true,
        complexity: 250,
        vec_box: 4096,
    };
    compare(batches::TYPES, &batches::types(true), |root| {
        let mut out = Vec::new();
        for item in root.child_nodes().filter(|n| n.kind() == N::Item) {
            let exported = item.text().starts_with(b"pub ");
            for field in item.child_nodes().filter(|n| n.kind() == N::Field) {
                let ty = field.child_nodes().find(|n| n.kind() == N::Type).expect("type");
                let size = match text(ty) {
                    "Vec<Box<u8>>" => Some(1),
                    "Vec<Box<[u8; 4096]>>" => Some(4096),
                    _ => None,
                };
                out.extend(limits.check(ty, exported, size).expect("field type"));
            }
            if item.child_nodes().any(|n| n.kind() == N::Block) {
                out.extend(limits.signature(item, exported).expect("function"));
            }
            for call in item
                .descendants()
                .filter(|n| n.kind() == N::Postfix && n.text().starts_with(b"Mutex::new("))
            {
                let value = call.child_nodes().nth(1).expect("initial value");
                let ty = match text(value) {
                    "false" => "bool",
                    "0usize" => "usize",
                    "0i32" => "i32",
                    _ => "String",
                };
                out.extend(types::mutex(call, ty).expect("mutex"));
            }
        }
        out
    });
}

/// `ptr_arg` keeps a `&Vec` that the body uses as a `Vec`: in a `for` loop, as an argument or as a field value (ipnet,
/// wasm-bindgen). An index and a slice method work on the slice. With a lifetime in the element type, only an index,
/// `len`, `is_empty` and `as_ptr` do (fancy-regex): the pinned rule compares the use with a type of bound lifetimes.
/// A function pointer of another ABI adds nothing to `type_complexity` (libgit2-sys), as the pinned visitor counts
/// only `fn` of the Rust ABI.
#[test]
fn type_uses() {
    let limits = types::Limits {
        avoid_breaking_exported_api: true,
        complexity: 250,
        vec_box: 4096,
    };
    let source = "fn a(v: &Vec<u8>) -> usize {\n    v[0] as usize + v.len()\n}\nfn b(v: &Vec<u8>) {\n    for x in v {\n        g(x);\n    }\n}\nfn c(v: &Vec<u8>) {\n    g(v);\n}\nstruct S {\n    f: Option<extern \"C\" fn(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)>,\n    r: Option<fn(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)>,\n}\nfn d(v: &Vec<&str>) -> usize {\n    v.len() + v.iter().count()\n}\nfn e(v: &Vec<&str>) -> usize {\n    v.len()\n}\nfn h(v: &Vec<u8>) -> W {\n    W { t: v }\n}\nstruct Tok<'a>(&'a u8);\nfn k(v: &Vec<Tok>) -> usize {\n    v.iter().count()\n}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), Edition::E2021);
    let mut rules = Vec::new();
    for item in tree.root().child_nodes().filter(|n| n.kind() == N::Item) {
        if item.child_nodes().any(|n| n.kind() == N::Block) {
            rules.extend(limits.signature(item, false).expect("function"));
        }
        for field in item.child_nodes().filter(|n| n.kind() == N::Field) {
            let ty = field.child_nodes().find(|n| n.kind() == N::Type).expect("type");
            rules.extend(limits.check(ty, false, None).expect("field type"));
        }
    }
    let found: Vec<_> = rules
        .iter()
        .map(|hit| (hit.rule, source.get(hit.range.clone()).unwrap_or_default()))
        .collect();
    assert_eq!(
        found,
        [
            ("clippy::ptr_arg", "&Vec<u8>"),
            (
                "clippy::type_complexity",
                "Option<fn(Vec<u8>, Vec<u8>, Vec<u8>, Vec<u8>)>"
            ),
            ("clippy::ptr_arg", "&Vec<&str>"),
        ]
    );
}

fn origin(call: SyntaxNode<'_>) -> calls::Origin {
    use calls::Origin;
    let first = call
        .descendants()
        .find(|n| matches!(n.kind(), N::Path | N::Literal))
        .expect("root");
    match text(first) {
        "local" => Origin::Local,
        "bytes" => Origin::Integer,
        "kind" => Origin::FileType,
        "result" => Origin::Result,
        "value" => Origin::Option,
        "s" | "\"string\"" => Origin::Str,
        "buf" => Origin::String,
        "c" => Origin::Char,
        "mem::forget" => Origin::Drop,
        "mem::size_of_val" if call.child_nodes().nth(1).is_some_and(|arg| arg.kind() == N::Prefix) => Origin::DoubleRef,
        "list" if call.method_receiver().and_then(rsc_analysis::method_name) == Some("collect") => Origin::Strings,
        "a" | "list" | "values" | "it" | "results" | "r" => Origin::Sequence,
        _ => Origin::Standard,
    }
}

fn calls_in(root: SyntaxNode<'_>, enabled: impl Fn(&'static str) -> bool) -> Vec<SourceMatch<'static>> {
    root.descendants()
        .filter(|node| matches!(node.kind(), N::Postfix | N::Binary))
        .flat_map(|node| calls::check(node, origin(node), &enabled).expect("standard selection"))
        .collect()
}

/// Preserve overlapping method warnings. Exclude same-named local methods and nonidentity closures.
/// An endian alternative is available only while its selector is disabled.
#[test]
fn calls() {
    let expected = batches::calls(true);
    compare(batches::CALLS, &expected, |root| calls_in(root, |_| true));
    for (index, alternatives) in [
        ["to_ne_bytes", "to_le_bytes"],
        ["to_ne_bytes", "to_be_bytes"],
        ["to_le_bytes", "to_be_bytes"],
    ]
    .into_iter()
    .enumerate()
    {
        let hit = &expected[index];
        let rule = hit.rule;
        let only = Finding {
            rule,
            range: hit.range.clone(),
            message: hit.message.clone(),
            related: None,
            advice: None,
            edits: alternatives
                .into_iter()
                .map(|s| (hit.range.clone(), "MaybeIncorrect", s.to_owned()))
                .collect(),
        };
        compare(batches::CALLS, &[only], |root| calls_in(root, |r| r == rule));
    }
}

/// Keep every multipart edit in the original file. A shadowed macro, a message or an embedded newline changes the result.
#[test]
fn macros() {
    compare(batches::MACROS, &batches::macros(true), |root| {
        let local = batches::MACROS.find("macro_rules! todo").expect("shadow");
        root.descendants()
            .filter(|n| n.kind() == N::Expression)
            .flat_map(|node| macros::check(node, node.range().start < local).expect("standard macro"))
            .collect()
    });
}

/// A whole-expression proposal must retain an intervening comment. Suppressing the warning would hide the defect.
#[test]
fn comments() {
    let source = "fn f(n:u8,s:&str){ let _ = n /*unit*/ as u16; let _ = s./*owned*/to_string(); dbg!(/*trace*/n); }";
    let expected = [
        (
            "n /*unit*/ as u16",
            "clippy::cast_lossless",
            "casts from `u8` to `u16` can be expressed infallibly using `From`",
        ),
        (
            "s./*owned*/to_string()",
            "clippy::str_to_string",
            "`to_string()` called on a `&str`",
        ),
        (
            "dbg!(/*trace*/n)",
            "clippy::dbg_macro",
            "the `dbg!` macro is intended as a debugging tool",
        ),
    ]
    .map(|(part, rule, message)| {
        let start = source.find(part).expect("expression");
        Finding {
            rule,
            range: start..start + part.len(),
            message: message.into(),
            advice: None,
            related: None,
            edits: vec![],
        }
    });
    compare(source, &expected, |root| {
        let mut out = Vec::new();
        for node in root.descendants() {
            match node.kind() {
                N::Binary => out.extend(
                    casts::check(node, casts::Operand::Value("u8"), "u16", 64, |rule| {
                        rule == "clippy::cast_lossless"
                    })
                    .expect("cast"),
                ),
                N::Postfix => out.extend(calls::check(node, calls::Origin::Str, |_| true).expect("string call")),
                N::Expression => out.extend(macros::check(node, true).expect("debug expression")),
                _ => {}
            }
        }
        out
    });
}

/// A package limit can change independently of syntax. Equality must not trigger either threshold warning.
#[test]
fn limits() {
    let tree = rsc_syntax::parse(b"struct S(Vec<Box<u8>>);", Edition::E2024);
    assert_eq!(tree.diagnostics(), &[]);
    let ty = tree.root().descendants().find(|n| n.kind() == N::Type).expect("field");
    let limits = types::Limits {
        avoid_breaking_exported_api: true,
        complexity: 60,
        vec_box: 1,
    };
    let check = |settings: types::Limits, exported| {
        settings
            .check(ty, exported, Some(1))
            .expect("sized field")
            .map(|hit| (hit.rule, hit.range))
    };
    assert_eq!(check(limits, false), None);
    let large = types::Limits { vec_box: 2, ..limits };
    assert_eq!(check(large, false), Some(("clippy::vec_box", 9..21)));
    assert_eq!(check(large, true), None);
    assert_eq!(
        check(
            types::Limits {
                avoid_breaking_exported_api: false,
                ..large
            },
            true
        ),
        Some(("clippy::vec_box", 9..21))
    );
    assert_eq!(
        check(
            types::Limits {
                complexity: 59,
                ..large
            },
            false
        ),
        Some(("clippy::type_complexity", 9..21))
    );
}

/// Equal element layouts must stay silent. A parent from another file must not supply annotation or guard facts.
#[test]
fn layouts() {
    use conversions::Layout::Vector;
    let bytes = b"fn f(v:Vec<u8>){unsafe {let _ = transmute::<Vec<u8>, Vec<i8>>(v);}}";
    let tree = rsc_syntax::parse(bytes, Edition::E2024);
    let copy = bytes.to_vec();
    let other = rsc_syntax::parse(&copy, Edition::E2024);
    let call = tree
        .root()
        .descendants()
        .find(|n| n.kind() == N::Postfix)
        .expect("call");
    for (file, same) in [(&tree, true), (&other, false)] {
        assert_eq!(file.diagnostics(), &[]);
        let parent = file
            .root()
            .descendants()
            .find(|n| n.kind() == N::Statement && n.text().starts_with(b"let "))
            .expect("binding");
        let actual = conversions::check(call, parent, "Vec<u8>", "Vec<i8>", Vector((1, 1), (1, 1)))
            .map(|hits| hits.into_iter().map(source_finding).collect::<Vec<_>>());
        assert_eq!(actual, if same { Ok(vec![]) } else { Err(call.range()) });
    }
}
