//! Formats a borrowed Rust syntax tree with an explicit style edition.
//!
//! The default profiles are under qualification. The caller retains control of all source edits.
//!
//! The layout rules follow rustfmt. A rule whose documentation names a function of rustfmt makes the decisions of that
//! function, and a comment tells where a rule decides otherwise. The code is not a copy. rustfmt is available under
//! Apache-2.0 or MIT.
#![no_std]

extern crate alloc;

mod ast;
mod attrs;
mod blocks;
mod chains;
mod closures;
mod comments;
mod defs;
mod engine;
mod exact;
mod expr;
mod file;
mod items;
mod line_ends;
mod lists;
mod macros;
mod matches;
mod observable;
mod overflow;
mod pairs;
mod patterns;
mod settings;
mod shape;
mod short;
mod text;
mod tokens;
mod types;
mod uses;
mod wide;
mod width;

use alloc::borrow::Cow;
use alloc::vec::Vec;
use ast::{Ast, N};
use core::ops::Range;
use engine::{Cfg, Engine, R};
use rsc_syntax::{ParseDiagnostic, SyntaxTree, parse};
pub use settings::{Migration, Refusal, Settings, Value, Values};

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
    /// The columns of one indentation.
    pub tab_spaces: TabSpaces,
    /// The rustfmt setting `comment_width`, 80 by default. The formatter wraps no comment. In style 2021, a comment
    /// behind the last statement of a block gets its own row when the statement ends behind this column.
    pub comment_width: usize,
    /// Write the field `x: x` of a record expression as `x`. A field that a macro can read keeps its tokens.
    pub use_field_init_shorthand: bool,
    /// Give a derive list its own layout. Without it, the list has the layout of another attribute, as in rustfmt.
    /// The formatter merges no attributes.
    pub merge_derives: bool,
    /// Write a comma behind a match arm with a block. A match that a macro can read keeps its commas.
    pub match_block_trailing_comma: bool,
    /// The line end between tokens.
    pub newline_style: NewlineStyle,
}

/// The rustfmt setting `newline_style`. [`Settings`] resolves `Native` for the platform of the program.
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
            tab_spaces: TabSpaces::DEFAULT,
            comment_width: 80,
            use_field_init_shorthand: false,
            merge_derives: true,
            match_block_trailing_comma: false,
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

/// A row that a rustfmt width setting limits. [`Heuristics`] select the limits that a project does not set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Row {
    /// `fn_call_width`: the arguments of a call, a tuple and the fields of a tuple struct.
    Call,
    /// `attr_fn_like_width`: the arguments of an attribute.
    Attribute,
    /// `struct_lit_width`: the fields of a record expression or pattern.
    Record,
    /// `struct_variant_width`: the fields of an enum variant.
    Variant,
    /// `array_width`: the elements between square brackets.
    Array,
    /// `chain_width`: a chain of method calls.
    Chain,
    /// `single_line_if_else_max_width`: an `if` with its `else`. At 0 it always gets more rows.
    IfElse,
    /// `single_line_let_else_max_width`: a `let` with its `else`. At 0 the block always gets more rows.
    LetElse,
}

/// The number of rows with a width setting.
const ROWS: usize = Row::LetElse as usize + 1;

/// The rustfmt settings `max_width` and `use_small_heuristics`, and the width of each [`Row`].
/// The type holds only supported values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Width {
    max: u8,
    heuristics: Heuristics,
    rows: [Option<u8>; ROWS],
}

impl Width {
    /// The rustfmt defaults: 100 columns with the default heuristics.
    pub const DEFAULT: Self = Self {
        max: 100,
        heuristics: Heuristics::Default,
        rows: [None; ROWS],
    };
    /// The supported range of `max_width`. A measured width is stored in one byte, so the limit stays below 255.
    pub const SUPPORTED: core::ops::RangeInclusive<usize> = 10..=250;

    /// The setting, or `None` when `max_width` is outside [`Width::SUPPORTED`].
    #[must_use]
    pub fn new(max_width: usize, heuristics: Heuristics) -> Option<Self> {
        let max = u8::try_from(max_width)
            .ok()
            .filter(|_| Self::SUPPORTED.contains(&max_width))?;
        Some(Self {
            max,
            heuristics,
            rows: [None; ROWS],
        })
    }

