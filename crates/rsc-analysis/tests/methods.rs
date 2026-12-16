//! Independent expectations for method selection and adjustment order.

use rsc_analysis::{Adjustments, Analysis, Base, Deref, Input, Method, Missing, Module, Owner, Receiver};
use rsc_syntax::{Edition, SyntaxNode, SyntaxTree, parse};

fn input<'a>(tree: &'a SyntaxTree<'a>) -> Input<'a> {
    Input {
        unit: b"lib",
        context: b"stock",
        tree,
    }
}

fn calls<'a>(tree: &'a SyntaxTree<'a>) -> impl Iterator<Item = SyntaxNode<'a>> {
    tree.root().descendants().filter(|n| n.method_receiver().is_some())
}

/// A same-width alias edit can change dispatch without moving the call.
/// Reject old nodes, new compiler inputs and another unit, even when their source bytes match.
#[test]
fn alias_change() {
    let source = "struct Local; impl Local { fn get(&self, _: usize) {} }
type Inner = [i32]; type Receiver = Inner;
fn read(s: &Receiver) { let _ = s.get(0); }";
    let changed = source.replace("= Inner", "= Local");
    let before = parse(source.as_bytes(), Edition::E2024);
    let after = parse(changed.as_bytes(), Edition::E2024);
    let old = input(&before);
    let new = input(&after);
    let facts = Analysis::new(old).unwrap();
    let methods = facts.methods(old).unwrap();
    let call = calls(&before).next().unwrap();
    let revised = calls(&after).next().unwrap();
    let adjustments = Adjustments {
        dereferences: 1,
        overloaded: None,
    };
    let slice = Method {
        receiver: Receiver {
            base: Base::Slice("i32"),
            references: 1,
        },
        owner: Owner::Slice,
        adjustments,
    };
    assert_eq!(methods.resolve(call), Ok(slice));
    assert_eq!(methods.replacement(call, "first"), Ok(slice));
    for request in [
        new,
        Input { unit: b"test", ..old },
        Input {
            context: b"other compiler",
            ..old
        },
    ] {
        assert_eq!(facts.methods(request).unwrap_err(), Missing::Stale);
    }
    assert_eq!(methods.resolve(revised), Err(Missing::Stale));
    assert_eq!(methods.replacement(revised, "first"), Err(Missing::Stale));
    let next = Analysis::new(new).unwrap();
    let current = next.methods(new).unwrap();
    assert_eq!(
        current.resolve(revised),
        Ok(Method {
            receiver: Receiver {
                base: Base::Struct(0),
                references: 1
            },
            owner: Owner::Inherent {
                implementation: source.find("impl Local").unwrap(),
                definition: source.find("fn get").unwrap()
            },
            adjustments,
        })
    );
    assert_eq!(current.replacement(revised, "first"), Err(Missing::Method));
    assert_eq!(facts.methods(old).unwrap().resolve(call), Ok(slice));
}

/// Inherent methods win at the same receiver type. A closer trait can win only for the replacement.
/// Treating every shared reference as the same receiver loses the first dereference.
#[test]
fn competing_references() {
    let src = "trait Read { fn get(self, k: usize) -> u32; }
impl Read for &[i32] { fn get(self, _: usize) -> u32 { 5 } }
trait Head { fn first(self) -> u32; }
impl Head for &&[i32] { fn first(self) -> u32 { 4 } }
fn nested(s: &&[i32]) { let _ = s.get(0); }";
    let tree = parse(src.as_bytes(), Edition::E2024);
    let facts = Analysis::new(input(&tree)).unwrap();
    let methods = facts.methods(input(&tree)).unwrap();
    let call = calls(&tree).next().unwrap();
    let receiver = Receiver {
        base: Base::Slice("i32"),
        references: 2,
    };
    assert_eq!(
        methods.resolve(call),
        Ok(Method {
            receiver,
            owner: Owner::Slice,
            adjustments: Adjustments {
                dereferences: 2,
                overloaded: None
            },
        })
    );
    assert_eq!(
        methods.replacement(call, "first"),
        Ok(Method {
            receiver,
            owner: Owner::Trait {
                implementation: src.find("impl Head").unwrap(),
                definition: src.find("fn first").unwrap()
            },
            adjustments: Adjustments {
                dereferences: 1,
                overloaded: None
            },
        })
    );
}

