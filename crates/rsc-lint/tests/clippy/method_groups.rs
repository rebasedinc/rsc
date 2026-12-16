//! Facts come from the stock declarations. Resolve the initial value independently of the expected diagnostics.

use super::{chains, source_finding, spelling::Finding};
use rsc_lint::clippy::calls::chains::{Collection, Input, Position, Resource, Sequence, Text, Value, Variant, check};
use rsc_syntax::{Edition, NodeKind as N, SyntaxNode};

fn text(node: SyntaxNode<'_>) -> &str {
    str::from_utf8(node.text()).expect("fixture text")
}

type Facts = for<'a> fn(SyntaxNode<'a>, SyntaxNode<'a>, &str) -> Input<'a>;

fn compare(source: &str, expected: &[Finding], facts: Facts) {
    let rules = expected
        .iter()
        .map(|h| h.rule)
        .collect::<std::collections::BTreeSet<_>>();
    for edition in [Edition::E2021, Edition::E2024] {
        let tree = rsc_syntax::parse(source.as_bytes(), edition);
        assert_eq!(tree.diagnostics(), &[]);
        let mut sites = Vec::new();
        for item in tree.root().child_nodes().filter(|i| i.kind() == N::Item) {
            let mut statement = None;
            for node in item.descendants() {
                match node.kind() {
                    N::Statement => {
                        statement = Some(node);
                        continue;
                    }
                    N::Postfix if node.text().ends_with(b")") => {}
                    N::Item | N::Binary | N::Prefix | N::Expression => {}
                    _ => continue,
                }
                let position = if item.text().starts_with(b"const ") {
                    Position::Constant
                } else if statement.is_some_and(|s| s.range() == node.range()) && text(item).contains("-> Option<") {
                    Position::Tail
                } else if statement.is_some_and(|s| {
                    s.range().start == node.range().start
                        && s.range().end == node.range().end + 1
                        && s.text().ends_with(b";")
                }) {
                    Position::Discarded
                } else {
                    Position::Used
                };
                let first = node
                    .descendants()
                    .find(|n| matches!(n.kind(), N::Path | N::Literal))
                    .map_or("", text);
                sites.push((node, facts(item, node, first), position));
            }
        }
        // Check every enabled subset used by the driver matrix, including a completely disabled group.
        for selected in std::iter::once(None)
            .chain(std::iter::once(Some("")))
            .chain(rules.iter().copied().map(Some))
        {
            let enabled = |rule: &str| selected.is_none_or(|r| r == rule);
            let mut wanted = expected.iter().filter(|h| enabled(h.rule));
            for &(node, input, position) in &sites {
                let found = check(node, input, position, enabled).expect("verified call facts");
                if let Some(hit) = found {
                    let actual = source_finding(hit);
                    assert_eq!(
                        Some(&actual),
                        wanted.next(),
                        "{edition:?} {selected:?} at {}",
                        text(node)
                    );
                }
            }
            assert_eq!(wanted.next(), None, "missing diagnostic on {edition:?} {selected:?}");
        }
    }
}

/// Verify constructor identity, tail position, wildcard captures and borrow adjustments.
/// A nonidentity map or an option borrowed from the caller must retain its value.
#[test]
fn variants() {
    compare(chains::VARIANTS, &chains::variants(true), |item, _, first| {
        Input::Variant(match first {
            "a" | "b" | "other" | "Some" => Variant::Option,
            "s" if text(item).contains("s: &Option") => Variant::Borrowed,
            "s" => Variant::Option,
            "text" => Variant::Reference,
            "r" => Variant::Result,
            "flag" => Variant::Bool,
            _ => return Input::Unknown,
        })
    });
}

/// Preserve independent nested repeat warnings. A changed predicate, a reversed zip or a shorter skip stays silent.
#[test]
fn adapters() {
    compare(chains::ADAPTERS, &chains::adapters(true), |item, node, first| {
        Input::Sequence(match first {
            _ if node.text().starts_with(b"[") => Sequence::Array,
            _ if node.text().starts_with(b"(0..") => Sequence::Range,
            "a" if text(item).contains("&[Option<") => Sequence::Options,
            "a" => Sequence::Numbers,
            "words" => Sequence::Strings,
            "bytes" => Sequence::Bytes,
            "m" => Sequence::Map,
            "it" => Sequence::Iterator,
            "options" => Sequence::OwnedOptions,
            "results" => Sequence::Results,
            "std::iter::repeat" => Sequence::Repeat,
            _ => return Input::Unknown,
        })
    });
}

/// A discarded drain clears the vector. Retain nested warnings for consumed drains and exclude partial ranges.
#[test]
fn containers() {
    compare(chains::CONTAINERS, &chains::containers(true), |_, node, first| {
        Input::Collection(match first {
            _ if node.text().starts_with(b"[") => Collection::Array,
            "a" | "b" => Collection::Vector("u32"),
            "v" => Collection::Vector("u8"),
            "slice" => Collection::Slice,
            "m" => Collection::BorrowedMap,
            "map" => Collection::Map,
            _ => return Input::Unknown,
        })
    });
}

/// Verify literal and split boundaries, reference depth and the pre-1.82 specialization difference.
/// A retained allocation and a conversion to a different character pattern must stay silent.
#[test]
fn textual() {
    compare(chains::TEXTUAL, &chains::textual(true), |item, node, first| {
        Input::Text(match first {
            "s" if node.kind() == N::Prefix && text(item).contains("fn borrowed") => Text::Borrowed,
            "s" | "std::str::from_utf8" => Text::Slice,
            "owned" => Text::Owned,
            "rr" if text(item).contains("fn older") => Text::DoubleRef(78),
            "rr" => Text::DoubleRef(102),
            "CStr::from_bytes_with_nul" => Text::CStr,
            s if s.starts_with('"') => Text::Slice,
            _ => return Input::Unknown,
        })
    });
}

