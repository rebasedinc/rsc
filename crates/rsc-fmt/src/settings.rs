//! The options of rustfmt as [`Options`] of this formatter.
//!
//! [`OPTIONS`] has a row for each option of rustfmt [`Settings::RUSTFMT`]. A row holds the values that rustfmt reads, the
//! values that this formatter supports, and the way to give up another value.

use self::Migration::{Reformat, Remove, RunOnce};
use self::Values::{Compatible, Empty, Flag, List, Name, Number, Only, Version};
use crate::{Heuristics, NewlineStyle, Options, ROWS, Row, StyleEdition, TabSpaces, Width};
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
    /// Run rustfmt with the key once more. Then remove the key. The formatter keeps the result.
    RunOnce,
    /// Remove the key. The formatter then writes its own layout.
    Reformat,
    /// Remove the key. It has no effect on the layout.
    Remove,
}

/// The reason that the formatter does not accept a key.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    /// Rustfmt has no such option.
    Unknown,
    /// Rustfmt rejects the value too.
    Invalid(Values),
    /// Rustfmt reads the value, but the formatter has no equivalent.
    Unsupported {
        /// The values that the formatter supports.
        values: Values,
        /// Stable rustfmt ignores the key and prints a warning.
        nightly: bool,
        /// How the project can give up the key.
        migration: Migration,
    },
}

/// The options that a project sets in its `rustfmt.toml` file, in any order.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    options: Options,
    edition: Option<Edition>,
    style_edition: Option<StyleEdition>,
    version: Option<StyleEdition>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            options: Options::new(StyleEdition::E2021),
            edition: None,
            style_edition: None,
            version: None,
        }
    }
}

impl Settings {
    /// The rustfmt whose options this formatter knows.
    pub const RUSTFMT: &'static str = "1.12.0";