/// Vec borrows a slice for get and first, but has its own len. A renamed deque can hide the prelude Vec.
/// Resolving by spelling would attach a slice adjustment to the deque and select the wrong replacement.
#[test]
fn collection_receivers() {
    let source = b"
type List = Vec<i32>;
fn nested(s: &&List) { let _ = s.get(0); }
mod queue {
    use std::collections::VecDeque as Vec;
    fn item(s: &Vec<i32>) { let _ = s.get(0); }
}";
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        let facts = Analysis::new(input(&tree)).unwrap();
        let methods = facts.methods(input(&tree)).unwrap();
        let mut calls = calls(&tree);
        let get = calls.next().unwrap();
        let vector = Method {
            receiver: Receiver {
                base: Base::Vec("i32"),
                references: 2,
            },
            owner: Owner::Slice,
            adjustments: Adjustments {
                dereferences: 2,
                overloaded: Some(Deref::Vec),
            },
        };
        assert_eq!(methods.resolve(get), Ok(vector));
        assert_eq!(methods.replacement(get, "first"), Ok(vector));
        let direct = Adjustments {
            dereferences: 1,
            overloaded: None,
        };
        assert_eq!(
            methods.replacement(get, "len"),
            Ok(Method {
                owner: Owner::Vec,
                adjustments: Adjustments {
                    dereferences: 2,
                    overloaded: None
                },
                ..vector
            })
        );
        let get = calls.next().unwrap();
        let deque = Method {
            receiver: Receiver {
                base: Base::VecDeque("i32"),
                references: 1,
            },
            owner: Owner::VecDeque,
            adjustments: direct,
        };
        assert_eq!(methods.resolve(get), Ok(deque));
        assert_eq!(methods.replacement(get, "front"), Ok(deque));
        assert_eq!(methods.replacement(get, "first"), Err(Missing::Method));
    }
}

/// An imported trait, a hidden implementation or a conditional declaration can change method selection.
/// Refuse the scope even when the unexpanded call looks like ordinary slice access.
#[test]
fn incomplete_scope() {
    for prefix in [
        "use crate::external::*;",
        "use crate::collections::VecDeque;",
        "use std::collections::*;",
        "use std::collections::{VecDeque, HashSet};",
        "use std::{vec::Vec, collections::*};",
        "use std::{vec::Vec as V, collections::VecDeque as V};",
        "mod api { pub struct Vec; } use crate::api::{Vec};",
        "mod api { pub use std::vec::Vec; } use crate::api::{Vec, Hidden};",
        "use std::collections::VecDeque as V; use std::vec::Vec as V;",
        "use std::vec::Vec as std;",
        "use std::vec::Vec as _;",
        "mod external;",
        "mod a { pub use crate::b::V; } mod b { pub use crate::a::V; }",
        "struct Local; fn hidden() { impl Local { fn first(&self) {} } }",
        "#[cfg(any())] struct Shadow;",
        "#[cfg(test)] use crate::hidden::Candidate;",
        "#[cfg(test)] use std::ops::Deref;",
        "#[cfg_attr(test, cfg(any()))] use std::vec::Vec;",
        "macro_rules! add { () => {} } add!();",
        "mod std {}",
    ] {
        let source = format!("{prefix} fn f(s: &[i32]) {{ let _ = s.get(0); }}");
        let tree = parse(source.as_bytes(), Edition::E2024);
        assert_eq!(Analysis::new(input(&tree)).unwrap_err(), Missing::Scope, "{prefix}");
    }
}

/// A local binding can hide the parameter. A mutable receiver or a type parameter can select another method.
/// A partial analysis must preserve the proved call before shadowing and leave the later calls unresolved.
#[test]
fn binding_scope() {
    let tree = parse(
        b"
struct Own;
impl Own { fn get(&self, _: usize) -> usize { 42 } }
fn shadow(s: &[i32]) -> usize {
    let _ = s.get(0);
    let s = Own;
    s.get(0)
}
fn mutable(s: &mut [i32]) { let _ = s.get(0); }
fn generic<T>(s: &[T]) { let _ = s.get(0); }
",
        Edition::E2024,
    );
    let facts = Analysis::new(input(&tree)).unwrap();
    let methods = facts.methods(input(&tree)).unwrap();
    let selected = calls(&tree)
        .map(|c| methods.resolve(c).map(|m| m.owner))
        .collect::<Vec<_>>();
    assert_eq!(
        selected,
        [
            Ok(Owner::Slice),
            Err(Missing::Receiver),
            Err(Missing::Receiver),
            Err(Missing::Receiver)
        ]
    );
}

