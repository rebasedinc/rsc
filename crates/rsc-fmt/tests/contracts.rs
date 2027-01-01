//! Independent examples of the formatter's source and macro contracts.

use std::borrow::Cow;

use rsc_fmt::{
    FormatError, GroupImports, Heuristics, ImportsGranularity, NewlineStyle, Options, Row, Settings, StyleEdition,
    TabSpaces, Value, Width, edits, format,
};
use rsc_syntax::{Edition, SyntaxTree, parse};

const STYLES: [StyleEdition; 2] = [StyleEdition::E2021, StyleEdition::E2024];
const EDITIONS: [Edition; 2] = [Edition::E2021, Edition::E2024];

fn check(source: &[u8], expected: &[u8], edition: Edition, style_edition: StyleEdition) {
    check_layout(source, expected, edition, Options::new(style_edition));
}

/// The layout of a file in which no item keeps its source.
fn layout<'a>(tree: &SyntaxTree<'a>, options: Options) -> Cow<'a, [u8]> {
    let layout = format(tree.clone(), options).expect("supported formatting");
    assert_eq!(layout.kept, []);
    layout.text
}

/// The first pass writes the target, and the second pass returns its input.
fn check_layout(source: &[u8], expected: &[u8], edition: Edition, options: Options) {
    let tree = parse(source, edition);
    let output = layout(&tree, options);
    assert_eq!(String::from_utf8_lossy(&output), String::from_utf8_lossy(expected));
    let second = parse(&output, edition);
    assert_eq!(second.diagnostics().len(), tree.diagnostics().len());
    assert!(matches!(layout(&second, options), Cow::Borrowed(b) if b == expected));
}

// These Rust 2021 inputs share one expected output across both style editions.
macro_rules! check_default_styles {
    ($path:literal) => {
        for style in STYLES {
            check(
                include_bytes!(concat!("fixtures/", $path, ".rs")),
                include_bytes!(concat!("fixtures/", $path, "-default.rs")),
                Edition::E2021,
                style,
            );
        }
    };
}

// The source and targets share a fixture name. Each case exercises all four language and style pairs.
macro_rules! check_launch {
    ($path:literal) => {
        check_launch_pairs(
            include_bytes!(concat!("fixtures/", $path, ".rs")),
            include_bytes!(concat!("fixtures/", $path, "-default.rs")),
        );
    };
    ($path:literal, by_style) => {
        check_launch_styles(
            include_bytes!(concat!("fixtures/", $path, ".rs")),
            include_bytes!(concat!("fixtures/", $path, "-2021.rs")),
            include_bytes!(concat!("fixtures/", $path, "-2024.rs")),
        );
    };
}

/// Each row of `issues.toml` is an open issue of rustfmt that a release claims to close. A layout that opens it again breaks the claim.
#[test]
fn claimed_issues_of_rustfmt_stay_closed() {
    for issue in include_str!("fixtures/issues.toml").split("\n[[issue]]\n").skip(1) {
        println!("{}", issue.lines().next().expect("a number"));
        let text = |key: &str| {
            let text = issue.split_once(&format!("\n{key} = '''\n"));
            text.map_or("", |(_, text)| text.split_once("'''").expect("the end of a text").0)
        };
        let edition = match issue.lines().find_map(|line| line.strip_prefix("edition = ")) {
            None => Edition::E2024,
            Some("\"2021\"") => Edition::E2021,
            Some("\"2018\"") => Edition::E2018,
            Some("\"2015\"") => Edition::E2015,
            Some(edition) => panic!("unknown edition {edition}"),
        };
        for style in ["2021", "2024"] {
            let mut settings = Settings::new(true);
            settings.set("style_edition", Value::Text(style)).expect("a style");
            for option in text("options").lines() {
                let (key, value) = option.split_once(" = ").expect("a value");
                let value = match (value, value.parse()) {
                    ("true" | "false", _) => Value::Flag(value == "true"),
                    (_, Ok(number)) => Value::Number(number),
                    _ => Value::Text(value.trim_matches('"')),
                };
                settings.set(key, value).expect("a supported option");
            }
            // A part that keeps its source also keeps the spaces in front of its rows. The rows get 3, 4 and 5 more in turn,
            // so they do not move as one block.
            let rows = text("source").split_inclusive('\n').enumerate();
            let moved: String = rows
                .map(|(at, row)| {
                    if row == "\n" {
                        row.into()
                    } else {
                        format!("{:1$}{row}", "", 3 + at % 3)
                    }
                })
                .collect();
            for source in [text("source"), &moved] {
                check_layout(
                    source.as_bytes(),
                    text("expected").as_bytes(),
                    edition,
                    settings.options(edition),
                );
            }
        }
    }
}

/// Rustfmt keeps the source of a statement when it has no place for a comment. The comment stays between its two parts,
/// or it goes in front of the code that holds both. A comment in front of a value or a body leaves the rest its layout.
/// The formatter kept the source of each of these statements. The comment of a struct without a field left its braces.
#[test]
fn a_comment_between_two_parts_leaves_the_code_its_layout() {
    let source = b"fn f() {
    let a=!/* b */c;
    let a=d[ // e
        1 ];
    let a:& /* f */ u8=g;
    let & /* h */ i=j;
    let a=< K as /* l */ M >::n( );
    let a=[ /* o */ ];
    p( // q
    );
    let a=r.s( ) // t
        ?;
    let a=|u| // v
        w(u);
    let a=X{ y:// z
        b( ),c };
    let a=async move /* d */ { e( ) };
    let a=A{ /* k */ };
    b(A{ // k
    });
    let A{
    // k
    }=a;
    match a // f
    {
    // g
    }
}
";
    let expected = b"fn f() {
    let a = !/* b */ c;
    let a = d[// e
        1];
    let a: & /* f */ u8 = g;
    let &/* h */ i = j;
    let a = /* l */ <K as M>::n();
    let a = [/* o */];
    p(
        // q
    );
    let a = r
        // t
        .s()?;
    let a = |u| {
        // v
        w(u)
    };
    let a = X {
        y: // z
            b(),
        c,
    };
    let a = async move /* d */ { e() };
    let a = A { /* k */ };
    b(A {
        // k
    });
    let A {
        // k
    } = a;
    match a
    // f
    {
        // g
    }
}
";
    check_launch_pairs(source, expected);
}

/// The later rows of a block comment behind code start in the column of its first row. Between two operands, the comment
/// has its own row. The rows started at the statement, or they moved in each pass behind `unsafe`.
#[test]
fn the_rows_of_a_comment_behind_code_stay_together() {
    let source = b"fn f() {
  let a=/* b
         * c
         */1;
  let a=1/* b
          * c
          */;
  let a=b.c( )&&/* d
                 * e
                 */ f( );
  unsafe /* b
          * c
          */{ d( ) }
}
";
    let expected = b"fn f() {
    let a = /* b
             * c
             */ 1;
    let a = 1 /* b
               * c
               */;
    let a = b.c()
        /* d
         * e
         */
        && f();
    unsafe /* b
            * c
            */ {
        d()
    }
}
";
    check_launch_pairs(source, expected);
}

/// A line comment beside a colon hides the type behind it, so the type starts a row one level deeper. A comment in front of
/// the colon of a parameter goes above the parameter. These items kept their source.
#[test]
fn a_line_comment_beside_a_colon_leaves_the_type_its_layout() {
    let source = b"const A // b
:u8=1;
static C: // d
 Vec< u8 >=e;
struct F { g // h
 :u8, i: // j
 Vec< u8 >, }
fn k(l // m
 :u8, n: // o
 Vec< u8 >) { p(|q: // r
 u8| s( )); }
";
    let expected = b"const A: // b
    u8 = 1;
static C: // d
    Vec<u8> = e;
struct F {
    g: // h
        u8,
    i: // j
        Vec<u8>,
}
fn k(
    // m
    l: u8,
    n: // o
        Vec<u8>,
) {
    p(
        |q: // r
             u8| s(),
    );
}
";
    check_launch_pairs(source, expected);
}

/// `(..)` and `(..,)` are the same pattern. A line comment behind the dots needs the comma, and the item kept its source.
#[test]
fn a_tuple_pattern_of_two_dots_can_get_a_comma() {
    let source = b"fn f((.. // a
): (u8, u8)) {
  let (.. // b
  )=c;
}
";
    let expected = b"fn f(
    (
        .., // a
    ): (u8, u8),
) {
    let (
        .., // b
    ) = c;
}
";
    check_launch_pairs(source, expected);
}

/// Style 2021 never breaks a slice pattern. A comment in it made rustfmt keep the rows of the complete `match`. The layout
/// around the comment put the pattern on one row of 159 columns (termwiz). The statement now keeps its rows.
#[test]
fn a_comment_does_not_make_a_row_longer() {
    let source = b"fn f() {
    match parameters {
        [Parameter::Mark(b':'), Parameter::Integer(6), Parameter::Mark(b':'),
            /* no color space */ Parameter::Mark(b':'), red, Parameter::Mark(b':'), green] => rgb(red,green),
    }
    let a=b;
}
";
    let older = b"fn f() {
    match parameters {
        [Parameter::Mark(b':'), Parameter::Integer(6), Parameter::Mark(b':'),
            /* no color space */ Parameter::Mark(b':'), red, Parameter::Mark(b':'), green] => rgb(red,green),
    }
    let a = b;
}
";
    let newer = b"fn f() {
    match parameters {
        [
            Parameter::Mark(b':'),
            Parameter::Integer(6),
            Parameter::Mark(b':'),
            /* no color space */ Parameter::Mark(b':'),
            red,
            Parameter::Mark(b':'),
            green,
        ] => rgb(red, green),
    }
    let a = b;
}
";
    check_launch_styles(source, older, newer);
}

/// A vector of short strings at the 100-column limit keeps one argument row between
/// the brackets. One more column splits that row. The 2021 style flattened the first call.
#[test]
fn vector_arguments_at_the_last_column() {
    let source = br#"fn use_it() {
    if true {
        if true {
            let data = vec!["xxxxxxxx", "world", "how", "are", "you", "doing", "today", "I", "am",];
            let data = vec!["xxxxxxxxx", "world", "how", "are", "you", "doing", "today", "I", "am",];
        }
    }
}
"#;
    let expected = br#"fn use_it() {
    if true {
        if true {
            let data = vec![
                "xxxxxxxx", "world", "how", "are", "you", "doing", "today", "I", "am",
            ];
            let data = vec![
                "xxxxxxxxx",
                "world",
                "how",
                "are",
                "you",
                "doing",
                "today",
                "I",
                "am",
            ];
        }
    }
}
"#;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A long one-row macro call wraps its arguments when each argument is an expression.
/// A comparison, a shift, a try, a cast, a mutable borrow or a path in a turbofish kept the row past the limit or beside its caller.
/// A cast and a try keep a format argument simple, so short arguments can share a row.
#[test]
fn wrap_macro_arguments_with_comparisons_casts_and_tries() {
    let source = br#"fn f() -> Result<()> {
    assert!(mid.as_radians().abs() < EPSILON, "Expected shortest path through zero, but got {}", mid.as_radians());
    assert_eq!(read_header(&mut reader)?.length_in_bytes, expected_length_of_the_header_in_bytes_for_this_case);
    println!("{} {} {}", first_value_with_a_long_name, second_value as u32, third_value_with_a_long_name?);
    assert!(buf.len() >= usize::try_from(total_bytes).unwrap_or(usize::MAX), "output buffer too short", total_bytes);
    assert!(first_value_with_a_long_name << 2 <= second_value_with_a_long_name >> 1, "shifted values must be ordered");
    let _ = write!(&mut text.0, "{rendered_object_count}/{total_mesh_count} meshes rendered");
    Err(format!("Loaded {}:{}", core::any::type_name::<Self::Asset>(), N))
}
"#;
    let expected = br#"fn f() -> Result<()> {
    assert!(
        mid.as_radians().abs() < EPSILON,
        "Expected shortest path through zero, but got {}",
        mid.as_radians()
    );
    assert_eq!(
        read_header(&mut reader)?.length_in_bytes,
        expected_length_of_the_header_in_bytes_for_this_case
    );
    println!(
        "{} {} {}",
        first_value_with_a_long_name, second_value as u32, third_value_with_a_long_name?
    );
    assert!(
        buf.len() >= usize::try_from(total_bytes).unwrap_or(usize::MAX),
        "output buffer too short",
        total_bytes
    );
    assert!(
        first_value_with_a_long_name << 2 <= second_value_with_a_long_name >> 1,
        "shifted values must be ordered"
    );
    let _ = write!(
        &mut text.0,
        "{rendered_object_count}/{total_mesh_count} meshes rendered"
    );
    Err(format!(
        "Loaded {}:{}",
        core::any::type_name::<Self::Asset>(),
        N
    ))
}
"#;
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
}

/// A chained comparison and a `quote!` interpolation are no expressions. Rustfmt keeps such a call and still splits the chain.
/// The formatter read `arg!(-c --config <FILE> "...")` as comparisons, and a nested `#idx` hid the chain width.
#[test]
fn keep_macro_arguments_that_are_no_expressions() {
    let source = br#"fn f() {
    let gets = fields.iter().enumerate().map(|(idx, _)| quote!(row.try_get(#idx)?));
    let sets = fields.iter().enumerate().map(|(idx, _)| quote!(row.try_set(#idx)));
    let m = Command::new("myprog").arg(arg!(-c --config <FILE> "Sets a custom config file and a long text")).arg(x);
}
"#;
    let expected = br#"fn f() {
    let gets = fields
        .iter()
        .enumerate()
        .map(|(idx, _)| quote!(row.try_get(#idx)?));
    let sets = fields
        .iter()
        .enumerate()
        .map(|(idx, _)| quote!(row.try_set(#idx)));
    let m = Command::new("myprog")
        .arg(arg!(-c --config <FILE> "Sets a custom config file and a long text"))
        .arg(x);
}
"#;
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
}

/// Removing a delimiter selects another macro arm. Splitting joint punctuation changes a procedural macro's input.
/// No operator contains a comma, so a comma gets the space of a call, as in rustfmt.
#[test]
fn preserve_macro_input_and_format_its_caller() {
    let rules = b"macro_rules! p { ((($x:ident))) => {1}; (($x:ident)) => {2}; }\n";
    let source = [rules.as_slice(), b"const V:u8=p!(((x)));const _:()=assert!(V == 1);"].concat();
    let expected = b"macro_rules! p {
    ((($x:ident))) => {
        1
    };
    (($x:ident)) => {
        2
    };
}
const V: u8 = p!(((x)));
const _: () = assert!(V == 1);
";
    for edition in EDITIONS {
        for style in STYLES {
            check(&source, expected, edition, style);
            check(
                b"const V:bool=joint!(a+-b);",
                b"const V: bool = joint!(a +-b);\n",
                edition,
                style,
            );
            check(
                b"fn observed()->usize{vec![1,-2].len()}",
                b"fn observed() -> usize {\n    vec![1, -2].len()\n}\n",
                edition,
                style,
            );
            check(
                b"fn f(){p!(# # #);p!(x, ,y);}",
                b"fn f() {\n    p!(# # #);\n    p!(x, ,y);\n}\n",
                edition,
                style,
            );
            check(
                br##"fn f(){p!( "a,b",x,r#","# );}"##,
                br##"fn f() {
    p!("a,b", x, r#","#);
}
"##,
                edition,
                style,
            );
        }
    }
}

/// Each cfg_select branch uses the enclosing module's indentation. Copying the group kept both functions on one line.
#[test]
fn cfg_select_indents_each_branch_and_item() {
    let source = b"mod m { cfg_select! { any(test, unix) => { fn one() {} fn two() {} } _ => { use core::mem; } } }";
    let expected = b"mod m {
    cfg_select! {
        any(test, unix) => {
            fn one() {}
            fn two() {}
        }
        _ => {
            use core::mem;
        }
    }
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// An expression branch can stay on one line. Expanding it added line breaks to every platform constant.
#[test]
fn cfg_select_keeps_a_lone_expression_compact() {
    let source = b"const N: usize = cfg_select! { unix => { 1 } _ => { 2 } };";
    let expected = b"const N: usize = cfg_select! {
    unix => { 1 }
    _ => { 2 }
};
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A local cfg_select can read nested delimiters and commas. A comment used to prevent indentation of every branch.
#[test]
fn cfg_select_keeps_branch_tokens_and_indents_comments() {
    let source = b"fn f(){cfg_select! { unix => /* branch */ {{ one(); two() }}, _ => { fallback } }}";
    let expected = b"fn f() {
    cfg_select! {
        unix =>
        /* branch */
        {{
            one();
            two()
        }},
        _ => { fallback }
    }
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A list of predicates uses the attribute width. Each nested list counts its own indentation.
/// The formatter kept long predicates on one line and moved a brace at the margin.
#[test]
fn cfg_predicates_use_the_attribute_list_width() {
    check_launch!("chain-width/cfg-lists");
}

/// A closure inside a macro uses the caller's indentation. An opaque group left its nested condition over the margin.
#[test]
fn macro_closure_wraps_the_condition_at_its_own_depth() {
    let source = br#"fn f() {
    run!(|item| {

        let x = a;
        if let Some(key) = b.get_by_key_with_fallback("xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx") {
            return key;
        }

    });
}"#;
    let expected = br#"fn f() {
    run!(|item| {
        let x = a;
        if let Some(key) =
            b.get_by_key_with_fallback("xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx")
        {
            return key;
        }
    });
}
"#;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A closure in a macro gets the layout of a closure. Only `stringify!` shows the gap after `*`, and Rust documents its spacing as unstable.
/// The formatter kept `(* data)` and both blank lines.
#[test]
fn macro_closure_gets_closure_spacing() {
    let source = b"fn f() {
    work!(|job| {

        let value = job();
        (* data).a

    });
}
";
    let expected = b"fn f() {
    work!(|job| {
        let value = job();
        (*data).a
    });
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A macro argument gets the spacing of a call. Only `stringify!` shows those gaps, and Rust documents its spacing as unstable.
/// A joint pair such as `+-` stays joint, and `1 . 0` keeps three tokens. The formatter kept `& value`, `* x`, `T :: VALUE` and `a+b`.
/// It also kept the gaps of a group wider than 62 columns, of a macro in a horizontal list and around a record brace.
#[test]
fn macro_arguments_get_call_spacing_and_keep_tokens() {
    check_launch_pairs(
        b"fn f(){events!(Level::TRACE, result = core::debug(& value), \"return\");}",
        b"fn f() {\n    events!(Level::TRACE, result = core::debug(&value), \"return\");\n}\n",
    );
    for style in STYLES {
        check(
            b"fn f(){read!( ( * x ) . name, T  ::  VALUE, U::OTHER );joint!(a+-b, c+d);call!(1 . 0, a+b);}",
            b"fn f() {\n    read!((*x).name, T::VALUE, U::OTHER);\n    joint!(a +-b, c + d);\n    call!(1 .0, a + b);\n}\n",
            Edition::E2021,
            style,
        );
        check(
            b"fn f(){foo!(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa+bbbbbbbbbbbb);x(a, foo!(b+c), d);foo!(Test{field: 1}, Point {x:1, y:2});}",
            b"fn f() {\n    foo!(aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa + bbbbbbbbbbbb);\n    x(a, foo!(b + c), d);\n    foo!(Test { field: 1 }, Point { x: 1, y: 2 });\n}\n",
            Edition::E2021,
            style,
        );
    }
}

/// A field dot can lose spaces. Joining numeric tokens or changing a literal can change the macro input.
#[test]
fn macro_chains_keep_their_tokens() {
    for style in STYLES {
        check(
            br#"fn f(){call!(first, x() . read("a . b") . field);call!(1 . 0);}"#,
            br#"fn f() {
    call!(first, x().read("a . b").field);
    call!(1 .0);
}
"#,
            Edition::E2021,
            style,
        );
    }
}

/// The selected style orders numbered imports independently of the language edition.
#[test]
fn import_order_uses_style_edition() {
    let source = b"use foo2;use foo10;";
    for edition in EDITIONS {
        check(source, b"use foo10;\nuse foo2;\n", edition, StyleEdition::E2021);
        check(source, b"use foo2;\nuse foo10;\n", edition, StyleEdition::E2024);
    }
    let aliases = b"use path::item as z;use path::item as a;use path::item;";
    for style in STYLES {
        check(
            aliases,
            b"use path::item as z;\nuse path::item as a;\nuse path::item;\n",
            Edition::E2021,
            style,
        );
    }
}

/// The leading double colon affects the first import segment. Dropping it puts external paths after local names.
#[test]
fn absolute_import_order_keeps_the_root() {
    let source = b"use app::start; use ::zed::Config; use crate::X; use _hidden::Key; use ::Zoo::Y;use ::api::T;";
    for edition in EDITIONS {
        check(
            source,
            b"use crate::X;\nuse ::Zoo::Y;\nuse ::api::T;\nuse ::zed::Config;\nuse _hidden::Key;\nuse app::start;\n",
            edition,
            StyleEdition::E2021,
        );
        check(
            source,
            b"use crate::X;\nuse _hidden::Key;\nuse ::Zoo::Y;\nuse ::api::T;\nuse ::zed::Config;\nuse app::start;\n",
            edition,
            StyleEdition::E2024,
        );
    }
}

/// A derived field can hold a callable trait. Treating its inputs as a function pointer splits the wrong list.
#[test]
fn callable_trait_keeps_its_bounds_on_continuation_lines() {
    let source = b"#[derive(Default)]
struct Callbacks {
    pub(super) make_alias_region: Option<
        Box<
            dyn Fn(&mut ir::AliasRegionSet, ir::Type, ir::StackSlot, u32) -> Option<ir::AliasRegion>
                + Send
                + Sync,
        >,
    >,
}
";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A single-element tuple retains its comma. An argument list permits removal of its trailing comma.
#[test]
fn comma_belongs_to_its_list() {
    let source = b"fn f(){one(a,);let t=(a,);let a=[3,];let two=(4,5,);}";
    let expected = b"fn f() {\n    one(a);\n    let t = (a,);\n    let a = [3];\n    let two = (4, 5);\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// Nested tuple fields follow the selected style. An integer receiver keeps the space that separates its field.
/// A comment breaks the chain. Treating two indices as one token delayed the second break until the next pass.
#[test]
fn tuple_fields_keep_their_indices() {
    let source = b"fn f(t:((u8,),),name1:(u8,))->u8{t.0.0+t.0 .0+name1 .0}";
    check(
        source,
        b"fn f(t: ((u8,),), name1: (u8,)) -> u8 {\n    t.0 .0 + t.0 .0 + name1.0\n}\n",
        Edition::E2021,
        StyleEdition::E2021,
    );
    check(
        source,
        b"fn f(t: ((u8,),), name1: (u8,)) -> u8 {\n    t.0.0 + t.0.0 + name1.0\n}\n",
        Edition::E2021,
        StyleEdition::E2024,
    );
    let chain = b"fn f(){parent /* note */.0.1.2;}";
    check(
        chain,
        b"fn f() {\n    parent /* note */\n        .0\n         .1\n         .2;\n}\n",
        Edition::E2021,
        StyleEdition::E2021,
    );
    check(
        chain,
        b"fn f() {\n    parent /* note */\n        .0\n        .1\n        .2;\n}\n",
        Edition::E2021,
        StyleEdition::E2024,
    );
    for style in STYLES {
        check(
            b"fn g(){let n=1 .0;}",
            b"fn g() {\n    let n = 1 .0;\n}\n",
            Edition::E2021,
            style,
        );
    }
    formatter_check::input(source);
}

/// A where clause can follow a multiline parameter list. The semicolon terminates a trait method's last bound.
/// The empty impl uses the width of the emitted predicate. Counting an omitted binder changed the second pass.
#[test]
fn empty_impl_measures_the_printed_where_clause() {
    let source =
        b"impl<F> Holder<F> where F: for<> Fn(ApplicationResponseWithDeserializedPayloadAndTransportMetadata) + Send {}";
    let expected =
        b"impl<F> Holder<F> where F: Fn(ApplicationResponseWithDeserializedPayloadAndTransportMetadata) + Send {}\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A body with only an inner attribute is not empty. Its item kept the source, because the layout lost the attribute.
/// Rustfmt still deletes it.
#[test]
fn an_inner_attribute_is_a_body() {
    let source = b"impl  A { #![allow(a)] }
impl<T> B for C<T> where T: Copy { #![allow(a)] #![allow(b)] }
unsafe trait D: Send { #![allow(a)] }
trait E { //! Text.
}
";
    let expected = b"impl A {
    #![allow(a)]
}
impl<T> B for C<T>
where
    T: Copy,
{
    #![allow(a)]
    #![allow(b)]
}
unsafe trait D: Send {
    #![allow(a)]
}
trait E {
    //! Text.
}
";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// The header includes the associated type. A second width check split its arguments after the predicate fit.
#[test]
fn empty_impl_keeps_the_fitted_type_arguments() {
    let source = b"impl<'a,T> ExactSizeIterator for ChunkValueStream<'a,T> where T: ExactSizeIterator<Item=ValueTy> {}";
    let expected =
        b"impl<'a, T> ExactSizeIterator for ChunkValueStream<'a, T> where T: ExactSizeIterator<Item = ValueTy> {}\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The comma of the only predicate stands in front of its comments. It went into the last line comment, once in each
/// pass, and the file was declined. rustfmt still adds it there.
#[test]
fn a_comment_behind_the_only_predicate_receives_no_comma() {
    let source = b"impl<A> Send for B<A> where A: Send // a\n// b\n{}\nimpl<A> Send for B<A> where A: Send // a\n{}\n";
    let expected = b"impl<A> Send for B<A>
where
    A: Send, // a
             // b
{
}
impl<A> Send for B<A> where A: Send // a
{
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// An empty impl can share its header with one predicate. A lifetime bound can force the other bounds onto separate lines.
#[test]
fn where_clause_ends_at_its_owner() {
    let source = b"trait A{fn foo<T>(&self) where T:X;}fn f<T>(v:T) where T: Copy+Clone {}";
    let expected =
        b"trait A {\n    fn foo<T>(&self)\n    where\n        T: X;\n}\nfn f<T>(v: T)\nwhere\n    T: Copy + Clone,\n{\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
        check(
            include_bytes!("fixtures/where-layout/source.rs"),
            include_bytes!("fixtures/where-layout/default.rs"),
            Edition::E2021,
            style,
        );
    }
}

/// A syntax error keeps every original byte and reports the parser's first rejecting diagnostic.
#[test]
fn syntax_error_retains_the_complete_file() {
    let original = b"fn before(){} fn damaged( {";
    let tree = parse(original, Edition::E2024);
    let diagnostic = tree
        .diagnostics()
        .iter()
        .find(|d| d.rejects_parse())
        .expect("delimiter diagnostic");
    for style_edition in STYLES {
        assert_eq!(
            format(tree.clone(), Options::new(style_edition)),
            Err(FormatError::Syntax(diagnostic.clone()))
        );
        assert_eq!(tree.source(), original);
    }
}

/// A list nests on its left side. A rule that calls itself for each element ends the process: a thread has 2 MiB of stack.
/// The program and its tests use threads of that size. Rustfmt ends with a stack overflow at a few thousand elements.
#[test]
fn long_lists_need_no_deep_stack() {
    let stripped = |s: &[u8]| -> Vec<u8> { s.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect() };
    for element in [
        " + bb",
        " + bb - c",
        " && bb || c",
        " as u8",
        "?",
        ".b",
        ".b()",
        "()",
        "[1]",
        "::b",
    ] {
        let source = format!("fn f() {{ a{} }}\n", element.repeat(1500));
        let tree = parse(source.as_bytes(), Edition::E2021);
        for style in STYLES {
            let output = layout(&tree, Options::new(style));
            assert_eq!(stripped(&output), stripped(source.as_bytes()), "{element}");
        }
    }
    let source = format!(
        "fn f() {{ if a {{ 1 }}{} else {{ 2 }} }}\n",
        " else if a { 1 }".repeat(1500)
    );
    let branches = " else if a {\n        1\n    }".repeat(1500);
    let expected = format!("fn f() {{\n    if a {{\n        1\n    }}{branches} else {{\n        2\n    }}\n}}\n");
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// Each indentation needs its own layout. Reusing a result for a narrower row breaks the last sum too early.
#[test]
fn a_nested_sum_uses_the_space_left_on_each_row() {
    let source = format!("fn f() {{ {}x{} }}\n", "a + (b * ".repeat(12), ")".repeat(12));
    let expected = b"fn f() {
    a + (b * a
        + (b * a
            + (b * a
                + (b * a
                    + (b * a
                        + (b * a + (b * a + (b * a + (b * a + (b * a + (b * a + (b * x))))))))))))
}
";
    for style in STYLES {
        check(source.as_bytes(), expected, Edition::E2021, style);
    }
}

/// An item keeps its source when it nests deeper than the stack permits, or when it needs too many layouts. Its reason
/// names the row, and the other items get their layout. One generated function made the formatter refuse its file.
#[test]
fn a_deep_item_keeps_only_its_own_source() {
    fn layout_of(open: &str, close: &str, levels: usize) -> (bool, bool) {
        let deep = format!("fn  deep() {{ {}x{} }}", open.repeat(levels), close.repeat(levels));
        let source = format!("mod m {{\nfn  a() {{}}\n{deep}\nfn  b() {{}}\n}}\n");
        let kept = format!("mod m {{\n    fn a() {{}}\n    {deep}\n    fn b() {{}}\n}}\n");
        let tree = parse(source.as_bytes(), Edition::E2021);
        let [older, newer] = STYLES.map(|style| {
            let layout = format(tree.clone(), Options::new(style)).expect("a layout");
            let row = source.find("fn  deep").expect("a function");
            match &layout.kept[..] {
                [] => {}
                [FormatError::Unqualified(range)] => assert_eq!(*range, row..row + deep.len(), "{open}"),
                kept => panic!("{open}: {kept:?}"),
            }
            assert_eq!(layout.kept.is_empty(), *layout.text != *kept.as_bytes(), "{open}");
            layout.kept.is_empty()
        });
        (older, newer)
    }
    let work = || {
        for (open, close, levels) in [
            ("(", ")", 200),
            ("f(", ")", 200),
            ("m!(", ")", 100),
            ("m! { a => ", "}", 200),
            ("'a: loop { ", " }", 60),
        ] {
            assert_eq!(layout_of(open, close, levels), (true, true), "{open}");
        }
        for (open, close, levels) in [
            ("(", ")", 4000),
            ("f(", ")", 4000),
            ("a + (b * ", ")", 40),
            // Each level holds a list that is too short for a loop.
            ("(", " + a - b + a - b + a - b + a - b + a - b + a - b + a - b)", 60),
        ] {
            assert_eq!(layout_of(open, close, levels), (false, false), "{open}");
        }
    };
    // The frames of a build without optimization are four times as large.
    let stack = if cfg!(debug_assertions) { 8 << 20 } else { 2 << 20 };
    let thread = std::thread::Builder::new().stack_size(stack).spawn(work);
    thread.expect("a thread").join().expect("each source gives a result");
}

/// An item without a layout keeps its source, and the other items get their layout.
/// A row past the line limit after a brace macro or a skipped item made the formatter decline the complete file.
#[test]
fn keep_an_item_without_a_layout_and_format_the_others() {
    let source =
        b"cfg_rt! { mod budget; pub use budget::consume_budget; mod unconstrained; pub use unconstrained::{unconstrained, Unconstrained}; } // budget
#[rustfmt::skip] const T: [u8; 26] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26]; // table
fn f() { let x = 1; g(x) }
";
    let expected = [&source[..source.len() - 27], b"fn f() {\n    let x = 1;\n    g(x)\n}\n"].concat();
    for edition in EDITIONS {
        for style in STYLES {
            check(source, &expected, edition, style);
        }
    }
}

/// An editor replaces only the selected rows, and each edit keeps the program. Two imports or modules that change places
/// change together, and so do the two braces of a new block. An edit of one of these rows alone lost an import or left an
/// open brace. An import that joins the unchanged one above it changes alone: a cut between the two selected the rest of
/// the file. An unchanged function separates the edits around it. A string that holds the rows of an item is not the
/// item: the edit of the item once took rows from the middle of the layout. The other layouts are of rustfmt, which joins
/// imports, sorts modules and writes blank rows.
#[test]
fn edits_format_the_selected_rows() {
    // The string passes the column 100 behind the arrow, and it fits in a block.
    let text = "x".repeat(85);
    let arm = format!("        1 =>\n            \"{text}\",\n");
    let block = format!("        1 => {{\n            \"{text}\"\n        }}\n");
    let tail = "        _   => \"\",\n    }\n}\n";
    let source = format!("use b;\nuse a;\n\n\nfn  f() {{\n  // Above.\n  g( x );\n    match x  {{\n{arm}{tail}");
    let tree = parse(source.as_bytes(), Edition::E2021);
    let target = layout(&tree, Options::new(StyleEdition::E2021));
    let imports = ("use b;\nuse a;\n", "use a;\nuse b;\n");
    let modules = ("mod b;\nmod a;\n", "mod a;\nmod b;\n");
    let sorted = [modules.1, "fn f() {}\n"].concat();
    let modules_first = [modules.0, "fn  f() {}\n"].concat();
    let joined = "use a::{b, c};\nuse a::c;\nfn  f() {}\nfn  g() {}\n".to_owned();
    let mixed = "fn  a() {}\n\n\n\nfn b() {}\n\nfn  c() {}\n\nfn d() {}\nfn  e() {}\n".to_owned();
    let spaced = b"fn a() {}\n\nfn b() {}\n\nfn c() {}\n\nfn d() {}\n\nfn e() {}\n";
    let quoted = "const A:u8=1;\nfn  f() {\n    g(\"\nconst A:u8=1;\n\");\n}\n".to_owned();
    let quoted_layout = b"const A: u8 = 1;\nfn f() {\n    g(\"\nconst A:u8=1;\n\");\n}\n";
    // The selected text, and each text of the source that changes with its new rows.
    for (source, target, selected, changes) in [
        (&source, &*target, "// Above", &[("  // Above.", "    // Above.")][..]),
        (&source, &target, "", &[imports]),
        (&source, &target, "a;", &[imports]),
        (&source, &target, "\n\n\n", &[imports, ("\n\n\nfn", "\n\nfn")]),
        (
            &source,
            &target,
            "x );\n    match",
            &[("  g( x );", "    g(x);"), ("x  {", "x {")],
        ),
        (&source, &target, "1 =>", &[(&arm, &block)]),
        (&source, &target, "xx", &[(&arm, &block)]),
        (&source, &target, tail, &[("_   =>", "_ =>")]),
        (&source, &target, "}\n}\n", &[]),
        (
            &joined,
            b"use a::{b, c};\nfn f() {}\nfn g() {}\n",
            "g()",
            &[("fn  g", "fn g")],
        ),
        (&modules_first, sorted.as_bytes(), "mod a", &[modules]),
        (&mixed, spaced, "a()", &[("fn  a", "fn a")]),
        (&mixed, spaced, "c()", &[("fn  c", "fn c")]),
        (&mixed, spaced, "e()", &[("fn  e", "fn e")]),
        (&quoted, quoted_layout, "A", &[("A:u8=1", "A: u8 = 1")]),
        (&quoted, quoted_layout, "f()", &[("fn  f", "fn f")]),
    ] {
        let at = source.find(selected).expect("the selected text");
        let tree = parse(source.as_bytes(), Edition::E2021);
        let mut found = source.clone().into_bytes();
        for (old, new) in edits(&tree, target, at..at + selected.len()).into_iter().rev() {
            found.splice(old, target[new].iter().copied());
        }
        let expected = changes
            .iter()
            .fold(source.clone(), |text, (old, new)| text.replacen(old, new, 1));
        assert_eq!(String::from_utf8_lossy(&found), expected, "{selected:?}");
    }
}

/// Style 2021 aligns the rows of a trailing comment group at the display column of its first row.
/// Text with characters wider or longer than one byte made the formatter decline the file.
#[test]
fn align_a_comment_group_after_wide_text() {
    let source = "fn f() {\n    let y = \"日本\"; // three\n    // four\n    g(x, \"é\"); // five\n    // six\n}\n";
    let older = "fn f() {\n    let y = \"日本\"; // three\n                    // four\n    g(x, \"é\"); // five\n               // six\n}\n";
    for edition in EDITIONS {
        check(source.as_bytes(), older.as_bytes(), edition, StyleEdition::E2021);
        check(source.as_bytes(), source.as_bytes(), edition, StyleEdition::E2024);
    }
}

/// A changed output is stable: formatting it again returns the same bytes.
/// A space before a method made the first pass keep the chain on one row and the second pass split it.
#[test]
fn format_a_changed_output_until_it_is_stable() {
    let source =
        b"mod tests { fn sum() { assert_eq!( r.clone().sum::<u64>(), r.map(IggyByteSize::from) .sum::<IggyByteSize>() .as_bytes_u64() ); } }";
    let expected = b"mod tests {
    fn sum() {
        assert_eq!(
            r.clone().sum::<u64>(),
            r.map(IggyByteSize::from)
                .sum::<IggyByteSize>()
                .as_bytes_u64()
        );
    }
}
";
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
}

/// Formatting retains the mutable borrow and the name that an empty import requires the compiler to resolve.
#[test]
fn retain_names_and_mutable_borrows() {
    let source = b"use missing::{};fn f(){take(&mut value);}";
    let expected = b"use missing::{};\nfn f() {\n    take(&mut value);\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// An item skip protects its bytes while the file formatter still reaches its siblings.
#[test]
fn skipped_item_retains_its_body() {
    let source = b"#[rustfmt::skip]\nfn a(  ) {  }\nfn b( ){}";
    let expected = b"#[rustfmt::skip]\nfn a(  ) {  }\nfn b() {}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// Only a formatter directive protects an item. Documentation and helper attributes can also contain the word skip.
#[test]
fn skip_uses_the_attribute_path() {
    let source =
        b"/// This skips duplicates.\n#[doc = \"skip me\"]\n#[cfg_attr(feature = \"skip\", doc = \"rustfmt::skip\")]\nfn a( ){}\n#[rustfmt /* quiet */ :: skip]\nfn b( ){}\n#[cfg_attr(any(test, doctest), rustfmt::skip)]\nfn c( ){}\n#[serde(skip)]\nstruct Field;";
    let expected =
        b"/// This skips duplicates.\n#[doc = \"skip me\"]\n#[cfg_attr(feature = \"skip\", doc = \"rustfmt::skip\")]\nfn a() {}\n#[rustfmt /* quiet */ :: skip]\nfn b( ){}\n#[cfg_attr(any(test, doctest), rustfmt::skip)]\nfn c( ){}\n#[serde(skip)]\nstruct Field;\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// A nested conditional can protect a file or item. A conditional with two target attributes keeps its ordinary layout.
#[test]
fn conditional_skip_uses_its_own_argument_group() {
    let file = b"#![cfg_attr(a, rustfmt::skip)]\nfn a( ){}\nfn b( ){}\n";
    let source =
        b"#[cfg_attr(a, cfg_attr(b, rustfmt::skip))]\nfn first( ){}\n#[cfg_attr(a, rustfmt::skip, allow(dead_code))]\nfn second( ){}\n";
    let expected =
        b"#[cfg_attr(a, cfg_attr(b, rustfmt::skip))]\nfn first( ){}\n#[cfg_attr(a, rustfmt::skip, allow(dead_code))]\nfn second() {}\n";
    for style in STYLES {
        check(file, file, Edition::E2024, style);
        check(source, expected, Edition::E2024, style);
    }
}

#[path = "../../../fuzz/formatter_check.rs"]
mod formatter_check;

/// Replaying each saved formatting failure keeps its parse and stability checks in the local gate.
#[test]
fn replay_formatter_corpus() -> std::io::Result<()> {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/corpus/formatter");
    let files = std::fs::read_dir(corpus)?.collect::<std::io::Result<Vec<_>>>()?;
    assert!(!files.is_empty());
    for file in files {
        assert!(file.file_type()?.is_file());
        formatter_check::input(&std::fs::read(file.path())?);
    }
    Ok(())
}

/// The reference adds a semicolon after measuring a return. The formatter must budget for it on the first pass.
#[test]
fn return_width_includes_its_terminator() {
    let stable = include_bytes!("fixtures/return-width/stable.rs");
    for source in [
        include_bytes!("fixtures/return-width/source.rs").as_slice(),
        include_bytes!("fixtures/return-width/first.rs").as_slice(),
    ] {
        check(source, stable, Edition::E2021, StyleEdition::E2024);
    }
}

/// A new semicolon leaves one less column for the receiver. Ignoring it moves the break on the second pass.
#[test]
fn return_receiver_reserves_the_inserted_semicolon() {
    let stable = include_bytes!("fixtures/return-receiver/stable.rs");
    for source in [
        include_bytes!("fixtures/return-receiver/source.rs").as_slice(),
        include_bytes!("fixtures/return-receiver/first.rs").as_slice(),
    ] {
        for edition in EDITIONS {
            for style in STYLES {
                check(source, stable, edition, style);
            }
        }
    }
}

/// A script keeps its frontmatter and blank lines. Rejecting the header prevents edits to the Rust body.
#[test]
fn script_frontmatter_preserves_the_manifest() {
    let source =
        b"#!/usr/bin/env cargo\n\n\n---cargo\n[dependencies]\nregex = \"1\"\n---\n\n\n   fn main () {let a=5;}";
    let expected =
        b"#!/usr/bin/env cargo\n\n\n---cargo\n[dependencies]\nregex = \"1\"\n---\n\n\nfn main() {\n    let a = 5;\n}\n";
    for edition in EDITIONS {
        let tree = parse(source, edition);
        let formatted = parse(expected, edition);
        assert!(
            matches!(formatted.diagnostics(), [d] if d.reason == rsc_syntax::ParseError::RequiresFeature("frontmatter"))
        );
        assert_eq!(tree.diagnostics(), formatted.diagnostics());
        for style_edition in STYLES {
            let options = Options::new(style_edition);
            assert_eq!(layout(&tree, options).as_ref(), expected);
            assert!(matches!(layout(&formatted, options), Cow::Borrowed(b) if b == expected));
        }
    }
}

/// A statement or field keeps its trailing comment. The final field needs its comma before the comment.
#[test]
fn comments_stay_with_their_code() {
    let source =
        b"fn f(){ // body\n let a=1; // one\n // separate\n call(a /* left */ + 2); /* end */\n if a>0{} // empty\n}\nstruct A{first:u8, // first\n last:u8 // last\n}\n";
    let legacy =
        b"fn f() {\n    // body\n    let a = 1; // one\n               // separate\n    call(a /* left */ + 2); /* end */\n    if a > 0 {} // empty\n}\nstruct A {\n    first: u8, // first\n    last: u8,  // last\n}\n";
    let current =
        b"fn f() {\n    // body\n    let a = 1; // one\n    // separate\n    call(a /* left */ + 2); /* end */\n    if a > 0 {} // empty\n}\nstruct A {\n    first: u8, // first\n    last: u8,  // last\n}\n";
    check(source, legacy, Edition::E2024, StyleEdition::E2021);
    check(source, current, Edition::E2024, StyleEdition::E2024);
}

/// Consecutive trailing comments share a column. A blank line separates groups.
/// A long comment can leave too little space for alignment.
#[test]
fn field_and_argument_comments_share_a_column() {
    check_default_styles!("chain-width/field-comments");
}

/// A field comment beyond the line limit establishes the column for the following short comments.
/// Freezing the first column for the entire run leaves later fields misaligned.
#[test]
fn long_field_comments_set_the_next_column() {
    check_default_styles!("chain-width/field-budget");
}

/// A comment beside a binding operator stays in front of its value. Rustfmt keeps the source of the second binding.
#[test]
fn binding_comments_stay_in_front_of_their_value() {
    check_default_styles!("chain-width/let-contract");
}

/// Spacing cannot turn assignment of a negative value into subtraction from the previous value.
#[test]
fn assignment_keeps_the_unary_minus() {
    let source = b"fn f() { x =- y; x = -y; x -= y; x= -y; }";
    let expected = b"fn f() {
    x = -y;
    x = -y;
    x -= y;
    x = -y;
}
";
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
}

/// A comment beside an operator stays at its operand. An initializer comment must not move the next statement.
#[test]
fn operator_comments_stay_at_their_operands() {
    let source = include_bytes!("fixtures/chain-width/operator-comments.rs");
    let expected = include_bytes!("fixtures/chain-width/operator-comments-default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// External crates sort by name and alias within each macro boundary. A moved last alias must keep its trailing comment.
#[test]
fn external_crates_keep_aliases_and_macro_boundaries() {
    let source = b"extern crate std as z; extern crate std as a; extern crate core;
#[macro_use] extern crate macros;
extern crate zebra; extern  crate api as  _; // link only

extern crate alpha;";
    let expected = b"extern crate core;
extern crate std as a;
extern crate std as z;
#[macro_use]
extern crate macros;
extern crate api as _; // link only
extern crate zebra;

extern crate alpha;
";
    for style in STYLES {
        check(source, expected, Edition::E2015, style);
    }
}

/// Sorted imports keep their attributes and trailing comments. The selected style orders each group.
#[test]
fn import_sort_keeps_trailing_comments() {
    let source = b"use z; // z reason\nuse a; // a reason\nuse b;\n\nuse first; // alone\n";
    let expected = b"use a; // a reason\nuse b;\nuse z; // z reason\n\nuse first; // alone\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
    let source =
        b"#[cfg(any(unix,test))]\nuse z::{lower,Upper}; // test input\n#[allow(unused_imports)]\npub use a::{Item,Zed};\n";
    for (style, expected) in [
        (
            StyleEdition::E2021,
            b"#[allow(unused_imports)]\npub use a::{Item, Zed};\n#[cfg(any(unix, test))]\nuse z::{lower, Upper}; // test input\n",
        ),
        (
            StyleEdition::E2024,
            b"#[allow(unused_imports)]\npub use a::{Item, Zed};\n#[cfg(any(unix, test))]\nuse z::{Upper, lower}; // test input\n",
        ),
    ] {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A comment before the first statement starts the body. A comment-only block keeps its leading blank line.
#[test]
fn first_body_comment_keeps_its_context() {
    let source = b"fn f(){\n\n // note\n run();\n}\nfn g(){\n\n // note\n}";
    let expected = b"fn f() {\n    // note\n    run();\n}\nfn g() {\n\n    // note\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A line comment ends a list element's line. An inline block comment leaves both neighbors on their line.
/// A block opener inside a line comment must not take the next argument's comment.
#[test]
fn comments_in_argument_lists() {
    let source =
        b"fn f(){call( /* prefix */ a );call(a /* left */, /* right */ b);call(a, // /*\n /* next */ b);call(a // final\n);}";
    let expected =
        b"fn f() {\n    call(/* prefix */ a);\n    call(a /* left */, /* right */ b);\n    call(\n        a, // /*\n        /* next */ b,\n    );\n    call(\n        a, // final\n    );\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// A vertical list places its last comma before a block comment. A record update ends without a comma.
#[test]
fn final_comment_uses_the_grammar_of_its_list() {
    let source = b"fn f(){call(a, // why\n b /* last */);let s=R{a:v, // field\n// note\n..base()};}";
    let expected =
        b"fn f() {\n    call(\n        a, // why\n        b, /* last */\n    );\n    let s = R {\n        a: v, // field\n        // note\n        ..base()\n    };\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// The last field or argument owns its trailing comment lines. Its comma precedes the first comment.
#[test]
fn trailing_comment_groups_follow_their_element() {
    let source =
        b"struct S{a:bool // first\n // more\n}\nfn f(){call(a, // middle\n // next\n b // last\n // more\n);}";
    let expected =
        b"struct S {\n    a: bool, // first\n             // more\n}\nfn f() {\n    call(\n        a, // middle\n        // next\n        b, // last\n          // more\n    );\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// The last argument owns a comment before the closing parenthesis. Its width can align the preceding comment.
/// Waiting until the second pass moves the first comment again.
#[test]
fn final_argument_aligns_the_previous_comment_once() {
    let source = b"fn f(){call(first, // note\nsecond\n// last\n);}";
    let expected = b"fn f() {\n    call(\n        first,  // note\n        second, // last\n    );\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A chain shares the available line with its receiver. An argument comma can push the method past column 100.
/// When the receiver breaks inside its call, a short outer call can keep the receiver on its first line.
/// Measuring a multiline array at its full width can move the constructor below the assignment operator.
#[test]
fn nested_calls_and_method_chains() {
    let source = include_bytes!("fixtures/chain-width/source.rs");
    let expected = include_bytes!("fixtures/chain-width/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// A comment before a dot shares the indentation of that method or field.
/// Waiting for the first dot leaves the comment beside the receiver and can join later methods.
#[test]
fn chain_comments_start_the_continuation() {
    check_default_styles!("chain-width/comments");
}

/// A final method can share its receiver's line while its argument wraps.
/// Counting only that first line can join every enclosing call on one line.
#[test]
fn nested_method_arguments_keep_their_breaks() {
    let source = include_bytes!("fixtures/chain-width/overload.rs");
    let expected = include_bytes!("fixtures/chain-width/overload-default.rs");
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
}

/// A call must use the indentation of its final method, including a continuation after a binding.
/// Checking only one argument misses deeper receiver breaks. Counting a try incorrectly can move a binding without saving a line.
#[test]
fn nested_methods_respect_continuation_lines() {
    check_default_styles!("chain-width/nested-methods");
}

/// The chain, list and binding must count preserved macro groups and closure bodies.
/// Dropping a group or reading borrowed closure pipes as an operator can hide a required break.
#[test]
fn chain_width_includes_macros_and_closures() {
    check_default_styles!("chain-width/macro-arguments");
}

/// A macro with readable arguments has one layout for each spelling of its source.
/// A line break inside its parentheses kept the receiver beside the caller. A second pass then changed an exact result.
#[test]
fn macro_receiver_ignores_its_source_rows() {
    check_default_styles!("chain-width/macro-receiver-rows");
}

/// Rustfmt returns a binding, an expression statement or a constant with a value unchanged when a comment stands before its semicolon.
/// The formatter lays out the statement. The comment keeps its place, but a line comment on the row of the value goes behind the semicolon.
/// The constant with two registers reduces `pulley_shared/abi.rs` in Cranelift.
#[test]
fn a_comment_before_the_semicolon_stays_beside_it() {
    check_launch!("statement-layout/semicolon-comments");
}

/// A sole argument moves below its caller with each prefix operator, as it does with a borrow or without a prefix.
/// After `-`, `!` or `*` the receiver stayed beside the caller, and its method moved below the argument list.
/// The first two arms are the controls. The first case comes from `pulley_shared/abi.rs` in Cranelift.
#[test]
fn a_prefixed_chain_moves_below_its_caller() {
    check_default_styles!("chain-width/prefixed-arguments");
}

/// Rustfmt returns this jump unchanged at 143 columns. Each layout has fewer columns past the line limit.
/// The layout read the line break that the first pass wrote inside the macro. The second pass then changed the result.
/// The case comes from `src/login/cache.rs` in `aws-config` 1.13.4.
#[test]
fn a_retained_macro_receiver_keeps_its_first_layout() {
    check_launch!("chain-width/retained-macro-receiver");
}

/// A packed argument list ends the first line at its opening parenthesis.
/// Ignoring the intermediate calls can overflow the line or miss a break before the entire argument.
#[test]
fn nested_methods_fit_the_first_line_of_a_packed_list() {
    check_default_styles!("chain-width/packed-lists");
}

/// A binding can change where a chain splits before a packed list.
/// Checking only the first break misses lines that the initializer saves inside a nested call.
#[test]
fn assignment_fits_nested_method_headers() {
    check_default_styles!("chain-width/assigned-lists");
}

/// A wide receiver and its final method must fit the argument line with its comma.
/// Measuring only through the opening parenthesis can break a short literal away from its method.
#[test]
fn nested_receiver_reserves_the_last_method() {
    check_default_styles!("chain-width/receiver-calls");
}

/// A method with type arguments can fit below a binding.
/// Applying the argument limit to the whole method splits a short argument list.
#[test]
fn binding_fits_a_generic_method_call() {
    check_default_styles!("chain-width/generic-assignment");
}

/// An async or unsafe argument can fit between its braces.
/// Omitting the block width can keep a chain of more than 60 columns on one line.
/// A nested call around a multiline block must also split a list with other arguments.
/// A lone line comment can stay beside the opening brace. A block comment can fit between the braces.
#[test]
fn chain_width_includes_inline_block_arguments() {
    check_default_styles!("chain-width/block-arguments");
}

/// A braced macro can end a statement without a semicolon.
/// Tracking only the enclosing method joins the next statement to the macro.
#[test]
fn braced_macro_ends_its_statement_inside_a_method() {
    check_default_styles!("chain-width/macro-statement");
}

/// A block inside a call starts new lines for its statements.
/// Reusing the enclosing list's column can split the arguments of an awaited call instead of moving the binding value.
#[test]
fn assignment_in_an_async_argument_uses_its_own_column() {
    let source = b"fn start(){
tokio::spawn(async move{
if let Err(error)=submit_logout_on_owner(&shard,vsr_client_id,session,DISCONNECT_LOGOUT_REQUEST_ID).await{report(error);}
});
}
";
    let expected = b"fn start() {
    tokio::spawn(async move {
        if let Err(error) =
            submit_logout_on_owner(&shard, vsr_client_id, session, DISCONNECT_LOGOUT_REQUEST_ID)
                .await
        {
            report(error);
        }
    });
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A receiver next to a binding must leave space for the statement suffix.
/// Missing one column keeps a call beside the binding when the chain already wraps.
#[test]
fn assignment_reserves_the_statement_suffix() {
    let source = b"fn read(){
let some_result=poll_github_with_shutdown(output_dir,branch,interval_ms,shutdown_rx,cache).await.map_err(error)?;
}
";
    let expected = b"fn read() {
    let some_result =
        poll_github_with_shutdown(output_dir, branch, interval_ms, shutdown_rx, cache)
            .await
            .map_err(error)?;
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A call and its final closure can fit together below a binding.
/// Treating the closure as an unknown width splits the argument list instead.
#[test]
fn assignment_fits_a_call_with_a_final_closure() {
    let source = b"fn count(){
if ready{
let messages_count=remaining.map_or(messages_count,|remaining|messages_count.min(remaining));
}
}
";
    let expected = b"fn count() {
    if ready {
        let messages_count =
            remaining.map_or(messages_count, |remaining| messages_count.min(remaining));
    }
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A control header must reserve the space after the keyword and enough room for an empty block.
/// Missing a column can make the formatter decline an awaited call or join the braces after a long condition.
/// Calls must measure the header before the condition splits inside its argument.
#[test]
fn control_headers_fit_calls_and_empty_blocks() {
    check_default_styles!("chain-width/conditions");
}

/// The first line of a multiline argument must fit before the renderer writes the body.
/// Counting only the method name misses closure parameters and continued strings.
#[test]
fn nested_method_measures_the_first_argument_line() {
    let source = br#"fn panel(){
view.child(button("dismiss","Dismiss").on_click(cx.listener(|this,_,_,cx|{this.update();cx.notify();})));
view.child(item.text().child("Use the local system notification settings to configure the application. \
                     Select an action to change the current setting."));
}
"#;
    let expected = br#"fn panel() {
    view.child(
        button("dismiss", "Dismiss").on_click(cx.listener(|this, _, _, cx| {
            this.update();
            cx.notify();
        })),
    );
    view.child(item.text().child(
        "Use the local system notification settings to configure the application. \
                     Select an action to change the current setting.",
    ));
}
"#;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A method fits beside its pattern only when the line has room for the try operators and comma.
/// Different limits for adding and removing braces make the second pass break the argument list.
#[test]
fn match_arm_reserves_the_method_suffix() {
    let source = b"fn edit(){if ready{let edit=match kind{
DependencyType::Production=>{toml.add_dependency(&requirement,source.as_ref(),raw)?}
DependencyType::Dev=>{toml.add_dev_dependency(&requirement,source.as_ref(),raw)?}
DependencyType::Workspace=>toml.add_dependency(&requirement,source.as_ref(),raw)?,
DependencyType::Transitive=>toml.add_dependency(&requirement,source.as_ref(),raw)?,
DependencyType::Development=>toml.add_dev_dependency(&requirement,source.as_ref(),raw)??
};}}
";
    let expected = b"fn edit() {
    if ready {
        let edit = match kind {
            DependencyType::Production => {
                toml.add_dependency(&requirement, source.as_ref(), raw)?
            }
            DependencyType::Dev => toml.add_dev_dependency(&requirement, source.as_ref(), raw)?,
            DependencyType::Workspace => toml.add_dependency(&requirement, source.as_ref(), raw)?,
            DependencyType::Transitive => {
                toml.add_dependency(&requirement, source.as_ref(), raw)?
            }
            DependencyType::Development => {
                toml.add_dev_dependency(&requirement, source.as_ref(), raw)??
            }
        };
    }
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// An arm block drops the comma after a call. An array can supply its own break.
/// Counting the old comma splits a 100-column line. Ignoring the array break adds an unnecessary block.
#[test]
fn match_arm_uses_the_width_inside_the_block() {
    check_default_styles!("chain-width/arm-margin");
}

/// Rustfmt leaves a formatted file with `\r\n` line ends unchanged, and its check passes.
/// The formatter returned every such file with `\n` line ends between tokens. A check then reported a clean file.
#[test]
fn a_formatted_file_keeps_its_line_ends() {
    let clean = b"fn main() {\r\n    let a = 1;\r\n    let s = \"x\r\ny\";\r\n}\r\n";
    for style_edition in STYLES {
        let tree = parse(clean, Edition::E2021);
        assert!(matches!(layout(&tree, Options::new(style_edition)), Cow::Borrowed(b) if b == clean));
    }
}

/// The first line end of a file selects the style of each line end between tokens, as rustfmt documents for `newline_style = "Auto"`.
/// The formatter wrote `\n` between the tokens of each edited file. A file with `\r\n` line ends then had mixed line ends.
/// Pinned rustfmt writes `\n` in each edited file. It reads the style from text in which the compiler replaced each `\r\n`.
/// A line end inside a token keeps its bytes. The fourth file is formatted and returns unchanged.
/// The fifth file is formatted with mixed line ends between its tokens. It gets the first style.
#[test]
fn a_file_keeps_the_style_of_its_first_line_end() {
    let cases: [(&[u8], &[u8]); 5] = [
        (
            b"fn main() {\r\n    let a  =  \"x\r\n  y\";\r\n    call( 1 );\r\n}\r\n",
            b"fn main() {\r\n    let a = \"x\r\n  y\";\r\n    call(1);\r\n}\r\n",
        ),
        (
            b"fn main() {\n    let a  =  \"x\r\n  y\";\r\n    call( 1 );\n}\n",
            b"fn main() {\n    let a = \"x\r\n  y\";\n    call(1);\n}\n",
        ),
        (
            b"fn main() {\r\n    let a  =  \"x\n  y\";\n    call( 1 );\r\n}\r\n",
            b"fn main() {\r\n    let a = \"x\n  y\";\r\n    call(1);\r\n}\r\n",
        ),
        (
            b"fn main() {\n    let a = \"x\r\n  y\";\n}\n",
            b"fn main() {\n    let a = \"x\r\n  y\";\n}\n",
        ),
        (
            b"fn main() {\n    let a = 1;\r\n    /* b\r\n    c */\r\n}\n",
            b"fn main() {\n    let a = 1;\n    /* b\r\n    c */\n}\n",
        ),
    ];
    for (source, expected) in cases {
        for style in STYLES {
            check(source, expected, Edition::E2021, style);
        }
    }
}

/// A block around a lone match leaves when the match header and the arm comma fit beside the arrow, as in rustfmt.
/// A flat match with a call in its subject takes a block when its header needs column 100.
/// A comment keeps the block. A tuple wider than 60 columns breaks in each position and changes neither form.
/// A kept source block left an arm of `uv-pep508` for rustfmt to edit. A flat header past the limit split its call.
#[test]
fn a_lone_match_shares_the_arm_line_when_its_header_fits() {
    check_default_styles!("control-layout/arm-match");
}

/// An arm body takes the side that pinned rustfmt chooses after it renders both (`rewrite_match_body`). A width
/// prediction kept the block around a chain, a call and a record. It also left a macro that fits one row, a jump, a
/// condition and a comparison beside the arrow.
#[test]
fn an_arm_body_takes_the_better_of_two_layouts() {
    check_launch!("control-layout/arm-sides", by_style);
}

/// A block stays around a match with a comment inside, and around a call whose first row misses the row of the arrow
/// by one column. Dropping either block gives a layout that rustfmt edits.
#[test]
fn an_arm_keeps_the_block_that_rustfmt_keeps() {
    check_launch!("control-layout/arm-blocks");
}

/// A short receiver can keep its method at the start of a line.
/// Ignoring its column breaks the argument after `return` or a match arrow.
#[test]
fn short_receiver_uses_its_printed_column() {
    check_default_styles!("chain-width/receiver-positions");
}

/// A lone jump can lose its arm block. A leading comment keeps the block and its style-specific terminator.
/// Treating all jumps as statements adds a semicolon to a flat arm or deletes an explicit one.
#[test]
fn arm_jumps_follow_the_printed_braces() {
    let source = include_bytes!("fixtures/chain-width/arm-jumps.rs");
    check(
        source,
        include_bytes!("fixtures/chain-width/arm-jumps-2021.rs"),
        Edition::E2021,
        StyleEdition::E2021,
    );
    check(
        source,
        include_bytes!("fixtures/chain-width/arm-jumps-2024.rs"),
        Edition::E2021,
        StyleEdition::E2024,
    );
}

/// A comment after the arrow precedes the arm block. The comment can contain another arrow.
/// Printing the space after the arrow too early leaves trailing whitespace or hides the arm value.
#[test]
fn leading_arm_comments_keep_the_body_and_style() {
    check_default_styles!("chain-width/arm-leading");
    let arrow = include_bytes!("fixtures/chain-width/arm-arrow.rs");
    check(
        arrow,
        include_bytes!("fixtures/chain-width/arm-arrow-2021.rs"),
        Edition::E2021,
        StyleEdition::E2021,
    );
    check(
        arrow,
        include_bytes!("fixtures/chain-width/arm-arrow-2024.rs"),
        Edition::E2021,
        StyleEdition::E2024,
    );
}

/// Comments before an arm comma must keep their position on the second pass.
/// Checking only the source braces leaves a comma after a new block that the next pass removes.
#[test]
fn match_arm_comments_follow_the_printed_block() {
    check_default_styles!("chain-width/arm-comments");
}

/// A standalone comment can contain another arm. Attaching it to the preceding brace changes what it appears to describe.
/// Dropping the optional comma must keep both the comment position and the blank line on the next pass.
#[test]
fn a_final_arm_preserves_comment_placement() {
    for (input, body) in [("{}", "{}"), ("{ f(); }", "{\n            f();\n        }")] {
        for comment in [
            "\n        // note",
            "\n        // _ => nope(),",
            "\n\n        // note",
            "\n        // one\n        // two",
            "\n        /* note */",
        ] {
            let source = format!("fn f(){{\nmatch a {{\n1 => {{}}\n0 => {input},{comment}\n}}\n}}\n");
            let expected =
                format!("fn f() {{\n    match a {{\n        1 => {{}}\n        0 => {body}{comment}\n    }}\n}}\n");
            for style in STYLES {
                check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
            }
        }
    }
    let trailing = b"fn f() {\n    match a {\n        1 => {}\n        0 => {} // note\n    }\n}\n";
    for style in STYLES {
        check(trailing, trailing, Edition::E2024, style);
    }
}

/// A single method can exceed the chain width. Breaking inside its argument wastes space on the next line.
#[test]
fn nested_method_uses_the_available_argument_line() {
    let source =
        b"fn draw(){sink.push_command(encoder.prepare(renderer.render_frame(current_view, previous_frame_descriptor)));}\n";
    let expected =
        b"fn draw() {\n    sink.push_command(\n        encoder.prepare(renderer.render_frame(current_view, previous_frame_descriptor)),\n    );\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// An await expression reserves one extra column for a try. Charging it twice separates await from the receiver.
/// A receiver that already wraps its arguments can stay beside the binding.
#[test]
fn await_moves_with_its_receiver_after_an_assignment() {
    let source = b"async fn run(){
let root_client=create_client(&address,DEFAULT_ROOT_USERNAME,DEFAULT_ROOT_PASSWORD).await?;
let admin_client=create_client(&address,DEFAULT_ROOT_USERNAME,DEFAULT_ROOT_PASSWORD).await?;
let (sources,failed_sources)=source::init(sources_config.clone(),&iggy_clients.producer,&state_factory).await?;
}
";
    let expected = b"async fn run() {
    let root_client = create_client(&address, DEFAULT_ROOT_USERNAME, DEFAULT_ROOT_PASSWORD).await?;
    let admin_client =
        create_client(&address, DEFAULT_ROOT_USERNAME, DEFAULT_ROOT_PASSWORD).await?;
    let (sources, failed_sources) = source::init(
        sources_config.clone(),
        &iggy_clients.producer,
        &state_factory,
    )
    .await?;
}
";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// The comma follows the last argument line. Charging it only to the receiver lets the method exceed 100 columns.
#[test]
fn nested_method_reserves_the_argument_comma() {
    let source =
        b"fn draw(){sink.push_command(encoder.prepare(renderer.render_frame(current_view, previous_frame_and_scene_view_descriptors)));}\n";
    let expected =
        b"fn draw() {\n    sink.push_command(\n        encoder.prepare(\n            renderer.render_frame(current_view, previous_frame_and_scene_view_descriptors),\n        ),\n    );\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// Three long arguments can break inside a nested method. Moving the outer argument hides that break.
#[test]
fn nested_method_wraps_its_own_arguments() {
    let source =
        b"fn draw(){sink.push_command(encoder.prepare(renderer.render_frame(current_view, previous_view, frame_descriptor)));}\n";
    let expected =
        b"fn draw() {\n    sink.push_command(encoder.prepare(renderer.render_frame(\n        current_view,\n        previous_view,\n        frame_descriptor,\n    )));\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// A final method can keep its receiver when the arguments need separate lines.
/// Checking only the full chain width splits every method, even when that adds lines.
#[test]
fn final_method_accounts_for_argument_lines() {
    let source = include_bytes!("fixtures/chain-width/arguments.rs");
    let expected = include_bytes!("fixtures/chain-width/arguments-default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// An import group reserves its closing columns. A nested path can end a row of simple names.
#[test]
fn grouped_imports_wrap_and_pack_names() {
    let source = include_bytes!("fixtures/group-width/source.rs");
    let expected = include_bytes!("fixtures/group-width/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The two styles put the delimiters of a multiline assertion in different places.
/// Copying the entire group keeps the input style. Moving a message with the condition loses its own line.
#[test]
fn assertion_chains_use_the_selected_style() {
    let source = include_bytes!("fixtures/macro-wrap/assertions.rs");
    for (style, expected) in [
        (
            StyleEdition::E2021,
            include_bytes!("fixtures/macro-wrap/assertions-2021.rs").as_slice(),
        ),
        (
            StyleEdition::E2024,
            include_bytes!("fixtures/macro-wrap/assertions-2024.rs").as_slice(),
        ),
    ] {
        check(source, expected, Edition::E2021, style);
    }
}

/// The printed receiver selects the first break. Copying the input rows splits short calls
/// and indents the first link of a multiline receiver twice.
#[test]
fn assertion_links_follow_the_receiver() {
    let source = include_bytes!("fixtures/macro-wrap/links.rs");
    for (style, expected) in [
        (
            StyleEdition::E2021,
            include_bytes!("fixtures/macro-wrap/links-2021.rs").as_slice(),
        ),
        (
            StyleEdition::E2024,
            include_bytes!("fixtures/macro-wrap/links-2024.rs").as_slice(),
        ),
    ] {
        check(source, expected, Edition::E2021, style);
    }
}

/// Moving the final parenthesis into a comment hides it. Changing a line inside a literal changes its value.
#[test]
fn assertion_chains_protect_literals_and_trailing_comments() {
    let source = br#"fn check() {
    assert!(
        entries
            .contains("text
                .part()")
    );
    assert!(
        entries
            .contains(value) // last test
    );
}
"#;
    let target = br#"fn check() {
    assert!(entries.contains(
        "text
                .part()"
    ));
    assert!(
        entries.contains(value) // last test
    );
}
"#;
    for style in STYLES {
        check(source, target, Edition::E2021, style);
    }
}

/// A sole macro argument can wrap inside its delimiters. Its literal and trailing comma keep their original tokens.
#[test]
fn macro_arguments_wrap_with_their_caller() {
    let source = include_bytes!("fixtures/macro-wrap/source.rs");
    let expected = include_bytes!("fixtures/macro-wrap/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The first row of a multiline macro counts toward the chain width. Stopping at the method hides the overflow.
#[test]
fn final_method_counts_the_macro_opening_line() {
    let source = br##"fn write(){context.temp_dir.child("pyproject.toml").write_str(indoc! {r#"
    [features]
    enabled = true
    "#});}
"##;
    let expected = br##"fn write() {
    context
        .temp_dir
        .child("pyproject.toml")
        .write_str(indoc! {r#"
    [features]
    enabled = true
    "#});
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A braced macro argument moves with its method. Copying the entire group leaves the closing brace behind.
#[test]
fn macro_argument_follows_the_method_indent() {
    let source = br##"fn write(){context.temp_dir.child("pyproject.toml").write_str(indoc! {
        r#"example"#
    }).unwrap();}
"##;
    let expected = br##"fn write() {
    context
        .temp_dir
        .child("pyproject.toml")
        .write_str(indoc! {
            r#"example"#
        })
        .unwrap();
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Rustfmt keeps a method statement when a macro in it cannot fit. With a short row it writes the layout below. The rows
/// of the macro move, and the text of the literal keeps its place.
#[test]
fn an_overwide_macro_row_keeps_the_call_around_it() {
    let source = br##"fn test(){build().add(x! {
            r#"head
            123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890"#,
        });}
"##;
    let expected = br##"fn test() {
    build().add(x! {
        r#"head
            123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890"#,
    });
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A braced macro moves with its module. Line breaks inside its literal keep their original whitespace.
#[test]
fn braced_macro_items_keep_their_literal_spelling() {
    let source =
        b"mod m{\n  report! {\n    key,\n    r\"first\n  inside  \nend\",\n    nested(aa+-bb),\n  }\n  empty! {  }\n}";
    let expected =
        b"mod m {\n    report! {\n      key,\n      r\"first\n  inside  \nend\",\n      nested(aa+-bb),\n    }\n    empty! {}\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A long type can move after an alias or break at its own generic, tuple, or function arguments.
#[test]
fn type_width_uses_the_enclosing_declaration() {
    let source = include_bytes!("fixtures/type-width/source.rs");
    let expected = include_bytes!("fixtures/type-width/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Borrowed arguments and closures contribute to a method chain. A block in the middle moves the following method.
#[test]
fn chains_with_borrows_and_closures() {
    let source = include_bytes!("fixtures/closure-chains/source.rs");
    let expected = include_bytes!("fixtures/closure-chains/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// An operator can move its right operand to a new line. The chain and the condition keep their own indentation.
#[test]
fn boolean_groups_break_at_their_operators() {
    let source = include_bytes!("fixtures/boolean-layout/source.rs");
    let expected = include_bytes!("fixtures/boolean-layout/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A method statement with an overwide literal gets its layout when the source has no fewer columns past the limit.
/// Free calls use a different width. A field path can break after the colon.
/// Treating every literal as a string misplaces byte strings. Rustfmt returns each of these statements unchanged.
#[test]
fn a_method_with_an_overwide_literal_gets_its_layout() {
    let source = include_bytes!("fixtures/method-literal/source.rs");
    check(
        source,
        include_bytes!("fixtures/method-literal/2021.rs"),
        Edition::E2021,
        StyleEdition::E2021,
    );
    check(
        source,
        include_bytes!("fixtures/method-literal/2024.rs"),
        Edition::E2021,
        StyleEdition::E2024,
    );
}

/// A let chain retains the scope of its bindings. A range keeps each endpoint beside its original operator.
#[test]
fn let_conditions_and_range_endpoints_keep_their_scope() {
    let source = include_bytes!("fixtures/let-chain-range/source.rs");
    let expected = include_bytes!("fixtures/let-chain-range/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// A where bound drops an empty lifetime list. Dropping a named lifetime or a comment changes the source contract.
#[test]
fn where_trait_binders_keep_lifetimes_and_comments() {
    let source =
        b"fn run<F,G,H>(f:F,g:G,h:H) where F: Send + for< > FnMut(&i32), G: for<'a> Fn(&'a str), H: for</*keep*/> Fn() {}";
    let expected = b"fn run<F, G, H>(f: F, g: G, h: H)
where
    F: Send + FnMut(&i32),
    G: for<'a> Fn(&'a str),
    H: for< /*keep*/> Fn(),
{
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The operator after a cast must stay an operator. Removing empty type arguments made Rust parse generics instead.
#[test]
fn casts_keep_the_comparison_and_shift_operators() {
    let source = b"fn f(x:u8){let _=(x as u32::<> < 7,x as u32<> << 1,x as u32<> <= 4);}";
    let expected = b"fn f(x: u8) {\n    let _ = (x as u32::<> < 7, x as u32<> << 1, x as u32 <= 4);\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2018, style);
    }
}

/// At 100 columns, a declaration can keep its parameters together while the return type needs another line.
/// Charging both the same width kept the arrow beside the last parameter.
#[test]
fn declaration_returns_reserve_the_brace_width() {
    let source =
        b"trait Load{fn load_entry(path:impl AsRef<Path>,working_dir:impl AsRef<Path>)->Result<Self,Self::Err>;}";
    let legacy = b"trait Load {
    fn load_entry(path: impl AsRef<Path>, working_dir: impl AsRef<Path>)
        -> Result<Self, Self::Err>;
}
";
    let modern = b"trait Load {
    fn load_entry(path: impl AsRef<Path>, working_dir: impl AsRef<Path>)
    -> Result<Self, Self::Err>;
}
";
    check(source, legacy, Edition::E2021, StyleEdition::E2021);
    check(source, modern, Edition::E2021, StyleEdition::E2024);
}

/// Visibility and lifetime prefixes need a space before a type. A qualified path is not a generic argument.
/// Joining the angle bracket to a keyword or `as` to a macro call changes the width of the path.
#[test]
fn qualified_paths_and_field_types_keep_their_spaces() {
    check_default_styles!("type-width/qualified");
}

/// A long name must stay beside the control keyword. A method or closing parenthesis can move down.
/// When even the name cannot fit, rustfmt returns the statement unchanged.
/// The formatter still lays out the header. Its empty call stays whole, and the brace moves.
#[test]
fn control_headers_format_a_name_that_cannot_fit() {
    check_default_styles!("control-layout/long-names");
}

/// A binding can move a control expression when its header fits below the equals sign.
/// Counting the body splits the condition instead. A chain that still wraps keeps its original start.
#[test]
fn binding_fits_the_control_header() {
    check_default_styles!("control-layout/binding");
}

/// A long value can move after its binding. An argument list and a multiline control header keep their own breaks.
#[test]
fn bindings_and_control_headers_fit_their_values() {
    let source = include_bytes!("fixtures/value-layout/source.rs");
    let expected = include_bytes!("fixtures/value-layout/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// An ordinary match block drops its comma. An unsafe block and a struct expression each retain theirs.
#[test]
fn match_arm_commas_follow_the_body() {
    let source = include_bytes!("fixtures/match-block-comma/source.rs");
    let expected = include_bytes!("fixtures/match-block-comma/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A comment between a match arm and its comma must leave one separator. A comment on its own row goes behind the comma.
/// Pinned rustfmt adds a second comma in these six cases. The compiler then expects another pattern.
#[test]
fn match_arm_comment_keeps_one_separator() {
    let source = include_bytes!("fixtures/arm-comment-comma/source.rs");
    let expected = include_bytes!("fixtures/arm-comment-comma/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A tuple or binary tail can fit between braces. An inner block must not end the outer line.
/// Keep the comma of a one-element tuple and the statement before a tail.
#[test]
fn block_tails_fit_their_enclosing_braces() {
    let source = include_bytes!("fixtures/chain-width/block-tails.rs");
    let expected = include_bytes!("fixtures/chain-width/block-tails-default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A derive list keeps each comment with its name. A custom attribute keeps its input.
/// Style 2021 lost the alignment of a trailing comment group after an item attribute.
#[test]
fn comments_follow_their_attribute_and_statement() {
    check_launch!("attribute-layout/comments", by_style);
}

/// Between attributes the whole comment must fit. A field or statement reserves its final punctuation.
/// The formatter kept long comments inline and used the item alignment between two attributes.
#[test]
fn attribute_comment_width() {
    check_launch!("attribute-layout/comment-width", by_style);
}

/// A single tail can lose its block in a closure. Dropping a statement or required braces changes the program.
#[test]
fn closure_tails_keep_statements_and_explicit_types() {
    let source = include_bytes!("fixtures/typed-closure/tails.rs");
    let expected = include_bytes!("fixtures/typed-closure/tails-default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A closure with a return type keeps its braces. Only a short tail expression can share their line.
#[test]
fn typed_closure_bodies_keep_their_braces() {
    let source = include_bytes!("fixtures/typed-closure/source.rs");
    let expected = include_bytes!("fixtures/typed-closure/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// Nested calls reserve closing parentheses up to the first vertical list. A misplaced break can split an inner call.
/// Short elements share a row up to a trailing comment. An incorrect width displaces the next comment.
#[test]
fn nested_arguments_and_receivers_share_the_width_budget() {
    let source = include_bytes!("fixtures/nested-layout/source.rs");
    let expected = include_bytes!("fixtures/nested-layout/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Ordinary block comments retain their relative indentation. The style controls the continuation of a trailing comment.
#[test]
fn block_comments_keep_their_text_and_relative_indentation() {
    let source = include_bytes!("fixtures/block-indentation/source.rs");
    for (style, target) in [
        (
            StyleEdition::E2021,
            include_bytes!("fixtures/block-indentation/2021.rs").as_slice(),
        ),
        (
            StyleEdition::E2024,
            include_bytes!("fixtures/block-indentation/2024.rs").as_slice(),
        ),
    ] {
        check(source, target, Edition::E2021, style);
    }
}

/// Metadata lists share the available columns. A custom attribute can use punctuation outside the metadata grammar.
#[test]
fn attribute_lists_keep_their_tokens() {
    let source = include_bytes!("fixtures/attribute-layout/source.rs");
    let expected = include_bytes!("fixtures/attribute-layout/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// Rustfmt copies the rows of an attribute whose arguments are no plain list, so each one keeps the column that its author
/// gave it. The breaks stay, and the open brackets give each row its indentation: one level for a row that starts an
/// argument, and one more for a row that continues it. A row with a closing bracket stands under the row that opens it.
/// The strings of `hex!` and the rows of documentation stand under each other.
/// Rustfmt accepts each of these rows. The rows kept their columns, or moved together, as in published files of
/// ratatui-widgets and gungraun-runner.
#[test]
fn the_brackets_of_an_attribute_indent_its_rows() {
    let source = b"mod a {
  #[arg(long,
        default_value_t = port())]
  struct B;
#[case(
        [1, 2].iter()
            .sum(), // n
      // o
          3 * 1,
    )]
    fn c(#[d(e,
      f() + 1)] g: u8) {
      let h = |i| {
        #[j(
          k + 1
        )]
        l(i)?;
        m
      };
    }
#[p(q = |r| {
  if r {
s
     }
}, t(
   /* u
        v */
  w = ?x,
))]
struct Y;
#[case(hex!(
      \"00\"
   \"01\"
), /// z
      /// a2
 b2
; \"c2\"
)]
struct D2;
}
";
    let expected = b"mod a {
    #[arg(long,
        default_value_t = port())]
    struct B;
    #[case(
        [1, 2].iter()
            .sum(), // n
        // o
        3 * 1,
    )]
    fn c(
        #[d(e,
            f() + 1)]
        g: u8,
    ) {
        let h = |i| {
            #[j(
                k + 1
            )]
            l(i)?;
            m
        };
    }
    #[p(q = |r| {
        if r {
            s
        }
    }, t(
        /* u
        v */
        w = ?x,
    ))]
    struct Y;
    #[case(hex!(
        \"00\"
        \"01\"
    ), /// z
        /// a2
        b2
        ; \"c2\"
    )]
    struct D2;
}
";
    check_launch_pairs(source, expected);
}

/// Rustfmt keeps an attribute on one row past the limit when its arguments are no plain list. Each argument of a list that
/// does not fit now starts a row, as in the layout of rustfmt for a plain list. A list that fits stays on its row. The
/// comma of a type is no comma of the list, so a row with a type stays.
#[test]
fn a_long_attribute_has_a_row_for_each_argument() {
    let source =
        br#"#[path(get, responses((status = 200, body = seat(), about = "The seat with this number"), (status = 404, about = "No seat has it")), tag = TAG.name(),)]
fn a() {}
#[arg(value_name = "NAME=VALUE", value_parser = parse_key_val::<String, i32>, long, required = is_required())]
fn b() {}
"#;
    let expected = br#"#[path(
    get,
    responses(
        (status = 200, body = seat(), about = "The seat with this number"),
        (status = 404, about = "No seat has it")
    ),
    tag = TAG.name(),
)]
fn a() {}
#[arg(value_name = "NAME=VALUE", value_parser = parse_key_val::<String, i32>, long, required = is_required())]
fn b() {}
"#;
    check_launch_pairs(source, expected);
}

/// A block argument can use the available line. An index or a multiline receiver determines where the next method starts.
#[test]
fn block_arguments_and_indexed_receivers() {
    let source = include_bytes!("fixtures/chain-receivers/source.rs");
    let expected = include_bytes!("fixtures/chain-receivers/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A multiline tuple and its caller each own their commas. A final closure can share the preceding arguments' line.
#[test]
fn calls_fit_tuple_and_closure_arguments() {
    let source = include_bytes!("fixtures/tuple-calls/source.rs");
    let expected = include_bytes!("fixtures/tuple-calls/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A wrapped binding, tuple pattern, or call must keep the following argument and `else` at their own indentation.
/// A comma or borrow can push the final argument past column 100.
#[test]
fn calls_and_bindings_share_the_line_budget() {
    let source = include_bytes!("fixtures/assignment-calls/source.rs");
    let expected = include_bytes!("fixtures/assignment-calls/default.rs");
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
    formatter_check::input(source);
}

/// An argument that fits only without its comma moves to its own line. A longer argument can also move.
/// A skipped statement must keep its bytes while neighboring statements take their final layout.
#[test]
fn statement_layout_formats_calls_at_the_width_limit() {
    let source = include_bytes!("fixtures/statement-layout/source.rs");
    let expected = include_bytes!("fixtures/statement-layout/default.rs");
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
    formatter_check::input(source);
}

/// Match patterns, guards, iterators, and closure headers each need enough space for their first line.
/// Moving a header must also move its body to the correct indentation.
#[test]
fn control_layout_fits_each_header() {
    let source = include_bytes!("fixtures/control-layout/source.rs");
    let expected = include_bytes!("fixtures/control-layout/default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
    formatter_check::input(source);
}

/// A wrapped method argument must keep the receiver and closure body at their final indentation.
/// Measuring through an entire tuple type or indexed receiver can move a method twice.
/// A literal that cannot fit still splits its operands, because that layout has fewer columns past the limit.
#[test]
fn methods_fit_multiline_arguments_and_indexed_receivers() {
    let source = include_bytes!("fixtures/method-layout/source.rs");
    let expected = include_bytes!("fixtures/method-layout/default.rs");
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
    formatter_check::input(source);
}

/// A multiline tuple type splits its field list. The style controls the indentation of long impl parameters.
/// Long empty parameter lists and blank lines between predicates also depend on the style.
#[test]
fn signatures_keep_tuple_fields_and_impl_indentation() {
    let source = include_bytes!("fixtures/signatures/source.rs");
    for (style, expected) in [
        (
            StyleEdition::E2021,
            include_bytes!("fixtures/signatures/2021.rs").as_slice(),
        ),
        (
            StyleEdition::E2024,
            include_bytes!("fixtures/signatures/2024.rs").as_slice(),
        ),
    ] {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A multiline record contributes its header to the call and chain widths.
/// Stopping at the parenthesis leaves borrowed and nested records on an overlong line.
#[test]
fn calls_fit_record_headers() {
    check_default_styles!("chain-width/record-arguments");
}

/// A method aligns with a receiver that breaks inside parentheses.
/// The comparison must leave room for the closing parenthesis and the final semicolon.
#[test]
fn grouped_method_receivers() {
    let source = br#"fn choose(){
let changed_word_diffs=(!hunk.deleted_base_word_diffs.is_empty() || hunk.buffer_word_diffs.is_empty()).then(|| { report(hunk); hunk });
let selected_item=(*per_method_settings.settings.get::<Tonemapping>(&tonemapping).as_ref()).clone();
let cluster_psk=(cluster.enabled && cluster.auth.enabled && !cluster.auth.shared_secret.is_empty()).then_some(cluster.auth.shared_secret.as_str());
let selected_compression_codec=(self.compression_algorithm!=CompressionAlgorithm::default()).then_some(self.compression_algorithm);
let configured_max_topic_size_limit=(self.create_topic.max_topic_size!=self.default_topic_size).then_some(self.create_topic.max_topic_size);
let message_expiry=(match &self.topic_new_message_expiry{Some(value)=>value.join(" "),None=>IggyExpiry::ServerDefault.to_string(),}).to_string();
}"#;
    let expected = br#"fn choose() {
    let changed_word_diffs = (!hunk.deleted_base_word_diffs.is_empty()
        || hunk.buffer_word_diffs.is_empty())
    .then(|| {
        report(hunk);
        hunk
    });
    let selected_item = (*per_method_settings
        .settings
        .get::<Tonemapping>(&tonemapping)
        .as_ref())
    .clone();
    let cluster_psk =
        (cluster.enabled && cluster.auth.enabled && !cluster.auth.shared_secret.is_empty())
            .then_some(cluster.auth.shared_secret.as_str());
    let selected_compression_codec = (self.compression_algorithm
        != CompressionAlgorithm::default())
    .then_some(self.compression_algorithm);
    let configured_max_topic_size_limit = (self.create_topic.max_topic_size
        != self.default_topic_size)
        .then_some(self.create_topic.max_topic_size);
    let message_expiry = (match &self.topic_new_message_expiry {
        Some(value) => value.join(" "),
        None => IggyExpiry::ServerDefault.to_string(),
    })
    .to_string();
}
"#;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Each style checks the indentation of a continued string in a record field.
/// Moving the macro can exceed the line limit. Reindenting the string would change its spelling.
#[test]
fn record_macro_keeps_continued_string() {
    let source = br#"fn resolve() {
    below.or(above).ok_or_else(|| TestBinaryError::InvalidState {
        message: format!(
            "The requested range {floor} to {ceiling} exceeds the number of available test ports \
             in this pool"
        ),
    })
}
"#;
    let legacy = br#"fn resolve() {
    below
        .or(above)
        .ok_or_else(|| TestBinaryError::InvalidState {
            message: format!(
            "The requested range {floor} to {ceiling} exceeds the number of available test ports \
             in this pool"
        ),
        })
}
"#;
    check(source, legacy, Edition::E2021, StyleEdition::E2021);
    check(source, source, Edition::E2021, StyleEdition::E2024);
}

/// A line-length check of a team accepts neat code that fits. The layout of this call has a row of 101 columns.
/// Code with uneven rows gets the layout.
#[test]
fn only_neat_code_that_fits_stays() {
    let neat = br#"fn f() {
    scratch.root(&["util"], concat!(
        "this row of the text has 97 columns in the source, and 101 columns in the layout of it",
        "end",
    ));
}
"#;
    let uneven = br#"fn f() {
    scratch.root(&["util"], concat!(
          "this row of the text has 97 columns in the source, and 101 columns in the layout of it",
       "end",
    ));
}
"#;
    let layout = br#"fn f() {
    scratch.root(
        &["util"],
        concat!(
            "this row of the text has 97 columns in the source, and 101 columns in the layout of it",
            "end",
        ),
    );
}
"#;
    check(neat, neat, Edition::E2024, StyleEdition::E2024);
    check(uneven, layout, Edition::E2024, StyleEdition::E2024);
}

/// Comments before the first bound, around a plus and after the last bound belong to different gaps.
/// The former whole-header fallback left the methods unformatted too.
#[test]
fn trait_bound_comments() {
    let input = b"trait P: Send  +/* key */Sync{fn  f(&self)->u8;}
trait Q : // first
    Send + Sync { fn  g ( ); }
trait R /* why: */ : /* first */ Send+Sync // last
{ }";
    let expected = b"trait P: Send + /* key */ Sync {
    fn f(&self) -> u8;
}
trait Q: // first
    Send + Sync
{
    fn g();
}
trait R /* why: */: /* first */ Send + Sync // last
{
}
";
    for style in STYLES {
        check(input, expected, Edition::E2021, style);
    }
}

/// A line comment on the last parameter would hide the closing bar and the rest of the expression.
#[test]
fn closure_parameter_comment() {
    let input = b"fn demo() {
    let f = |x: u8,y:u8 // index
   | x + y;
    let g=|p: u8 // index
      |->u8{p};
}";
    let expected = b"fn demo() {
    let f = |x: u8,
             y: u8 // index
            | x + y;
    let g = |p: u8 // index
            | -> u8 { p };
}
";
    for style in STYLES {
        check(input, expected, Edition::E2021, style);
    }
}

/// A single parameter can fit by itself while the result type needs a new row.
/// The old vertical layout left the entire closure on one line.
#[test]
fn closure_result_on_another_row() {
    let input = b"fn sample() {
    let _closure = |argument_that_takes_the_full_width: usize| -> LongReturnTypeThatGoesOverTheLimitBecauseTheArgumentTakesTheRest {todo!()};
}";
    let expected = b"fn sample() {
    let _closure = |argument_that_takes_the_full_width: usize|
        -> LongReturnTypeThatGoesOverTheLimitBecauseTheArgumentTakesTheRest { todo!() };
}
";
    for style in STYLES {
        check(input, expected, Edition::E2021, style);
    }
}

/// A final block closure shares the argument width with all preceding arguments.
/// Ignoring the caller's remaining columns leaves nested calls on an overlong line.
#[test]
fn final_closure_shares_argument_width() {
    let source = b"fn setup(){
pending.push(EntityRecord::ComponentRemoved(context.entity,|mut entity|{entity.remove::<Target>();}));
window.with_element_state::<Entity<RetainAllImageCacheForWindow>,_>(global_id,|cache,_window|{use_cache(cache);});
pending.push(registry.register_component_removal(context.entity,|entity|{remove(entity);}));
}";
    let expected = b"fn setup() {
    pending.push(EntityRecord::ComponentRemoved(
        context.entity,
        |mut entity| {
            entity.remove::<Target>();
        },
    ));
    window.with_element_state::<Entity<RetainAllImageCacheForWindow>, _>(
        global_id,
        |cache, _window| {
            use_cache(cache);
        },
    );
    pending.push(
        registry.register_component_removal(context.entity, |entity| {
            remove(entity);
        }),
    );
}
";
    let plain =
        br#"fn f(){group.bench_function(BenchmarkId::new("entity_set_lookup_hit",size),|bencher|{bencher.iter();});}"#;
    let plain_expected = br#"fn f() {
    group.bench_function(BenchmarkId::new("entity_set_lookup_hit", size), |bencher| {
        bencher.iter();
    });
}
"#;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
        check(plain, plain_expected, Edition::E2021, style);
    }
}

/// The same closure call must give the same bytes with or without braces.
/// Measuring the original braces can leave the surrounding list on one line until the second pass.
#[test]
fn closure_call_forms_share_a_layout() {
    let braced = b"fn size_item(){
let available_item_space=size(available_width.map_or(AvailableSpace::MaxContent,|width|{AvailableSpace::Definite(width)}),AvailableSpace::MinContent);
}";
    let bare = b"fn size_item(){
let available_item_space=size(available_width.map_or(AvailableSpace::MaxContent,|width|AvailableSpace::Definite(width)),AvailableSpace::MinContent);
}";
    let expected = b"fn size_item() {
    let available_item_space = size(
        available_width.map_or(AvailableSpace::MaxContent, |width| {
            AvailableSpace::Definite(width)
        }),
        AvailableSpace::MinContent,
    );
}
";
    for style in STYLES {
        check(braced, expected, Edition::E2021, style);
        check(bare, expected, Edition::E2021, style);
    }
}

/// A second closure must fit in full with the first.
/// Extending the list through its last opening brace splits the chain before the method.
#[test]
fn two_closures_share_the_list_limit() {
    let source =
        b"fn f(){self.id().map_or_else(|| ElementId::from(animation_name),|id| {(id,animation_name).into()},);}";
    let expected = b"fn f() {
    self.id().map_or_else(
        || ElementId::from(animation_name),
        |id| (id, animation_name).into(),
    );
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Moving a method can save a line only when its closure can drop the braces.
/// A statement semicolon prevents that change and moves the whole call below its binding.
#[test]
fn method_break_depends_on_closure_tail() {
    let source =
        b"fn f(){let segment_size=segment_size.map_or(very_long_module::DEFAULT_SEGMENT_SIZE,|segment_size|{segment_size.as_bytes_u64()});
let segment_size=segment_size.map_or(very_long_module::DEFAULT_SEGMENT_SIZE,|segment_size|{segment_size.as_bytes_u64();});}";
    let expected = b"fn f() {
    let segment_size = segment_size
        .map_or(very_long_module::DEFAULT_SEGMENT_SIZE, |segment_size| {
            segment_size.as_bytes_u64()
        });
    let segment_size =
        segment_size.map_or(very_long_module::DEFAULT_SEGMENT_SIZE, |segment_size| {
            segment_size.as_bytes_u64();
        });
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A long path can overflow before a call or record breaks. An array can also break before its only record.
/// Rustfmt returns one binding unchanged at 109 columns. Its layout fits with the path below the binding.
#[test]
fn assignments_fit_the_first_line_of_a_multiline_value() {
    let source = include_bytes!("fixtures/assignment-calls/heads.rs");
    let expected = include_bytes!("fixtures/assignment-calls/heads-default.rs");
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
    formatter_check::input(source);
}

/// One long name cannot split. An annotation that cannot fit must only preserve its own statement.
#[test]
fn binding_names_keep_their_statement_boundary() {
    let source = include_bytes!("fixtures/assignment-calls/bindings.rs");
    let expected = include_bytes!("fixtures/assignment-calls/bindings-default.rs");
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
    formatter_check::input(source);
}

/// A comparison can fit on a separate method line. The guard arrow can take enough space to keep the block.
#[test]
fn closure_comparisons_share_the_final_method_line() {
    let expected = include_bytes!("fixtures/closure-chains/last-default.rs");
    for source in [
        include_bytes!("fixtures/closure-chains/last-braced.rs").as_slice(),
        include_bytes!("fixtures/closure-chains/last-bare.rs").as_slice(),
    ] {
        for edition in EDITIONS {
            for style in STYLES {
                check(source, expected, edition, style);
            }
        }
        formatter_check::input(source);
    }
}

/// A four-column prefix shares the first operand of a long product. A longer prefix breaks before the plus sign.
#[test]
fn nested_operators_use_the_first_line_of_the_product() {
    let source = include_bytes!("fixtures/chain-width/product.rs");
    let expected = include_bytes!("fixtures/chain-width/product-default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A try operator must not hide a multiline closure. A conditional can also force a break before the next method.
#[test]
fn nested_arguments_contribute_their_printed_width() {
    let source = include_bytes!("fixtures/chain-width/nested-arguments.rs");
    let expected = include_bytes!("fixtures/chain-width/nested-arguments-default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// An attribute needs its own line. Breaking the surrounding list must not also split a short receiver.
/// A chain in the body of a conditional can already need separate lines at both binding positions.
#[test]
fn argument_attributes_and_conditional_bodies_keep_their_indentation() {
    let source = include_bytes!("fixtures/chain-width/argument-layout.rs");
    let expected = include_bytes!("fixtures/chain-width/argument-layout-default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A short tail can lose redundant braces. A long comparison must first try the available binding indentation.
#[test]
fn closure_tails_fit_the_binding_or_keep_a_block() {
    let source = include_bytes!("fixtures/closure-chains/tails.rs");
    let expected = include_bytes!("fixtures/closure-chains/tails-default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A chain in an argument must fit through the match header or the first break inside it.
/// Ignoring the subject kept a 61-column chain together. Moving the outer call first also split short callers.
#[test]
fn nested_match_closures_fit_the_enclosing_argument() {
    let source = include_bytes!("fixtures/closure-chains/nested-match.rs");
    let expected = include_bytes!("fixtures/closure-chains/nested-match-default.rs");
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
    formatter_check::input(source);
}

/// The caller must fit through the first break in a nested method or borrowed function.
/// Omitting the second callee kept a 61-column argument inline. Omitting the borrow split the wrong call.
#[test]
fn nested_calls_count_the_printed_argument_header() {
    let source = include_bytes!("fixtures/chain-width/argument-headers.rs");
    let expected = include_bytes!("fixtures/chain-width/argument-headers-default.rs");
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
    formatter_check::input(source);
}

/// A slice can move with its method or onto a line with a comma.
/// A range that cannot fit breaks at its operator, because that layout has fewer columns past the limit.
/// Breaking at the range first split short bounds and caused a refusal on a long bound.
#[test]
fn slice_arguments_fit_the_method_before_the_range_breaks() {
    let source = include_bytes!("fixtures/chain-width/argument-indices.rs");
    let expected = include_bytes!("fixtures/chain-width/argument-indices-default.rs");
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
    formatter_check::input(source);
}

fn check_launch_pairs(source: &[u8], expected: &[u8]) {
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
    formatter_check::input(source);
}

/// A vertical callback list contributes its opening parenthesis to the outer chain.
/// Measuring the full list split the receiver. A long method body could also make the formatter decline the file.
#[test]
fn callback_arguments_fit_their_enclosing_calls() {
    check_launch!("chain-width/callback-width");
}

/// Optional braces must leave the chain break unchanged.
/// Adding braces on the first pass moved the receiver or the last method on the second pass.
#[test]
fn closure_blocks_keep_the_same_chain_break_on_both_passes() {
    check_launch!("chain-width/callback-blocks");
}

/// A borrowed closure can align its parameters under the first one.
/// The formatter moved every argument or omitted the comma from the available width.
#[test]
fn closure_parameters_fit_the_argument_line() {
    check_launch!("chain-width/callback-parameters");
}

/// A closure can move below its binding or split its parameters in place.
/// The formatter missed a shorter layout and ignored the modifier before a split arrow.
/// It also measured a typed binary expression without its required braces.
#[test]
fn assigned_signatures_use_the_parameter_and_return_widths() {
    check_launch!("chain-width/assigned-signatures");
}

/// An indivisible parameter name can extend to its comma. The formatter declined the file before the break.
#[test]
fn long_closure_parameters_break_at_the_comma() {
    check_launch!("chain-width/long-parameter");
}

/// If neither signature layout fits, rustfmt returns the statement unchanged.
/// The formatter breaks the parameters, because that layout has fewer columns past the limit.
#[test]
fn a_signature_without_a_valid_break_still_formats() {
    check_launch!("chain-width/retained-signature");
}

/// A record pattern aligns under the first closure parameter.
/// The formatter kept the pipe beside the call and aligned fields with the call body.
#[test]
fn record_patterns_align_after_the_opening_pipe() {
    check_launch!("chain-width/record-parameters");
}

/// A short conditional uses its full width until it needs a block.
/// The formatter ignored the branch or counted the block on the first line of the chain.
#[test]
fn conditional_arguments_fit_the_last_method() {
    check_launch!("chain-width/conditional-width");
}

/// A method can stay beside its receiver when its binary argument still needs another line.
/// The formatter split the chain even when moving the method saved no lines.
#[test]
fn binary_arguments_allow_the_method_to_share_the_receiver_line() {
    check_launch!("chain-width/binary-methods");
}

/// A constructor can start beside the method and split its arguments below it.
/// The formatter moved the method before checking the opening line of the constructor.
#[test]
fn nested_constructors_use_their_opening_line() {
    check_launch!("chain-width/nested-constructors");
}

/// A receiver that already splits its argument can start beside the binding.
/// The formatter moved the receiver even when its arguments still needed separate lines.
#[test]
fn vertical_receivers_can_start_beside_the_binding() {
    check_launch!("chain-width/vertical-receivers");
}

/// A method on a vertical array starts below its closing bracket.
/// The formatter split the outer chain and kept the bracket beside the method name.
#[test]
fn an_array_iterator_breaks_inside_the_argument() {
    check_launch!("chain-width/iterator-arrays");
}

/// An assigned chain can move below the binding with its last opening parenthesis.
/// The formatter split each method when the callback list needed separate lines.
#[test]
fn assigned_chains_measure_the_opening_of_a_vertical_list() {
    check_launch!("chain-width/assigned-vertical");
}

/// Outer calls reserve room for their arguments, closing punctuation and try operators.
/// A nested call consumed the last columns before the outer list could split.
#[test]
fn an_outer_list_breaks_before_its_nested_arguments() {
    check_launch!("chain-width/outer-arguments");
}

/// A nested method can force the outer argument below its opening parenthesis.
/// The formatter ignored the width of a single method on a call receiver.
#[test]
fn a_nested_method_reserves_room_for_its_receiver() {
    check_launch!("chain-width/child-chains");
}

/// An array of callbacks keeps its breaks when the formatter adds closure braces.
/// The formatter missed callbacks inside constructors and moved the array on the second pass.
#[test]
fn arrays_of_callbacks_keep_their_enclosing_list_breaks() {
    check_launch!("chain-width/callback-arrays");
}

fn check_launch_styles(source: &[u8], older: &[u8], newer: &[u8]) {
    for edition in EDITIONS {
        check(source, older, edition, StyleEdition::E2021);
        check(source, newer, edition, StyleEdition::E2024);
    }
    formatter_check::input(source);
}

/// A comment between a closing brace and `else` gets its own rows. Style 2021 aligns a continued comment in a match arm block.
/// The comment stayed after the brace, and the continuation started at the block indentation.
#[test]
fn else_comments() {
    check_launch!("statement-layout/else-comments", by_style);
}

/// Style 2021 aligns the line comments after the trailing line comment of an import with it. They end the import group.
/// Style 2024 and a trailing block comment put the next comment at the block indentation. Both styles used that indentation.
/// After a multiline import, style 2021 counted the whole import as one row.
#[test]
fn import_comment_continuations() {
    check_launch!("statement-layout/import-comments", by_style);
}

/// A trailing comment group skips an item with an attribute row and an item that ends a multiline layout.
/// Such items set the alignment column of their neighbors. An attribute row does not end a group.
#[test]
fn comment_groups_skip_multiline_items() {
    check_launch!("statement-layout/comment-groups");
}

/// Style 2021 aligns a continued comment with the trailing comment of an associated item.
/// Both styles used the indentation of the trait or implementation body.
#[test]
fn associated_item_comments() {
    check_launch!("statement-layout/associated-comments", by_style);
}

/// A callback can start below its call. The formatter missed the return type or the first line of the body.
/// Inserting braces around a record also moved the callback back on the second pass.
/// A nested tuple type reserved space for the closure pipes twice.
#[test]
fn callback_signatures_include_the_start_of_the_body() {
    check_launch!("chain-width/callback-signatures", by_style);
}

/// Style 2021 can remove a closure block around a loop. The formatter always kept both pairs of braces.
#[test]
fn loop_closures_keep_required_blocks_in_both_styles() {
    check_launch!("chain-width/loop-closures", by_style);
}

/// Only the first row of a string shares the line with a binding or call.
/// The formatter missed this break when the string had a method or contained a newline.
#[test]
fn string_receivers_and_bindings_fit_the_first_row() {
    check_launch!("chain-width/string-rows", by_style);
}

/// A field attribute needs room for the comma. The formatter gave all fields the full line in both styles.
#[test]
fn field_attributes_reserve_the_comma_for_their_style() {
    check_launch!("chain-width/field-attributes", by_style);
}

/// A typed callback can start below a free call. The formatter also moved the call when that saved no lines.
#[test]
fn a_vertical_callback_keeps_its_call_beside_the_binding() {
    check_launch!("chain-width/call-placement");
}

/// A method can move its callback with the binding. The formatter omitted the try operator when the closure returned a record.
#[test]
fn a_fallible_chain_reserves_the_record_callback_header() {
    check_launch!("chain-width/fallible-record");
}

/// A list can move its arguments before a range needs to split.
/// The formatter broke the range first and left the other arguments on the same line.
#[test]
fn calls_split_the_argument_list_before_a_range() {
    check_launch!("chain-width/range-lists");
}

/// An alternative in a field belongs to that field. The formatter split the enclosing constructor at its first parenthesis.
#[test]
fn field_alternatives_keep_the_record_with_its_constructor() {
    check_launch!("chain-width/field-alternatives");
}

/// An if-let pattern can fit below a binding. The formatter split the pattern or moved only its value.
#[test]
fn conditional_patterns_fit_below_the_binding() {
    check_launch!("chain-width/conditional-patterns");
}

/// A nested record can break inside the constructor. The old layout broke before the record.
/// An enclosing call also hid the width of a tuple binding in its callback.
#[test]
fn binding_patterns_use_their_own_line_and_inner_breaks() {
    check_launch!("chain-width/binding-patterns");
}

/// Style 2021 lets a slice pattern use the full line. The formatter applied the array limit in both styles.
#[test]
fn slice_pattern_width_depends_on_the_style() {
    let source = include_bytes!("fixtures/chain-width/slice-pattern.rs");
    for edition in EDITIONS {
        check(
            source,
            include_bytes!("fixtures/chain-width/slice-pattern-2021.rs"),
            edition,
            StyleEdition::E2021,
        );
        check(
            source,
            include_bytes!("fixtures/chain-width/slice-pattern-2024.rs"),
            edition,
            StyleEdition::E2024,
        );
    }
    formatter_check::input(source);
}

/// Style 2021 joins slice elements even beyond the margin. Array layout broke or rejected nested patterns.
/// Style 2024 also moves a record with several lines below the opening bracket.
#[test]
fn nested_slice_patterns_use_the_selected_style() {
    check_launch!("chain-width/slice-groups", by_style);
}

/// An alternative needs room for the punctuation on its line. The formatter counted an arrow on another line.
/// A field pattern can indent the alternatives. A match expression in a field must keep its arm indentation.
#[test]
fn alternatives_use_the_enclosing_pattern_width() {
    check_launch!("chain-width/field-patterns");
}

/// A call must fit the complete list before an argument splits. The formatter omitted short conditionals and leading blocks.
/// A later method also lost the width of the receiver and could cause the formatter to decline the file.
#[test]
fn argument_lists_count_each_branch_and_nonfinal_block() {
    check_launch!("chain-width/conditional-arguments");
}

/// A vertical macro shares only its first line with the binding. Counting every row moved the receiver.
/// Each try needs a column. Omitted tries split an argument list that could fit below the binding.
/// A bar inside a literal cannot separate two operands.
#[test]
fn macro_operands_keep_their_first_line_width() {
    check_launch!("chain-width/macro-operands");
}

/// An index stays with its field. Hiding the earlier links caused a long field to exceed the line width.
/// A borrow shares a line with a short block. The formatter omitted the borrow when it measured the receiver.
#[test]
fn an_index_preserves_breaks_before_the_last_field() {
    check_launch!("chain-width/bound-receivers");
}

/// A short range start can keep the operator with a broken chain.
/// Moving a longer start below the binding added lines inside the last callback.
#[test]
fn a_range_uses_the_width_before_its_operator() {
    check_launch!("chain-width/chain-ranges");
}

/// A method can split inside a type. A function path can split at its type list.
/// The outer call hid both breaks inside a callback. Rustfmt returns one chain unchanged at 197 columns. Its layout fits.
#[test]
fn method_types_and_function_paths_choose_their_own_breaks() {
    check_launch!("chain-width/path-arguments");
}

/// An argument needs room for its comma. A receiver shares its line with the final semicolon.
/// A newline after the question mark changed the result on the second pass.
#[test]
fn the_receiver_reserves_a_try_before_the_next_method() {
    check_launch!("chain-width/generic-calls");
}

/// A binding moves when the final method needs a block only at the second indent.
/// The first measurement used the same indent for both choices.
#[test]
fn a_closure_block_can_save_four_chain_breaks() {
    check_launch!("chain-width/assignment-links");
}

/// A wrapper can keep a callback with a multiline body or give a short callback its own line.
/// Optional braces hid the inner method and changed the trailing comma.
#[test]
fn nested_callbacks_reserve_the_outer_comma_and_delimiters() {
    check_launch!("chain-width/wrapped-closures");
}

/// A long argument can break before its first dot. A leading comment also starts a line.
/// The outer call joined the argument to the opening parenthesis in both cases.
#[test]
fn a_nested_receiver_can_split_inside_the_last_call() {
    check_launch!("chain-width/terminal-chains");
}

/// An inner call reserves its own closing parenthesis.
/// The formatter moved the whole receiver when only the iterator or its closure had to move.
#[test]
fn a_method_can_move_its_iterator_before_the_outer_call_breaks() {
    check_launch!("chain-width/iterator-calls");
}

/// An array can break after the opening bracket. A chain inside a record can break before a dot.
/// The outer call ignored the position of the inner break.
#[test]
fn the_array_inherits_the_enclosing_calls_argument_width() {
    check_launch!("chain-width/array-calls");
}

/// An arm can give a macro its own line. The arm comma must leave that line with the closing brace.
#[test]
fn a_macro_value_can_use_the_full_width_of_an_arm_block() {
    check_launch!("chain-width/panic-calls");
}

/// A semicolon after a jump split a short conditional and changed its tail expression.
#[test]
fn inline_branches_keep_break_and_continue_as_tail_expressions() {
    check_launch!("chain-width/branch-values");
}

/// The old starting column forced a second break after the assignment moved the condition.
#[test]
fn a_short_condition_moves_with_its_braces() {
    check_launch!("chain-width/short-conditions");
}

/// Adding braces to the last callback changed the next pass when an earlier callback shared the list.
#[test]
fn a_method_measures_both_callbacks_before_inserting_braces() {
    check_launch!("chain-width/callback-lists");
}

/// A cast reserves its type and closing punctuation. The inner operand broke first.
#[test]
fn a_cast_keeps_its_operand_when_the_parent_call_wraps() {
    check_launch!("chain-width/cast-arguments");
}

/// A method stayed beside the receiver because the first line omitted the loop header.
#[test]
fn a_borrowed_loop_callback_counts_the_loop_header() {
    check_launch!("chain-width/borrowed-loop");
}

/// A long comment caused a refusal. Preserve that statement and format its neighbors.
#[test]
fn a_long_comment_does_not_prevent_adjacent_edits() {
    check_launch!("chain-width/statement-width");
}

/// Counting the UTF-8 bytes of a check mark forced a short argument onto another line.
#[test]
fn macro_arguments_use_display_columns() {
    check_launch!("chain-width/macro-columns");
}

/// Counting the macro name against the list limit broke a receiver that fit below its caller.
#[test]
fn macro_receivers_get_a_separate_argument_budget() {
    check_launch!("chain-width/inline-macro-argument");
}

/// A statement terminator consumed a second column that only a nested argument needs.
#[test]
fn only_an_enclosing_argument_reserves_a_comma() {
    check_launch!("chain-width/method-comma");
}

/// A split before the method can keep every argument inline. The callback acquired unnecessary braces.
#[test]
fn a_separate_method_can_keep_its_complete_callback() {
    check_launch!("chain-width/method-list");
}

/// A list counts the full first callback and the semicolon in an array type.
/// Losing either width kept a multiline argument beside the opening parenthesis.
#[test]
fn earlier_async_callbacks_and_qualified_arrays_set_the_list_width() {
    check_launch!("chain-width/callback-pairs");
}

/// A method counts the first line of an async block. A nested chain can make the block expand.
/// The formatter split the outer chain or kept braces around a multiline value on the same line.
#[test]
fn an_async_argument_uses_its_actual_first_line() {
    check_launch!("chain-width/async-receivers");
}

/// A list can put a block and its method on separate lines. Its comma belongs outside the block.
/// The formatter counted that comma inside the block and split a call that fit exactly.
/// Rustfmt returns one async block unchanged at 127 columns. Its layout has 101 columns.
#[test]
fn an_async_receiver_can_break_before_its_method() {
    check_launch!("chain-width/block-methods");
}

/// A nested constructor reserves room for its closing delimiters. A standalone record can use the rest of the line.
/// The formatter moved the wrong argument or split fields that fit on one line.
#[test]
fn constructors_share_the_outer_argument_width() {
    check_launch!("chain-width/constructor-lists");
}

/// A callback can regain braces when its method moves. A field after an index stays with its receiver.
/// The formatter kept a long method inline or split a call inside an index receiver.
#[test]
fn a_method_can_move_before_its_arguments() {
    check_launch!("chain-width/guard-list");
}

/// A record pattern inside a macro has the same width on both passes.
/// The formatter counted its braces as a block and moved the operator on the second pass.
#[test]
fn record_patterns_have_one_width_in_mixed_conditions() {
    check_launch!("chain-width/mixed-logic");
}

/// A negation and a call can hide a multiline operand. A short conditional can still fit.
/// The formatter left the operator after the left operand when a chain or record needed several lines.
#[test]
fn multiline_right_operands_split_before_the_operator() {
    check_launch!("chain-width/boolean-operands");
}

/// An else-if condition uses the indentation of the whole branch.
/// The formatter kept the brace after a split comparison or rejected a name at the closing parenthesis.
/// A name that cannot fit still breaks at its operator, because that layout has fewer columns past the limit.
#[test]
fn conditions_reserve_the_group_and_the_opening_brace() {
    check_launch!("chain-width/comparison-ends");
}

/// A final method can keep its receiver when only the inner macro needs more space.
/// The formatter split every method or moved the binding after a long first method.
#[test]
fn fallible_methods_choose_the_inner_or_outer_list() {
    check_launch!("chain-width/fallible-methods");
}

/// The last argument can put its method or its arguments on another line.
/// The formatter broke every outer link or combined the links with a long method name.
#[test]
fn nested_method_heads_use_the_outer_call_budget() {
    check_launch!("chain-width/outer-methods");
}

/// The last callback drops its braces when the whole condition fits.
/// The formatter missed a negated condition and let the start of the callback exceed the margin.
#[test]
fn last_callback_counts_the_complete_condition() {
    check_launch!("chain-width/final-predicates");
}

/// The third field can add a fifth line to the final call. A method break restores the record width.
/// The formatter missed shorthand fields or moved a binding after the chain already broke.
#[test]
fn record_fields_can_move_the_binding() {
    check_launch!("chain-width/chained-records");
}

/// A range gives each bound its own call budget. The lower bound can end at column 100.
/// The formatter joined two multiline calls or missed the comma after the upper bound.
#[test]
fn ranges_count_the_first_column_and_the_last_comma() {
    check_launch!("chain-width/field-ranges");
}

/// One joined emoji uses two display columns. A macro checks the bytes before its last two alternatives.
/// The formatter counted each emoji separately or joined every alternative.
#[test]
fn measure_emoji_sequences_and_macro_alternatives() {
    check_launch!("chain-width/display-columns");
}

/// The first line of a string shares the binding width. The other lines keep their columns.
/// One continuation hid an unescaped newline and moved the method below an overlong string.
#[test]
fn strings_check_each_line_before_moving_the_binding() {
    check_launch!("chain-width/continued-rows", by_style);
}

/// A method counts each closing delimiter and the statement terminator.
/// A borrowed array moved outside its call, and a nested callback lost its block.
#[test]
fn an_array_accounts_for_tries_and_enclosing_delimiters() {
    check_launch!("chain-width/array-terminators");
}

/// A cast can break inside the operand or before the type.
/// The call charged the type against the first line after the operand had already split.
#[test]
fn a_cast_can_break_before_the_type_or_inside_its_operand() {
    check_launch!("chain-width/cast-methods");
}

/// An outer call counts the closing delimiters when it measures a final method.
/// A provisional break moved the outer arguments even when the method needed its own break.
#[test]
fn final_methods_reserve_the_closing_punctuation_of_nested_calls() {
    check_launch!("chain-width/closing-calls");
}

/// A block starts a new line for each statement.
/// The outer call kept an inner closure signature on one line past the margin.
#[test]
fn an_inner_closure_can_wrap_its_parameters_inside_an_outer_call() {
    check_launch!("chain-width/closure-signatures");
}

/// A binding inside a callback has its own column. The outer list hid the width of the binding.
/// The final closure also needs room for its opening brace, closing punctuation and try operators.
#[test]
fn assigned_calls_fit_the_closure_header_at_the_binding() {
    check_launch!("chain-width/assigned-closures");
}

/// A final match needs room after earlier arguments. The chain used to split before the method.
/// Removing braces from a 61-column argument list also moved the method on the second pass.
#[test]
fn fold_splits_the_arguments_before_a_long_match() {
    check_launch!("chain-width/fold-match");
}

/// A let chain must count the closure body. Removing optional braces used to move the operator on the second pass.
#[test]
fn let_chain_counts_the_closure_without_its_braces() {
    let source = include_bytes!("fixtures/chain-width/let-chain-closure.rs");
    let expected = include_bytes!("fixtures/chain-width/let-chain-closure-default.rs");
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
    formatter_check::input(source);
}

/// A range can move intact below the method. Splitting at the operator first stranded the left bound.
#[test]
fn range_arguments_reserve_the_call_suffix() {
    check_launch!("chain-width/range-arguments");
}

/// The call and the record share the first line. A missing delimiter budget split the wrong list.
/// A field value that moved below its name also lost the indentation of its arguments.
#[test]
fn record_calls_fit_the_header_and_indent_the_fields() {
    check_launch!("chain-width/record-calls");
}

/// A borrowed field can fit below a long binding. The borrow used to hide the field and split the condition.
#[test]
fn borrowed_condition_moves_with_the_if_keyword() {
    check_launch!("chain-width/borrowed-condition");
}

/// The match subject can force a separate argument. A long binding can also split the chain before that call.
#[test]
fn match_closures_fit_the_call_and_its_binding() {
    let source = include_bytes!("fixtures/closure-chains/subjects.rs");
    let expected = include_bytes!("fixtures/closure-chains/subjects-default.rs");
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
    formatter_check::input(source);
}

/// A multiline macro moves with its list. A flat measurement can join adjacent calls or split the receiver.
#[test]
fn multiline_macro_arguments_follow_the_list() {
    let source = br##"fn fetch(){
db.connect().run(sql!(
    SELECT path FROM marks
    WHERE active = true
));
let migrations = [sql! (
    CREATE TABLE marks (path TEXT);
),sql!(
    CREATE INDEX paths ON marks(path);
)];
fs.insert(path!("/"),json!({
    "project": {
        "files": []
    }
})).await;
}
"##;
    let expected = br##"fn fetch() {
    db.connect().run(sql!(
        SELECT path FROM marks
        WHERE active = true
    ));
    let migrations = [
        sql! (
            CREATE TABLE marks (path TEXT);
        ),
        sql!(
            CREATE INDEX paths ON marks(path);
        ),
    ];
    fs.insert(
        path!("/"),
        json!({
            "project": {
                "files": []
            }
        }),
    )
    .await;
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A tuple needs room for both delimiters. Losing the closing punctuation can split the receiver instead of keeping the block.
#[test]
fn tuple_match_keeps_its_closure_block() {
    let source = br##"fn changed(){
if ready {
cx.read_from_clipboard().is_some_and(|item| {match (item.text().as_deref(), &self.last_yank) {
(Some(new),Some(last))=>last.as_ref()!=new,
_=>false,
}})
}
}
"##;
    let expected = br##"fn changed() {
    if ready {
        cx.read_from_clipboard().is_some_and(|item| {
            match (item.text().as_deref(), &self.last_yank) {
                (Some(new), Some(last)) => last.as_ref() != new,
                _ => false,
            }
        })
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A multiline record can move below the method. Counting its path on the receiver line breaks the whole chain.
#[test]
fn record_argument_keeps_the_receiver() {
    let source = br##"fn record(){
if active {
if let Some(recording_register) = self.recording_register {
self.recordings.entry(recording_register).or_default().push(ReplayableAction::Insertion {
text:text.clone(),
utf16_range_to_replace:range_to_replace
});
}
}
}
"##;
    let expected = br##"fn record() {
    if active {
        if let Some(recording_register) = self.recording_register {
            self.recordings.entry(recording_register).or_default().push(
                ReplayableAction::Insertion {
                    text: text.clone(),
                    utf16_range_to_replace: range_to_replace,
                },
            );
        }
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Style 2021 keeps an attribute when its literal cannot fit. Style 2024 lets an ordinary string exceed the margin.
#[test]
fn attribute_literal_respects_the_style_margin() {
    let source =
        br##"#[error("The package could not be loaded because its manifest does not specify a valid target directory")]
struct InvalidTarget;
"##;
    let wrapped = br##"#[error(
    "The package could not be loaded because its manifest does not specify a valid target directory"
)]
struct InvalidTarget;
"##;
    check(source, source, Edition::E2021, StyleEdition::E2021);
    check(source, wrapped, Edition::E2021, StyleEdition::E2024);
}

/// A non-ASCII label still has a width. Counting bytes can split a fitting chain, and skipping the label can hide overflow.
#[test]
fn chain_width_counts_display_columns() {
    let source = r##"fn render(){
this.child(Label::new("Delete…").size(LabelSize::Small).color(Color::C));
this.child(Label::new("Delete…").size(LabelSize::Small).color(Color::CC));
this.child(Label::new("中文文字").size(LabelSize::Small).color(Color::C));
}"##
    .as_bytes();
    let expected = r##"fn render() {
    this.child(Label::new("Delete…").size(LabelSize::Small).color(Color::C));
    this.child(
        Label::new("Delete…")
            .size(LabelSize::Small)
            .color(Color::CC),
    );
    this.child(
        Label::new("中文文字")
            .size(LabelSize::Small)
            .color(Color::C),
    );
}
"##
    .as_bytes();
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A closure body starts a new line. Deferring to the enclosing argument list can split a nested method instead.
#[test]
fn closure_body_starts_a_new_argument_line() {
    let source = br##"fn render(){
if ready {
if visible {
if available {
if active {
if selected {
if enabled {
widget.when(open, |this| {this.child(Label::new(sha).size(LabelSize::Small).color(Color::Muted)).child(other)})
}
}
}
}
}
}
}
"##;
    let expected = br##"fn render() {
    if ready {
        if visible {
            if available {
                if active {
                    if selected {
                        if enabled {
                            widget.when(open, |this| {
                                this.child(
                                    Label::new(sha).size(LabelSize::Small).color(Color::Muted),
                                )
                                .child(other)
                            })
                        }
                    }
                }
            }
        }
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A closing row can extend into a final method. Ignoring that row can leave a nested closure beside both method names.
#[test]
fn closure_after_a_multiline_receiver() {
    let source = br##"fn view(){
if available {
if enabled {
if visible {
if active {
if selected {
if current {
builder(first_argument,second_argument,third_argument,another_argument,final_argument).size(size).on_click(cx.listener(move |view, event, window, cx| {handler(view, event, window, cx);}))
}
}
}
}
}
}
}
"##;
    let expected = br##"fn view() {
    if available {
        if enabled {
            if visible {
                if active {
                    if selected {
                        if current {
                            builder(
                                first_argument,
                                second_argument,
                                third_argument,
                                another_argument,
                                final_argument,
                            )
                            .size(size)
                            .on_click(cx.listener(
                                move |view, event, window, cx| {
                                    handler(view, event, window, cx);
                                },
                            ))
                        }
                    }
                }
            }
        }
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A statement that cannot fit gets its layout, also when its source has fewer columns past the limit. The formatter kept
/// such a source. The length of one name then decided over the layout of a closure. Rustfmt keeps the source.
#[test]
fn a_statement_that_cannot_fit_gets_its_layout() {
    let source = b"fn check(){
widget.update(cx, |view, cx| {
    view.pending.iter().any(|item| { item.id == id }) && view.seen.iter().any(|item| {
          matches!(item, SomeLongPath::LongEntryName { worktree, .. } if worktree.absolute_path == *expected_path)
    })
})
}
";
    let expected = b"fn check() {
    widget.update(cx, |view, cx| {
        view.pending.iter().any(|item| item.id == id)
            && view.seen.iter().any(|item| {
                matches!(item, SomeLongPath::LongEntryName { worktree, .. } if worktree.absolute_path == *expected_path)
            })
    })
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The length of a string moves no other row. A statement with a string that cannot fit gets the layout that rustfmt gives
/// for a string that ends in front of the last column. The formatter took another place for the call, the closure or the
/// arm around the string. The pinned rustfmt gives each of these layouts for the short string.
#[test]
fn the_length_of_a_string_moves_no_other_row() {
    let layouts = [
        (
            StyleEdition::E2021,
            100,
            Heuristics::Max,
            r#"impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::MissingHeaderLine { height, width, depth, largest } => {
                f.write_fmt(format_args!(
                    "@ {height} {width} {depth} {largest}"
                ))
            }
        }
    }
}
"#,
        ),
        (
            StyleEdition::E2021,
            80,
            Heuristics::Off,
            r#"impl Image {
    fn stride(channels: u8, width: u32) -> usize {
        let height_stride =
            (channels as usize).checked_mul(width as usize).expect(
                "@",
            );
    }
}
"#,
        ),
        (
            StyleEdition::E2024,
            100,
            Heuristics::Max,
            r#"fn read() -> Result<(), Error> {
    let lookup = chunks.offset_by_identifier(chunk::lookup::ID, |offset| {
        chunk::lookup::is_valid(&offset, object_hash, number_of_objects).then_some(offset).ok_or(
            Error::InvalidChunkSize {
                id: chunk::lookup::ID,
                message: "@",
            },
        )
    })??;
}
"#,
        ),
        (
            StyleEdition::E2024,
            80,
            Heuristics::Off,
            r#"fn read() -> Result<(), Error> {
    match key.as_escaped_str() {
        "code" => {
            if let Some(value) = tokens.next() {
                if value.is_text() {
                    code =
                        Some(value.to_unescaped_string_text().map_err(|e| {
                            invalid_input(format!(
                                "@ {e}"
                            ))
                        })?)
                }
            }
        }
    }
}
"#,
        ),
        (
            StyleEdition::E2024,
            100,
            Heuristics::Default,
            r#"fn f() {
    walk(
        worktree,
        Context {
            the_attributes_of_the_pathspec:
                &mut |relative_path_of_the_entry, case, is_directory, out| {
                    let stack = attributes.expect(
                        "@",
                    );
                },
        },
    )
    .map_err(Error);
}
"#,
        ),
        (
            StyleEdition::E2021,
            100,
            Heuristics::Default,
            r#"fn listen() {
    let handler = new_server
        .set_request_handler::<lsp::request::CodeActionOrCommandOfTheReque, _, _>(
            |_, _| async move {
                panic!(
                    "@"
                )
            },
        );
}
"#,
        ),
    ];
    for (style_edition, max, heuristics, layout) in layouts {
        let options = Options {
            style_edition,
            ..width(max, heuristics)
        };
        let row = layout.lines().find(|row| row.contains('@')).expect("a string");
        for length in [max - row.len(), 140] {
            let expected = layout.replace('@', &"x".repeat(length));
            let source: Vec<_> = expected.split_whitespace().collect();
            check_options(source.join(" ").as_bytes(), expected.as_bytes(), options);
        }
    }
}

/// Rustfmt forgets a column in some places, such as the comma that a macro keeps, the parenthesis of a call or the names
/// behind a type. When only this column has no room, it returns the statement unchanged. The statement gets the layout
/// that rustfmt gives for a longer name. For each layout, pinned rustfmt keeps the source with a name of the first two
/// lengths, and writes this layout with the third one.
#[test]
fn each_column_that_rustfmt_forgets_counts() {
    let layouts = [
        (
            [51, 51, 52],
            r#"fn f() {
    a.b(|c| {
        if d {
            if e {
                if g {
                    if h {
                        if i {
                            if j {
                                format!(
                                    "@",
                                    k(l),
                                )
                            }
                        }
                    }
                }
            }
        }
    })
    .m();
}
"#,
        ),
        (
            [41, 41, 42],
            "fn f() {
    foo.bar(
        set_scale_factor_and_apply_to_the_physical_size(
            @(),
        ),
        1,
        2,
        3,
    )
    .c();
}
",
        ),
        (
            [18, 18, 19],
            "fn f() {
    foo.bar(
        set_scale_factor_and_apply_to_the_physical_size(
            window.scale_factor() as @
        ),
        1,
        2,
        3,
    )
    .c();
}
",
        ),
        (
            [71, 73, 74],
            "fn f() {
    x.g(
        D3D11_FEATURE,
        &mut data as *mut _ as _,
        std::mem::size_of::<
            @,
        >() as u32,
    );
}
",
        ),
        (
            [12, 16, 17],
            "fn f() {
    server
        .set_handler(
            |request_of_the_client, _, _| async move {
                load(identity_resolver, @).await
            },
            a,
        )
        .b();
}
",
        ),
        (
            [5, 5, 6],
            "fn f() {
    let a = b
        .map(|c| match c {
            ToolCall {
                content,
                status:
                    ToolCallStatus::Pending | ToolCallStatus::InProgress | ToolCallStatus::@,
                ..
            } => {}
        })
        .d();
}
",
        ),
        (
            [82, 88, 89],
            "fn f(
    State(
        @,
    ): State<AppState>,
    b: B,
) {
}
",
        ),
        (
            [57, 73, 74],
            "fn f() {
    TypedFunc::<
        (@,),
        (u32,),
    >::new_unchecked(self.funcs.x);
}
",
        ),
        (
            [44, 61, 62],
            "fn f() {
    let a: B = <Foo<A, B> as @<
        C,
        D,
    >>::from_the_value_of_a_field(b);
}
",
        ),
        (
            [37, 58, 59],
            "type A = <<@ as Encoding>::Components<
    B,
    C,
> as Components>::Component;
",
        ),
        (
            [33, 58, 59],
            "struct S<'rg> {
    iter: <&'rg crate::inner::MapImpl<
        K,
        @,
    > as IntoIterator>::IntoIter,
}
",
        ),
    ];
    for (lengths, layout) in layouts {
        for length in lengths {
            let expected = layout.replace('@', &"x".repeat(length));
            let source: Vec<_> = expected.split_whitespace().collect();
            check(
                source.join(" ").as_bytes(),
                expected.as_bytes(),
                Edition::E2021,
                StyleEdition::E2021,
            );
        }
    }
}

/// The style 2021 of rustfmt joins the elements of a slice pattern, and returns the source when they do not fit on one
/// row. They get the rows that rustfmt writes in the style 2024.
#[test]
fn a_wide_slice_pattern_has_the_rows_of_the_style_2024() {
    let source = b"fn f() {
    thread.read_with(cx, |thread, cx| {
        let [Entry::Compaction(first), Entry::ToolCall(_), Entry::SecondCompaction(second_of_them)] = thread.entries.as_slice()
        else { return; };
    });
}
";
    let expected = b"fn f() {
    thread.read_with(cx, |thread, cx| {
        let [
            Entry::Compaction(first),
            Entry::ToolCall(_),
            Entry::SecondCompaction(second_of_them),
        ] = thread.entries.as_slice()
        else {
            return;
        };
    });
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Rustfmt joins the types of a method, and returns the source when they do not fit on a row of their own. They get the
/// rows of the types in a path, also when only the last parenthesis has no room.
#[test]
fn the_types_of_a_method_get_their_own_rows() {
    let source = b"fn f() {
    let a = b.the_first_method::<A_long_name_of_a_type,A_second_long_name_of_a_type,(A_third_long_name, _)>( );
    c.the_second_method::<A_long_name_of_a_type,A_second_long_name_of_a_type,(A_third_long_name, _)>(|d| { e( ); d( ) })?;
    c.a_third_method::<A_long_name_of_a_type,A_second_long_name_of_a_type,(A_third_long_name, _)>( );
}
";
    let expected = b"fn f() {
    let a = b.the_first_method::<
        A_long_name_of_a_type,
        A_second_long_name_of_a_type,
        (A_third_long_name, _),
    >();
    c.the_second_method::<
        A_long_name_of_a_type,
        A_second_long_name_of_a_type,
        (A_third_long_name, _),
    >(|d| {
        e();
        d()
    })?;
    c.a_third_method::<
        A_long_name_of_a_type,
        A_second_long_name_of_a_type,
        (A_third_long_name, _),
    >();
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Rustfmt adds the column of the last row of a name twice. The arguments behind a list of types then get rows of their
/// own, although they fit.
#[test]
fn arguments_stay_behind_the_rows_of_a_name() {
    for length in [46, 62] {
        let name = "x".repeat(length);
        let source = format!(
            "fn f() {{ if a {{ if b {{ let r = unsafe {{ TypedFunc::<({name},), (u32,)>::new_unchecked(self.functions.the_first_constructor_of_the_component) }}; }} }} }}"
        );
        let expected = format!(
            "fn f() {{
    if a {{
        if b {{
            let r = unsafe {{
                TypedFunc::<
                    ({name},),
                    (u32,),
                >::new_unchecked(self.functions.the_first_constructor_of_the_component)
            }};
        }}
    }}
}}
"
        );
        for style in STYLES {
            check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
        }
    }
}

/// Rustfmt formats each method of an `impl` on its own. A header that cannot fit changes no row of a method. Here rustfmt
/// wants no space in front of the brace, because the return type cannot fit.
#[test]
fn a_header_that_cannot_fit_does_not_change_its_methods() {
    let name = "x".repeat(92);
    let source = format!(
        "impl Send<{name}> for Builder {{ fn send(self, config_override: crate::config::Builder) -> BoxFuture<SendResult<{name}, SdkError>> {{ self.send() }} }}"
    );
    let expected = format!(
        "impl
    Send<
        {name},
    > for Builder
{{
    fn send(
        self,
        config_override: crate::config::Builder,
    ) -> BoxFuture<
        SendResult<
            {name},
            SdkError,
        >,
    >{{
        self.send()
    }}
}}
"
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A macro call keeps its rows when its input is no Rust code. The rows move with the statement. Rustfmt moves only the
/// first row. The blanks of a row can be spaces or tabs.
#[test]
fn a_kept_statement_moves_all_its_rows() {
    let source = b"fn check(){
report!(item => {
    view.pending; any(|item| { item.id == id }) && view.seen
          first => second,
})
}
";
    let expected = b"fn check() {
    report!(item => {
        view.pending; any(|item| { item.id == id }) && view.seen
              first => second,
    })
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
        let options = Options::new(style);
        check_options(&with_tabs(source), expected, options);
        let options = Options {
            hard_tabs: true,
            ..options
        };
        check_options(source, &with_tabs(expected), options);
        check_options(&with_tabs(source), &with_tabs(expected), options);
    }
}

/// The text with a tab for each four spaces.
fn with_tabs(text: &[u8]) -> Vec<u8> {
    let text = core::str::from_utf8(text).expect("UTF-8");
    text.replace("    ", "\t").into_bytes()
}

/// A comment can put an arrow on a row of its own. Rustfmt then keeps the source of the match. The rule for the space in
/// front of the arrow did not know a tab, so it wrote `\t =>`.
#[test]
fn an_arrow_behind_a_comment_starts_its_row() {
    let source = b"fn f() { match a { b // one
=> two(), c /* three */ => four() } }";
    let expected = b"fn f() {
    match a {
        b // one
        => two(),
        c /* three */ => four(),
    }
}
";
    for style in STYLES {
        let options = Options::new(style);
        check_options(source, expected, options);
        check_options(
            source,
            &with_tabs(expected),
            Options {
                hard_tabs: true,
                ..options
            },
        );
    }
}

/// An assertion reserves its closing punctuation. A nested predicate can fit only after the chain moves.
#[test]
fn assertion_measures_the_final_predicate() {
    let source = include_bytes!("fixtures/macro-wrap/predicate.rs");
    for (style, expected) in [
        (
            StyleEdition::E2021,
            include_bytes!("fixtures/macro-wrap/predicate-2021.rs").as_slice(),
        ),
        (
            StyleEdition::E2024,
            include_bytes!("fixtures/macro-wrap/predicate-2024.rs").as_slice(),
        ),
    ] {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// A rule can wrap between calls. A break inside a matcher changes the macro input.
#[test]
fn rule_calls_keep_matchers_and_punctuation() {
    let source = br##"macro_rules! enabled {
    ($name:ident) => {
        // Check the build first.
        cfg!(feature = "short") ||
            $crate::check($name)
    };
    ("alternative") => {
        cfg!(feature = "alternative") || $crate::runtime::supports(
            $crate::features::Feature::Alternative)
    };
    ($m:ident) => { setup!();$m!(); finish!(); };
    ($other:tt) => { compile_error!(concat!("unknown flag: ", $other)) };
}
"##;
    let expected = br##"macro_rules! enabled {
    ($name:ident) => {
        // Check the build first.
        cfg!(feature = "short") || $crate::check($name)
    };
    ("alternative") => {
        cfg!(feature = "alternative")
            || $crate::runtime::supports($crate::features::Feature::Alternative)
    };
    ($m:ident) => {
        setup!();
        $m!();
        finish!();
    };
    ($other:tt) => {
        compile_error!(concat!("unknown flag: ", $other))
    };
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The last rule gets a separator as in rustfmt.
/// Omitting the separator in the source used to disable layout for every rule.
#[test]
fn rule_layout_keeps_the_final_separator_optional() {
    let source = b"macro_rules! id { () => {}; ($v:expr) => {$v} }";
    let expected = b"macro_rules! id {
    () => {};
    ($v:expr) => {
        $v
    };
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// An empty rule body fits on one line. Starting a row before its closing brace made it expand.
#[test]
fn empty_rule_bodies_stay_compact() {
    let source = br##"macro_rules! empty { }
"##;
    let expected = br##"macro_rules! empty {}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A directive protects named inputs within its owner. Rejecting the directive left unrelated items unformatted.
#[test]
fn scoped_directives_stop_at_their_owner() {
    let source = br##"#![rustfmt::skip::macros(html)]
#[other(one,   two)]
#[rustfmt::skip::attributes(other, flags)]
fn one(){html! {
body
};
#[flags(a,  b)] fn child( ){} }
#[other(one,   two)]
fn two(){html! {
body
};}
"##;
    let expected = br##"#![rustfmt::skip::macros(html)]
#[other(one,   two)]
#[rustfmt::skip::attributes(other, flags)]
fn one() {
    html! {
body
};
    #[flags(a,  b)]
    fn child() {}
}
#[other(one, two)]
fn two() {
    html! {
body
};
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A callback can wrap inside the final method. Measuring its parameters on the receiver line split earlier methods.
#[test]
fn nested_callback_can_break_before_its_parameters() {
    let source =
        br##"fn f(){if condition{if condition{if condition{button.icon_size(IconSize::Small).on_click(cx.listener(move |picker, _, window, cx| { picker.delegate.remove_worktree_from_window(&worktree_path,window,cx); }))}}}}
"##;
    let expected = br##"fn f() {
    if condition {
        if condition {
            if condition {
                button.icon_size(IconSize::Small).on_click(cx.listener(
                    move |picker, _, window, cx| {
                        picker
                            .delegate
                            .remove_worktree_from_window(&worktree_path, window, cx);
                    },
                ))
            }
        }
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The method name and opening parenthesis need one line. Rustfmt returns the statement unchanged at 131 columns.
/// The layout has 103 columns. Keeping the source left the statement unformatted.
#[test]
fn an_overflowing_method_takes_its_own_line() {
    let source =
        br##"fn f(){picker.delegate.remove_worktree_from_window_with_pending_changes_and_save_the_current_workspace_configuration(&path,window,cx); next( );}
"##;
    let expected = br##"fn f() {
    picker
        .delegate
        .remove_worktree_from_window_with_pending_changes_and_save_the_current_workspace_configuration(
            &path, window, cx,
        );
    next();
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A relaxed bound adds one question mark. Ignoring that token forced even a short predicate onto separate lines.
#[test]
fn relaxed_bound_fits_an_empty_impl() {
    let source = br##"mod sealed {
impl<T> Sealed for &T
where
    T: ?Sized + Sealed,
{
}
}
"##;
    let expected = br##"mod sealed {
    impl<T> Sealed for &T where T: ?Sized + Sealed {}
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Style 2021 keeps an initializer that exceeds the continuation width.
/// The formatter joined the lines and rejected the semicolon before a comment.
#[test]
fn long_string_initializers_keep_the_style_margin() {
    let url = "https://example.com/releases/2026/december/assets/meshes/courtyard/stone-arch/normal-map-high.png";
    let source =
        format!("const URL: &str =\n    \"{url}\";\nfn f(){{let url=\n        \"{url}\"; // keep\nfetch(url);}}");
    let legacy = format!(
        "const URL: &str =\n    \"{url}\";\nfn f() {{\n    let url =\n        \"{url}\"; // keep\n    fetch(url);\n}}\n"
    );
    let modern =
        format!("const URL: &str = \"{url}\";\nfn f() {{\n    let url = \"{url}\"; // keep\n    fetch(url);\n}}\n");
    check(
        source.as_bytes(),
        legacy.as_bytes(),
        Edition::E2021,
        StyleEdition::E2021,
    );
    check(
        source.as_bytes(),
        modern.as_bytes(),
        Edition::E2021,
        StyleEdition::E2024,
    );
}

/// Rustfmt in style 2021 returns the statement unchanged if a string cannot fit on its own argument line.
/// Both native styles format the list, because that layout has fewer columns past the limit.
#[test]
fn a_free_call_formats_around_an_overlong_literal() {
    let source =
        br##"fn f(){let x=fetch(1,"vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv",2);next( );}
"##;
    let expected = br##"fn f() {
    let x = fetch(
        1,
        "vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv",
        2,
    );
    next();
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The last method exceeds the margin at normal continuation depth.
/// Both the source and the first rustfmt output must reach the approved stable layout in one pass.
#[test]
fn nested_callback_reaches_stable_layout() {
    let stable = include_bytes!("fixtures/callback-width/stable.rs");
    for source in [
        include_bytes!("fixtures/callback-width/source.rs").as_slice(),
        include_bytes!("fixtures/callback-width/first.rs").as_slice(),
    ] {
        for edition in EDITIONS {
            for style in STYLES {
                check(source, stable, edition, style);
            }
        }
    }
}

/// The style decides whether a macro shares its opening line with a long chain.
/// Restricting this layout to assertions kept the old receiver line in other calls.
#[test]
fn macro_chain_follows_the_style() {
    let source = br##"fn f(){deliver!(self
.formatter
.begin_object(&mut self.writer)
.map_err(Error::io));}
"##;
    let legacy = br##"fn f() {
    deliver!(self
        .formatter
        .begin_object(&mut self.writer)
        .map_err(Error::io));
}
"##;
    let modern = br##"fn f() {
    deliver!(
        self.formatter
            .begin_object(&mut self.writer)
            .map_err(Error::io)
    );
}
"##;
    check(source, legacy, Edition::E2021, StyleEdition::E2021);
    check(source, modern, Edition::E2021, StyleEdition::E2024);
}

/// A macro guard must fit with the closure parameters. Treating it as a fixed block prevented the final method from wrapping.
#[test]
fn a_macro_guard_can_move_with_its_closure() {
    let source = br##"fn select() {
    picker.delegate.matches.iter().any(|entry| {
        matches!(entry, Entry { worktree, .. } if worktree.path == *worktree_path)
    });
    if enabled {
        ready && picker.delegate.matches.iter().any(|entry| {
            matches!(entry, Entry { worktree, .. } if worktree.path == *worktree_path)
        })
    }
}
"##;
    let expected = br##"fn select() {
    picker
        .delegate
        .matches
        .iter()
        .any(|entry| matches!(entry, Entry { worktree, .. } if worktree.path == *worktree_path));
    if enabled {
        ready
            && picker.delegate.matches.iter().any(
                |entry| matches!(entry, Entry { worktree, .. } if worktree.path == *worktree_path),
            )
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A newline inside a literal must keep its bytes. Counting it as an argument break left the surrounding list on one line.
#[test]
fn a_multiline_string_moves_as_an_argument() {
    let source = br##"fn store(){
dir.insert(path(),r#"
[workspace]
members = ["alpha"]
"#);
let value = parse("name
field");
let label = f("one
two");
entry.expect("This entry should have an associated value before the next step \
in the operation");
}
"##;
    let expected = br##"fn store() {
    dir.insert(
        path(),
        r#"
[workspace]
members = ["alpha"]
"#,
    );
    let value = parse(
        "name
field",
    );
    let label = f("one
two");
    entry.expect(
        "This entry should have an associated value before the next step \
in the operation",
    );
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A borrow and singleton tuple commas take space. Losing their width joined long chains.
#[test]
fn method_arguments_reserve_their_printed_punctuation() {
    let source = br##"fn configure(){
async_wasm_func.call_async(&mut caller, &[], &mut []).await?;
linker.root().func_wrap("f", |mut cx, (r,): (ResourceAny,)| { r.drop(); Ok(()) })?;
let func=Func::wrap(&mut store,|| -> Result<()> { Err(ThrownException.into()) });
}
"##;
    let expected = br##"fn configure() {
    async_wasm_func
        .call_async(&mut caller, &[], &mut [])
        .await?;
    linker
        .root()
        .func_wrap("f", |mut cx, (r,): (ResourceAny,)| {
            r.drop();
            Ok(())
        })?;
    let func = Func::wrap(&mut store, || -> Result<()> { Err(ThrownException.into()) });
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Only the opening line of a wrapped macro shares the method line. Counting its contents split the receiver.
#[test]
fn a_borrowed_macro_can_split_inside_a_method() {
    let source = br##"fn run(){
site_packages.child("easy-install.pth").write_str(&format!("something\n{}\nanother thing\n", target.path().to_str().unwrap()))?;
}
"##;
    let expected = br##"fn run() {
    site_packages.child("easy-install.pth").write_str(&format!(
        "something\n{}\nanother thing\n",
        target.path().to_str().unwrap()
    ))?;
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A trailing try hid the method from its caller. The formatter then missed both possible breaks around the closure.
#[test]
fn nested_method_counts_tries_before_placing_the_closure() {
    let source = b"fn decode(){
let _=Some(Option::Some(decoded_message_payload.map_err(|error| {report(error);error})?));
let _=Some(Option::Some(decoded_message_payload.map_err(|error| {report(error);error})??));
Ok(Payload::Json(simd_json::to_owned_value(&mut payload).map_err(|error|{report(error);error})?))
}
";
    let expected = b"fn decode() {
    let _ = Some(Option::Some(decoded_message_payload.map_err(|error| {
        report(error);
        error
    })?));
    let _ = Some(Option::Some(decoded_message_payload.map_err(
        |error| {
            report(error);
            error
        },
    )??));
    Ok(Payload::Json(
        simd_json::to_owned_value(&mut payload).map_err(|error| {
            report(error);
            error
        })?,
    ))
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A path in a closure can fit when its method moves. A second pass used to put braces around the path.
#[test]
fn nested_error_path_stays_on_the_method_line() {
    let source =
        b"fn decode() { Record { field: Handle::Index(encoded_payload_from_transport.map_err(|_| Error::InvalidJsonPayload)?) } }\n";
    let expected = b"fn decode() {
    Record {
        field: Handle::Index(
            encoded_payload_from_transport.map_err(|_| Error::InvalidJsonPayload)?,
        ),
    }
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A field name and a borrow used to hide the final comma. Both chains must split before the dot at column 101.
#[test]
fn prefixed_chains_reserve_the_list_comma() {
    let source = br#"fn inspect() {
let _ = Record { os_version: api::fetch_operating_system_version().unwrap_or_else(|| String::from("unknown")), os_name: api::name().unwrap_or_else(|| String::from("unknown")) };
create_bind_group("ui_material_bind_group", &pipeline_cache.get_bind_group_layout(&clustering_allocation_pipeline_settings.image_layout), &BindGroupEntries::sequential(()));
}
"#;
    let expected = br#"fn inspect() {
    let _ = Record {
        os_version: api::fetch_operating_system_version()
            .unwrap_or_else(|| String::from("unknown")),
        os_name: api::name().unwrap_or_else(|| String::from("unknown")),
    };
    create_bind_group(
        "ui_material_bind_group",
        &pipeline_cache
            .get_bind_group_layout(&clustering_allocation_pipeline_settings.image_layout),
        &BindGroupEntries::sequential(()),
    );
}
"#;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A binding can move the same method that a return keeps below the caller. Recomputing the break split the argument instead.
#[test]
fn nested_method_uses_the_callers_break() {
    let source = br#"fn validate() {
let error = Ok(Request::invalid_params().data("the URL must use HTTPS and include a host and port number"));
let error = Box::new(Request::invalid_params().data("the URL must use HTTPS and include a host and port number for the current tenant"));
return Err(Request::invalid_params().data("the URL must use HTTPS and include a host and port number"));
}
"#;
    let expected = br#"fn validate() {
    let error =
        Ok(Request::invalid_params()
            .data("the URL must use HTTPS and include a host and port number"));
    let error =
        Box::new(Request::invalid_params().data(
            "the URL must use HTTPS and include a host and port number for the current tenant",
        ));
    return Err(
        Request::invalid_params().data("the URL must use HTTPS and include a host and port number")
    );
}
"#;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A negated multiline call keeps the next dot at its own indentation. The prefix used to hide the call.
#[test]
fn negated_multiline_receivers_align_the_next_method() {
    let source =
        b"fn inspect(){ (!applicable_capabilities.any(|capabilities| { report(capabilities); capabilities.is_enabled() })).then_some(PrepareRenameResponse::OnlyUnpreparedRenameSupported) }\n";
    let expected = b"fn inspect() {
    (!applicable_capabilities.any(|capabilities| {
        report(capabilities);
        capabilities.is_enabled()
    }))
    .then_some(PrepareRenameResponse::OnlyUnpreparedRenameSupported)
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A try reduces the room for the final method. Ignoring it put a callback on the wrong line.
#[test]
fn a_try_counts_before_the_callback_moves() {
    let source = br##"fn configure(){
registry_for_borrowed_resource_types.root().func_wrap("f", |mut cx, (r,): (ResourceAny,)| { r.drop(); Ok(()) })?;
registry_for_shared_borrowed_resource_types.root().func_wrap("f", |mut cx, (r,): (ResourceAny,)| { r.drop(); Ok(()) })?;
}
"##;
    let expected = br##"fn configure() {
    registry_for_borrowed_resource_types.root().func_wrap(
        "f",
        |mut cx, (r,): (ResourceAny,)| {
            r.drop();
            Ok(())
        },
    )?;
    registry_for_shared_borrowed_resource_types
        .root()
        .func_wrap("f", |mut cx, (r,): (ResourceAny,)| {
            r.drop();
            Ok(())
        })?;
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A binding can keep a short tail inside braces. Treating every block as an else clause expanded the initializer.
#[test]
fn short_block_initializers_keep_their_braces() {
    let source = br##"fn open(){
let loader={self.read_loaders().find(asset_type_id, asset_path)};
let inner = {
    self.inner_entity.load(Ordering::Relaxed)
};
let handler = { handler };
let name = { // keep this note
read() };
let data = {read();load()};
let Some(name) = next() else {return};
}
"##;
    let expected = br##"fn open() {
    let loader = { self.read_loaders().find(asset_type_id, asset_path) };
    let inner = { self.inner_entity.load(Ordering::Relaxed) };
    let handler = { handler };
    let name = {
        // keep this note
        read()
    };
    let data = {
        read();
        load()
    };
    let Some(name) = next() else { return };
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A macro can fit in a block with a required return type. Ignoring its group split short closures.
#[test]
fn a_macro_tail_fits_inside_required_braces() {
    let source = br##"fn work(){
schedule.add_systems(|| -> () {panic!("Executor ignored Stepping")});
let _ = async move {todo!()};
let ptr = unsafe {msg_send![super(this), init]};
let ok = ready(async {check!(first, second)});
}
"##;
    let expected = br##"fn work() {
    schedule.add_systems(|| -> () { panic!("Executor ignored Stepping") });
    let _ = async move { todo!() };
    let ptr = unsafe { msg_send![super(this), init] };
    let ok = ready(async { check!(first, second) });
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A long macro must leave the block open. Adding punctuation to a saturated width can overflow.
#[test]
fn a_wide_macro_keeps_the_block_open() {
    let text = "x".repeat(255);
    let source = format!("fn run(){{let value = async {{ trace!(\"{text}\") }};}}\n");
    let expected = format!(
        "fn run() {{\n    let value = async {{\n        trace!(\n            \"{text}\"\n        )\n    }};\n}}\n"
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// Style 2024 keeps an empty loop in a callback on a separate line. Applying it to both styles expanded short callbacks.
#[test]
fn an_empty_loop_fits_inside_a_typed_closure() {
    let source = br#"fn configure(){
linker.func_wrap("", "f", || -> Result<()> {loop {}})?;
linker.func_wrap("", "next", || -> Result<()> {loop { step(); }})?;
}
"#;
    let legacy = br#"fn configure() {
    linker.func_wrap("", "f", || -> Result<()> { loop {} })?;
    linker.func_wrap("", "next", || -> Result<()> {
        loop {
            step();
        }
    })?;
}
"#;
    let current = br#"fn configure() {
    linker.func_wrap("", "f", || -> Result<()> {
        loop {}
    })?;
    linker.func_wrap("", "next", || -> Result<()> {
        loop {
            step();
        }
    })?;
}
"#;
    check(source, legacy, Edition::E2021, StyleEdition::E2021);
    check(source, current, Edition::E2021, StyleEdition::E2024);
}

/// A const block can fit after the call splits. Restricting it to the remaining argument width split its body.
#[test]
fn a_const_argument_moves_as_a_block() {
    let source = br##"fn configure(){
let value = call(first, const { READ_ONLY_WORKSPACE_DIRECTORY_CONFIGURATION_PATH });
let brief = call(first, const { VALUE });
}
"##;
    let expected = br##"fn configure() {
    let value = call(
        first,
        const { READ_ONLY_WORKSPACE_DIRECTORY_CONFIGURATION_PATH },
    );
    let brief = call(first, const { VALUE });
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A header comment needs its own line. A lone trailing comment stays beside the opening brace.
/// A comment before the condition must not push the loop body onto another line.
#[test]
fn comments_follow_the_control_header_and_empty_body() {
    let source = br##"fn repeat(){
'label: loop // stop here
{break 'label;}
while /* one */ //two
ok {}
while ok /* not ready */ {work();}
loop { // pending
}
if ready { /* ok */ }
}
mod tests { // keep
}
fn stub() { // keep
}
mod more { // move with the body
fn item(){}
}
"##;
    let expected = br##"fn repeat() {
    'label: loop
    // stop here
    {
        break 'label;
    }
    while
    /* one */ //two
    ok {}
    while ok
    /* not ready */
    {
        work();
    }
    loop { // pending
    }
    if ready { /* ok */ }
}
mod tests { // keep
}
fn stub() { // keep
}
mod more {
    // move with the body
    fn item() {}
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A short super let uses the same limit as let. Ignoring its prefix displaced the else block.
#[test]
fn a_super_let_binding_counts_its_prefix() {
    let source = br##"#![feature(super_let)]
fn bind(){
super let x = (&1,) else {3};
super let identifier_ab = Some(1) else {return};
super let identifier_abc = Some(1) else {return};
}
"##;
    let expected = br##"#![feature(super_let)]
fn bind() {
    super let x = (&1,) else { 3 };
    super let identifier_ab = Some(1) else { return };
    super let identifier_abc = Some(1) else {
        return;
    };
}
"##;
    let tree = parse(source, Edition::E2021);
    let formatted = parse(expected, Edition::E2021);
    for input in [&tree, &formatted] {
        assert_eq!(input.diagnostics().len(), 3);
        for diagnostic in input.diagnostics() {
            assert_eq!(diagnostic.reason, rsc_syntax::ParseError::RequiresFeature("super_let"));
        }
    }
    for style_edition in STYLES {
        let options = Options::new(style_edition);
        assert_eq!(layout(&tree, options).as_ref(), expected);
        assert!(matches!(layout(&formatted, options), Cow::Borrowed(b) if b == expected));
    }
}

/// An argument needs space for its comma. Splitting an unbreakable name changed the enclosing block or lost its layout.
/// Rustfmt returns the second and third calls unchanged. Each layout has fewer columns past the line limit.
#[test]
fn an_unbreakable_name_takes_its_own_line() {
    let v87 = "x".repeat(87);
    let v88 = "x".repeat(88);
    let v97 = "x".repeat(97);
    let source = format!(
        r#"fn read_all(){{
let one={{read (  {v87}  )}};
let two={{read (  {v88}  )}};
let three={{read! (  {v88}  )}};
let four={{{v97}}};
let five=read(thing);
}}
"#
    );
    let expected = format!(
        r#"fn read_all() {{
    let one = {{
        read(
            {v87},
        )
    }};
    let two = {{
        read(
            {v88},
        )
    }};
    let three = {{
        read!(
            {v88}
        )
    }};
    let four = {{
        {v97}
    }};
    let five = read(thing);
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A short block can fit below a binding. Missing keywords and delimiters forced a second break inside the block.
#[test]
fn a_binding_counts_the_whole_block_and_call() {
    let v60 = "x".repeat(60);
    let v69 = "x".repeat(69);
    let v71 = "x".repeat(71);
    let v72 = "x".repeat(72);
    let v74 = "x".repeat(74);
    let source = format!(
        r#"fn f(){{
let value=async move {{ read({v69}) }};
let value=call(|| -> () {{read!({v60})}});
let value=run({{read({v72})}});
let value=unsafe {{read({v69})}};
let value=run(|x| {{read({v74})}});
let value=async move {{read({v71})}};
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value =
        async move {{ read({v69}) }};
    let value =
        call(|| -> () {{ read!({v60}) }});
    let value =
        run({{ read({v72}) }});
    let value =
        unsafe {{ read({v69}) }};
    let value =
        run(|x| read({v74}));
    let value = async move {{
        read({v71})
    }};
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A block can occupy the receiver line. The formatter rejected the following method when its name crossed column 100.
#[test]
fn a_plain_block_can_split_before_its_method() {
    let value = "x".repeat(80);
    let source = format!("fn f(){{{{S::new(\"{value}\",)}}.go();}}");
    let expected = format!("fn f() {{\n    {{ S::new(\"{value}\") }}\n        .go();\n}}\n");
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A method can fit below its receiver. The formatter split the block before checking that line.
#[test]
fn a_short_block_can_move_with_its_method() {
    let v65 = "x".repeat(65);
    let v66 = "x".repeat(66);
    let v69 = "x".repeat(69);
    let source = format!(
        r#"fn f(){{
let value=obj.get(unsafe {{read({v65})}});
let value=obj.get(unsafe {{read({v66})}});
let value=obj.get(unsafe {{read({v69})}});
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value =
        obj.get(unsafe {{ read({v65}) }});
    let value = obj
        .get(unsafe {{ read({v66}) }});
    let value = obj.get(unsafe {{
        read({v69})
    }});
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// Adjacent arm comments share a column. The formatter ignored pattern widths and lost the alignment.
#[test]
fn match_comments_align_with_their_own_group() {
    let source = br##"fn code(){
match op{
Start=>1,// start
Op::Long|Op::Last=>2,// more
End=>3,// end

Other=>4,// other
Some(x) if ok=>f(x),// call
_=>0,
}
}
"##;
    let expected = br##"fn code() {
    match op {
        Start => 1,               // start
        Op::Long | Op::Last => 2, // more
        End => 3,                 // end

        Other => 4,            // other
        Some(x) if ok => f(x), // call
        _ => 0,
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Comments align by display width. Byte counts moved comments after Greek letters and wide characters.
#[test]
fn trailing_comments_measure_text_in_columns() {
    let source = r##"fn f(){
let arr=[
"αβ", // greek
"ab", // latin
"界", // wide
"abz", // three
];
let v = Foo{
a:'·', // middle
b:'→', // arrow
long:'c', // latin
};
}
"##
    .as_bytes();
    let expected = r##"fn f() {
    let arr = [
        "αβ",  // greek
        "ab",  // latin
        "界",  // wide
        "abz", // three
    ];
    let v = Foo {
        a: '·',    // middle
        b: '→',    // arrow
        long: 'c', // latin
    };
}
"##
    .as_bytes();
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A final comment can span several lines. The second line lost the space for the arm separator.
#[test]
fn a_final_arm_comment_continues_after_the_separator() {
    let source = br##"fn f(){
match x{
First=>2, // first
A=>1, // second
// more
}
match x{
0=>12, // zero
13..=23=>x-12,// hours
_=>x, // fallback
}
}
"##;
    let expected = br##"fn f() {
    match x {
        First => 2, // first
        A => 1,     // second
                     // more
    }
    match x {
        0 => 12,           // zero
        13..=23 => x - 12, // hours
        _ => x,            // fallback
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The final parameter determines the call width. A singleton tuple cost an extra column and an array lost its separator.
#[test]
fn typed_closures_fit_tuple_and_array_parameters() {
    let v25 = "x".repeat(25);
    let v41 = "x".repeat(41);
    let v42 = "x".repeat(42);
    let source = format!(
        r#"fn f(){{
{v41}.root().func_wrap("f",1,|(a,):(ResourceAny,)|{{r.drop();Ok(())}})?;
{v42}.root().func_wrap("f",1,|(a,):(ResourceAny,)|{{r.drop();Ok(())}})?;
{v25}.root().func_wrap("f",1,|a:[u32;8]|{{r.drop();Ok(())}})?;
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    {v41}
        .root()
        .func_wrap("f", 1, |(a,): (ResourceAny,)| {{
            r.drop();
            Ok(())
        }})?;
    {v42}
        .root()
        .func_wrap("f", 1, |(a,): (ResourceAny,)| {{
            r.drop();
            Ok(())
        }})?;
    {v25}
        .root()
        .func_wrap("f", 1, |a: [u32; 8]| {{
            r.drop();
            Ok(())
        }})?;
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A multiline loop can require a closure block. The formatter omitted the braces around while and for bodies.
#[test]
fn closures_wrap_multiline_while_and_for_bodies() {
    let source = br##"fn f(){
run(||while ready { tick(); });
call(1,move ||for x in values { tick(x); });
let empty = || while ready {};
}
"##;
    let expected = br##"fn f() {
    run(|| {
        while ready {
            tick();
        }
    });
    call(1, move || {
        for x in values {
            tick(x);
        }
    });
    let empty = || while ready {};
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Only style 2024 wraps a final loop callback. A standalone closure or an earlier argument keeps the loop directly.
#[test]
fn a_loop_callback_uses_the_call_position_and_style() {
    let source = br#"fn f(){
spawn(||loop{tick();});
call(||loop{tick();},x);
let task = ||loop{tick();};
}
"#;
    let previous = br#"fn f() {
    spawn(|| loop {
        tick();
    });
    call(
        || loop {
            tick();
        },
        x,
    );
    let task = || loop {
        tick();
    };
}
"#;
    let current = br#"fn f() {
    spawn(|| {
        loop {
            tick();
        }
    });
    call(
        || loop {
            tick();
        },
        x,
    );
    let task = || loop {
        tick();
    };
}
"#;
    check(source, previous, Edition::E2021, StyleEdition::E2021);
    check(source, current, Edition::E2021, StyleEdition::E2024);
}

/// An assignment can end a short block. The formatter split short assignments and declined a long right operand.
/// Rustfmt returns the long assignment unchanged. Its layout removes two spaces past the line limit.
#[test]
fn block_assignments_fit_the_line_or_overflow_alone() {
    let v54 = "x".repeat(54);
    let v62 = "x".repeat(62);
    let v78 = "x".repeat(78);
    let v97 = "x".repeat(97);
    let source = format!(
        r#"fn f(){{
let a={{v=xxx}};
let b=unsafe {{ v += {v78} }};
let c=|| -> () {{state.value={v54}}};
let d=run(async {{v=read({v62})}});
let e={{v  =  {v97}}};
let f=after();
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let a = {{ v = xxx }};
    let b = unsafe {{
        v += {v78}
    }};
    let c = || -> () {{ state.value = {v54} }};
    let d = run(async {{ v = read({v62}) }});
    let e = {{
        v = {v97}
    }};
    let f = after();
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A tuple needs its comma on the binding line. A single array element can use the whole continuation line.
#[test]
fn a_single_element_reserves_only_its_own_punctuation() {
    let v77 = "x".repeat(77);
    let v80 = "x".repeat(80);
    let v81 = "x".repeat(81);
    let v88 = "x".repeat(88);
    let v90 = "x".repeat(90);
    let source = format!(
        r#"fn f(){{
let value=({v80},);
let value=({v81},);
let value=({v88},);
let value=[{v88}];
let value={{ ({v77},) }};
let value=&  {v90};
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value = ({v80},);
    let value =
        ({v81},);
    let value = (
        {v88},
    );
    let value = [
        {v88},
    ];
    let value =
        {{ ({v77},) }};
    let value =
        &{v90};
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A macro input past the limit moves below the opening delimiter. The statement owns the semicolon.
/// Rustfmt returns both statements unchanged and keeps the spaces after the delimiter.
#[test]
fn a_wide_macro_input_moves_below_its_delimiter() {
    let v85 = "x".repeat(85);
    let v89 = "x".repeat(89);
    let v92 = "x".repeat(92);
    let source = format!(
        r#"fn f(){{
read! (  {v92}  ) ;
let v  =  read! (  {v92}  ) ;
read ( {v89} ) ? ;
return ({v85},);
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    read!(
        {v92}
    );
    let v = read!(
        {v92}
    );
    read(
        {v89},
    )?;
    return ({v85},);
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// Only the line needs space for the closing call and try. The argument limit cut short closures two columns early.
#[test]
fn a_closure_counts_the_caller_suffix_only_on_the_line() {
    let v47 = "x".repeat(47);
    let v48 = "x".repeat(48);
    let v66 = "x".repeat(66);
    let v73 = "x".repeat(73);
    let source = format!(
        r#"fn f(){{
let value=run(1, |x| {{read({v47})}});
let value=run(1, |x| {{read({v48})}});
let value=Some(|x| {{read({v66})}})?;
let value=Some(|x| {{read!({v73})}})?;
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value = run(1, |x| read({v47}));
    let value = run(1, |x| {{
        read({v48})
    }});
    let value = Some(|x| read({v66}))?;
    let value =
        Some(|x| read!({v73}))?;
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A callback body can need braces to fit. Splitting the inner call instead gave different results for equivalent inputs.
#[test]
fn a_callback_uses_the_same_width_with_or_without_braces() {
    let v55 = "x".repeat(55);
    let v74 = "x".repeat(74);
    let v77 = "x".repeat(77);
    let source = format!(
        r#"fn f(){{
let value=run(|x| read({v77}));
let value=run(|x| {{read({v77})}});
let value=run(1,|x| read!({v55}));
let value=run(|| {{ {v77} }});
let value=run(|| {v74}+1);
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value = run(|x| {{
        read({v77})
    }});
    let value = run(|x| {{
        read({v77})
    }});
    let value = run(1, |x| {{
        read!({v55})
    }});
    let value =
        run(|| {v77});
    let value =
        run(|| {v74} + 1);
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A final method can take a full line. Counting source braces split the callback first and changed the next pass.
#[test]
fn a_callback_chain_can_split_before_it_needs_braces() {
    let v40 = "x".repeat(40);
    let v61 = "x".repeat(61);
    let v72 = "x".repeat(72);
    let v73 = "x".repeat(73);
    let source = format!(
        r#"fn f(){{
let value=a.b().call(|x| {{read({v72})}})?;
let value=a.b().call(|x| read({v73}))?;
let value=a.b().call(1, |x| {{read({v40})}});
let value=obj.call(|x| {{read({v61})}})?;
let value=obj.call(|x| read({v73}))?;
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value = a
        .b()
        .call(|x| read({v72}))?;
    let value = a.b().call(|x| {{
        read({v73})
    }})?;
    let value = a
        .b()
        .call(1, |x| read({v40}));
    let value =
        obj.call(|x| read({v61}))?;
    let value = obj.call(|x| {{
        read({v73})
    }})?;
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// The call can move and split before the block must split. An early break inside the block hid this choice.
#[test]
fn a_block_argument_can_stay_flat_in_a_vertical_call() {
    let v41 = "x".repeat(41);
    let v42 = "x".repeat(42);
    let v64 = "x".repeat(64);
    let v66 = "x".repeat(66);
    let v67 = "x".repeat(67);
    let v68 = "x".repeat(68);
    let v71 = "x".repeat(71);
    let source = format!(
        r#"fn f(){{
let value=run(async move {{read({v66})}});
let value=run(async move {{read({v67})}});
let value=obj.get(async move {{read!({v64})}});
let value=run(const {{read({v71})}});
let value=Some(const {{read!({v68})}})?;
let value=run(1,async move {{read({v41})}});
let value=run(1,async move {{read({v42})}});
let value=run(1,const {{read!({v42})}});
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value =
        run(
            async move {{ read({v66}) }},
        );
    let value = run(async move {{
        read({v67})
    }});
    let value =
        obj.get(
            async move {{ read!({v64}) }},
        );
    let value =
        run(
            const {{ read({v71}) }},
        );
    let value = Some(
        const {{ read!({v68}) }},
    )?;
    let value = run(
        1,
        async move {{ read({v41}) }},
    );
    let value = run(1, async move {{
        read({v42})
    }});
    let value = run(
        1,
        const {{ read!({v42}) }},
    );
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A long path can split from its method. Ignoring that choice split the short block inside the method.
#[test]
fn the_receiver_and_block_can_use_different_lines() {
    let v50 = "x".repeat(50);
    let v62 = "x".repeat(62);
    let v66 = "x".repeat(66);
    let v68 = "x".repeat(68);
    let v73 = "x".repeat(73);
    let source = format!(
        r#"fn f(){{
let value=receiver.check(async move {{read({v50})}});
let value=receiver.check(async {{read({v62})}});
let value=receiver.check(const {{read({v68})}});
let value=receiver.check(unsafe {{read({v66})}});
let value=receiver.check({{read({v73})}});
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value =
        receiver.check(async move {{ read({v50}) }});
    let value = receiver
        .check(async {{ read({v62}) }});
    let value = receiver.check(
        const {{ read({v68}) }},
    );
    let value = receiver
        .check(unsafe {{ read({v66}) }});
    let value = receiver
        .check({{ read({v73}) }});
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A vertical block ends with a comma. Counting the caller suffix split the block.
/// Rustfmt does not count the word `const` and returns the last call of `get` unchanged. The block then gets its rows.
#[test]
fn a_vertical_block_counts_only_the_argument_comma() {
    let v66 = "x".repeat(66);
    let v72 = "x".repeat(72);
    let v75 = "x".repeat(75);
    let v76 = "x".repeat(76);
    let source = format!(
        r#"fn f(){{
let value=Some(async move {{read({v66})}})?;
let value=run(1,const {{read({v76})}});
let value=obj.get(const {{read({v75})}});
let value=obj.get(const {{read({v76})}});
let value=f(async {{read({v72})}});
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value =
        Some(
            async move {{ read({v66}) }},
        )?;
    let value = run(
        1,
        const {{ read({v76}) }},
    );
    let value = obj.get(
        const {{ read({v75}) }},
    );
    let value = obj.get(
        const {{
            read({v76})
        }},
    );
    let value =
        f(
            async {{
                read({v72})
            }},
        );
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A method can gain a valid block layout below the binding. Restoring the source too early hid this choice.
#[test]
fn a_method_can_move_its_block_below_the_binding() {
    let v58 = "x".repeat(58);
    let v74 = "x".repeat(74);
    let v77 = "x".repeat(77);
    let v78 = "x".repeat(78);
    let source = format!(
        r#"fn f(){{
let value=obj.get(const {{read!({v77})}});
let value=r.check(1,const {{read({v78})}});
let longer_name=receiver.check(async {{read({v58})}})?;
run(async move {{read({v74})}});
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value =
        obj.get(
            const {{
                read!({v77})
            }},
        );
    let value =
        r.check(
            1,
            const {{
                read({v78})
            }},
        );
    let longer_name = receiver
        .check(async {{ read({v58}) }})?;
    run(
        async move {{ read({v74}) }},
    );
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A following method takes its own line. Splitting the earlier argument list added a line and moved its block.
#[test]
fn an_intermediate_call_can_extend_its_block() {
    let source = br##"fn f(){
if ready {
if ready {
if ready {
cx.background_spawn(async move {
    db.delete_global_marks_path(workspace_id, name).await
}).detach_and_log_err(cx);
}
}
}
}
"##;
    let expected = br##"fn f() {
    if ready {
        if ready {
            if ready {
                cx.background_spawn(async move {
                    db.delete_global_marks_path(workspace_id, name).await
                })
                .detach_and_log_err(cx);
            }
        }
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A line comment ends its row. Ignoring it lost tuple indentation and left spaces after attributes.
#[test]
fn field_comments_keep_their_attribute_and_type() {
    let source = br##"struct Fields(#[cfg(unix)] // first
pub u32,#[cfg(not(unix))] /* second */
pub(crate) u64);
struct Separate(#[cfg(test)]
/* marker */ usize, u32);
struct Named {#[cfg(unix)] /* first */
pub first: usize}
"##;
    let expected = br##"struct Fields(
    #[cfg(unix)] // first
    pub u32,
    #[cfg(not(unix))] /* second */ pub(crate) u64,
);
struct Separate(
    #[cfg(test)]
    /* marker */
    usize,
    u32,
);
struct Named {
    #[cfg(unix)] /* first */ pub first: usize,
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Comments on both sides of a field comma must keep one separator. A variant keeps its discriminant comment.
#[test]
fn comments_keep_their_field_and_variant() {
    let source = b"struct Data {field:String /* type */ , /* end */\n}\nenum Color {Green /* grass */ = 1,}";
    let expected =
        b"struct Data {\n    field: String /* type */, /* end */\n}\nenum Color {\n    Green /* grass */ = 1,\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Only a comment before the last separator belongs to the field. Omitting the separator left the comment against the closing parenthesis.
#[test]
fn a_final_tuple_field_comment_keeps_the_comma_before_it() {
    let source = br##"struct Fields(u32, u64
// first
);
struct Trailing(u32,u64,
// second
);
struct Short(u32,u64 /* last */);
"##;
    let expected = br##"struct Fields(
    u32,
    u64, // first
);
struct Trailing(
    u32,
    u64,
    // second
);
struct Short(u32, u64 /* last */);
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Module docs keep their blank line. Applying the field rule to a module joined two unrelated comments.
#[test]
fn a_field_and_a_module_keep_distinct_comment_spacing() {
    let source = br##"//! Module docs.

// Run this example.
struct Example {
/// Field docs.

// Extra information.
pub first: u64,
}
"##;
    let expected = br##"//! Module docs.

// Run this example.
struct Example {
    /// Field docs.
    // Extra information.
    pub first: u64,
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A call in a single element has 60 columns. Counting only its argument left the call flat or moved its binding.
#[test]
fn a_single_element_shares_its_width_with_a_nested_call() {
    let v52 = "x".repeat(52);
    let v54 = "x".repeat(54);
    let v55 = "x".repeat(55);
    let v75 = "x".repeat(75);
    let source = format!(
        r#"fn f(){{
let value=(read({v54}),);
let value=(read({v55}),);
let value=[read({v54})?];
let value=[&read({v54})];
let value=run([read({v75})]);
let value=run(read!({v75}));
let value=(read(1,{v52}),);
let value={{ [read({v55})] }};
let value=|| -> () {{ (read!({v54}),) }};
let value=[read({v55}), y];
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value = (read({v54}),);
    let value = (read(
        {v55},
    ),);
    let value = [read(
        {v54},
    )?];
    let value = [&read(
        {v54},
    )];
    let value = run([read(
        {v75},
    )]);
    let value = run(read!(
        {v75}
    ));
    let value = (read(
        1,
        {v52},
    ),);
    let value = {{
        [read(
            {v55},
        )]
    }};
    let value = || -> () {{
        (read!(
            {v54}
        ),)
    }};
    let value = [
        read({v55}),
        y,
    ];
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A list can split inside a call. Moving the call first left no room for the innermost element and its comma.
#[test]
fn a_nested_list_can_break_before_the_outer_call() {
    let v75 = "x".repeat(75);
    let v83 = "x".repeat(83);
    let v84 = "x".repeat(84);
    let source = format!(
        r#"fn f(){{
let value=get(({v83},));
let value=get([{v84}]);
let value=get(({v75}, a));
let value=get([{v75}, a]);
let value=[({v83},)];
let value=(({v84},),);
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value =
        get(({v83},));
    let value = get([
        {v84},
    ]);
    let value = get((
        {v75},
        a,
    ));
    let value = get([
        {v75},
        a,
    ]);
    let value =
        [({v83},)];
    let value = ((
        {v84},
    ),);
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// The comma ends a vertical element. Counting the outer delimiter instead split a macro again on the next pass.
#[test]
fn a_vertical_element_reserves_its_comma_once() {
    let v54 = "x".repeat(54);
    let v84 = "x".repeat(84);
    let v85 = "x".repeat(85);
    let source = format!(
        r#"fn f(){{
let value=[y,read!({v84})];
let value=[read({v85})?,y];
let value=run(read({v54})?);
let value={{read({v85})??}};
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value = [
        y,
        read!({v84}),
    ];
    let value = [
        read(
            {v85},
        )?,
        y,
    ];
    let value = run(read(
        {v54},
    )?);
    let value = {{
        read(
            {v85},
        )??
    }};
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A return reserves one extra column. Missing it left the last try or a macro on a full line.
#[test]
fn a_return_reserves_the_jump_and_all_tries() {
    let v80 = "x".repeat(80);
    let v81 = "x".repeat(81);
    let source = format!(
        r#"fn f(){{
return read!({v81});
return read({v81})?;
return read({v80})??;
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    return read!(
        {v81}
    );
    return read(
        {v81},
    )?;
    return read(
        {v80},
    )??;
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A long name keeps its parentheses and prefixes. Missing their width declined a valid file or split an unbreakable operand.
#[test]
fn parentheses_and_prefixes_stay_with_a_long_name() {
    let v84 = "x".repeat(84);
    let v86 = "x".repeat(86);
    let v87 = "x".repeat(87);
    let v89 = "x".repeat(89);
    let v90 = "x".repeat(90);
    let v91 = "x".repeat(91);
    let source = format!(
        r#"fn f(){{
let value  = ( {v89} ) ;
let value  = ( {v90} ) ;
let v  =  &mut  {v86} ;
let v  =  &mut  {v87} ;
let v  =  & & {v90} ;
let value  = get(( {v84} ));
let value  = get(( {v90} ));
let value  = {{ ( {v90} ) }};
let value  = {{ ( {v91} ) }};
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value =
        ({v89});
    let value =
        ({v90});
    let v =
        &mut {v86};
    let v =
        &mut {v87};
    let v =
        &&{v90};
    let value =
        get(({v84}));
    let value = get(
        ({v90}),
    );
    let value = {{
        ({v90})
    }};
    let value = {{
        ({v91})
    }};
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A jump can keep an overlong operand. Measuring only the name declined the file and left other statements untouched.
/// Rustfmt returns the last four jumps unchanged. Each layout removes the extra spaces past the line limit.
/// The measure of the source omitted its indentation, so the source won the comparison.
#[test]
fn an_unbreakable_return_loses_its_extra_spaces() {
    let v82 = "x".repeat(82);
    let v83 = "x".repeat(83);
    let v86 = "x".repeat(86);
    let v87 = "x".repeat(87);
    let v88 = "x".repeat(88);
    let source = format!(
        r#"fn f(){{
return &mut  {v82} ;
return &mut  {v83} ;
return ( {v86} ) ;
return & {v87} ;
return {v88} ;
let result=finish( );
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    return &mut {v82};
    return &mut {v83};
    return ({v86});
    return &{v87};
    return {v88};
    let result = finish();
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// Only one pair of parentheses prints. Losing the source range declined long operands on either side of a binary operator.
/// Rustfmt returns the last four statements unchanged. Each layout has fewer columns past the line limit than its source.
#[test]
fn a_collapsed_group_keeps_the_operand_boundary() {
    let v87 = "x".repeat(87);
    let v88 = "x".repeat(88);
    let v90 = "x".repeat(90);
    let v91 = "x".repeat(91);
    let source = format!(
        r#"fn f(){{
let value  =  before + ((( {v87} ))) ;
let value  =  before + ((( {v88} ))) ;
let value  =  ( ( {v88} ) ) + after ;
let value  =  ( ( {v91} ) ) + after ;
let value  =  ( ( {v90} ) ) ;
return ( ( {v87} ) ) ;
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    let value = before
        + ({v87});
    let value = before
        + ({v88});
    let value =
        ({v88})
            + after;
    let value =
        ({v91})
            + after;
    let value =
        ({v90});
    return ({v87});
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// The innermost list needs room for the enclosing list and the jump. Missing that space split the wrong list.
#[test]
fn nested_singletons_reserve_the_enclosing_delimiters() {
    let v81 = "x".repeat(81);
    let v82 = "x".repeat(82);
    let v83 = "x".repeat(83);
    let v84 = "x".repeat(84);
    let source = format!(
        r#"fn f(){{
return [ ( {v83}, ) ] ;
return [ ( {v84}, ) ] ;
return [ [ {v84} ] ] ;
return ( [ {v84} ], ) ;
let value = get([ ( {v82}, ) ]) ;
let value = get([ ( {v81}, ) ]) ;
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    return [
        ({v83},),
    ];
    return [(
        {v84},
    )];
    return [[
        {v84},
    ]];
    return ([
        {v84},
    ],);
    let value =
        get([
            ({v82},),
        ]);
    let value = get([(
        {v81},
    )]);
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// Each list adds an indentation level. Counting only one list changed the source when its name could not fit.
/// Rustfmt returns two of these statements unchanged. A name that has no room behind both parentheses gets its own row.
#[test]
fn nested_element_indentation_follows_the_statement() {
    let v83 = "x".repeat(83);
    let v84 = "x".repeat(84);
    let v87 = "x".repeat(87);
    let v88 = "x".repeat(88);
    let source = format!(
        r#"fn f(){{
[ ( {v87}, ) ] ;
[ ( {v88}, ) ] ;
let item = {{ ( ( {v83}, ), ) }} ;
let item = {{ ( ( {v84}, ), ) }} ;
let other = [ ( {v88}, ) ] ;
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    [({v87},)];
    [(
        {v88},
    )];
    let item = {{
        (({v83},),)
    }};
    let item = {{
        ((
            {v84},
        ),)
    }};
    let other = [(
        {v88},
    )];
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// The final method can move with a predicate. Splitting at the Boolean operator first lost the block around both conditions.
#[test]
fn a_boolean_callback_keeps_both_conditions_on_the_method_line() {
    let source = br##"fn select(){
if let Some(row) = table.find(|n| n.is::<TableSectionElement>() && n.local_name() == &tag!("tbody")) { take(row); }
if let Some(row) = table.nodes().iter().find(|n| n.is::<TableSectionElement>() && n.local_name() == &tag!("tbody")) { take(row); }
if let Some(row) = table.find(|n| n.is::<TableSectionElement>() || n.local_name() == &tag!("tbody")) { take(row); }
}
"##;
    let expected = br##"fn select() {
    if let Some(row) =
        table.find(|n| n.is::<TableSectionElement>() && n.local_name() == &tag!("tbody"))
    {
        take(row);
    }
    if let Some(row) = table
        .nodes()
        .iter()
        .find(|n| n.is::<TableSectionElement>() && n.local_name() == &tag!("tbody"))
    {
        take(row);
    }
    if let Some(row) =
        table.find(|n| n.is::<TableSectionElement>() || n.local_name() == &tag!("tbody"))
    {
        take(row);
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A long predicate needs a block. Breaking at the operator first split the header before its opening brace.
#[test]
fn a_long_boolean_callback_keeps_its_block() {
    let source = br##"fn select(){
if let Some(row) = table.find(|n| n.is::<InteractiveTableSectionHeaderElement>() && n.local_name() == &tag!("tbody")) { take(row); }
if let Some(row) = table.nodes().iter().find(|n| n.is::<InteractiveTableSectionHeaderElement>() && n.local_name() == &tag!("tbody")) { take(row); }
if let Some(row) = table.find(|n| n.is::<InteractiveTableSectionHeaderElement>() || n.local_name() == &tag!("tbody")) { take(row); }
}
"##;
    let expected = br##"fn select() {
    if let Some(row) = table.find(|n| {
        n.is::<InteractiveTableSectionHeaderElement>() && n.local_name() == &tag!("tbody")
    }) {
        take(row);
    }
    if let Some(row) = table.nodes().iter().find(|n| {
        n.is::<InteractiveTableSectionHeaderElement>() && n.local_name() == &tag!("tbody")
    }) {
        take(row);
    }
    if let Some(row) = table.find(|n| {
        n.is::<InteractiveTableSectionHeaderElement>() || n.local_name() == &tag!("tbody")
    }) {
        take(row);
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A closure block moves the call terminator. Counting it twice split a macro until the next pass.
#[test]
fn a_predicate_reserves_only_punctuation_on_its_own_line() {
    let v52 = "x".repeat(52);
    let v62 = "x".repeat(62);
    let v64 = "x".repeat(64);
    let source = format!(
        r#"fn f(){{
if let Some(item) = node.find(|n| n.verify::<{v52}>() && n.name() == &tag!("a")) {{ take(item); }}
if let Some(item) = node.find(|n| n.verify::<{v62}>() && n.name() == &tag!("a")) {{ take(item); }}
let item = node.find(|n| n.valid() && n.kind() != {v64} && n.other());
}}
"#
    );
    let expected = format!(
        r#"fn f() {{
    if let Some(item) = node.find(|n| {{
        n.verify::<{v52}>() && n.name() == &tag!("a")
    }}) {{
        take(item);
    }}
    if let Some(item) = node.find(|n| {{
        n.verify::<{v62}>()
            && n.name() == &tag!("a")
    }}) {{
        take(item);
    }}
    let item = node.find(|n| {{
        n.valid()
            && n.kind() != {v64}
            && n.other()
    }});
}}
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// A negated call includes its closure body. Counting only the braces moved the operator on the second pass.
#[test]
fn negation_keeps_the_full_predicate_width() {
    let source = br##"fn f(){
if ready { if ready {
if inner.starts_with("$cursor") && !inner["$cursor".len()..].starts_with(|c: char| {c.is_ascii_alphanumeric() || c == '_'}) { return true; }
}}
if command.is_empty() || !command.chars().all(|character| {character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')}) { return true; }
}
"##;
    let expected = br##"fn f() {
    if ready {
        if ready {
            if inner.starts_with("$cursor")
                && !inner["$cursor".len()..]
                    .starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
            {
                return true;
            }
        }
    }
    if command.is_empty()
        || !command.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
    {
        return true;
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A guard ends before the arm arrow. Treating its closing brace as an arm boundary separated the arrow from the guard.
#[test]
fn a_guard_block_keeps_its_arm_arrow() {
    let source = br##"fn check(value: u8){
match value {
n if match n { 0 => false, _ => true } => {},
n if { ready(n) } => run(n),
n if { let y = check_value(n); y } => { use_value(n); },
_ => {}
}
}
"##;
    let expected = br##"fn check(value: u8) {
    match value {
        n if match n {
            0 => false,
            _ => true,
        } => {}
        n if { ready(n) } => run(n),
        n if {
            let y = check_value(n);
            y
        } =>
        {
            use_value(n);
        }
        _ => {}
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A record pattern can end with a brace on its own line. Treating it as a guard moved the arm body.
#[test]
fn a_record_pattern_does_not_split_the_arm_body() {
    let source = br##"fn process(message: Message){
match message {
Message::PendingInstruction { instruction, result_index, arguments, before } => { process(instruction); }
Message::ReplacePattern { replaced_char: None, replacement: Some(value) } => value.to_string(),
_ => return,
}
}
"##;
    let expected = br##"fn process(message: Message) {
    match message {
        Message::PendingInstruction {
            instruction,
            result_index,
            arguments,
            before,
        } => {
            process(instruction);
        }
        Message::ReplacePattern {
            replaced_char: None,
            replacement: Some(value),
        } => value.to_string(),
        _ => return,
    }
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A skip ends at the field separator. A comma in the initializer cannot end the skip.
#[test]
fn field_attributes_protect_their_own_initializer() {
    let source = br##"fn f(){
let a=Point{x:x, y:y};
let b=Record{x:x, #[check] y:y, #[rustfmt::skip] z: get( 1,  2 ),};
let c=Record{ #[rustfmt::skip] x:  get(  1  ), y:y, };
let ok=1;}
"##;
    let expected = br##"fn f() {
    let a = Point { x: x, y: y };
    let b = Record {
        x: x,
        #[check]
        y: y,
        #[rustfmt::skip] z: get( 1,  2 ),
    };
    let c = Record {
        #[rustfmt::skip] x:  get(  1  ),
        y: y,
    };
    let ok = 1;
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A field attribute keeps the commas of its record. The space behind a comma is not a token, so each field has a row.
#[test]
fn a_record_keeps_joint_field_punctuation() {
    let source = b"fn f(){let b=Record{x:x,#[check] y:y,};let ok=1;}\n";
    let expected =
        b"fn f() {\n    let b = Record {\n        x: x,\n        #[check]\n        y: y,\n    };\n    let ok = 1;\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A grouped callback kept all its bounds on the result line. The two styles indent the group differently.
#[test]
fn a_grouped_callback_splits_its_bounds_inside_the_parentheses() {
    let source =
        br"fn visitors()->(impl Fn(AlphabeticalTraversal, Box<dyn TreeSink<AlphabeticalTraversal>>) -> BoxFuture<'static,Result<Box<dyn Sealed>,Status>> + Send + Sync + 'static) {todo!()}
";
    let legacy = br"fn visitors() -> (impl Fn(
    AlphabeticalTraversal,
    Box<dyn TreeSink<AlphabeticalTraversal>>,
) -> BoxFuture<'static, Result<Box<dyn Sealed>, Status>>
        + Send
        + Sync
        + 'static) {
    todo!()
}
";
    let current = br"fn visitors() -> (
    impl Fn(
        AlphabeticalTraversal,
        Box<dyn TreeSink<AlphabeticalTraversal>>,
    ) -> BoxFuture<'static, Result<Box<dyn Sealed>, Status>>
    + Send
    + Sync
    + 'static
) {
    todo!()
}
";
    check(source, legacy, Edition::E2021, StyleEdition::E2021);
    check(source, current, Edition::E2021, StyleEdition::E2024);
}

/// A long capture list can break after its opening angle bracket. An unsplit list exceeded the line limit.
#[test]
fn precise_captures_split_within_the_bound() {
    let source =
        br##"fn collect<'first_collection,'second_collection,FirstCollection,SecondCollection,ThirdCollection,LastCollection>()->impl use<'first_collection,'second_collection,FirstCollection,SecondCollection,ThirdCollection,LastCollection>+Sized {()}
fn empty()->impl Sized+use<>{()}
"##;
    let expected = br##"fn collect<
    'first_collection,
    'second_collection,
    FirstCollection,
    SecondCollection,
    ThirdCollection,
    LastCollection,
>() -> impl use<
    'first_collection,
    'second_collection,
    FirstCollection,
    SecondCollection,
    ThirdCollection,
    LastCollection,
> + Sized {
    ()
}
fn empty() -> impl Sized + use<> {
    ()
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The continued capture bound starts seven columns later in style 2021. Its brace then needs another line.
#[test]
fn capture_bounds_use_the_style_indent() {
    let args = "'a, 'b, FirstCollection, SecondCollection, ThirdCollection, FirstElement, SecondElement";
    let source = format!("fn sizes<{args}>(count:usize)->impl Sized+use<{args}>{{count}}\n");
    for (style, indent, brace) in [(StyleEdition::E2021, "       ", "\n"), (StyleEdition::E2024, "", " ")] {
        let expected = format!(
            "fn sizes<\n    {},\n>(\n    count: usize,\n) -> impl Sized\n{indent}+ use<{args}>{brace}{{\n    count\n}}\n",
            args.replace(", ", ",\n    ")
        );
        check(source.as_bytes(), expected.as_bytes(), Edition::E2024, style);
    }
}

/// An initializer can wrap after the comment or before it. An inline comment caused the formatter to decline the item.
#[test]
fn comments_and_values_use_separate_line_budgets() {
    let v70 = "x".repeat(70);
    let v71 = "x".repeat(71);
    let v72 = "x".repeat(72);
    let v73 = "x".repeat(73);
    let source = format!(
        r#"const C:usize = /* {v70} */ 5;
const C:usize = /* {v71} */ 5;
const C:usize = /* {v72} */ 5;
const C:usize = /* {v73} */ 5;
const D:usize=/* purpose */match n{{true=>3,false=>0}};
"#
    );
    let expected = format!(
        r#"const C: usize = /* {v70} */ 5;
const C: usize = /* {v71} */
    5;
const C: usize = /* {v72} */
    5;
const C: usize =
    /* {v73} */
    5;
const D: usize = /* purpose */
    match n {{
        true => 3,
        false => 0,
    }};
"#
    );
    for style in STYLES {
        check(source.as_bytes(), expected.as_bytes(), Edition::E2021, style);
    }
}

/// Constants reserve the equals sign before the initializer. A packed array used to fill the column for the comma.
#[test]
fn declarations_reserve_space_for_their_punctuation() {
    check_default_styles!("chain-width/declarations");
}

/// A short initializer block can fit on the next line. Its line comment must stay with the equals sign.
#[test]
fn a_static_initializer_keeps_its_line_comment() {
    let source = br##"pub static DATA:Vec<u8> = // data
{
vec![]};
const N:usize = { 5 };
const X:usize = {let x=5;x};
"##;
    let expected = br##"pub static DATA: Vec<u8> = // data
    { vec![] };
const N: usize = { 5 };
const X: usize = {
    let x = 5;
    x
};
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A skipped method keeps its body. Copying the header with it left the documentation and skip explanation misaligned.
#[test]
fn a_skip_preserves_the_body_after_the_header() {
    let source = br##"impl Example{
  /// Start here.
      /// More.

       #[rustfmt::skip] // Keep this layout.
   fn run(   ) {
       let a=  7;
 }
   // Two
        #[rustfmt::skip]
 fn next( ) { }
fn after( ) { }
}
"##;
    let expected = br##"impl Example {
    /// Start here.
    /// More.

    #[rustfmt::skip] // Keep this layout.
    fn run(   ) {
       let a=  7;
 }
    // Two
        #[rustfmt::skip]
    fn next( ) { }
    fn after() {}
}
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// Trailing spaces in a documentation token can mark a Markdown line break. Header alignment must preserve them.
#[test]
fn skip_headers_keep_documentation_spaces() {
    let source = b"impl X {\n /// First  \n   /// Second\n        #[rustfmt::skip] // why\n fn f( ) { }\n}\n";
    let expected = b"impl X {\n    /// First  \n    /// Second\n    #[rustfmt::skip] // why\n    fn f( ) { }\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A typed try block must fit its opening brace. An empty block at the limit lost the space for its semicolon.
#[test]
fn typed_try_blocks_reserve_their_braces() {
    let v62 = "x".repeat(62);
    let v66 = "x".repeat(66);
    let v67 = "x".repeat(67);
    let source = format!(
        r#"fn read(){{
let x = try bikeshed Foo<{v62},Bar> {{}};
let value = try bikeshed Foo<{v66},Bar>{{4}};
let value = try bikeshed Foo<{v67},Bar>{{}};
}}
"#
    );
    let expected = format!(
        r#"fn read() {{
    let x =
        try bikeshed Foo<{v62}, Bar> {{}};
    let value =
        try bikeshed Foo<{v66}, Bar> {{
            4
        }};
    let value = try bikeshed Foo<
        {v67},
        Bar,
    > {{
    }};
}}
"#
    );
    let tree = parse(source.as_bytes(), Edition::E2021);
    let formatted = parse(expected.as_bytes(), Edition::E2021);
    for input in [&tree, &formatted] {
        assert_eq!(input.diagnostics().len(), 3);
        for diagnostic in input.diagnostics() {
            assert_eq!(
                diagnostic.reason,
                rsc_syntax::ParseError::RequiresFeature("try_blocks_heterogeneous")
            );
        }
    }
    for style_edition in STYLES {
        let options = Options::new(style_edition);
        assert_eq!(layout(&tree, options).as_ref(), expected.as_bytes());
        assert!(matches!(layout(&formatted, options), Cow::Borrowed(b) if b == expected.as_bytes()));
    }
}

/// A comment after the final comma follows the last source name when imports move. Dropping the group lost that attachment.
/// Two comments that change places kept the whole list out of order.
#[test]
fn grouped_imports_keep_comments_with_their_names() {
    let source = br##"use source::{
    Schema,
    Active,
    Switch,
    //    Optional,
    //    Unused
};

use source::{
    Third,
    // Reason
    Second,
    First,
};

use source::{
    // To read
    io,
    fmt, // to write
};
"##;
    let expected = br##"use source::{
    Active,
    Schema,
    Switch,
    //    Optional,
    //    Unused
};

use source::{
    First,
    // Reason
    Second,
    Third,
};

use source::{
    fmt, // to write
    // To read
    io,
};
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A documentation comment belongs to the import. Misclassifying it separated the path from its group.
#[test]
fn import_docs_are_outside_the_group() {
    let source = br##"/// See the source.
use std::{process::Command,env,path::PathBuf};
"##;
    let expected = br##"/// See the source.
use std::{env, path::PathBuf, process::Command};
"##;
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// An outer call must measure a borrowed chain before it wraps. A safety comment in front of the body of a closure stays inside its braces.
#[test]
fn borrowed_chains_and_commented_closures() {
    check_default_styles!("chain-width/borrowed-chains");
}

/// A multiline literal needs a separate macro argument line. Moving its internal spaces can change the string value.
#[test]
fn multiline_macro_strings() {
    check_default_styles!("chain-width/multiline-strings");
}

/// A field type can fit below its name. A type argument that cannot fit breaks its list at 101 columns.
/// Rustfmt returns that declaration unchanged at 135 columns. Keeping the source left it on one line.
#[test]
fn field_types_keep_their_own_budget() {
    check_default_styles!("chain-width/field-types");
}

/// A multiline jump can stay the value of a match arm. A semicolon changes the style 2021 output.
#[test]
fn multiline_arm_jump_uses_the_style_edition() {
    let source = b"fn f(){match x{123=>{return Err(E{some: long, foo: bar, name:long_name, more: three})}, _=>{}}}";
    for style in STYLES {
        let end = if style == StyleEdition::E2021 { "" } else { ";" };
        let expected = format!(
            "fn f() {{
    match x {{
        123 => {{
            return Err(E {{
                some: long,
                foo: bar,
                name: long_name,
                more: three,
            }}){end}
        }}
        _ => {{}}
    }}
}}
"
        );
        check(source, expected.as_bytes(), Edition::E2021, style);
    }
}

/// A generic parameter type can wrap after its opening bracket. Its attribute must stay beside the name.
#[test]
fn attribute_with_generic_parameter() {
    check_default_styles!("chain-width/generic-attr");
}

/// Bounds on either side of the equals sign wrap independently. An inline comment must not force both lists to split.
#[test]
fn bound_comments_keep_their_own_indent() {
    check_default_styles!("chain-width/aliases");
}

/// Empty parameters and predicates can disappear. A leftover separator would make the path invalid.
#[test]
fn only_empty_lists_disappear() {
    check_default_styles!("chain-width/empty");
}

/// Moving an opaque macro can keep its tokens intact. An indivisible tail string must not prevent layout of the function.
#[test]
fn opaque_assignments_and_long_tail_strings() {
    check_default_styles!("chain-width/opaque-assign");
}

/// A qualified call can exhaust the line before its arguments. The arguments then move below the path.
/// Rustfmt returns the statement unchanged when the names behind a list of types do not fit. The types then get rows.
#[test]
fn qualified_calls_measure_the_full_path() {
    check_default_styles!("chain-width/path-calls");
}

/// An attributed field pattern needs one extra level only when it binds a separate pattern.
#[test]
fn patterns_align_attributed_fields() {
    check_default_styles!("chain-width/attrpat");
}

/// The final callback in a tuple can put its body below the preceding elements.
/// The formatter split every element when the body alone exceeded the tuple width.
#[test]
fn a_tuple_can_share_its_first_row_with_a_callback_header() {
    check_launch_pairs(
        br#"fn callbacks() {
    let entry = (header::X_FRAME_OPTIONS, |_res: &Response<Body>| Some(HeaderValue::from_static("DENY")));
    let validate = ("positive lookahead", |state, inner| state.lookahead(true, inner));
    let diff = (left.subtract(&right), |in_left, in_right| in_left && !in_right);
    let union = (left.union(&right), |in_left, in_right| in_left || in_right);
    let long = (header::RESPONSE_HEADER_CONTENT_DISPOSITION, |_res: &Response<Body>| Some(HeaderValue::from_static("DENY")));
}
"#,
        br#"fn callbacks() {
    let entry = (header::X_FRAME_OPTIONS, |_res: &Response<Body>| {
        Some(HeaderValue::from_static("DENY"))
    });
    let validate = ("positive lookahead", |state, inner| {
        state.lookahead(true, inner)
    });
    let diff = (left.subtract(&right), |in_left, in_right| {
        in_left && !in_right
    });
    let union = (left.union(&right), |in_left, in_right| in_left || in_right);
    let long = (
        header::RESPONSE_HEADER_CONTENT_DISPOSITION,
        |_res: &Response<Body>| Some(HeaderValue::from_static("DENY")),
    );
}
"#,
    );
}

/// A tuple receiver breaks before the method. Its callback header determines whether the binding must break.
/// The formatter split the tuple or kept the method beside the closing parenthesis.
#[test]
fn a_tuple_receiver_counts_only_the_callback_header() {
    let source = br#"fn callbacks() {
    let policy: HeaderMetadata<Request<Body>> =
        (header::X_FRAME_OPTIONS, |_req: &Request<Body>| {
            Some(HeaderValue::from_static("DENY"))
        })
            .into();
    let array = (b'a', move |s: &mut _| {
        parse_signature(s, check_only, array_depth)
    })
        .map(|(_, child)| {
            check(child);
            convert(child)
        });
}
"#;
    check_launch_pairs(source, source);
}

/// A tuple with a multiline closure needs its own argument line. A short closure must still fit beside its caller.
#[test]
fn tuple_argument_with_closure() {
    check_default_styles!("chain-width/recclose");
}

/// A type alias can fill the first line before its other bounds. Reserving a comma split the arguments too early.
#[test]
fn alias_keeps_a_full_first_bound() {
    let source =
        b"type ResultsV2 = dyn Iterator<Item = ApplicationResponseWithDeserializedPayloadAndTransportMetadata> + Send + Sync;";
    let expected =
        b"type ResultsV2 = dyn Iterator<Item = ApplicationResponseWithDeserializedPayloadAndTransportMetadata>
    + Send
    + Sync;
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A callable result wraps inside the first bound. Aligning its arguments with later bounds lost one indentation level.
#[test]
fn callable_result_indents_the_first_bound() {
    let source =
        b"type Callback = Box<dyn FnMut() -> Response<Reply = ApplicationReply, Error = ApplicationTransportErrorWithContextAndRetryDetails> + Send + Sync>;";
    let expected = b"type Callback = Box<
    dyn FnMut() -> Response<
            Reply = ApplicationReply,
            Error = ApplicationTransportErrorWithContextAndRetryDetails,
        > + Send
        + Sync,
>;
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The outer type must allow space for each bound after a callable. Moving only its parameters can exceed the width.
#[test]
fn boxed_callable_counts_all_bounds() {
    check_default_styles!("chain-width/dynfn");
}

/// A binding must fit its first line. The formatter left long match subjects and closure headers beside the equals sign.
#[test]
fn bindings_move_the_first_line_as_a_unit() {
    check_default_styles!("chain-width/letwrap");
}

/// An index can wrap after the receiver. The formatter lost the chain when it found a closing bracket.
#[test]
fn indexed_chain_uses_receiver_width() {
    check_default_styles!("chain-width/indexed");
}

/// Record patterns count toward the parameter list width. Their braces could hide all subsequent parameters.
#[test]
fn destructured_parameter_keeps_its_list_vertical() {
    check_default_styles!("chain-width/params2");
}

/// An alternative with multiline fields needs a separate line. Its flat width can hide the required break.
#[test]
fn wide_match_alternatives_start_a_line() {
    check_default_styles!("chain-width/alternative");
}

/// Long predicates must split before a call or match. The old width check stopped at the first unknown block.
#[test]
fn split_boolean_operands_as_a_group() {
    check_default_styles!("chain-width/logic");
}

/// A long discriminant can follow the equals sign on a new line. Its value could overflow a tuple variant.
#[test]
fn enum_discriminant_fits_after_tuple() {
    check_default_styles!("chain-width/disc");
}

/// A split closure signature needs a separate return arrow. A long final parameter could push the arrow past the line limit.
#[test]
fn closure_return_after_vertical_parameters() {
    check_default_styles!("chain-width/closer");
}

/// A short block comment belongs beside the binding. A source newline could split the pattern after the comment.
#[test]
fn comments_between_binding_tokens() {
    check_default_styles!("chain-width/patternnote");
}

/// The macro name needs a space on both sides. Empty definitions can contain comments that must survive formatting.
#[test]
fn empty_macro_definition_keeps_comments() {
    check_default_styles!("chain-width/emptyrule");
}

/// The argument limit applies inside a macro definition. Copying a long call left its arguments on one line.
#[test]
fn macros_in_rules_use_the_argument_limit() {
    check_default_styles!("chain-width/maccall");
}

/// A line comment before the format string needs its own line. Copying the group left it beside the delimiter.
#[test]
fn first_macro_comment_has_a_separate_line() {
    check_default_styles!("chain-width/leadnote");
}

/// Each constant or static item uses a separate line. Copying the group hid item boundaries.
#[test]
fn macro_constant_items_share_their_group() {
    check_default_styles!("chain-width/itemmacro");
}

/// The separator must precede a line comment. The formatter kept the comma beside the next value.
#[test]
fn macro_comment_follows_argument_comma() {
    check_default_styles!("chain-width/notecomma");
}

/// An interpolation can supply parts of a declaration. The formatter split quoted tokens as if they formed an item.
#[test]
fn interpolated_macro_items_stay_opaque() {
    check_default_styles!("chain-width/interpolated");
}

/// Each declaration must align inside the expansion. The formatter copied the entire rule without indentation.
#[test]
fn macro_rules_indent_item_expansions() {
    check_default_styles!("chain-width/ruleitems");
}

/// A closing bracket can share a line with the next bound. The formatter always broke before the plus sign.
#[test]
fn extend_a_split_supertrait_after_the_closing_bracket() {
    check_default_styles!("chain-width/superb");
}

/// A multiline array shares only its opening bracket with a method. Counting all elements split the receiver.
#[test]
fn method_array_wraps_below_the_receiver() {
    check_default_styles!("chain-width/array-tail");
}

/// The last block shares its header with earlier arguments. Counting its body split a call that fit exactly.
#[test]
fn final_block_reserves_the_opening_brace() {
    check_default_styles!("chain-width/final-blocks");
}

/// A borrowed call with a multiline callback needs its own argument line. A direct closure can share the line.
#[test]
fn operators_keep_the_callback_inside_its_call() {
    let source = b"fn show() {
f.field(key,&make(|x|{use_it(x);done()}));
f.field(key,wrap(&make(|x|{use_it(x);done()})));
f.field(key,make(|x|{use_it(x);done()}) as Callback);
f.field(key,&make(|x|read(x)));
f.field(key,&|x|{use_it(x);done()});
}";
    let expected = b"fn show() {
    f.field(
        key,
        &make(|x| {
            use_it(x);
            done()
        }),
    );
    f.field(
        key,
        wrap(&make(|x| {
            use_it(x);
            done()
        })),
    );
    f.field(
        key,
        make(|x| {
            use_it(x);
            done()
        }) as Callback,
    );
    f.field(key, &make(|x| read(x)));
    f.field(key, &|x| {
        use_it(x);
        done()
    });
}
";
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
}

/// A nested function can split its list when the outer call crosses column 100.
/// Counting only the method's own arguments split the chain even when three inner arguments needed separate lines.
#[test]
fn nested_function_arguments_can_keep_a_chain_together() {
    let source = b"fn show(){
row.place(mesh().x(step(2)).y(step(3)).by(blend_colours(paint::blue(),width / 4,height / 4)));
list.place(mesh().x(step(2)).y(step(3)).by(blend_colours(paint::blue(),width / 4,height / 4)));
list.place(mesh().x(step(2)).y(step(3)).by(blend_colours(start_coordinate, end_coordinate)));
list.place(mesh().x(step(2)).y(step(3)).by(blend_colours_in_linear_space(paint::blue(), width / 4, height / 4)));
}
";
    let expected = b"fn show() {
    row.place(
        mesh()
            .x(step(2))
            .y(step(3))
            .by(blend_colours(paint::blue(), width / 4, height / 4)),
    );
    list.place(mesh().x(step(2)).y(step(3)).by(blend_colours(
        paint::blue(),
        width / 4,
        height / 4,
    )));
    list.place(
        mesh()
            .x(step(2))
            .y(step(3))
            .by(blend_colours(start_coordinate, end_coordinate)),
    );
    list.place(
        mesh()
            .x(step(2))
            .y(step(3))
            .by(blend_colours_in_linear_space(
                paint::blue(),
                width / 4,
                height / 4,
            )),
    );
}
";
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
}

/// A long chain splits a callback and its outer list. Applying its full width to a binding also moved the assignment.
#[test]
fn nested_callback_chains_use_the_outer_argument_limit() {
    let expected = b"fn show() {
    f.field(
        key,
        &make(|x| {
            x.begin()
                .apply(some_very_long_value.that_makes_the_call_wrap())
                .end()
        }),
    );
    let repo = cx.update(|cx| {
        project
            .read(cx)
            .repositories(cx)
            .values()
            .next()
            .unwrap()
            .clone()
    });
}
";
    for source in [
        "x.begin().apply(some_very_long_value.that_makes_the_call_wrap()).end()",
        "{x.begin().apply(some_very_long_value.that_makes_the_call_wrap()).end()}",
    ] {
        let input = format!(
            "fn show() {{ f.field(key,&make(|x|{source})); let repo = cx.update(|cx| {{ project.read(cx).repositories(cx).values().next().unwrap().clone() }}); }}"
        );
        for edition in EDITIONS {
            for style in STYLES {
                check(input.as_bytes(), expected, edition, style);
            }
        }
    }
}

/// A wrapped callback can force a vertical list. Looking only at the first wrapper also lost a comment's enclosing braces.
#[test]
fn wrapped_callbacks_preserve_commented_blocks() {
    check_default_styles!("chain-width/nested-callbacks");
}

/// A method can pass its remaining width to a nested function. Counting both names together split the wrong call.
#[test]
fn nested_callback_uses_each_opening_parenthesis() {
    check_default_styles!("chain-width/callback-positions");
}

/// A conditional closure can move with its method. Splitting the argument first lost the block in style 2021.
#[test]
fn conditional_closure_uses_the_callers_line() {
    let source = include_bytes!("fixtures/chain-width/conditional-methods.rs");
    check(
        source,
        include_bytes!("fixtures/chain-width/conditional-methods-2021.rs"),
        Edition::E2021,
        StyleEdition::E2021,
    );
    check(
        source,
        include_bytes!("fixtures/chain-width/conditional-methods-2024.rs"),
        Edition::E2021,
        StyleEdition::E2024,
    );
}

/// A compact conditional needs its full width. Ignoring its branches broke the closure before moving the binding.
#[test]
fn conditional_closure_fits_after_moving_the_binding() {
    check_default_styles!("chain-width/if-tail");
}

/// An async block can contain a short macro. The formatter split the chain after this receiver.
#[test]
fn async_macro_receiver_stays_inline() {
    check_default_styles!("chain-width/async-receiver");
}

/// A split field receiver needs room inside a method argument. Only short callees can retain that method inline.
#[test]
fn nested_record_chain_moves_the_enclosing_method() {
    check_default_styles!("chain-width/forced");
}

/// A negated name can precede a let pattern on the same line. A field access still requires a break.
#[test]
fn let_chains_distinguish_negated_names_from_fields() {
    let source = b"fn f(){if !ready&&let Some(x)=item{work(x);}if self.ready&&let Some(x)=item{work(x);}}";
    let expected = b"fn f() {
    if !ready && let Some(x) = item {
        work(x);
    }
    if self.ready
        && let Some(x) = item
    {
        work(x);
    }
}
";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
    }
}

/// Borrowed arrays can hold multiline records. A cast hid the record and kept the arguments together.
#[test]
fn array_of_records_keeps_arguments_vertical() {
    check_default_styles!("chain-width/wrapped-record");
}

/// A tuple with attributed entries needs a separate argument line. The parent assumed the tuple would fit.
#[test]
fn tuple_attributes_move_outer_arguments() {
    check_default_styles!("chain-width/tuple-args");
}

/// Removing closure braces must leave a stable chain. The first pass counted only the opening brace.
#[test]
fn compact_tuple_closure_counts_its_body() {
    let source = b"fn f(){app.setup().add_systems(first,(one.run_if(|state|{state.ok}),other_component_name));}";
    let expected = b"fn f() {
    app.setup()
        .add_systems(first, (one.run_if(|state| state.ok), other_component_name));
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A line comment forces a vertical generic list. The old layout lost its indentation and split short block comments.
#[test]
fn generic_comments_control_parameter_breaks() {
    check_default_styles!("chain-width/generic-note");
}

/// Keep empty field lists beside the last bound. Empty structs and enums previously used a separate brace line.
#[test]
fn empty_fields_keep_the_final_predicate() {
    check_default_styles!("chain-width/empty-where");
}

/// Empty variants keep their comments before the discriminant. The old layout misaligned multiline comments.
#[test]
fn field_comments_respect_variant_delimiters() {
    check_default_styles!("chain-width/variant-note");
}

/// A long comment counts against the tuple field budget. The attribute used to touch its comment.
#[test]
fn tuple_attributes_reserve_comment_width() {
    check_default_styles!("chain-width/mixed-params");
}

/// Moving a header also indents the body. The formatter rejected short macros and overlooked long method arguments.
#[test]
fn control_header_accounts_for_body_indentation() {
    check_default_styles!("chain-width/control-limits");
}

/// A mutable borrow needs one space before a dereference. Counting multiplication split a match subject.
#[test]
fn dereference_after_a_mutable_borrow() {
    check_default_styles!("chain-width/match-deref");
}

/// Sorting must preserve every comment in nested groups. Moving a name used to drop or duplicate its final comment.
#[test]
fn sorted_paths_own_their_comments() {
    let source = b"use api::{z, a::{x // note\n}, /* one */\n/* two */};";
    let expected = b"use api::{\n    a::{\n        x, // note\n    }, /* one */\n    /* two */\n    z,\n};\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A line comment must end before the closing brace. Both pinned styles put the brace inside the comment.
#[test]
fn an_import_comment_cannot_hide_the_closing_brace() {
    for style in STYLES {
        check(
            b"use library::{a /*a*/, // note\n};",
            b"use library::{\n    a /*a*/, // note\n};\n",
            Edition::E2021,
            style,
        );
    }
}

/// A closure can move when the complete call fits below the binding. The old layout split the call inside the closure.
#[test]
fn closure_calls_fit_below_the_binding() {
    check_default_styles!("chain-width/closure-assign");
}

/// A closure block must enclose a chain that needs several lines. The old layout left the receiver beside the pipes.
#[test]
fn closure_blocks_enclose_long_method_chains() {
    check_default_styles!("chain-width/long-closure");
}

/// A short record fits on the closure line below the binding. The old layout split its fields.
#[test]
fn closure_bindings_include_compact_fields() {
    check_default_styles!("chain-width/record-closure");
}

/// A nested match can follow the arrow. The old layout left a condition beside the arrow.
#[test]
fn match_arms_distinguish_nested_matches_from_conditions() {
    check_default_styles!("chain-width/arm-form");
}

/// A nested match needs a comma before the final arm comment. The old layout omitted it.
#[test]
fn final_match_arm_attaches_the_comma_before_a_comment() {
    check_default_styles!("chain-width/arm-control");
}

/// A split closure keeps stacked attributes aligned. The old layout returned to the indentation of the statement.
#[test]
fn closure_parameter_attributes_align_after_the_pipe() {
    check_default_styles!("chain-width/pipe-attr");
}

/// An indivisible name must fit on a separate line before the group can split. The old layout checked only literals.
#[test]
fn wide_attribute_names_keep_their_group() {
    check_default_styles!("chain-width/wide-attr");
}

/// A nested pattern can split after the inner variant name. The old layout always split the outer pattern first.
#[test]
fn nested_patterns_share_the_arm_suffix() {
    check_default_styles!("chain-width/arm-pattern");
}

/// A binding must fit after a closure loses its braces. The old layout moved the call only on the second pass.
#[test]
fn closure_binding_uses_the_printed_body() {
    check_default_styles!("chain-width/map-witness");
}

/// A wrapper counts each printed try once. The old layout split the closure body inside the outer call.
#[test]
fn wrapper_counts_the_printed_method_once() {
    check_default_styles!("chain-width/cb-binding");
}

/// A closure can return a record directly. The old layout kept a block around both short and wide records.
#[test]
fn closure_records_lose_only_the_outer_braces() {
    check_default_styles!("chain-width/closure-record");
}

/// Both passes must use the printed record header. Removing the closure braces used to split the chain on the next pass.
#[test]
fn measure_a_record_before_splitting_its_enclosing_chain() {
    check_default_styles!("chain-width/nested-closure-record");
}

/// Parameter notes count toward the signature width. The old layout misplaced commas and lost indentation inside `Fn`.
#[test]
fn parameter_comments_follow_their_values() {
    check_default_styles!("chain-width/signature-notes");
}

/// The minus sign belongs to its literal. Long runs of negative alternatives used to exceed the line limit and return an error.
#[test]
fn signed_pattern_alternatives_wrap_before_the_literal() {
    check_default_styles!("chain-width/signed-patterns");
}

/// Short tuple patterns can share a line. The old layout put each variant on its own line.
#[test]
fn pack_short_tuple_struct_alternatives() {
    check_default_styles!("chain-width/mixed-patterns");
}

/// A short operand can share the first line. A long final method call used to split every addition.
#[test]
fn short_operands_stay_beside_their_operator() {
    check_default_styles!("chain-width/binary-size");
}

/// A method chain can force a binary operand onto several lines. The old layout treated arithmetic as flat in calls and bindings.
#[test]
fn split_a_call_around_a_multiline_operand() {
    check_default_styles!("chain-width/operand-chain");
}

/// A nested path can split its type arguments. The old layout moved the entire call to another line.
#[test]
fn nested_path_breaks_before_the_outer_call() {
    check_default_styles!("chain-width/angle-path");
}

/// Short tuples can move with the other types. The old layout broke only the final tuple and left both arguments on one line.
#[test]
fn short_tuple_arguments_split_at_the_outer_list() {
    check_default_styles!("chain-width/typed-arguments");
}

/// An inline variant keeps its closing brace after the last field comment. The old layout broke before that brace.
#[test]
fn inline_variant_ends_beside_its_field_comment() {
    check_default_styles!("chain-width/variant-close");
}

/// A short const argument can borrow a call result. The old layout split the surrounding unsafe block.
#[test]
fn borrowed_const_fits_an_inline_block() {
    check_default_styles!("chain-width/borrowed-const");
}

/// A match operand can span several lines. The old layout kept the entire sum beside the callee.
#[test]
fn match_operand_controls_argument_breaks() {
    check_default_styles!("chain-width/match-operand");
}

/// A nested call can fit after the argument or the method moves. The old layout always split the closure body.
/// A multiline closure can move below the method name. Measuring at column zero moved the entire chain instead.
#[test]
fn closure_calls_use_the_width_after_each_break() {
    check_default_styles!("chain-width/nested-method");
}

/// A closure header includes each field in a record pattern. The old layout kept the entire chain beside the binding.
#[test]
fn record_patterns_count_toward_the_closure_width() {
    check_default_styles!("chain-width/closure-pattern");
}

/// The outer call limits the first argument line. Ignoring it left a long callee inline and split a chain before its closure.
#[test]
fn nested_calls_share_the_outer_argument_width() {
    check_default_styles!("chain-width/nested-call-heads");
}

/// A long pattern can leave too little space for the inner callee. Breaking its arguments left the first line too wide.
#[test]
fn the_arm_pattern_limits_the_first_line_of_a_nested_call() {
    check_default_styles!("chain-width/arm-calls");
}

/// A trailing try can leave no space for arguments. The old layout treated zero space as an unlimited line.
#[test]
fn a_try_can_use_the_last_column_of_a_nested_callee() {
    check_default_styles!("chain-width/path-tries");
}

/// A try keeps the break before a method or an awaited call. The old layout split the inner arguments instead.
#[test]
fn a_try_keeps_the_break_before_a_method_or_await() {
    check_default_styles!("chain-width/method-tries");
}

/// A short receiver can move with its method. Ignoring the closing punctuation put a long argument on the wrong line.
#[test]
fn a_short_receiver_accounts_for_the_return_suffix() {
    check_default_styles!("chain-width/error-context");
}

/// An outer call on a previous line cannot move a tuple pattern. The old layout split a single variant instead.
#[test]
fn a_pattern_inside_a_closure_uses_its_own_line() {
    check_default_styles!("chain-width/closure-pattern-list");
}

/// An async callback keeps its block. The chain omitted the async prefix when it measured the last argument.
#[test]
fn async_callbacks_include_the_block_prefix() {
    check_launch!("chain-width/async-callbacks");
}

/// A wide call or assignment can keep the callback braces. The formatter measured the whole body on one line.
#[test]
fn callback_statements_use_the_first_line_of_the_body() {
    check_launch!("chain-width/callback-statements");
}

/// A callback on a short receiver can move below its caller. The formatter ignored that choice before checking the body.
#[test]
fn short_receivers_keep_their_callback_budget() {
    check_launch!("chain-width/callback-receivers");
}

/// A nested call shares its caller's argument width. The formatter moved the receiver before it tried a closure block.
#[test]
fn nested_calls_compare_a_closure_block_with_a_separate_argument() {
    check_launch!("chain-width/nested-construct");
}

/// Three separate array elements can keep both call headers together. The formatter moved the outer argument first.
#[test]
fn a_vertical_array_can_share_both_call_headers() {
    check_launch!("chain-width/array-receiver-call");
}

/// A record can split a receiver before its method. The outer call lost this break when the receiver had no flat width.
#[test]
fn a_record_can_split_the_receiver_of_a_method() {
    check_launch!("chain-width/record-receivers");
}

/// A method must leave room for its argument. An incomplete width hid a chain break.
/// A short wrapper split the innermost call when the method could move intact.
#[test]
fn a_nested_method_must_fit_on_its_argument_line() {
    check_launch!("chain-width/inner-method-call");
}

/// The preceding closing line affects a final method with several arguments. The formatter gave that method the entire line.
#[test]
fn last_arguments_account_for_the_receiver_closers() {
    check_launch!("chain-width/closing-row");
}

/// A fallible callback can move with its receiver or break before the dot. The formatter miscounted the closing punctuation.
#[test]
fn a_fallible_callback_can_break_before_the_method() {
    check_launch!("chain-width/fallible-callbacks");
}

/// A statement inside a callback already has extra indentation. Its width at the outer block prevented the condition from moving.
#[test]
fn nested_statements_do_not_set_the_outer_condition_width() {
    check_launch!("chain-width/nested-condition");
}

/// A pattern can break before its value. Moving the entire condition added indentation and split the nested call.
#[test]
fn a_pattern_break_can_keep_the_condition_beside_the_binding() {
    check_launch!("chain-width/condition-guard");
}

/// Opaque parameters use the selected style for subsequent bounds. The formatter kept the bounds together past the line limit.
#[test]
fn opaque_parameters_follow_the_style_for_bounds() {
    check_launch!("chain-width/parameter-bounds", by_style);
}

/// A callable trait shares its width with the result type. The formatter split the inputs too early or kept the arrow too late.
#[test]
fn callable_inputs_and_results_share_the_bound_width() {
    check_launch!("chain-width/callback-result");
}

/// A tuple can share the opening angle bracket as the sole argument. The formatter overlooked lifetimes and enclosing type constructors.
#[test]
fn type_arguments_account_for_nested_tuples_and_lifetimes() {
    check_launch!("chain-width/tuple-arguments");
}

/// A line comment forces a vertical tuple. The formatter missed that break and kept a leading block comment after the preceding element.
#[test]
fn tuple_type_comments_stay_with_their_elements() {
    check_launch!("chain-width/tuple-notes");
}

/// A long path can exceed the margin after the operator breaks. Rustfmt returns the statement unchanged.
/// The formatter breaks the condition, because that layout has fewer columns past the limit.
#[test]
fn an_indivisible_condition_path_formats_its_statement() {
    check_launch!("chain-width/condition-path");
}

/// A method can move below the binding when its closure needs a block. The formatter measured only the opening parenthesis.
#[test]
fn a_callback_reserves_its_first_line_before_the_binding_breaks() {
    check_launch!("chain-width/binding-callback");
}

/// A receiver that already splits its argument can stay beside the binding. The formatter counted the entire argument twice.
#[test]
fn a_vertical_receiver_keeps_its_binding() {
    check_launch!("chain-width/vertical-binding");
}

/// An array can share the opening line in a single argument call. The formatter moved even short bindings below the equals sign.
#[test]
fn an_array_reserves_only_its_opening_bracket_in_a_single_argument_call() {
    check_launch!("chain-width/array-binding");
}

/// The last block needs space for its brace and the closing parenthesis. The formatter broke the list before the block.
#[test]
fn the_last_argument_reserves_the_block_delimiter() {
    check_launch!("chain-width/block-binding");
}

/// An async callback below a binding must leave space for the closing parenthesis and the semicolon.
/// The formatter moved the call when only the semicolon fit.
#[test]
fn an_async_callback_below_a_binding_reserves_the_call_delimiter() {
    let source = br"fn handle() {
    {
        let mut requests = fake_server.set_request_handler::<LspExpandAbbreviation, _, _>(
            |params, _| async move {
                check(params);
                Ok(Some(value))
            },
        );
        let mut requests =
            mock_server.set_request_handler::<LspExpandAbbreviation, _, _>(|event, _| async move {
                check(event);
                Ok(Some(value))
            });
    }
}
";
    check_launch_pairs(source, source);
}

/// The callback header includes the async block prefix. The formatter left its opening brace beyond the margin.
#[test]
fn an_async_callback_reserves_both_keywords() {
    check_launch!("chain-width/binding-async");
}

/// A borrowed callback shares its first line with preceding arguments. The formatter missed the borrow and the closure parameters.
#[test]
fn a_borrowed_callback_counts_its_prefix_and_parameters() {
    check_launch!("chain-width/borrowed-callback");
}

/// A borrowed chain can split at the dot inside the argument list. The formatter split the conversion inside the method instead.
#[test]
fn a_borrowed_method_can_move_its_receiver() {
    check_launch!("chain-width/method-borrow");
}

/// A borrow stays with the receiver. Pinned rustfmt measures the last method from its dot.
/// The formatter split the outer chain or the inner call when it could move the borrowed argument.
#[test]
fn a_borrowed_chain_can_move_below_the_last_method() {
    let target = br#"fn configure() {
    {
        fixture.factory.initialize_connectors_for_partition(
            &registry.partition(first).expect("first partition exists"),
        );
        fixture.factory.initialize_connectors_for_partition(
            &registry.partition(second).expect("second partition exists"),
        );
        fixture
            .factory
            .initialize_connectors_for_partition(&registry.partition(first).expect("one"));
        let returns = self
            .parse_data_value_list(&sig.returns.iter().map(|a| a.value_type).collect::<Vec<_>>())?;
    }
    provider.configure(
        &ProviderConfig::no_configuration().with_behavior_version(Some(BehaviorVersion::latest())),
    );
    provider.configure(
        &ProviderConfig::no_configuration()
            .with_behavior_version(Some(BehaviorVersion::v2026_01_12())),
    );
    provider.configure(&ProviderConfig::no_configuration().with_behavior_version(version));
}
"#;
    check_launch_pairs(target, target);
}

/// A copied macro group has a measurable width. Rejecting its width moved only the await or the last argument.
#[test]
fn a_short_opaque_group_moves_with_the_enclosing_call() {
    check_launch!("chain-width/opaque-binding");
}

/// A named argument can break around the equals sign. A trailing comma made the formatter copy the broken line.
#[test]
fn named_macro_arguments_keep_their_original_comma() {
    check_launch!("chain-width/macro-labels");
}

/// A path can start a method chain in a macro. The formatter rejected path separators and skipped the style decision.
#[test]
fn a_qualified_macro_receiver_follows_the_style_edition() {
    check_launch!("chain-width/macro-receiver", by_style);
}

/// An index ends the preceding chain. The formatter separated the indexed field from its receiver.
#[test]
fn an_index_starts_a_new_macro_receiver() {
    check_launch!("chain-width/macro-index", by_style);
}

/// A callback can split its bounds while its return type stays flat. The formatter applied the outer split to the inner bound.
#[test]
fn a_callback_and_its_return_type_measure_separate_bounds() {
    check_launch!("chain-width/nested-bounds", by_style);
}

/// A comment can interrupt the receiver measurement. The formatter then skipped the tuple in the next method.
#[test]
fn tuple_arguments_keep_their_width_after_a_chain_comment() {
    check_launch!("chain-width/comment-tuple");
}

/// A short conditional can fit on one line. The formatter did not count its flat width when moving the enclosing function.
#[test]
fn a_short_conditional_argument_can_move_with_its_function() {
    check_launch!("chain-width/conditional-binding");
}

/// Only the last method can share a line with a multiline argument. The formatter ignored the earlier macro when its width was unknown.
#[test]
fn a_multiline_macro_prevents_an_inline_intermediate_method() {
    check_launch!("chain-width/intermediate-macro");
}

/// A callback can keep a short chain on one line. The formatter broke the final method inside the callback.
#[test]
fn a_flat_callback_chain_can_move_with_its_receiver() {
    check_launch!("chain-width/callback-chain");
}

/// A flat tuple fits beside the callback parameters. The formatter left the receiver on the wrapper line and split the callback.
#[test]
fn a_tuple_callback_can_move_below_a_wrapper() {
    check_launch!("chain-width/callback-tuple");
}

/// A multiline argument must fit its first row within 60 columns. The formatter ignored the block after the listener call.
#[test]
fn a_method_counts_the_opening_brace_of_a_nested_block() {
    check_launch!("chain-width/wrapper-block");
}

/// A record can extend the first row of a method call. The formatter let that row exceed the wrapper limit.
#[test]
fn a_short_wrapper_checks_the_first_row_of_a_record() {
    check_launch!("chain-width/wrapper-record");
}

/// A long predicate requires a closure block. The formatter skipped the enclosing list limit for a short caller.
#[test]
fn a_predicate_callback_reserves_its_opening_brace() {
    check_launch!("chain-width/wrapper-predicate");
}

/// A callback can keep its braces on a separate method line. The formatter split both arguments at the original column.
#[test]
fn a_method_can_keep_the_callback_block_below_the_caller() {
    check_launch!("chain-width/method-callback-list");
}

/// The last method can move its argument to a separate line. The formatter split every preceding method on the receiver.
#[test]
fn a_nested_method_can_move_below_the_last_opening() {
    check_launch!("chain-width/method-opening");
}

/// The last method must fit on a continuation inside the outer call.
/// The formatter moved the receiver even when a trailing try made the method too wide.
#[test]
fn a_nested_method_uses_the_outer_limit_on_its_continuation() {
    let source = br#"fn cast() {
    Ok(Arc::new(array.with_precision_and_scale(output_precision, output_scale)?));
    Ok(Arc::new(array.with_precision_and_scale(output_precision, output_scale)));
    Ok(Arc::new(array.with_precision_and_scale(precision, scale)?));
    Ok(Arc::new(array.with_precision_and_scale(requested_decimal_precision_scale)?));
    Arc::new(array.with_precision_and_scale(output_precision, output_scale)?);
    Box::new(OptionsWithDefaults(self.0.with_options(&source.preferences(color_theme, &values[..self.0.visible_rows()]))));
    Box::new(OptionsWithDefaults(self.0.with_options(&source.preferences(theme, subset))));
}
"#;
    let target = br#"fn cast() {
    Ok(Arc::new(array.with_precision_and_scale(
        output_precision,
        output_scale,
    )?));
    Ok(Arc::new(
        array.with_precision_and_scale(output_precision, output_scale),
    ));
    Ok(Arc::new(array.with_precision_and_scale(precision, scale)?));
    Ok(Arc::new(array.with_precision_and_scale(
        requested_decimal_precision_scale,
    )?));
    Arc::new(array.with_precision_and_scale(output_precision, output_scale)?);
    Box::new(OptionsWithDefaults(self.0.with_options(
        &source.preferences(color_theme, &values[..self.0.visible_rows()]),
    )));
    Box::new(OptionsWithDefaults(
        self.0.with_options(&source.preferences(theme, subset)),
    ));
}
"#;
    check_launch_pairs(source, target);
}

/// A record inside a method needs room for the inner method name. The formatter split the outer chain first.
#[test]
fn a_nested_record_can_force_a_break_after_the_method_name() {
    check_launch!("chain-width/method-record");
}

/// An empty loop can stay inside a short async block. The formatter expanded the block even when the loop fit.
#[test]
fn an_empty_loop_can_share_an_async_block_line() {
    check_launch!("chain-width/empty-loop");
}

/// A typed callback keeps its braces on a short line. The formatter counted only the opening parenthesis.
#[test]
fn a_typed_callback_counts_its_return_type_and_body() {
    check_launch!("chain-width/result-callback");
}

/// The chain limit includes both keywords and the opening brace. The formatter omitted the async block from that calculation.
#[test]
fn a_chain_counts_the_async_callback_header() {
    check_launch!("chain-width/chain-async");
}

/// A method can share the first row of a conditional argument. The formatter ignored the condition when checking the chain width.
#[test]
fn the_first_row_of_a_condition_belongs_to_the_method() {
    check_launch!("chain-width/control-opening");
}

/// A cast must fit after the last method at the original expression width. The formatter used the full page width.
#[test]
fn a_cast_uses_the_starting_column_of_a_split_chain() {
    check_launch!("chain-width/cast-after-chain");
}

/// The prefix uses one column on the receiver line. The formatter lost the cast boundary after the final method.
#[test]
fn a_cast_budget_starts_before_a_dereference() {
    check_launch!("chain-width/cast-after-prefix");
}

/// A method can move its trailing callback to a new line. The formatter split the preceding chain instead.
#[test]
fn a_multiline_call_inside_a_callback_can_split_the_argument_list() {
    check_launch!("chain-width/callback-argument");
}

/// The argument can stay under the method when only the method name exceeds the margin. The formatter always moved the receiver.
#[test]
fn the_last_inner_method_must_fit_its_continuation() {
    check_launch!("chain-width/nested-continuation");
}

/// The receiver of a nested method can use several argument lines. The formatter split the outer chain before checking the receiver.
#[test]
fn a_multiline_function_can_start_a_nested_receiver() {
    check_launch!("chain-width/receiver-list");
}

/// An inline block uses space inside its call. The formatter omitted the call from the chain width.
#[test]
fn a_flat_call_in_a_callback_includes_its_block_argument() {
    check_launch!("chain-width/callback-block");
}

/// A method with a long callback body can retain its opening brace. The formatter ignored the callback header inside a wrapper.
#[test]
fn a_wrapper_measures_a_closure_after_nested_method_names() {
    check_launch!("chain-width/wrapper-closure");
}

/// A wrapped callback can break the argument list. The formatter split the receiver before it checked the inner closure.
#[test]
fn a_wrapped_callback_keeps_its_method_beside_the_receiver() {
    check_launch!("chain-width/boxed-callback");
}

/// A record with one field can need separate lines. The formatter required a second field before it kept the method beside its receiver.
#[test]
fn a_single_field_can_force_a_record_onto_separate_lines() {
    check_launch!("chain-width/single-field-chain");
}

/// A wrapper must count both function names when the inner arguments break. The formatter stopped at the first opening.
#[test]
fn nested_functions_include_the_last_opening_that_fits() {
    check_launch!("chain-width/nested-headers");
}

/// A borrow shares the first line with its operand. The formatter missed a break inside the borrowed call.
#[test]
fn a_borrow_keeps_the_nested_call_budget() {
    check_launch!("chain-width/borrowed-callee");
}

/// The final method can fit below a wide receiver. The formatter counted the receiver against the method budget twice.
#[test]
fn a_grouped_receiver_leaves_the_method_a_full_line() {
    check_launch!("chain-width/wide-receiver");
}

/// A callback header and its body have separate limits. The formatter split the chain when the body also needed a break.
#[test]
fn a_callback_body_can_force_the_list_to_break() {
    check_launch!("chain-width/callback-budget");
}

/// A short method can keep an inner receiver before four links. The formatter measured the inner chain from column zero.
#[test]
fn a_short_method_keeps_the_inner_receiver() {
    check_launch!("chain-width/short-color-call");
}

/// The returned function has its own arguments. The formatter kept the previous indentation and changed callback layout on the second pass.
#[test]
fn a_call_on_a_method_result_resets_indentation() {
    check_launch!("chain-width/result-invocation");
}

/// A returned function has its own argument list. At column 101 its tuple can split in place.
/// The formatter split the method chain even when the call fit exactly.
#[test]
fn a_returned_function_can_split_its_tuple_argument() {
    let source = br#"fn insert() {
    connection.exec_bound("INSERT INTO stored_user_text(text, idx) VALUES (?, ?)")?((row_text, 2))?;
    connection.with_savepoint("first", || {
        connection.exec_bound("INSERT INTO message_text(text, idx) VALUES (?, ?)")?((save_text, 2))?;
    });
    connection.exec_bound("INSERT INTO stored_user_text(text, idx) VALUES (?, ?)")?((information,))?;
    connection.exec_bound("INSERT INTO stored_user_text(text, idx) VALUES (?, ?)")?(prepared_input)?;
}
"#;
    let target = br#"fn insert() {
    connection.exec_bound("INSERT INTO stored_user_text(text, idx) VALUES (?, ?)")?((row_text, 2))?;
    connection.with_savepoint("first", || {
        connection.exec_bound("INSERT INTO message_text(text, idx) VALUES (?, ?)")?((
            save_text, 2,
        ))?;
    });
    connection.exec_bound("INSERT INTO stored_user_text(text, idx) VALUES (?, ?)")?(
        (information,),
    )?;
    connection.exec_bound("INSERT INTO stored_user_text(text, idx) VALUES (?, ?)")?(
        prepared_input,
    )?;
}
"#;
    check_launch_pairs(source, target);
}

/// A literal must fit after the return keyword. Rustfmt returns the statement unchanged.
/// The formatter moves the method below the literal, because that layout has fewer columns past the limit.
#[test]
fn an_overlong_literal_moves_its_method() {
    check_launch!("chain-width/indivisible-string");
}

/// A literal inside a macro must fit on its own row. Rustfmt returns the statement unchanged at 137 columns.
/// The method and the literal move in both styles. The layout has fewer columns past the limit.
#[test]
fn an_opaque_macro_moves_its_method_to_reduce_overflow() {
    check_launch!("chain-width/opaque-receiver");
}

/// Only the first link can use a short receiver. The formatter kept the next link beside a closing quote.
#[test]
fn a_short_closing_row_does_not_reset_the_chain() {
    check_launch!("chain-width/closing-literal");
}

/// A tuple can fit after a method moves below its receiver. The formatter counted both tuple delimiters against the element limit.
#[test]
fn a_tuple_counts_only_its_elements_against_the_list_limit() {
    check_launch!("chain-width/tuple-method");
}

/// A function name can exceed the argument width. The formatter moved the argument when the whole method fit on the next line.
#[test]
fn a_long_function_path_can_move_with_its_method() {
    check_launch!("chain-width/long-function-path");
}

/// A method can put three arguments on separate lines. The formatter considered only free functions for this layout.
#[test]
fn a_nested_method_can_share_its_opening_with_the_receiver() {
    check_launch!("chain-width/tall-inner-method");
}

/// An unsafe block can keep a closure on one row when the body fits.
/// The formatter split even a short callback and kept the method beside the receiver.
#[test]
fn a_block_can_hold_a_short_callback_on_one_row() {
    let source = br"fn project() {
    let section = handle
        .project_current_window(unsafe { |handle| current_window_section(handle.as_ptr()) })?;
    let section =
        handle.project_current_window(unsafe { |handle| get_section(handle.as_ptr()) })?;
    let section = handle.project_current_window(unsafe { |handle| get_section(handle) })?;
}
fn control() {
    let buffer = this
        .update(cx, {
            |this, cx| this.wait_for_remote_buffer(buffer_id, cx)
        })?
        .await?;
    let section = handle.project_current_window(unsafe {
        |handle| {
            let ptr = handle.as_ptr();
            get_section(ptr)
        }
    })?;
}
";
    check_launch_pairs(source, source);
}

/// A callback can retain an inline unsafe block on the next line. The formatter ignored the block when it measured the method.
#[test]
fn an_unsafe_callback_can_fit_after_a_method_break() {
    check_launch!("chain-width/unsafe-tail");
}

/// A binding can keep a nested callback header on its line. The formatter moved the entire call when the body needed braces.
#[test]
fn a_callback_header_can_stay_beside_its_outer_call() {
    check_launch!("chain-width/binding-nested-callback");
}

/// A long left operand can fit below a binding. The formatter split its arguments before it tried that position.
#[test]
fn a_split_operator_can_leave_its_left_call_below_the_binding() {
    check_launch!("chain-width/binding-math");
}

/// A repeated operator can end a line before the next operation. The formatter split the repeated terms first.
#[test]
fn a_change_of_operator_can_keep_repeated_terms_together() {
    check_launch!("chain-width/binding-terms");
}

/// The width of a call includes its inline block. The formatter split the block when the whole call fit below the binding.
#[test]
fn a_small_block_can_fit_below_its_binding() {
    check_launch!("chain-width/binding-blocks");
}

/// A method reserves space for the inner opening and the try. The formatter checked only the outer opening.
#[test]
fn a_nested_call_must_fit_both_openings_and_the_try() {
    check_launch!("chain-width/nested-delimiters");
}

/// An awaited call can keep the callback header beside its binding. The formatter moved the receiver when only the body needed more lines.
#[test]
fn an_awaited_call_must_fit_through_its_callback() {
    check_launch!("chain-width/binding-future");
}

/// An awaited argument can fit intact on a new line. The formatter split the inner call first.
#[test]
fn an_awaited_argument_can_fit_on_the_next_line() {
    check_launch!("chain-width/argument-await");
}

/// An array of calls must fit its first row. The formatter split the first element before it measured the whole array.
#[test]
fn a_nested_array_can_break_before_its_first_call() {
    check_launch!("chain-width/argument-array");
}

/// Pinned rustfmt splits a wide array before it lays out the types in qualified paths.
/// The formatter split the function parameters first and left the other elements past the line limit.
#[test]
fn an_array_measures_qualified_paths_before_their_type_lists() {
    let target = br#"fn formats() {
    let numeric = [<i32>::ENCODING, <Option<fn(u32, u32) -> u32>>::ENCODING];
    let types = [
        <CFIndex>::ENCODING,
        <*mut c_void>::ENCODING,
        <Option<unsafe extern "C-unwind" fn(*mut c_void) -> *mut c_void>>::ENCODING,
        <Option<unsafe extern "C-unwind" fn(*mut c_void)>>::ENCODING,
    ];
}
"#;
    check_launch_pairs(target, target);
}

/// A borrow counts toward the argument limit. The formatter moved the binding even when the inner call still had to split.
#[test]
fn a_borrowed_argument_keeps_its_inner_call_budget() {
    check_launch!("chain-width/argument-borrow");
}

/// The callback header can fit when the body needs braces. The formatter kept the header on a line that was already full.
#[test]
fn a_short_callback_body_can_break_after_its_header() {
    check_launch!("chain-width/argument-body");
}

/// The final method gets its own line budget. The formatter kept a nested range beside the outer call.
#[test]
fn a_range_in_a_callback_uses_the_last_method_width() {
    check_launch!("chain-width/argument-range");
}

/// A receiver must leave space for the statement terminator. The formatter used the last column for the closing parenthesis.
#[test]
fn the_receiver_reserves_the_final_semicolon() {
    check_launch!("chain-width/argument-semicolon");
}

/// Use display columns for argument lists and packed literal rows. The formatter charged one column for each UTF-8 byte.
#[test]
fn argument_rows_count_display_columns() {
    check_launch!("chain-width/argument-cells");
}

/// A try before a second call belongs to the receiver. The formatter split the first method away from that receiver.
#[test]
fn a_call_on_a_method_result_starts_a_new_chain() {
    check_launch!("chain-width/returned-try");
}

/// A match can share its opening with earlier arguments. The formatter split the chain when moving the binding saved more lines.
#[test]
fn a_match_callback_can_change_the_binding_position() {
    check_launch!("chain-width/argument-match");
}

/// A labelled break needs a space before its value. The formatter treated the label as a callee.
#[test]
fn a_label_is_separate_from_a_tuple_value() {
    check_launch!("chain-width/argument-label");
}

/// A final comment counts toward the call width. The formatter kept a long note on the opening line.
#[test]
fn a_final_comment_shares_the_last_packed_row() {
    check_launch!("chain-width/packed-note");
}

/// A slice must keep the literal intact. The formatter removed a required line break before the borrow.
#[test]
fn a_slice_keeps_the_literal_first_line() {
    check_launch!("chain-width/indexed-literal");
}

/// A binding must fit the first row of a macro argument. The formatter counted only the enclosing call.
#[test]
fn a_binding_reserves_the_first_row_of_a_bracket_macro() {
    check_launch!("chain-width/macro-opening");
}

/// A cast can contain a multiline record. The formatter missed that record and conditional branches inside a nested call.
#[test]
fn outer_calls_measure_casts_and_conditionals() {
    check_launch!("chain-width/nested-values");
}

/// A tuple counts the complete cast type. The formatter broke the type at a trait bound after a generic argument.
#[test]
fn a_cast_counts_toward_the_tuple_width() {
    check_launch!("chain-width/tuple-cast");
}

/// A tuple must fit the closing parenthesis of its wrapper. The formatter split the last call inside the tuple.
#[test]
fn a_tuple_reserves_the_enclosing_parenthesis() {
    check_launch!("chain-width/tuple-room");
}

/// The first row must fit the method and nested function names. The formatter split the deepest list too late.
#[test]
fn a_method_and_its_nested_callee_share_the_first_row() {
    check_launch!("chain-width/method-first-row");
}

/// A line comment forces an array onto multiple rows. The formatter left the preceding arguments on the opening line.
#[test]
fn an_array_comment_breaks_the_enclosing_list() {
    check_launch!("chain-width/array-row");
}

/// A chain can split before a method with a conditional argument. The formatter left the array beside the outer caller.
#[test]
fn a_chain_in_an_array_can_move_the_outer_argument() {
    check_launch!("chain-width/array-links");
}

/// Pinned rustfmt moves one link with its receiver. Two links can break after the receiver.
/// The formatter moved the entire chain and added a comma to the sole array element.
#[test]
fn a_sole_array_element_can_move_its_chain_without_a_comma() {
    let target = br#"fn configure() {
    let state = runtime_state(Allowlist::from_patterns([
        HostPattern::parse("github.com").unwrap()
    ]));
    let state = runtime_state(Allowlist::from_patterns([
        DEVELOPMENT_HOST_PATTERN_FOR_LOCAL_TESTING,
    ]));
    let state = runtime_state(Allowlist::from_patterns([
        host.primary_pattern(),
        host.secondary_pattern(),
    ]));
    let state = runtime_state(Allowlist::from_patterns([HostPattern::parse("github.com")
        .unwrap()
        .value()]));
    client.exists(elasticsearch::indices::IndicesExistsParts::Index(&[&self
        .config
        .index]));
}
"#;
    check_launch_pairs(target, target);
}

/// A vertical call ends the row with a comma. The formatter also counted the closing parenthesis and split a short conditional.
#[test]
fn a_short_conditional_counts_only_closers_on_its_row() {
    check_launch!("chain-width/conditional-closers");
}

/// A wrapper needs space for its name and closing parenthesis. The formatter measured only the enclosing method.
#[test]
fn a_chain_reserves_space_for_the_wrapper_of_a_multiline_call() {
    check_launch!("chain-width/chain-wrapper");
}

/// A short conditional uses the space after the opening parenthesis. The formatter ignored this space when it split the binding.
#[test]
fn a_conditional_callback_checks_the_tail_before_the_header() {
    check_launch!("chain-width/conditional-map", by_style);
}

/// An array must reserve space for a range or a tuple before formatting its contents. The formatter split the inner expression first.
#[test]
fn one_array_element_can_require_a_vertical_row() {
    check_launch!("chain-width/array-element");
}

/// A tuple alone in an array shares the width of the enclosing call.
/// The formatter broke the array when the inner call grew from 60 to 61 columns.
/// Pinned rustfmt breaks the tuple instead. A separate array argument has the full row.
#[test]
fn a_sole_tuple_in_an_array_uses_the_call_width() {
    let source = br#"fn configure() {
    config.with_env(Env::from_slice(&[(env::ACCOUNT_ID_ENDPOINT_MODE, "local")]));
    config.with_env(Env::from_slice(&[(env::ACCOUNT_ID_ENDPOINT_MODE, "remote")]));
    config.with_env(Env::from_slice(&[("first", "production"), ("second", "development")]));
    reply(StatusCode::ACCEPTED, [(DURABILITY_HEADER, HeaderValue::from_static(DURABILITY_NONE))]);
}
"#;
    let target = br#"fn configure() {
    config.with_env(Env::from_slice(&[(env::ACCOUNT_ID_ENDPOINT_MODE, "local")]));
    config.with_env(Env::from_slice(&[(
        env::ACCOUNT_ID_ENDPOINT_MODE,
        "remote",
    )]));
    config.with_env(Env::from_slice(&[
        ("first", "production"),
        ("second", "development"),
    ]));
    reply(
        StatusCode::ACCEPTED,
        [(DURABILITY_HEADER, HeaderValue::from_static(DURABILITY_NONE))],
    );
}
"#;
    check_launch_pairs(source, target);
}

/// A callback can put an empty call at the margin. The formatter kept the closing parenthesis beyond column 100.
#[test]
fn an_empty_call_must_fit_its_closing_parenthesis() {
    check_launch!("chain-width/argument-empty");
}

/// A nested callback has space up to the end of the new block. The formatter counted outer delimiters and removed the extra braces on a second pass.
#[test]
fn a_new_callback_block_owns_its_closing_line() {
    check_launch!("chain-width/nested-callback-suffix");
}

/// A generic path reserves space for a try after the call. The formatter split the arguments but kept the type list too wide.
#[test]
fn a_generic_callee_reserves_the_try_after_its_arguments() {
    check_launch!("chain-width/generic-call-try");
}

/// A receiver must leave space for the argument comma. The formatter split the outer call when the last macro argument reached the margin.
#[test]
fn a_macro_in_a_receiver_accounts_for_the_argument_comma() {
    check_launch!("chain-width/receiver-macro");
}

/// A block comment stays against its parenthesis. A line comment moves both parentheses and keeps the inner block aligned.
#[test]
fn comments_inside_grouping_parentheses() {
    let source = b"fn f(){let x=(/* value */ { #![allow(unused)] x } /* end */);let y=(/* value */ (a+b) // end
);}";
    let expected = b"fn f() {
    let x = (/* value */{
        #![allow(unused)]
        x
    }/* end */);
    let y = (
        /* value */
        (a + b)
        // end
    );
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// An outer doc comment belongs to one macro argument. Packing the values together can hide that boundary.
/// The macro can read the trailing spaces in its documentation.
#[test]
fn macro_docs_keep_their_spelling_and_argument() {
    let source = b"fn f(){m!(/// doc  \n A,    B,);m!(// note  \n A,    B,);}";
    let expected =
        b"fn f() {\n    m!(\n        /// doc  \n        A,\n        B,\n    );\n    m!(\n        // note\n        A, B,\n    );\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// A wide tuple can split inside a method's type arguments.
/// The last type hid an earlier tuple and moved the break outside its parentheses.
#[test]
fn a_method_can_split_the_first_tuple_in_its_type_arguments() {
    check_launch!("chain-width/method-types");
}

/// Grouped conditions must count their closing parentheses. A call on a previous row hid those columns.
#[test]
fn callback_conditions_reserve_their_closing_parentheses() {
    check_launch!("chain-width/guard-rows");
}

/// A literal that cannot fit in a method of an assertion takes its own row. The writer checked only direct macro arguments.
#[test]
fn a_wide_literal_inside_a_method_takes_its_own_row() {
    check_launch!("chain-width/long-assert");
}

/// A method can keep its argument rows when a chain moves inside an assertion.
/// An intermediate call blocked the 2021 layout. An extra indent moved the next dot in 2024.
#[test]
fn assertion_links_follow_the_method_closing_row() {
    check_launch!("chain-width/linked-assert", by_style);
}

/// A short field can keep the next method on the receiver row.
/// The old width missed that saving and moved a callback even when its header fit.
#[test]
fn assignment_accounts_for_links_that_share_a_row() {
    check_launch!("chain-width/receiver-ties", by_style);
}

/// A record header needs a new row when the method cannot open beside the binding.
/// Moving the whole call separated a receiver that still fit.
#[test]
fn a_method_break_can_make_room_for_a_record() {
    check_launch!("chain-width/record-limit");
}

/// A field index can share a row with a second operand. Treating it as a call forced an extra break.
#[test]
fn field_indexes_can_share_a_format_argument_row() {
    check_launch!("chain-width/index-fields");
}

/// A split tuple result needs a separate line for `where`. The writer mistook it for a parameter list.
#[test]
fn a_tuple_result_ends_before_the_where_clause() {
    check_launch!("chain-width/return-where");
}

/// A macro keeps its trailing comma. Counting it before the literal chose its row caused an early break.
#[test]
fn a_macro_restores_the_final_comma_after_measuring_its_literal() {
    check_launch!("chain-width/macro-comma");
}

/// A single macro can fit in an async block. Its opaque argument caused the writer to expand both braces.
#[test]
fn an_async_macro_operand_keeps_its_token_width() {
    check_launch!("chain-width/await-block");
}

/// A call after split type arguments needs the original column and the last path row.
/// Using only the last row left the argument beside the callee.
#[test]
fn a_multiline_path_reserves_its_original_column() {
    check_launch!("chain-width/path-call");
}

/// An array in a comparison uses the operand indentation and the selected style.
/// The writer kept the input rows or let a separator use the last column.
#[test]
fn comparison_arrays_use_the_style_and_the_operand_indent() {
    check_launch!("chain-width/nested-lists", by_style);
}

/// A callback block permits a field to split its method chain.
/// Dropping the block forced the enclosing call onto separate lines.
#[test]
fn a_record_field_can_split_its_chain_inside_a_callback_block() {
    check_launch!("chain-width/callback-fields");
}

/// Record fields can move before the callback or the whole list moves.
/// Measuring the complete record rejected a header that fit at the argument limit.
#[test]
fn the_last_callback_uses_the_remaining_argument_width() {
    check_launch!("chain-width/callback-rows");
}

/// Only the opening row of a multiline vector shares its binding.
/// Ignoring that row let a record start past the line limit.
#[test]
fn a_vector_record_can_move_below_the_binding() {
    check_launch!("chain-width/vector-head");
}

/// A guard needs a new line after split alternatives or before a long condition.
/// The last pattern line hid earlier breaks. A let chain also needs room for its operator.
#[test]
fn a_multiline_guard_can_move_below_the_pattern() {
    check_launch!("chain-width/guards");
}

/// A match can move its opening brace below the subject.
/// Counting the brace with the subject split calls that fit below their binding.
#[test]
fn a_match_subject_can_recover_the_line_below_its_binding() {
    check_launch!("chain-width/match-bindings");
}

/// An empty inner list keeps its delimiters. Ignoring the closing parenthesis put the list one column over budget.
#[test]
fn a_unit_result_can_break_the_callback_list() {
    check_launch!("chain-width/unit-results");
    // An explicit result type requires braces. The callback can split inside them.
    check_launch!("chain-width/typed-result");
}

/// A grouped receiver ends on its own row. Counting only one delimiter split the outer call too soon.
#[test]
fn a_grouped_receiver_can_move_the_inner_callback() {
    check_launch!("chain-width/receiver-rows");
}

/// The formatter restored the last comma of an attributed item. That also discarded unrelated assertion breaks.
#[test]
fn assertions_can_wrap_inside_an_attributed_function() {
    let source = include_bytes!("fixtures/chain-width/assertion-rows.rs");
    for edition in EDITIONS {
        check(
            source,
            include_bytes!("fixtures/chain-width/assertion-rows-2021.rs"),
            edition,
            StyleEdition::E2021,
        );
        check(
            source,
            include_bytes!("fixtures/chain-width/assertion-rows-2024.rs"),
            edition,
            StyleEdition::E2024,
        );
    }
    formatter_check::input(source);
}

/// The last callback can split inside its call. The formatter kept the old indentation or joined a guarded pattern.
/// Style 2021 measures the method before the semicolon. Recounting it changed the second pass.
#[test]
fn assertions_measure_the_last_method_at_its_printed_column() {
    check_launch!("chain-width/assertion-tails", by_style);
}

/// A callback can break after its receiver. Treating its method as opaque kept the original assertion indentation.
#[test]
fn a_method_in_an_assertion_can_end_with_a_callback_chain() {
    let source = include_bytes!("fixtures/chain-width/assertion-links.rs");
    for edition in EDITIONS {
        check(
            source,
            include_bytes!("fixtures/chain-width/assertion-links-2021.rs"),
            edition,
            StyleEdition::E2021,
        );
        check(
            source,
            include_bytes!("fixtures/chain-width/assertion-links-2024.rs"),
            edition,
            StyleEdition::E2024,
        );
    }
    formatter_check::input(source);
}

/// A gap inside a qualified path is layout, also in the input of a local macro. Only a string shows it, and Rust
/// documents that spacing as unstable.
#[test]
fn a_qualified_path_loses_its_gaps_in_a_macro() {
    let source = br#"macro_rules! assert {
    ($($part:tt)*) => {
        stringify!($($part)*)
    };
}
fn main() {
    let spaced = assert!(4 == < Thing as lib::Type >::SIZE);
    let compact = assert!(4 == <Thing as lib::Type>::SIZE);
}
"#;
    let target = br#"macro_rules! assert {
    ($($part:tt)*) => {
        stringify!($($part)*)
    };
}
fn main() {
    let spaced = assert!(4 == <Thing as lib::Type>::SIZE);
    let compact = assert!(4 == <Thing as lib::Type>::SIZE);
}
"#;
    check_launch_pairs(source, target);
}

/// The previous method can end with several delimiters. Counting only one moved the entire listener instead of its callback.
#[test]
fn consecutive_listeners_reserve_the_full_closing_row() {
    check_launch!("chain-width/listener-rows");
}

/// The outer call needs the full inner callback header.
/// Omitting the second chain kept the receiver on the wrong line.
#[test]
fn a_chained_callback_measures_the_inner_method() {
    check_launch!("chain-width/paired-callbacks");
}

/// A short chain can reach the right margin.
/// Moving its last method wasted a line when the borrow still needed another line.
#[test]
fn a_short_method_can_break_before_a_borrow() {
    check_launch!("chain-width/borrowed-method");
}

/// An inline callback must fit below the method. Counting that indentation twice restored a binding that could wrap.
/// A method name that cannot fit keeps its empty call, and `.await` moves below it.
#[test]
fn an_async_method_uses_the_callback_column() {
    check_launch!("chain-width/async-methods");
}

/// The chain needs space for its semicolon. Omitting that column kept an empty call together at the margin.
/// A name that cannot fit splits its empty call, because that layout has fewer columns past the limit.
#[test]
fn await_reserves_the_statement_terminator() {
    check_launch!("chain-width/await-margin");
}

/// A method name needs room for the opening parenthesis. Rustfmt returns the statement unchanged at 110 columns.
/// The name is past the limit in each place, so two rows for its empty call gain nothing. Only `.await` moves.
#[test]
fn a_method_name_past_the_limit_keeps_its_empty_call() {
    check_launch!("chain-width/await-limit");
}

/// Only the closure header must fit when the body moves.
/// Measuring the whole receiver lost the width of the final arguments.
#[test]
fn a_callback_reserves_the_opening_brace() {
    check_launch!("chain-width/callback-indent");
}

/// The chain limit includes the opening brace.
/// Ignoring earlier arguments joined long calls.
/// Counting the closing parenthesis split a 60-column chain.
#[test]
fn a_final_block_counts_through_its_opening_brace() {
    check_launch!("chain-width/chained-blocks");
}

/// A match subject can use the last column after the opening brace moves.
/// The formatter split the argument list even when the subject itself no longer fit.
#[test]
fn the_last_callback_can_move_a_match_into_a_block() {
    check_launch!("chain-width/match-columns");
}

/// A call before a field or `.await` can break again after it moves below its caller.
/// The formatter split the inner arguments too early or let a short caller exceed 100 columns.
#[test]
fn an_awaited_receiver_can_break_again_after_moving() {
    check_launch!("chain-width/awaited-receiver");
}

/// A short method can share the opening line when the argument splits inside its receiver.
/// The formatter split the outer list before it checked where the receiver could break.
#[test]
fn a_short_method_can_share_a_constructor_call() {
    check_launch!("chain-width/short-methods");
}

/// Moving a condition can save more lines than a nested callback needs for braces.
/// The formatter kept a split condition even when the callback already needed a block.
#[test]
fn a_conditional_binding_accounts_for_callback_lines() {
    check_launch!("chain-width/conditional-callbacks");
}

/// Move the call below the binding when the full callback fits there or the header needs more room.
/// The formatter measured optional braces and missed the closing punctuation after the callback.
#[test]
fn an_assigned_call_counts_the_final_callback_and_tries() {
    check_launch!("chain-width/assigned-callbacks");
}

/// Two callbacks can share a line only when both bodies fit in full.
/// Counting only the match header left arguments together until the formatter removed the braces.
#[test]
fn two_callbacks_count_the_match_arms_on_both_passes() {
    check_launch!("chain-width/two-callbacks");
}

/// A binding can move both indices below the equals sign.
/// The formatter charged the first index and receiver against the second index.
#[test]
fn consecutive_indices_have_separate_widths() {
    check_launch!("chain-width/indexed-binding");
}

/// Moving a negated receiver below the binding can keep both links together.
/// The prefix hid the method chain from the width check.
#[test]
fn a_negated_chain_can_move_before_a_boolean_operator() {
    check_launch!("chain-width/boolean-receiver");
}

/// A split parameter list puts the return arrow on a new line.
/// Counting parameters missed a single tuple that occupied several lines.
#[test]
fn a_single_tuple_parameter_can_split_the_signature() {
    check_launch!("chain-width/tuple-parameter");
}

/// Moving a typed closure must save lines after indentation changes.
/// The signature check missed a nested method that then needed one line per argument.
#[test]
fn a_typed_closure_counts_breaks_in_its_body() {
    check_launch!("chain-width/signature-indent");
}

/// A bare jump needs a comma. A calculation can fit beside the arrow or need a block.
/// The formatter reserved a semicolon for the jump and left the calculation in its original layout.
#[test]
fn a_match_arm_counts_the_operand_and_its_terminator() {
    check_launch!("chain-width/arm-operands");
}

/// An extra indent can force a block around an arm value.
/// The binding measured only the match subject and moved a short arm past column 100.
#[test]
fn moving_a_match_counts_the_new_arm_indentation() {
    check_launch!("chain-width/arm-indent");
}

/// A return needs braces when its operand splits inside a nested call.
/// The formatter omitted the braces and the style 2024 semicolon.
#[test]
fn a_returning_arm_keeps_a_multiline_call_in_a_block() {
    check_launch!("chain-width/arm-return", by_style);
}

/// The next method can move without the try operator.
/// Counting the operator twice forced a block around a callback that fit in 100 columns.
#[test]
fn a_callback_reserves_the_try_on_its_own_line() {
    check_launch!("chain-width/callback-tries");
}

/// A cast after a line break uses the width left at the start of its operand.
/// The formatter lost that column after a free function or an enclosing pair of parentheses.
#[test]
fn a_split_cast_remembers_where_each_operand_started() {
    check_launch!("chain-width/cast-columns");
}

/// A cast can put the type below a call with a callback.
/// Measuring the closing punctuation with the header split the call before its argument.
#[test]
fn a_cast_uses_the_callback_header_at_both_binding_positions() {
    check_launch!("chain-width/cast-callback");
}

/// An attribute leaves a short condition intact. Only style 2021 counts it when placing `else`.
/// The formatter missed the binding and kept `else` beside a bare name in both styles.
#[test]
fn attributed_bindings_keep_the_style_specific_else_position() {
    check_launch!("chain-width/binding-attribute", by_style);
}

/// An empty loop can share a typed callback's return line when the callback has its own line.
/// Style 2024 expanded the loop even after the argument list split.
#[test]
fn an_empty_loop_accounts_for_the_callback_position() {
    check_launch!("chain-width/loop-argument", by_style);
}

/// A string before a method must fit beside its field name with space for the comma.
/// The formatter checked the receiver width only for paths.
#[test]
fn a_string_receiver_can_move_below_the_field_name() {
    check_launch!("chain-width/literal-field");
}

/// A long index can still need a break after the argument moves.
/// The formatter kept both indices beside the receiver and exceeded 100 columns.
#[test]
fn a_call_rechecks_its_index_after_a_list_break() {
    check_launch!("chain-width/index-argument");
}

/// A split index aligns the next field according to the expression inside the brackets.
/// The formatter moved the opening bracket even when the inner chain still needed several lines.
#[test]
fn an_index_can_split_at_a_method_or_before_the_bracket() {
    check_launch!("chain-width/index-alignment");
}

/// The left side of an assignment needs space for the equals sign.
/// The formatter split the index before it checked whether the receiver could move.
#[test]
fn an_indexed_assignment_can_split_before_the_method() {
    check_launch!("chain-width/index-assignment");
}

/// A short method can share a line with a constructor before a second method.
/// The formatter split the constructor instead of moving the outer method or the binding.
#[test]
fn a_short_method_rechecks_the_nested_receiver_below_a_binding() {
    check_launch!("chain-width/nested-receiver");
}

/// A multiline tuple result requires one parameter per line.
/// The formatter counted the flat tuple width and kept the parameters beside the name.
#[test]
fn a_multiline_tuple_result_splits_nonempty_parameters() {
    check_launch!("chain-width/tuple-result");
}

/// The first element starts at the opening delimiter. Later groups include indentation in the comment budget.
/// The formatter aligned a later group past the first wide element.
#[test]
fn later_comment_groups_count_indentation() {
    check_launch!("chain-width/later-comments");
}

/// A constructor with one nested pattern can keep the inner constructor beside its opening parenthesis.
/// The formatter moved the whole pattern when only the innermost binding needed a line.
#[test]
fn a_constructor_can_break_inside_a_nested_pattern() {
    check_launch!("chain-width/constructor-pattern");
}

/// A nested pattern shares its last line with the outer parentheses and the binding operator.
/// The formatter left the operator beyond the margin.
#[test]
fn a_nested_pattern_reserves_the_binding_operator() {
    check_launch!("chain-width/pattern-binding");
}

/// A record pattern reserves space for the rest before it measures the fields.
/// The formatter joined the braces even when only the fields and the rest fit together.
#[test]
fn a_record_pattern_reserves_its_rest() {
    check_launch!("chain-width/pattern-rest");
}

/// A condition after an assignment has a separate budget. A multiline argument ends the comment group.
/// The formatter split the nested condition and padded the comment after the closing parenthesis.
#[test]
fn a_nested_condition_and_a_multiline_argument_reset_the_width() {
    check_launch!("chain-width/enclosing-budget");
}

/// A pattern field on a separate line has room for its own closing punctuation.
/// The formatter also counted the arrow from the enclosing arm.
#[test]
fn a_separate_pattern_field_does_not_reserve_the_outer_arrow() {
    check_launch!("chain-width/pattern-field");
}

/// A block can keep a call with a short conditional argument on one line.
/// The formatter measured the call without the width of the conditional.
#[test]
fn a_block_measures_a_short_conditional_argument() {
    check_launch!("chain-width/block-condition");
}

/// A callback can return a short async block. A block with multiple statements needs separate lines.
/// The formatter expanded both outer blocks.
#[test]
fn a_block_measures_an_async_callback() {
    check_launch!("chain-width/block-callback");
}

/// A block can fit a macro that retains its input bytes.
/// The formatter broke before the macro when it could not split the input into arguments.
#[test]
fn a_block_measures_a_kept_macro() {
    check_launch!("chain-width/block-macro");
}

/// A let-else initializer reserves one column after a free call, as it does after a method.
/// The formatter filled the last column with the closing parenthesis.
#[test]
fn a_free_call_reserves_the_end_of_a_let_else_initializer() {
    check_launch!("chain-width/let-else-call");
}

/// A callback that keeps its block must fit through the opening brace.
/// The formatter ignored this width when it could not measure a nested callback in the body.
#[test]
fn a_callback_reserves_its_opening_before_a_nested_call() {
    check_launch!("chain-width/callback-opening");
}

/// A comment inside an arm does not change the width of the match header.
/// The formatter skipped the width check for the entire argument list.
#[test]
fn a_match_callback_measures_the_header_before_arm_comments() {
    check_launch!("chain-width/match-arm-note");
}

/// A comment between an attribute and its expression keeps the two connected.
/// The formatter treated the comment as the first expression and compacted the following block.
#[test]
fn a_comment_keeps_the_attribute_on_its_block() {
    check_launch!("chain-width/attributed-comment");
}

/// A binary operand reserves its try operator once. The outer call reserves its own closing punctuation.
/// Counting the try again split the final method arguments.
#[test]
fn a_binary_operand_counts_the_method_try_once() {
    check_launch!("chain-width/binary-method");
}

/// Each call in a chain must have space for its own async callback.
/// Measuring both calls as one short block put the second callback past the margin.
#[test]
fn a_chain_measures_each_async_callback_separately() {
    check_launch!("chain-width/async-method-pair");
}

/// A multiline array can start on the match arm line.
/// Measuring every element on that line added a block around the array.
#[test]
fn a_multiline_array_keeps_its_opening_bracket_beside_the_arrow() {
    check_launch!("chain-width/arm-list-width");
}

/// A chain can split before a field to keep its last callback flat.
/// The formatter counted only the callback header and kept a long chain on one line.
#[test]
fn a_field_before_a_method_counts_the_flat_callback() {
    check_launch!("chain-width/receiver-field-width");
}

/// A borrowed call reserves its try operator inside the outer argument list.
/// The formatter also counted the outer punctuation and added unnecessary callback braces.
#[test]
fn a_borrowed_call_counts_only_its_own_try() {
    check_launch!("chain-width/wrapped-method-try");
}

/// A closure stays beside the equals sign when a nested call must break on either line.
/// The formatter moved the closure and split its body anyway.
#[test]
fn a_closure_keeps_its_position_when_a_nested_call_must_break() {
    check_launch!("chain-width/closure-initializer");
}

/// An absolute path can follow a derive separator or restricted visibility.
/// Both positions lost their leading space.
#[test]
fn absolute_paths() {
    check_launch!("attribute-layout/absolute-paths");
}

/// The first line sets the width of a continued note.
/// Counting the full string broke short notes.
#[test]
fn continued_note() {
    check_launch!("attribute-layout/continued-note");
}

/// Style 2024 can join the braces around one expression.
/// A nested macro with its own arrow must keep its input.
#[test]
fn expansion_blocks() {
    check_launch!("macro-wrap/expansion-blocks", by_style);
}

/// A long one-row macro group gets the layout of a call or an array when each element is an expression.
/// The argument reader copied a struct literal, a closure chain or an `if` as text and kept the row past the limit.
#[test]
fn expression_groups() {
    check_launch!("macro-wrap/expression-groups");
}

/// A macro group that fits its row still breaks when its arguments pass the call width of 60 columns, as in `assert!(matches!(`.
/// Rustfmt never lets a parenthesized argument overflow after a callee of four or more characters. Style 2021 keeps such a macro.
/// The formatter kept each macro on one row and let a parenthesized argument overflow its call.
#[test]
fn call_width() {
    check_launch!("macro-wrap/call-width", by_style);
}

/// A literal that cannot fit in a macro call takes its own row in both styles.
/// The formatter kept the raw string on the opening row and split the other calls in style 2024.
#[test]
fn macro_literal_width() {
    check_launch!("macro-wrap/literal-width");
}

/// Rustfmt keeps both method statements. Moving the raw string to its own row reduces the excess from 38 columns to 21.
/// Style 2021 kept the longer row. The short string stays beside its caller.
#[test]
fn raw_string_in_method_argument() {
    check_launch!("macro-wrap/raw-retained");
}

/// A macro with a multiline argument splits a list of several arguments on the first pass.
/// A flat list removed a comma, so the enclosing attribute kept the entire statement.
#[test]
fn multiline_macro_in_observed_call() {
    check_launch!("macro-wrap/multiline-caller");
}

/// A condition, a match arm and a borrowed argument measure a macro at its column.
/// The prefix made the formatter keep each group on one row.
#[test]
fn macro_operands() {
    check_launch!("macro-wrap/conditions");
}

/// A record can split inside a nested macro. A guarded macro can move as one argument.
/// A short outer group hid the record width. An overlong inner group prevented the outer break.
#[test]
fn nested_macro_patterns() {
    check_launch!("macro-wrap/nested-pattern");
}

/// A trailing comment can exceed the margin in a vertical array.
/// Counting it as code kept the entire macro group at its original indentation.
#[test]
fn macro_comment_margin() {
    check_launch!("macro-wrap/comment-margin");
}

/// The long vowel mark in a path takes two columns. The formatter skipped the argument limit for all non-ASCII groups.
#[test]
fn macro_display_limit() {
    check_launch!("macro-wrap/display-limit");
}

/// A condition with a rest pattern can fit below the binding.
/// The formatter read the braces as a block and moved only the opening brace of the body.
#[test]
fn macro_rest_pattern() {
    check_launch!("macro-wrap/rest-pattern");
}

/// A nested block uses its caller's argument width. The outer punctuation split the block two columns early.
#[test]
fn nested_block_limit() {
    check_launch!("chain-width/nested-block-limit");
}

/// Style 2024 measures a method chain after the macro name with either delimiter.
/// Treating brackets as an array kept the receiver beside a long name. Moving the whole chain added an extra indent.
#[test]
fn bracket_chains() {
    check_launch!("macro-wrap/bracket-chains", by_style);
}

/// A cast can use the row of its array or tuple. The element width split the call before the cast.
#[test]
fn cast_elements() {
    check_launch!("chain-width/cast-elements");
}

/// A macro value and a sole macro argument can break inside the group even when the row fits.
/// The formatter kept the group on one row. Style 2021 keeps a short array only when the whole list fits.
#[test]
fn macro_value_width() {
    check_launch!("macro-wrap/value-width", by_style);
}

/// An array with attributes needs separate rows in a call with several arguments.
/// The call counted only ordinary comments. A short macro value also ignored the line end after a comment.
#[test]
fn array_attributes() {
    check_launch!("macro-wrap/array-attributes");
}

/// Rustfmt reads a tracing argument such as `?kind` as a type, so it formats the call. It keeps `%kind` and `?self.kind` unchanged.
/// The formatter could not parse `?kind` and kept each such call on one row past the limit.
#[test]
fn tracing_arguments() {
    check_launch!("macro-wrap/tracing-arguments");
}

/// A long macro keeps its column as the sole argument of a call or as the value of a vertical field. Rustfmt lets it overflow.
/// A line comment inside a one-row group needs its line end, and the group still gets the layout of an array.
/// The formatter kept each group as one row past the limit, made the enclosing call vertical, or kept the source rows of a comment.
#[test]
fn in_place_groups() {
    check_launch!("macro-wrap/in-place-groups");
}

/// A long group splits `;n`, `;-n` and `,"b"` as rustfmt does. Rust documents the spacing that `stringify!` prints as
/// unstable, and no operator contains a comma or a semicolon. The group kept such contacts on one row.
#[test]
fn long_macro_groups_split_behind_commas_and_semicolons() {
    let source = br#"fn f() {
    let text = vec![(input.first_channel(), input.second_channel(), input.third_channel(), input.fourth());n];
    if ok {
        assert_eq!(patch.hunks[1].header_string(),"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    }
    let joint = vec![(input.first_channel(), input.second_channel(), input.third_channel(), input.fourth());-n];
}
"#;
    let expected = br#"fn f() {
    let text = vec![
        (
            input.first_channel(),
            input.second_channel(),
            input.third_channel(),
            input.fourth()
        );
        n
    ];
    if ok {
        assert_eq!(
            patch.hunks[1].header_string(),
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
    }
    let joint = vec![
        (
            input.first_channel(),
            input.second_channel(),
            input.third_channel(),
            input.fourth()
        );
        -n
    ];
}
"#;
    for edition in EDITIONS {
        for style in STYLES {
            check(source, expected, edition, style);
        }
    }
}

/// Style 2024 lets a continued string pass the line limit in a macro argument.
/// A method on that macro makes rustfmt return the statement unchanged. The formatter moves the method.
#[test]
fn continued_receiver() {
    check_launch!("macro-wrap/continued-receiver");
}

/// An index closes its receiver.
/// The formatter lost the earlier method breaks and broke a single array element twice.
#[test]
fn wrapped_receiver() {
    check_launch!("chain-width/wrapped-receiver");
}

/// Outer calls reserve each closing parenthesis.
/// A third constructor hid the break inside the last argument.
#[test]
fn constructor_arguments() {
    check_launch!("chain-width/constructor-arguments");
}

/// A macro can wrap its arguments before a method call.
/// The outer call missed that break.
#[test]
fn nested_macro_receiver() {
    check_launch!("chain-width/nested-macro-receiver");
}

/// A long closure signature needs its own row.
/// Moving the body alone left the signature past the margin.
#[test]
fn nested_callback_result() {
    check_launch!("chain-width/nested-callback-result");
}

/// A method can keep a nested callback together by moving below its receiver.
/// The outer method broke the callback instead.
#[test]
fn closure_argument() {
    check_launch!("chain-width/closure-argument");
}

/// The chain width includes the first row of a block.
/// Counting its body instead moved short method calls.
#[test]
fn block_headers() {
    check_launch!("chain-width/block-headers");
}

/// A const argument belongs to the record path.
/// It forced empty fields onto separate lines.
#[test]
fn const_record() {
    check_launch!("value-layout/const-record");
}

/// A comment in an earlier element needs a vertical list.
/// A final block can still share the first row.
#[test]
fn commented_elements() {
    check_launch!("value-layout/commented-elements");
}

/// The call header must reserve a final question mark.
/// The opening parenthesis used the last available column twice.
#[test]
fn try_header() {
    check_launch!("chain-width/try-header");
}

/// A short async block fits beside the method after a break.
/// The formatter expanded the block first.
#[test]
fn async_handler() {
    check_launch!("chain-width/async-handler");
}

/// A cast can contain a vertical chain.
/// The formatter split the caller even when moving it saved no lines.
#[test]
fn tall_cast() {
    check_launch!("chain-width/tall-cast");
}

/// A method on a nested error uses its actual column.
/// Zero hid the break before the method.
#[test]
fn returned_error() {
    check_launch!("chain-width/returned-error");
}

/// A return path can exceed a full row. The parameters then get rows, because that layout has fewer columns past the limit.
/// Rustfmt keeps the signature without the space in front of the brace. With the space, it edits the result.
/// Without parameters, style 2021 breaks the parentheses, and style 2024 puts the arrow on the next row.
#[test]
fn long_result_path() {
    check_launch!("value-layout/long-result-path", by_style);
}

/// A nested binding still reserves its semicolon.
/// The enclosing list hid the break inside an empty call.
#[test]
fn empty_call() {
    check_launch!("value-layout/empty-call");
}

/// Only the first row of a literal moves with its binding.
/// The formatter charged both rows against that line.
#[test]
fn continued_warning() {
    check_launch!("chain-width/continued-warning");
}

/// A braced macro keeps its spelling inside a call.
/// The argument measurement missed the space before its brace.
#[test]
fn quoted_argument() {
    check_launch!("chain-width/quoted-argument");
}

/// A callback can force a list to use five rows.
/// The formatter only checked the final argument.
#[test]
fn middle_callback() {
    check_launch!("chain-width/middle-callback");
}

/// A nested return reserves the closing punctuation.
/// Its macro opening used the last column twice.
#[test]
fn nested_macro_opening() {
    check_launch!("chain-width/nested-macro-opening");
}

/// A nested call can give a multiline string its own row.
/// The outer list ignored that string after the first argument.
#[test]
fn nested_literal() {
    check_launch!("chain-width/nested-literal");
}

/// A block argument shares the arm line. The binding inside the block then ends at column 99.
/// Rustfmt moves the call below the arrow and returns the binding unchanged at 114 columns.
/// A copy of that layout kept the unformatted binding.
#[test]
fn fallback_arm() {
    check_launch!("chain-width/fallback-arm");
}

/// The only argument of a call with a long name gets a row of its own, also when the message in it cannot fit. Rustfmt gives
/// this layout for a shorter message. In style 2021 the formatter kept the source.
#[test]
fn wide_message() {
    check_launch!("chain-width/wide-message");
}

/// An arm can move a block below a long callee.
/// The list kept the opening brace beside the callee at the last column.
#[test]
fn arm_argument() {
    check_launch!("chain-width/arm-argument");
}

/// A callee that cannot fit makes rustfmt keep a whole match. The formatter lays out each arm.
/// The callee gets the place with the fewest columns past the limit.
#[test]
fn arm_source() {
    check_launch!("chain-width/arm-source");
}

/// An arm with braces still checks the width of its callee.
/// The formatter skipped the width check when the source supplied a block.
/// A callee that cannot fit moves its block argument, because that layout has fewer columns past the limit.
#[test]
fn braced_arm() {
    check_launch!("chain-width/braced-arm");
}

/// Rustfmt returns a match unchanged when a comment stands between a guard and the arrow.
/// The layout keeps that comment before the arrow. Inside the line limit it replaces the source, and rustfmt accepts it.
/// The formatter first moved the comment into the body. It then kept the source of the whole match, also when unformatted.
#[test]
fn guard_notes() {
    check_launch!("chain-width/guard-notes");
}

/// The same rule formats each arm of a generated match. Rustfmt returns the source unchanged and accepts the layout.
/// The formatter kept a stray comma, a question mark on its own line and a doubled space after the arrow.
/// The arms come from `protocol_serde` in `aws-sdk-s3` 1.163.0.
#[test]
fn a_commented_arrow_formats_each_arm() {
    check_launch!("control-layout/commented-arrows");
}

/// A method after a macro with a literal at the line limit takes its own line, as pinned rustfmt writes it.
/// Both forms stay inside the limit, and the formatter kept the source. Rustfmt then edited that result.
#[test]
fn a_method_after_a_macro_at_the_limit_takes_its_own_line() {
    check_default_styles!("chain-width/macro-receiver-ties");
}

/// A borrowed result or a type argument can exceed a separate line.
/// The signature check ignored the borrow and the comma after a type argument.
#[test]
fn result_paths() {
    check_launch!("chain-width/result-paths");
}

/// An implementation needs room for its self type. A path that cannot fit gets its own row and the body its layout.
/// Rustfmt returns the implementation unchanged.
#[test]
fn impl_paths() {
    check_launch!("chain-width/impl-paths");
}

/// A separate path needs room for the argument comma or the call opening and try operator.
/// The formatter put an indivisible path on a line that was too short.
/// A path that cannot fit still moves, because that layout has fewer columns past the limit.
#[test]
fn argument_paths() {
    check_launch!("chain-width/argument-paths");
}

/// A tuple inside a call shares the argument limit and closing punctuation of its callers.
/// The formatter split the call around the tuple instead of splitting the tuple.
#[test]
fn tuple_budget() {
    check_launch!("chain-width/tuple-budget");
}

/// The first line of a method with a block includes the opening brace and the try operator.
/// The formatter kept the method beside its receiver at the width limit.
#[test]
fn block_try() {
    check_launch!("chain-width/block-try");
}

/// An attribute in a tuple reserves the element comma.
/// The formatter let the last parenthesis and bracket use that column.
#[test]
fn cfg_tuple() {
    check_launch!("chain-width/cfg-tuple");
}

/// A nested predicate can fit on one line inside a vertical predicate list.
/// The formatter kept every old line break whenever a child occupied several lines.
#[test]
fn cfg_predicate() {
    check_launch!("chain-width/cfg-predicate");
}

/// A method follows a macro whose input cannot fit below a binding. Rustfmt returns the statement unchanged at 124 columns.
/// The formatter moves the method. The macro then ends at 110 columns.
#[test]
fn opaque_span() {
    check_launch!("chain-width/opaque-span");
}

/// A bracketed macro at the end of a block can keep the space after its exclamation mark.
/// The formatter required a semicolon before it preserved that space.
#[test]
fn opaque_array() {
    check_launch!("chain-width/opaque-array");
}

/// A generic call in a format argument keeps its type arguments together.
/// The macro reader rejected the angle brackets after a path separator.
#[test]
fn format_generics() {
    check_launch!("chain-width/format-generics");
}

/// An argument on its own line still has a method chain limit.
/// The macro writer treated the complete chain as a single word.
#[test]
fn argument_links() {
    check_launch!("chain-width/argument-links");
}

/// An assertion can put a record and its methods on separate lines.
/// The macro writer rejected a multiline record receiver.
#[test]
fn assert_record() {
    check_launch!("chain-width/assert-record", by_style);
}

/// A format call inside a macro shares the outer argument width.
/// The formatter ignored a single long message in the inner call.
#[test]
fn format_wrapper() {
    check_launch!("chain-width/format-wrapper");
}

/// A method followed by a try operator can share the first row of a macro.
/// The argument reader stopped at the first try operator.
#[test]
fn path_macro() {
    check_launch!("chain-width/path-macro", by_style);
}

/// Each simple expression in a macro definition has its own width.
/// A later block of statements prevented an earlier arm from using one line.
#[test]
fn arm_blocks() {
    check_launch!("chain-width/arm-blocks", by_style);
}

/// A macro rule can expand to statements or an item. The call reader kept the entire definition on one row.
/// The block layout must keep the metavariables, literal text and matcher intact.
#[test]
fn expansion_statements() {
    check_launch!("macro-wrap/expansion-statements");
}

/// A closure header shares the remaining width of all its enclosing calls.
/// The formatter measured only the nearest caller.
#[test]
fn callback_headers() {
    check_launch!("chain-width/callback-headers");
}

/// A format macro follows its arm when a nested match loses its braces.
/// The argument rows kept the indentation of the removed block.
#[test]
fn arm_write() {
    check_launch!("chain-width/arm-write");
}

/// A macro in a return expression shares the width of each enclosing call.
/// The formatter gave the inner receiver the entire line.
#[test]
fn opaque_chain() {
    check_launch!("chain-width/opaque-chain", by_style);
}

/// A nested callback can move below a long constructor.
/// The outer callback kept its header on the constructor line.
#[test]
fn closure_wrapper() {
    check_launch!("chain-width/closure-wrapper");
}

/// A trait in an implementation can use the final column before a separate self type.
/// The formatter counted a separator on both lines.
#[test]
fn trait_head() {
    check_launch!("chain-width/trait-head");
}

/// A single trait bound can split its generic arguments after a where predicate.
/// The formatter used the same continuation indentation in both styles.
#[test]
fn where_inputs() {
    check_launch!("chain-width/where-inputs", by_style);
}

/// Style 2021 measures the arguments of a single supertrait from the declaration.
/// An extra indent moved every associated type to the right.
#[test]
fn supertrait_inputs() {
    check_launch!("chain-width/supertrait-inputs", by_style);
}

/// A callback with another bound can keep its return type beside a closing parenthesis.
/// The formatter used the width before it split the parameters.
#[test]
fn bounded_callback() {
    check_launch!("chain-width/bounded-callback", by_style);
}

/// A type parameter can move each additional bound to a new line.
/// The formatter split the arguments of individual traits before it checked the bounds together.
#[test]
fn type_parameter_bounds() {
    check_launch!("chain-width/type-parameter-bounds");
}

/// A method after a nested closure still leaves the outer callback its own width limit.
/// The final method hid the nested callback from the caller.
#[test]
fn callback_method() {
    check_launch!("chain-width/callback-method");
}

/// A line comment in an earlier method can force a chain to break.
/// The formatter joined the method names when it could not measure the complete chain.
#[test]
fn method_comments() {
    check_launch!("chain-width/method-comments");
}

/// An index or a second call starts a new receiver inside a macro argument.
/// The formatter did not distinguish these receivers from a long chain of fields.
#[test]
fn macro_indices() {
    check_launch!("chain-width/macro-indices");
}

/// A macro literal without a comma can use the last column.
/// The formatter moved the enclosing call even when the literal exceeded that column.
#[test]
fn literal_margins() {
    check_launch!("chain-width/literal-margins");
}

/// A long argument in a macro can split its methods after a short receiver.
/// The formatter split the macro before it split the chain.
#[test]
fn chain_indent() {
    check_launch!("chain-width/chain-indent", by_style);
}

/// A borrow leaves less room for a method on a constructor.
/// The formatter kept the borrowed receiver beside the outer opening parenthesis.
#[test]
fn borrowed_chain() {
    check_launch!("chain-width/borrowed-chain");
}

/// A method on a constructor can take a separate argument line.
/// The formatter kept the constructor beside its caller when the inner arguments needed separate lines.
#[test]
fn child_method() {
    check_launch!("chain-width/child-method");
}

/// A method on a multiline record receiver can move below a short wrapper.
/// The formatter kept the receiver on the opening line of the wrapper.
#[test]
fn record_receiver() {
    check_launch!("chain-width/record-receiver");
}

/// Style 2021 aligns consecutive comments across an item boundary.
/// The second comment returned to the item indentation.
#[test]
fn item_comments() {
    check_launch!("chain-width/item-comments", by_style);
}

/// Style 2021 gives a trailing comment at the end of a block a shorter line.
/// The formatter let the comment extend past the style limit.
#[test]
fn block_comments_width() {
    check_launch!("chain-width/block-comments-width", by_style);
}

/// An aligned comment group ends when the next comment cannot fit.
/// The formatter extended the alignment beyond the line limit.
#[test]
fn list_comments_width() {
    check_launch!("chain-width/list-comments-width");
}

/// A comment on its own line between methods follows the next dot.
/// The formatter aligned the comment with a preceding argument.
#[test]
fn method_row_comment() {
    check_launch!("chain-width/method-row-comment");
}

/// A final block and an earlier format argument can each take a separate line.
/// The formatter kept the macro on the line of the outer call.
#[test]
fn block_after_macro() {
    check_launch!("chain-width/block-after-macro");
}

/// A borrowed array reserves its closing bracket once before a method.
/// The formatter counted the comma twice and broke the final method away from its receiver.
#[test]
fn borrowed_array() {
    check_launch!("chain-width/borrowed-array");
}

/// A new closure block closes before the punctuation of the outer call.
/// The formatter counted that punctuation against the width of the nested call.
#[test]
fn nested_callback_tail() {
    check_launch!("chain-width/nested-callback-tail");
}

/// An assignment in a callback can move into a block before its right operand breaks.
/// The formatter split the assignment at the equals sign.
#[test]
fn closure_assignment() {
    check_launch!("chain-width/closure-assignment");
}

/// The call of a block, match or conditional starts after the closing brace.
/// The formatter read the opening parenthesis as the start of another statement.
#[test]
fn conditional_callee() {
    check_launch!("chain-width/conditional-callee");
}

/// Parentheses around a conditional contribute to the first line of the chain.
/// The formatter stopped measuring at the opening of the outer call.
#[test]
fn grouped_callee() {
    check_launch!("chain-width/grouped-callee");
}

/// A comma follows the colon directly when a predicate has no bounds.
/// The formatter inserted a space before the comma.
#[test]
fn empty_where_bound() {
    check_launch!("chain-width/empty-where-bound");
}

/// A closure with a short conditional can move below the method before the branches split.
/// The formatter measured the condition without the closure parameters.
#[test]
fn conditional_callback() {
    check_launch!("chain-width/conditional-callback", by_style);
}

/// A loop can keep its iterator after the keyword when a method fits on the next line.
/// The formatter moved the constructor and split the method arguments.
#[test]
fn iterator_callback() {
    check_launch!("chain-width/iterator-callback");
}

/// A long iterator can move after the loop header to fit a nested call.
/// The formatter ignored the opening parenthesis of the inner function.
#[test]
fn iterator_argument() {
    check_launch!("chain-width/iterator-argument");
}

/// A closure that compares a block result can move to its own argument line.
/// Extra braces turned the block into a statement and left the comparison without a left operand.
#[test]
fn block_first_operand() {
    check_launch!("chain-width/block-first-operand");
}

/// A closure binding must keep the left operand of a comparison.
/// The formatter added braces when no line could hold the expression and produced invalid syntax.
#[test]
fn block_first_binding() {
    check_launch!("chain-width/block-first-binding");
}

/// A typed closure must reserve room for its assignment before the enclosing call closes.
/// The formatter kept a long closure header after the opening parenthesis.
#[test]
fn typed_assignment() {
    check_launch!("chain-width/typed-assignment");
}

/// An assignment in the final callback can move into a block below other arguments.
/// The formatter broke the right operand away from its assignment.
#[test]
fn callback_list() {
    check_launch!("chain-width/callback-list");
}

/// Check the last row of a continued string before a method or an argument comma.
/// The formatter missed a wide Unicode row and split a method from its receiver.
/// A callback or a method moves when that leaves fewer columns past the limit.
#[test]
fn continued_argument() {
    check_launch!("chain-width/continued-argument");
}

/// A single method in a macro can keep its receiver when the argument moves to a new line.
/// The formatter applied the rule for a second argument on the next pass and moved the method.
#[test]
fn macro_binding() {
    check_launch!("chain-width/macro-binding");
}

/// A nested call can stay on one line when the whole argument fits.
/// A long path stayed beside the caller even when its arguments needed another line.
#[test]
fn nested_call_head() {
    check_launch!("chain-width/nested-call-head");
}

/// The first line of a borrowed call includes the borrow and the type arguments.
/// The formatter split the inner list before it checked the space beside the caller.
#[test]
fn borrowed_call_head() {
    check_launch!("chain-width/borrowed-call-head");
}

/// Arrays use display columns for the list and each row.
/// The formatter counted UTF-8 bytes and split rows that fit.
#[test]
fn array_display_columns() {
    check_launch!("chain-width/array-display-columns");
}

/// An array macro uses display columns and reserves room for its comma.
/// The formatter kept an overlong invocation when its elements contained Braille characters.
#[test]
fn macro_cells() {
    check_launch!("chain-width/macro-cells");
}

/// A long string can move if it fits on its own line.
/// A Unicode character prevented the formatter from checking the width of the string.
/// A string that cannot fit still moves, because that layout has fewer columns past the limit.
#[test]
fn long_literal_cells() {
    check_launch!("chain-width/long-literal-cells", by_style);
}

/// A match expression can move below a binding to keep a short closure on one line.
/// The formatter kept the braces of the closure and split its body.
#[test]
fn match_callback_width() {
    check_launch!("chain-width/match-callback-width");
}

/// A method call can break before the method or after a try operator in a cast.
/// The formatter kept the receiver beside the outer call when it needed a separate line.
#[test]
fn cast_method_line() {
    check_launch!("chain-width/cast-method-line");
}

/// A cast can put its type below a name or index that fills the row.
/// The formatter kept the type beside the operand and exceeded the margin.
#[test]
fn cast_first_line() {
    check_launch!("chain-width/cast-first-line");
}

/// A long receiver can start below the caller before its methods break.
/// The formatter kept the receiver beside the opening parenthesis of the outer call.
#[test]
fn cast_receiver() {
    check_launch!("chain-width/cast-receiver");
}

/// A cast to a function pointer can break before the type in a list with a trailing comma.
/// The formatter kept the entire call on an overlong line.
#[test]
fn function_cast_comma() {
    check_launch!("chain-width/function-cast-comma");
}

/// A method result can break before the cast when the input has a trailing comma.
/// The formatter split the type arguments instead.
#[test]
fn method_cast_comma() {
    check_launch!("chain-width/method-cast-comma");
}

/// A path in the header of an implementation cannot fit at any level of indentation. Rustfmt returns the implementation unchanged.
/// The path gets its own row and the body its layout. The formatter measured the innermost path at the first level of indentation.
#[test]
fn nested_impl_path() {
    check_launch!("chain-width/nested-impl-path");
}

/// A nested return type reserves indentation and a comma at each level. A path that cannot fit gets its own row.
/// The formatter split the signature and left the path in the result.
#[test]
fn nested_result_path() {
    check_launch!("chain-width/nested-result-path");
}

/// A range with no upper bound can occupy one argument line.
/// The formatter split the receiver and pushed the lower bound past column 100.
#[test]
fn method_range() {
    check_launch!("chain-width/method-range");
}

/// A method can keep the opening of a multiline tuple or array beside its receiver.
/// The formatter split the chain before it checked the individual elements.
#[test]
fn method_sequences() {
    check_launch!("chain-width/method-sequences");
}

/// A nested constructor can use a separate argument line before a try operator.
/// The formatter split both the receiver and the constructor arguments.
#[test]
fn method_constructor() {
    check_launch!("chain-width/method-constructor");
}

/// The 60-column limit includes the opening parenthesis of a nested call.
/// The formatter counted only the path and chose the same break on both sides of the limit.
#[test]
fn method_call_limit() {
    check_launch!("chain-width/method-call-limit");
}

/// A call can move below its binding to keep the opening brace of a nested record.
/// The formatter missed borrowed records and changed a nested receiver again on the second pass.
#[test]
fn nested_record_call() {
    check_launch!("chain-width/nested-record-call");
}

/// The first line of a chain reserves a column for the statement terminator.
/// The formatter left the receiver beside its binding at column 100.
#[test]
fn receiver_margin() {
    check_launch!("chain-width/receiver-margin");
}

/// A callback can keep a macro with one short literal on the same line as its method.
/// The formatter added a block and changed the layout again for a raw string.
#[test]
fn method_literal() {
    check_launch!("chain-width/method-literal");
}

/// A chain on a multiline async block measures the opening line beside its binding.
/// The formatter charged the entire block to that line and missed a shorter layout for a compact block.
#[test]
fn method_block() {
    check_launch!("chain-width/method-block");
}

/// An empty call after split type arguments reserves both parentheses within the enclosing call.
/// The formatter put both parentheses on the last line of the type.
#[test]
fn split_empty_call() {
    check_launch!("chain-width/split-empty-call");
}

/// A nested call can move its argument below the last row of a generic path without adding a comma.
/// The formatter used the full line width even when its caller had less space.
#[test]
fn split_path_calls() {
    check_launch!("chain-width/split-path-calls");
}

/// A short operand can share a line with a call that splits inside its type arguments or after the opening parenthesis.
/// The formatter moved the multiplication operator before it measured the opening of the call.
#[test]
fn product_path() {
    check_launch!("chain-width/product-path");
}

/// An attribute has its own line above a chain.
/// The formatter missed the first dot or counted the attribute against the chain width.
#[test]
fn attributed_chain() {
    check_launch!("chain-width/attributed-chain");
}

/// A short unsafe predicate can share a line with other methods.
/// The formatter split the chain before the comparison.
#[test]
fn predicate_chain() {
    let source = b"fn f() {\n    let len = (0..).take_while(|&i| unsafe { *ws.offset(i) != 0 }).count();\n}\n";
    check_launch_pairs(source, source);
}

/// Contract: the layout keeps each token of the program. A `return`, a `break` or a closure takes the method behind a range
/// without an end, so it gets parentheses. Catches `return ...next()`, which rustfmt 1.12 writes and rustc rejects. Then the
/// function kept its source with a warning. Oracle: the parentheses of rustfmt for the closure.
#[test]
fn an_open_range_in_front_of_a_method_keeps_its_dots() {
    let source = b"fn f() {\n    let a = || .. .next();\n    loop { break 1.. .next() }\n    return  .. .next();\n}\n";
    let expected =
        b"fn f() {\n    let a = (|| ..).next();\n    loop {\n        (break 1..).next()\n    }\n    (return ..).next();\n}\n";
    check_launch_pairs(source, expected);
}

/// A tuple that contains a multiline tuple needs its own argument line.
/// The formatter stopped at the outer comma.
#[test]
fn tuple_branch() {
    check_launch!("chain-width/tuple-branch");
}

/// A chain inside a record field uses the field indentation.
/// The formatter checked its width at column zero.
#[test]
fn record_chain() {
    check_launch!("chain-width/record-chain");
}

/// A block argument reserves the statement terminator.
/// The formatter left the opening brace on the last available column.
#[test]
fn block_terminator() {
    check_launch!("chain-width/block-terminator");
}

/// An inner call inherits the remaining width of its caller.
/// The formatter ignored the borrow when it measured the record argument.
#[test]
fn borrowed_record() {
    check_launch!("chain-width/borrowed-record");
}

/// A single array element can start with two nested calls.
/// The formatter omitted the first callee when it measured the chain.
#[test]
fn array_argument() {
    check_launch!("chain-width/array-argument");
}

/// A closure method reserves its try operator.
/// The formatter split the closure parameters instead of moving the method.
#[test]
fn callback_try() {
    check_launch!("chain-width/callback-try");
}

/// A try operator leaves the inner function's argument limit in effect.
/// The formatter split the innermost call and moved the binding.
#[test]
fn wrapper_try() {
    check_launch!("chain-width/wrapper-try");
}

/// A nested call needs room for the match subject.
/// The formatter split the receiver before it tried the inner argument list.
#[test]
fn wrapped_match() {
    check_launch!("chain-width/wrapped-match");
}

/// Two closures can force a break inside a receiver.
/// The formatter charged both closures to the outer method.
#[test]
fn receiver_closures() {
    check_launch!("chain-width/receiver-closures");
}

/// A wrapper can keep the name of a method with three arguments.
/// The formatter omitted that name from the chain width.
#[test]
fn wrapper_method() {
    check_launch!("chain-width/wrapper-method");
}

/// A receiver can split its arguments beside a binding.
/// The formatter moved it even when the callback then needed a block.
#[test]
fn callback_receiver() {
    check_launch!("chain-width/callback-receiver");
}

/// A macro inside a new closure block counts only the enclosing call.
/// The formatter moved its literal again on the second pass.
#[test]
fn nested_callback() {
    check_launch!("chain-width/nested-callback");
}

/// A binding can move a method call below `=` to keep a multiline callback with its receiver.
/// The formatter split the method even when the callback body needed several rows.
#[test]
fn a_multiline_callback_can_move_the_call_below_its_binding() {
    let source = br"fn show() {
    let stack_frame_list =
        active_debug_session_panel(workspace, cx).update(cx, |debug_panel_item, cx| {
            debug_panel_item
                .running_state()
                .update(cx, |state, _| state.stack_frame_list().clone())
        });
    let stack_frame_list = active_debug_session_panel(workspace, cx)
        .update(cx, |debug_panel_item, cx| {
            debug_panel_item.list_frames_for_thread(cx, thread, filter)
        });
    let call_list = active_debug_session_panel(workspace, cx).update(cx, |debug_panel_item, cx| {
        debug_panel_item
            .running_state()
            .update(cx, |state, _| state.stack_frame_list().clone())
    });
}
";
    check_launch_pairs(source, source);
}

/// A binding can move a chain to keep its final callback with the receiver.
/// The formatter split the chain before that method.
#[test]
fn callback_binding() {
    check_launch!("chain-width/callback-binding");
}

/// A receiver can share the first line with the last block of a tuple.
/// The formatter counted the whole block.
#[test]
fn tuple_block() {
    check_launch!("chain-width/tuple-block");
}

/// A short caller can share the start of a multiline async argument.
/// The formatter split the caller even when the receiver already wrapped.
#[test]
fn async_try_receiver() {
    check_launch!("chain-width/async-try-receiver");
}

/// A nested record can start below the field name.
/// The formatter let its opening brace extend past the margin.
#[test]
fn record_head() {
    check_launch!("chain-width/record-head");
}

/// A condition can move below a binding to keep both operators together.
/// The formatter counted only the extra break in the body.
#[test]
fn condition_rows() {
    check_launch!("chain-width/condition-rows");
}

/// A macro in the receiver of a chain has a row past the limit. Rustfmt returns the statement unchanged.
/// The method takes its own row, as behind each receiver with rows.
#[test]
fn macro_margin() {
    check_launch!("chain-width/macro-margin");
}

/// A borrow includes the complete brace macro.
/// The formatter counted only the opening of the method.
#[test]
fn borrowed_brace_macro() {
    check_launch!("chain-width/borrowed-brace-macro");
}

/// A callback can put a borrowed field below its parameters.
/// The formatter moved a binding even when a separate method fit.
#[test]
fn borrowed_tail() {
    check_launch!("chain-width/borrowed-tail");
}

/// A method can split after its first constructor.
/// The formatter moved the binding to make room for both names.
#[test]
fn double_constructor() {
    check_launch!("chain-width/double-constructor");
}

/// A generic method needs room for its parentheses.
/// The formatter kept the receiver beside a long binding.
#[test]
fn typed_partition() {
    check_launch!("chain-width/typed-partition");
}

/// An inner method uses the continuation indent of its caller.
/// The formatter gave the method four extra columns.
#[test]
fn inner_method_line() {
    check_launch!("chain-width/inner-method-line");
}

/// An inner method reserves the try operator.
/// The formatter kept a closure header beside the binding without that space.
#[test]
fn nested_callback_try() {
    check_launch!("chain-width/nested-callback-try");
}

/// A receiver reserves the closing parentheses around a callback.
/// The formatter split the parameters before the await.
#[test]
fn callback_source() {
    check_launch!("chain-width/callback-source");
}

/// A method counts each try once at each layout decision.
/// The formatter counted the tries again after measuring the callback.
#[test]
fn fallible_list() {
    check_launch!("chain-width/fallible-list");
}

/// A constructor can share the opening of a method.
/// The formatter separated the constructor from the method after a long binding.
#[test]
fn error_constructor() {
    check_launch!("chain-width/error-constructor");
}

/// A record can put its fields below two constructors.
/// The formatter put the whole record on another line.
#[test]
fn bound_record() {
    check_launch!("chain-width/bound-record");
}

/// A return statement reserves its terminator.
/// The formatter lost that column when a method followed a function call.
#[test]
fn return_method() {
    check_launch!("chain-width/return-method");
}

/// An awaited call can move below a binding to keep its arguments together.
/// The formatter counted the await on the same line.
#[test]
fn awaited_subject() {
    check_launch!("chain-width/awaited-subject");
}

/// A receiver can fit before a method and an operator move down.
/// The formatter separated every argument of the receiver.
#[test]
fn binary_receiver() {
    check_launch!("chain-width/binary-receiver");
}

/// A grouped calculation reserves its closing parenthesis.
/// The formatter split the method argument instead of the chain.
#[test]
fn group_closer() {
    check_launch!("chain-width/group-closer");
}

/// A nested condition uses the selected style on both passes.
/// The formatter changed the chain after it removed optional braces.
#[test]
fn conditional_body() {
    for edition in EDITIONS {
        check(
            include_bytes!("fixtures/chain-width/conditional-body.rs"),
            include_bytes!("fixtures/chain-width/conditional-body-2024.rs"),
            edition,
            StyleEdition::E2024,
        );
    }
}

/// Moving a condition can keep a method chain beside its assignment.
/// The formatter ignored the extra lines inside the loop.
#[test]
fn branch_assignment() {
    check_launch!("chain-width/branch-assignment");
}

/// The formatter formats a statement in which a method follows a block with a line past the limit.
/// Rustfmt returns that statement unchanged. Copying that result keeps a line of 123 columns.
#[test]
fn wide_block_receiver() {
    check_launch!("chain-width/wide-block-receiver");
}

/// A call measures a record as a value. A macro can observe a closure block in a method chain.
/// Reserving pattern space split the record. Removing the braces kept the whole chain on one overlong line.
#[test]
fn macro_pattern_arguments() {
    check_launch!("macro-wrap/pattern-arguments");
}

/// A line comment in a macro argument forces a break in a list of several arguments. A sole array argument stays in place.
/// The caller stayed horizontal when the macro argument reader could not measure the list.
/// The sole argument split from its caller and indented its rows twice.
#[test]
fn commented_macro_argument() {
    check_launch!("macro-wrap/commented-argument");
}

/// A macro in a closure body starts a separate statement.
/// The horizontal caller suppressed a required break in that statement.
#[test]
fn macro_in_closure_body() {
    check_launch!("macro-wrap/closure-body");
}

/// A wide record on the right of a binary operator splits the argument list.
/// The caller kept the first field on its opening line, also for an alternative inside a macro.
#[test]
fn record_alternatives() {
    check_launch!("macro-wrap/record-alternatives");
}

/// Style 2021 can keep the opening of a record receiver beside a macro name.
/// The macro argument used the function layout and moved the record to a separate line.
#[test]
fn macro_record_receiver() {
    check_launch!("macro-wrap/record-receiver", by_style);
}

/// A repeated vector puts a multiline count below the semicolon.
/// Treating the macro input as an ordinary array split the count before its first method.
/// An attribute on the element could also add an invalid comma after the count.
#[test]
fn repeated_vector_count() {
    check_launch!("macro-wrap/repeated-count");
}

/// An opaque macro in a closure passes the limit in each place. Rustfmt returns the outer statement unchanged.
/// The other assertion in the closure gets its layout.
#[test]
fn retained_macro_caller() {
    check_launch!("macro-wrap/retained-caller", by_style);
}

fn check_options(source: &[u8], expected: &[u8], options: Options) {
    check_layout(source, expected, Edition::E2024, options);
}

fn width(max: usize, heuristics: Heuristics) -> Options {
    Options {
        width: Width::new(max, heuristics).expect("supported width"),
        ..Options::new(StyleEdition::E2024)
    }
}

/// Pinned rustfmt derives each row width from `max_width` and `use_small_heuristics`. The expected bytes come from
/// pinned rustfmt with each setting. A fixed 60-column call width fails the first three, a fixed limit the last.
#[test]
fn row_widths_follow_max_width_and_heuristics() {
    let flat =
        b"fn f() {\n    let value = compute(first_argument_value, second_argument_value, third_argument_value);\n}\n";
    let vertical =
        b"fn f() {\n    let value = compute(\n        first_argument_value,\n        second_argument_value,\n        third_argument_value,\n    );\n}\n";
    check_options(flat, flat, width(120, Heuristics::Default));
    check_options(vertical, flat, width(100, Heuristics::Max));
    check_options(vertical, flat, width(100, Heuristics::Off));
    check_options(flat, vertical, width(100, Heuristics::Default));
    check_options(flat, vertical, width(80, Heuristics::Default));
}

/// An array without room behind its name goes to the next row if it fits there: with `Max` up to the last column, and also
/// with comments between its items. Catches an array that always stays behind the name when it needs several rows there.
/// The expected text is that of rustfmt.
#[test]
fn an_array_that_fits_on_the_next_row_goes_there() {
    check_options(
        b"fn f() {\n    let times = [\n        Timespec64::new(5_000_000_000, 100_000_000),\n        Timespec64::new(30_000_000_001, 200_000_000),\n    ];\n}\n",
        b"fn f() {\n    let times =\n        [Timespec64::new(5_000_000_000, 100_000_000), Timespec64::new(30_000_000_001, 200_000_000)];\n}\n",
        width(100, Heuristics::Max),
    );
    check_options(
        b"fn f() {\n    let the_modes_of_a_terminal_that_a_program_can_change: [Mode; 2] = [0x2f0 /* old */,\n        0x3f0 /* new */];\n}\n",
        b"fn f() {\n    let the_modes_of_a_terminal_that_a_program_can_change: [Mode; 2] =\n        [0x2f0 /* old */, 0x3f0 /* new */];\n}\n",
        width(100, Heuristics::Default),
    );
}

/// At 120 columns the record width is 22: the fields of a rest pattern share one row inside the braces.
/// The targets come from pinned rustfmt. A record width fixed at 18 columns writes one field per row.
#[test]
fn rest_pattern_rows_follow_the_record_width() {
    let source = include_bytes!("fixtures/width/rest-pattern.rs");
    check_options(
        source,
        include_bytes!("fixtures/width/rest-pattern-120.rs"),
        width(120, Heuristics::Default),
    );
    check_options(
        source,
        include_bytes!("fixtures/width/rest-pattern-default.rs"),
        Options::new(StyleEdition::E2024),
    );
}

/// A stored width has two bytes, so a limit above 65,535 columns or below 10 has no `Width`.
#[test]
fn width_holds_only_supported_limits() {
    assert!(Width::new(9, Heuristics::Default).is_none());
    assert!(Width::new(65_536, Heuristics::Default).is_none());
    assert_eq!(Width::new(65_535, Heuristics::Max).map(Width::max_width), Some(65_535));
    assert_eq!(
        Some(Options::new(StyleEdition::E2021).width),
        Width::new(100, Heuristics::Default)
    );
}

/// Each width setting limits its own rows. Pinned rustfmt keeps `one.rs` with these limits, and writes `more.rs`
/// when each limit is one column lower. No two limits are equal, so a rule that reads the width of another row fails.
#[test]
fn each_width_setting_limits_its_own_rows() {
    let [one, more] = [
        include_bytes!("fixtures/row-widths/one.rs").as_slice(),
        include_bytes!("fixtures/row-widths/more.rs"),
    ];
    let options = |heuristics, less: usize| {
        let mut options = width(100, heuristics);
        for (row, columns) in [
            (Row::Call, 72),
            (Row::Array, 74),
            (Row::Attribute, 76),
            (Row::Record, 78),
            (Row::Variant, 80),
            (Row::Chain, 82),
            (Row::IfElse, 84),
            (Row::LetElse, 86),
        ] {
            options.width = options.width.with_row(row, columns - less);
        }
        options
    };
    check_options(one, one, options(Heuristics::Default, 0));
    check_options(one, more, options(Heuristics::Max, 1));

    // Rustfmt lowers a width above `max_width`.
    let narrow = width(60, Heuristics::Off).width.with_row(Row::Chain, 1000);
    assert_eq!([narrow.row(Row::Chain), narrow.row(Row::Call)], [Some(60), None]);
}

/// With `hard_tabs`, a tab stands for each indentation, and spaces align a text. Some limits of rustfmt count a tab as one
/// column, so a text of 89 columns stays on a row of 101. The targets come from the pinned rustfmt. A rule that wrote or
/// measured only spaces fails here.
#[test]
fn hard_tabs_writes_a_tab_for_each_indentation() {
    let source = include_bytes!("fixtures/hard-tabs/source.rs");
    let expected: [&[u8]; 2] = [
        include_bytes!("fixtures/hard-tabs/2021.rs"),
        include_bytes!("fixtures/hard-tabs/2024.rs"),
    ];
    for (style, expected) in STYLES.into_iter().zip(expected) {
        let options = Options {
            hard_tabs: true,
            ..Options::new(style)
        };
        check_options(source, expected, options);
    }
}

/// A type argument on its own row needs one more indentation. With eight columns, this type has less room there than on
/// one row, so the pinned rustfmt splits it. The measure of one row counted four columns.
#[test]
fn a_wide_indentation_leaves_less_room_in_a_nested_row() {
    let source = b"type Answer = Pin<Box<dyn Future<Output = Result<Vec<Address>, Error>> + Send>>;\n";
    let expected = b"type Answer = Pin<
        Box<dyn Future<Output = Result<Vec<Address>, Error>> + Send>,
>;
";
    let tab_spaces = TabSpaces::new(8).expect("supported size");
    let options = width(78, Heuristics::Default);
    check_options(source, expected, Options { tab_spaces, ..options });
}

/// Each rule that indents a row, or that compares a part with one indentation, reads `tab_spaces`. The targets come from
/// pinned rustfmt. A rule with a fixed number of four columns changes one of them.
#[test]
fn tab_spaces_sets_each_indentation() {
    let source = include_bytes!("fixtures/tab-spaces/source.rs");
    let check = |columns, style_edition, expected: &[u8]| {
        let tab_spaces = TabSpaces::new(columns).expect("supported size");
        let options = Options {
            tab_spaces,
            ..Options::new(style_edition)
        };
        check_options(source, expected, options);
    };
    check(2, StyleEdition::E2021, include_bytes!("fixtures/tab-spaces/2-2021.rs"));
    check(2, StyleEdition::E2024, include_bytes!("fixtures/tab-spaces/2-2024.rs"));
    check(8, StyleEdition::E2021, include_bytes!("fixtures/tab-spaces/8-2021.rs"));
    check(8, StyleEdition::E2024, include_bytes!("fixtures/tab-spaces/8-2024.rs"));
    assert_eq!(TabSpaces::new(0), None);
    assert_eq!(TabSpaces::new(17), None);
    assert_eq!(TabSpaces::new(4), Some(Options::new(StyleEdition::E2024).tab_spaces));
}

/// In style 2021, pinned rustfmt moves a comment behind the last statement of a block to its own row when the statement
/// ends behind `comment_width`. Its documentation names no effect without `wrap_comments`. With that key, only style 2021
/// gives new rows to a line comment behind a statement. With `normalize_comments`, style 2024 keeps a block comment
/// behind the last statement. The targets come from pinned rustfmt.
#[test]
fn comment_width_moves_a_comment_behind_a_statement() {
    let same =
        b"fn f() {\n    function_with_a_long_name(first_argument_of_the_call, second_argument_of_it, another); // comment\n}\n";
    let own =
        b"fn f() {\n    function_with_a_long_name(first_argument_of_the_call, second_argument_of_it, another);\n    // comment\n}\n";
    for (comment_width, style_edition, expected) in [
        (80, StyleEdition::E2021, own.as_slice()),
        (100, StyleEdition::E2021, same.as_slice()),
        (80, StyleEdition::E2024, same.as_slice()),
    ] {
        let options = Options {
            comment_width,
            ..Options::new(style_edition)
        };
        check_options(same, expected, options);
    }
    let long = "a(); // a comment that is longer than its columns";
    let rows = "a(); // a comment that is longer\n         // than its columns";
    let body = |a, b, c| format!("fn f() {{\n    {a}\n    b(); {b}\n    c(); {c}\n}}\n");
    for (style_edition, expected) in [
        (StyleEdition::E2021, body(rows, "// b", "// c")),
        (StyleEdition::E2024, body(long, "// b", "/* c */")),
    ] {
        let options = Options {
            comment_width: 40,
            wrap_comments: true,
            normalize_comments: true,
            ..Options::new(style_edition)
        };
        let source = body(long, "/* b */", "/* c */");
        check_options(source.as_bytes(), expected.as_bytes(), options);
    }
}

/// `format_strings` never changes the value of a string. Nightly rustfmt ends a row inside `\n`, so the program gets a
/// backslash and seven spaces. In its second pass it loses the spaces at the end of a string. It keeps the source of a
/// call with a link that does not fit. It gives a text of `indoc!` a row with fewer blanks, and that macro removes the
/// blanks that all rows of its source have. The expected rows follow the rule: a row ends behind the last space that fits,
/// else behind the last punctuation mark.
#[test]
fn format_strings_keeps_the_value_of_a_string() {
    let options = Options {
        format_strings: true,
        ..width(44, Heuristics::Default)
    };
    let rows = b"fn f() {\n    a!(\"\n            A text with rows that does not fit\n            b\n        \");\n}\n";
    check_options(rows, rows, options);
    for (text, rows) in [
        (
            "01234567890123456789,0123456789\\n01234567890123456789 end",
            "01234567890123456789,\\\n       0123456789\\n01234567890123456789 \\\n       end",
        ),
        (
            "0123456789 0123456789 0123456789          ",
            "0123456789 0123456789 \\\n       0123456789          ",
        ),
        (
            "0123456789 https://example.com/0123456789 0123456789",
            "0123456789 \\\n       https://example.com/0123456789 \\\n       0123456789",
        ),
    ] {
        let source = |text| format!("fn f() {{\n    a(\"{text}\");\n}}\n");
        check_options(source(text).as_bytes(), source(rows).as_bytes(), options);
    }
}

/// The keys for comments never change what the documentation shows, and a tool still finds its directive and its path.
/// Nightly rustfmt loses the line break, starts a list with `+ b`, joins the code of an item into its text, splits the
/// other code, the path and the directive, and writes `//// a`, which is no documentation. With `//! Title` it makes a
/// text of the code below it, because rustdoc then removes one blank from each row. It deletes the empty row between two
/// parts, which joins their paragraphs. It also formats the example in an example, without a bound. The expected rows come
/// from the rules of Markdown and of rustdoc.
#[test]
fn the_keys_for_comments_keep_the_meaning_of_a_text() {
    let code = "///   ```\n///   let a = a_function_with_a_long_name(b);\n///   ```\n";
    let item = |text: &str| format!("/// - An item with the code of an{text}example:\n{code}fn f() {{}}\n");
    let nested =
        |text: &str| format!("/// ```\n/// /// ```\n/// /// f( ) ;\n/// /// ```\n/// {text}\n/// ```\nfn f() {{}}\n");
    let same = [
        "/// Code:\n///\n///     let a = a_function_with_a_long_name(b);\nfn f() {}\n",
        "//@ compile-flags: -Z a-flag -Z another-flag\nfn f() {}\n",
        "// See src/a_module/another_module/a_function/name.rs and more\nfn f() {}\n",
        "//!Title\n//!\n//!    let a = a_function_with_a_long_name(b);\n",
        "/// A text\n///\n\n/// another text\n///\n#[doc = include_str!(\"a.md\")]\nfn f() {}\n",
        "/// A text\n///\n#[cfg_attr(docsrs, doc = \"another text\")]\nfn f() {}\n",
        "fn f(/* a */ b: u8) {}\n",
    ];
    let changed = [
        (
            "/// This row ends with a break and it is too long  \n/// for its columns.\nfn f() {}\n",
            "/// This row ends with a break and it is\n/// too long  \n/// for its columns.\nfn f() {}\n",
        ),
        (
            "/// The sum of a and b and c and d is a + b\nfn f() {}\n",
            "/// The sum of a and b and c and d is\n/// a + b\nfn f() {}\n",
        ),
        (
            "enum A {\n    /// > A quote that is too long for its columns\n    B,\n}\n",
            "enum A {\n    /// > A quote that is too long for\n    /// > its columns\n    B,\n}\n",
        ),
        (&item(" "), &item("\n///   ")),
        (&nested("fn  g( ) { }"), &nested("fn g() {}")),
        (
            "#[doc = \"/ a\"]\n#[doc = \" b\"]\nfn f() {}\n",
            "#[doc = \"/ a\"]\n/// b\nfn f() {}\n",
        ),
    ];
    let default = Options::new(StyleEdition::E2024);
    let options = Options {
        comment_width: 40,
        wrap_comments: true,
        normalize_comments: true,
        normalize_doc_attributes: true,
        format_code_in_doc_comments: Some(default.width),
        ..default
    };
    for (source, expected) in same.map(|text| (text, text)).into_iter().chain(changed) {
        check_options(source.as_bytes(), expected.as_bytes(), options);
    }
}

/// Each option of stable rustfmt works, and so do the options of nightly rustfmt that a published project sets. Before,
/// the native engine refused a project with one of these values, or it ignored the value. The targets are the second pass
/// of pinned rustfmt with the option, except that an unqualified vector macro keeps its original tokens.
#[test]
fn each_option_of_a_stable_toolchain_gives_the_layout_of_rustfmt() {
    macro_rules! case {
        ($key:literal, $value:literal, $name:literal) => {
            (
                $key,
                $value,
                include_bytes!(concat!("fixtures/settings/", $name, ".rs")).as_slice(),
                include_bytes!(concat!("fixtures/settings/", $name, "-", $value, ".rs")).as_slice(),
            )
        };
    }
    for (key, name, source, target) in [
        case!("fn_params_layout", "Compressed", "params"),
        case!("fn_params_layout", "Vertical", "params"),
        case!("reorder_imports", "false", "imports"),
        case!("imports_granularity", "Crate", "granularity"),
        case!("imports_granularity", "Module", "granularity"),
        case!("imports_granularity", "Item", "granularity"),
        case!("imports_granularity", "One", "granularity"),
        case!("group_imports", "StdExternalCrate", "groups"),
        case!("group_imports", "One", "groups"),
        case!("force_explicit_abi", "false", "abi"),
        case!("remove_nested_parens", "false", "parens"),
        case!("hex_literal_case", "Upper", "hex"),
        case!("hex_literal_case", "Lower", "hex"),
        case!("short_array_element_width_threshold", "3", "array"),
        case!("match_arm_leading_pipes", "Always", "pipes"),
        case!("match_arm_leading_pipes", "Preserve", "pipes"),
        case!("match_arm_leading_pipes", "Never", "pipes"),
        case!("max_width", "800", "wide"),
        case!("binop_separator", "Back", "binop"),
        case!("match_arm_blocks", "false", "arms"),
        case!("force_multiline_blocks", "true", "arms"),
        case!("trailing_semicolon", "false", "semicolon"),
        case!("overflow_delimited_expr", "true", "overflow"),
        case!("condense_wildcard_suffixes", "true", "wildcards"),
        case!("reorder_impl_items", "true", "impl"),
        case!("wrap_comments", "true", "wrap"),
        case!("normalize_comments", "true", "normalize"),
        case!("format_code_in_doc_comments", "true", "doc-code"),
        case!("normalize_doc_attributes", "true", "doc-attributes"),
        case!("format_strings", "true", "strings"),
        case!("imports_layout", "Vertical", "layout"),
        case!("imports_layout", "Horizontal", "layout"),
        case!("imports_layout", "HorizontalVertical", "layout"),
        case!("imports_indent", "Visual", "layout"),
        case!("blank_lines_upper_bound", "2", "blanks"),
        case!("blank_lines_lower_bound", "1", "blanks"),
        case!("fn_single_line", "true", "one-row-fn"),
        case!("where_single_line", "true", "one-row-where"),
        case!("empty_item_single_line", "false", "empty"),
        case!("brace_style", "AlwaysNextLine", "brace"),
        case!("brace_style", "PreferSameLine", "brace"),
        case!("control_brace_style", "AlwaysNextLine", "control"),
        case!("control_brace_style", "ClosingNextLine", "control"),
        case!("trailing_comma", "Always", "comma"),
        case!("trailing_comma", "Never", "comma"),
        case!("space_before_colon", "true", "colon"),
        case!("space_after_colon", "false", "colon"),
        case!("spaces_around_ranges", "true", "range"),
        case!("type_punctuation_density", "Compressed", "density"),
        case!("enum_discrim_align_threshold", "20", "discrim"),
        case!("struct_field_align_threshold", "20", "fields"),
        case!("struct_lit_single_line", "false", "record"),
        case!("inline_attribute_width", "80", "inline"),
        case!("combine_control_expr", "false", "combine"),
        case!("float_literal_trailing_zero", "Always", "float"),
        case!("float_literal_trailing_zero", "IfNoPostfix", "float"),
        case!("float_literal_trailing_zero", "Never", "float"),
        case!("match_arm_indent", "false", "unindent"),
        case!("format_macro_bodies", "false", "bodies"),
    ] {
        let value = match name.parse() {
            Ok(number) => Value::Number(number),
            Err(_) if matches!(name, "false" | "true") => Value::Flag(name == "true"),
            Err(_) => Value::Text(name),
        };
        for style in STYLES {
            let mut settings = Settings::new(false);
            settings.set(key, value).expect("a supported value");
            settings
                .set("fn_call_width", Value::Number(800))
                .expect("a supported value");
            let mut options = settings.options(Edition::E2021);
            options.style_edition = style;
            check_layout(source, target, Edition::E2021, options);
        }
    }
}

/// Rustfmt loses code or writes an error in the first three cases. It moves a comment in the fourth one and needs two runs
/// for the fifth. Then it counts an attribute or bytes as a name, parts an item from its documentation, for which Clippy
/// has a lint, and changes the input of a macro that can read its tokens.
#[test]
fn a_layout_option_keeps_the_program_and_the_place_of_a_text() {
    use Value::{Flag, Number, Text};
    for (keys, source, expected) in [
        (
            &[("where_single_line", Flag(true))][..],
            "fn f<T>()\nwhere\n    // a\n    T: B,\n{\n    c()\n}\n",
            "fn f<T>()\nwhere\n    // a\n    T: B,\n{\n    c()\n}\n",
        ),
        // https://github.com/rust-lang/rustfmt/issues/6379
        (
            &[("imports_indent", Text("Visual"))],
            "use a::{\n    b, // c\n    d, // e\n};\n",
            "use a::{b, // c\n        d  // e\n};\n",
        ),
        // https://github.com/rust-lang/rustfmt/issues/6470
        (
            &[("space_after_colon", Flag(false))],
            "fn f(a: ::b::C, d: E) {\n    let g: ::b::C = a;\n}\n",
            "fn f(a: ::b::C, d:E) {\n    let g: ::b::C = a;\n}\n",
        ),
        // https://github.com/rust-lang/rustfmt/issues/6347
        (
            &[("trailing_comma", Text("Never"))],
            "enum A {\n    B, // C\n    D,\n    // E\n}\n",
            "enum A {\n    B, // C\n    D\n    // E\n}\n",
        ),
        // https://github.com/rust-lang/rustfmt/issues/6096
        (
            &[
                ("struct_field_align_threshold", Number(20)),
                ("use_field_init_shorthand", Flag(true)),
            ],
            "fn f() {\n    A {\n        first: first,\n        a_second: b,\n        third: c,\n    }\n}\n",
            "fn f() {\n    A {\n        first,\n        a_second: b,\n        third: c,\n    }\n}\n",
        ),
        // https://github.com/rust-lang/rustfmt/issues/7203
        (
            &[("struct_field_align_threshold", Number(20))],
            "fn f() {\n    A {\n        b: 1,\n        #[cfg(feature = \"c\")]\n        long: 2,\n    }\n}\n",
            "fn f() {\n    A {\n        b:    1,\n        #[cfg(feature = \"c\")]\n        long: 2,\n    }\n}\n",
        ),
        (
            &[("enum_discrim_align_threshold", Number(20))],
            "enum A {\n    Äö = 1,\n    Bcd = 2,\n}\n",
            "enum A {\n    Äö  = 1,\n    Bcd = 2,\n}\n",
        ),
        (
            &[("blank_lines_lower_bound", Number(1))],
            "/// A\nstruct A;\nimpl B {\n    #[c]\n    fn d() { e(unsafe { f }) }\n    /// G\n    fn g() {}\n}\n",
            "/// A\nstruct A;\n\nimpl B {\n    #[c]\n    fn d() {\n\n        e(unsafe { f })\n    }\n\n    /// G\n    fn g() {}\n}\n",
        ),
        (
            &[("float_literal_trailing_zero", Text("Always"))],
            "fn f() {\n    a!(1., 2f32);\n    println!(\"{}\", 1.);\n}\n",
            "fn f() {\n    a!(1., 2f32);\n    println!(\"{}\", 1.0);\n}\n",
        ),
    ] {
        let mut settings = Settings::new(false);
        for (key, value) in keys {
            settings.set(key, *value).expect("a supported value");
        }
        for style in STYLES {
            let mut options = settings.options(Edition::E2018);
            options.style_edition = style;
            check_layout(source.as_bytes(), expected.as_bytes(), Edition::E2018, options);
        }
    }
}

/// No import, name or comment gets lost, and a comment stays with its import. Nightly rustfmt changes the program or
/// moves the comment in each case. Only the two cases with an equal import and with a crate give its bytes.
#[test]
fn joined_imports_keep_each_name_and_comment() {
    use GroupImports::{Preserve as Groups, StdExternalCrate};
    use ImportsGranularity::{Crate, Item, Module, One, Preserve};
    for (imports_granularity, group_imports, edition, source, expected) in [
        // The same path with another attribute or visibility is another import.
        (
            Item,
            Groups,
            Edition::E2021,
            "#[cfg(unix)]\nuse a::{b, c};\n#[cfg(windows)]\nuse a::b;\n#[cfg(windows)]\npub use a::b;\n",
            "#[cfg(unix)]\nuse a::b;\n#[cfg(windows)]\nuse a::b;\n#[cfg(windows)]\npub use a::b;\n#[cfg(unix)]\nuse a::c;\n",
        ),
        // A name can have more than one new name.
        (
            One,
            Groups,
            Edition::E2021,
            "use a::b as d;\nuse a::b as c;\nuse a::b;\nuse e as f;\nuse e as g;\n",
            "use {\n    a::{b as d, b as c, b},\n    e as f, e as g,\n};\n",
        ),
        // `vec` is also a macro, and `vec::{self}` does not import it.
        (
            One,
            Groups,
            Edition::E2021,
            "use alloc::vec::Vec;\nuse alloc::vec;\nuse alloc::vec::IntoIter;\nuse alloc::format;\n",
            "use alloc::{\n    format, vec,\n    vec::{IntoIter, Vec},\n};\n",
        ),
        // One name is a crate since Rust 2018, or a macro of the file. In Rust 2015 it can be each item of the crate.
        (
            Module,
            Groups,
            Edition::E2018,
            "use log;\nuse log::Level;\n",
            "use log::{self, Level};\n",
        ),
        (
            Crate,
            Groups,
            Edition::E2018,
            "macro_rules! log {\n    () => {};\n}\nuse log;\nuse log::{Level, Log};\n",
            "macro_rules! log {\n    () => {};\n}\nuse log;\nuse log::{Level, Log};\n",
        ),
        (
            One,
            Groups,
            Edition::E2015,
            "use log;\nuse log::Level;\n",
            "use {log, log::Level};\n",
        ),
        // An equal import has no effect.
        (Crate, Groups, Edition::E2021, "use a::*;\nuse a::*;\n", "use a::*;\n"),
        // An empty import can start a lint.
        (
            Crate,
            Groups,
            Edition::E2021,
            "use a::{};\nuse a::c;\nuse a::b;\n",
            "use a::{};\nuse a::{b, c};\n",
        ),
        // A comment has no place in a new import, or it stands behind the last import that joins another one.
        (
            Item,
            Groups,
            Edition::E2021,
            "#[a] // why\nuse b::{c, d};\nuse e /* f */ ::{g, h};\n",
            "#[a] // why\nuse b::{c, d};\nuse e /* f */ ::{g, h};\n",
        ),
        (
            Crate,
            Groups,
            Edition::E2021,
            "use a::c;\nuse b::d;\nuse a::e; // e\n",
            "use a::c;\nuse a::e; // e\nuse b::d;\n",
        ),
        (
            Preserve,
            StdExternalCrate,
            Edition::E2021,
            "use crate::a;\n\nuse std::b; // b\n",
            "use std::b; // b\n\nuse crate::a;\n",
        ),
    ] {
        for style in STYLES {
            let options = Options {
                imports_granularity,
                group_imports,
                ..Options::new(style)
            };
            check_layout(source.as_bytes(), expected.as_bytes(), edition, options);
        }
    }
}

/// A file can import `vec!` in a different scope from a call. Splitting the import must never change the tokens
/// that a parent macro receives. The original call has no final comma.
#[test]
fn regrouping_imports_keeps_the_tokens_of_a_vector_macro() {
    let call = "fn f() {
    let x = vec![aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa(1), bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb(2), ccccccccccccccccc(3)];
}
";
    let rows = "fn f() {
    let x = vec![
        aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa(1),
        bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb(2),
        ccccccccccccccccc(3)";
    for (imports_granularity, source, target) in [
        (
            ImportsGranularity::Preserve,
            "use {alloc::{vec, vec::Vec}, b::c};",
            "use {\n    alloc::{vec, vec::Vec},\n    b::c,\n};",
        ),
        (
            ImportsGranularity::Module,
            "use {alloc::{vec, vec::Vec}, b::c};",
            "use alloc::vec;\nuse alloc::vec::Vec;\nuse b::c;",
        ),
        // A parent file can define vec! with distinct arms for ($a:expr, $b:expr, $c:expr) and the same list with a comma.
        (ImportsGranularity::Preserve, "mod child;", "mod child;"),
        // Another crate can have a macro with the same name.
        (
            ImportsGranularity::Module,
            "use {alloc::{b, c}, self::{alloc::vec}};",
            "use self::alloc::vec;\nuse alloc::{b, c};",
        ),
    ] {
        for style in STYLES {
            let options = Options {
                imports_granularity,
                ..Options::new(style)
            };
            let (source, target) = (format!("{source}\n{call}"), format!("{target}\n{rows}\n    ];\n}}\n"));
            check_layout(source.as_bytes(), target.as_bytes(), Edition::E2021, options);
        }
    }
}

/// The comment of the first import stays in front of the group, so rustfmt joins that import only in its next format.
/// It needs three formats for this source, and more comments kept the source of a published file. One format gives the
/// last result here. The target comes from pinned rustfmt.
#[test]
fn imports_behind_comments_join_in_one_format() {
    let source = b"// The header.
use a::b;
// About c.
use a::c;
use a::d;
// About e.
use a::e;
use f::g;
// The end.
";
    let target = b"// The header.
// About c.
// About e.
use a::{b, c, d, e};
use f::g;
// The end.
";
    for style in STYLES {
        let options = Options {
            imports_granularity: ImportsGranularity::Crate,
            group_imports: GroupImports::StdExternalCrate,
            ..Options::new(style)
        };
        check_layout(source, target, Edition::E2021, options);
    }
}

/// A pattern with short wildcards and a sorted implementation keep the program and its comments. Nightly rustfmt writes a
/// second `..`, which is an error. It loses the comment between two wildcards, and it moves the comment of an item to the
/// item below. It also changes the input of a macro, which the macro can read.
#[test]
fn short_wildcards_and_sorted_items_keep_the_program() {
    let source = b"fn f() {
    let (.., _, _) = a;
    let (b, _, /* why */ _) = c;
    let d = matches!(e, (_, _));
}
impl S {
    fn g() {} // about g
    const H: u8 = 1; // about H
    const I: u8 = 1;
}
macro_rules! m {
    ($t:ty) => {
        impl $t {
            fn g() {}
            const H: u8 = 1;
        }
    };
}
";
    let items = b"    fn g() {} // about g
    const H: u8 = 1; // about H
    const I: u8 = 1;
";
    let sorted = b"    const H: u8 = 1; // about H
    const I: u8 = 1;

    fn g() {} // about g
";
    let at = source.windows(items.len()).position(|w| w == items).expect("the items");
    let mut expected = source.to_vec();
    expected.splice(at..at + items.len(), sorted.iter().copied());
    for style in STYLES {
        let options = Options {
            condense_wildcard_suffixes: true,
            reorder_impl_items: true,
            ..Options::new(style)
        };
        check_layout(source, &expected, Edition::E2021, options);
    }
}

/// The body of a macro definition is Rust, so its imports join too. `$crate` then stands less often, and the definition
/// kept its source because of that. The target comes from pinned rustfmt.
#[test]
fn imports_in_a_macro_definition_join() {
    let source = b"macro_rules! m {
    ($a:ident) => {
        use $crate::{d::e, c};
        use $crate::b;
        fn f() {
            use $a::{h, g};
            use $a::i;
        }
    };
}
";
    let expected = b"macro_rules! m {
    ($a:ident) => {
        use $crate::{b, c, d::e};
        fn f() {
            use $a::{g, h, i};
        }
    };
}
";
    let options = Options {
        imports_granularity: ImportsGranularity::Crate,
        ..Options::new(StyleEdition::E2024)
    };
    check_options(source, expected, options);
}

/// A `$` can touch the word in front of it. Such a macro definition keeps its source, because its body has another meaning
/// without the `$`. Joined imports hid the lost `$` once. Outside a definition, the parser accepts a name with a `$` as a
/// pattern, and the layout was `let $::a = 1;`. Both came back as a changed program.
#[test]
fn a_dollar_sign_can_touch_a_word() {
    let options = Options {
        imports_granularity: ImportsGranularity::Crate,
        ..Options::new(StyleEdition::E2024)
    };
    let source = b"macro_rules! m { ($a:ident) => { use$a::b; use c::{d, e}; use c::f; }; }\n";
    check_options(source, source, options);
    check_options(b"fn f() { let$a = 1; }\n", b"fn f() {\n    let $a = 1;\n}\n", options);
}

/// A short source can name a long path many times. An import with more than 64 names in a path stays as it is, and so
/// does a group whose paths have more than 4 MiB. Each would need far more memory than its source.
#[test]
fn imports_with_too_many_names_stay() {
    let path = |count, name: &str| vec![name; count].join("::");
    let names = |count| (0..count).map(|i| format!("a{i}")).collect::<Vec<_>>().join(", ");
    let options = Options {
        width: Width::new(60_000, Heuristics::Default).expect("supported width"),
        imports_granularity: ImportsGranularity::Item,
        ..Options::new(StyleEdition::E2024)
    };
    let long = "n".repeat(60);
    for (front, count, splits) in [
        (path(63, "p"), 2, true),
        (path(64, "p"), 2, false),
        (path(60, &long), 1_100, true),
        (path(60, &long), 1_200, false),
    ] {
        let source = format!("use {front}::{{{}}};\n", names(count));
        let expected = if splits {
            let mut rows: Vec<_> = (0..count).map(|i| format!("use {front}::a{i};\n")).collect();
            rows.sort_by_key(String::len);
            rows.concat()
        } else {
            source.clone()
        };
        check_layout(source.as_bytes(), expected.as_bytes(), Edition::E2021, options);
    }
}

/// `disable_all_formatting` returns each source, also one that is no Rust.
#[test]
fn disabled_formatting_returns_the_source() {
    let options = Options {
        disable_all_formatting: true,
        ..Options::new(StyleEdition::E2024)
    };
    let tree = parse(b"fn  f( {", Edition::E2024);
    assert!(matches!(layout(&tree, options), Cow::Borrowed(b"fn  f( {")));
}

/// `format_generated_files = false` returns a source with `@generated` in one of its first rows. Rustfmt formats the text of
/// an editor also then: https://github.com/rust-lang/rustfmt/issues/6620
#[test]
fn a_generated_file_keeps_its_source() {
    let source = b"// a\n\n// @generated\nfn  f() {}\n";
    for (rows, expected) in [(3, source.as_slice()), (2, b"// a\n\n// @generated\nfn f() {}\n")] {
        let mut settings = Settings::new(false);
        for (key, value) in [
            ("format_generated_files", Value::Flag(false)),
            ("generated_marker_line_search_limit", Value::Number(rows)),
        ] {
            settings.set(key, value).expect("a supported value");
        }
        check_layout(source, expected, Edition::E2021, settings.options(Edition::E2021));
    }
}

/// `match_block_trailing_comma` writes a comma behind each arm with a block, also when the block is new. The target comes
/// from pinned rustfmt.
#[test]
fn match_block_trailing_comma_follows_each_block() {
    let source = include_bytes!("fixtures/match-block-comma/setting-source.rs");
    let expected = include_bytes!("fixtures/match-block-comma/setting.rs");
    let options = Options {
        match_block_trailing_comma: true,
        ..Options::new(StyleEdition::E2024)
    };
    check_options(source, expected, options);
}

/// With `merge_derives = false`, rustfmt gives a derive list the layout and the width of another attribute. The target
/// comes from pinned rustfmt. The layout of the default would change each long list of such a project.
#[test]
fn derive_lists_have_the_layout_of_attributes_without_merge_derives() {
    let source =
        b"#[derive(Clone, Copy)]\n#[derive(::std::clone::Clone, ::std::cmp::PartialEq, ::std::default::Default, ::std::fmt::Debug)]\nstruct S;\n";
    let expected =
        b"#[derive(Clone, Copy)]\n#[derive(\n    ::std::clone::Clone,\n    ::std::cmp::PartialEq,\n    ::std::default::Default,\n    ::std::fmt::Debug\n)]\nstruct S;\n";
    let options = Options {
        merge_derives: false,
        ..Options::new(StyleEdition::E2024)
    };
    check_options(source, expected, options);
}

/// `use_field_init_shorthand` shortens `a: a` in a record expression, also in a macro definition. The targets come from
/// pinned rustfmt, except for `$b`, which can be the index `0`. A guard counted the names of a definition, so the
/// definition kept its source.
#[test]
fn field_shorthand_shortens_the_field_of_a_record() {
    let options = Options {
        use_field_init_shorthand: true,
        ..Options::new(StyleEdition::E2024)
    };
    for (source, expected) in [
        ("S { a: a, b: b.c };", "S { a, b: b.c };"),
        ("S { 0: 0, d: (d) };", "S { 0: 0, d: (d) };"),
        ("S { r#type: r#type, ..b };", "S { r#type, ..b };"),
        ("S { a: a::<u8> };", "S { a: a::<u8> };"),
        ("S { b: self::b };", "S { b: self::b };"),
        (
            "let S { a: a } = vec![S { a: a }];",
            "let S { a: a } = vec![S { a: a }];",
        ),
        (
            "let S { a: a } = std::vec![S { a: a }];",
            "let S { a: a } = std::vec![S { a }];",
        ),
        ("m!(S { a: a });", "m!(S { a: a });"),
        ("S { a: /* one */ a };", "S { a: /* one */ a };"),
    ] {
        let [source, expected] = [source, expected].map(|s| format!("fn f() {{\n    {s}\n}}\n"));
        check_options(source.as_bytes(), expected.as_bytes(), options);
    }
    let long = b"fn f() {\n    S { a: a, b: b.c };\n}\n";
    check_options(long, long, Options::new(StyleEdition::E2024));
    let definition = "macro_rules! m {\n    ($a:ident, $b:tt) => {\n        S { $a: $a, $b: $b, c: c }\n    };\n}\n";
    let expected = "macro_rules! m {\n    ($a:ident, $b:tt) => {\n        S { $a, $b: $b, c }\n    };\n}\n";
    check_options(definition.as_bytes(), expected.as_bytes(), options);
}

/// A macro body behind the arrow stands at the indentation of its rule. The engine took the last row of the matcher for
/// it. A call that keeps its source then lost its indentation, and with two columns the file had no stable layout.
#[test]
fn a_macro_body_ignores_the_indentation_of_its_matcher() {
    let source = b"macro_rules! m {
    ($a:expr,
            $f:ident) => {{
        prefixed_extern! {
            fn $f(
                a: *const Limb,
            )
        }
    }};
}
";
    let two = b"macro_rules! m {
  ($a:expr,
            $f:ident) => {{
    prefixed_extern! {
        fn $f(
            a: *const Limb,
        )
    }
  }};
}
";
    let options = Options::new(StyleEdition::E2024);
    check_options(source, source, options);
    let tab_spaces = TabSpaces::new(2).expect("supported size");
    check_options(source, two, Options { tab_spaces, ..options });
}

/// Rustfmt searches a comment in front of `where` behind the parameters. It then writes the bounds a second time, which
/// is no Rust, and deletes the comment of `Third`. The engine did the same and declined the file.
#[test]
fn comments_in_the_bounds_of_an_associated_type_stay() {
    let source = b"trait A {
    type First<'a>: // one
Iterator<Item = Entity>
    where
        Self: 'a;
    type Second<'a>: Iterator<Item = Entity> // two
    where Self: 'a;
    type Third: /* three */ Iterator;
}
";
    let expected = b"trait A {
    type First<'a>: // one
        Iterator<Item = Entity>
    where
        Self: 'a;
    type Second<'a>: Iterator<Item = Entity>
    // two
    where
        Self: 'a;
    type Third: /* three */ Iterator;
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// `newline_style` selects the line ends between tokens. A token keeps its bytes, so the comment keeps `\r\n`. A string
/// with new rows gets the line ends of the file.
#[test]
fn newline_style_sets_line_ends_between_tokens() {
    let windows = b"fn f() {\r\n    /* a\r\n    b */\r\n    g();\r\n}\r\n";
    let unix = b"fn f() {\n    /* a\r\n    b */\n    g();\n}\n";
    let style = |newline_style| Options {
        newline_style,
        ..Options::new(StyleEdition::E2024)
    };
    check_options(windows, unix, style(NewlineStyle::Unix));
    check_options(unix, windows, style(NewlineStyle::Windows));
    check_options(windows, windows, style(NewlineStyle::Auto));
    let one = b"const A: &str = \"0123456789 0123456789 012345\";\r\n";
    let two = b"const A: &str = \"0123456789 \\\r\n                 0123456789 \\\r\n                 012345\";\r\n";
    let options = Options {
        format_strings: true,
        ..width(30, Heuristics::Default)
    };
    check_options(one, two, options);
}

/// `Auto` takes the first line end between two tokens. It took the first one of the file: the layout removed it, and the
/// next run found the line end of the string.
#[test]
fn automatic_line_ends_ignore_the_line_ends_of_a_token() {
    let source = b"const A: &str =\n    \"a\r\nb\";\n";
    let expected = b"const A: &str = \"a\r\nb\";\n";
    check_options(source, expected, Options::new(StyleEdition::E2024));
    let comment = b"/* a\r\nb */\nconst A: u8 = 1;\n";
    check_options(comment, comment, Options::new(StyleEdition::E2024));
}

/// No operator contains `?`, so a chain in a macro can start a row behind it, as in rustfmt. The chain stayed on one
/// row when no space stood behind the mark. The targets are the pinned rustfmt output.
#[test]
fn macro_chains_break_behind_a_try() {
    for name in ["matches", "other"] {
        let joint = format!(
            "fn f() {{\n    let x = {name}!(store.concurrent_state_mut_with_a_much_longer_name_for_this_example()?.get_mut(identifier)?.read, ReadState::Dropped);\n}}\n"
        );
        let target = format!(
            "fn f() {{\n    let x = {name}!(\n        store\n            .concurrent_state_mut_with_a_much_longer_name_for_this_example()?\n            .get_mut(identifier)?\n            .read,\n        ReadState::Dropped\n    );\n}}\n"
        );
        check_options(joint.as_bytes(), target.as_bytes(), Options::new(StyleEdition::E2024));
    }
    let spaced =
        b"fn f(&self) -> Result<()> {\n    debug_assert!(self.index(drc_ref(&gc_ref))? .is_in_over_approximated_stack_roots(), \"roots\");\n    Ok(())\n}\n";
    let target =
        b"fn f(&self) -> Result<()> {\n    debug_assert!(\n        self.index(drc_ref(&gc_ref))?\n            .is_in_over_approximated_stack_roots(),\n        \"roots\"\n    );\n    Ok(())\n}\n";
    check_options(spaced, target, Options::new(StyleEdition::E2024));
}

/// A chain whose root is in parentheses that span rows puts each method on its own row (`is_block_expr` of rustfmt).
/// The row starts at the indentation of the parentheses when they hold a call or a method, and one level deeper when a
/// try ends in an await. Before, the first method stayed on the closing row: `.flatten()).count()`.
/// The target is the pinned rustfmt output for the formatted and the joined spelling.
#[test]
fn methods_after_multiline_parentheses_start_rows() {
    let target = br##"fn f1() {
    let records = (fs::read_dir(scratch.dir.join("store/results-v13"))
        .into_iter()
        .flatten())
    .count();
    (solution
        .records()
        .chunk_by(|a, b| a.candidate().name == b.candidate().name))
    .any(|run| {
        let name = names.text(run[0].candidate().name);
        run.len() > 1 && addition.names.iter().any(|added| added == name)
    })
}
fn f2() {
    for set in sets.into_iter().filter(|_| !self.root.deps) {
        (self.cases(
            draft,
            set,
            edition,
            (&mut crates, &mut replaced, &mut errors),
            &mut skipped,
        ))
        .await?;
    }
}
fn f3() {
    for target in &policy.targets {
        let mut facts = (*cx
            .get::<toolchain::Target>(&(selection.clone(), target.clone(), None))
            .await?)
            .clone();
    }
    Runtime::new().unwrap().run(async |runtime| {
        let mut engine = engine(runtime, store, dist);
        (*engine
            .get::<Sysroot>(runtime, &keyed(store, components.to_vec()))
            .await
            .unwrap())
        .clone()
    })
}
"##;
    let joined =
        br##"fn f1() { let records = (fs::read_dir(scratch.dir.join("store/results-v13")) .into_iter() .flatten()) .count(); (solution .records() .chunk_by(|a, b| a.candidate().name == b.candidate().name)) .any(|run| { let name = names.text(run[0].candidate().name); run.len() > 1 && addition.names.iter().any(|added| added == name) }) } fn f2() { for set in sets.into_iter().filter(|_| !self.root.deps) { (self.cases( draft, set, edition, (&mut crates, &mut replaced, &mut errors), &mut skipped, )) .await?; } } fn f3() { for target in &policy.targets { let mut facts = (*cx .get::<toolchain::Target>(&(selection.clone(), target.clone(), None)) .await?) .clone(); } Runtime::new().unwrap().run(async |runtime| { let mut engine = engine(runtime, store, dist); (*engine .get::<Sysroot>(runtime, &keyed(store, components.to_vec())) .await .unwrap()) .clone() }) } 
"##;
    check_options(target, target, Options::new(StyleEdition::E2024));
    check_options(joined, target, Options::new(StyleEdition::E2024));
}

/// A guard stays beside a pattern wider than an indent only when it takes one row (`rewrite_guard` of rustfmt).
/// A guard inside the line limit can still take more rows: here the `matches!` arguments pass the call width at 120
/// columns, and the chains pass the chain width. Before, such a guard stayed on the pattern row with `=> {` after it.
/// A guard that takes one row stays. The targets are the pinned rustfmt output for the formatted and joined spellings.
#[test]
fn a_guard_that_takes_more_rows_starts_below_its_pattern() {
    let wide = br##"fn f() {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(false);
        }
        Err(error) => return Err(error),
    };
}
"##;
    let wide_joined =
        br##"fn f() { let entries = match std::fs::read_dir(dir) { Ok(entries) => entries, Err(error) if matches!( error.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory ) => { return Ok(false); } Err(error) => return Err(error), }; } 
"##;
    check_options(wide, wide, width(120, Heuristics::Default));
    check_options(wide_joined, wide, width(120, Heuristics::Default));
    let tall = br##"fn g() {
    match file {
        Some(file)
            if file
                .candidates
                .iter()
                .all(|v| !patch.accepts(requirement, Some(&v.version))) =>
        {
            "the version requirement excludes the replacement"
        }
        Ok(current)
            if previous
                .and_then(|r| r.split_once('\n'))
                .is_some_and(|(_, n)| n == current) => {}
        Err(error)
            if error.kind() == ErrorKind::NotFound
                && match results.metadata() {
                    Ok(file) => file.len() == 0,
                    Err(error) if error.kind() == ErrorKind::NotFound => true,
                    Err(error) => return Err(named(&results)(error)),
                } =>
        {
            write(&identity_path, &fingerprint)?
        }
        Ok(x) if x => {}
    }
}
fn h() {
    match self {
        Segment::Symbolic(s, w) => write!(f, "{s}:{w}"),
        Segment::Constant(c, w) if w % 4 == 0 => {
            write!(f, "0x{c:0>nibbles$x}", nibbles = w / 4)
        }
    }
}
"##;
    let tall_joined =
        br##"fn g() { match file { Some(file) if file .candidates .iter() .all(|v| !patch.accepts(requirement, Some(&v.version))) => { "the version requirement excludes the replacement" } Ok(current) if previous .and_then(|r| r.split_once('\n')) .is_some_and(|(_, n)| n == current) => {} Err(error) if error.kind() == ErrorKind::NotFound && match results.metadata() { Ok(file) => file.len() == 0, Err(error) if error.kind() == ErrorKind::NotFound => true, Err(error) => return Err(named(&results)(error)), } => { write(&identity_path, &fingerprint)? } Ok(x) if x => {} } } fn h() { match self { Segment::Symbolic(s, w) => write!(f, "{s}:{w}"), Segment::Constant(c, w) if w % 4 == 0 => { write!(f, "0x{c:0>nibbles$x}", nibbles = w / 4) } } } 
"##;
    check_options(tall, tall, Options::new(StyleEdition::E2024));
    check_options(tall_joined, tall, Options::new(StyleEdition::E2024));
}

/// An unsafe block with one expression and an empty closure body take one row in a condition
/// (`rewrite_single_line_block` of rustfmt), so a condition that fits stays on the `if` row.
/// Before, any block in an operand of `&&` or `||` split the condition into one row per operand.
/// The targets are the pinned rustfmt output at 100 and 120 columns for the joined spelling.
#[test]
fn a_condition_with_a_one_row_block_stays_on_one_row() {
    let joined =
        br##"fn f() { if !whole || flags & !(CLOCK | ENTROPY | UNVERIFIED | UNSAMPLED | places) != 0 || !each(events, |_, _| {}) { return 2; } if dirfd >= 0 && result == 0 && (path.is_null() || unsafe { *path == 0 }) { descriptor_metadata(dirfd, open, (buffer, at), result); } if reads && let Some(mapped) = unsafe { self.serve(object) } { let other = 1; } } 
"##;
    let target = br##"fn f() {
    if !whole
        || flags & !(CLOCK | ENTROPY | UNVERIFIED | UNSAMPLED | places) != 0
        || !each(events, |_, _| {})
    {
        return 2;
    }
    if dirfd >= 0 && result == 0 && (path.is_null() || unsafe { *path == 0 }) {
        descriptor_metadata(dirfd, open, (buffer, at), result);
    }
    if reads && let Some(mapped) = unsafe { self.serve(object) } {
        let other = 1;
    }
}
"##;
    let wide = br##"fn f() {
    if !whole || flags & !(CLOCK | ENTROPY | UNVERIFIED | UNSAMPLED | places) != 0 || !each(events, |_, _| {}) {
        return 2;
    }
    if dirfd >= 0 && result == 0 && (path.is_null() || unsafe { *path == 0 }) {
        descriptor_metadata(dirfd, open, (buffer, at), result);
    }
    if reads && let Some(mapped) = unsafe { self.serve(object) } {
        let other = 1;
    }
}
"##;
    check_options(joined, target, Options::new(StyleEdition::E2024));
    check_options(target, target, Options::new(StyleEdition::E2024));
    check_options(joined, wide, width(120, Heuristics::Default));
}

/// A value moves below its binding only when that saves rows (`choose_rhs` of rustfmt). At 120 columns a call whose
/// final callback header passes the call width, and an array past the array width, stay vertical below the binding
/// too, so they stay beside it. Before, both moved below the binding. The target is the pinned rustfmt output for the
/// formatted and the joined spelling.
#[test]
fn a_value_that_stays_vertical_keeps_its_binding_row() {
    let target = br##"async fn f() {
    let (slot, copy, (captured, linked)) = copied(
        runtime,
        session,
        (root, &store, DraftSources::default()),
        move |copy, real, sources| {
            for file in &captured {
                write_copy((copy, real), &saved, &file.relative, file.bytes.as_deref())?;
            }
            Ok((captured, sources.linked))
        },
    )
    .await?;
    let defaults = [
        "/Applications/Xcode.app/Contents/Developer",
        "/Library/Developer/CommandLineTools",
    ]
    .map(PathBuf::from);
    let relative = run(
        context,
        &spec("sh", &[]),
        &context.tokens().acquire().await.unwrap(),
        std::future::pending(),
        |_| {},
    )
    .await
    .unwrap_err();
}
"##;
    let joined =
        br##"async fn f() { let (slot, copy, (captured, linked)) = copied( runtime, session, (root, &store, DraftSources::default()), move |copy, real, sources| { for file in &captured { write_copy((copy, real), &saved, &file.relative, file.bytes.as_deref())?; } Ok((captured, sources.linked)) }, ) .await?; let defaults = [ "/Applications/Xcode.app/Contents/Developer", "/Library/Developer/CommandLineTools", ] .map(PathBuf::from); let relative = run( context, &spec("sh", &[]), &context.tokens().acquire().await.unwrap(), std::future::pending(), |_| {}, ) .await .unwrap_err(); } 
"##;
    check_options(target, target, width(120, Heuristics::Default));
    check_options(joined, target, width(120, Heuristics::Default));
}

/// A closure body without braces takes one row (`rewrite_closure_expr` of rustfmt). A binary body that does not fit gains
/// braces, and a binding moves the closure below it when the whole closure then fits on one row (`choose_rhs`). Before,
/// a body with a nested closure broke at its operator without braces beside the binding. The targets are the pinned
/// rustfmt output at 100 and 120 columns for the formatted and joined spellings, and at 100 for the 120 target.
#[test]
fn a_binary_closure_body_takes_one_row_or_braces() {
    let target = br##"fn string(text: Option<&str>) -> String {
    let printable = |text: &&str| {
        text.len() <= TEXT
            && text
                .bytes()
                .all(|byte| byte == b' ' || byte.is_ascii_graphic())
    };
    for (at, unit) in units.iter().enumerate() {
        let tested = |item: &ci::Item| {
            item.obligation == "test" && item.unit.as_ref().is_some_and(|of| of.id == unit.unit)
        };
    }
    let held = |name: &String| {
        advisory.is_some()
            || locks
                .iter()
                .any(|(_, lock)| crate::resolve::holds(lock, name))
    };
    let names = |(holder, _, at): (u32, String, PathBuf)| {
        holder == process && fs::canonicalize(at).is_ok_and(|at| at == dir)
    };
}
"##;
    let joined =
        br##"fn string(text: Option<&str>) -> String { let printable = |text: &&str| { text.len() <= TEXT && text .bytes() .all(|byte| byte == b' ' || byte.is_ascii_graphic()) }; for (at, unit) in units.iter().enumerate() { let tested = |item: &ci::Item| { item.obligation == "test" && item.unit.as_ref().is_some_and(|of| of.id == unit.unit) }; } let held = |name: &String| { advisory.is_some() || locks .iter() .any(|(_, lock)| crate::resolve::holds(lock, name)) }; let names = |(holder, _, at): (u32, String, PathBuf)| { holder == process && fs::canonicalize(at).is_ok_and(|at| at == dir) }; } 
"##;
    check_options(target, target, Options::new(StyleEdition::E2024));
    check_options(joined, target, Options::new(StyleEdition::E2024));
    let wide = br##"fn string(text: Option<&str>) -> String {
    let printable =
        |text: &&str| text.len() <= TEXT && text.bytes().all(|byte| byte == b' ' || byte.is_ascii_graphic());
    for (at, unit) in units.iter().enumerate() {
        let tested =
            |item: &ci::Item| item.obligation == "test" && item.unit.as_ref().is_some_and(|of| of.id == unit.unit);
    }
    let held = |name: &String| advisory.is_some() || locks.iter().any(|(_, lock)| crate::resolve::holds(lock, name));
    let names =
        |(holder, _, at): (u32, String, PathBuf)| holder == process && fs::canonicalize(at).is_ok_and(|at| at == dir);
}
"##;
    let wide_joined =
        br##"fn string(text: Option<&str>) -> String { let printable = |text: &&str| text.len() <= TEXT && text.bytes().all(|byte| byte == b' ' || byte.is_ascii_graphic()); for (at, unit) in units.iter().enumerate() { let tested = |item: &ci::Item| item.obligation == "test" && item.unit.as_ref().is_some_and(|of| of.id == unit.unit); } let held = |name: &String| advisory.is_some() || locks.iter().any(|(_, lock)| crate::resolve::holds(lock, name)); let names = |(holder, _, at): (u32, String, PathBuf)| holder == process && fs::canonicalize(at).is_ok_and(|at| at == dir); } 
"##;
    check_options(wide, wide, width(120, Heuristics::Default));
    check_options(wide_joined, wide, width(120, Heuristics::Default));
    check_options(wide, target, Options::new(StyleEdition::E2024));
}

/// A cast of an unsafe block moves below its binding when it then takes one row, or when only there the block keeps
/// one row (`prefer_next_line` of rustfmt: the first row beside the binding would end in `{`). Before, both stayed
/// beside the binding and broke before `as` or inside the block. The target is the pinned rustfmt output at 120
/// columns for the formatted and joined spellings.
#[test]
fn a_cast_of_an_unsafe_block_moves_below_its_binding() {
    let target = br##"fn f() {
    if a {
        // SAFETY: the buffer holds PATH units.
        let len =
            unsafe { GetSystemWindowsDirectoryW(windows.as_mut_ptr(), u32::try_from(PATH).unwrap_or(0)) } as usize;
        if b {
            let len =
                unsafe { GetModuleFileNameW(module.base.cast(), units.as_mut_ptr(), u32::try_from(PATH).unwrap_or(0)) }
                    as usize;
        }
    }
}
"##;
    let joined = br##"fn f() { if a { // SAFETY: the buffer holds PATH units.
let len = unsafe { GetSystemWindowsDirectoryW(windows.as_mut_ptr(), u32::try_from(PATH).unwrap_or(0)) } as usize; if b { let len = unsafe { GetModuleFileNameW(module.base.cast(), units.as_mut_ptr(), u32::try_from(PATH).unwrap_or(0)) } as usize; } } } 
"##;
    check_options(target, target, width(120, Heuristics::Default));
    check_options(joined, target, width(120, Heuristics::Default));
}

/// Each alternative of a broken pattern takes its own row, also after an alternative that breaks inside
/// (`rewrite_multiple_patterns` of rustfmt). The row of `} else if let` starts with a brace of the previous block, so it
/// does not break the pattern. Before, a nested break ended the break of the enclosing pattern, and the alternatives
/// after `]` shared rows. The target is the pinned rustfmt output for the formatted and joined spellings.
#[test]
fn alternatives_of_a_broken_pattern_take_their_own_rows() {
    let target = br##"fn f(command: &[&str]) -> Result<(), ()> {
    match command {
        []
        | [
            "init" | "import" | "new" | "help" | "explain" | "report" | "completions" | "yank"
            | "why" | "editor" | "cargo" | "tool" | "toolchain",
        ]
        | ["self" | "skill" | "store" | "debug", ..]
        | ["toolchain", "list" | "install" | "run" | "keep" | "remove"]
        | ["query", "config" | "timings"]
        | ["why", "rebuild" | "reuse"]
        | ["ci", "verify"]
        | ["editor", _] => Ok(()),
        _ => Err(()),
    }
}
fn g() {
    if a {
        if b {
            Some("the source or output changed during compilation")
        } else if let store::Purity::Local(reason) | store::Purity::Impure(reason) = &record.purity
        {
            Some(reason.as_str())
        } else {
            None
        }
    }
}
"##;
    let joined =
        br##"fn f(command: &[&str]) -> Result<(), ()> { match command { [] | [ "init" | "import" | "new" | "help" | "explain" | "report" | "completions" | "yank" | "why" | "editor" | "cargo" | "tool" | "toolchain", ] | ["self" | "skill" | "store" | "debug", ..] | ["toolchain", "list" | "install" | "run" | "keep" | "remove"] | ["query", "config" | "timings"] | ["why", "rebuild" | "reuse"] | ["ci", "verify"] | ["editor", _] => Ok(()), _ => Err(()), } } fn g() { if a { if b { Some("the source or output changed during compilation") } else if let store::Purity::Local(reason) | store::Purity::Impure(reason) = &record.purity { Some(reason.as_str()) } else { None } } } 
"##;
    check_options(target, target, Options::new(StyleEdition::E2024));
    check_options(joined, target, Options::new(StyleEdition::E2024));
}

/// An empty closure body counts as `{}` on its row, as rustfmt prints it. So a call with an empty callback and a wide
/// argument list is vertical below the binding too, and stays beside it (`choose_rhs`). Before, the list could not be
/// measured, and the call moved below the binding at 120 columns. The target is the pinned rustfmt output at 120
/// columns for the formatted and joined spellings.
#[test]
fn an_empty_closure_body_counts_on_its_row() {
    let target = br##"fn f() {
    block_on(async {
        let output = Box::new(Output(tokens.clone(), sender));
        let mut child = super::start_for(
            context,
            &spec,
            &held[0],
            std::future::pending(),
            |_| {},
            (false, Some(output), None),
        )
        .await
        .unwrap();
    });
}
"##;
    let joined =
        br##"fn f() { block_on(async { let output = Box::new(Output(tokens.clone(), sender)); let mut child = super::start_for( context, &spec, &held[0], std::future::pending(), |_| {}, (false, Some(output), None), ) .await .unwrap(); }); } 
"##;
    check_options(target, target, width(120, Heuristics::Default));
    check_options(joined, target, width(120, Heuristics::Default));
}

/// A sole method argument that does not fit its row overflows only when its chain takes one row through its last method
/// and that row fits the call width (`force_one_line_chain` and `definitive_tactic` of rustfmt). Otherwise the list is
/// vertical. Before, `usage(Diagnostic::error(..).help(format!(..)))` kept the chain on the call row. An argument that
/// fits its row stays there past the call width. The targets are the pinned rustfmt output at 100 and 120 columns for
/// the joined spelling and for each target.
#[test]
fn a_wide_method_argument_does_not_overflow_its_call() {
    let joined = br##"fn f() {
    match x {
        (Some(_), None) => {
            return usage(Diagnostic::error("SR0006", "`--partition` runs a shard of a plan file").help(format!("give the output of `{command} --plan --format json` with `--plan-file`")));
        }
    }
    warnings.push(Diagnostic::warning("SR5043", format!("the shard record gives no weights: {why}")).help(format!("give `--weights` the shard records of an earlier run of `{command} --partition`")));
    if let Some(collected) = collected {
        facts.extend([(Kind::Items, Coverage::Complete), (Kind::References, Coverage::Partial)].map(|(kind, coverage)| Fact { kind, coverage, data: Data::Collected(Arc::clone(&collected)) }));
    }
    schedule.configure_sets((ExtractCommands, PrepareAssets, PrepareMeshes, Prepare).chain());
}
"##;
    let target = br##"fn f() {
    match x {
        (Some(_), None) => {
            return usage(
                Diagnostic::error("SR0006", "`--partition` runs a shard of a plan file").help(
                    format!(
                        "give the output of `{command} --plan --format json` with `--plan-file`"
                    ),
                ),
            );
        }
    }
    warnings.push(
        Diagnostic::warning(
            "SR5043",
            format!("the shard record gives no weights: {why}"),
        )
        .help(format!(
            "give `--weights` the shard records of an earlier run of `{command} --partition`"
        )),
    );
    if let Some(collected) = collected {
        facts.extend(
            [
                (Kind::Items, Coverage::Complete),
                (Kind::References, Coverage::Partial),
            ]
            .map(|(kind, coverage)| Fact {
                kind,
                coverage,
                data: Data::Collected(Arc::clone(&collected)),
            }),
        );
    }
    schedule.configure_sets((ExtractCommands, PrepareAssets, PrepareMeshes, Prepare).chain());
}
"##;
    let wide = br##"fn f() {
    match x {
        (Some(_), None) => {
            return usage(
                Diagnostic::error("SR0006", "`--partition` runs a shard of a plan file").help(format!(
                    "give the output of `{command} --plan --format json` with `--plan-file`"
                )),
            );
        }
    }
    warnings.push(
        Diagnostic::warning("SR5043", format!("the shard record gives no weights: {why}")).help(format!(
            "give `--weights` the shard records of an earlier run of `{command} --partition`"
        )),
    );
    if let Some(collected) = collected {
        facts.extend(
            [(Kind::Items, Coverage::Complete), (Kind::References, Coverage::Partial)].map(|(kind, coverage)| Fact {
                kind,
                coverage,
                data: Data::Collected(Arc::clone(&collected)),
            }),
        );
    }
    schedule.configure_sets((ExtractCommands, PrepareAssets, PrepareMeshes, Prepare).chain());
}
"##;
    check_options(joined, target, Options::new(StyleEdition::E2024));
    check_options(target, target, Options::new(StyleEdition::E2024));
    check_options(joined, wide, width(120, Heuristics::Default));
    check_options(wide, wide, width(120, Heuristics::Default));
}

/// The last of several arguments overflows only when it is a closure or a block (`can_be_overflowed_expr` of rustfmt).
/// Other arguments past the call width take one row each. Before, a final call such as `Box::pin(async move { .. })`
/// overflowed beside the other arguments. A final async block still overflows. The targets are the pinned rustfmt
/// output at 100 and 120 columns for the joined spelling and for each target.
#[test]
fn only_a_closure_or_a_block_overflows_after_other_arguments() {
    let joined = br##"fn f() {
    Stepped::Publish(index, Box::pin(async move { Finished::Published(index, invocation, digest, work.await) }));
    read(&tracer, &dir.join("r-"), (dir, None), &[], (None, None, None), super::Scope::Candidate(&view, (&[], &[]), &mut refused, (false, None), #[cfg(windows)] None));
    runtime.spawn(index, publication, async move { let value = work.await; Finished::Published(index, value) });
}
"##;
    let target = br##"fn f() {
    Stepped::Publish(
        index,
        Box::pin(async move { Finished::Published(index, invocation, digest, work.await) }),
    );
    read(
        &tracer,
        &dir.join("r-"),
        (dir, None),
        &[],
        (None, None, None),
        super::Scope::Candidate(
            &view,
            (&[], &[]),
            &mut refused,
            (false, None),
            #[cfg(windows)]
            None,
        ),
    );
    runtime.spawn(index, publication, async move {
        let value = work.await;
        Finished::Published(index, value)
    });
}
"##;
    let wide = br##"fn f() {
    Stepped::Publish(
        index,
        Box::pin(async move { Finished::Published(index, invocation, digest, work.await) }),
    );
    read(
        &tracer,
        &dir.join("r-"),
        (dir, None),
        &[],
        (None, None, None),
        super::Scope::Candidate(
            &view,
            (&[], &[]),
            &mut refused,
            (false, None),
            #[cfg(windows)]
            None,
        ),
    );
    runtime.spawn(index, publication, async move {
        let value = work.await;
        Finished::Published(index, value)
    });
}
"##;
    check_options(joined, target, Options::new(StyleEdition::E2024));
    check_options(target, target, Options::new(StyleEdition::E2024));
    check_options(joined, wide, width(120, Heuristics::Default));
    check_options(wide, wide, width(120, Heuristics::Default));
}

/// A sole method argument whose last method takes one row of its own in the room after the opening parenthesis does
/// not overflow (`format_last_child` and `force_one_line_chain` of rustfmt), when that method ends in a closure with one
/// expression. A range does not overflow either, also when a chain of its bound breaks (`can_be_overflowed_expr`).
/// Before, these arguments shared the call row. The target is the pinned rustfmt output at 120 columns for the
/// formatted and joined spellings.
#[test]
fn a_method_with_a_one_row_last_link_does_not_overflow() {
    let target = br##"fn f() {
    match name {
        "unify-exempt" => {
            settings.unify_exempt = texts(
                self.read
                    .names_matching(node, name, |value| value == "*" || is_name(value)),
            );
        }
    }
    if let Some(parent) = parent {
        for ban in policy.edge_bans(parent, name, self.now) {
            outside.union_with(&self.matching(var, |c| ban.version.as_ref().is_none_or(|r| r.matches(&c.version))));
        }
    }
    if let Some(version) = version {
        spec.version = Some(
            VersionReq::parse(&format!("={}", version.version))
                .map_err(|_| vec![Diagnostic::error("SR6007", "the locked tool version is invalid")])?,
        );
    }
    let range = match x {
        Some(start) => {
            let start = u64::try_from(start).map_err(|_| io::ErrorKind::InvalidData)?;
            Some(
                start
                    ..start
                        .checked_add(blocks.l2p_contigbytes.cast_unsigned())
                        .ok_or(io::ErrorKind::InvalidData)?,
            )
        }
    };
}
"##;
    let joined =
        br##"fn f() { match name { "unify-exempt" => { settings.unify_exempt = texts( self.read .names_matching(node, name, |value| value == "*" || is_name(value)), ); } } if let Some(parent) = parent { for ban in policy.edge_bans(parent, name, self.now) { outside.union_with( &self.matching(var, |c| ban.version.as_ref().is_none_or(|r| r.matches(&c.version))), ); } } if let Some(version) = version { spec.version = Some( VersionReq::parse(&format!("={}", version.version)) .map_err(|_| vec![Diagnostic::error("SR6007", "the locked tool version is invalid")])?, ); } let range = match x { Some(start) => { let start = u64::try_from(start).map_err(|_| io::ErrorKind::InvalidData)?; Some( start ..start .checked_add(blocks.l2p_contigbytes.cast_unsigned()) .ok_or(io::ErrorKind::InvalidData)?, ) } }; } 
"##;
    check_options(target, target, width(120, Heuristics::Default));
    check_options(joined, target, width(120, Heuristics::Default));
}

/// A closure that returns a call whose sole argument is a chain past the chain width takes more rows, so its method
/// stays beside the receiver and the closure overflows (`format_last_child` of rustfmt). Before, the chain split before
/// `.then` at 120 columns. The target is the pinned rustfmt output for the formatted and joined spellings.
#[test]
fn a_closure_with_a_breaking_call_overflows_its_method() {
    let target = br##"fn f() {
    if a {
        let entry = (!parts).then(|| {
            shared_entry(
                crates
                    .into_iter()
                    .chain(state.crates.iter().map(|row| row.0.clone()))
                    .collect(),
            )
        });
    }
}
"##;
    let joined =
        br##"fn f() { if a { let entry = (!parts).then(|| { shared_entry( crates .into_iter() .chain(state.crates.iter().map(|row| row.0.clone())) .collect(), ) }); } } 
"##;
    check_options(target, target, width(120, Heuristics::Default));
    check_options(joined, target, width(120, Heuristics::Default));
}

/// A value stays beside its binding when it takes as many rows below it (`choose_rhs` of rustfmt): a chain past the
/// chain width breaks below the binding too, and a method that fits a row of its own below the receiver breaks the
/// chain beside the binding. Before, both values moved below the binding at 120 columns. The target is the pinned
/// rustfmt output for the formatted and joined spellings.
#[test]
fn a_chain_that_breaks_in_both_places_keeps_its_binding_row() {
    let target = br##"fn membership(view: &View) -> String {
    if members().any(|p| view.default_member(p) != (!has_root || p.dir.is_empty())) {
        let dirs = members()
            .filter(|p| view.default_member(p))
            .map(|p| if p.dir.is_empty() { "." } else { p.dir.as_str() });
        writeln!(text, "default-members = {}", toml::string_array(dirs)).unwrap_or_default();
    }
}
impl Session {
    fn a() {
        if x {
            if y {
                let files: Vec<String> = files.iter().map(|file| format!("`{file}`")).collect();
                let error = Diagnostic::error("SR0004", format!("`{only}` is not a valid value for `--lock`"))
                    .help(format!("name a lock of the project: {}", files.join(", ")));
            }
        }
    }
}
"##;
    let joined =
        br##"fn membership(view: &View) -> String { if members().any(|p| view.default_member(p) != (!has_root || p.dir.is_empty())) { let dirs = members() .filter(|p| view.default_member(p)) .map(|p| if p.dir.is_empty() { "." } else { p.dir.as_str() }); writeln!(text, "default-members = {}", toml::string_array(dirs)).unwrap_or_default(); } } impl Session { fn a() { if x { if y { let files: Vec<String> = files.iter().map(|file| format!("`{file}`")).collect(); let error = Diagnostic::error("SR0004", format!("`{only}` is not a valid value for `--lock`")) .help(format!("name a lock of the project: {}", files.join(", "))); } } } } 
"##;
    check_options(target, target, width(120, Heuristics::Default));
    check_options(joined, target, width(120, Heuristics::Default));
}

/// A chain keeps its last method on its row when that method takes a nested call past the call width: the call breaks
/// below the receiver too (`last_item_shape` of rustfmt). The first row, through the opening delimiter of each nested
/// sole call, must fit the chain width (`could_fit_single_line`). Before, the chain broke before each method at 120
/// columns. The second statement breaks at 100 columns, because its first row passes the chain width there. The
/// targets are the pinned rustfmt output at 120 and 100 columns.
#[test]
fn a_chain_keeps_a_nested_call_that_breaks_in_both_places() {
    let target = br##"impl Exec<'_> {
    fn g() {
        if x {
            cx.runtime().notices().write(&Diagnostic::warning(
                "SR5080",
                format!("the unit stays local: {reason}"),
            ));
            return Ok(None);
        }
    }
}
fn h() {
    for (entity, view) in &views {
        commands.entity(entity).insert(PathtracerAccumulationTexture(
            texture_cache.get(&render_device, descriptor),
        ));
    }
}
"##;
    let joined =
        br##"impl Exec<'_> { fn g() { if x { cx.runtime().notices().write(&Diagnostic::warning( "SR5080", format!("the unit stays local: {reason}"), )); return Ok(None); } } } fn h() { for (entity, view) in &views { commands.entity(entity).insert(PathtracerAccumulationTexture( texture_cache.get(&render_device, descriptor), )); } } 
"##;
    let narrow = br##"impl Exec<'_> {
    fn g() {
        if x {
            cx.runtime().notices().write(&Diagnostic::warning(
                "SR5080",
                format!("the unit stays local: {reason}"),
            ));
            return Ok(None);
        }
    }
}
fn h() {
    for (entity, view) in &views {
        commands
            .entity(entity)
            .insert(PathtracerAccumulationTexture(
                texture_cache.get(&render_device, descriptor),
            ));
    }
}
"##;
    check_options(target, target, width(120, Heuristics::Default));
    check_options(joined, target, width(120, Heuristics::Default));
    check_options(target, narrow, Options::new(StyleEdition::E2024));
}

/// A range argument whose bound has no flat width, such as a conditional, keeps the overflow decision of its list.
/// Before, the range rule moved `..if runs { .. } else { .. }` to a row of its own. The target is the pinned
/// rustfmt output at 100 and 120 columns.
#[test]
fn a_range_with_a_conditional_bound_stays_in_its_list() {
    let target = br##"pub(super) fn read(input: &mut &[u8], limit: usize) -> io::Result<Vec<u32>> {
    let flags = input
        .split_off(..if runs { count.div_ceil(8) } else { 0 })
        .ok_or_else(invalid)?;
    let offsets = input
        .split_off(..if runs && count < 4 { 0 } else { 4 * count })
        .ok_or_else(invalid)?;
}
"##;
    check_options(target, target, Options::new(StyleEdition::E2024));
    check_options(target, target, width(120, Heuristics::Default));
}

/// Rustfmt returns a chain unchanged when a row of its result passes the limit. It skips a row that ends in a comment.
/// Both chains get the same layout. The formatter kept the tuple of the first chain on one row.
#[test]
fn a_chain_with_a_row_past_the_limit_gets_its_layout() {
    let target = br#"fn wide() {
    let fixture = FIXTURE.get_or_init(|| {
        let source = "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";
        (
            fs::read(&program).unwrap(),
            fs::metadata(&program).unwrap().permissions(),
        )
    });
}

fn formatted() {
    let fixture = FIXTURE.get_or_init(|| {
        let source = 1; // A comment row past the limit does not keep the chain, because rustfmt skips it.
        (
            fs::read(&program).unwrap(),
            fs::metadata(&program).unwrap().permissions(),
        )
    });
}
"#;
    let joined = br#"fn wide() {
    let fixture = FIXTURE.get_or_init(|| {
        let source = "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";
        (fs::read(&program).unwrap(), fs::metadata(&program).unwrap().permissions())
    });
}

fn formatted() {
    let fixture = FIXTURE.get_or_init(|| {
        let source = 1; // A comment row past the limit does not keep the chain, because rustfmt skips it.
        (fs::read(&program).unwrap(), fs::metadata(&program).unwrap().permissions())
    });
}
"#;
    check_options(joined, target, Options::new(StyleEdition::E2024));
}

/// After other arguments, a closure with one expression overflows in fewer than five rows. Rustfmt moves the method
/// to a row of its own when its arguments fit the call width there, because that takes fewer rows
/// (`format_last_child`). Before, the formatter split the call in the closure body. In the control, the arguments pass
/// the call width, so the method stays beside the receiver. The targets are the pinned rustfmt output.
#[test]
fn a_method_with_a_final_closure_moves_to_its_own_row_when_that_takes_one_row() {
    let target = b"pub unsafe extern \"C\" fn random_get(buf: *mut u8, buf_len: Size) -> Errno {
    if x {
        State::with(|state| {
            let result = state
                .with_one_import_alloc(buf, buf_len, || random::get_random_bytes(buf_len as u64));
            Ok(())
        })
    }
}
";
    let joined = b"pub unsafe extern \"C\" fn random_get(buf: *mut u8, buf_len: Size) -> Errno {
    if x {
        State::with(|state| {
            let result = state.with_one_import_alloc(buf, buf_len, || random::get_random_bytes(buf_len as u64));
            Ok(())
        })
    }
}
";
    check_options(joined, target, Options::new(StyleEdition::E2024));
    let control = b"fn f() {
    point(
        quadratic_velocity_at_newest(&times_seconds, &horizontal).map_or_else(
            || endpoint_estimate(&horizontal),
            |velocity| velocity as f32,
        ),
        quadratic_velocity_at_newest(&times_seconds, &vertical)
            .map_or_else(|| endpoint_estimate(&vertical), |velocity| velocity as f32),
    )
}
";
    check_options(control, control, Options::new(StyleEdition::E2024));
}

/// Rustfmt keeps the source of a parameter that cannot fit, and so did the formatter: the spaces and the rows of the source
/// stayed, as in `aws-smithy-runtime` 1.17.1. Each parameter now gets the layout with the fewest columns past the limit.
#[test]
fn a_parameter_that_cannot_fit_gets_a_layout() {
    let source = b"impl A {
    fn b(
        &self,
        _context:&aws_smithy_runtime_api::client::interceptors::context::BeforeSerializationInterceptorContextRef<  '_  >,
        c : D,
    ) {}
}
";
    let expected = b"impl A {
    fn b(
        &self,
        _context: &aws_smithy_runtime_api::client::interceptors::context::BeforeSerializationInterceptorContextRef<'_>,
        c: D,
    ) {
    }
}
";
    check(source, expected, Edition::E2024, StyleEdition::E2024);
}

/// Rustfmt keeps the source of a type alias when a row of its vertical layout cannot fit, as each nested list adds
/// one indent. Before, the formatter laid out such an alias: `typenum` `src/gen/consts.rs` grew from 280 KB to
/// 1.46 MB, and its trailing commas passed the parser depth limit. The target is the pinned rustfmt output at
/// `max_width = 20`, where the fourth level cannot fit at the top and the third cannot fit in an implementation.
#[test]
fn an_alias_whose_type_cannot_fit_keeps_its_source() {
    let source = b"pub type U3 = UInt<UInt<UInt<UTerm, B1>, B0>, B0>;
pub type U4 = UInt<UInt<UInt<UInt<UTerm, B1>, B0>, B0>, B0>;

impl A for B {
    type U2 = UInt<UInt<UTerm, B1>, B0>;
    type U3 = UInt<UInt<UInt<UTerm, B1>, B0>, B0>;
}
";
    let target = b"pub type U3 = UInt<
    UInt<
        UInt<
            UTerm,
            B1,
        >,
        B0,
    >,
    B0,
>;
pub type U4 = UInt<UInt<UInt<UInt<UTerm, B1>, B0>, B0>, B0>;

impl A for B {
    type U2 = UInt<
        UInt<
            UTerm,
            B1,
        >,
        B0,
    >;
    type U3 = UInt<UInt<UInt<UTerm, B1>, B0>, B0>;
}
";
    check_options(source, target, width(20, Heuristics::Default));
}

/// The grammar permits a match arm without a body, such as a never pattern, and rustfmt keeps such a match unchanged.
/// Before, the formatter laid it out and added a comma after the last arm, which is a syntax error unless the pattern
/// holds `!` (formatter fuzz target). The target is the pinned rustfmt output in both styles.
#[test]
fn a_match_with_an_arm_without_a_body_keeps_its_source() {
    let source = b"fn f() { match s { _ => x, H }; match s { _ => x, H if c }; }
fn g(x: Result<u8, !>) -> u8 { match x { Ok(v) => v, Err(!) } }
";
    let target = b"fn f() {
    match s { _ => x, H };
    match s { _ => x, H if c };
}
fn g(x: Result<u8, !>) -> u8 {
    match x { Ok(v) => v, Err(!) }
}
";
    for style in STYLES {
        check_options(source, target, Options::new(style));
    }
}

/// An item with an attribute macro or a derive gets the layout of rustfmt. Before, it kept each token that a macro can
/// read, and rustfmt changed 784 of 41,222 published files again. Derives become one list, unless a comment or another
/// attribute is between them. The target is the pinned rustfmt output in both styles.
#[test]
fn items_with_an_attribute_macro_get_the_layout_of_rustfmt() {
    let source = br#"#[observe]
use b::{d, c};
#[observe(a,)]
use a;
#[observe]
fn f(a: u8, b: u8,) { g(1, 2,); a+-b; match a { #[x] 0 => return, _ => { h() } } }
#[derive(observe::Observe)]
struct S { a: [u8; (4i32+-2) as usize], b: fn(u8,) }
# [ derive ( Copy , Clone ) ] #[derive(Debug,)]
struct T;
#[derive(Eq)]

#[derive(Hash)]
// first
#[derive(Ord)] #[derive()]
#[observe]
#[derive(Hash)]
struct U;
#[observe] macro_rules! m { () => { a+b } }
#[tokio::main(flavor = "multi_thread",)]
async fn main() {}
mod m { #![observe] pub(in self) fn a() {} }
"#;
    let target = br#"#[observe(a)]
use a;
#[observe]
use b::{c, d};
#[observe]
fn f(a: u8, b: u8) {
    g(1, 2);
    a + -b;
    match a {
        #[x]
        0 => return,
        _ => h(),
    }
}
#[derive(observe::Observe)]
struct S {
    a: [u8; (4i32 + -2) as usize],
    b: fn(u8),
}
#[derive(Copy, Clone, Debug)]
struct T;
#[derive(Eq, Hash)]
// first
#[derive(Ord)]
#[observe]
#[derive(Hash)]
struct U;
#[observe]
macro_rules! m {
    () => {
        a + b
    };
}
#[tokio::main(flavor = "multi_thread")]
async fn main() {}
mod m {
    #![observe]
    pub(self) fn a() {}
}
"#;
    for style in STYLES {
        check(source, target, Edition::E2021, style);
    }
}

/// Rustfmt measures a derive list with the final comma that its vertical layout adds, so a derive stays on one row
/// up to `max_width - 4` columns. Adjacent derives become one list first. An import from `derive_more` once counted as
/// a new meaning of `derive`. The targets are the pinned rustfmt output in both styles.
#[test]
fn a_long_derive_takes_its_own_rows() {
    let source = br#"use derive_more::Display;
#[derive(::std::clone::Clone, ::std::cmp::PartialEq, ::std::default::Default, ::std::fmt::Debug)]
#[non_exhaustive]
pub struct Builder {
    pub(crate) bucket: Option<String>,
}
#[derive(std::clone::Clone, std::cmp::PartialEq, std::default::Default, std::fmt::Debug, AAAAA)]
struct Fits;
mod nested {
    #[derive(Clone, PartialEq, Default, Debug, Eq, Hash, PartialOrd, Ord, Copy, Serialize, AAAA)]
    struct Unit;
}
#[observe]
#[derive(::std::clone::Clone, ::std::cmp::PartialEq, ::std::default::Default, ::std::fmt::Debug)]
struct Read;
#[derive(Hash)]
#[derive(::std::clone::Clone, ::std::cmp::PartialEq, ::std::default::Default, ::std::fmt::Debug)]
struct Later;
"#;
    let target = br#"use derive_more::Display;
#[derive(
    ::std::clone::Clone, ::std::cmp::PartialEq, ::std::default::Default, ::std::fmt::Debug,
)]
#[non_exhaustive]
pub struct Builder {
    pub(crate) bucket: Option<String>,
}
#[derive(std::clone::Clone, std::cmp::PartialEq, std::default::Default, std::fmt::Debug, AAAAA)]
struct Fits;
mod nested {
    #[derive(
        Clone, PartialEq, Default, Debug, Eq, Hash, PartialOrd, Ord, Copy, Serialize, AAAA,
    )]
    struct Unit;
}
#[observe]
#[derive(
    ::std::clone::Clone, ::std::cmp::PartialEq, ::std::default::Default, ::std::fmt::Debug,
)]
struct Read;
#[derive(
    Hash, ::std::clone::Clone, ::std::cmp::PartialEq, ::std::default::Default, ::std::fmt::Debug,
)]
struct Later;
"#;
    for style in STYLES {
        check(source, target, Edition::E2024, style);
    }
}

/// Rustfmt aligns a run of comments that each end the row of a list item, for block comments as for line comments
/// (`write_list`, `post_comment_alignment`). Before, only a line comment started a run, so the formatter removed the
/// alignment of block comments in arrays, fields, variants, arms and arguments (`libm`, `pxfm`, `glam`,
/// `openssl-sys`). A block comment before the next item on its row is no row end. The source is the pinned rustfmt
/// output in both styles.
#[test]
fn block_comments_that_end_rows_align_as_line_comments_do() {
    let source = b"const QS2: [f32; 3] = [
    3.0365585327e+01,  /* 0x41f2ecb8 */
    2.6934811401e+02,  /* 0x4386ac8f */
    -5.3109550476e+00, /* 0xc0a9f358 */
];

pub struct Digest {
    pub version: *mut ASN1_INTEGER, /* version 0 */
    pub md: *mut X509_ALGOR,        /* md used */
    pub contents: *mut PKCS7,
    pub digest: *mut ASN1_OCTET_STRING, // line
    pub other: u8,                      /* block */
}

enum E {
    A,    /* a */
    Bcde, /* b */
}

fn atan(m: u32) -> f64 {
    function_name_that_is_long(
        first_argument_value_that_is_long, /* one */
        second,                            /* two */
        third_argument_value_that_is_long_too,
    );
    let x = [1, /* a */ 2, /* b */ 3];
    match m {
        0 => z,                /* atan(+,+) */
        1 => -z,               /* atan(-,+) */
        2 => PI - (z - PI_LO), /* atan(+,-) */
        _ => (z - PI_LO) - PI, /* atan(-,-) */
    }
}
";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
    // The joined rows get the same alignment.
    let joined = b"enum E { A, /* a */
Bcde, /* b */
}
";
    let target = b"enum E {
    A,    /* a */
    Bcde, /* b */
}
";
    for style in STYLES {
        check(joined, target, Edition::E2024, style);
    }
}

/// The import writer takes no item with a comment inside a name, because rustfmt deletes that comment. Such an item keeps
/// its source. Before, the item layout wrote its braces as a block, as in `use super:: {` (`pyo3`, `curve25519-dalek`).
#[test]
fn an_import_outside_the_import_writer_keeps_its_source() {
    let source = b"use a::{b /* x */ as d, c};\n";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// Rustfmt keeps a block with one expression on its row when the expression fits (`rewrite_single_line_block`).
/// It returns a macro call that it cannot parse as written. Before, the block measure knew no macro call after a
/// prefix operator and no opaque group with a comma or with brackets, so the formatter split such a block
/// (`objc2` `msg_send!`, `heapless`, `rayon-core`). The source is the pinned rustfmt output in both styles.
#[test]
fn a_block_keeps_a_prefixed_or_opaque_macro_call_on_its_row() {
    let source = b"fn reduced() {
    let rb = unsafe { &mut *addr_of_mut!(RB) };
    let rb = unsafe { *addr_of_mut!(RB) };
    let rb = { &mut *addr_of_mut!(RB) };
    unsafe { msg_send![obj, lengthOfBytesUsingEncoding: UTF8_ENCODING] }
    let _: () = unsafe { new_objc2::msg_send![obj, a: obj, b: obj] };
    unsafe { core::arch::asm!(\"nop\", inout(\"x16\") ptr) };
    let the_registry = unsafe { &*ptr::addr_of!(THE_REGISTRY) };
}
";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A block comment that ends the row of an array element, a tuple element or an argument takes a vertical list, as
/// a line comment does. Before, the list measure ignored such a comment, chose one row and wrote each comment row
/// without indentation (`libm` constant tables). The source is the pinned rustfmt output in both styles.
/// Rustfmt joins a short list and moves each comment before its comma. The formatter keeps the rows of such a list.
#[test]
fn a_block_comment_that_ends_a_row_takes_a_vertical_list() {
    let source = b"const V0: [f32; 5] = [
    1.9916731864e-02, /* 0x3ca3286a */
    2.0255257550e-04, /* 0x3954644b */
    1.3560879779e-06, /* 0x35b602d4 */
    6.2274145840e-09, /* 0x31d5f8eb */
    1.6655924903e-11, /* 0x2d9281cf */
];
const QR8: [f32; 3] = [
    /* for x in [inf, 8]=1/[0,0.125] */
    0.0000000000e+00, /* 0x00000000 */
    7.3242187500e-02, /* 0x3d960000 */
];
fn f() {
    let v: [f32; 2] = [
        1.9916731864e-02, /* 0x3ca3286a */
        2.0255257550e-04, /* 0x3954644b */
    ];
    let t = (
        first_element_of_the_tuple_value,  /* one */
        second_element_of_the_tuple_value, /* two */
    );
    function(
        first_argument_of_the_call_value,  /* one */
        second_argument_of_the_call_value, /* two */
    );
}
";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// Rustfmt takes one column for `]` from the width of each nested attribute list (`MetaItem::rewrite_result`), so
/// a list at depth `d` has `2 * d` columns less than the row. Before, the formatter counted the closing delimiters
/// once and joined an attribute that ends at the line limit (`reqwest`, `sysinfo`). The first attribute is the
/// pinned rustfmt output at column 12, where its row would end at column 100. The second is its control at column 8.
/// Rustfmt lays out an item beside other items at the indentation of a vertical list, and the count starts again
/// there. So the row limit splits neither `not(..)` in the third attribute nor `any(..)` in the fourth, which both
/// end at column 100.
#[test]
fn a_nested_attribute_list_loses_a_column_at_each_depth() {
    let source = b"fn reduced() {
    {
        {
            #[cfg(not(all(
                target_arch = \"wasm32\",
                any(target_os = \"unknown\", target_os = \"none\")
            )))]
            if let Some(hyper_err) = err.downcast_ref::<hyper::Error>() {}
        }
        #[cfg(not(all(target_arch = \"wasm32\", any(target_os = \"unknown\", target_os = \"none\"))))]
        if let Some(hyper_err) = err.downcast_ref::<hyper::Error>() {}
        {
            {
                {
                    #[cfg(all(feature = \"webgl\", target_arch = \"wasm32\", not(feature = \"webgpu\")))]
                    {}
                }
                #[cfg(all(linux_raw, not(any(target_arch = \"powerpc64\", target_arch = \"x86_64\"))))]
                check_renamed_struct_field!(Stat, stat, __pad1);
            }
        }
    }
}
";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A parameter list takes a row for each parameter when it does not fit one row. The parameter measure rejected the
/// `?` of a relaxed bound, so a list with `&mut (impl io::Write + ?Sized)` had no width. The formatter then kept
/// the list on one row and split a record pattern inside it (`time`). The target is the pinned rustfmt output in
/// both styles.
#[test]
fn a_relaxed_bound_in_a_parameter_has_a_width() {
    let source =
        b"fn fmt_iso_year_last_two(output: &mut (impl io::Write + ?Sized), last_two: LastTwo, modifier::IsoYearLastTwo { padding }: modifier::IsoYearLastTwo) -> io::Result<usize> {
    format_two_digits(output, last_two, padding)
}
";
    let target = b"fn fmt_iso_year_last_two(
    output: &mut (impl io::Write + ?Sized),
    last_two: LastTwo,
    modifier::IsoYearLastTwo { padding }: modifier::IsoYearLastTwo,
) -> io::Result<usize> {
    format_two_digits(output, last_two, padding)
}
";
    for style in STYLES {
        check(source, target, Edition::E2024, style);
        check(target, target, Edition::E2024, style);
    }
}

/// Rustfmt keeps the one attribute of a generic parameter on the row of the parameter (`GenericParam::rewrite`).
/// Before, the formatter ended the row after each such attribute (`zbus`, `zvariant`). The source is the pinned
/// rustfmt output in both styles.
#[test]
fn a_generic_parameter_keeps_its_attribute_on_its_row() {
    let source = b"impl<'de, #[cfg(unix)] F: AsFd, #[cfg(not(unix))] F> SeqAccess<'de>
    for ArraySeqDeserializer<'_, 'de, '_, '_, F>
{
}

fn f<#[cfg(unix)] F: AsFd, #[cfg(not(unix))] F>(a: F) {}

struct S<#[cfg(unix)] F: AsFd, #[cfg(not(unix))] F> {
    a: F,
}
";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// Rustfmt lets a macro call overflow only as the sole argument (`can_be_overflowed_expr`). After another argument,
/// a macro call with a literal that spans rows takes a vertical list, also when a method follows it. A method after
/// a receiver that takes more than one row starts a row (`ChainFormatterShared::format_last_child`), also when the
/// last row of the macro call ends in a literal. Before, the formatter put `expect![[r#"` beside the first argument
/// and `.raw()` beside `"#]]` (`serde_with`, `toml_parser`). The source is the pinned rustfmt output in both styles.
#[test]
fn a_macro_call_with_a_multiline_literal_takes_its_own_argument_row() {
    let source = br##"fn reduced() {
    t(
        "-_-",
        str![[r#"
[
"#]]
        .raw(),
    );
    is_equal(
        SAsVec(vec![true]),
        expect![[r#"
        [
          "true"
        ]"#]],
    );
    check(expect![[r#"
        [
          "true"
        ]"#]]);
    expect![[r#"
        a: 1
    "#]]
    .assert_eq(&yaml);
}
"##;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// Rustfmt drops a comment that stands alone between the parentheses of a method call in a chain. It detects the
/// loss and returns the whole chain as written (`recover_comment_removed`). So `chain_width` never applies to such a
/// chain, and rustfmt moves a one-row chain below its binding when it fits there and not beside it (`choose_rhs`).
/// Before, the formatter split such a chain at the chain width (`hickory-proto`), and rustfmt edited the call around it.
/// Rustfmt accepts both targets.
#[test]
fn a_chain_with_a_commented_empty_method_call_has_no_chain_width() {
    let source = b"fn f() {
    let a   =   b.c()   .d(/* x */)  .e();
    let a   =   g(b.c()  .d(/* x */));
    let a   =   d(/* x */);
}
";
    let target = b"fn f() {
    let a = b.c().d(/* x */).e();
    let a = g(b.c().d(/* x */));
    let a = d(/* x */);
}
";
    let fixed = b"fn f() {
    let key_tag = decoder.read_u16()?.unverified(/* any u16 is a valid key_tag */);
    {
        let digest =
            decoder.read_vec(left)?.unverified(/* this is only compared with other digests */);
        let sig = decoder.read_vec(sig_len)?.unverified(/*will fail in usage if invalid*/);
    }
    let protocol = Protocol::from(decoder.read_u8()?.unverified(/*Protocol is verified as safe*/));
    sig = Some(Box::new(
        record
            .map(|data| match data {
                RData::TSIG(tsig) => Some(tsig),
                _ => None,
            })
            .unwrap(/* match arm ensures correct type */),
    ))
}
";
    for style in STYLES {
        check(source, target, Edition::E2024, style);
        check(fixed, fixed, Edition::E2024, style);
    }
}

/// Rustfmt gives a closure body braces only when the body takes more than one row (`rewrite_closure_expr`). An
/// assignment that fits its row takes none. Before, the formatter gave each assignment body braces, removed them on
/// the next pass and left the method after the parentheses on its own row (Bevy `into_function_mut`). An assignment
/// that does not fit still takes braces. The source is the pinned rustfmt output in both styles.
#[test]
fn an_assignment_closure_body_that_fits_takes_no_braces() {
    let source = b"fn a() {
    {
        let func = (|a: i32, b: i32| total = a + b).into_function_mut();
        let func = (|a: i32, b: i32| total += a + b).into_function_mut();
        let f = |a: i32, b: i32| total = a + b;
    }
    let f = |a: i32, b: i32| {
        total_with_a_long_name = first_operand_with_a_long_name + second_operand_with_a_long_name_x
    };
    items.iter().for_each(|a| total += a);
}
";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// Rustfmt keeps the last method beside its receiver, with a split argument, only when the split takes five rows or
/// more, or when the argument takes as many rows below the receiver (`format_last_child`). The type arguments of a
/// call argument wrap below the receiver when its name passes the call width at the closing bracket
/// (`last_item_shape`). Before, the formatter kept each method with a type argument beside its receiver and wrapped
/// the type (Bevy `in_set`). The source is the pinned rustfmt output in both styles: the first chain splits, the
/// second and the third wrap the types beside the receiver.
#[test]
fn a_method_moves_below_its_receiver_before_one_type_argument_wraps() {
    let source = b"fn a() {
    app.add_systems(
        StateTransition,
        register_transition(\"computed transition\")
            .in_set(TransitionSchedules::<TransitionTestingComputedState>::default()),
    );
    let x = register_transition(\"computed transition\").in_set(TransitionSchedules::<
        TransitionTestingComputedStateeeeeeeeeeeeeeeeeeee,
    >::default());
    app.add_systems(
        StateTransition,
        register_transition(\"computed transition\").in_set(TransitionSchedules::<
            Transition,
            Bbbbbbbbbbbbbbbbbbbbb,
            C,
        >::defaulttttttt()),
    );
}
";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// Rustfmt reserves the semicolon of a statement on each row of its value, so a receiver below the binding ends at
/// column 99. Before, a receiver with a borrowed argument kept a row of 100 columns (Bevy `QueryBuilder`): the
/// margin rule knew only a path, a literal or a method as the argument. The first statement is the pinned rustfmt
/// output for a receiver row of 100 columns in the source. The second is the control with 99 columns.
#[test]
fn a_receiver_with_a_borrowed_argument_reserves_the_semicolon() {
    let source = b"fn a() {
    {
        let mut query =
            QueryBuilder::<(Entity, FilteredEntityRef, FilteredEntityMut), With<D>>::new(&mut world)
                .data::<&mut A>()
                .build();
        let mut query =
            QueryBuilder::<(Entity, FilteredEntityRef, FilteredEntityMu), With<D>>::new(&mut world)
                .data::<&mut A>()
                .build();
    }
}
";
    let target = b"fn a() {
    {
        let mut query =
            QueryBuilder::<(Entity, FilteredEntityRef, FilteredEntityMut), With<D>>::new(
                &mut world,
            )
            .data::<&mut A>()
            .build();
        let mut query =
            QueryBuilder::<(Entity, FilteredEntityRef, FilteredEntityMu), With<D>>::new(&mut world)
                .data::<&mut A>()
                .build();
    }
}
";
    for style in STYLES {
        check(source, target, Edition::E2024, style);
        check(target, target, Edition::E2024, style);
    }
}

/// Rustfmt lets a chain overflow as the sole argument only when the chain takes one row up to its last method
/// (`force_one_line_chain`). A chain on a block of more than one row cannot, so the argument takes rows of its own.
/// Before, the formatter put the block beside the call for each block but `async move` (Zed `futures.push`, uv
/// `join_paths`). A block of one row and a block that is the whole argument stay beside the call. The source is the
/// pinned rustfmt output in both styles.
#[test]
fn a_chain_on_a_multi_row_block_takes_its_own_argument_rows() {
    let source = b"fn a() {
    futures.push(
        async {
            background.timer(Duration::from_millis(100)).await;
            2
        }
        .boxed(),
    );
    let path = std::env::join_paths(
        {
            let mut paths = std::env::split_paths(&path).collect::<Vec<_>>();
            paths.reverse();
            paths
        }
        .iter(),
    )
    .unwrap();
    futures.push(async { 2 }.boxed());
    f(async {
        background.timer(Duration::from_millis(100)).await;
        2
    });
}
";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// After another argument, rustfmt lets only a closure or a block share the row of the call
/// (`can_be_overflowed_expr`). An argument that takes more than one row for a line comment or for an `if` past the
/// width of a one-row conditional gives each argument a row. Before, the formatter kept such an argument beside
/// the call and put the next arguments after its closing row, as in `], Some(base.as_path()), cfg!(windows));`
/// (Codex, Iggy). A borrowed closure with a comment still shares the row. The source is the pinned rustfmt output
/// in both styles.
#[test]
fn an_argument_of_several_rows_gives_each_argument_a_row() {
    let source = b"fn a() {
    let joined = join_write_paths(
        &[
            \"build/../../escape\".to_string(),
            if cfg!(windows) {
                \"C:\\\\abs\\\\a\\\\..\\\\b\".to_string()
            } else {
                \"/abs/a/../b\".to_string()
            },
        ],
        Some(base.as_path()),
        cfg!(windows),
    );
    let response = handle_request(
        API_KEY_FETCH,
        12,
        Bytes::from_static(&[
            0xff, 0xff, 0xff, 0xff, // replica_id
            0x00, 0x00, 0x00, 0x64, // max_wait_ms
        ]),
        &default_broker(),
    )
    .expect_response(\"fetch must return error response\");
    input.take(1, &mut |slice| {
        // SAFETY: the block owns the items.
        unsafe {
            *self = Some(slice[0].assume_init_read());
        }
    });
}
";
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A tuple with a macro call that keeps the rows of its source takes a row for each entry, and a list of such
/// tuples takes a row for each tuple. Before, the tuple measure knew no macro rows, so the formatter packed the
/// tuples as `&[(` .. `), (` .. `)]` (uv `indoc!`, serde_json `treemap!`). The source is the pinned rustfmt output
/// in both styles.
#[test]
fn a_tuple_with_a_multi_row_macro_call_takes_its_own_rows() {
    let source = br##"fn a() {
    write(
        file,
        &[
            (
                "demo-2.0.0/PKG-INFO",
                indoc! {r"
                    Metadata-Version: 2.3
                "},
            ),
            (
                "demo-2.0.0/pyproject.toml",
                indoc! {r#"
                    [project]
                "#},
            ),
        ],
    )?;
    test_pretty_encode_ok(&[
        (
            treemap![
                "a".to_owned() => treemap![],
                "b".to_owned() => treemap![],
            ],
            pretty_str!({
                "a": {},
                "b": {}
            }),
        ),
        (
            treemap![
                "a".to_owned() => treemap![],
            ],
            pretty_str!({
                "a": {}
            }),
        ),
    ]);
}
"##;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A cast counts toward the call width of the arguments before a final closure, as in rustfmt's
/// `LimitedHorizontalVertical` list tactic. Before, the sum skipped a binary argument, so the closure overflowed
/// after a first row of 150 columns (pyo3 `PyCapsule::new_with_value_and_destructor`). The source is the pinned
/// rustfmt output in both styles.
#[test]
fn a_cast_argument_counts_toward_the_call_width() {
    let source = br#"fn a() {
    let capsule = PyCapsule::new_with_value_and_destructor(
        py,
        (&mut dropped) as *mut _ as usize,
        c"borrowed_ptr_constructors",
        |ptr, _| unsafe { core::ptr::write(ptr as *mut bool, true) },
    )
    .unwrap();
    let capsule = PyCapsule::new_with_value_and_destructor(
        py,
        x as *mut _,
        "borrowed_ptr_constructors_and_more_text_and_more",
        |ptr, _| unsafe { core::ptr::write(ptr as *mut bool, true) },
    );
}
"#;
    let joined = br#"fn a() {
    let capsule = PyCapsule::new_with_value_and_destructor(py, (&mut dropped) as *mut _ as usize, c"borrowed_ptr_constructors", |ptr, _| unsafe { core::ptr::write(ptr as *mut bool, true) }).unwrap();
    let capsule = PyCapsule::new_with_value_and_destructor(py, x as *mut _, "borrowed_ptr_constructors_and_more_text_and_more", |ptr, _| unsafe { core::ptr::write(ptr as *mut bool, true) });
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A free call overflows its final callback only when the row fits through the opening brace of the callback, as
/// in rustfmt's `last_item_shape`. Before, a flat callback after short arguments overflowed on a row of 112 columns
/// (arrow-buffer `from_bitwise_binary_op`). The second call is the control: its callback header fits and keeps
/// its braces. The source is the pinned rustfmt output in both styles.
#[test]
fn a_free_call_overflows_its_callback_only_when_the_header_fits() {
    let source = br#"fn a() {
    {
        let result = BooleanBuffer::from_bitwise_binary_op(
            left,
            left_offset,
            right,
            right_offset,
            len,
            |a, b| a & b,
        );
        let matches = BooleanArray::from_unary(array, |haystack| {
            finder.find(haystack).is_some() != negate && haystack.len() > minimum_length
        });
    }
}
"#;
    let joined = br#"fn a() {
    {
        let result = BooleanBuffer::from_bitwise_binary_op(left, left_offset, right, right_offset, len, |a, b| a & b);
        let matches = BooleanArray::from_unary(array, |haystack| {
            finder.find(haystack).is_some() != negate && haystack.len() > minimum_length
        });
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// An array element counts a brace macro of one row by its spelling, as rustfmt copies such a macro. Before, the
/// array had no width, so its calls were packed on shared rows (syn `TokenStream::from_iter([..])` with
/// `quote! { ty }`). The short array is the control: it fits and keeps one row. The source is the pinned rustfmt
/// output in both styles.
#[test]
fn an_array_element_counts_a_brace_macro_of_one_row() {
    let source = br#"fn a() {
    let tokens = TokenStream::from_iter([
        TokenTree::Group(Group::new(Delimiter::None, quote! { ty })),
        TokenTree::Punct(Punct::new('<', Spacing::Alone)),
        TokenTree::Ident(Ident::new("T", Span::call_site())),
        TokenTree::Punct(Punct::new('>', Spacing::Alone)),
    ]);
    let short = TokenStream::from_iter([group(quote! { ty }), punct('<')]);
}
"#;
    let joined = br#"fn a() {
    let tokens = TokenStream::from_iter([TokenTree::Group(Group::new(Delimiter::None, quote! { ty })), TokenTree::Punct(Punct::new('<', Spacing::Alone)), TokenTree::Ident(Ident::new("T", Span::call_site())), TokenTree::Punct(Punct::new('>', Spacing::Alone))]);
    let short = TokenStream::from_iter([group(quote! { ty }), punct('<')]);
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A borrowed closure does not count as one of several closures, so the final closure can overflow, as in rustfmt's
/// `args_have_many_closure`. Before, the two borrowed closures took a row for each argument (libm `test_sets`). The
/// second call is the control: two unborrowed closures keep a row for each argument. The source is the pinned
/// rustfmt output in both styles.
#[test]
fn a_borrowed_closure_does_not_prevent_the_overflow_of_the_last() {
    let source = br#"fn a() {
    {
        test_sets(ALL, &|v: f64| pow(f64::NEG_INFINITY, v), &|v: f64| {
            pow(-0.0, -v)
        });
        test_sets(
            ALL,
            |v: f64| pow(f64::NEG_INFINITY, v),
            |v: f64| pow(-0.0, -v) + pow(1.0, v),
        );
    }
}
"#;
    let joined = br#"fn a() {
    {
        test_sets(ALL, &|v: f64| pow(f64::NEG_INFINITY, v), &|v: f64| pow(-0.0, -v));
        test_sets(ALL, |v: f64| pow(f64::NEG_INFINITY, v), |v: f64| pow(-0.0, -v) + pow(1.0, v));
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A list gives each item a row when an item takes several rows in every layout (a block with a statement, a match
/// with arms or a line comment), unless only the last item does and it can overflow: a closure or a block
/// (`can_be_overflowed_expr`). Before, a nested call with a callback overflowed after a sibling argument (hyper-util
/// `serve_connection`, aws-config `first_try`) and an array packed a tuple with a block (weezl). The final closure is
/// the control. The source is the pinned rustfmt output in both styles.
#[test]
fn a_list_with_an_item_of_several_rows_takes_a_row_for_each_item() {
    let source = br#"async fn a() {
    {
        builder
            .serve_connection(
                stream,
                service_fn(|req| async move {
                    assert_eq!(req.headers().get("host"), None);
                    Ok::<_, hyper::Error>(Response::new(Full::<Bytes>::from("Hello, world")))
                }),
            )
            .await;
        let chain = CredentialsProviderChain::first_try(
            "provider1",
            provide_credentials_fn(|| async {
                tokio::time::sleep(Duration::from_millis(200)).await;
                Err(CredentialsError::not_loaded("no providers"))
            }),
        )
        .or_else("provider2", FallbackCredentials(Credentials::for_tests()));
        let inputs: &[(&str, &[u8])] = &[
            ("hello_world", b"Hello, world"),
            ("ramp_256", &{
                let mut r = [0u8; 256];
                r
            }),
        ];
        spawn(stream, |req| {
            log(req);
            respond(req)
        });
    }
}
"#;
    let joined = br#"async fn a() {
    {
        builder.serve_connection(stream, service_fn(|req| async move { assert_eq!(req.headers().get("host"), None); Ok::<_, hyper::Error>(Response::new(Full::<Bytes>::from("Hello, world"))) })).await;
        let chain = CredentialsProviderChain::first_try("provider1", provide_credentials_fn(|| async { tokio::time::sleep(Duration::from_millis(200)).await; Err(CredentialsError::not_loaded("no providers")) })).or_else("provider2", FallbackCredentials(Credentials::for_tests()));
        let inputs: &[(&str, &[u8])] = &[("hello_world", b"Hello, world"), ("ramp_256", &{ let mut r = [0u8; 256]; r })];
        spawn(stream, |req| { log(req); respond(req) });
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A literal of several rows takes several rows in every layout, so its list gives each item a row. Before, a tuple
/// overflowed a method call on a macro with a raw string of several rows (toml_parser `str![[r#"..."#]].raw()`). The
/// source is the pinned rustfmt output in both styles.
#[test]
fn a_literal_of_several_rows_takes_a_row_for_each_item() {
    let source = br##"fn a() {
    let cases = [
        (
            "a",
            str!["a"].raw(),
            str![[r#"
[]

"#]]
            .raw(),
        ),
        ("b", str!["b"].raw(), str![[r#"[]"#]].raw()),
    ];
    check(
        input,
        "first row
second row",
    );
}
"##;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A free call stays beside its binding when its sole argument then takes one row and the call also breaks after an
/// opening parenthesis below the binding (`prefer_next_line`). Before, the call moved below the binding and split
/// the inner list (scc `Arc::new(HashMap::with_capacity_and_hasher(..))`). The other two statements are the
/// controls: below the binding the first row ends in `vec![`, and the last call fits beside the binding.
/// The source is the pinned rustfmt output in both styles.
#[test]
fn a_free_call_stays_beside_its_binding_when_its_argument_takes_one_row() {
    let source = br#"fn a() {
    {
        let hashmap: Arc<HashMap<usize, usize, FnvBuildHasher>> = Arc::new(
            HashMap::with_capacity_and_hasher(48, FnvBuildHasher::default()),
        );
        let truthy_list_array_scalar =
            Scalar::new(ListArray::from_iter_primitive::<Int32Type, _, _>(vec![
                truthy_list_item_scalar.clone(),
            ]));
        let value_flat: Option<T> = Deserialize::deserialize(content::de::FlatMapDeserializer(
            &mut collect,
            PhantomData,
            self.is_human_readable,
        ))?;
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A final block of a tuple or an array overflows only when the earlier entries and its row through the opening
/// brace fit the call width (`last_item_shape`). Before, the block overflowed after an entry of 55 columns (pyo3
/// `Some((unsafe { .. }, unsafe { .. }))`). The call is the control: its earlier arguments are short. The source is
/// the pinned rustfmt output in both styles.
#[test]
fn a_final_block_of_a_tuple_overflows_only_within_the_call_width() {
    let source = br#"fn a() {
    {
        let pair = Some((
            unsafe { key.assume_borrowed_unchecked(py).to_owned() },
            unsafe { value.assume_borrowed_unchecked(py).to_owned() },
        ));
        let x = [
            unsafe { key.assume_borrowed_unchecked(py).to_owned() },
            unsafe { value.assume_borrowed_unchecked(py).to_owned() },
        ];
        consume_values(first_argument_value, second_argument_value, unsafe {
            value.assume_borrowed_unchecked(py).to_owned()
        });
    }
}
"#;
    let joined = br#"fn a() {
    {
        let pair = Some((unsafe { key.assume_borrowed_unchecked(py).to_owned() }, unsafe { value.assume_borrowed_unchecked(py).to_owned() }));
        let x = [unsafe { key.assume_borrowed_unchecked(py).to_owned() }, unsafe { value.assume_borrowed_unchecked(py).to_owned() }];
        consume_values(first_argument_value, second_argument_value, unsafe { value.assume_borrowed_unchecked(py).to_owned() });
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// The first bound of a generic parameter takes the continuation indent when the parameter's bounds take a row
/// each, as a where bound does. Before, the inputs of `Fn(..)` stood one level left (windows-future,
/// windows-collections `F: Fn(..) -> Result<()> + Send`). The source is the pinned rustfmt output in both styles.
#[test]
fn the_first_bound_of_a_parameter_takes_the_continuation_indent() {
    let source = br#"fn handler<
    K: windows_core::RuntimeType + 'static,
    F: Fn(
            windows_core::Ref<IObservableMap<K, V>>,
            windows_core::Ref<IMapChangedEventArgs<K>>,
        ) -> windows_core::Result<()>
        + Send
        + 'static,
>(
    f: F,
) {
}
"#;
    let joined =
        br#"fn handler<K: windows_core::RuntimeType + 'static, F: Fn(windows_core::Ref<IObservableMap<K, V>>, windows_core::Ref<IMapChangedEventArgs<K>>) -> windows_core::Result<()> + Send + 'static>(f: F) {}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// An operand with a line comment takes several rows, so the binary expression breaks before its operator. Rustfmt
/// keeps such an operand beside a block opening or beside a prefix of at most one indent (`rewrite_pairs_one_line`).
/// Before, the call stayed beside `ax *` (pxfm `bk.fma(..)` with commented constants). The second and third
/// statements are the controls. The source is the pinned rustfmt output in both styles.
#[test]
fn an_operand_with_a_line_comment_breaks_before_its_operator() {
    let source = br#"fn a() {
    let e = ax
        * bk.fma(
            x4,
            f64::from_bits(0x3c76a09e667f3bcd), // 2^-55.5
            f64::from_bits(0x39b0000000000000), // 2^-100
        );
    let e = x * bk.fma(
        x4,
        f64::from_bits(0x3c76a09e667f3bcd), // 2^-55.5
        f64::from_bits(0x39b0000000000000), // 2^-100
    );
    let n = data_layout.buffers.len() + {
        // If the layout has a null buffer by Arrow spec.
        usize::from(data_layout.can_contain_null_mask)
    };
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A keyword that starts an operand leaves a prefix operator after one space. Before, the width of `return -1.0`
/// counted a binary minus and `return !x` counted no space, so arm comments aligned one column off (pxfm
/// `cotpi`). The source is the pinned rustfmt output in both styles.
#[test]
fn a_prefix_operator_after_return_counts_one_space() {
    let source = br#"fn a() {
    match k & 127 {
        32 => return 1.0,  // cotpi(n + 1/4) = 1
        96 => return -1.0, // cotpi(n + 3/4) = -1
        _ => {}
    }
    match k {
        32 => return x,  // one
        96 => return !x, // two
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// The parameters of a function pointer stand behind its binder. With an attribute such as `#[a(b)]` in the binder, an
/// empty list got the input of the attribute, so the formatter declined the file.
#[test]
fn a_function_pointer_finds_its_parameters_behind_the_binder() {
    let source = b"type A=for<#[a(b)]'a>fn( );\ntype B=for<#[a(b)]'a>extern \"C(\" fn( );\n";
    let expected = b"type A = for<#[a(b)] 'a> fn();\ntype B = for<#[a(b)] 'a> extern \"C(\" fn();\n";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
}

/// The trailing comments of a function pointer's parameters align as those of a function do. Before, each comment
/// followed its own parameter (ring `unsafe extern "C" fn(r: *mut Limb, // ..`). The function is the control. The
/// source is the pinned rustfmt output in both styles.
#[test]
fn the_comments_of_function_pointer_parameters_align() {
    let source = br#"pub struct PrivateKeyOps {
    point_mul_impl: unsafe extern "C" fn(
        r: *mut Limb,          // [3][num_limbs]
        p_scalar: *const Limb, // [num_limbs]
        p_x: *const Limb,      // [num_limbs]
    ),
    point_mul: fn(
        r: Limb,          // [3][num_limbs]
        p_scalar: Limbbb, // [num_limbs]
    ),
}

fn f(
    r: *mut Limb,          // [3][num_limbs]
    p_scalar: *const Limb, // [num_limbs]
) {
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A macro call whose expression arguments pass the call width wraps them below the pattern too, so it keeps its
/// opening row beside `in`, as a function call does. Before, the chain moved below `in` (wide `simd_chunks!(..)
/// .chain(..)`). The function call is the control. The source is the pinned rustfmt output in both styles.
#[test]
fn a_macro_receiver_that_wraps_its_arguments_stays_beside_in() {
    let source = br#"fn reduced() {
    for [value, other] in simd_chunks!(
        [1, 2, T::MIN + 1, T::MIN, 6, -8, 12, 9],
        [17, -18, 1, 1, 19, -5, -1, -9],
    )
    .chain(random_iter())
    {
        let expected = 1;
    }
    for [value, other] in simd_chunks(
        [1, 2, T::MIN + 1, T::MIN, 6, -8, 12, 9],
        [17, -18, 1, 1, 19, -5, -1, -9],
    )
    .chain(random_iter())
    {
        let expected = 1;
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A slice type keeps one space after `const`, `mut` or a lifetime, so the width of `*const [u8]` and
/// `&'static [u8]` counts it. Before, each such slice was one column short, and an initializer of 101 columns
/// stayed beside its binding (cssparser `as *const [MaybeUninit<u8>]`). The last statement is the control: it ends
/// at column 100. The source is the pinned rustfmt output in both styles.
#[test]
fn a_slice_type_counts_its_space_after_const_or_a_lifetime() {
    let source = br#"fn a() {
    {
        let input_bytes =
            unsafe { &*(input.as_bytes() as *const [u8] as *const [MaybeUninit<u8>]) };
        let input_bytes =
            unsafe { &*(input.as_bytes() as &'static [u8] as &'static [MaybeUninit]) };
        let input_bytes =
            unsafe { &*(input.as_bytes() as *mut [u8] as *mut [MaybeUninit<u8, u8>]) };
        let input_bytes = unsafe { ptr_cast(input.as_bytes(), the_type_of_value_xx, other_arg_xx) };
    }
}
"#;
    let joined = br#"fn a() {
    {
        let input_bytes = unsafe { &*(input.as_bytes() as *const [u8] as *const [MaybeUninit<u8>]) };
        let input_bytes = unsafe { &*(input.as_bytes() as &'static [u8] as &'static [MaybeUninit]) };
        let input_bytes = unsafe { &*(input.as_bytes() as *mut [u8] as *mut [MaybeUninit<u8, u8>]) };
        let input_bytes = unsafe { ptr_cast(input.as_bytes(), the_type_of_value_xx, other_arg_xx) };
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A repeat array is a pair, not a list: below its binding it takes one row unless a record in it must break
/// (`prefer_next_line`). Before, a repeat array with a short record stayed beside its binding at column 101
/// (brotli-decompressor `[HuffmanCode { .. }; LITERAL_TABLE_WINDOW]`). The wide record is the control. The source
/// is the pinned rustfmt output in both styles.
#[test]
fn a_repeat_array_moves_below_its_binding_as_one_row() {
    let source = br#"static EMPTY_LITERAL_TABLE: LiteralTable =
    [HuffmanCode { value: 0, bits: 0 }; LITERAL_TABLE_WINDOW];
const _: [(); 1] =
    [(); (BROTLI_HUFFMAN_MAX_SIZE_258 as usize <= INSERT_COPY_TABLE_WINDOW) as usize];
static WIDE: LiteralTable = [HuffmanCode {
    value: 0,
    bits: 0,
    extra_field_name: 0,
}; LITERAL_TABLE_WINDOW];
"#;
    let joined =
        br#"static EMPTY_LITERAL_TABLE: LiteralTable = [HuffmanCode { value: 0, bits: 0 }; LITERAL_TABLE_WINDOW];
const _: [(); 1] = [(); (BROTLI_HUFFMAN_MAX_SIZE_258 as usize <= INSERT_COPY_TABLE_WINDOW) as usize];
static WIDE: LiteralTable = [HuffmanCode { value: 0, bits: 0, extra_field_name: 0 }; LITERAL_TABLE_WINDOW];
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A callee of fewer than four characters keeps its sole binary argument beside it, and the operators break
/// (`combine_arg_with_callee`). Before, the argument took its own row of up to 283 columns (icu_properties
/// `GCG((1 << ..) | ..)`, pest `.op(..)`). The four-character callee is the control. The source is the pinned rustfmt
/// output in both styles.
#[test]
fn a_short_callee_keeps_its_binary_argument_and_breaks_the_operators() {
    let source = br#"pub const CasedLetter: GeneralCategoryGroup = GCG((1 << (GC::UppercaseLetter as u32))
    | (1 << (GC::LowercaseLetter as u32))
    | (1 << (GC::TitlecaseLetter as u32)));
pub const CasedLetter: GeneralCategoryGroup = GCGX(
    (1 << (GC::UppercaseLetter as u32))
        | (1 << (GC::LowercaseLetter as u32))
        | (1 << (GC::TitlecaseLetter as u32)),
);

fn a() {
    {
        builder.op(Op::infix(Rule::times, Assoc::Left)
            | Op::infix(Rule::divide, Assoc::Left)
            | Op::infix(Rule::modulus, Assoc::Left));
    }
}
"#;
    let joined =
        br#"pub const CasedLetter: GeneralCategoryGroup = GCG((1 << (GC::UppercaseLetter as u32)) | (1 << (GC::LowercaseLetter as u32)) | (1 << (GC::TitlecaseLetter as u32)));
pub const CasedLetter: GeneralCategoryGroup = GCGX((1 << (GC::UppercaseLetter as u32)) | (1 << (GC::LowercaseLetter as u32)) | (1 << (GC::TitlecaseLetter as u32)));

fn a() {
    {
        builder.op(Op::infix(Rule::times, Assoc::Left) | Op::infix(Rule::divide, Assoc::Left) | Op::infix(Rule::modulus, Assoc::Left));
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A brace macro of one row is copied as written, so it moves below its binding when it fits only there
/// (`prefer_next_line`). Before, it stayed beside the binding at column 105 (pyo3-macros-backend `quote! { .. }`). The
/// shorter macro is the control. The source is the pinned rustfmt output in both styles.
#[test]
fn a_brace_macro_of_one_row_moves_below_its_binding() {
    let source = br#"fn a() {
    {
        {
            {
                let arg =
                    quote! { unsafe { #pyo3_path::impl_::extract_argument::#cast_fn(#py, #slf) } };
                let arg = quote! { unsafe { #pyo3_path::impl_::extract_argument::#cast_fn(#py) } };
            }
        }
    }
}
"#;
    let joined = br#"fn a() {
    {
        {
            {
                let arg = quote! { unsafe { #pyo3_path::impl_::extract_argument::#cast_fn(#py, #slf) } };
                let arg = quote! { unsafe { #pyo3_path::impl_::extract_argument::#cast_fn(#py) } };
            }
        }
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A call with a final `.await` moves below its binding when only there its final block opens on the first row
/// (`prefer_next_line`: beside the binding the first row would end in `(`). Before, the `.await` hid the call, and
/// its arguments took a row each beside the binding. The sole block argument is the control: it keeps one row below
/// the binding. The source is the pinned rustfmt output in both styles.
#[test]
fn an_awaited_call_moves_below_its_binding_to_open_its_final_block() {
    let source = br#"fn a() {
    {
        {
            let (mut client, mut server) =
                join(first_argument_is_long_value_xxxxxxxxxxxxx, async move {
                    server.perform().await.unwrap()
                })
                .await;
            let mut join =
                task::spawn(async { tokio::join!(biased; pending::<Infallible>(), async { 1 }) });
        }
    }
}
"#;
    let joined = br#"fn a() {
    {
        {
            let (mut client, mut server) = join(first_argument_is_long_value_xxxxxxxxxxxxx, async move { server.perform().await.unwrap() }).await;
            let mut join = task::spawn(async { tokio::join!(biased; pending::<Infallible>(), async { 1 }) });
        }
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A tuple field attribute takes its own row when the field type then cannot fit beside it with its comma
/// (`rewrite_struct_field`: the type moves to a new row when its one-row form does not fit after the attribute).
/// Before, the attribute stayed beside the type and the type arguments took a row each. The second field is the
/// control: at exactly 100 columns it keeps its attribute beside it. The source is the pinned rustfmt output in both
/// styles.
#[test]
fn a_tuple_field_attribute_takes_its_own_row_when_the_type_cannot_follow() {
    let source = br#"struct Wrapper<'a>(
    #[cfg(feature = "an-unusually-long-feature-name")]
    &'a Vec<(u32, &'a BTreeMap<bool, String>, Option<HashMap<u64, u64>>)>,
    #[cfg(not(feature = "an-unusually-long-feature-name"))] Vec<(u32, &'a BTreeMap<bool, String>)>,
    #[allow(dead_code)] u8,
);
"#;
    let joined =
        br#"struct Wrapper<'a>(#[cfg(feature = "an-unusually-long-feature-name")] &'a Vec<(u32, &'a BTreeMap<bool, String>, Option<HashMap<u64, u64>>)>, #[cfg(not(feature = "an-unusually-long-feature-name"))] Vec<(u32, &'a BTreeMap<bool, String>)>, #[allow(dead_code)] u8);
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A chain with an attribute before its receiver starts on the receiver row, and its links indent from there. A chain
/// with an attributed argument before its last link takes a row for each link (rustfmt writes the attribute on its own
/// row, so the argument spans rows: `rewrite_chain`). Before, the attribute took the chain start, the links of the
/// attributed chain stayed at the receiver indentation, and the outer chain kept its first method beside the receiver.
/// The source is the pinned rustfmt output in both styles.
#[test]
fn an_attributed_chain_indents_its_links_from_the_receiver() {
    let source = br#"fn a() {
    let conf = ProviderConfig::empty()
        .with_profile_config(
            Some(
                #[allow(deprecated)]
                ProfileFiles::builder()
                    .with_file(
                        #[allow(deprecated)]
                        ProfileFileKind::Config,
                        "conf",
                    )
                    .build(),
            ),
            None,
        )
        .with_fs(fs);
    let files = Some(
        #[allow(deprecated)]
        ProfileFiles::builder()
            .with_file(ProfileFileKind::Config, "conf")
            .build(),
    );
}
"#;
    let joined = br#"fn a() {
    let conf = ProviderConfig::empty().with_profile_config(Some(#[allow(deprecated)] ProfileFiles::builder().with_file(#[allow(deprecated)] ProfileFileKind::Config, "conf").build()), None).with_fs(fs);
    let files = Some(#[allow(deprecated)] ProfileFiles::builder().with_file(ProfileFileKind::Config, "conf").build());
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A list with several arguments gives each argument a row when an argument that cannot overflow takes several rows:
/// a record wider than the record limit or a macro group that keeps the row breaks of its source (`definitive_tactic`;
/// with several arguments rustfmt overflows only a closure or a block, `can_be_overflowed_expr`). Before, the list
/// stayed on the opening row and the rows of each argument followed in the middle of the list. The source is the
/// pinned rustfmt output in both styles. Its spelling on one row keeps another open defect: the formatter adds no
/// comma inside `vec!`.
#[test]
fn a_list_with_a_multi_row_argument_gives_each_argument_a_row() {
    let source = br#"fn a() {
    {
        assert_patch_composition(
            Patch(vec![Edit {
                old: 1..3,
                new: 1..4,
            }]),
            Patch(vec![Edit {
                old: 3..5,
                new: 3..6,
            }]),
        );
    }
    invoke_empty(
        &mcp_client,
        "update_user",
        Some(json!({
            "user_id": seeds::names::USER,
            "active": false
        })),
    )
    .await;
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// A generic parameter list takes a row for each parameter when a tuple type in it takes several rows (the tuple
/// passes the call width, so the parameter spans rows and `definitive_tactic` gives the list a row per item). Before,
/// the list stayed on the name row because its flat width fit, and the tuple rows followed `<T: JsTuple7 = (`. The two
/// short defaults are the control. The source is the pinned rustfmt output in both styles.
#[test]
fn a_generic_list_with_a_multi_row_tuple_type_takes_a_row_per_parameter() {
    let source = br#"extern "C" {
    pub fn get6<
        T: JsTuple7 = (
            JsValue,
            JsValue,
            JsValue,
            JsValue,
            JsValue,
            JsValue,
            JsValue,
        ),
    >(
        this: &ArrayTuple<T>,
    ) -> <T as JsTuple7>::T7;
    pub fn get2<T: JsTuple2 = (JsValue, JsValue)>(this: &ArrayTuple<T>) -> <T as JsTuple2>::T2;
    pub fn get3<T: JsTuple3 = Foo>(
        this: &ArrayTuple<T>,
        that: &ArrayTuple<T>,
        other: &ArrayTuple<T>,
    ) -> <T as JsTuple3>::T3;
}
"#;
    let joined = br#"extern "C" {
    pub fn get6<T: JsTuple7 = (JsValue, JsValue, JsValue, JsValue, JsValue, JsValue, JsValue)>(this: &ArrayTuple<T>) -> <T as JsTuple7>::T7;
    pub fn get2<T: JsTuple2 = (JsValue, JsValue)>(this: &ArrayTuple<T>) -> <T as JsTuple2>::T2;
    pub fn get3<T: JsTuple3 = Foo>(this: &ArrayTuple<T>, that: &ArrayTuple<T>, other: &ArrayTuple<T>) -> <T as JsTuple3>::T3;
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// An assignment value moves below `=` when it takes several rows beside `=` and one row below it. The formatter renders
/// the statement both ways and applies that rule of `choose_rhs` (`prefer_next_line`: the lower render has no line
/// break, and its row leaves the semicolon column free). Before, width measures predicted the position, and these
/// values stayed beside `=` and broke. The chain that takes several rows in both positions is the control. The source
/// is the pinned rustfmt output in both styles.
#[test]
fn an_assignment_value_moves_below_its_binding_when_it_then_takes_one_row() {
    let source = br#"fn a() {
    {
        output_chunk[1] =
            encode_table[((input_chunk[0] << 4 | input_chunk[1] >> 4) & LOW_SIX_BITS_U8) as usize];
    }
    let t =
        std::thread::spawn(move || async_std::task::block_on(async { rx2.stream().next().await }));
    {
        let hour =
            one_to_two_digits_no_padding(unsafe { Hours::new_unchecked(self.hour()) }.expand());
    }
    let response = client
        .get("https://example.com/a/very/long/path/that/keeps/going/and/going")
        .send()
        .await?;
}
"#;
    let joined = br#"fn a() {
    {
        output_chunk[1] = encode_table[((input_chunk[0] << 4 | input_chunk[1] >> 4) & LOW_SIX_BITS_U8) as usize];
    }
    let t = std::thread::spawn(move || async_std::task::block_on(async { rx2.stream().next().await }));
    {
        let hour = one_to_two_digits_no_padding(unsafe { Hours::new_unchecked(self.hour()) }.expand());
    }
    let response = client.get("https://example.com/a/very/long/path/that/keeps/going/and/going").send().await?;
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A macro group whose source rows do not start at multiples of four columns gets the layout of a call, as rustfmt
/// formats a macro whose arguments parse as expressions. A group whose rows follow the indentation keeps them, so
/// formatted code stays as it is. Before, every group with source line breaks kept its rows, also with two-space
/// indentation. The source is the pinned rustfmt output in both styles. Pinned rustfmt formats the two-space spelling
/// to the source.
#[test]
fn a_macro_group_with_unaligned_source_rows_takes_the_layout_of_a_call() {
    let source = br#"fn a() {
    if ready {
        assert_eq!(
            BrotliGetRemainingBytes(&reader) as usize,
            (input.len() * 8 - consumed) / 8
        );
        let message = format!(
            "{} bytes remain after {} were consumed from the reader",
            remaining_bytes, consumed
        );
    }
}
"#;
    let unaligned = br#"fn a() {
  if ready {
    assert_eq!(
      BrotliGetRemainingBytes(&reader) as usize,
      (input.len() * 8 - consumed) / 8
    );
    let message = format!(
      "{} bytes remain after {} were consumed from the reader",
      remaining_bytes, consumed
    );
  }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(unaligned, source, Edition::E2024, style);
    }
}

/// A foreign static has no value, so its type reserves only the semicolon: a row of 100 columns stays (`rewrite_static`).
/// An associated constant without a value still reserves a space and `=`. Before, the foreign static also reserved
/// them and moved its type to a new row at 99 columns. The rows of 99, 100 and 101 columns are the controls. The source
/// is the pinned rustfmt output in both styles.
#[test]
fn a_foreign_static_reserves_only_its_semicolon() {
    let source = br#"extern "C" {
    pub static NSTextEncodingNameDocumentAttribute: &'static NSAttributedStringDocumentXXXXXXXXKey;
    pub static NSTextEncodingNameDocumentAttribute: &'static NSAttributedStringDocumentXXXXXXXXXKey;
    pub static NSTextEncodingNameDocumentAttribute:
        &'static NSAttributedStringDocumentXXXXXXXXXXKey;
}
trait T {
    const NSTextEncodingNameDocumentAttribute: &'static NSAttributedStringDocumentXXXXXXXXXXXXXKey;
    const NSTextEncodingNameDocumentAttribute:
        &'static NSAttributedStringDocumentXXXXXXXXXXXXXXKey;
    const NSTextEncodingNameDocumentAttribute:
        &'static NSAttributedStringDocumentXXXXXXXXXXXXXXXKey;
}
"#;
    let joined = br#"extern "C" {
    pub static NSTextEncodingNameDocumentAttribute: &'static NSAttributedStringDocumentXXXXXXXXKey;
    pub static NSTextEncodingNameDocumentAttribute: &'static NSAttributedStringDocumentXXXXXXXXXKey;
    pub static NSTextEncodingNameDocumentAttribute: &'static NSAttributedStringDocumentXXXXXXXXXXKey;
}
trait T {
    const NSTextEncodingNameDocumentAttribute: &'static NSAttributedStringDocumentXXXXXXXXXXXXXKey;
    const NSTextEncodingNameDocumentAttribute: &'static NSAttributedStringDocumentXXXXXXXXXXXXXXKey;
    const NSTextEncodingNameDocumentAttribute: &'static NSAttributedStringDocumentXXXXXXXXXXXXXXXKey;
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A block keeps its body beside the braces only when the body takes one row. A function call as the sole argument of
/// another call must fit the call width of 60 columns, so that call takes several rows (`last_item_shape` for a nested
/// call). Before, `unsafe { cvt(..` stayed on the brace row while its arguments broke below it. The qualified path call
/// is the control: it keeps one row. The source is the pinned rustfmt output in both styles.
#[test]
fn a_block_with_a_wide_nested_call_takes_rows_of_its_own() {
    let source = br#"fn f() {
    {
        unsafe {
            cvt(ffi::X509_VERIFY_PARAM_set_flags_xxxxxxxxxxxxxx(
                self.as_ptr(),
            ))
            .map(|_| ())
        }
    }
    {
        unsafe {
            cvt(ffi::X509_VERIFY_PARAM_set_flags(
                self.as_ptr(),
                flags.bits(),
            ))
        }
    }
    {
        unsafe {
            Ok(ffi::X509_VERIFY_PARAM_set_flags(
                self.as_ptr(),
                flags.bits(),
            ))
        }
    }
    {
        unsafe { Ok(<DefaultAllocator as Allocator<Const<R>, Const<C>>>::assume_init(out, x)) }
    }
    {
        unsafe {
            foo_bar(ffi::X509_VERIFY_PARAM_set_flags(
                self.as_ptr(),
                flags.bits(),
            ))
        }
    }
}
"#;
    let joined = br#"fn f() {
    {
        unsafe { cvt(ffi::X509_VERIFY_PARAM_set_flags_xxxxxxxxxxxxxx(self.as_ptr())).map(|_| ()) }
    }
    {
        unsafe { cvt(ffi::X509_VERIFY_PARAM_set_flags(self.as_ptr(), flags.bits())) }
    }
    {
        unsafe { Ok(ffi::X509_VERIFY_PARAM_set_flags(self.as_ptr(), flags.bits())) }
    }
    {
        unsafe { Ok(<DefaultAllocator as Allocator<Const<R>, Const<C>>>::assume_init(out, x)) }
    }
    {
        unsafe { foo_bar(ffi::X509_VERIFY_PARAM_set_flags(self.as_ptr(), flags.bits())) }
    }
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A macro whose name with `!` is shorter than four columns keeps a multiline method chain beside its opening
/// parenthesis in both styles (`combine_arg_with_callee`). Before, style 2024 gave the chain its own rows, as for a
/// longer name such as `assert!`. The source is the pinned rustfmt output in both styles.
#[test]
fn a_short_macro_name_keeps_its_chain_beside_the_parenthesis() {
    let source = br#"fn reduced() {
    let builder = p!(TlsConnector::builder()
        .add_root_certificate(root_ca_certificate_value_long)
        .build());
    p!(TlsConnector::builder()
        .add_root_certificate(root_ca_certificate_value)
        .build_this_one());
}
"#;
    let joined = br#"fn reduced() {
    let builder = p!(TlsConnector::builder().add_root_certificate(root_ca_certificate_value_long).build());
    p!(TlsConnector::builder().add_root_certificate(root_ca_certificate_value).build_this_one());
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A macro call behind a prefix operator such as `&` moves below `=` when it then fits on one row, as a macro call
/// without the operator does (`prefer_next_line`). Before, the operator hid the macro call, and its argument took a
/// row of its own beside the binding. The function call and the value that fits are the controls. The source is the
/// pinned rustfmt output in both styles.
#[test]
fn a_borrowed_macro_call_moves_below_its_binding_as_one_row() {
    let source = br#"const COMPACT_BASEPOINT: &[u8] =
    &hex!("05 8e38fc4ffe677662dde8e1a63fbcd45959d2a4c3004d27e98c4fedf2d0c14c01");
static COMPACT_BASEPOINT: &[u8] =
    &hex_literal_x("05 8e38fc4ffe677662dde8e1a63fbcd45959d2a4c3004d27e9");
const DEFAULT_TIMEOUT_FOR_THE_CLIENT: Duration = Duration::from_secs(DEFAULT_SECONDS_VALUE_XX);
fn f() {
    let compact_basepoint: &[u8] =
        &hex!("05 8e38fc4ffe677662dde8e1a63fbcd45959d2a4c3004d27e98c4fed");
}
"#;
    let joined =
        br#"const COMPACT_BASEPOINT: &[u8] = &hex!("05 8e38fc4ffe677662dde8e1a63fbcd45959d2a4c3004d27e98c4fedf2d0c14c01");
static COMPACT_BASEPOINT: &[u8] = &hex_literal_x("05 8e38fc4ffe677662dde8e1a63fbcd45959d2a4c3004d27e9");
const DEFAULT_TIMEOUT_FOR_THE_CLIENT: Duration = Duration::from_secs(DEFAULT_SECONDS_VALUE_XX);
fn f() {
    let compact_basepoint: &[u8] = &hex!("05 8e38fc4ffe677662dde8e1a63fbcd45959d2a4c3004d27e98c4fed");
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// A `macro_rules!` definition keeps its source when the rewrite of an expansion would pass the limit, as rustfmt keeps
/// a body that it cannot fit. Before, the formatter joined `compile_error!(` and its long string into a row of 102
/// columns. A matcher row can still pass the limit: style 2024 keeps a short block in double braces on it (the
/// control). The source is the pinned rustfmt output in both styles; the control is the style 2024 output.
#[test]
fn a_macro_definition_keeps_an_expansion_that_cannot_fit() {
    let source = br#"macro_rules! __require_serde_not_serde_core {
    () => {
        ::core::compile_error!(
            "Serde derive requires a dependency on the serde crate, not serde_core"
        );
    };
}
macro_rules! short {
    () => {
        ::core::compile_error!("Serde derive requires a dependency on the serde crate");
    };
}
fn f() {
    ::core::compile_error!(
        "Serde derive requires a dependency on the serde crate, not serde_core_x"
    );
}
"#;
    let matcher = br#"#[macro_export]
macro_rules! uuid_handle {
    ($uuid:expr) => {{ $crate::Handle::Uuid($crate::uuid::uuid!($uuid), core::marker::PhantomData) }};
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
    check(matcher, matcher, Edition::E2024, StyleEdition::E2024);
}

/// A `return` in a macro definition gets no semicolon, so it can fill the row of 100 columns, as in rustfmt.
/// Before, the formatter kept one column free and split this body.
#[test]
fn a_return_in_a_definition_fills_the_row() {
    let source = b"macro_rules! bail {
    ($context:expr, $kind:expr, source: $source:expr $(,)?) => {
        return ::core::result::Result::Err($crate::Error::new($context, $kind).with_source($source))
    };
}
";
    check_launch_pairs(source, source);
}

/// Block documentation moves with its item, as in rustfmt. Before, its rows stayed at the old indentation. Rustdoc removes
/// only the blanks that all rows have, and a `*` only when each row has one in the same column. So the code behind `Title`
/// would become a paragraph, and the list too. Rustfmt moves these rows. The formatter keeps them.
#[test]
fn block_documentation_moves_when_it_shows_the_same_text() {
    let source = b"pub trait OpenOptionsExt {
        /*!
          Set mode bits for new inode creation.

          This is masked out by umask as well.
        */
  /**
    * The mode.
  */
    fn mode(&mut self, mode: mode_t) -> &mut Self;
        /** Title

          let a = b();
        */
    fn code();
        /**
         * One
           * Two
         */
    fn list();
}
";
    let expected = b"pub trait OpenOptionsExt {
    /*!
      Set mode bits for new inode creation.

      This is masked out by umask as well.
    */
    /**
     * The mode.
     */
    fn mode(&mut self, mode: mode_t) -> &mut Self;
    /** Title

          let a = b();
        */
    fn code();
    /**
         * One
           * Two
         */
    fn list();
}
";
    check_launch_pairs(source, expected);
}

/// An empty where clause behind a return type stays on the row, as in the pinned target of rustfmt. Rustfmt moves it
/// from its own row to column 0. Before, the formatter did the same and gave the brace one more row.
#[test]
fn an_empty_where_clause_stays_on_the_row() {
    let source = b"impl K {
    fn a() -> u8
    where
    {
        1
    }
}
trait T {
    fn a() -> u8
    where;
}
";
    let expected = b"impl K {
    fn a() -> u8 where {
        1
    }
}
trait T {
    fn a() -> u8 where;
}
";
    check_launch_pairs(source, expected);
}

/// A trailing comma in an attribute list stays, but it does not count toward the 70-column width of the list
/// (`attr_fn_like_width`; `definitive_tactic` measures the horizontal list without its trailing separator). Before,
/// `all(..,)` with 70 columns of arguments took a row for each argument. The list of 71 columns is the control. The
/// source is the pinned rustfmt output in both styles.
#[test]
fn a_trailing_comma_does_not_count_toward_the_attribute_list_width() {
    let source = br#"#[cfg(all(feature = "Document", feature = "DomQuad", feature = "DomRectReadOnly",))]
fn a() {}
#[cfg(all(feature = "Document", feature = "DomQuad",))]
fn b() {}
#[cfg(all(feature = "Document", feature = "DomQuad", feature = "DomRectReadOnly"))]
fn c() {}
#[cfg(all(
    feature = "Document",
    feature = "DomQuad",
    feature = "DomRectReadOnly",
    feature = "Text",
    feature = "X"
))]
fn d() {}
#[cfg(all(
    feature = "Document",
    feature = "DomQuad",
    feature = "DomRectReadOnlyX",
))]
fn e() {}
"#;
    let joined = br#"#[cfg(all(feature = "Document", feature = "DomQuad", feature = "DomRectReadOnly",))]
fn a() {}
#[cfg(all(feature = "Document", feature = "DomQuad",))]
fn b() {}
#[cfg(all(feature = "Document", feature = "DomQuad", feature = "DomRectReadOnly"))]
fn c() {}
#[cfg(all(feature = "Document", feature = "DomQuad", feature = "DomRectReadOnly", feature = "Text", feature = "X"))]
fn d() {}
#[cfg(all(feature = "Document", feature = "DomQuad", feature = "DomRectReadOnlyX",))]
fn e() {}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// Comments after the last predicate of a where clause keep the indentation of the predicates. Before, the clause had
/// already closed, and they started at column 0. The source is the pinned rustfmt output in both styles.
#[test]
fn comments_after_the_last_where_predicate_keep_its_indentation() {
    let source = br#"impl<T> Foo for Bar<T>
where
    T: Scalar,
    DefaultAllocator: Allocator<D> + Allocator<DimNameSum<D, U1>>,
    // + Allocator<T1, D>
    // + Allocator<D>,
{
    fn f() {}
}
fn g<T>()
where
    T: Scalar,
    // trailing note
{
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
    }
}

/// In a packed array, the last value and its comma can end at the limit. Each earlier value leaves one column free for
/// the next separator. Before, the last value also left that column free and moved to a row of its own. The `seed`
/// rows are the control. The source is the pinned rustfmt output in both styles.
#[test]
fn the_last_packed_array_value_can_reach_the_limit() {
    let source = br#"pub static A: [u32; 24] = [
    2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 18, 22, 30, 38, 54, 70, 102, 134, 198, 326, 582, 1094, 2118,
];
fn f() {
    let seed = [
        1, 0, 0, 0, 23, 0, 0, 0, 200, 1, 0, 0, 210, 30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0,
    ];
}
"#;
    let joined =
        br#"pub static A: [u32; 24] = [2, 3, 4, 5, 6, 7, 8, 9, 10, 12, 14, 18, 22, 30, 38, 54, 70, 102, 134, 198, 326, 582, 1094, 2118];
fn f() {
    let seed = [1, 0, 0, 0, 23, 0, 0, 0, 200, 1, 0, 0, 210, 30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
}
"#;
    for style in STYLES {
        check(source, source, Edition::E2024, style);
        check(joined, source, Edition::E2024, style);
    }
}

/// Rustfmt fits the callee of a returned function in the width of the whole call. Then it adds the parentheses.
/// A callee that needs two rows puts its method below the receiver when the method fits there.
/// The formatter kept a row of 101 columns or wrapped the argument of the method. It never split the parentheses.
/// Rustfmt adds the column of the receiver to that row, so it also splits parentheses that fit. The formatter then
/// copied that split. The cases stand on both sides of each width. The target is the pinned rustfmt output in both
/// styles, except for the four method rows that hold `()` within 100 columns.
#[test]
fn a_returned_function_fits_its_callee_before_its_empty_parentheses() {
    let source = br#"fn savepoints() -> Result<()> {
    connection.with_savepoint("first", || {
        connection.with_savepoint("second", || -> anyhow::Result<Option<()>> {
            assert_eq!(connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, tex")?()?, vec![save1_text, save2_text],);
            assert_eq!(connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text")?()?, vec![save1_text, save2_text],);
            assert_eq!(connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len D")?()?, vec![save1_text, save2_text]);
            check(connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text")?()?, vec![save1_text, save2_text]);
            check(connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len D")?()?, vec![save1_text, save2_text]);
            check(connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len DE")?()?, vec![save1_text, save2_text]);
            connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.le")?()?;
            connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len")?()?;
            connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len DESCx")?()?;
            connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len DESC,x")?()?;
            connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.lenx")();
            connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len D")();
            Ok(None)
        })?;
        Ok(())
    })?;
    connection_for_the_second_savepoint.select::<String>("SELECT text FROM text ORDER BY text.idx ASC")?()?;
    connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len DESC, te")?()?;
    connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len DESC, tex")?()?;
    Ok(())
}
"#;
    let target = br#"fn savepoints() -> Result<()> {
    connection.with_savepoint("first", || {
        connection.with_savepoint("second", || -> anyhow::Result<Option<()>> {
            assert_eq!(
                connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, tex")?()?,
                vec![save1_text, save2_text],
            );
            assert_eq!(
                connection
                    .select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text")?()?,
                vec![save1_text, save2_text],
            );
            assert_eq!(
                connection
                    .select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len D")?(
                )?,
                vec![save1_text, save2_text]
            );
            check(
                connection
                    .select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text")?()?,
                vec![save1_text, save2_text],
            );
            check(
                connection
                    .select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len D")?(
                )?,
                vec![save1_text, save2_text],
            );
            check(
                connection.select::<String>(
                    "SELECT text FROM text ORDER BY text.idx ASC, text.len DE",
                )?()?,
                vec![save1_text, save2_text],
            );
            connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.le")?()?;
            connection
                .select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len")?()?;
            connection
                .select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len DESCx")?(
            )?;
            connection.select::<String>(
                "SELECT text FROM text ORDER BY text.idx ASC, text.len DESC,x",
            )?()?;
            connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.lenx")();
            connection.select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len D")(
            );
            Ok(None)
        })?;
        Ok(())
    })?;
    connection_for_the_second_savepoint
        .select::<String>("SELECT text FROM text ORDER BY text.idx ASC")?()?;
    connection
        .select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len DESC, te")?()?;
    connection
        .select::<String>("SELECT text FROM text ORDER BY text.idx ASC, text.len DESC, tex")?()?;
    Ok(())
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
    // Formatted code holds the split of rustfmt.
    let split = String::from_utf8_lossy(target).replace("?()?;", "?(\n)?;");
    check_launch_pairs(split.as_bytes(), target);
}

/// A called closure of several rows keeps its parentheses on its last row, until the closure itself needs a block.
/// Rustfmt subtracts the complete last row, `        })`, from the width behind `(|| {`. Behind a pattern of 76 columns
/// no width is left. Rustfmt then writes `})(` and `),` on two rows, and it moves a call with an argument to a block.
/// The cases stand on both sides of each width, and `size` is the width of the pattern. The target is the pinned
/// rustfmt output in both styles, except for `()` behind 79 columns and `(b)` behind 80.
#[test]
fn a_called_closure_of_several_rows_keeps_its_parentheses() {
    let source = br#"fn cells() {
    match cell {
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnIt => (|| { let size = 75; size })(),
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnItemLi => (|| { let size = 79; size })(),
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnItemLis => (|| { let size = 80; size })(),
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnIt => (|b| { let size = 75; size })(b),
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnItemLis => (|b| { let size = 80; size })(b),
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnItemList => (|b| { let size = 81; size })(b),
    }
}
"#;
    let target = br#"fn cells() {
    match cell {
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnIt => (|| {
            let size = 75;
            size
        })(),
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnItemLi => (|| {
            let size = 79;
            size
        })(),
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnItemLis => {
            (|| {
                let size = 80;
                size
            })()
        }
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnIt => (|b| {
            let size = 75;
            size
        })(b),
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnItemLis => (|b| {
            let size = 80;
            size
        })(b),
        Expression::FlexboxLayoutInfoCrossAxisWithMeasureOfEachCellAndEachRowOfAnItemList => {
            (|b| {
                let size = 81;
                size
            })(b)
        }
    }
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
}

/// A nested call leaves its sole argument the rest of its 60 columns. A macro group and an array pass that width on.
/// The formatter gave the call inside `vec!` or `[..]` a new 60 columns, so a record started on a row that rustfmt
/// ends at the opening parenthesis. A macro with several arguments moved below its caller as one row.
/// Each pair stands on both sides of the width. The target is the pinned rustfmt output in both styles.
#[test]
fn a_macro_group_and_an_array_inherit_the_nested_call_width() {
    let source = br#"fn actions() -> Result<Option<Vec<lsp::CodeActionOrCommand>>> {
    if overflow { return Ok(Some(vec![lsp::CodeActionId::CodeAction(lsp::CodeAction { title: "Remove unused variable".to_string(), kind: Some(CodeActionKind::QUICKFIX), ..Default::default() })])); }
    if separate { return Ok(Some(vec![lsp::CodeActionSet::CodeAction(lsp::CodeAction { title: "Remove unused variable".to_string(), kind: Some(CodeActionKind::QUICKFIX), ..Default::default() },)])); }
    if array { return Ok(Some([lsp::CodeActionOrNone::CodeAction(lsp::CodeAction { title: "Remove unused variable".to_string(), kind: Some(CodeActionKind::QUICKFIX), ..Default::default() })])); }
    if wide_array { return Ok(Some([lsp::CodeActionOrMacro::CodeAction(lsp::CodeAction { title: "Remove unused variable".to_string(), kind: Some(CodeActionKind::QUICKFIX), ..Default::default() })])); }
    Ok(Some(vec![lsp::CodeActionOrCommand::CodeAction(lsp::CodeAction { title: "Remove unused variable".to_string(), kind: Some(CodeActionKind::QUICKFIX), edit: Some(lsp::WorkspaceEdit { changes: Some([(lsp::Uri::from_file_path(path!("/file.rs")).unwrap(), vec![lsp::TextEdit { range: lsp::Range::new(lsp::Position::new(5, 4), lsp::Position::new(5, 27),), new_text: "".to_string(), }],)].into_iter().collect(),), ..Default::default() }), ..Default::default() },)]))
}
fn escaped() -> IResult<&'static [u8], &'static [u8]> {
    if fits { return Err(Err::Error(error_position!(&b"A\\"[..], ErrorKind::Escaped))); }
    if wraps { return Err(Err::Error(error_position!(&b"AB\\"[..], ErrorKind::Escaped))); }
    Err(Err::Error(error_position!(&b"\\"[..], ErrorKind::EscapedTransform)))
}
"#;
    let target = br#"fn actions() -> Result<Option<Vec<lsp::CodeActionOrCommand>>> {
    if overflow {
        return Ok(Some(vec![lsp::CodeActionId::CodeAction(lsp::CodeAction {
            title: "Remove unused variable".to_string(),
            kind: Some(CodeActionKind::QUICKFIX),
            ..Default::default()
        })]));
    }
    if separate {
        return Ok(Some(vec![lsp::CodeActionSet::CodeAction(
            lsp::CodeAction {
                title: "Remove unused variable".to_string(),
                kind: Some(CodeActionKind::QUICKFIX),
                ..Default::default()
            },
        )]));
    }
    if array {
        return Ok(Some([lsp::CodeActionOrNone::CodeAction(lsp::CodeAction {
            title: "Remove unused variable".to_string(),
            kind: Some(CodeActionKind::QUICKFIX),
            ..Default::default()
        })]));
    }
    if wide_array {
        return Ok(Some([lsp::CodeActionOrMacro::CodeAction(
            lsp::CodeAction {
                title: "Remove unused variable".to_string(),
                kind: Some(CodeActionKind::QUICKFIX),
                ..Default::default()
            },
        )]));
    }
    Ok(Some(vec![lsp::CodeActionOrCommand::CodeAction(
        lsp::CodeAction {
            title: "Remove unused variable".to_string(),
            kind: Some(CodeActionKind::QUICKFIX),
            edit: Some(lsp::WorkspaceEdit {
                changes: Some(
                    [(
                        lsp::Uri::from_file_path(path!("/file.rs")).unwrap(),
                        vec![lsp::TextEdit {
                            range: lsp::Range::new(
                                lsp::Position::new(5, 4),
                                lsp::Position::new(5, 27),
                            ),
                            new_text: "".to_string(),
                        }],
                    )]
                    .into_iter()
                    .collect(),
                ),
                ..Default::default()
            }),
            ..Default::default()
        },
    )]))
}
fn escaped() -> IResult<&'static [u8], &'static [u8]> {
    if fits {
        return Err(Err::Error(error_position!(&b"A\\"[..], ErrorKind::Escaped)));
    }
    if wraps {
        return Err(Err::Error(error_position!(
            &b"AB\\"[..],
            ErrorKind::Escaped
        )));
    }
    Err(Err::Error(error_position!(
        &b"\\"[..],
        ErrorKind::EscapedTransform
    )))
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
}

/// A nested call leaves its sole argument the rest of its 60 columns. A one-row macro group must fit that width too.
/// The formatter kept `&format!(..)` and `matches!(..)` on one row when the row fitted 100 columns.
/// A method whose sole argument is such a macro stays beside its receiver, because the macro also wraps below it.
/// The formatter moved the method first. A second pass then moved rows that kept their old indentation.
/// A group that holds no expression list, such as `quote!`, keeps one row and moves with its method.
/// The cases stand on both sides of each width. The target is the pinned rustfmt output in both styles.
#[test]
fn a_one_row_macro_group_fits_the_nested_call_width() {
    let source = br#"fn scene(text: &mut String, scn: u8) {
    text.push_str(&format!("(Q) {} Basicx\n", if scn == 1 { ">" } else { "" }));
    text.push_str(&format!("(Q) {} Basicxx\n", if scn == 1 { ">" } else { "" }));
    assert!(matches!(error, ProxyError::AuthMethodRejected { selected: 0xFF }));
    match update {
        Some(error) => {
            event_stream.update_fields(acp::ToolCallUpdateFields::new().content(vec![acp::Tool::Contentxx(acp::Content::new(error.clone()))]));
            event_stream.update_fields(acp::ToolCallUpdateFields::new().content(vec![acp::Tool::Contentxxx(acp::Content::new(error.clone())),]));
            as_ule_conversions.push(quote!(#ident: <#ty as zerovec::ule::AsULE>::to_unaligned(self.#ident)));
        }
        None => {}
    }
    let (fold_snapshot, fold_edits) = fold_writer.fold(vec![(Point::new(1, 5)..Point::new(3, 5), FoldPlaceholder::test(),)]);
}
"#;
    let target = br#"fn scene(text: &mut String, scn: u8) {
    text.push_str(&format!("(Q) {} Basicx\n", if scn == 1 { ">" } else { "" }));
    text.push_str(&format!(
        "(Q) {} Basicxx\n",
        if scn == 1 { ">" } else { "" }
    ));
    assert!(matches!(
        error,
        ProxyError::AuthMethodRejected { selected: 0xFF }
    ));
    match update {
        Some(error) => {
            event_stream.update_fields(
                acp::ToolCallUpdateFields::new()
                    .content(vec![acp::Tool::Contentxx(acp::Content::new(error.clone()))]),
            );
            event_stream.update_fields(acp::ToolCallUpdateFields::new().content(vec![
                acp::Tool::Contentxxx(acp::Content::new(error.clone())),
            ]));
            as_ule_conversions
                .push(quote!(#ident: <#ty as zerovec::ule::AsULE>::to_unaligned(self.#ident)));
        }
        None => {}
    }
    let (fold_snapshot, fold_edits) = fold_writer.fold(vec![(
        Point::new(1, 5)..Point::new(3, 5),
        FoldPlaceholder::test(),
    )]);
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
}

/// A string that passes the limit does not change the place of the method behind its call.
/// Rustfmt returns these statements unchanged. The formatter kept `).await` beside a call with rows of its own.
/// The second statement holds a row of exactly 100 columns.
#[test]
fn a_chain_breaks_behind_a_receiver_with_a_row_past_the_limit() {
    let source = br#"async fn f() {
    assert_format(
        cx,
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    ).await;
    assert_format(
        cx,
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    ).await;
    assert_format(
        cx,
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    ).len();
    assert_format(
        cx,
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    ).edits;
}
"#;
    let target = br#"async fn f() {
    assert_format(
        cx,
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    )
    .await;
    assert_format(
        cx,
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    )
    .await;
    assert_format(
        cx,
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    )
    .len();
    assert_format(
        cx,
        "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
    )
    .edits;
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
}

/// A chain that ends in a field or `.await` cannot overflow as a last argument (`can_be_overflowed_expr` of rustfmt).
/// It takes the row of its call, or a row of its own where the chain can break. The formatter moved the argument to
/// its own row without that break, and the row passed the limit.
/// The last statement holds a row of exactly 100 columns. The target is the pinned rustfmt output in both styles.
#[test]
fn a_chain_that_ends_in_a_field_breaks_on_its_own_argument_row() {
    let source = br#"async fn f() {
    {
        {
            {
                {
                    {
                        {
                            {
                                {
                                    Some(this.get_the_state_of_the_selected_server(&key)?.trace_level);
                                    wrap(this.get_the_state_of_the_selected_language_server(&key).await);
                                    wrap(this.get_the_state_of_the_selected_server(&key)?.level as u8);
                                    wrap(&this.get_the_state_of_the_selected_server(&key)?.trace.0);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
"#;
    let target = br#"async fn f() {
    {
        {
            {
                {
                    {
                        {
                            {
                                {
                                    Some(
                                        this.get_the_state_of_the_selected_server(&key)?
                                            .trace_level,
                                    );
                                    wrap(
                                        this.get_the_state_of_the_selected_language_server(&key)
                                            .await,
                                    );
                                    wrap(
                                        this.get_the_state_of_the_selected_server(&key)?.level
                                            as u8,
                                    );
                                    wrap(&this.get_the_state_of_the_selected_server(&key)?.trace.0);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
}

/// Rustfmt lays out the callee of a returned function before it adds the returned call (`rewrite_call`). Only the
/// tries of the callee count again when the callee takes one row (`format_last_child`).
/// The formatter read the arguments of the returned call as the arguments of the last method. It also counted the
/// tries after the returned call again. A binding then moved a row of 100 columns, and a method moved below its
/// receiver where rustfmt wraps the arguments of that method.
/// The four binding rows and the first method row hold exactly 100 columns. The target is the pinned rustfmt output
/// in both styles, except for that method row. Rustfmt adds the column of the receiver to it and moves `a, b` to a
/// row without a final comma. The formatter keeps arguments that fit, as it keeps empty parentheses.
#[test]
fn the_arguments_of_a_returned_function_follow_its_callee() {
    let source = br#"fn f() {
    let value = connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssssssss")?()?;
    let value = connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssss")?(a, b)?;
    let value = connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssssssssssssssss")?()?;
    let value = connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssssssssssss")?(a, b)?;
    {
        {
            {
                connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssssssssssssssss")?(1)?;
                check(connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssssssssssssssss")?(a, b)?, vec![save1_text, save2_text]);
            }
        }
    }
    connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssssssssssssssssssssss")?(a, b)?;
    connection.select::<String>("sssssssssssssssssssssssssssssssssssssssssssssssssssssssssssssss")?(a, b)?;
}
"#;
    let target = br#"fn f() {
    let value = connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssssssss")?()?;
    let value = connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssss")?(a, b)?;
    let value =
        connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssssssssssssssss")?()?;
    let value =
        connection.select::<String>("ssssssssssssssssssssssssssssssssssssssssssssssssssss")?(a, b)?;
    {
        {
            {
                connection.select::<String>(
                    "ssssssssssssssssssssssssssssssssssssssssssssssssssssssss",
                )?(1)?;
                check(
                    connection.select::<String>(
                        "ssssssssssssssssssssssssssssssssssssssssssssssssssssssss",
                    )?(a, b)?,
                    vec![save1_text, save2_text],
                );
            }
        }
    }
    connection
        .select::<String>("ssssssssssssssssssssssssssssssssssssssssssssssssssssssssssssss")?(a, b)?;
    connection
        .select::<String>("sssssssssssssssssssssssssssssssssssssssssssssssssssssssssssssss")?(
        a, b,
    )?;
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
}

/// A nested call leaves its sole argument the rest of its 60 columns (`last_item_shape` of rustfmt). An array in that
/// argument passes the width to its sole element. A record whose opening row passes it takes rows of its own.
/// The formatter kept such a record beside the bracket, because the array rule covered only a sole call.
/// `List` is one character shorter than `Array`, so its record stays beside the bracket. The `vec!` group holds a
/// final comma in its source. The target is the pinned rustfmt output in both styles.
#[test]
fn a_sole_record_in_an_array_fits_the_width_that_a_nested_call_leaves() {
    let source = br#"fn f() {
    respond(Some(lsp::CompletionResponse::Array([lsp::CompletionItem { label: "value2=".to_string(), insert_text: Some("value2=".to_string()), ..Default::default() }])));
    respond(Some(lsp::CompletionResponse::Array(vec![lsp::CompletionItem { label: "value2=".to_string(), insert_text: Some("value2=".to_string()), ..Default::default() },])));
    respond(Some(lsp::CompletionResponse::List([lsp::CompletionItem { label: "value2=".to_string(), insert_text: Some("value2=".to_string()), ..Default::default() }])));
    respond(Some(Response::Array(&[lsp::types::completion::CompletionItemWithLongName { label: "value2=".to_string(), insert_text: Some("value2=".to_string()), ..Default::default() }])));
}
"#;
    let target = br#"fn f() {
    respond(Some(lsp::CompletionResponse::Array([
        lsp::CompletionItem {
            label: "value2=".to_string(),
            insert_text: Some("value2=".to_string()),
            ..Default::default()
        },
    ])));
    respond(Some(lsp::CompletionResponse::Array(vec![
        lsp::CompletionItem {
            label: "value2=".to_string(),
            insert_text: Some("value2=".to_string()),
            ..Default::default()
        },
    ])));
    respond(Some(lsp::CompletionResponse::List([lsp::CompletionItem {
        label: "value2=".to_string(),
        insert_text: Some("value2=".to_string()),
        ..Default::default()
    }])));
    respond(Some(Response::Array(&[
        lsp::types::completion::CompletionItemWithLongName {
            label: "value2=".to_string(),
            insert_text: Some("value2=".to_string()),
            ..Default::default()
        },
    ])));
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
}

/// A vector element wraps inside a call. A parent macro can read the absence of a comma after the record.
#[test]
fn a_vec_in_a_sole_argument_wraps_its_last_element() {
    let source = br#"fn f() {
    Ok(Some(vec![lsp::CodeActionOrCommand::CodeAction(lsp::CodeAction {
        title: "Remove unused variable".to_string(),
        kind: Some(CodeActionKind::QUICKFIX),
        ..Default::default()
    })]))
}
"#;
    let target = br#"fn f() {
    Ok(Some(vec![lsp::CodeActionOrCommand::CodeAction(
        lsp::CodeAction {
            title: "Remove unused variable".to_string(),
            kind: Some(CodeActionKind::QUICKFIX),
            ..Default::default()
        }
    )]))
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
}

/// `#[rustfmt::skip::macros(vec)]` keeps the input of `vec!` in its scope, also inside another macro. The formatter lays
/// out the other macro from a buffer of its own. That layout did not know the directive and changed the protected input.
#[test]
fn a_scoped_skip_protects_a_macro_inside_another_macro() {
    let source = br#"#[rustfmt::skip::macros(vec)]
fn f() {
    assert_eq!(first_value_with_a_name(argument), vec![1,2,  3], "a message that makes this group longer {}", message);
    let values = check!(second_value_with_a_name(argument), |value| vec![value,  1], "a message for the check {}", message);
}

fn g() {
    assert_eq!(first_value_with_a_name(argument), vec![1,2,  3], "a message that makes this group longer {}", message);
}
"#;
    let target = br#"#[rustfmt::skip::macros(vec)]
fn f() {
    assert_eq!(
        first_value_with_a_name(argument),
        vec![1,2,  3],
        "a message that makes this group longer {}",
        message
    );
    let values = check!(
        second_value_with_a_name(argument),
        |value| vec![value,  1],
        "a message for the check {}",
        message
    );
}

fn g() {
    assert_eq!(
        first_value_with_a_name(argument),
        vec![1, 2, 3],
        "a message that makes this group longer {}",
        message
    );
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
}

/// A macro group gets the rows of rustfmt, which breaks a list, a chain or an operation only when it must
/// (`definitive_tactic`, `rewrite_pairs_one_line`). The formatter kept each group whose rows start at multiples of four
/// columns, such as a broken list that fits on one row.
/// The last source has rows that rustfmt writes: a comment has no flat width, and a repeated value starts in the first row.
#[test]
fn a_macro_group_gets_the_rows_of_rustfmt() {
    let source = br#"fn f() {
    assert_eq!(
        unload(r),
        [0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0]
    );
    assert!(
        span.end <= self.haystack.len()
            && span.start <= span.end.wrapping_add(1),
        "{span:?} is not in the haystack",
    );
    debug_assert!(
        features.c_unwind_abi_with_a_long_name &&
            features.efi_api_abi_with_a_long_name &&
            !features.thiscall_abi_with_a_long_name
    );
    check!(
        input,
        DecodeError { position: length, kind: DecodeKind::Length },
        "the record passes its width"
    );
    assert_eq!(
        format!("{}", NaiveTime::from_hms_milli_opt(23, 59, 59, 999).unwrap()),
        "23:59:59.999 with the name of the time zone"
    );
    assert_eq!(unsafe {
        attach_dictionary(state, 0, dictionary.len(), dictionary.as_ptr())
    }, 1);
}
"#;
    let target = br#"fn f() {
    assert_eq!(unload(r), [0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0]);
    assert!(
        span.end <= self.haystack.len() && span.start <= span.end.wrapping_add(1),
        "{span:?} is not in the haystack",
    );
    debug_assert!(
        features.c_unwind_abi_with_a_long_name
            && features.efi_api_abi_with_a_long_name
            && !features.thiscall_abi_with_a_long_name
    );
    check!(
        input,
        DecodeError {
            position: length,
            kind: DecodeKind::Length
        },
        "the record passes its width"
    );
    assert_eq!(
        format!(
            "{}",
            NaiveTime::from_hms_milli_opt(23, 59, 59, 999).unwrap()
        ),
        "23:59:59.999 with the name of the time zone"
    );
    assert_eq!(
        unsafe { attach_dictionary(state, 0, dictionary.len(), dictionary.as_ptr()) },
        1
    );
}
"#;
    let kept = br#"fn f() {
    assert!(
        world
            .get_entity(&[first, second] /* this is an array and not a slice */)
            .is_ok(),
        "{world:?}"
    );
    let image = vec![
        255;
        texture
            .descriptor
            .format_of_the_texture
            .pixel_size()
            .unwrap_or(0)
    ];
}
"#;
    check_launch_pairs(source, target);
    check_launch_pairs(target, target);
    check_launch_pairs(kept, kept);
}

/// A `//~^` marker of a compiler test names the row above it. A list moved the marker behind its last item.
#[test]
fn marker_comments_keep_their_rows() {
    let source = br#"enum E { A
//~^ ERROR first
}
fn f(a: u8
//~| ERROR second
) {
g(a, b
//~^ ERROR third
);
let c = C { a: 1
//~^ ERROR fourth
};
match a { 0 => b
//~^ ERROR fifth
}
m!(a
//~v ERROR sixth
);
}
"#;
    let expected = br#"enum E {
    A,
    //~^ ERROR first
}
fn f(
    a: u8,
    //~| ERROR second
) {
    g(
        a, b,
        //~^ ERROR third
    );
    let c = C {
        a: 1,
        //~^ ERROR fourth
    };
    match a {
        0 => b,
        //~^ ERROR fifth
    }
    m!(
        a
        //~v ERROR sixth
    );
}
"#;
    check_launch_pairs(source, expected);
}

/// The semicolon behind a loop has no effect, except behind a `loop` with a value.
/// Rustfmt also removes that one, and the compiler then rejects the value.
#[test]
fn a_loop_with_a_value_keeps_its_semicolon() {
    let source =
        b"fn f() {\n    while a {};\n    for b in c {};\n    loop { break };\n    loop { if a { break 5 } };\n}\n";
    let expected = br#"fn f() {
    while a {}
    for b in c {}
    loop {
        break;
    }
    loop {
        if a {
            break 5;
        }
    };
}
"#;
    check_launch_pairs(source, expected);
}

/// A macro receives its documentation as strings. Moving the rows of its input trimmed them, and each pass over a
/// definition moved the rows of a block again.
#[test]
fn macro_rows_keep_the_text_of_documentation() {
    let source = b"mod a {
library! {
    /// first \n    /// second  \n    // third  \n    struct A;
    /** fourth \n  fifth */
    struct B;
}
macro_rules! define {
    ($name:ident) => {
        /** sixth \n  seventh */
        fn f( ) {}
    };
}
}
/// eighth \nstruct C;
";
    let expected = b"mod a {
    library! {
        /// first \n        /// second  \n        // third
        struct A;
        /** fourth \n  fifth */
        struct B;
    }
    macro_rules! define {
        ($name:ident) => {
            /** sixth \n  seventh */
            fn f() {}
        };
    }
}
/// eighth
struct C;
";
    check_launch_pairs(source, expected);
}

/// Sorting moves an import together with the comment behind it. Rustfmt leaves the comment of the last import in
/// place, so another import gets it, or it disappears.
#[test]
fn comments_move_with_their_sorted_imports() {
    let source = b"mod a {
use b; // B
use a; // A
}
mod b {
extern crate b; // B
extern crate a; // A
}
mod c {
use b; /* B */
use a /* A */;
}
mod d {
use b;
use a; /// D
struct D;
}
fn e() { use b; use a; /// E
fn e() {} }
";
    let expected = b"mod a {
    use a; // A
    use b; // B
}
mod b {
    extern crate a; // A
    extern crate b; // B
}
mod c {
    use a; /* A */
    use b; /* B */
}
mod d {
    use a;
    use b;
    /// D
    struct D;
}
fn e() {
    use a;
    use b;
    /// E
    fn e() {}
}
";
    check_launch_pairs(source, expected);
}

/// Rustfmt drops comments on the visibility, signature and modifiers. Keeping the source also kept the extra spaces.
#[test]
fn header_words_keep_their_comments() {
    let source = b"pub // exports
mod   inner { pub  fn   entry ( ){}}
pub // exports
use   inner ::entry ;
fn check(  ) // output
 -> u8 {3}
pub /* reason */ unsafe // caller obligation
fn    helper ( ) { }
";
    let expected = b"pub // exports
mod inner {
    pub fn entry() {}
}
pub // exports
use inner::entry;
fn check() // output
-> u8 {
    3
}
pub /* reason */ unsafe // caller obligation
fn helper() {
}
";
    check_launch_pairs(source, expected);
}

/// A comment beside a name or a colon stays in its header. Rustfmt repeats a part of these headers, so its result does not
/// compile.
#[test]
fn comments_in_headers_keep_the_header() {
    let source = b"mod a {
const A /* a */: u8 = 1;
static B: /* b */ u8 = 1;
static C
// c
: u8 = 1;
trait /* d */ D {}
pub /* e */ trait E: A {}
trait F /* f */ <A> {}
struct G<const A /* g */: u8 = 1, const B: u8 /* h */ = 2>;
}
";
    let expected = b"mod a {
    const A /* a */: u8 = 1;
    static B: /* b */ u8 = 1;
    static C: // c
        u8 = 1;
    trait /* d */ D {}
    pub /* e */ trait E: A {}
    trait F<A> /* f */ {}
    struct G<const A: /* g */ u8 = 1, const B: u8 /* h */ = 2>;
}
";
    check_launch_pairs(source, expected);
}

/// Rows that keep their source lose the spaces at their ends. Rustfmt keeps the spaces and reports an internal error.
#[test]
fn kept_rows_lose_their_trailing_spaces() {
    let source = b"mod a {
trait B: C + /* d */ \nE {}
    trait F: G + /* h */ \n    I {}
}
";
    let expected = b"mod a {
    trait B: C + /* d */
    E {}
    trait F: G + /* h */
    I {}
}
";
    check_launch_pairs(source, expected);
}

/// A line comment ends its row. Rustfmt moves the import into the comment when a block comment stands in front.
#[test]
fn a_line_comment_behind_a_block_comment_ends_its_row() {
    let source = b"#[a] /* b */ // c
use d;
struct E {
    #[f] /* g */ // h
    i: u8,
}
";
    let expected = b"#[a] /* b */ // c
use d;
struct E {
    #[f] /* g */ // h
    i: u8,
}
";
    check_launch_pairs(source, expected);
}

/// A where clause below an overlong name follows it directly. Rustfmt writes a row of spaces and reports an internal error.
#[test]
fn a_where_clause_below_a_wide_name_has_no_row_of_spaces() {
    let name = "f".repeat(100);
    let source = format!("mod a {{ fn {name}() where A: B {{}} }}");
    let expected = format!("mod a {{\n    fn {name}()\n    where\n        A: B,\n    {{\n    }}\n}}\n");
    check(
        source.as_bytes(),
        expected.as_bytes(),
        Edition::E2021,
        StyleEdition::E2024,
    );
}

/// The braces of a branch belong to the call, also around one `match` or `loop`.
#[test]
fn a_cfg_select_branch_keeps_its_braces_around_one_expression() {
    let source = b"cfg_select! {
    unix => { match a { _ => 1 } }
    windows => { loop { break 1; } }
    _ => { a( ) }
}
";
    let expected = b"cfg_select! {
    unix => {
        match a {
            _ => 1,
        }
    }
    windows => {
        loop {
            break 1;
        }
    }
    _ => { a() }
}
";
    check_launch_pairs(source, expected);
}

/// An attribute in front of the only block of a branch has its own row, as in an arm of a `match`. The formatter put it
/// beside the brace of the branch, and `} }` at the end. An attribute inside the block changes nothing.
#[test]
fn an_attribute_in_a_cfg_select_branch_has_its_own_row() {
    let source = b"fn f() {
    cfg_select! {
        unix => {#[expect(a)]
        {
            x()
        }}
        windows => { #[expect(a)] unsafe { x() } },
        _ => { { #![expect(a)] x() } }
    }
}
";
    let expected = b"fn f() {
    cfg_select! {
        unix => {
            #[expect(a)]
            {
                x()
            }
        }
        windows => {
            #[expect(a)]
            unsafe {
                x()
            }
        },
        _ => {{
            #![expect(a)]
            x()
        }}
    }
}
";
    check_launch_pairs(source, expected);
}

/// Rows that keep their source move with their item. Rustfmt moves them again on each pass over a definition.
#[test]
fn kept_rows_in_a_definition_move_once() {
    let source = b"mod a {
macro_rules! define {
    () => {
        #[repr(C, align(2)
            // a
        )]
        struct A;
    };
}
}
";
    let expected = b"mod a {
    macro_rules! define {
        () => {
            #[repr(C, align(2)
                // a
            )]
            struct A;
        };
    }
}
";
    check_launch_pairs(source, expected);
}

/// One keyword needs no `in`, as in rustfmt. An unknown macro can read the word, so it stays there.
#[test]
fn a_scope_of_one_keyword_loses_in() {
    let source = b"pub(in crate) fn f() {}
struct A { pub(in super) a: u8, pub(in super::super) b: u8 }
call!(pub(in crate) fn f() {});
";
    let expected = b"pub(crate) fn f() {}
struct A {
    pub(super) a: u8,
    pub(in super::super) b: u8,
}
call!(
    pub(in crate) fn f() {}
);
";
    check_launch_pairs(source, expected);
}

/// A block in the input of an unknown macro gets a layout that keeps each brace, comma and semicolon. The rules for
/// ordinary code remove them, and the formatter then kept the source rows of the whole call.
#[test]
fn a_block_in_a_macro_keeps_its_tokens_and_gets_a_layout() {
    let source = b"fn f() {
    call!(a, { match x { 1 => { a } 2 => b }; while x {}; ((x)) });
}
";
    let expected = b"fn f() {
    call!(a, {
        match x {
            1 => {
                a
            }
            2 => b
        };
        while x {};
        ((x))
    });
}
";
    check_launch_pairs(source, expected);
}

/// An element with an attribute keeps one attribute when another element cannot fit. The element took a text from the
/// cache that had the attribute already, so each pass added one more.
#[test]
fn a_list_that_cannot_fit_repeats_no_attribute() {
    let source = b"const M: X = [
    #[cfg(feature = \"unstable\")]
    Segment::INFO,
    AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA::INFO,
];
";
    check_launch_pairs(source, source);
}

/// A row does not end with a space. rustfmt leaves one behind a visibility whose type moves to the next row. It leaves
/// a row of spaces in front of a brace or a comment behind a name that cannot fit. It reports an internal error for each.
#[test]
fn a_break_behind_a_visibility_or_a_name_leaves_no_space() {
    let field =
        b"pub struct A(pub(in crate::module) Baaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa<Bbbbbbbbbbbbbbbb>);
";
    let rows = b"pub struct A(
    pub(in crate::module)
        Baaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa<Bbbbbbbbbbbbbbbb>,
);
";
    check_launch_pairs(field, rows);
    let source = b"mod a {
    mod b {
        fn gcd_sizes() { x(); }
    }
}
";
    let expected = b"mod a {
    mod b {
        fn gcd_sizes()
        {
            x();
        }
    }
}
";
    check_options(source, expected, width(17, Heuristics::Default));
    let comment = b"fn dst() {
    struct MyHeader {
        // Things go here
    }
}
";
    check_options(comment, comment, width(22, Heuristics::Default));
}

/// Some forms need more columns than their text: a `?` at the end of a chain, a value behind `return` or `break`, and
/// the brackets of a slice type. A function type without parameters must also fit. Each row here passes a limit by the
/// least amount. The one-row form ignored it, and rustfmt broke the row.
#[test]
fn one_row_forms_reserve_their_free_columns() {
    check_launch!("statement-layout/reserved-columns");
}

/// rustfmt counts bytes in front of a brace, a last argument and a repeat count. The one-row form counted columns, so
/// rustfmt broke each row with an accent near the limit.
#[test]
fn one_row_forms_count_the_bytes_of_literals() {
    check_launch!("statement-layout/literal-bytes");
}

/// The source rows of a macro call keep their places when a literal in the call starts left of them. Each pass moved the
/// rows by one more step, so the formatter declined the function.
#[test]
fn source_rows_of_a_macro_call_stay_in_each_pass() {
    let source = b"fn f() {
    call(
        indoc! {
            \"one
    \"},
        b,
    );
    let step = bash(indoc! {
    r#\"
        echo \"id=${ID}\"
    \"#})
    .id(\"id\");
}
";
    check_launch_pairs(source, source);
}

/// A colon without a bound goes away, as in rustfmt. The complete item kept its source.
#[test]
fn a_colon_without_a_bound_goes_away() {
    let source = b"struct S<'a: , T: , const N: usize>(&'a [T; N])   ;
impl<'a: , T: , const N: usize> S<'a, T, N> { fn f<'b: >(x: &'b u8)   {} }
trait C<T: = u8>: { type D: ; }
trait E: where Self: Sized { fn   f(); }
";
    let expected = b"struct S<'a, T, const N: usize>(&'a [T; N]);
impl<'a, T, const N: usize> S<'a, T, N> {
    fn f<'b>(x: &'b u8) {}
}
trait C<T = u8> {
    type D;
}
trait E where
    Self: Sized,
{
    fn f();
}
";
    check_launch_pairs(source, expected);
}

/// A macro call that is only too deep at its place has a layout at another one. The call kept its source rows at the
/// deep place, so each pass moved the closure around it to the right.
#[test]
fn a_macro_call_that_is_too_deep_moves_its_caller() {
    let source = b"fn f() -> Result<()> {
    let file =
        File::create(path).with_context(|| format!(\"failed to create '{}'\", path.display()))?;
}
";
    let expected = b"fn f() -> Result<()> {
    let file = File::create(
        path,
    )
    .with_context(|| {
        format!(
            \"failed to create '{}'\",
            path.display()
        )
    })?;
}
";
    check_options(source, expected, width(31, Heuristics::Default));
}

/// An index behind a chain of several rows starts at its real column. rustfmt adds the indentation twice, finds no room
/// for the cast and breaks the row after `256`.
#[test]
fn an_index_behind_a_chain_starts_at_its_real_column() {
    let source = b"fn f() {
    impl S {
        fn g(&mut self) {
            for block in blocks {
                if block.ready {
                    for data in block.data {
                        for (index, prior) in priors.iter().enumerate() {
                            self.populations[index].bucket_populations.slice_mut()[256 * (*prior as usize) + *val as usize + stride] += 1;
                        }
                    }
                }
            }
        }
    }
}
";
    let expected = b"fn f() {
    impl S {
        fn g(&mut self) {
            for block in blocks {
                if block.ready {
                    for data in block.data {
                        for (index, prior) in priors.iter().enumerate() {
                            self.populations[index]
                                .bucket_populations
                                .slice_mut()[256 * (*prior as usize)
                                + *val as usize
                                + stride] += 1;
                        }
                    }
                }
            }
        }
    }
}
";
    check_options(source, expected, width(80, Heuristics::Default));
}

/// The pattern of `matches!` can start with a bar. It read as a closure, and a new block around its body broke the code.
/// rustfmt still adds the block.
#[test]
fn a_pattern_with_a_bar_in_front_gets_no_block() {
    let source = b"fn f() {
    let a = matches!(
        item.body,
        | ItemBody::TableHead
        | ItemBody::TableRow
        | ItemBody::TableCell
    );
    let b = matches!(find(|first, second| the_name_of_a_long_value), None);
}
";
    let expected = b"fn f() {
    let a = matches!(
        item.body,
        | ItemBody::TableHead
        | ItemBody::TableRow
        | ItemBody::TableCell
    );
    let b = matches!(
        find(|first, second| {
            the_name_of_a_long_value
        }),
        None
    );
}
";
    check_options(source, expected, width(47, Heuristics::Default));
}

/// Random edits of real code gave each of these forms. The formatter added, lost or moved a token, changed its own result
/// in the next run, or stopped with a panic. rustc rejects most of the forms later, but an editor formats them before.
#[test]
fn edited_code_keeps_its_tokens() {
    for source in [
        // Macro input and definitions.
        "fn f() { println!(mod a; ()); }",
        "macro_rules! a { () => { ; 2 } }",
        "macro_rules! a { () => {} () => {} }",
        "macro_rules! a { () => {} /// one\n}",
        "macro a { () => {}; () => {} }",
        "fn f() { a::<{ b as c }>::d!(); }",
        "const A: matches!(b, c) + d;",
        // Attributes and visibility.
        "fn f() { if #[a] let b = c {} }",
        "fn f() { while #[inline] let () = a {} }",
        "fn f() { || { #![a] x } }",
        "fn f() { || #[a] { x } }",
        "fn f() { || #[a] return }",
        "fn f() { match a { # ![cfg(b)] c => d } }",
        "#[a()] pub(in crate) mod b;",
        // Guards in a pattern.
        "fn f() { match a { (b if c) => d } }",
        "fn f() { match a { A(b if c, d) => e } }",
        "fn f() { for a if b in c {} }",
        "fn f() { for a if {} in b { c() } }",
        // Modifiers, paths and bounds.
        "fn f() { async use { a } }",
        "fn f() { for<> async {} }",
        "default const {}",
        "unsafe gen fn f() {}",
        "use a::{::b};",
        "use a::{::{b, c}};",
        "use ::crate::a;",
        "type A = B<C:>;",
        "type A = dyn b + const use<>;",
        "fn f<A: b + const 'static>() {}",
        "struct A<B = c + [const] d>();",
    ] {
        formatter_check::input(source.as_bytes());
    }
}

/// Each of these forms stopped the layout of its whole file.
#[test]
fn a_rare_form_does_not_stop_its_file() {
    for (source, expected) in [
        ("type A=B<const { 1 }>;", "type A = B<const { 1 }>;\n"),
        ("type A=fn(mut a: u8,&b: u8);", "type A = fn(mut a: u8, &b: u8);\n"),
        (
            "impl a where b: c // one\n+, {}",
            "impl a where\n    b: // one\n        c,\n{\n}\n",
        ),
        ("fn f(){a{..  ..b}}", "fn f() {\n    a { .. ..b }\n}\n"),
        ("fn f(){a{b: c, #[d] ..}}", "fn f() {\n    a{b: c, #[d] ..}\n}\n"),
    ] {
        for style in STYLES {
            check_options(source.as_bytes(), expected.as_bytes(), Options::new(style));
        }
        formatter_check::input(source.as_bytes());
    }
}

/// A block in front of a call, a range or an operator ends a statement. So a closure or an arm gets no new braces around
/// such a body. rustfmt adds them: `{}().next(..)` then reads as an empty block and a call of `()`.
#[test]
fn a_new_block_does_not_split_its_expression() {
    let source = b"fn f() {
    let a = || {}().next(a | { (); });
    let the_first_long_name = |the_second_long_name| unsafe { the_third_long_name_of_a_value }(the_fourth_long_name, c);
    match a {
        1 => call! { a, b } || the_first_long_name_of_a_value(the_second_long_name_of_a_value, the_third_long_name),
        2 => call! { a }..b,
        _ => c,
    }
}
";
    let expected = b"fn f() {
    let a = || {}().next(
        a | {
            ();
        },
    );
    let the_first_long_name =
        |the_second_long_name| unsafe { the_third_long_name_of_a_value }(the_fourth_long_name, c);
    match a {
        1 =>
            call! { a, b }
                || the_first_long_name_of_a_value(
                    the_second_long_name_of_a_value,
                    the_third_long_name,
                ),
        2 => call! { a }..b,
        _ => c,
    }
}
";
    check_launch_pairs(source, expected);
}

/// A tuple index can hold the dot of the next member, also at the end of a row. The member was lost. An unknown macro can
/// see that `0.` is one token, so its input keeps the gap.
#[test]
fn a_tuple_index_can_hold_the_dot_of_the_next_member() {
    let source = b"fn f() {
    self.0.
        iter().
        map(g);
    let a = x.0. name + x.1. 2 + x.1. 2.3;
    call!(x.0. name, x.1. 2);
}
";
    let older = b"fn f() {
    self.0.iter().map(g);
    let a = x.0.name + x.1 .2 + x.1 .2 .3;
    call!(x.0. name, x.1. 2);
}
";
    let newer = b"fn f() {
    self.0.iter().map(g);
    let a = x.0.name + x.1.2 + x.1.2.3;
    call!(x.0. name, x.1. 2);
}
";
    check_launch_styles(source, older, newer);
}

/// rustfmt removes `::` in front of parentheses and each constraint of a method. The first change makes a call of a type.
/// In a type, the mark is optional.
#[test]
fn an_expression_keeps_its_generic_arguments() {
    let source = b"type A = dyn Fn::(u8) -> u8;
fn f(x: impl Iterator<Item:>) {
    let a = (Vec::(u8),Vec::());
    a.b::<A,B:C>(1);
    a.b::<B=C>(1);
    a.await::<B>();
    match a {
        Some::(x) => 1,
        _ => 2,
    }
}
";
    let expected = b"type A = dyn Fn(u8) -> u8;
fn f(x: impl Iterator<Item: >) {
    let a = (Vec::(u8), Vec::());
    a.b::<A, B: C>(1);
    a.b::<B = C>(1);
    a.await::<B>();
    match a {
        Some::(x) => 1,
        _ => 2,
    }
}
";
    check_launch_pairs(source, expected);
}

/// An empty statement between two comments keeps its semicolon, and a comment without a text stays a comment. rustfmt
/// removes the semicolon, so the first comment takes the second one. It deletes the comment without a text.
#[test]
fn an_empty_statement_between_two_comments_stays() {
    let source = b"fn f() {
    // one
    ;// two
    a(); // three
    ;; /* four */
    loop {
        break //
    }
}
";
    let expected = b"fn f() {
    // one
    ; // two
    a(); // three
    ; /* four */
    loop {
        break; //
    }
}
";
    check_launch_pairs(source, expected);
}

/// The comments on both sides of the semicolon of an import stay behind it, each on its own row. Rustfmt gives the expected
/// text when the semicolon stands in front of both. Here it deletes the first comment of the last import, or it writes a
/// second semicolon in front of the next import. The formatter declined such a file, or it joined the comments.
#[test]
fn comments_around_the_semicolon_of_an_import_keep_their_rows() {
    let source = b"use c::d // one
; // two
use a::b; // three

pub use e::{f, g} // four
; // five
fn f() {}
";
    let old = b"use a::b; // three
use c::d; // one
          // two

pub use e::{f, g}; // four
                   // five
fn f() {}
";
    let new = b"use a::b; // three
use c::d; // one
// two

pub use e::{f, g}; // four
// five
fn f() {}
";
    check_launch_styles(source, old, new);
}

/// Before edition 2024, `#\"` is a mark and a string. The formatter read the text with the rules of edition 2024 and gave
/// the rows of the string a new indentation.
#[test]
fn a_string_behind_a_hash_keeps_its_bytes() {
    let source = b"fn f() {
  call!{#\"
\t(module
  )\"};
}
";
    let expected = b"fn f() {
    call! {#\"
\t(module
  )\"};
}
";
    for style in STYLES {
        check(source, expected, Edition::E2021, style);
    }
    formatter_check::input(source);
}

/// Rustfmt measures a row with the widths of Unicode 15.1, where a trigram has one column.
/// The formatter used a later version, where it has two, and moved a string that fits.
#[test]
fn a_trigram_has_one_column() {
    let source = "fn f() {
    let trigram: &str = \"☰ heaven, ☱ lake, ☲ fire, ☳ thunder, ☴ wind, ☵ water, ☶ mountain, ☷ earth\";
}
";
    check_launch_pairs(source.as_bytes(), source.as_bytes());
}

/// No layout can change the rows inside a string, so they do not decide the layout around it. Rustfmt keeps this text
/// with short rows, and it has no layout with a long one. The formatter then gave each macro call its own rows.
#[test]
fn a_long_row_in_a_macro_string_keeps_the_call_around_it() {
    let source = br##"fn f() {
    lockfile
        .write_str(&formatdoc! {r#"
        version = 1
        wheel = { url = "https://files.example.org/packages/ef/a6/62565a6e1cf69e10f5727360368e451d4b7f58be/a.whl" }
    "#})
        .unwrap();
    lockfile.write_str(indoc! {r#"
        wheel = { url = "https://files.example.org/packages/ef/a6/62565a6e1cf69e10f5727360368e451d4b7f58be/a.whl" }
    "#})?;
}
"##;
    check_launch_pairs(source, source);
}

/// Style 2024 keeps the rows of a string in a comment and moves the others. A comment inside the string does not end it.
/// The formatter ended the string there. Then a row of the string with one space moved the complete comment.
#[test]
fn a_comment_in_a_quoted_part_of_a_comment_keeps_its_rows() {
    let source = b"fn f() {
    a();
    /* later
    let fix = (
        \"if (a) {
    } /* one */
 else {
 }\",
    );
    */
    b();
}
";
    for edition in EDITIONS {
        check(source, source, edition, StyleEdition::E2024);
    }
    formatter_check::input(source);
}

/// A method starts at the indentation of its string when the last row of the string has at most four columns. The
/// formatter counted the bytes of that row, so a character with two bytes moved the method.
#[test]
fn the_columns_of_the_last_string_row_place_the_method() {
    let source = "fn f() {
    let state = \"
    fn work() {}
    \\tˇ\"
    .unindent();
    let state = \"
    fn work() {}
    \\tab\"
        .unindent();
}
";
    check_launch_pairs(source.as_bytes(), source.as_bytes());
}

/// Rustfmt counts the bytes of a name in front of a list and at the end of a path. The formatter counted columns when a
/// call or an operator fits on one row, so rustfmt moved the text again.
#[test]
fn a_name_needs_room_for_its_bytes() {
    let source = "fn f() {
    let safe_delete_offset = floor_character_boundary_é(&deleted, delete_offset.min(deleted_range));
    let safe_delete_offset = floor_character_boundary_e(&deleted, delete_offset.min(deleted_range));
    let rejected_by_reader = stream.overread_by() > 0 && (first_component_has_error || is_a_stripé);
    let rejected_by_reader = stream.overread_by() > 0 && (first_component_has_error || is_a_stripe);
}
";
    let expected = "fn f() {
    let safe_delete_offset =
        floor_character_boundary_é(&deleted, delete_offset.min(deleted_range));
    let safe_delete_offset = floor_character_boundary_e(&deleted, delete_offset.min(deleted_range));
    let rejected_by_reader =
        stream.overread_by() > 0 && (first_component_has_error || is_a_stripé);
    let rejected_by_reader = stream.overread_by() > 0 && (first_component_has_error || is_a_stripe);
}
";
    check_launch_pairs(source.as_bytes(), expected.as_bytes());
}

/// The layout of this pattern loses the semicolon that `matches!` reads. The formatter returned the changed program, and
/// later no text for the complete file. Now only the function with the row keeps its source, and the result names the row.
/// The macro itself rejects this input. No valid program with such a layout is known, so a correction of the layout needs
/// another input here.
#[test]
fn a_layout_that_changes_the_program_keeps_the_source_of_its_item() {
    let kept = "    fn  f() {\n    matches!(a, {..{;}});\n  }";
    let source = format!("fn a()  {{}}\nimpl A {{\n    fn b()  {{}}\n{kept}\n    fn c()  {{}}\n}}\n");
    let expected = format!("fn a() {{}}\nimpl A {{\n    fn b() {{}}\n{kept}\n    fn c() {{}}\n}}\n");
    for line_end in ["\n", "\r\n"] {
        let [source, expected] = [&source, &expected].map(|text| text.replace('\n', line_end));
        let start = source.find("matches").expect("the row of the call");
        for style in STYLES {
            for (input, start) in [(&source, start), (&expected, start - 2)] {
                let tree = parse(input.as_bytes(), Edition::E2021);
                let result = format(tree, Options::new(style)).expect("a layout of the other items");
                assert_eq!(result.text, expected.as_bytes());
                assert_eq!(result.kept, [FormatError::Changed(start..start + 21)]);
            }
        }
    }
}

/// The comma of an arm belongs to the arm, also when a comment and the next arm share its row. The formatter read the
/// comma as a part of the comment, wrote it twice and then refused its own text.
#[test]
fn a_comment_between_two_arms_on_a_row_keeps_one_comma() {
    let source = b"fn f() {
    match v { A => None, /* one */ B => { a; b }, /* two */ /* three */ C => {} /* four */ _ => None }
}
";
    let expected = b"fn f() {
    match v {
        A => None,
        /* one */ B => {
            a;
            b
        }
        /* two */ /* three */ C => {}
        /* four */ _ => None,
    }
}
";
    check_launch_pairs(source, expected);
}

/// The rows between the fences belong to Cargo, and a space can be a part of a string there. The formatter removed the
/// space at the end of each row. A space behind a fence has no meaning.
#[test]
fn a_manifest_keeps_the_spaces_of_its_rows() {
    let source = b"---cargo \n[package]  \ndescription = '''a  \n  b'''\n---\t\nfn main () {}\n";
    let expected = b"---cargo\n[package]  \ndescription = '''a  \n  b'''\n---\nfn main() {}\n";
    for edition in EDITIONS {
        for style in STYLES {
            let options = Options::new(style);
            assert_eq!(layout(&parse(source, edition), options), expected.as_slice());
            assert!(matches!(layout(&parse(expected, edition), options), Cow::Borrowed(_)));
        }
    }
}

/// Rustfmt also alternates between two layouts of this arm, so no layout is stable. The formatter returned no text for
/// the complete file. Now only the function keeps its source, and the result names the row.
#[test]
fn an_item_whose_layout_never_settles_keeps_its_source() {
    let call = "_ => encoded_string.push_str(format!(\"%0123456789\")),";
    let kept = format!("fn  f() {{\nfor byte in () {{\nmatch *byte {{\n{call}\n}}\n}}\n}}\n");
    let source = format!("fn a()  {{}}\n{kept}fn b()  {{}}\n");
    let expected = format!("fn a() {{}}\n{kept}fn b() {{}}\n");
    let mut options = Options::new(StyleEdition::E2021);
    options.tab_spaces = TabSpaces::new(8).expect("a supported size");
    options.width = Width::new(61, Heuristics::Default).expect("a supported width");
    for input in [&source, &expected] {
        let start = input.find(call).expect("the row of the arm");
        let tree = parse(input.as_bytes(), Edition::E2021);
        let result = format(tree, options).expect("a layout of the other items");
        assert_eq!(result.text, expected.as_bytes());
        assert_eq!(result.kept, [FormatError::Unqualified(start..start + call.len())]);
    }
}

/// A function with a cast splits at its `as` only when no other layout fits, as in rustfmt. The formatter kept the
/// arguments behind the split function. That layout has as few rows as the chain, so the function split in its middle.
#[test]
fn a_cast_function_in_a_method_argument_keeps_its_row() {
    let source = b"fn f() {
    let p = *self.head.as_mut_ptr().offset_offset_offset((Self::make_key as unsafe fn(_: *const u8) -> u32)(b.offset(pos as isize)) as isize);
}
";
    let expected = b"fn f() {
    let p = *self
        .head
        .as_mut_ptr()
        .offset_offset_offset((Self::make_key as unsafe fn(_: *const u8) -> u32)(
            b.offset(pos as isize),
        ) as isize);
}
";
    check_launch_pairs(source, expected);
}

/// The value of an associated constant can be `-1` or a block. The formatter read only the first token of the value, so
/// the comparison refused the layout, and the item kept its source.
#[test]
fn an_associated_constant_gets_the_layout_of_its_value() {
    check_launch_pairs(
        b"fn  f(a: A<B=-1>, b: A<C, B= const{1}, D=2>) {}\n",
        b"fn f(a: A<B = -1>, b: A<C, B = const { 1 }, D = 2>) {}\n",
    );
}

/// `$Trait` outside a macro is a bound without a path segment. rustc rejects it, but an editor formats it before. The
/// formatter read the first segment of a bound that does not fit, and stopped with a panic. Rustfmt gives the expected
/// text for a trait of the same width.
#[test]
fn a_macro_variable_can_be_a_bound_that_does_not_fit() {
    check_options(
        b"fn f() where TheFirstType: $TheTrait {}\n",
        b"fn f()\nwhere\n    TheFirstType:\n        $TheTrait,\n{\n}\n",
        width(24, Heuristics::Default),
    );
}
