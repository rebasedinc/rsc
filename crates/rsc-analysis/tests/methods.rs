//! Independent expectations for method selection and adjustment order.

use rsc_analysis::{Adjustments, Analysis, Base, Deref, Input, Method, Missing, Owner, Receiver};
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
        "struct Local; fn hidden() { impl Local { fn first(&self) {} } }",
        "#[cfg(any())] struct Shadow;",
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