/// An unmodeled inherent method can take priority over a visible trait. Never select the trait by elimination.
/// A statement can span exactly its tail call. Only the call has method facts.
#[test]
fn unsupported_method() {
    let tree = parse(
        b"
trait Other { fn split_first(self) -> bool; }
impl Other for &[i32] { fn split_first(self) -> bool { false } }
fn split(s: &[i32]) { let _ = s.split_first(); }
fn read(s: & [ /* element */ i32 ]) -> Option<&i32> { s.get(0) }
",
        Edition::E2024,
    );
    let facts = Analysis::new(input(&tree)).unwrap();
    let methods = facts.methods(input(&tree)).unwrap();
    let mut calls = calls(&tree);
    assert_eq!(methods.resolve(calls.next().unwrap()), Err(Missing::Method));
    let get = calls.next().unwrap();
    assert_eq!(methods.resolve(get).unwrap().owner, Owner::Slice);
    assert_eq!(methods.replacement(get, "split_first"), Err(Missing::Method));
    let statement = tree
        .root()
        .descendants()
        .find(|n| n.kind() == rsc_syntax::NodeKind::Statement && n.range() == get.range())
        .unwrap();
    assert_eq!(methods.resolve(statement), Err(Missing::Method));
}

/// The same byte range can name a byte iterator or a local method. A stale call or an in-scope
/// extension cannot prove standard iterator dispatch.
#[test]
fn iterator_binding_revision() {
    use rsc_analysis::Sequence;
    let src = "struct Own; impl Own { fn bytes(&self) -> &Self {self} fn count(&self) {} }
fn sample(s:&str) { s.bytes().count(); }";
    let change = src.replace("&str", "&Own");
    let original = parse(src.as_bytes(), Edition::E2024);
    let changed = parse(change.as_bytes(), Edition::E2024);
    let facts = Analysis::new(input(&original)).unwrap();
    let methods = facts.methods(input(&original)).unwrap();
    let old = calls(&original).next().unwrap();
    let new = calls(&changed).next().unwrap();
    assert_eq!(old.range(), new.range());
    assert_eq!(methods.iteration(old).unwrap().sequence, Sequence::Bytes);
    assert_eq!(methods.iteration(new).unwrap_err(), Missing::Stale);
    let facts = Analysis::new(input(&changed)).unwrap();
    let current = facts.methods(input(&changed)).unwrap();
    assert_eq!(current.iteration(new).unwrap().sequence, Sequence::Local);
    let shadow = parse(
        b"trait Iterator { fn skip(self, n:usize); }
fn read(s:impl Iterator) { s.skip(0); }",
        Edition::E2024,
    );
    let facts = Analysis::new(input(&shadow)).unwrap();
    let call = calls(&shadow).next().unwrap();
    assert_eq!(
        facts.methods(input(&shadow)).unwrap().iteration(call).unwrap_err(),
        Missing::Receiver
    );
}

/// A grouped reexport can give a deque the name Vec after its use. Bind each name in its own module.
/// The two receivers must still select front and first respectively.
#[test]
fn grouped_collection_imports() {
    let source = b"
use crate::api::{Queue as Vec, Buffer};
fn queue(s: &Vec<i32>) { let _ = s.get(0); }
fn list(s: &Buffer<i32>) { let _ = s.get(0); }
pub mod api {
    pub use std::{collections::{VecDeque as Queue}, vec::Vec as Buffer,};
}
mod local {
    use std::collections::{VecDeque as Buffer};
    fn read(s: &Buffer<i32>) { let _ = s.get(0); }
}";
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        let facts = Analysis::new(input(&tree)).unwrap();
        let methods = facts.methods(input(&tree)).unwrap();
        let selected = calls(&tree)
            .map(|call| {
                let method = methods.resolve(call).unwrap();
                let name = if method.owner == Owner::VecDeque {
                    "front"
                } else {
                    "first"
                };
                assert_eq!(methods.replacement(call, name), Ok(method));
                (method.owner, method.adjustments.overloaded)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            selected,
            [
                (Owner::VecDeque, None),
                (Owner::Slice, Some(Deref::Vec)),
                (Owner::VecDeque, None)
            ]
        );
    }
}

