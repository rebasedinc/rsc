//! Compare casts on verified primitive values, function items and thin or slice pointers.
//! The caller supplies the source type, the inferred target and the target pointer width.

use rsc_analysis::method_name;
use rsc_syntax::{NodeKind as N, SyntaxNode};
use std::ops::Range;

use super::{MACHINE, REVIEW, SourceMatch, UNSPECIFIED, text};
use crate::clippy::binary;

/// Identity of a resolved operand. Type names use the compiler's primitive and pointer spelling.
#[derive(Clone, Copy, Debug)]
pub enum Operand<'a> {
    /// An unrestricted primitive, pointer or reference. Include only standard methods in a method chain.
    Value(&'a str),
    /// A constant with a floating-point NaN value.
    Nan(&'a str),
    /// A fieldless variant with a nonnegative discriminant.
    Variant(u128),
    /// A function item or function pointer.
    Function,
    /// A tuple variant's constructor.
    Constructor,
    /// A primitive's minimum or maximum method. Supply its implementing type.
    Extremum(&'a str),
}

type Hit = SourceMatch<'static>;

/// Visit an authored cast or a resolved raw pointer `cast` method. Use the current Rust library in a non-const body.
/// Supply simple operands without side effects or reduction of the value range.
/// The caller verifies the alignment and size assumptions for ordinary integer pointees on the target.
///
/// # Errors
/// Return the expression range for malformed syntax or a missing inferred type.
pub fn check(
    node: SyntaxNode<'_>,
    from: Operand<'_>,
    target: &str,
    pointer_bits: u32,
    enabled: impl Fn(&'static str) -> bool,
) -> Result<Vec<Hit>, Range<usize>> {
    let mut out = Vec::new();
    if target.is_empty()
        || matches!(from, Operand::Value("") | Operand::Nan("") | Operand::Extremum(""))
        || !matches!(pointer_bits, 32 | 64)
    {
        return Err(node.range());
    }
    if method_name(node) == Some("cast") {
        if let Operand::Value(source) = from {
            alignment(node, source, target, &mut out);
        }
        out.retain(|hit| enabled(hit.rule));
        return Ok(out);
    }
    let Some([value, op, ty]) = binary(node) else {
        return Ok(out);
    };
    if node.kind() != N::Binary || op.text() != b"as" || ty.kind() != N::Type {
        return Ok(out);
    }
    let input = text(value)?;
    let written = text(ty)?;
    let range = node.range();
    match from {
        Operand::Value(source) | Operand::Nan(source) => {
            let inferred = written == "_";
            if integer(target).is_some() || matches!(target, "f32" | "f64") {
                numbers(range.clone(), source, target, input, inferred, &mut out);
                // The verified `Numbers` group reports a cast literal with the literal message of the driver.
                if input
                    .trim_start_matches(['(', '-', '!'])
                    .starts_with(|c: char| c.is_ascii_digit())
                {
                    out.retain(|hit| hit.rule != "clippy::unnecessary_cast");
                }
                if integer(target).is_some() {
                    if matches!(from, Operand::Nan(_)) {
                        out.push(Hit::new(
                            "clippy::cast_nan_to_int",
                            range.clone(),
                            format!("casting a known NaN to {target}"),
                        ));
                    } else if source == "char"
                        && target == "u8"
                        && value.kind() == N::Literal
                        && input.is_ascii()
                        && !input.contains("\\u")
                    {
                        out.push(
                            Hit::new(
                                "clippy::char_lit_as_u8",
                                range.clone(),
                                "casting a character literal to `u8` truncates",
                            )
                            .replace(MACHINE, format!("b{input}")),
                        );
                    }
                }
            }
            if inferred {
                out.push(
                    Hit::new("clippy::as_underscore", range.clone(), "using `as _` conversion").suggest(
                        ty.range(),
                        MACHINE,
                        target,
                    ),
                );
            }
            if let Some(pointee) = written
                .strip_prefix("*const ")
                .or_else(|| written.strip_prefix("*mut "))
            {
                if pointee == "_" {
                    out.push(
                        Hit::new(
                            "clippy::as_pointer_underscore",
                            ty.range(),
                            "using inferred pointer cast",
                        )
                        .replace(MACHINE, target.to_owned()),
                    );
                }
                pointers(
                    node,
                    source,
                    target,
                    input,
                    pointee == "_",
                    enabled("clippy::borrow_as_ptr"),
                    &mut out,
                );
            }
        }
        Operand::Variant(value) => {
            if let Some((false, width)) = integer(target)
                && u128::BITS - value.leading_zeros() > width
            {
                out.push(Hit::new(
                    "clippy::cast_enum_truncation",
                    range.clone(),
                    format!("casting `{input}` to `{target}` will truncate the value"),
                ));
            }
        }
        function => functions(range.clone(), function, input, target, pointer_bits, &mut out),
    }
    out.push(Hit::new(
        "clippy::as_conversions",
        range,
        "using a potentially dangerous silent `as` conversion",
    ));
    out.retain(|hit| enabled(hit.rule));
    super::preserve_comments(node, &mut out);
    Ok(out)
}

pub(super) fn integer(name: &str) -> Option<(bool, u32)> {
    let width = match name.get(1..)? {
        "8" => 8,
        "16" => 16,
        "32" => 32,
        "64" => 64,
        "128" => 128,
        _ => return None,
    };
    match name.as_bytes().first()? {
        b'i' => Some((true, width)),
        b'u' => Some((false, width)),
        _ => None,
    }
}

fn numbers(range: Range<usize>, from: &str, to: &str, input: &str, inferred: bool, out: &mut Vec<Hit>) {
    let cast = || format!("casting `{from}` to `{to}`");
    let integer_from = integer(from);
    let integer_to = integer(to);
    let floating = matches!(from, "f32" | "f64");
    if from == to && (integer_from.is_some() || floating) {
        out.push(
            Hit::new(
                "clippy::unnecessary_cast",
                range,
                format!("casting to the same type is unnecessary (`{from}` -> `{to}`)"),
            )
            .replace(MACHINE, input.to_owned()),
        );
        return;
    }
    if let Some((signed, width)) = integer_from {
        if let Some((dest_signed, bits)) = integer_to {
            if bits > width && (!signed || dest_signed) {
                let replacement = if inferred {
                    format!("{input}.into()")
                } else {
                    format!("{to}::from({input})")
                };
                out.push(
                    Hit::new(
                        "clippy::cast_lossless",
                        range.clone(),
                        format!("casts from `{from}` to `{to}` can be expressed infallibly using `From`"),
                    )
                    .replace(MACHINE, replacement),
                );
            }
            if width > bits {
                out.push(
                    Hit::new(
                        "clippy::cast_possible_truncation",
                        range.clone(),
                        format!("{} may truncate the value", cast()),
                    )
                    .replace(UNSPECIFIED, format!("{to}::try_from({input})")),
                );
            }
            if signed && !dest_signed {
                let mut hit = Hit::new(
                    "clippy::cast_sign_loss",
                    range.clone(),
                    format!("{} may lose the sign of the value", cast()),
                );
                if bits == width {
                    hit = hit.replace(REVIEW, format!("{input}.cast_unsigned()"))
                }
                out.push(hit);
                if let Some(base) = input.strip_suffix(".abs()")
                    && bits == width
                {
                    out.push(
                        Hit::new(
                            "clippy::cast_abs_to_unsigned",
                            range,
                            format!("casting the result of `{from}::abs()` to {to}"),
                        )
                        .replace(MACHINE, format!("{base}.unsigned_abs()")),
                    );
                }
            } else if !signed && dest_signed && bits == width {
                out.push(
                    Hit::new(
                        "clippy::cast_possible_wrap",
                        range,
                        format!("{} may wrap around the value", cast()),
                    )
                    .replace(REVIEW, format!("{input}.cast_signed()")),
                );
            }
        } else if matches!(to, "f32" | "f64") {
            let precision = if to == "f32" { 23 } else { 52 };
            if width > precision + 1 {
                let reason =
                    format!("`{from}` is {width} bits wide, but `{to}`'s mantissa is only {precision} bits wide");
                out.push(Hit::new(
                    "clippy::cast_precision_loss",
                    range,
                    format!("{} may cause a loss of precision ({reason})", cast()),
                ));
            }
        }
    } else if floating && (integer_to.is_some() || from == "f64" && to == "f32") {
        out.push(Hit::new(
            "clippy::cast_possible_truncation",
            range,
            format!("{} may truncate the value", cast()),
        ));
    }
}

fn pointer(name: &str) -> Option<(bool, &str)> {
    name.strip_prefix("*const ")
        .map(|s| (false, s))
        .or_else(|| name.strip_prefix("*mut ").map(|s| (true, s)))
}

/// Compare an authored integer literal cast to a thin pointer. Verify the value and the target alignment.
/// Require the standard `std::ptr` path, the constructor and an explicit integer pointee type.
pub fn dangling(node: SyntaxNode<'_>, address: u128, alignment: std::num::NonZeroU64) -> Option<Hit> {
    let [value, op, ty] = binary(node)?;
    if node.kind() != N::Binary
        || !matches!(
            value.single_token(),
            Some(rsc_syntax::Kind::Literal(rsc_syntax::Literal::Integer(_)))
        )
        || op.text() != b"as"
        || ty.kind() != N::Type
    {
        return None;
    }
    let (mutable, pointee) = pointer(text(ty).ok()?)?;
    integer(pointee)?;
    let item = crate::clippy::manual_dangling_ptr(address, Some(alignment), mutable)?;
    let mut hit = SourceMatch::new(
        "clippy::manual_dangling_ptr",
        node.range(),
        "manual creation of a dangling pointer",
    )
    .replace(MACHINE, format!("std::ptr::{item}::<{pointee}>()"));
    super::preserve_comments(node, std::slice::from_mut(&mut hit));
    Some(hit)
}

fn alignment(node: SyntaxNode<'_>, from: &str, to: &str, out: &mut Vec<Hit>) {
    let bytes = |name: &str| integer(pointer(name)?.1).map(|(_, bits)| bits / 8);
    if let (Some(a), Some(b)) = (bytes(from), bytes(to))
        && a < b
    {
        out.push(Hit::new(
            "clippy::cast_ptr_alignment",
            node.range(),
            format!("casting from `{from}` to a more-strictly-aligned pointer (`{to}`) ({a} < {b} bytes)"),
        ));
    }
}

fn pointers(node: SyntaxNode<'_>, from: &str, to: &str, input: &str, inferred: bool, borrow: bool, out: &mut Vec<Hit>) {
    let Some((mutable, element)) = pointer(to) else { return };
    let range = node.range();
    let args = if inferred {
        String::new()
    } else {
        format!("::<{element}>")
    };
    if input == "0" {
        let (kind, null) = if mutable {
            ("mut", "null_mut")
        } else {
            ("const", "null")
        };
        out.push(
            Hit::new("clippy::zero_ptr", range, format!("`0 as *{kind} _` detected"))
                .replace(MACHINE, format!("std::ptr::{null}{args}()")),
        );
    } else if let Some((was_mut, old)) = pointer(from) {
        alignment(node, from, to, out);
        if old == element && mutable != was_mut {
            let method = if mutable { "cast_mut" } else { "cast_const" };
            out.push(
                Hit::new(
                    "clippy::ptr_cast_constness",
                    range.clone(),
                    "`as` casting between raw pointers while changing only its constness",
                )
                .replace(MACHINE, format!("{input}.{method}()")),
            );
            if mutable && input.ends_with(".as_ptr()") {
                // A shared slice need not support as_mut_ptr.
                out.push(Hit::new(
                    "clippy::as_ptr_cast_mut",
                    range,
                    format!("casting the result of `as_ptr` to {to}"),
                ));
            }
        } else if mutable == was_mut && old != element {
            let slice = |s: &str| integer(s.strip_prefix('[')?.strip_suffix(']')?).map(|(_, bits)| bits / 8);
            if let (Some(a), Some(b)) = (slice(old), slice(element))
                && a != b
            {
                // The source length cannot stand in for the count of different-sized elements.
                let hit = Hit::new(
                    "clippy::cast_slice_different_sizes",
                    range,
                    format!(
                        "casting between raw pointers to `{old}` (element size {a}) and `{element}` (element size {b}) does not adjust the count"
                    ),
                );
                out.push(hit);
            } else if !old.starts_with('[') && !element.starts_with('[') {
                out.push(
                    Hit::new(
                        "clippy::ptr_as_ptr",
                        range,
                        "`as` casting between raw pointers without changing their constness",
                    )
                    .replace(MACHINE, format!("{input}.cast{args}()")),
                );
            }
        }
    } else if from.strip_prefix('&') == Some(element) && !mutable {
        if borrow && let Some(place) = input.strip_prefix('&') {
            out.push(
                Hit::new("clippy::borrow_as_ptr", range, "borrow as raw pointer")
                    .replace(MACHINE, format!("&raw const {place}")),
            );
        } else {
            if let Some(arguments) = input.strip_prefix("std::slice::from_raw_parts(") {
                out.push(
                    Hit::new(
                        "clippy::cast_slice_from_raw_parts",
                        range.clone(),
                        format!("casting the result of `from_raw_parts` to {to}"),
                    )
                    .replace(MACHINE, format!("std::ptr::slice_from_raw_parts({arguments}")),
                );
            }
            out.push(
                Hit::new("clippy::ref_as_ptr", range, "reference as raw pointer")
                    .replace(MACHINE, format!("std::ptr::from_ref{args}({input})")),
            );
        }
    }
}

fn functions(range: Range<usize>, kind: Operand<'_>, input: &str, to: &str, pointer_bits: u32, out: &mut Vec<Hit>) {
    let width = match to {
        "usize" | "isize" => pointer_bits,
        _ => {
            if let Some((_, n)) = integer(to) {
                n
            } else {
                return;
            }
        }
    };
    let message = format!("casting function pointer `{input}` to `{to}`");
    match kind {
        Operand::Constructor => out.push(Hit::new(
            "clippy::cast_enum_constructor",
            range.clone(),
            "cast of an enum tuple constructor to an integer",
        )),
        Operand::Extremum(ty) => {
            let constant = if input.rsplit("::").next().is_some_and(|s| s.starts_with("max")) {
                "MAX"
            } else {
                "MIN"
            };
            out.push(
                Hit::new(
                    "clippy::confusing_method_to_numeric_cast",
                    range.clone(),
                    message.clone(),
                )
                .replace(REVIEW, format!("{ty}::{constant} as {to}")),
            );
        }
        _ => {}
    }
    // Calling a function changes behavior and may require arguments.
    out.push(Hit::new(
        "clippy::fn_to_numeric_cast_any",
        range.clone(),
        message.clone(),
    ));
    if to != "usize" {
        let hit = if width < pointer_bits {
            Hit::new(
                "clippy::fn_to_numeric_cast_with_truncation",
                range,
                format!("{message}, which truncates the value"),
            )
        } else {
            Hit::new("clippy::fn_to_numeric_cast", range, message)
        };
        out.push(hit.replace(REVIEW, format!("{input} as usize")));
    }
}

/// Check a nonnegative unsuffixed integer binding. Supply all resolved uses, including uncast uses as `None`.
/// A missing use or a second target must prevent the change.
pub fn binding(ty: SyntaxNode<'_>, literal: u128, uses: &[Option<&str>]) -> Option<Hit> {
    let target = (*uses.first()?)?;
    let source = str::from_utf8(ty.text()).ok()?;
    let (signed, bits) = integer(target)?;
    if ty.kind() != N::Type
        || integer(source).is_none()
        || source == target
        || u128::BITS - literal.leading_zeros() > bits - u32::from(signed)
        || !uses.iter().all(|u| *u == Some(target))
    {
        return None;
    }
    Some(
        Hit::new(
            "clippy::needless_type_cast",
            ty.range(),
            format!("this binding is defined as `{source}` but is always cast to `{target}`"),
        )
        .replace(MACHINE, target.to_owned()),
    )
}
