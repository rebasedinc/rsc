//! Formats a Rust syntax tree with an explicit style edition.
//!
//! The default profiles are under qualification. The caller retains control of all source edits.
//!
//! The layout rules follow rustfmt. A rule whose documentation names a function of rustfmt makes the decisions of that
//! function, and a comment tells where a rule decides otherwise. The code is not a copy. rustfmt is available under
//! Apache-2.0 or MIT.
#![no_std]

extern crate alloc;

mod attrs;
mod blocks;
mod chains;
mod closures;
mod comments;
mod defs;
mod edits;
mod engine;
mod expr;
mod file;
mod fill;
mod guard;
mod items;
mod line_ends;
mod lists;
mod macros;
mod matches;
mod observable;
mod overflow;
mod pairs;
mod patterns;
mod prepare;
mod settings;
mod shape;
mod stable;
mod strings;
mod text;
mod tokens;
mod types;
mod uses;
mod wide;
mod width;

use alloc::borrow::Cow;
use alloc::vec::Vec;
use core::ops::Range;
pub use edits::edits;
use engine::{Cfg, Engine, R};
use prepare::prepared;
use rsc_syntax::ast::Ast;
use rsc_syntax::{ParseDiagnostic, SyntaxTree, parse};
pub use settings::{Migration, Refusal, Settings, Value, Values};
use stable::{Stop, stable};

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
    /// Write each indentation as one tab character. Spaces stay for an alignment. As in rustfmt, some limits count a tab
    /// as one column.
    pub hard_tabs: bool,
    /// Return each source as it is.
    pub disable_all_formatting: bool,
    /// The last column of a comment with `wrap_comments`. In style 2021, a comment behind the last statement of a block
    /// also gets its own row when the statement ends behind this column.
    pub comment_width: usize,
    /// Give the text of a comment new rows when a row ends behind `comment_width`. Markdown shows the same text.
    pub wrap_comments: bool,
    /// Write `/* a */` as `// a` where no code follows in the row, and `//a` as `// a`.
    pub normalize_comments: bool,
    /// Write `#[doc = " a"]` as `/// a`.
    pub normalize_doc_attributes: bool,
    /// Give a string new rows when it does not fit. The string keeps its value. A text with line ends keeps its rows in the
    /// input of an unknown macro.
    pub format_strings: bool,
    /// Give the Rust code in rows of documentation its layout, with this `max_width` and these heuristics.
    pub format_code_in_doc_comments: Option<Width>,
    /// Sort the external crates and the imports between two blank rows, and the names in an import. Without it, a list
    /// with one name also keeps its braces.
    pub reorder_imports: bool,
    /// Which imports join. As in rustfmt, it needs `reorder_imports` or `group_imports`.
    pub imports_granularity: ImportsGranularity,
    /// The groups of adjacent imports. A blank row stands between two groups.
    pub group_imports: GroupImports,
    /// The layout of parameters that need more than one row.
    pub fn_params_layout: ParamsLayout,
    /// Write `extern` as `extern "C"`. Without it, `extern "C"` becomes `extern`.
    pub force_explicit_abi: bool,
    /// Write `((x))` as `(x)`.
    pub remove_nested_parens: bool,
    /// The letters in the digits of an integer such as `0xAb`.
    pub hex_literal_case: HexLiteralCase,
    /// An array fills its rows when each element has at most this number of columns.
    pub short_array_element_width_threshold: usize,
    /// The `|` in front of the pattern of a match arm.
    pub match_arm_leading_pipes: LeadingPipes,
    /// Write the field `x: x` of a record expression as `x`. The input of an unknown macro keeps its tokens.
    pub use_field_init_shorthand: bool,
    /// Join adjacent derives and give the list its own layout. Without it, a derive has the layout of another attribute.
    pub merge_derives: bool,
    /// Write a comma behind a match arm with a block. The input of an unknown macro keeps its commas.
    pub match_block_trailing_comma: bool,
    /// Put braces around the value of a match arm on its own row. The input of a macro keeps its braces.
    pub match_arm_blocks: bool,
    /// Put braces around a match arm or closure value with more than one row. The input of a macro keeps its braces.
    pub force_multiline_blocks: bool,
    /// Write a semicolon behind `return`, `break` or `continue` at the end of a block. Without it, the source decides.
    pub trailing_semicolon: bool,
    /// Where a binary operator, a range or the `|` of a pattern stands between two rows.
    pub binop_separator: SeparatorPlace,
    /// A match, an array, a record or a macro with `[` or `{` can start in the row of the arguments in front of it.
    pub overflow_delimited_expr: bool,
    /// Write two or more `_` at the end of a tuple pattern as `..`. The input of an unknown macro keeps its tokens.
    pub condense_wildcard_suffixes: bool,
    /// Sort the items of an implementation: types and constants by name, then macro calls, then functions.
    pub reorder_impl_items: bool,
    /// The line end between tokens.
    pub newline_style: NewlineStyle,
}