    /// The same widths with `columns` for one kind of row. A row never gets more than `max_width`, as in rustfmt.
    #[must_use]
    pub fn with_row(mut self, row: Row, columns: usize) -> Self {
        self.rows[row as usize] = Some(u8::try_from(columns).map_or(self.max, |columns| columns.min(self.max)));
        self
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

    /// The columns that the project selects for a row, or `None` when the heuristics select them.
    #[must_use]
    pub fn row(self, row: Row) -> Option<usize> {
        self.rows[row as usize].map(usize::from)
    }
}

/// The rustfmt setting `tab_spaces`: the columns of one indentation. The type holds only supported values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TabSpaces(u8);

impl TabSpaces {
    /// The rustfmt default: four columns.
    pub const DEFAULT: Self = Self(4);
    /// The supported range of `tab_spaces`.
    pub const SUPPORTED: core::ops::RangeInclusive<usize> = 1..=16;

    /// The setting, or `None` when `columns` is outside [`TabSpaces::SUPPORTED`].
    #[must_use]
    pub fn new(columns: usize) -> Option<Self> {
        let size = u8::try_from(columns).ok()?;
        Self::SUPPORTED.contains(&columns).then_some(Self(size))
    }

    /// The columns of one indentation.
    #[must_use]
    pub const fn get(self) -> usize {
        self.0 as usize
    }
}

/// The reason the formatter cannot issue an edit for this file.
#[derive(Debug, Eq, PartialEq)]
pub enum FormatError<'a> {
    /// The input tree contains a syntax error. Its range refers to the original bytes.
    Syntax(&'a ParseDiagnostic),
    /// The formatter lacks a qualified layout for this source range.
    Unqualified(Range<usize>),
}

/// The bytes of the longest source. A position in the source or in the texts of an item must fit in 31 bits.
const LONGEST: usize = 1 << 27;

/// Formats a complete file or returns a reason to retain the original source.
///
/// The caller can share the tree with other readers. An error discards every proposed edit.
/// An unchanged result borrows the original bytes. A changed result is stable: formatting it again changes nothing.
///
/// A source with more than 255 nested expressions or types is [`FormatError::Unqualified`]. Each other source needs a
/// stack of at most 2 MiB in an optimized build, and of at most 8 MiB in a build without optimization.
pub fn format<'a>(tree: &'a SyntaxTree<'_>, options: Options) -> Result<Cow<'a, [u8]>, FormatError<'a>> {
    if let Some(error) = tree.diagnostics().iter().find(|error| error.rejects_parse()) {
        return Err(FormatError::Syntax(error));
    }
    let (source, edition) = (tree.source(), tree.edition());
    let layout = match line_ends::plain(source, edition) {
        _ if source.len() > LONGEST => None,
        Cow::Borrowed(_) => stable(tree, options),
        Cow::Owned(plain) => stable(&parse(&plain, edition), options),
    };
    let Some(layout) = layout else {
        return Err(FormatError::Unqualified(0..source.len()));
    };
    let out = line_ends::restore(layout, source, edition, options.newline_style);
    Ok(if out == source {
        Cow::Borrowed(source)
    } else {
        Cow::Owned(out)
    })
}

/// The layout that is its own layout. Some rules read the line breaks of their input, so a changed output can need more
/// passes. Nothing when the text still changes after them.
fn stable(tree: &SyntaxTree<'_>, options: Options) -> Option<Vec<u8>> {
    let mut out = pass(tree, options)?;
    if out == tree.source() {
        return Some(out);
    }
    for _ in 0..3 {
        let next = pass(&parse(&out, tree.edition()), options)?;
        if next == out {
            return Some(out);
        }
        out = next;
    }
    None
}

/// One pass over a source without `\r\n`. Nothing for a source with a syntax error, or when the engine used its budget.
fn pass(tree: &SyntaxTree<'_>, options: Options) -> Option<Vec<u8>> {
    if tree.diagnostics().iter().any(|error| error.rejects_parse()) {
        return None;
    }
    let mut ast = Ast::new(tree);
    let file = ast.file(N::new(tree.root()));
    if ast.too_deep {
        return None;
    }
    Engine::new(&ast, Cfg::new(options), tree.edition()).format_file(file)
}
