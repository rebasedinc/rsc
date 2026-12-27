//! The options of rustfmt as [`Options`] of this formatter.
//!
//! [`OPTIONS`] has a row for each option of rustfmt [`Settings::RUSTFMT`]. A row holds the values that rustfmt reads, the
//! values that this formatter supports, and the way to give up another value.

use self::Migration::{Reformat, Remove};
use self::Values::{Compatible, Empty, Flag, List, Name, Number, Only, Version};
use crate::{
    ControlBrace, GroupImports, Heuristics, HexLiteralCase, ImportsGranularity, ImportsLayout, ItemBrace, LeadingPipes,
    NewlineStyle, Options, ParamsLayout, ROWS, Row, SeparatorPlace, StyleEdition, TabSpaces, TrailingComma,
    TrailingZero, Width,
};
use core::fmt;
use rsc_syntax::Edition;

/// The value of a key in a `rustfmt.toml` file.
#[derive(Clone, Copy, Debug)]
pub enum Value<'a> {
    /// A boolean.
    Flag(bool),
    /// An integer.
    Number(i64),
    /// A string.
    Text(&'a str),
    /// A list with this number of elements.
    List(usize),
    /// A value of another type.
    Other,
}

/// The values that an option can have.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Values {
    /// `true` or `false`.
    Flag,
    /// One of the two flags.
    Only(bool),
    /// A whole number from the first through the last one.
    Number(usize, usize),
    /// One of these names in any case.
    Name(&'static [&'static str]),
    /// A list.
    List,
    /// A list without elements.
    Empty,
    /// A requirement for the version of rustfmt.
    Version,
    /// A plain version that [`Settings::RUSTFMT`] is compatible with, as in Cargo.
    Compatible,
}

/// What a project does with a key that the formatter does not support.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Migration {
    /// Remove the key. The formatter then writes its own layout.
    Reformat,
    /// Remove the key. It has no effect on the layout.
    Remove,
}

/// The reason that a key has no effect.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// Rustfmt has no such option.
    Unknown,
    /// The toolchain is stable, and only nightly rustfmt reads the option.
    Nightly,
    /// Rustfmt rejects the value too.
    Invalid(Values),
    /// The value changes only what rustfmt reports. The formatter has no such report.
    Report,
    /// Rustfmt reads the value, but the formatter has no equivalent.
    Unsupported {
        /// The values that the formatter supports.
        values: Values,
        /// How the project can give up the key.
        migration: Migration,
    },
}

impl Refusal {
    /// Can the project keep the key? Rustfmt ignores it too, or it changes no layout.
    #[must_use]
    pub const fn is_warning(&self) -> bool {
        matches!(self, Self::Unknown | Self::Nightly | Self::Report)
    }
}

/// The options that a project sets in its `rustfmt.toml` file, in any order.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    options: Options,
    nightly: bool,
    edition: Option<Edition>,
    style_edition: Option<StyleEdition>,
    /// The key `version`, which `style_edition` replaced.
    version: Option<StyleEdition>,
    params: Option<ParamsLayout>,
    /// The key `fn_args_layout`, which `fn_params_layout` replaced.
    args: Option<ParamsLayout>,
    granularity: Option<ImportsGranularity>,
    /// The key `merge_imports`, which `imports_granularity` replaced.
    merge: bool,
    /// The keys `format_code_in_doc_comments`, `doc_comment_code_block_width` and
    /// `doc_comment_code_block_small_heuristics`.
    doc_code: bool,
    doc_width: u16,
    doc_heuristics: Option<Heuristics>,
    /// The keys `format_generated_files` and `generated_marker_line_search_limit`.
    keeps_generated: bool,
    generated_rows: usize,
}

impl Settings {
    /// The rustfmt whose options this formatter knows.
    pub const RUSTFMT: &'static str = "1.12.0";

    /// The settings of a project without keys. The toolchain of the project is a nightly one or a stable one.
    #[must_use]
    pub const fn new(nightly: bool) -> Self {
        Self {
            options: Options::new(StyleEdition::E2021),
            nightly,
            edition: None,
            style_edition: None,
            version: None,
            params: None,
            args: None,
            granularity: None,
            merge: false,
            doc_code: false,
            doc_width: 100,
            doc_heuristics: None,
            keeps_generated: false,
            generated_rows: 5,
        }
    }