/// Distinguish omitted truncate from explicit false. A trimmed buffer must not inherit an earlier read warning.
#[test]
fn resources() {
    compare(chains::RESOURCES, &chains::resources(true), |item, _, first| {
        Input::Resource(match first {
            "base" => Resource::Path,
            "p" => Resource::PathBuf,
            "Command::new" => Resource::Command,
            "OpenOptions::new" => Resource::OpenOptions,
            "f" => Resource::File,
            "reader" => Resource::Reader,
            "line" => Resource::Line(
                item.descendants()
                    .find(|n| rsc_analysis::method_name(*n) == Some("read_line"))
                    .expect("read"),
            ),
            "io::Error::new" | "Ipv4Addr::new" => Resource::Constructor,
            _ => return Input::Unknown,
        })
    });
}

/// Verify the target type, guard uses, expression context and private receiver convention.
/// Keep the narrowing conversion, exported method and initialized storage silent.
#[test]
fn values() {
    compare(chains::VALUES, &chains::values(true), |item, node, first| {
        Input::Value(match first {
            _ if item.text().starts_with(b"impl ") && node.kind() == N::Item => Value::Inherent,
            _ if node.text().starts_with(b"().") => Value::Unit,
            "n" => Value::Unsigned("u32"),
            "a" => Value::Vector,
            "r" => Value::RcByte,
            "cow" => Value::CowStr,
            "w" => Value::Waker,
            "s" => Value::Str,
            "b" => Value::Infallible,
            "p" => Value::Pointer,
            "q" => Value::ZeroSized,
            "value" if !node.text().starts_with(b"(*") => Value::BoxAny,
            "lock" => Value::Mutex,
            "rw" => Value::ReadOnly,
            s if s.starts_with("MaybeUninit") => Value::InitializedType,
            "NonZeroU32::new_unchecked" | "std::mem::swap" | "std::str::from_utf8" => Value::Standard,
            _ => return Input::Unknown,
        })
    });
}

fn call<'a>(root: SyntaxNode<'a>, name: &str) -> SyntaxNode<'a> {
    root.descendants()
        .find(|n| rsc_analysis::method_name(*n) == Some(name))
        .expect("fixture call")
}

/// A combined replacement can consume its own output. A multipart proposal can also delete a comment.
/// A fold can also do work that early exit would skip. Keep these warnings. Suppress them for unknown items.
#[test]
fn edits() {
    let source = br#"fn f(s: &str, a: Option<u32>, xs: &[u32]){
        s.replace('a', "bx").replace('b', "bx");
        a.map(|v| v + 1).unwrap_or(/* fallback */ 9);
        xs.iter().inspect(|x| observe(x)).fold(Some(0u32), |sum, x| sum?.checked_add(*x));
    }"#;
    let tree = rsc_syntax::parse(source, Edition::E2024);
    assert_eq!(tree.diagnostics(), &[]);
    for (name, input, rule) in [
        ("fold", Input::Sequence(Sequence::Numbers), "clippy::manual_try_fold"),
        ("replace", Input::Text(Text::Slice), "clippy::collapsible_str_replace"),
        ("unwrap_or", Input::Variant(Variant::Option), "clippy::map_unwrap_or"),
    ] {
        let node = call(tree.root(), name);
        assert!(
            check(node, Input::Unknown, Position::Used, |_| true)
                .expect("unknown item")
                .is_none()
        );
        let hit = check(node, input, Position::Used, |_| true)
            .expect("verified chain")
            .expect("warning");
        assert_eq!(hit.rule, rule);
        assert!(hit.edits().is_empty());
    }
}

/// A note about a read in a different file or a later statement would blame the wrong operation.
#[test]
fn read_origin() {
    let source = b"fn f(){ reader.read_line(&mut other); line.parse(); reader.read_line(&mut line); }";
    let tree = rsc_syntax::parse(source, Edition::E2024);
    let other = rsc_syntax::parse(b"fn g(){ r.read_line(&mut line); }", Edition::E2024);
    let parse = call(tree.root(), "parse");
    let mut reads = tree
        .root()
        .descendants()
        .filter(|n| rsc_analysis::method_name(*n) == Some("read_line"));
    let earlier = reads.next().expect("other buffer");
    assert!(
        check(parse, Input::Resource(Resource::Line(earlier)), Position::Used, |_| {
            true
        })
        .expect("other buffer")
        .is_none()
    );
    let later = reads.next().expect("later read");
    let foreign = call(other.root(), "read_line");
    for read in [later, foreign] {
        let error =
            check(parse, Input::Resource(Resource::Line(read)), Position::Used, |_| true).expect_err("stale read");
        assert_eq!(error, read.range());
    }
}

/// Rust 1.82 specialized reference formatting. The double reference stays unchanged at that exact boundary.
#[test]
fn specialization() {
    let tree = rsc_syntax::parse(chains::TEXTUAL.as_bytes(), Edition::E2021);
    let node = call(tree.root(), "to_string");
    for minor in [81, 82] {
        let hit =
            check(node, Input::Text(Text::DoubleRef(minor)), Position::Used, |_| true).expect("resolved reference");
        assert_eq!(hit.is_some(), minor == 81);
    }
}
