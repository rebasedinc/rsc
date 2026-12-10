//! Independent examples of the formatter's source and macro contracts.

use std::borrow::Cow;

use rsc_fmt::{FormatError, Options, StyleEdition, format};
use rsc_syntax::{Edition, parse};

const STYLES: [StyleEdition; 2] = [StyleEdition::E2021, StyleEdition::E2024];
const EDITIONS: [Edition; 2] = [Edition::E2021, Edition::E2024];

fn check(source: &[u8], expected: &[u8], edition: Edition, style_edition: StyleEdition) {
    let tree = parse(source, edition);
    let options = Options { style_edition };
    let output = format(&tree, options).expect("supported formatting");
    assert_eq!(output.as_ref(), expected);
    let second_tree = parse(&output, edition);
    assert!(second_tree.diagnostics().is_empty());
    assert!(matches!(format(&second_tree, options), Ok(Cow::Borrowed(b)) if b == expected));
}

/// Removing a delimiter selects another macro arm. Splitting joint punctuation changes a procedural macro's input.
#[test]
fn preserve_macro_input_and_format_its_caller() {
    let rules = b"macro_rules! p { ((($x:ident))) => {1}; (($x:ident)) => {2}; }\n";
    let source = [rules.as_slice(), b"const V:u8=p!(((x)));const _:()=assert!(V == 1);"].concat();
    let expected = [
        rules.as_slice(),
        b"const V: u8 = p!(((x)));\nconst _: () = assert!(V == 1);\n",
    ]
    .concat();
    for edition in EDITIONS {
        for style in STYLES {
            check(&source, &expected, edition, style);
            check(
                b"const V:bool=joint!(a+-b);",
                b"const V: bool = joint!(a+-b);\n",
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

/// The selected style orders numbered imports independently of the language edition.
#[test]
fn import_order_uses_style_edition() {
    let source = b"use foo2;use foo10;";
    for edition in EDITIONS {
        check(source, b"use foo10;\nuse foo2;\n", edition, StyleEdition::E2021);
        check(source, b"use foo2;\nuse foo10;\n", edition, StyleEdition::E2024);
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

/// A where clause ends at the function body. The semicolon terminates a trait method's last bound.
#[test]
fn where_clause_ends_at_its_owner() {
    let source = b"trait A{fn foo<T>(&self) where T:X;}fn f<T>(v:T) where T: Copy+Clone {}";
    let expected = b"trait A {\n    fn foo<T>(&self)\n    where\n        T: X;\n}\nfn f<T>(v: T)\nwhere\n    T: Copy + Clone,\n{\n}\n";
    for style in STYLES {
        check(source, expected, Edition::E2024, style);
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
            format(&tree, Options { style_edition }),
            Err(FormatError::Syntax(diagnostic))
        );
        assert_eq!(tree.source(), original);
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