    /// Read one key. A refused key changes nothing.
    pub fn set(&mut self, key: &str, value: Value<'_>) -> Result<(), Refusal> {
        let option = OPTIONS.iter().find(|o| o.name == key).ok_or(Refusal::Unknown)?;
        if !option.values.admit(value) {
            return Err(Refusal::Invalid(option.values));
        }
        let is_native = option.native.admit(value);
        // Stable rustfmt takes the style from the edition. Each other supported value gives the layout that it asks for.
        if option.nightly && !self.nightly && (!is_native || key == "version") {
            return Err(Refusal::Nightly);
        }
        if !is_native {
            return Err(match option.migration {
                None => Refusal::Report,
                Some(migration) => Refusal::Unsupported {
                    values: option.native,
                    migration,
                },
            });
        }
        let options = &mut self.options;
        match value {
            Value::Flag(on) => match key {
                "hard_tabs" => options.hard_tabs = on,
                "use_field_init_shorthand" => options.use_field_init_shorthand = on,
                "merge_derives" => options.merge_derives = on,
                "match_block_trailing_comma" => options.match_block_trailing_comma = on,
                "match_arm_blocks" => options.match_arm_blocks = on,
                "force_multiline_blocks" => options.force_multiline_blocks = on,
                "trailing_semicolon" => options.trailing_semicolon = on,
                "overflow_delimited_expr" => options.overflow_delimited_expr = on,
                "condense_wildcard_suffixes" => options.condense_wildcard_suffixes = on,
                "reorder_impl_items" => options.reorder_impl_items = on,
                "reorder_imports" => options.reorder_imports = on,
                "wrap_comments" => options.wrap_comments = on,
                "normalize_comments" => options.normalize_comments = on,
                "remove_nested_parens" => options.remove_nested_parens = on,
                "force_explicit_abi" => options.force_explicit_abi = on,
                "disable_all_formatting" => options.disable_all_formatting = on,
                "normalize_doc_attributes" => options.normalize_doc_attributes = on,
                "format_strings" => options.format_strings = on,
                "format_macro_bodies" => options.format_macro_bodies = on,
                "empty_item_single_line" => options.empty_item_single_line = on,
                "struct_lit_single_line" => options.struct_lit_single_line = on,
                "fn_single_line" => options.fn_single_line = on,
                "where_single_line" => options.where_single_line = on,
                "space_before_colon" => options.space_before_colon = on,
                "space_after_colon" => options.space_after_colon = on,
                "spaces_around_ranges" => options.spaces_around_ranges = on,
                "combine_control_expr" => options.combine_control_expr = on,
                "match_arm_indent" => options.match_arm_indent = on,
                "format_generated_files" => self.keeps_generated = !on,
                "format_code_in_doc_comments" => self.doc_code = on,
                "merge_imports" => self.merge = on,
                _ => {}
            },
            Value::Number(n) => {
                // No row has more columns than this.
                let columns = u16::try_from(n).unwrap_or(u16::MAX);
                // A number of blank rows has a bound, because `blank_lines_lower_bound` adds them.
                let blank = u8::try_from(n).unwrap_or(u8::MAX);
                match key {
                    "max_width" => options.width.max = columns,
                    "tab_spaces" => options.tab_spaces = TabSpaces::new(columns.into()).unwrap_or(TabSpaces::DEFAULT),
                    "comment_width" => options.comment_width = columns.into(),
                    "doc_comment_code_block_width" => self.doc_width = columns,
                    "short_array_element_width_threshold" => {
                        options.short_array_element_width_threshold = columns.into();
                    }
                    "struct_field_align_threshold" => options.struct_field_align_threshold = columns.into(),
                    "enum_discrim_align_threshold" => options.enum_discrim_align_threshold = columns.into(),
                    "inline_attribute_width" => options.inline_attribute_width = columns.into(),
                    "blank_lines_lower_bound" => options.blank_lines_lower_bound = blank,
                    "blank_lines_upper_bound" => options.blank_lines_upper_bound = blank,
                    "generated_marker_line_search_limit" => {
                        self.generated_rows = usize::try_from(n).unwrap_or(usize::MAX);
                    }
                    _ => {
                        if let Some((_, row)) = ROW_WIDTHS.iter().find(|(name, _)| *name == key) {
                            options.width.rows[*row as usize] = Some(columns);
                        }
                    }
                }
            }
            Value::Text(text) => {
                let is = |name: &str| text.eq_ignore_ascii_case(name);
                match key {
                    "use_small_heuristics" if is("Max") => options.width.heuristics = Heuristics::Max,
                    "use_small_heuristics" if is("Off") => options.width.heuristics = Heuristics::Off,
                    "doc_comment_code_block_small_heuristics" => {
                        self.doc_heuristics = if is("Default") {
                            Some(Heuristics::Default)
                        } else if is("Max") {
                            Some(Heuristics::Max)
                        } else {
                            is("Off").then_some(Heuristics::Off)
                        };
                    }
                    "newline_style" if is("Unix") => options.newline_style = NewlineStyle::Unix,
                    "newline_style" if is("Windows") => options.newline_style = NewlineStyle::Windows,
                    "newline_style" if is("Native") => {
                        options.newline_style = if cfg!(windows) {
                            NewlineStyle::Windows
                        } else {
                            NewlineStyle::Unix
                        };
                    }
                    "style_edition" if is("2024") => self.style_edition = Some(StyleEdition::E2024),
                    "style_edition" => self.style_edition = Some(StyleEdition::E2021),
                    "version" if is("Two") => self.version = Some(StyleEdition::E2024),
                    "version" => self.version = Some(StyleEdition::E2021),
                    "hex_literal_case" if is("Upper") => options.hex_literal_case = HexLiteralCase::Upper,
                    "hex_literal_case" if is("Lower") => options.hex_literal_case = HexLiteralCase::Lower,
                    "match_arm_leading_pipes" if is("Always") => options.match_arm_leading_pipes = LeadingPipes::Always,
                    "match_arm_leading_pipes" if is("Preserve") => {
                        options.match_arm_leading_pipes = LeadingPipes::Preserve;
                    }
                    "fn_params_layout" | "fn_args_layout" => {
                        let layout = if is("Compressed") {
                            ParamsLayout::Compressed
                        } else if is("Vertical") {
                            ParamsLayout::Vertical
                        } else {
                            ParamsLayout::Tall
                        };
                        *(if key == "fn_args_layout" {
                            &mut self.args
                        } else {
                            &mut self.params
                        }) = Some(layout);
                    }
                    "imports_granularity" => {
                        self.granularity = Some(if is("Crate") {
                            ImportsGranularity::Crate
                        } else if is("Module") {
                            ImportsGranularity::Module
                        } else if is("Item") {
                            ImportsGranularity::Item
                        } else if is("One") {
                            ImportsGranularity::One
                        } else {
                            ImportsGranularity::Preserve
                        });
                    }
                    "group_imports" if is("StdExternalCrate") => options.group_imports = GroupImports::StdExternalCrate,
                    "group_imports" if is("One") => options.group_imports = GroupImports::One,
                    "imports_layout" if is("Vertical") => options.imports_layout = ImportsLayout::Vertical,
                    "imports_layout" if is("Horizontal") => options.imports_layout = ImportsLayout::Horizontal,
                    "imports_layout" if is("HorizontalVertical") => {
                        options.imports_layout = ImportsLayout::HorizontalVertical;
                    }
                    "imports_indent" => options.visual_imports = is("Visual"),
                    "type_punctuation_density" => options.compressed_types = is("Compressed"),
                    "brace_style" if is("AlwaysNextLine") => options.brace_style = ItemBrace::AlwaysNextLine,
                    "brace_style" if is("PreferSameLine") => options.brace_style = ItemBrace::PreferSameLine,
                    "control_brace_style" if is("AlwaysNextLine") => {
                        options.control_brace_style = ControlBrace::AlwaysNextLine;
                    }
                    "control_brace_style" if is("ClosingNextLine") => {
                        options.control_brace_style = ControlBrace::ClosingNextLine;
                    }
                    "trailing_comma" if is("Always") => options.trailing_comma = TrailingComma::Always,
                    "trailing_comma" if is("Never") => options.trailing_comma = TrailingComma::Never,
                    "float_literal_trailing_zero" if is("Always") => {
                        options.float_literal_trailing_zero = TrailingZero::Always;
                    }
                    "float_literal_trailing_zero" if is("IfNoPostfix") => {
                        options.float_literal_trailing_zero = TrailingZero::IfNoPostfix;
                    }
                    "float_literal_trailing_zero" if is("Never") => {
                        options.float_literal_trailing_zero = TrailingZero::Never;
                    }
                    "binop_separator" if is("Back") => options.binop_separator = SeparatorPlace::Back,
                    "edition" if is("2015") => self.edition = Some(Edition::E2015),
                    "edition" if is("2018") => self.edition = Some(Edition::E2018),
                    "edition" if is("2021") => self.edition = Some(Edition::E2021),
                    "edition" => self.edition = Some(Edition::E2024),
                    _ => {}
                }
            }
            Value::List(_) | Value::Other => {}
        }
        Ok(())
    }

