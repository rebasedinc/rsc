//! Reviewed warning and proposal ranges from the pinned driver. No candidate code generates these expectations.
//! Each row locates the exact primary text on one line. Partial edits use byte columns on that line.

use super::spelling::Finding;
use std::ops::Range;

pub(super) const MACHINE: &str = "MachineApplicable";
pub(super) const REVIEW: &str = "MaybeIncorrect";
pub(super) const UNSPECIFIED: &str = "Unspecified";
pub(super) const PLACEHOLDERS: &str = "HasPlaceholders";

pub(super) fn warning(
    source: &str,
    line: usize,
    text: &str,
    rule: &'static str,
    message: &str,
    edits: &[(Range<usize>, &'static str, &str)],
) -> Finding {
    let mut lines = source.split_inclusive('\n');
    let base: usize = lines.by_ref().take(line - 1).map(str::len).sum();
    let row = lines.next().expect("fixture line");
    let start = base + row.find(text).expect("primary text");
    Finding {
        range: start..start + text.len(),
        rule,
        message: message.to_owned(),
        advice: None,
        related: None,
        edits: edits
            .iter()
            .map(|(span, mode, value)| {
                assert!(span.end <= row.len());
                (base + span.start..base + span.end, *mode, (*value).to_owned())
            })
            .collect(),
    }
}

pub(super) const CASTS: &str = include_str!("stock/casts.rs");

pub(super) fn casts(native: bool) -> Vec<Finding> {
    let hit = |line, text, rule, message, edits: &[(Range<usize>, &'static str, &str)]| {
        warning(CASTS, line, text, rule, message, edits)
    };
    let conversion = |line, value| {
        hit(
            line,
            value,
            "clippy::as_conversions",
            "using a potentially dangerous silent `as` conversion",
            &[],
        )
    };
    vec![
        hit(
            4,
            "s as u32",
            "clippy::cast_sign_loss",
            "casting `i32` to `u32` may lose the sign of the value",
            &[(12..20, REVIEW, "s.cast_unsigned()")],
        ),
        conversion(4, "s as u32"),
        hit(
            5,
            "t as i32",
            "clippy::cast_possible_wrap",
            "casting `u32` to `i32` may wrap around the value",
            &[(12..20, REVIEW, "t.cast_signed()")],
        ),
        conversion(5, "t as i32"),
        hit(
            6,
            "t as u8",
            "clippy::cast_possible_truncation",
            "casting `u32` to `u8` may truncate the value",
            &[(12..19, UNSPECIFIED, "u8::try_from(t)")],
        ),
        conversion(6, "t as u8"),
        hit(
            7,
            "t as f32",
            "clippy::cast_precision_loss",
            "casting `u32` to `f32` may cause a loss of precision (`u32` is 32 bits wide, but `f32`'s mantissa is only 23 bits wide)",
            &[],
        ),
        conversion(7, "t as f32"),
        hit(
            8,
            "b as u16",
            "clippy::cast_lossless",
            "casts from `u8` to `u16` can be expressed infallibly using `From`",
            &[(12..20, MACHINE, "u16::from(b)")],
        ),
        conversion(8, "b as u16"),
        hit(
            9,
            "d as f32",
            "clippy::cast_possible_truncation",
            "casting `f64` to `f32` may truncate the value",
            &[],
        ),
        conversion(9, "d as f32"),
        hit(
            10,
            "s as i32",
            "clippy::unnecessary_cast",
            "casting to the same type is unnecessary (`i32` -> `i32`)",
            &[(12..20, MACHINE, "s")],
        ),
        conversion(10, "s as i32"),
        hit(
            11,
            "b as _",
            "clippy::cast_lossless",
            "casts from `u8` to `u32` can be expressed infallibly using `From`",
            &[(17..23, MACHINE, "b.into()")],
        ),
        hit(
            11,
            "b as _",
            "clippy::as_underscore",
            "using `as _` conversion",
            &[(22..23, MACHINE, "u32")],
        ),
        conversion(11, "b as _"),
        hit(
            12,
            "s.abs() as u32",
            "clippy::cast_sign_loss",
            "casting `i32` to `u32` may lose the sign of the value",
            &[(12..26, REVIEW, "s.abs().cast_unsigned()")],
        ),
        hit(
            12,
            "s.abs() as u32",
            "clippy::cast_abs_to_unsigned",
            "casting the result of `i32::abs()` to u32",
            &[(12..26, MACHINE, "s.unsigned_abs()")],
        ),
        conversion(12, "s.abs() as u32"),
        hit(
            13,
            "f32::NAN as i32",
            "clippy::cast_possible_truncation",
            "casting `f32` to `i32` may truncate the value",
            &[],
        ),
        hit(
            13,
            "f32::NAN as i32",
            "clippy::cast_nan_to_int",
            "casting a known NaN to i32",
            &[],
        ),
        conversion(13, "f32::NAN as i32"),
        hit(
            14,
            "'A' as u8",
            "clippy::char_lit_as_u8",
            "casting a character literal to `u8` truncates",
            &[(12..21, MACHINE, "b'A'")],
        ),
        conversion(14, "'A' as u8"),
        conversion(15, "'B' as u32"),
        hit(
            20,
            "p as *const u32",
            "clippy::cast_ptr_alignment",
            "casting from `*const u8` to a more-strictly-aligned pointer (`*const u32`) (1 < 4 bytes)",
            &[],
        ),
        hit(
            20,
            "p as *const u32",
            "clippy::ptr_as_ptr",
            "`as` casting between raw pointers without changing their constness",
            &[(12..27, MACHINE, "p.cast::<u32>()")],
        ),
        conversion(20, "p as *const u32"),
        hit(
            21,
            "q as *const u8",
            "clippy::ptr_as_ptr",
            "`as` casting between raw pointers without changing their constness",
            &[(12..26, MACHINE, "q.cast::<u8>()")],
        ),
        conversion(21, "q as *const u8"),
        hit(
            22,
            "p as *mut u8",
            "clippy::ptr_cast_constness",
            "`as` casting between raw pointers while changing only its constness",
            &[(12..24, MACHINE, "p.cast_mut()")],
        ),
        conversion(22, "p as *mut u8"),
        hit(
            23,
            "r as *const u8",
            "clippy::ref_as_ptr",
            "reference as raw pointer",
            &[(12..26, MACHINE, "std::ptr::from_ref::<u8>(r)")],
        ),
        conversion(23, "r as *const u8"),
        hit(
            24,
            "&n as *const u8",
            "clippy::borrow_as_ptr",
            "borrow as raw pointer",
            &[(12..27, MACHINE, "&raw const n")],
        ),
        conversion(24, "&n as *const u8"),
        hit(
            25,
            "*const _",
            "clippy::as_pointer_underscore",
            "using inferred pointer cast",
            &[(28..36, MACHINE, "*const u8")],
        ),
        hit(
            25,
            "r as *const _",
            "clippy::ref_as_ptr",
            "reference as raw pointer",
            &[(23..36, MACHINE, "std::ptr::from_ref(r)")],
        ),
        conversion(25, "r as *const _"),
        hit(
            26,
            "0 as *const u8",
            "clippy::zero_ptr",
            "`0 as *const _` detected",
            &[(12..26, MACHINE, "std::ptr::null::<u8>()")],
        ),
        conversion(26, "0 as *const u8"),
        hit(
            27,
            "bytes.as_ptr() as *mut u8",
            "clippy::ptr_cast_constness",
            "`as` casting between raw pointers while changing only its constness",
            &[(12..37, MACHINE, "bytes.as_ptr().cast_mut()")],
        ),
        hit(
            27,
            "bytes.as_ptr() as *mut u8",
            "clippy::as_ptr_cast_mut",
            "casting the result of `as_ptr` to *mut u8",
            if native {
                &[]
            } else {
                &[(12..37, REVIEW, "bytes.as_mut_ptr()")]
            },
        ),
        conversion(27, "bytes.as_ptr() as *mut u8"),
        hit(
            28,
            "wide as *const [u8]",
            "clippy::cast_slice_different_sizes",
            "casting between raw pointers to `[u32]` (element size 4) and `[u8]` (element size 1) does not adjust the count",
            if native {
                &[]
            } else {
                &[(
                    12..31,
                    PLACEHOLDERS,
                    "core::ptr::slice_from_raw_parts(wide as *const u8, ..)",
                )]
            },
        ),
        conversion(28, "wide as *const [u8]"),
        hit(
            29,
            "p.cast::<u32>()",
            "clippy::cast_ptr_alignment",
            "casting from `*const u8` to a more-strictly-aligned pointer (`*const u32`) (1 < 4 bytes)",
            &[],
        ),
        hit(
            37,
            "item as usize",
            "clippy::fn_to_numeric_cast_any",
            "casting function pointer `item` to `usize`",
            if native {
                &[]
            } else {
                &[(12..25, REVIEW, "item() as usize")]
            },
        ),
        conversion(37, "item as usize"),
        hit(
            38,
            "f as u32",
            "clippy::fn_to_numeric_cast_any",
            "casting function pointer `f` to `u32`",
            if native { &[] } else { &[(12..20, REVIEW, "f() as u32")] },
        ),
        hit(
            38,
            "f as u32",
            "clippy::fn_to_numeric_cast_with_truncation",
            "casting function pointer `f` to `u32`, which truncates the value",
            &[(12..20, REVIEW, "f as usize")],
        ),
        conversion(38, "f as u32"),
        hit(
            39,
            "u16::max as usize",
            "clippy::confusing_method_to_numeric_cast",
            "casting function pointer `u16::max` to `usize`",
            &[(12..29, REVIEW, "u16::MAX as usize")],
        ),
        hit(
            39,
            "u16::max as usize",
            "clippy::fn_to_numeric_cast_any",
            "casting function pointer `u16::max` to `usize`",
            if native {
                &[]
            } else {
                &[(12..29, REVIEW, "u16::max() as usize")]
            },
        ),
        conversion(39, "u16::max as usize"),
        hit(
            40,
            "Data::Item as usize",
            "clippy::cast_enum_constructor",
            "cast of an enum tuple constructor to an integer",
            &[],
        ),
        hit(
            40,
            "Data::Item as usize",
            "clippy::fn_to_numeric_cast_any",
            "casting function pointer `Data::Item` to `usize`",
            if native {
                &[]
            } else {
                &[(12..31, REVIEW, "Data::Item() as usize")]
            },
        ),
        conversion(40, "Data::Item as usize"),
        conversion(41, "item as fn()"),
        conversion(42, "Data::Item as fn(u32) -> Data"),
        hit(
            55,
            "u8",
            "clippy::needless_type_cast",
            "this binding is defined as `u8` but is always cast to `i32`",
            &[(11..13, MACHINE, "i32")],
        ),
        hit(
            48,
            "f as u64",
            "clippy::fn_to_numeric_cast_any",
            "casting function pointer `f` to `u64`",
            if native { &[] } else { &[(12..20, REVIEW, "f() as u64")] },
        ),
        hit(
            48,
            "f as u64",
            "clippy::fn_to_numeric_cast",
            "casting function pointer `f` to `u64`",
            &[(12..20, REVIEW, "f as usize")],
        ),
        conversion(48, "f as u64"),
        conversion(49, "Code::Low as u8"),
        hit(
            50,
            "Code::High as u8",
            "clippy::cast_enum_truncation",
            "casting `Code::High` to `u8` will truncate the value",
            &[],
        ),
        conversion(50, "Code::High as u8"),
        hit(
            52,
            "std::slice::from_raw_parts(p, len) as *const [u8]",
            "clippy::cast_slice_from_raw_parts",
            "casting the result of `from_raw_parts` to *const [u8]",
            &[(16..65, MACHINE, "std::ptr::slice_from_raw_parts(p, len)")],
        ),
        hit(
            52,
            "std::slice::from_raw_parts(p, len) as *const [u8]",
            "clippy::ref_as_ptr",
            "reference as raw pointer",
            &[(
                16..65,
                MACHINE,
                "std::ptr::from_ref::<[u8]>(std::slice::from_raw_parts(p, len))",
            )],
        ),
        conversion(52, "std::slice::from_raw_parts(p, len) as *const [u8]"),
        hit(
            56,
            "a as i32",
            "clippy::cast_lossless",
            "casts from `u8` to `i32` can be expressed infallibly using `From`",
            &[(12..20, MACHINE, "i32::from(a)")],
        ),
        conversion(56, "a as i32"),
        hit(
            59,
            "b as i32",
            "clippy::cast_lossless",
            "casts from `u8` to `i32` can be expressed infallibly using `From`",
            &[(12..20, MACHINE, "i32::from(b)")],
        ),
        conversion(59, "b as i32"),
    ]
}

pub(super) const CONVERSIONS: &str = include_str!("stock/conversions.rs");

pub(super) fn conversions(native: bool) -> Vec<Finding> {
    let hit = |line, text, rule, message, edits: &[(Range<usize>, &'static str, &str)]| {
        warning(CONVERSIONS, line, text, rule, message, edits)
    };
    vec![
        hit(
            7,
            "transmute::<u8, bool>(a)",
            "clippy::transmute_int_to_bool",
            "transmute from a `u8` to a `bool`",
            &[(16..40, UNSPECIFIED, "a != 0")],
        ),
        hit(
            8,
            "transmute::<u32, NonZeroU32>(n)",
            "clippy::transmute_int_to_non_zero",
            "transmute from a `u32` to a `NonZero<u32>`",
            if native {
                &[]
            } else {
                &[(16..47, UNSPECIFIED, "NonZero::new_unchecked(n)")]
            },
        ),
        hit(
            9,
            "transmute::<u32, u32>(n)",
            "clippy::useless_transmute",
            "transmute from a type (`u32`) to itself",
            &[],
        ),
        hit(
            10,
            "transmute::<*const u8, *const i8>(p)",
            "clippy::transmute_ptr_to_ptr",
            "transmute from a pointer to a pointer",
            &[(16..52, REVIEW, "p.cast::<i8>()")],
        ),
        hit(
            11,
            "transmute::<*const u8, &u8>(p)",
            "clippy::transmute_ptr_to_ref",
            "transmute from a pointer type (`*const u8`) to a reference type (`&u8`)",
            if native {
                &[]
            } else {
                &[(16..46, MACHINE, "&*p.cast::<u8>()")]
            },
        ),
        hit(
            12,
            "transmute::<&[u8], &str>(data)",
            "clippy::transmute_bytes_to_str",
            "transmute from a `&[u8]` to a `&str`",
            &[(16..46, REVIEW, "str::from_utf8(data).unwrap()")],
        ),
        hit(
            13,
            "transmute::<usize, fn()>(0)",
            "clippy::transmute_null_to_fn",
            "transmuting a known null pointer into a function pointer",
            &[],
        ),
        hit(
            15,
            "transmute::<*const u8, usize>(p)",
            "clippy::transmutes_expressible_as_ptr_casts",
            "transmute from `*const u8` to `usize` which could be expressed as a pointer cast instead",
            &[(16..48, MACHINE, "p as usize")],
        ),
        hit(
            17,
            "transmute::<Vec<u8>, Vec<u32>>(v)",
            "clippy::unsound_collection_transmute",
            "transmute from `std::vec::Vec<u8>` to `std::vec::Vec<u32>` with mismatched layout is unsound",
            &[],
        ),
        hit(
            33,
            "transmute::<*const Word, Word>(p)",
            "clippy::crosspointer_transmute",
            "transmute from a type (`*const Word`) to the type that it points to (`Word`)",
            &[],
        ),
        hit(
            34,
            "transmute::<f64, *const u8>(d)",
            "clippy::wrong_transmute",
            "transmute from a `f64` to a pointer",
            &[],
        ),
        hit(
            35,
            "transmute::<*const u8, &u8>(std::ptr::null())",
            "clippy::transmuting_null",
            "transmuting a known null pointer into a reference",
            &[],
        ),
        hit(
            35,
            "transmute::<*const u8, &u8>(std::ptr::null())",
            "clippy::transmute_ptr_to_ref",
            "transmute from a pointer type (`*const u8`) to a reference type (`&u8`)",
            if native {
                &[]
            } else {
                &[(16..61, MACHINE, "&*std::ptr::null().cast::<u8>()")]
            },
        ),
        hit(
            36,
            "transmute::<Pair, u32>(pair)",
            "clippy::transmute_undefined_repr",
            "transmute from `Pair` which has an undefined layout",
            &[],
        ),
        hit(
            37,
            "transmute",
            "clippy::missing_transmute_annotations",
            "transmute used without annotations",
            &[(13..22, REVIEW, "transmute::<u32, i32>")],
        ),
        hit(
            38,
            "transmute::<u8, Bit>(x)",
            "clippy::eager_transmute",
            "this transmute is always evaluated eagerly, even if the condition is false",
            if native {
                &[]
            } else {
                &[(24..33, REVIEW, "then"), (34..34, REVIEW, "|| ")]
            },
        ),
    ]
}

pub(super) const TYPES: &str = include_str!("stock/types.rs");

pub(super) fn types(_native: bool) -> Vec<Finding> {
    let hit = |line, text, rule, message, edits: &[(Range<usize>, &'static str, &str)]| {
        warning(TYPES, line, text, rule, message, edits)
    };
    vec![
        hit(
            8,
            "Box<Vec<u8>>",
            "clippy::box_collection",
            "you seem to be trying to use `Box<Vec<..>>`. Consider using just `Vec<..>`",
            &[],
        ),
        hit(
            9,
            "Option<Option<u8>>",
            "clippy::option_option",
            "use of `Option<Option<T>>`",
            &[],
        ),
        hit(
            10,
            "LinkedList<u32>",
            "clippy::linkedlist",
            "you seem to be using a `LinkedList`! Perhaps you meant some other data structure?",
            &[],
        ),
        hit(
            11,
            "Rc<String>",
            "clippy::rc_buffer",
            "usage of `Rc<T>` when `T` is a buffer type",
            &[(15..21, UNSPECIFIED, "str")],
        ),
        hit(12, "Rc<Mutex<u32>>", "clippy::rc_mutex", "usage of `Rc<Mutex<_>>`", &[]),
        hit(
            13,
            "Box<Box<u8>>",
            "clippy::redundant_allocation",
            "usage of `Box<Box<u8>>`",
            &[(15..27, REVIEW, "Box<u8>")],
        ),
        hit(
            14,
            "String",
            "clippy::owned_cow",
            "needlessly owned Cow type",
            &[(19..25, UNSPECIFIED, "str")],
        ),
        hit(
            15,
            "Vec<Box<u8>>",
            "clippy::vec_box",
            "`Vec<T>` is already on the heap, the boxing is unnecessary",
            &[(11..23, UNSPECIFIED, "Vec<u8>")],
        ),
        hit(
            16,
            "&'a Box<u32>",
            "clippy::borrowed_box",
            "you seem to be trying to use `&Box<T>`",
            &[(15..27, UNSPECIFIED, "&'a u32")],
        ),
        hit(
            17,
            "&'a mut &'a mut ",
            "clippy::mut_mut",
            "multiple successive mutable references",
            &[(20..28, REVIEW, "")],
        ),
        hit(
            18,
            "&'a Option<&'a u8>",
            "clippy::ref_option_ref",
            "since `&` implements the `Copy` trait, `&Option<&T>` can be simplified to `Option<&T>`",
            &[(11..29, REVIEW, "Option<&'a u8>")],
        ),
        hit(
            26,
            "Vec<Vec<Vec<Vec<Vec<Vec<u8>>>>>>",
            "clippy::type_complexity",
            "very complex type used. Consider factoring parts into `type` definitions",
            &[],
        ),
        hit(
            30,
            "pub fn read(v: &Vec<u8>, o: &Option<u8>, f: &Box<u32>) -> Result<u8, ()>",
            "clippy::result_unit_err",
            "this returns a `Result<_, ()>`",
            &[],
        ),
        hit(
            30,
            "&Box<u32>",
            "clippy::borrowed_box",
            "you seem to be trying to use `&Box<T>`",
            &[(44..53, UNSPECIFIED, "&u32")],
        ),
        hit(
            30,
            "&Vec<u8>",
            "clippy::ptr_arg",
            "writing `&Vec` instead of `&[_]` involves a new object where a slice will do",
            &[(15..23, UNSPECIFIED, "&[u8]")],
        ),
        hit(
            36,
            "fn private(o: &Option<u8>) {}",
            "clippy::ref_option",
            "it is more idiomatic to use `Option<&T>` instead of `&Option<T>`",
            &[(14..25, UNSPECIFIED, "Option<&u8>")],
        ),
        hit(
            38,
            "Mutex::new(false)",
            "clippy::mutex_atomic",
            "using a `Mutex` where an atomic would do",
            &[(16..33, REVIEW, "std::sync::atomic::AtomicBool::new(false)")],
        ),
        hit(
            39,
            "Mutex::new(0usize)",
            "clippy::mutex_atomic",
            "using a `Mutex` where an atomic would do",
            &[(17..35, REVIEW, "std::sync::atomic::AtomicUsize::new(0usize)")],
        ),
        hit(
            40,
            "Mutex::new(0i32)",
            "clippy::mutex_integer",
            "using a `Mutex` where an atomic would do",
            &[(17..33, REVIEW, "std::sync::atomic::AtomicI32::new(0i32)")],
        ),
    ]
}

pub(super) const MACROS: &str = include_str!("stock/macros.rs");

pub(super) fn macros(_native: bool) -> Vec<Finding> {
    let hit = |line, text, rule, message, edits: &[(Range<usize>, &'static str, &str)]| {
        warning(MACROS, line, text, rule, message, edits)
    };
    #[expect(
        clippy::literal_string_with_formatting_args,
        reason = "the driver reports the literal format placeholder and the whole macro call"
    )]
    let (debug_field, debug_call) = ("{:?}", "println!(\"{:?}\", n)");
    vec![
        hit(
            3,
            "print!(\"hello\\n\")",
            "clippy::print_stdout",
            "use of `print!`",
            &[],
        ),
        hit(
            3,
            "print!(\"hello\\n\")",
            "clippy::print_with_newline",
            "using `print!()` with a format string that ends in a single newline",
            &[(4..9, MACHINE, "println"), (17..19, MACHINE, "")],
        ),
        hit(
            4,
            "eprint!(\"error\\n\")",
            "clippy::print_stderr",
            "use of `eprint!`",
            &[],
        ),
        hit(
            4,
            "eprint!(\"error\\n\")",
            "clippy::print_with_newline",
            "using `eprint!()` with a format string that ends in a single newline",
            &[(4..10, MACHINE, "eprintln"), (18..20, MACHINE, "")],
        ),
        hit(5, "println!(\"\")", "clippy::print_stdout", "use of `println!`", &[]),
        hit(
            5,
            "println!(\"\")",
            "clippy::println_empty_string",
            "empty string literal in `println!`",
            &[(13..15, MACHINE, "")],
        ),
        hit(6, "eprintln!(\"\")", "clippy::print_stderr", "use of `eprintln!`", &[]),
        hit(
            6,
            "eprintln!(\"\")",
            "clippy::println_empty_string",
            "empty string literal in `eprintln!`",
            &[(14..16, MACHINE, "")],
        ),
        hit(
            7,
            "println!(\"{}\", \"hello\")",
            "clippy::print_stdout",
            "use of `println!`",
            &[],
        ),
        hit(
            7,
            "\"hello\"",
            "clippy::print_literal",
            "literal with an empty format string",
            &[(14..16, MACHINE, "hello"), (17..26, MACHINE, "")],
        ),
        hit(
            8,
            debug_call,
            "clippy::uninlined_format_args",
            "variables can be used directly in the `format!` string",
            &[(15..15, MACHINE, "n"), (19..22, MACHINE, "")],
        ),
        hit(8, debug_call, "clippy::print_stdout", "use of `println!`", &[]),
        hit(
            8,
            debug_field,
            "clippy::use_debug",
            "use of `Debug`-based formatting",
            &[],
        ),
        hit(
            9,
            "println!(\"{}\", n)",
            "clippy::uninlined_format_args",
            "variables can be used directly in the `format!` string",
            &[(15..15, MACHINE, "n"), (17..20, MACHINE, "")],
        ),
        hit(
            9,
            "println!(\"{}\", n)",
            "clippy::print_stdout",
            "use of `println!`",
            &[],
        ),
        hit(
            10,
            "println!(\"{n}\")",
            "clippy::print_stdout",
            "use of `println!`",
            &[],
        ),
        hit(
            11,
            "write!(w, \"line\\n\")",
            "clippy::write_with_newline",
            "using `write!()` with a format string that ends in a single newline",
            &[(12..17, MACHINE, "writeln"), (27..29, MACHINE, "")],
        ),
        hit(
            12,
            "writeln!(w, \"\")",
            "clippy::writeln_empty_string",
            "empty string literal in `writeln!`",
            &[(22..26, MACHINE, "")],
        ),
        hit(
            13,
            "\"ok\"",
            "clippy::write_literal",
            "literal with an empty format string",
            &[(25..27, MACHINE, "ok"), (28..34, MACHINE, "")],
        ),
        hit(
            15,
            "dbg!(n)",
            "clippy::dbg_macro",
            "the `dbg!` macro is intended as a debugging tool",
            &[(12..19, MACHINE, "n")],
        ),
        hit(
            16,
            "format!(\"constant\")",
            "clippy::useless_format",
            "useless use of `format!`",
            &[(12..31, MACHINE, "\"constant\".to_string()")],
        ),
        hit(
            19,
            "panic!(\"bad\")",
            "clippy::panic",
            "`panic` should not be present in production code",
            &[],
        ),
        hit(
            20,
            "todo!()",
            "clippy::todo",
            "`todo` should not be present in production code",
            &[],
        ),
        hit(
            21,
            "unreachable!()",
            "clippy::unreachable",
            "usage of the `unreachable!` macro",
            &[],
        ),
        hit(
            22,
            "unimplemented!()",
            "clippy::unimplemented",
            "`unimplemented` should not be present in production code",
            &[],
        ),
        hit(
            24,
            "assert!(b)",
            "clippy::missing_assert_message",
            "assert without any message",
            &[],
        ),
        hit(
            26,
            "assert!(true)",
            "clippy::assertions_on_constants",
            "this assertion is always `true`",
            &[],
        ),
        hit(
            26,
            "assert!(true)",
            "clippy::missing_assert_message",
            "assert without any message",
            &[],
        ),
        hit(
            27,
            "assert_eq!(b, true)",
            "clippy::bool_assert_comparison",
            "used `assert_eq!` with a literal bool",
            &[
                (4..13, MACHINE, "assert"),
                (16..22, MACHINE, ""),
                (15..16, MACHINE, "b"),
            ],
        ),
        hit(
            27,
            "assert_eq!(b, true)",
            "clippy::missing_assert_message",
            "assert without any message",
            &[],
        ),
        hit(
            28,
            "assert_eq!(b, false, \"false\")",
            "clippy::bool_assert_comparison",
            "used `assert_eq!` with a literal bool",
            &[
                (4..13, MACHINE, "assert"),
                (16..23, MACHINE, ""),
                (15..16, MACHINE, "!b"),
            ],
        ),
        hit(
            29,
            "assert!(n == 1)",
            "clippy::missing_assert_message",
            "assert without any message",
            &[],
        ),
        hit(
            29,
            "assert!(n == 1)",
            "clippy::manual_assert_eq",
            "used `assert!` with an equality comparison",
            &[(10..10, MACHINE, "_eq"), (13..17, MACHINE, ", ")],
        ),
    ]
}