/// The rustfmt setting `imports_granularity`: which adjacent imports with one visibility join.
///
/// An import with a comment stays as it is, and so does one with an attribute, except with `Item`. Two equal imports
/// become one. `a::b` and `a::b::c` stay two names in a list, because `b` can also be a macro or a function.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportsGranularity {
    /// The imports of the source.
    Preserve,
    /// One import for each crate, or for each other first name.
    Crate,
    /// One import for each module.
    Module,
    /// One import for each name, with the attributes of its source.
    Item,
    /// One import.
    One,
}

/// The rustfmt setting `group_imports`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GroupImports {
    /// The groups of the source.
    Preserve,
    /// First `std`, `core` and `alloc`, then the other crates, then `self`, `super` and `crate`.
    StdExternalCrate,
    /// One group.
    One,
}

/// The rustfmt setting `fn_params_layout`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParamsLayout {
    /// One row for each parameter.
    Tall,
    /// Rows that are as full as possible.
    Compressed,
    /// One row for each parameter, also when one row has room for all. A single parameter has no row of its own.
    Vertical,
}

/// The rustfmt setting `hex_literal_case`. The suffix of a literal stays.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HexLiteralCase {
    /// The letters of the source.
    Preserve,
    /// `0xAB`.
    Upper,
    /// `0xab`.
    Lower,
}

/// The rustfmt setting `match_arm_leading_pipes`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeadingPipes {
    /// No arm has one.
    Never,
    /// Each arm has one.
    Always,
    /// The arms that have one in the source.
    Preserve,
}

/// The rustfmt setting `binop_separator`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SeparatorPlace {
    /// At the start of the next row.
    Front,
    /// At the end of the row.
    Back,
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
            hard_tabs: false,
            disable_all_formatting: false,
            comment_width: 80,
            wrap_comments: false,
            normalize_comments: false,
            normalize_doc_attributes: false,
            format_strings: false,
            format_code_in_doc_comments: None,
            reorder_imports: true,
            imports_granularity: ImportsGranularity::Preserve,
            group_imports: GroupImports::Preserve,
            fn_params_layout: ParamsLayout::Tall,
            force_explicit_abi: true,
            remove_nested_parens: true,
            hex_literal_case: HexLiteralCase::Preserve,
            short_array_element_width_threshold: 10,
            match_arm_leading_pipes: LeadingPipes::Never,
            use_field_init_shorthand: false,
            merge_derives: true,
            match_block_trailing_comma: false,
            match_arm_blocks: true,
            force_multiline_blocks: false,
            trailing_semicolon: true,
            binop_separator: SeparatorPlace::Front,
            overflow_delimited_expr: false,
            condense_wildcard_suffixes: false,
            reorder_impl_items: false,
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
    max: u16,
    heuristics: Heuristics,
    rows: [Option<u16>; ROWS],
}

impl Width {
    /// The rustfmt defaults: 100 columns with the default heuristics.
    pub const DEFAULT: Self = Self {
        max: 100,
        heuristics: Heuristics::Default,
        rows: [None; ROWS],
    };
    /// The supported range of `max_width`. A measured width is stored in two bytes.
    pub const SUPPORTED: core::ops::RangeInclusive<usize> = 10..=u16::MAX as usize;