/// The same byte offsets in two child files can select different methods. Resolve the entire chain
/// before exposing calls. A changed public alias must also change an unchanged importing file.
#[test]
fn linked_collections() {
    let src = "pub mod read; pub mod other; pub mod api; pub mod storage;
pub mod facade { pub(crate) use crate::api::{Items as List}; }";
    let read = b"use crate::facade::List; fn f(s: &List<i32>) { s.get(0); }";
    let other = b"use std::vec::Vec as V;  fn f(s: &V   <i32>) { s.get(0); }";
    for edition in [Edition::E2021, Edition::E2024] {
        let root = parse(src.as_bytes(), edition);
        let a = parse(read, edition);
        let b = parse(other, edition);
        let api = parse(b"pub(crate) use crate::storage::Value as Items;", edition);
        let get = calls(&a).next().unwrap();
        let same = calls(&b).next().unwrap();
        assert_eq!(same.range(), get.range());
        for (origin, expected, replacement) in [
            ("pub use std::collections::VecDeque as Value;", Owner::VecDeque, "front"),
            ("pub use std::vec::Vec as Value;", Owner::Slice, "first"),
        ] {
            let storage = parse(origin.as_bytes(), edition);
            let modules =
                [("read", &a), ("other", &b), ("api", &api), ("storage", &storage)].map(|(name, tree)| Module {
                    parent: 0,
                    declaration: src.find(&format!("pub mod {name}")).unwrap(),
                    tree,
                });
            let mut owners = Vec::new();
            Analysis::linked(
                input(&root),
                &modules,
                |_| None,
                |index, node, methods| {
                    for call in node.descendants().filter(|n| n.method_receiver().is_some()) {
                        let found = methods.resolve(call).unwrap();
                        owners.push((index, found.owner));
                        let name = if index == 1 { replacement } else { "first" };
                        assert_eq!(methods.replacement(call, name), Ok(found));
                        assert_eq!(
                            methods.resolve(if index == 1 { same } else { get }),
                            Err(Missing::Stale)
                        );
                    }
                },
            )
            .unwrap();
            assert_eq!(owners, [(1, expected), (2, Owner::Slice)]);
        }
    }
}

/// A missing, mislinked or unsupported child can hide a declaration. No earlier file may supply
/// a result when validation fails later in the module set.
#[test]
fn incomplete_module_set() {
    let root = parse(b"mod a; fn f(s: &[u8]) { s.get(0); }", Edition::E2024);
    let child = parse(b"mod b;", Edition::E2024);
    let leaf = parse(b"", Edition::E2024);
    let extra = parse(b"fn extra() {}", Edition::E2024);
    let other = parse(b"", Edition::E2021);
    let conditional = parse(b"#[cfg(test)] mod helper;", Edition::E2024);
    let a = Module {
        parent: 0,
        declaration: 0,
        tree: &child,
    };
    let b = Module {
        parent: 1,
        declaration: 0,
        tree: &leaf,
    };
    for (bad, reason) in [
        (vec![a], Missing::Scope),
        (vec![a, b, Module { tree: &extra, ..b }], Missing::Scope),
        (vec![a, Module { parent: 2, ..b }], Missing::Scope),
        (vec![a, Module { declaration: 1, ..b }], Missing::Scope),
        (
            vec![
                a,
                Module {
                    tree: &conditional,
                    ..b
                },
            ],
            Missing::Scope,
        ),
        (vec![a, Module { tree: &other, ..b }], Missing::Input),
        (vec![a, Module { tree: &root, ..b }], Missing::Input),
    ] {
        let result = Analysis::linked(input(&root), &bad, |_| None, |_, _, _| panic!("incomplete module set"));
        assert_eq!(result, Err(reason));
    }
    let mut files = [&root, &child, &leaf].into_iter().enumerate();
    Analysis::linked(
        input(&root),
        &[a, b],
        |_| None,
        |id, node, _| {
            let (expected, tree) = files.next().unwrap();
            assert_eq!(id, expected);
            assert!(node.belongs_to(tree));
        },
    )
    .unwrap();
    assert!(files.next().is_none());
}

