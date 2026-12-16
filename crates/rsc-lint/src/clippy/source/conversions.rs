//! Compare resolved `core::mem::transmute` calls. A caller must supply verified types and layout facts.
//! No comparison authorizes a write or the execution of an unsafe expression.

use super::{MACHINE, REVIEW, SourceMatch, UNSPECIFIED, text};
use rsc_analysis::method_name;
use rsc_syntax::{NodeKind as N, SyntaxNode};
use std::ops::Range;

/// Layout information beyond the canonical spelling of the two types.
#[derive(Clone, Copy, Debug)]
pub enum Layout {
    /// Neither side has a collection or aggregate layout to inspect.
    Scalar,
    /// Vector element size and alignment in bytes, before and after the conversion.
    Vector((u64, u64), (u64, u64)),
    /// Number of nonzero-sized fields in a source struct with Rust representation.
    RustStruct(usize),
    /// Upper bounds, inclusive, of two zero-based scalar validity ranges.
    Unsigned(u128, u128),
}

/// Compare one direct call with an authored argument. The caller resolves standard items and all type names.
/// Supply the immediate parent. An explicit binding or return type can constrain an unannotated call.
/// For a conditional conversion, pass the resolved boolean method, after peeling transparent blocks.
///
/// # Errors
/// Return the invalid call range for an absent type, invalid source bytes or malformed argument list.
pub fn check(
    call: SyntaxNode<'_>,
    parent: SyntaxNode<'_>,
    from: &str,
    to: &str,
    layout: Layout,
) -> Result<Vec<SourceMatch<'static>>, Range<usize>> {
    let range = call.range();
    let mut parts = call.child_nodes();
    let (Some(path), Some(argument), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(range);
    };
    if call.kind() != N::Postfix
        || path.kind() != N::Path
        || from.is_empty()
        || to.is_empty()
        || !std::ptr::eq(parent.source(), call.source())
        || !parent.range().contains(&range.start)
        || range.end > parent.range().end
    {
        return Err(range);
    }
    let arg = text(argument)?;
    let hit = |rule, message: &'static str| SourceMatch::new(rule, range.clone(), message);
    let named = |rule, message: String| SourceMatch::new(rule, range.clone(), message);
    let mut out = Vec::new();
    let ptr = |ty: &str| ty.starts_with("*const ") || ty.starts_with("*mut ");
    if from == to {
        out.push(named(
            "clippy::useless_transmute",
            format!("transmute from a type (`{from}`) to itself"),
        ));
    } else if matches!(from, "f32" | "f64" | "char") && (ptr(to) || to.starts_with('&')) {
        out.push(named(
            "clippy::wrong_transmute",
            format!("transmute from a `{from}` to a pointer"),
        ));
    } else if from.strip_prefix("*const ").or_else(|| from.strip_prefix("*mut ")) == Some(to) {
        out.push(named(
            "clippy::crosspointer_transmute",
            format!("transmute from a type (`{from}`) to the type that it points to (`{to}`)"),
        ));
    } else if from == "u8" && to == "bool" {
        out.push(
            hit("clippy::transmute_int_to_bool", "transmute from a `u8` to a `bool`")
                .replace(UNSPECIFIED, format!("{arg} != 0")),
        );
    } else if to.strip_prefix("NonZero<").and_then(|t| t.strip_suffix('>')) == Some(from) {
        // A checked construction needs a proof of nonzero input or a decision about failure.
        out.push(named(
            "clippy::transmute_int_to_non_zero",
            format!("transmute from a `{from}` to a `{to}`"),
        ));
    } else if (from, to) == ("&[u8]", "&str") {
        out.push(
            hit("clippy::transmute_bytes_to_str", "transmute from a `&[u8]` to a `&str`")
                .replace(REVIEW, format!("str::from_utf8({arg}).unwrap()")),
        );
    } else if to.starts_with("fn(") && matches!(arg, "0" | "std::ptr::null()") {
        out.push(hit(
            "clippy::transmute_null_to_fn",
            "transmuting a known null pointer into a function pointer",
        ));
    } else if ptr(from) {
        if to.starts_with('&') {
            if matches!(arg, "std::ptr::null()" | "core::ptr::null()") {
                out.push(hit(
                    "clippy::transmuting_null",
                    "transmuting a known null pointer into a reference",
                ));
            }
            // Neither the lifetime nor the validity of a dereference follows from the pointer type.
            out.push(named(
                "clippy::transmute_ptr_to_ref",
                format!("transmute from a pointer type (`{from}`) to a reference type (`{to}`)"),
            ));
        } else if let Some(element) = to.strip_prefix("*const ")
            && from.starts_with("*const ")
        {
            out.push(
                hit("clippy::transmute_ptr_to_ptr", "transmute from a pointer to a pointer")
                    .replace(REVIEW, format!("{arg}.cast::<{element}>()")),
            );
        } else if matches!(to, "usize" | "isize") {
            out.push(
                named(
                    "clippy::transmutes_expressible_as_ptr_casts",
                    format!("transmute from `{from}` to `{to}` which could be expressed as a pointer cast instead"),
                )
                .replace(MACHINE, format!("{arg} as {to}")),
            );
        }
    }
    match layout {
        Layout::Vector(a, b) if a != b && from.starts_with("Vec<") && to.starts_with("Vec<") => {
            out.push(named(
                "clippy::unsound_collection_transmute",
                format!("transmute from `std::vec::{from}` to `std::vec::{to}` with mismatched layout is unsound"),
            ));
        }
        Layout::RustStruct(fields) if fields > 1 && from != to => {
            out.push(named(
                "clippy::transmute_undefined_repr",
                format!("transmute from `{from}` which has an undefined layout"),
            ));
        }
        Layout::Unsigned(a, b)
            if a > b
                && method_name(parent) == Some("then_some")
                && let Some(condition) = parent.method_receiver()
                && condition
                    .descendants()
                    .any(|n| n.kind() == N::Path && n.text() == argument.text()) =>
        {
            // Delaying the expression changes evaluation. A closure also needs a capture check.
            out.push(hit(
                "clippy::eager_transmute",
                "this transmute is always evaluated eagerly, even if the condition is false",
            ));
        }
        _ => {}
    }
    if !path.child_nodes().any(|n| n.kind() == N::Generics) && parent.kind() == N::Postfix {
        let name = text(path)?;
        out.push(
            SourceMatch::new(
                "clippy::missing_transmute_annotations",
                path.range(),
                "transmute used without annotations",
            )
            .replace(REVIEW, format!("{name}::<{from}, {to}>")),
        );
    }
    super::preserve_comments(call, &mut out);
    Ok(out)
}