    /// The setting, or `None` when `max_width` is outside [`Width::SUPPORTED`].
    #[must_use]
    pub fn new(max_width: usize, heuristics: Heuristics) -> Option<Self> {
        let max = u16::try_from(max_width)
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
        self.rows[row as usize] = Some(u16::try_from(columns).map_or(self.max, |columns| columns.min(self.max)));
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

/// The layout of a file.
#[derive(Debug, Eq, PartialEq)]
pub struct Layout<'a> {
    /// The complete text. An unchanged file borrows its original bytes.
    pub text: Cow<'a, [u8]>,
    /// The reason for each item that keeps its source, in the order of the items. Only a defect or a limit of the
    /// formatter gives one. Its range is the row without a layout.
    pub kept: Vec<FormatError>,
}

/// The reason the formatter cannot issue an edit for a file or for one of its items.
#[derive(Debug, Eq, PartialEq)]
pub enum FormatError {
    /// The input tree contains a syntax error. Its range refers to the original bytes.
    Syntax(ParseDiagnostic),
    /// The formatter lacks a qualified layout for this source range. It is one row when the layout of that row changes in
    /// each pass, or when the item of that row nests too deep or needs too many layouts. It is the complete source
    /// otherwise.
    Unqualified(Range<usize>),
    /// The layout would change the program, the input of a macro or a comment. The range is the first such source row.
    Changed(Range<usize>),
}

/// The bytes of the longest source. A position in the source or in the texts of an item must fit in 31 bits.
const LONGEST: usize = 1 << 27;

/// Formats a complete file or returns a reason to retain the original source.
///
/// The layout starts when the tree is no longer in memory. A caller with other uses for the tree gives a clone, which
/// copies no table of an editable tree. An error discards every proposed edit.
/// An unchanged result borrows the original bytes. A changed result is stable: formatting it again changes nothing.
/// It also has the structure, the macro input and the comments of its source. A comparison of both trees checks that.
/// An item whose layout fails one of these checks keeps its source, and [`Layout::kept`] names it. The file has an error
/// when the place is in no item.
///
/// An item with more than 255 nested expressions or types keeps its source too. Each source needs a stack of at most
/// 2 MiB in an optimized build, and of at most 8 MiB in a build without optimization.
pub fn format(tree: SyntaxTree<'_>, options: Options) -> Result<Layout<'_>, FormatError> {
    layout(tree, options, false)
}

/// The layout of a file. When it must be `whole`, a macro input without a layout is [`FormatError::Unqualified`].
fn layout(tree: SyntaxTree<'_>, options: Options, whole: bool) -> Result<Layout<'_>, FormatError> {
    let (source, edition) = (tree.source(), tree.edition());
    if options.disable_all_formatting {
        let (text, kept) = (Cow::Borrowed(source), Vec::new());
        return Ok(Layout { text, kept });
    }
    if let Some(error) = tree.diagnostics().iter().find(|error| error.rejects_parse()) {
        return Err(FormatError::Syntax(error.clone()));
    }
    if source.len() > LONGEST {
        return Err(FormatError::Unqualified(0..source.len()));
    }
    let plain = line_ends::plain(source, edition);
    let tree = match &plain {
        Cow::Borrowed(_) => tree,
        Cow::Owned(plain) => {
            drop(tree);
            parse(plain, edition)
        }
    };
    let prepared = prepared(&tree, options);
    let tree = match &prepared {
        None => tree,
        Some(text) => {
            drop(tree);
            parse(text, edition)
        }
    };
    let row_range = |row| {
        let Some(text) = &prepared else {
            return row_range(source, row);
        };
        // A prepared text has the rows of the source in another order.
        let code = &text[row_range(text, row)];
        let row = source.split(|b| *b == b'\n').position(|row| row.trim_ascii() == code);
        row_range(source, row.unwrap_or_default())
    };
    let error = |stop| match stop {
        Stop::Source => FormatError::Unqualified(0..source.len()),
        Stop::Over(row) | Stop::Unstable(row) => FormatError::Unqualified(row_range(row)),
        Stop::Changed(row) => FormatError::Changed(row_range(row)),
    };
    // Nothing when a part must have a layout and has none. An item takes from the other items the names of their macros.
    let pass = |ast: Ast<'_>| {
        let mut engine = Engine::new(&ast, Cfg::new(options), edition);
        let text = engine.format_file().filter(|_| !(whole && engine.lost))?;
        let macros = engine.macros.map(|names| names.len());
        Some((text, engine.over, (engine.rebound, macros, engine.has_marks)))
    };
    let (text, kept) = stable(tree, pass).map_err(error)?;
    let out = line_ends::restore(text, source, edition, options.newline_style);
    Ok(Layout {
        text: if out == source {
            Cow::Borrowed(source)
        } else {
            Cow::Owned(out)
        },
        kept: kept.into_iter().map(error).collect(),
    })
}

/// The bytes of the code in a row of the source, without the space around it.
fn row_range(source: &[u8], row: usize) -> Range<usize> {
    let mut rows = source.split_inclusive(|b| *b == b'\n');
    let start = rows.by_ref().take(row).map(<[u8]>::len).sum::<usize>();
    let code = rows.next().unwrap_or_default().trim_ascii_end();
    start + code.len() - code.trim_ascii_start().len()..start + code.len()
}