    /// The key `edition`. It holds for a file without a crate. `cargo fmt` gives rustfmt the edition of the crate, and
    /// that edition wins.
    #[must_use]
    pub const fn edition(&self) -> Option<Edition> {
        self.edition
    }

    /// The options for a file of `edition`. The key `style_edition` selects the style, then the key `version`, then
    /// `edition`.
    #[must_use]
    pub fn options(&self, edition: Edition) -> Options {
        let style_edition = self.style_edition.or(self.version).unwrap_or(match edition {
            Edition::E2015 | Edition::E2018 | Edition::E2021 => StyleEdition::E2021,
            Edition::E2024 => StyleEdition::E2024,
        });
        let Width { max, heuristics, rows } = self.options.width;
        let width = |max: u16, heuristics| Width {
            max,
            heuristics,
            rows: rows.map(|columns| columns.map(|columns| columns.min(max))),
        };
        // The formatter needs some columns.
        let doc_width = self.doc_width.max(10).min(max);
        Options {
            style_edition,
            fn_params_layout: self.params.or(self.args).unwrap_or(ParamsLayout::Tall),
            imports_granularity: self.granularity.unwrap_or(if self.merge {
                ImportsGranularity::Crate
            } else {
                ImportsGranularity::Preserve
            }),
            width: width(max, heuristics),
            format_code_in_doc_comments: self
                .doc_code
                .then(|| width(doc_width, self.doc_heuristics.unwrap_or(heuristics))),
            generated_rows: if self.keeps_generated { self.generated_rows } else { 0 },
            ..self.options
        }
    }
}