/// A conditional collection can hide a prelude name through a chain of reexports.
/// Leave that receiver unresolved in both configurations. A separate slice must retain its own methods.
#[test]
fn conditional_collection_import() {
    let source = br#"
use crate::api::Buffer as Vec;
mod api { pub use crate::data::Items as Buffer; }
mod data {
    #[cfg(feature = "queue")] pub use std::collections::VecDeque as Items;
    #[cfg(not(feature = "queue"))] pub use std::vec::Vec as Items;
}
fn first(s: &Vec<i32>) { s.get(0); }
fn independent(s: &[i32]) { s.get(0); }
"#;
    let tree = parse(source, Edition::E2024);
    let facts = Analysis::new(input(&tree)).unwrap();
    let methods = facts.methods(input(&tree)).unwrap();
    let mut sites = calls(&tree);
    let unknown = sites.next().unwrap();
    assert_eq!(methods.resolve(unknown), Err(Missing::Receiver));
    assert_eq!(methods.replacement(unknown, "first"), Err(Missing::Receiver));
    let independent = sites.next().unwrap();
    assert_eq!(methods.resolve(independent).unwrap().owner, Owner::Slice);
    assert_eq!(methods.replacement(independent, "first").unwrap().owner, Owner::Slice);
}

/// A grouped import can name equal leaves in different files. Losing a parent path would
/// select the deque method for a vector, or the slice method for a deque.
#[test]
fn nested_collection_paths() {
    let root = parse(
        b"mod storage; mod facade { pub mod v1 {
            pub(crate) use crate::storage::{left::Item as Queue, right::Item as Array};
        }}
        use crate::facade::v1::{Queue as Vec, Array};
        fn read(a: &Vec<i32>, b: &Array<i32>) { a.get(0); b.get(0); }",
        Edition::E2024,
    );
    let storage = parse(
        b"pub mod left; pub mod right { pub use std::vec::Vec as Item; }",
        Edition::E2024,
    );
    let left = parse(b"pub use std::collections::VecDeque as Item;", Edition::E2024);
    let modules = [(&storage, 0), (&left, 1)].map(|(tree, parent)| Module {
        parent,
        declaration: 0,
        tree,
    });
    let mut answers = Vec::new();
    Analysis::linked(
        input(&root),
        &modules,
        |_| None,
        |index, node, methods| {
            for call in node.descendants().filter(|n| n.method_receiver().is_some()) {
                let method = methods.resolve(call).unwrap();
                let name = if method.owner == Owner::VecDeque {
                    "front"
                } else {
                    "first"
                };
                assert_eq!(methods.replacement(call, name), Ok(method));
                answers.push((index, method.owner, method.adjustments.overloaded));
            }
        },
    )
    .unwrap();
    assert_eq!(
        answers,
        [(0, Owner::VecDeque, None), (0, Owner::Slice, Some(Deref::Vec))]
    );
}

/// Only an inactive import can expose the prelude again. A missing fact must keep
/// the whole group unresolved, even when another condition on the same import holds.
#[test]
fn configured_imports() {
    let tree = parse(
        br#"
#[cfg(feature = "queue")] #[cfg(test)]
use std::collections::{VecDeque as Vec, VecDeque as Queue};
fn read(s: &Vec<i32>) { s.get(0); }
"#,
        Edition::E2024,
    );
    for (queue, test, expected) in [
        (Some(true), Some(true), Ok(Owner::VecDeque)),
        (Some(false), Some(true), Ok(Owner::Slice)),
        (Some(true), None, Err(Missing::Receiver)),
        (None, Some(false), Ok(Owner::Slice)),
    ] {
        let active = |attr: SyntaxNode<'_>| match attr.text() {
            b"#[cfg(feature = \"queue\")]" => queue,
            b"#[cfg(test)]" => test,
            other => panic!("unexpected attribute {other:?}"),
        };
        let mut actual = Vec::new();
        Analysis::linked(input(&tree), &[], active, |_, _, methods| {
            let call = calls(&tree).next().unwrap();
            actual.push(methods.resolve(call).map(|m| m.owner));
        })
        .unwrap();
        assert_eq!(actual, [expected]);
    }
}

/// Two physical files can share the same bytes and syntax but have different imports.
/// Accepting a node from another view can select the method of the wrong file.
#[test]
fn shared_syntax_keeps_file_bindings_separate() {
    let syntax = rsc_syntax::OwnedRevision::new(b"fn read(s: &[i32]) { s.get(0); }".to_vec(), Edition::E2024);
    let left = syntax.tree();
    let right = syntax.tree();
    let analysis = Analysis::new(input(&left)).unwrap();
    let methods = analysis.methods(input(&left)).unwrap();
    assert_eq!(analysis.methods(input(&right)).unwrap_err(), Missing::Stale);
    assert_eq!(methods.resolve(calls(&right).next().unwrap()), Err(Missing::Stale));
}