    /// Read one key. A refused key changes nothing.
    pub fn set(&mut self, key: &str, value: Value<'_>) -> Result<(), Refusal> {
        let option = OPTIONS.iter().find(|o| o.name == key).ok_or(Refusal::Unknown)?;
        if !option.native.admit(value) {
            return Err(if option.values.admit(value) {
                Refusal::Unsupported {
                    values: option.native,
                    nightly: option.nightly,
                    migration: option.migration,
                }
            } else {
                Refusal::Invalid(option.values)
            });
        }
        let options = &mut self.options;
        match value {
            Value::Flag(on) => match key {
                "hard_tabs" => options.hard_tabs = on,
                "use_field_init_shorthand" => options.use_field_init_shorthand = on,
                "merge_derives" => options.merge_derives = on,
                "match_block_trailing_comma" => options.match_block_trailing_comma = on,
                _ => {}
            },
            Value::Number(n) => {
                // A width above 255 counts as `max_width`, which is smaller.
                let columns = u8::try_from(n).unwrap_or(u8::MAX);
                match key {
                    "max_width" => options.width.max = columns,
                    "tab_spaces" => options.tab_spaces = TabSpaces(columns),
                    "comment_width" => options.comment_width = columns.into(),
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
        Options {
            style_edition,
            width: Width {
                max,
                heuristics,
                rows: rows.map(|columns| columns.map(|columns| columns.min(max))),
            },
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
            Self::Number(first, last) if first == last => write!(f, "{first}"),
            Self::Number(0, usize::MAX) => f.write_str("a whole number"),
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

/// The reason behind the name of the key, as in "`wrap_comments` must be `false` for the native formatter".
impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => write!(f, "is not an option of rustfmt {}", Settings::RUSTFMT),
            Self::Invalid(values) => write!(f, "must be {values}"),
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
    migration: Migration,
}

/// An option of stable rustfmt.
const fn stable(name: &'static str, values: Values, native: Values, migration: Migration) -> Known {
    Known {
        name,
        nightly: false,
        values,
        native,
        migration,
    }
}

/// An option that stable rustfmt ignores.
const fn nightly(name: &'static str, values: Values, native: Values, migration: Migration) -> Known {
    Known {
        nightly: true,
        ..stable(name, values, native, migration)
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
    stable(
        "max_width",
        NUMBER,
        Number(*Width::SUPPORTED.start(), *Width::SUPPORTED.end()),
        Reformat,
    ),
    stable("hard_tabs", Flag, Flag, Reformat),
    stable(
        "tab_spaces",
        NUMBER,
        Number(*TabSpaces::SUPPORTED.start(), *TabSpaces::SUPPORTED.end()),
        Reformat,
    ),
    stable("newline_style", NEWLINES, NEWLINES, Remove),
    nightly("indent_style", INDENTS, Name(&["Block"]), Reformat),
    stable("use_small_heuristics", HEURISTICS, HEURISTICS, Reformat),
    stable("fn_call_width", NUMBER, NUMBER, Reformat),
    stable("attr_fn_like_width", NUMBER, NUMBER, Reformat),
    stable("struct_lit_width", NUMBER, NUMBER, Reformat),
    stable("struct_variant_width", NUMBER, NUMBER, Reformat),
    stable("array_width", NUMBER, NUMBER, Reformat),
    stable("chain_width", NUMBER, NUMBER, Reformat),
    stable("single_line_if_else_max_width", NUMBER, NUMBER, Reformat),
    stable("single_line_let_else_max_width", NUMBER, NUMBER, Reformat),
    nightly("wrap_comments", Flag, Only(false), RunOnce),
    nightly("format_code_in_doc_comments", Flag, Only(false), RunOnce),
    // Without `format_code_in_doc_comments`, these two have no effect.
    nightly("doc_comment_code_block_width", NUMBER, NUMBER, Remove),
    nightly(
        "doc_comment_code_block_small_heuristics",
        DOC_HEURISTICS,
        DOC_HEURISTICS,
        Remove,
    ),
    nightly("comment_width", NUMBER, NUMBER, Reformat),
    nightly("normalize_comments", Flag, Only(false), RunOnce),
    nightly("normalize_doc_attributes", Flag, Only(false), RunOnce),
    nightly("format_strings", Flag, Only(false), RunOnce),
    nightly("format_macro_matchers", Flag, Only(false), RunOnce),
    nightly("format_macro_bodies", Flag, Only(true), Reformat),
    nightly("skip_macro_invocations", List, Empty, Reformat),
    stable(
        "hex_literal_case",
        Name(&["Preserve", "Upper", "Lower"]),
        Name(&["Preserve"]),
        RunOnce,
    ),
    nightly(
        "float_literal_trailing_zero",
        Name(&["Preserve", "Always", "IfNoPostfix", "Never"]),
        Name(&["Preserve"]),
        RunOnce,
    ),
    nightly("empty_item_single_line", Flag, Only(true), Reformat),
    nightly("struct_lit_single_line", Flag, Only(true), Reformat),
    nightly("fn_single_line", Flag, Only(false), Reformat),
    nightly("where_single_line", Flag, Only(false), Reformat),
    nightly("imports_indent", INDENTS, Name(&["Block"]), Reformat),
    nightly(
        "imports_layout",
        Name(&[
            "Mixed",
            "Vertical",
            "Horizontal",
            "HorizontalVertical",
            "LimitedHorizontalVertical",
        ]),
        Name(&["Mixed"]),
        Reformat,
    ),
    nightly(
        "imports_granularity",
        Name(&["Preserve", "Crate", "Module", "Item", "One"]),
        Name(&["Preserve"]),
        RunOnce,
    ),
    nightly("merge_imports", Flag, Only(false), RunOnce),
    nightly(
        "group_imports",
        Name(&["Preserve", "StdExternalCrate", "One"]),
        Name(&["Preserve"]),
        RunOnce,
    ),
    stable("reorder_imports", Flag, Only(true), Reformat),
    // This formatter keeps the order of the modules with both values.
    stable("reorder_modules", Flag, Flag, Remove),
    nightly("reorder_impl_items", Flag, Only(false), RunOnce),
    nightly(
        "type_punctuation_density",
        Name(&["Wide", "Compressed"]),
        Name(&["Wide"]),
        Reformat,
    ),
    nightly("space_before_colon", Flag, Only(false), Reformat),
    nightly("space_after_colon", Flag, Only(true), Reformat),
    nightly("spaces_around_ranges", Flag, Only(false), Reformat),
    nightly("binop_separator", Name(&["Front", "Back"]), Name(&["Front"]), Reformat),
    stable("remove_nested_parens", Flag, Only(true), Reformat),
    nightly("combine_control_expr", Flag, Only(true), Reformat),
    stable("short_array_element_width_threshold", NUMBER, Number(10, 10), Reformat),
    nightly("overflow_delimited_expr", Flag, Only(false), Reformat),
    nightly("struct_field_align_threshold", NUMBER, Number(0, 0), Reformat),
    nightly("enum_discrim_align_threshold", NUMBER, Number(0, 0), Reformat),
    nightly("match_arm_blocks", Flag, Only(true), Reformat),
    stable(
        "match_arm_leading_pipes",
        Name(&["Never", "Always", "Preserve"]),
        Name(&["Never"]),
        Reformat,
    ),
    nightly("match_arm_indent", Flag, Only(true), Reformat),
    nightly("force_multiline_blocks", Flag, Only(false), Reformat),
    stable("fn_params_layout", PARAMETERS, Name(&["Tall"]), Reformat),
    stable("fn_args_layout", PARAMETERS, Name(&["Tall"]), Reformat),
    nightly(
        "brace_style",
        Name(&["SameLineWhere", "AlwaysNextLine", "PreferSameLine"]),
        Name(&["SameLineWhere"]),
        Reformat,
    ),
    nightly(
        "control_brace_style",
        Name(&["AlwaysSameLine", "AlwaysNextLine", "ClosingNextLine"]),
        Name(&["AlwaysSameLine"]),
        Reformat,
    ),
    nightly("trailing_semicolon", Flag, Only(true), Reformat),
    nightly(
        "trailing_comma",
        Name(&["Vertical", "Always", "Never"]),
        Name(&["Vertical"]),
        Reformat,
    ),
    stable("match_block_trailing_comma", Flag, Flag, Reformat),
    nightly("blank_lines_upper_bound", NUMBER, Number(1, 1), Reformat),
    nightly("blank_lines_lower_bound", NUMBER, Number(0, 0), Reformat),
    stable("edition", EDITIONS, EDITIONS, Remove),
    stable(
        "style_edition",
        Name(&["2015", "2018", "2021", "2024", "2027"]),
        Name(&["2021", "2024"]),
        Reformat,
    ),
    nightly("version", VERSIONS, VERSIONS, Reformat),
    nightly("inline_attribute_width", NUMBER, Number(0, 0), Reformat),
    nightly("format_generated_files", Flag, Only(true), Reformat),
    // With `format_generated_files`, it has no effect.
    nightly("generated_marker_line_search_limit", NUMBER, NUMBER, Remove),
    stable("merge_derives", Flag, Flag, Reformat),
    // Since Rust 2018, `try!` is no macro call. `r#try!(x)` stays.
    stable("use_try_shorthand", Flag, Flag, Remove),
    stable("use_field_init_shorthand", Flag, Flag, Reformat),
    stable("force_explicit_abi", Flag, Only(true), Reformat),
    nightly("condense_wildcard_suffixes", Flag, Only(false), RunOnce),
    nightly("color", Name(&["Auto", "Always", "Never"]), Name(&["Auto"]), Remove),
    nightly("required_version", Version, Compatible, Remove),
    nightly("unstable_features", Flag, Flag, Remove),
    stable("disable_all_formatting", Flag, Only(false), Reformat),
    nightly("skip_children", Flag, Only(false), Reformat),
    nightly("show_parse_errors", Flag, Only(true), Remove),
    nightly("hide_parse_errors", Flag, Only(false), Remove),
    nightly("error_on_line_overflow", Flag, Only(false), Remove),
    nightly("error_on_unformatted", Flag, Only(false), Remove),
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
    stable("print_misformatted_file_names", Flag, Only(false), Remove),
];

#[cfg(test)]
mod tests {
    use super::{OPTIONS, Refusal, Settings, Value};
    use crate::{Heuristics, NewlineStyle, Options, Row, StyleEdition, TabSpaces};
    use alloc::vec::Vec;
    use rsc_syntax::Edition;

    /// The list has the options of pinned rustfmt with their values, defaults and channels, and no other option.
    /// `options.txt` is the output of `rustfmt --unstable-features --help=config`. A wrong row refuses a project that sets
    /// a default value, or accepts a value that changes the layout only in rustfmt.
    #[test]
    fn the_list_has_the_options_of_rustfmt() {
        let set = |name, value| Settings::default().set(name, value);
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
                        .map(|name| Value::Text(name.trim_end_matches(" (unstable)")))
                        .collect(),
                    Value::Text("a"),
                ),
            };
            // The formatter has no style 2015, which is the default of rustfmt without Cargo.
            if name != "style_edition" {
                assert_eq!(set(name, default), Ok(()), "{name}");
            }
            for value in values {
                match set(name, value) {
                    Ok(()) => {}
                    Err(Refusal::Unsupported { nightly, .. }) => {
                        assert_eq!(nightly, row.ends_with("(unstable)"), "{name}")
                    }
                    Err(refusal) => panic!("{name} {value:?} {refusal}"),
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
            let mut settings = Settings::default();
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
        }
        for version in ["2.0", "1.13.0", "1.12.1", "=1.12.0", ">=99", "", "1.2.3.4"] {
            let found = Settings::default().set("required_version", Value::Text(version));
            assert!(matches!(found, Err(Refusal::Unsupported { .. })), "{version}");
        }
    }
}