impl Values {
    fn admit(self, value: Value<'_>) -> bool {
        match (self, value) {
            (Self::Flag, Value::Flag(_)) | (Self::List, Value::List(_)) | (Self::Empty, Value::List(0)) => true,
            (Self::Only(native), Value::Flag(on)) => on == native,
            (Self::Number(first, last), Value::Number(n)) => {
                usize::try_from(n).is_ok_and(|n| (first..=last).contains(&n))
            }
            (Self::Name(names), Value::Text(text)) => names.iter().any(|name| name.eq_ignore_ascii_case(text)),
            (Self::Version, Value::Text(_)) => true,
            (Self::Compatible, Value::Text(text)) => is_compatible(text),
            _ => false,
        }
    }
}

/// `1.x` and `1.x.y` admit each later version `1`.
fn is_compatible(requirement: &str) -> bool {
    let numbers = |version: &str| {
        let mut all = [0_u32; 3];
        let mut parts = version.trim().split('.');
        for number in &mut all {
            let Some(part) = parts.next() else { break };
            *number = part.parse().ok()?;
        }
        parts.next().is_none().then_some(all)
    };
    match (numbers(requirement), numbers(Settings::RUSTFMT)) {
        (Some(least), Some(this)) => least[0] == this[0] && least <= this,
        _ => false,
    }
}

impl fmt::Display for Values {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Flag => f.write_str("`true` or `false`"),
            Self::Only(on) => write!(f, "`{on}`"),
            Self::Number(0, usize::MAX) => f.write_str("a whole number"),
            Self::Number(first, usize::MAX) => write!(f, "a number from {first}"),
            Self::Number(first, last) => write!(f, "a number from {first} through {last}"),
            Self::Name(names) => {
                for (i, name) in names.iter().enumerate() {
                    let gap = match names.len() - i {
                        _ if i == 0 => "",
                        1 => " or ",
                        _ => ", ",
                    };
                    write!(f, "{gap}`\"{name}\"`")?;
                }
                Ok(())
            }
            Self::List => f.write_str("a list of strings"),
            Self::Empty => f.write_str("an empty list"),
            Self::Version => f.write_str("a version requirement"),
            Self::Compatible => write!(f, "a version from 1.0.0 through {}", Settings::RUSTFMT),
        }
    }
}

