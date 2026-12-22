//! Formats a borrowed Rust syntax tree with an explicit style edition.
//!
//! The default profiles are under qualification. The caller retains control of all source edits.
#![no_std]

extern crate alloc;

mod attributes;
mod binary;
mod cfg_select;
mod chains;
mod imports;
mod layout;
mod macro_args;
mod macro_input;
mod observable;
mod output;
mod rows;
mod type_width;

use alloc::borrow::Cow;
use core::ops::Range;
use rsc_syntax::{ParseDiagnostic, SyntaxTree};

/// The rustfmt style edition, independent of the edition used to parse the source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StyleEdition {
    /// Default rustfmt layout for style edition 2021.
    E2021,
    /// Default rustfmt layout for style edition 2024.
    E2024,
}

/// The caller selects the formatting policy for one source revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Options {
    /// The selected style edition.
    pub style_edition: StyleEdition,
    /// The line limit and the widths of rows inside it.
    pub width: Width,
    /// The line end between tokens.
    pub newline_style: NewlineStyle,
}

/// The rustfmt setting `newline_style`. The caller resolves `Native` for its platform.
///
/// A token keeps its bytes. The setting selects only the line ends between tokens.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NewlineStyle {
    /// The style of the first line end in the source.
    Auto,
    /// `\n`.
    Unix,
    /// `\r\n`.
    Windows,
}

impl Options {
    /// The rustfmt defaults for `style_edition`.
    #[must_use]
    pub const fn new(style_edition: StyleEdition) -> Self {
        Self {
            style_edition,
            width: Width::DEFAULT,
            newline_style: NewlineStyle::Auto,
        }
    }
}

/// The rustfmt setting `use_small_heuristics`: how the width of a row in a call, list or record follows `max_width`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Heuristics {
    /// Fixed widths, scaled by `max_width / 100` when `max_width` is above 100.
    Default,
    /// Each row can use the whole line.
    Max,
    /// Only the line limit applies.
    Off,
}

/// The rustfmt settings `max_width` and `use_small_heuristics`. The type holds only supported values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Width {
    max: u8,
    heuristics: Heuristics,
}

impl Width {
    /// The rustfmt defaults: 100 columns with the default heuristics.
    pub const DEFAULT: Self = Self {
        max: 100,
        heuristics: Heuristics::Default,
    };
    /// The supported range of `max_width`. A measured width is stored in one byte, so the limit stays below 255.
    pub const SUPPORTED: core::ops::RangeInclusive<usize> = 10..=250;

    /// The setting, or `None` when `max_width` is outside [`Width::SUPPORTED`].
    #[must_use]
    pub fn new(max_width: usize, heuristics: Heuristics) -> Option<Self> {
        let max = u8::try_from(max_width)
            .ok()
            .filter(|_| Self::SUPPORTED.contains(&max_width))?;
        Some(Self { max, heuristics })
    }

    /// The line limit in columns.
    #[must_use]
    pub const fn max_width(self) -> usize {
        self.max as usize
    }

    /// The selected heuristics.
    #[must_use]
    pub const fn heuristics(self) -> Heuristics {
        self.heuristics
    }
}

/// The widths that the layout compares, derived once from [`Width`] as rustfmt derives them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// `max_width`.
    pub(crate) max: usize,
    /// `fn_call_width`, `array_width` and `chain_width`. The heuristics always give them one value.
    pub(crate) call: usize,
    /// `attr_fn_like_width`.
    pub(crate) attr: usize,
    /// `struct_lit_width`.
    pub(crate) record: usize,
    /// `struct_variant_width`.
    pub(crate) variant: usize,
    /// `single_line_if_else_max_width` and `single_line_let_else_max_width`.
    pub(crate) single: usize,
    /// A stored width past the line limit.
    pub(crate) over: u8,
}

impl Limits {
    pub(crate) fn new(width: Width) -> Self {
        let max = width.max_width();
        let [call, attr, record, variant, single] = match width.heuristics {
            Heuristics::Default => scaled(max),
            Heuristics::Max => [max; 5],
            // Rustfmt uses `usize::MAX` for the call widths. A bound far past any line keeps the sums finite.
            Heuristics::Off => [1 << 20, 1 << 20, 0, 0, 0],
        };
        let over = chains::line_width(max + 1);
        Self {
            max,
            call,
            attr,
            record,
            variant,
            single,
            over,
        }
    }
}

/// `WidthHeuristics::scaled` of pinned rustfmt: it rounds the ratio to tenths and each width to a column in `f32`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "positive values below 256, rounded as `f32::round` rounds them"
)]
fn scaled(max: usize) -> [usize; 5] {
    // Round half away from zero without the error of adding 0.5 in `f32`.
    let round = |x: f32| x as usize + usize::from(x - (x as usize) as f32 >= 0.5);
    let ratio = if max > 100 {
        round(max as f32 / 100.0 * 10.0) as f32 / 10.0
    } else {
        1.0
    };
    [60.0, 70.0, 18.0, 35.0, 50.0].map(|base: f32| round(base * ratio))
}

/// The reason the formatter cannot issue an edit for this file.
#[derive(Debug, Eq, PartialEq)]
pub enum FormatError<'a> {
    /// The input tree contains a syntax error. Its range refers to the original bytes.
    Syntax(&'a ParseDiagnostic),
    /// The formatter lacks a qualified layout for this source range.
    Unqualified(Range<usize>),
}

/// Formats a complete file or returns a reason to retain the original source.
///
/// The caller can share the tree with other readers. An error discards every proposed edit.
/// An unchanged result borrows the original bytes. A changed result is stable: formatting it again returns it unchanged.
pub fn format<'a>(tree: &'a SyntaxTree<'_>, options: Options) -> Result<Cow<'a, [u8]>, FormatError<'a>> {
    if let Some(error) = tree.diagnostics().iter().find(|error| error.rejects_parse()) {
        return Err(FormatError::Syntax(error));
    }
    let mut out = layout::file(tree, options).map_err(FormatError::Unqualified)?;
    // Some layouts read the line breaks of their input. Format a changed output again until it stops changing.
    for _ in 0..3 {
        let Cow::Owned(bytes) = &out else { break };
        match layout::file(&rsc_syntax::parse(bytes, tree.edition()), options) {
            Ok(Cow::Owned(next)) => out = Cow::Owned(next),
            _ => break,
        }
    }
    Ok(out)
}
