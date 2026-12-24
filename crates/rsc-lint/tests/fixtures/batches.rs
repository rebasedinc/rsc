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
    ]
}