/// The reason behind the name of the key, as in "`skip_children` must be `false` for the native formatter".
impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => write!(f, "is not an option of rustfmt {}", Settings::RUSTFMT),
            Self::Nightly => f.write_str("has an effect only with a nightly toolchain"),
            Self::Invalid(values) => write!(f, "must be {values}"),
            Self::Report => f.write_str("selects a report that the native formatter does not have"),
            Self::Unsupported { values, .. } => write!(f, "must be {values} for the native formatter"),
        }
    }
}

impl core::error::Error for Refusal {}

/// One option of rustfmt.
struct Known {
    name: &'static str,
    /// Only nightly rustfmt reads the option.
    nightly: bool,
    /// The values that rustfmt reads.
    values: Values,
    /// The values that this formatter supports. The default is one of them.
    native: Values,
    /// Nothing for an option that changes only the reports of rustfmt.
    migration: Option<Migration>,
}

/// An option that works with each toolchain and each value. Stable rustfmt ignores some of these options.
const fn stable(name: &'static str, values: Values) -> Known {
    Known {
        name,
        nightly: false,
        values,
        native: values,
        migration: None,
    }
}

/// An option of stable rustfmt with a value that the formatter does not support.
const fn partial(name: &'static str, values: Values, native: Values) -> Known {
    Known {
        native,
        migration: Some(Reformat),
        ..stable(name, values)
    }
}

/// An option that stable rustfmt ignores. With such a toolchain, a value that this formatter does not support gives a
/// warning.
const fn nightly(name: &'static str, values: Values, native: Values, migration: Migration) -> Known {
    Known {
        migration: Some(migration),
        ..report(name, values, native)
    }
}

/// A nightly option that changes only what rustfmt reports.
const fn report(name: &'static str, values: Values, native: Values) -> Known {
    Known {
        nightly: true,
        native,
        ..stable(name, values)
    }
}

const NUMBER: Values = Values::Number(0, usize::MAX);
const HEURISTICS: Values = Values::Name(&["Default", "Max", "Off"]);
const DOC_HEURISTICS: Values = Values::Name(&["Inherit", "Default", "Max", "Off"]);
const NEWLINES: Values = Values::Name(&["Auto", "Native", "Unix", "Windows"]);
const EDITIONS: Values = Values::Name(&["2015", "2018", "2021", "2024"]);
const VERSIONS: Values = Values::Name(&["One", "Two"]);
const INDENTS: Values = Values::Name(&["Block", "Visual"]);
const PARAMETERS: Values = Values::Name(&["Tall", "Compressed", "Vertical"]);

const ROW_WIDTHS: [(&str, Row); ROWS] = [
    ("fn_call_width", Row::Call),
    ("attr_fn_like_width", Row::Attribute),
    ("struct_lit_width", Row::Record),
    ("struct_variant_width", Row::Variant),
    ("array_width", Row::Array),
    ("chain_width", Row::Chain),
    ("single_line_if_else_max_width", Row::IfElse),
    ("single_line_let_else_max_width", Row::LetElse),
];

