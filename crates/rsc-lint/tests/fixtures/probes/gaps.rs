//! Empty lines after a doc comment or an attribute.
#![warn(clippy::empty_line_after_doc_comments, clippy::empty_line_after_outer_attr)]
#![allow(unused, clippy::all, non_camel_case_types)]
#![cfg_attr(target_pointer_width = "64", warn(clippy::empty_line_after_doc_comments, clippy::empty_line_after_outer_attr))]

#[cfg(target_pointer_width = "16")]
pub fn removed() {}

/// The first item that `cfg` keeps takes an inner comment.

#[allow(dead_code)]

#[inline]
pub fn a01() {}

/// A macro call is no item.

thread_local! {}

pub mod b {
    /** A block comment
    of the module. */
    #[allow(dead_code,
        unused_variables)]

    /// Text.
    pub fn b01() {}

    #[must_use]

    pub fn b02() -> u8 {
        1
    }
}

pub mod c {
    #[inline]

    pub fn c01() {}
}

pub mod d {
    #[allow(dead_code)]
    #[inline]
    // Explain.

    pub fn d01() {}
}

/// Old text
// pub fn e00() {}

/// New text.
#[allow(dead_code,
    unused_variables)]

pub fn e01() {}

/** Old block */
#[allow(dead_code,
    unused_variables)]
// pub fn e00() {}

pub fn e02() {}

    /// Indented

    /// lines

	/// with a tab.
    pub fn e03() {}

/// Derived.

#[derive(Debug)]
pub struct F01;

#[derive ( Clone )]

pub struct F02;

/// Two gaps.

#[repr(C)]

#[derive(Debug)]

pub struct F03;

#[cfg_attr(all(), inline)]

pub fn f04() {}

#[cfg_attr(any(), inline)]

pub fn f05() {}

#[allow(dead_code)]

#[cfg_attr(all(), inline)]
pub fn f06() {}

#[allow(clippy::empty_line_after_outer_attr)]

pub fn f07() {}

/// Attached.
#[inline]
pub fn f08() {}

/// A block comment holds its own lines.
/* Keep

   the paragraph. */
pub fn f09() {}

#[rustfmt::skip]

pub fn f10() {}

#[allow(unused_extern_crates)]

extern crate core as named;

/// Foreign.

unsafe extern "C" {
    /// No item of this block counts.

    fn f11();
}

/// A trait.

pub trait G {
    /// The first item of a trait takes no inner comment.

    fn g01(&self);
    #[allow(dead_code)]

    type G02;
}

/// An implementation.

impl F01 {
    /// A method.

    pub fn g03() {
        /// An item of a body.

        fn g04() {}
        g04();
    }
}

/// A macro.

macro_rules! g05 {
    () => {};
}
