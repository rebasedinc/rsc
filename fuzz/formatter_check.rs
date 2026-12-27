//! Checks format stability and the handling of malformed syntax for each launch style and one project setting.
//! The formatter compares each layout with its source. A difference is a defect of a layout rule, so it fails here, also
//! when only one item keeps its source. An item whose layout never settles can keep its source.
//! All edits of a layout together give the layout, and the edits at one cursor give a source that parses.

use rsc_fmt::{
    ControlBrace, FormatError, GroupImports, Heuristics, HexLiteralCase, ImportsGranularity, ImportsLayout, ItemBrace,
    Layout, LeadingPipes, NewlineStyle, Options, ParamsLayout, Row, SeparatorPlace, StyleEdition, TabSpaces,
    TrailingComma, TrailingZero, Width, edits, format,
};
use rsc_syntax::{Edition, parse};

pub(crate) fn input(source: &[u8]) {
    // The bytes of each input also select the other settings, as a project can.
    let mix = source
        .iter()
        .fold(0_usize, |h, &b| h.wrapping_mul(31).wrapping_add(usize::from(b)));
    let heuristics = [Heuristics::Default, Heuristics::Max, Heuristics::Off][mix % 3];
    let newline_style = [NewlineStyle::Auto, NewlineStyle::Unix, NewlineStyle::Windows][mix / 3 % 3];
    let params = [ParamsLayout::Tall, ParamsLayout::Compressed, ParamsLayout::Vertical][mix / 107 % 3];
    let case = [HexLiteralCase::Preserve, HexLiteralCase::Upper, HexLiteralCase::Lower][mix / 109 % 3];
    let pipes = [LeadingPipes::Never, LeadingPipes::Always, LeadingPipes::Preserve][mix / 113 % 3];
    let granularity = [
        ImportsGranularity::Preserve,
        ImportsGranularity::Crate,
        ImportsGranularity::Module,
        ImportsGranularity::Item,
        ImportsGranularity::One,
    ][mix / 149 % 5];
    let groups = [
        GroupImports::Preserve,
        GroupImports::StdExternalCrate,
        GroupImports::One,
    ][mix / 151 % 3];
    let imports_layout = [
        ImportsLayout::Mixed,
        ImportsLayout::Vertical,
        ImportsLayout::Horizontal,
        ImportsLayout::HorizontalVertical,
    ][mix / 227 % 4];
    let brace_style = [
        ItemBrace::SameLineWhere,
        ItemBrace::AlwaysNextLine,
        ItemBrace::PreferSameLine,
    ][mix / 229 % 3];
    let control_brace_style = [
        ControlBrace::AlwaysSameLine,
        ControlBrace::AlwaysNextLine,
        ControlBrace::ClosingNextLine,
    ][mix / 233 % 3];
    let trailing_comma = [TrailingComma::Vertical, TrailingComma::Always, TrailingComma::Never][mix / 239 % 3];
    let zero = [
        TrailingZero::Preserve,
        TrailingZero::Always,
        TrailingZero::IfNoPostfix,
        TrailingZero::Never,
    ][mix / 241 % 4];
    let columns = |prime: usize| if mix / prime % 2 == 0 { 0 } else { mix / prime % 100 };
    let mut width = Width::new(10 + mix / 9 % 300, heuristics).expect("a supported width");
    let mut rest = mix / 138_816;
    for row in [
        Row::Call,
        Row::Attribute,
        Row::Record,
        Row::Variant,
        Row::Array,
        Row::Chain,
        Row::IfElse,
        Row::LetElse,
    ] {
        if rest % 3 == 0 {
            width = width.with_row(row, rest / 3 % 140);
        }
        rest /= 7;
    }
    let tab_spaces = TabSpaces::new(1 + mix / 2169 % 16).expect("a supported size");
    for edition in [Edition::E2015, Edition::E2018, Edition::E2021, Edition::E2024] {
        let tree = parse(source, edition);
        for style_edition in [StyleEdition::E2021, StyleEdition::E2024] {
            let setting = Options {
                width,
                newline_style,
                tab_spaces,
                use_field_init_shorthand: mix / 34704 % 2 == 0,
                merge_derives: mix / 69408 % 2 == 0,
                match_block_trailing_comma: mix / 97 % 2 == 0,
                comment_width: mix / 101 % 200,
                hard_tabs: mix / 103 % 2 == 0,
                reorder_imports: mix / 127 % 3 != 0,
                imports_granularity: granularity,
                group_imports: groups,
                fn_params_layout: params,
                force_explicit_abi: mix / 131 % 3 != 0,
                remove_nested_parens: mix / 137 % 3 != 0,
                hex_literal_case: case,
                short_array_element_width_threshold: mix / 139 % 20,
                match_arm_leading_pipes: pipes,
                match_arm_blocks: mix / 157 % 2 == 0,
                force_multiline_blocks: mix / 163 % 2 == 0,
                trailing_semicolon: mix / 167 % 2 == 0,
                binop_separator: [SeparatorPlace::Front, SeparatorPlace::Back][mix / 173 % 2],
                overflow_delimited_expr: mix / 179 % 2 == 0,
                condense_wildcard_suffixes: mix / 181 % 2 == 0,
                reorder_impl_items: mix / 191 % 2 == 0,
                wrap_comments: mix / 193 % 2 == 0,
                normalize_comments: mix / 197 % 2 == 0,
                normalize_doc_attributes: mix / 199 % 2 == 0,
                format_strings: mix / 223 % 2 == 0,
                format_code_in_doc_comments: (mix / 211 % 2 == 0).then_some(width),
                imports_layout,
                visual_imports: mix / 251 % 2 == 0,
                fn_single_line: mix / 257 % 2 == 0,
                where_single_line: mix / 263 % 2 == 0,
                empty_item_single_line: mix / 269 % 2 == 0,
                brace_style,
                control_brace_style,
                blank_lines_lower_bound: u8::from(mix / 271 % 4 == 0),
                blank_lines_upper_bound: [1, 0, 2][mix / 277 % 3],
                enum_discrim_align_threshold: columns(281),
                struct_field_align_threshold: columns(283),
                struct_lit_single_line: mix / 293 % 2 == 0,
                trailing_comma,
                space_before_colon: mix / 307 % 2 == 0,
                space_after_colon: mix / 311 % 2 == 0,
                spaces_around_ranges: mix / 313 % 2 == 0,
                compressed_types: mix / 317 % 2 == 0,
                inline_attribute_width: columns(331),
                combine_control_expr: mix / 337 % 2 == 0,
                float_literal_trailing_zero: zero,
                match_arm_indent: mix / 347 % 2 == 0,
                format_macro_bodies: mix / 349 % 2 == 0,
                ..Options::new(style_edition)
            };
            for options in [Options::new(style_edition), setting] {
                let first_error = tree.diagnostics().iter().find(|e| e.rejects_parse());
                if let Some(error) = first_error {
                    assert_eq!(format(tree.clone(), options), Err(FormatError::Syntax(error.clone())));
                    continue;
                }
                let is_row = |error: &FormatError| match error {
                    FormatError::Unqualified(range) => range.start <= range.end && range.end <= source.len(),
                    FormatError::Syntax(_) | FormatError::Changed(_) => false,
                };
                match format(tree.clone(), options) {
                    Ok(Layout { text, kept }) => {
                        assert!(kept.iter().all(is_row), "{kept:?}");
                        let again = parse(&text, edition);
                        assert!(again.diagnostics().iter().all(|e| !e.rejects_parse()));
                        assert!(matches!(format(again, options), Ok(second) if second.text == text));
                        let cursor = mix % (source.len() + 1);
                        let [all, some] = [0..source.len(), cursor..cursor].map(|range| {
                            let mut mixed = source.to_vec();
                            for (old, new) in edits(&tree, &text, range).into_iter().rev() {
                                mixed.splice(old, text[new].iter().copied());
                            }
                            mixed
                        });
                        assert_eq!(all, *text);
                        assert!(parse(&some, edition).diagnostics().iter().all(|e| !e.rejects_parse()));
                    }
                    Err(error) => assert!(is_row(&error), "{error:?}"),
                }
            }
        }
    }
}