/// Each option of rustfmt in its order. Three old names stand behind the option that replaced them.
///
/// Some options have an effect only with a value of another option that this formatter does not support. Such an option can
/// have each value. An option with one supported value has the default of rustfmt.
static OPTIONS: [Known; 87] = [
    partial("max_width", NUMBER, Number(*Width::SUPPORTED.start(), usize::MAX)),
    stable("hard_tabs", Flag),
    partial(
        "tab_spaces",
        NUMBER,
        Number(*TabSpaces::SUPPORTED.start(), *TabSpaces::SUPPORTED.end()),
    ),
    stable("newline_style", NEWLINES),
    nightly("indent_style", INDENTS, Name(&["Block"]), Reformat),
    stable("use_small_heuristics", HEURISTICS),
    stable("fn_call_width", NUMBER),
    stable("attr_fn_like_width", NUMBER),
    stable("struct_lit_width", NUMBER),
    stable("struct_variant_width", NUMBER),
    stable("array_width", NUMBER),
    stable("chain_width", NUMBER),
    stable("single_line_if_else_max_width", NUMBER),
    stable("single_line_let_else_max_width", NUMBER),
    stable("wrap_comments", Flag),
    stable("format_code_in_doc_comments", Flag),
    stable("doc_comment_code_block_width", NUMBER),
    stable("doc_comment_code_block_small_heuristics", DOC_HEURISTICS),
    stable("comment_width", NUMBER),
    stable("normalize_comments", Flag),
    stable("normalize_doc_attributes", Flag),
    stable("format_strings", Flag),
    // A matcher keeps its source with both values.
    stable("format_macro_matchers", Flag),
    stable("format_macro_bodies", Flag),
    nightly("skip_macro_invocations", List, Empty, Reformat),
    stable("hex_literal_case", Name(&["Preserve", "Upper", "Lower"])),
    stable(
        "float_literal_trailing_zero",
        Name(&["Preserve", "Always", "IfNoPostfix", "Never"]),
    ),
    stable("empty_item_single_line", Flag),
    stable("struct_lit_single_line", Flag),
    stable("fn_single_line", Flag),
    stable("where_single_line", Flag),
    stable("imports_indent", INDENTS),
    stable(
        "imports_layout",
        Name(&["Mixed", "Vertical", "Horizontal", "HorizontalVertical"]),
    ),
    stable(
        "imports_granularity",
        Name(&["Preserve", "Crate", "Module", "Item", "One"]),
    ),
    stable("merge_imports", Flag),
    stable("group_imports", Name(&["Preserve", "StdExternalCrate", "One"])),
    stable("reorder_imports", Flag),
    // This formatter keeps the order of the modules with both values.
    stable("reorder_modules", Flag),
    stable("reorder_impl_items", Flag),
    stable("type_punctuation_density", Name(&["Wide", "Compressed"])),
    stable("space_before_colon", Flag),
    stable("space_after_colon", Flag),
    stable("spaces_around_ranges", Flag),
    stable("binop_separator", Name(&["Front", "Back"])),
    stable("remove_nested_parens", Flag),
    stable("combine_control_expr", Flag),
    stable("short_array_element_width_threshold", NUMBER),
    stable("overflow_delimited_expr", Flag),
    stable("struct_field_align_threshold", NUMBER),
    stable("enum_discrim_align_threshold", NUMBER),
    stable("match_arm_blocks", Flag),
    stable("match_arm_leading_pipes", Name(&["Never", "Always", "Preserve"])),
    stable("match_arm_indent", Flag),
    stable("force_multiline_blocks", Flag),
    stable("fn_params_layout", PARAMETERS),
    stable("fn_args_layout", PARAMETERS),
    stable(
        "brace_style",
        Name(&["SameLineWhere", "AlwaysNextLine", "PreferSameLine"]),
    ),
    stable(
        "control_brace_style",
        Name(&["AlwaysSameLine", "AlwaysNextLine", "ClosingNextLine"]),
    ),
    stable("trailing_semicolon", Flag),
    stable("trailing_comma", Name(&["Vertical", "Always", "Never"])),
    stable("match_block_trailing_comma", Flag),
    stable("blank_lines_upper_bound", NUMBER),
    stable("blank_lines_lower_bound", NUMBER),
    stable("edition", EDITIONS),
    partial(
        "style_edition",
        Name(&["2015", "2018", "2021", "2024", "2027"]),
        EDITIONS,
    ),
    nightly("version", VERSIONS, VERSIONS, Reformat),
    stable("inline_attribute_width", NUMBER),
    stable("format_generated_files", Flag),
    stable("generated_marker_line_search_limit", NUMBER),
    stable("merge_derives", Flag),
    // Since Rust 2018, `try!` is no macro call. `r#try!(x)` stays.
    stable("use_try_shorthand", Flag),
    stable("use_field_init_shorthand", Flag),
    stable("force_explicit_abi", Flag),
    stable("condense_wildcard_suffixes", Flag),
    report("color", Name(&["Auto", "Always", "Never"]), Name(&["Auto"])),
    nightly("required_version", Version, Compatible, Remove),
    stable("unstable_features", Flag),
    stable("disable_all_formatting", Flag),
    nightly("skip_children", Flag, Only(false), Reformat),
    report("show_parse_errors", Flag, Only(true)),
    report("hide_parse_errors", Flag, Only(false)),
    report("error_on_line_overflow", Flag, Only(false)),
    report("error_on_unformatted", Flag, Only(false)),
    nightly("ignore", List, Empty, Reformat),
    nightly(
        "emit_mode",
        Name(&[
            "Files",
            "Stdout",
            "Coverage",
            "Checkstyle",
            "Json",
            "ModifiedLines",
            "Diff",
        ]),
        Name(&["Files"]),
        Remove,
    ),
    nightly("make_backup", Flag, Only(false), Remove),
    stable("print_misformatted_file_names", Flag),
];

#[cfg(test)]
mod tests {
    use super::{OPTIONS, Refusal, Settings, Value};
    use crate::{Heuristics, ImportsGranularity, NewlineStyle, Options, ParamsLayout, Row, StyleEdition, TabSpaces};
    use alloc::vec::Vec;
    use rsc_syntax::Edition;

    /// The list has the options of pinned rustfmt with their values, defaults and channels, and no other option. Each
    /// value of a stable option works, except in three options. A nightly option gives a stable project only a warning, and
    /// none when the layout follows its value. An option for the reports of rustfmt refuses no project.
    /// `options.txt` is the output of `rustfmt --unstable-features --help=config`. A wrong row refuses a project that sets
    /// a default value, or accepts a value that changes the layout only in rustfmt.
    #[test]
    fn the_list_has_the_options_of_rustfmt() {
        let set = |name, value| Settings::new(true).set(name, value);
        // Rustfmt reads these old names, but the help does not show them.
        let mut names = Vec::from(["merge_imports", "fn_args_layout", "hide_parse_errors"]);
        for row in include_str!("../tests/fixtures/rustfmt/options.txt").lines() {
            let Some((head, default)) = row.split_once(" Default: ") else {
                continue;
            };
            let (name, form) = head.trim().split_once(' ').expect("a name and its values");
            let stable = default.trim_end_matches(" (unstable)");
            let (default, values, wrong) = match form {
                "<boolean>" => (
                    Value::Flag(stable == "true"),
                    Vec::from([Value::Flag(true), Value::Flag(false)]),
                    Value::Number(1),
                ),
                "<unsigned integer>" => (
                    Value::Number(stable.parse().expect("a number")),
                    Vec::from([Value::Number(0), Value::Number(i64::from(u32::MAX))]),
                    Value::Number(-1),
                ),
                "<string>" => (Value::Text(stable), Vec::from([Value::Text(">=99")]), Value::Number(1)),
                _ if form.starts_with("[<string>") => (Value::List(0), Vec::from([Value::List(1)]), Value::Text("a")),
                _ => (
                    Value::Text(stable),
                    form.trim_matches(['[', ']'])
                        .split('|')
                        // Rustfmt cannot read this name.
                        .filter(|name| *name != "LimitedHorizontalVertical")
                        .map(|name| Value::Text(name.trim_end_matches(" (unstable)")))
                        .collect(),
                    Value::Text("a"),
                ),
            };
            assert_eq!(set(name, default), Ok(()), "{name}");
            for value in values {
                let (nightly, stable) = (set(name, value), Settings::new(false).set(name, value));
                let refused = matches!(nightly, Err(Refusal::Unsupported { .. } | Refusal::Report));
                assert!(refused || nightly == Ok(()), "{name} {value:?}");
                let reports = matches!(
                    name,
                    "color" | "show_parse_errors" | "error_on_line_overflow" | "error_on_unformatted"
                );
                assert_eq!(nightly == Err(Refusal::Report), refused && reports, "{name} {value:?}");
                if row.ends_with("(unstable)") {
                    // Stable rustfmt ignores `version`, so the edition gives the style.
                    let warns = refused || name == "version";
                    assert_eq!(
                        stable,
                        if warns { Err(Refusal::Nightly) } else { Ok(()) },
                        "{name} {value:?}"
                    );
                } else {
                    let partial = matches!(name, "max_width" | "tab_spaces" | "style_edition");
                    assert!(stable == nightly && (!refused || partial), "{name} {value:?}");
                }
            }
            for value in [wrong, Value::Other] {
                assert!(matches!(set(name, value), Err(Refusal::Invalid(_))), "{name} {value:?}");
            }
            names.push(name);
        }
        let mut known: Vec<&str> = OPTIONS.iter().map(|o| o.name).collect();
        names.sort_unstable();
        known.sort_unstable();
        assert_eq!(names, known);
        assert_eq!(set("ideal_width", Value::Number(80)), Err(Refusal::Unknown));
    }

    /// The keys give the options that rustfmt uses, in any order. `cargo fmt` gives rustfmt the edition of the crate, so the
    /// key `edition` does not select the style of a crate. A width above `max_width` gets the value of `max_width`.
    #[test]
    fn settings_give_the_options_that_rustfmt_uses() {
        let read = |keys: &[(&str, Value<'_>)]| {
            let mut settings = Settings::new(true);
            for (key, value) in keys {
                settings.set(key, *value).expect("a supported value");
            }
            settings
        };
        let (old, new) = (StyleEdition::E2021, StyleEdition::E2024);
        for (keys, styles) in [
            ([("edition", "2018"), ("newline_style", "auto")], [old, new]),
            ([("edition", "2024"), ("version", "one")], [old, old]),
            ([("version", "Two"), ("edition", "2021")], [new, new]),
            ([("version", "Two"), ("style_edition", "2021")], [old, old]),
            ([("style_edition", "2024"), ("version", "One")], [new, new]),
        ] {
            let settings = read(&keys.map(|(key, name)| (key, Value::Text(name))));
            for (edition, style) in [Edition::E2021, Edition::E2024].into_iter().zip(styles) {
                assert_eq!(settings.options(edition), Options::new(style), "{keys:?} {edition:?}");
            }
        }
        assert_eq!(
            read(&[("edition", Value::Text("2018"))]).edition(),
            Some(Edition::E2018)
        );

        let mut keys = [
            ("chain_width", Value::Number(400)),
            ("struct_lit_width", Value::Number(0)),
            ("max_width", Value::Number(120)),
            ("use_small_heuristics", Value::Text("max")),
            ("tab_spaces", Value::Number(2)),
            ("hard_tabs", Value::Flag(true)),
            ("newline_style", Value::Text("Windows")),
            ("use_field_init_shorthand", Value::Flag(true)),
            ("merge_derives", Value::Flag(false)),
            ("match_block_trailing_comma", Value::Flag(true)),
            ("comment_width", Value::Number(100)),
            ("required_version", Value::Text("1.5.2")),
            ("fn_args_layout", Value::Text("Compressed")),
            ("fn_params_layout", Value::Text("vertical")),
        ];
        for _ in 0..keys.len() {
            keys.rotate_left(1);
            let options = read(&keys).options(Edition::E2021);
            assert_eq!(
                (options.width.max_width(), options.width.heuristics()),
                (120, Heuristics::Max)
            );
            let rows = [Row::Chain, Row::Record, Row::Call].map(|row| options.width.row(row));
            assert_eq!(rows, [Some(120), Some(0), None]);
            assert_eq!((options.tab_spaces, options.hard_tabs), (TabSpaces(2), true));
            assert_eq!(options.newline_style, NewlineStyle::Windows);
            assert_eq!((options.use_field_init_shorthand, options.merge_derives), (true, false));
            assert_eq!((options.match_block_trailing_comma, options.comment_width), (true, 100));
            assert_eq!(options.fn_params_layout, ParamsLayout::Vertical);
        }
        // Rustfmt reads the old name only without the new one.
        for (keys, granularity) in [
            (&[("merge_imports", Value::Flag(true))][..], ImportsGranularity::Crate),
            (&[("merge_imports", Value::Flag(false))], ImportsGranularity::Preserve),
            (
                &[
                    ("imports_granularity", Value::Text("item")),
                    ("merge_imports", Value::Flag(true)),
                ],
                ImportsGranularity::Item,
            ),
        ] {
            assert_eq!(read(keys).options(Edition::E2021).imports_granularity, granularity);
        }
        for version in ["2.0", "1.13.0", "1.12.1", "=1.12.0", ">=99", "", "1.2.3.4"] {
            let found = Settings::new(true).set("required_version", Value::Text(version));
            assert!(matches!(found, Err(Refusal::Unsupported { .. })), "{version}");
        }
    }
}
