//! The `clippy.toml` reader against values and problems that the pinned driver gives for the same files.

use rsc_lint::clippy::config::{
    ClippyConfig, Located, Severity, locate,
    toml::{self, Value},
};
use rsc_lint::clippy::verified::{Group, check_configured};
use std::path::{Path, PathBuf};

fn table(value: &Value) -> &toml::Table {
    match value {
        Value::Table(table) => Some(table),
        _ => None,
    }
    .expect("a table")
}

fn array(value: &Value) -> &[toml::Item] {
    match value {
        Value::Array(items) => Some(items.as_slice()),
        _ => None,
    }
    .expect("an array")
}

fn at<'a>(text: &str, table: &'a toml::Table, key: &str) -> (&'a Value, String) {
    let entry = table.get(key).expect("key in table");
    (
        &entry.item.value,
        text.get(entry.item.range.clone()).unwrap_or_default().to_owned(),
    )
}

/// The reader gives each TOML 1.0 value form with the range of its text: escapes, literal strings, radix integers,
/// floats, nested arrays, inline tables, table headers, arrays of tables, dotted keys and strings on several lines.
/// A defect in a form would give a wrong threshold or path list to the rules.
#[test]
fn reader_values() {
    let text = r#"a = "x\ty\u00e9"
b = 'C:\raw'
c = 0x1F
d = -1_000
e = 2.5e3
f = true
g = [1, [2], { h = "i" }, ]
[t.u]
v = 1
[[w]]
x = 1
[[w]]
x = 2
y.z = """
multi\
   line"""
"#;
    let (root, problems) = toml::parse(text);
    assert_eq!(problems, []);
    assert_eq!(
        at(text, &root, "a"),
        (&Value::String("x\ty\u{e9}".into()), r#""x\ty\u00e9""#.into())
    );
    assert_eq!(at(text, &root, "b").0, &Value::String(r"C:\raw".into()));
    assert_eq!(at(text, &root, "c"), (&Value::Integer(31), "0x1F".into()));
    assert_eq!(at(text, &root, "d").0, &Value::Integer(-1000));
    assert_eq!(at(text, &root, "e").0, &Value::Float(2500.0));
    assert_eq!(at(text, &root, "f").0, &Value::Boolean(true));
    assert_eq!(array(at(text, &root, "g").0).len(), 3);
    let u = table(&table(at(text, &root, "t").0).get("u").expect("u").item.value);
    assert_eq!(u.get("v").map(|e| &e.item.value), Some(&Value::Integer(1)));
    let second = table(&array(at(text, &root, "w").0).get(1).expect("second table").value);
    assert_eq!(second.get("x").map(|e| &e.item.value), Some(&Value::Integer(2)));
    let y = table(&second.get("y").expect("dotted key").item.value);
    assert_eq!(
        y.get("z").map(|e| &e.item.value),
        Some(&Value::String("multiline".into()))
    );
}

/// A defect names its range, and the reader continues on the next line, so one pass reports each problem.
/// The later valid key keeps its value. A duplicate key, a date and a string without its end are defects.
#[test]
fn reader_problems() {
    let text = "a = \"open\nb 1\nc = 1\nc = 2\nd = 1979-05-27\ne = 3\n";
    let (root, problems) = toml::parse(text);
    let rows: Vec<_> = problems
        .iter()
        .map(|p| (text.get(p.range.clone()).unwrap_or_default(), p.message.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("\"open", "the string has no end on its line"),
            ("b 1", "expected `=` after the key"),
            ("c", "duplicate key `c`"),
            ("1979-05-27", "a date or a time is no configuration value"),
        ]
    );
    assert_eq!(root.get("e").map(|e| &e.item.value), Some(&Value::Integer(3)));
}

/// The pinned driver fails on an unknown key and proposes the nearest one. It warns on a deprecated key and uses its
/// value under the current name. A value of the wrong type fails and keeps the default. `third-party` is free.
/// This reader reports each problem with its range in one pass.
#[test]
fn clippy_keys() {
    let text = "too-many-argument-threshold = 3\ncyclomatic-complexity-threshold = 30\navoid-breaking-exported-api = \"no\"\nconst-literal-digits-threshold = 5000000000\nmsrv = \"1.70\"\n[third-party]\nanything = 1\n";
    let (config, problems) = ClippyConfig::read(text.as_bytes());
    let rows: Vec<_> = problems
        .iter()
        .map(|p| {
            (
                p.severity,
                text.get(p.range.clone()).unwrap_or_default(),
                p.message.as_str(),
                p.suggestion.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                Severity::Error,
                "too-many-argument-threshold",
                "unknown field name",
                Some("too-many-arguments-threshold")
            ),
            (
                Severity::Warning,
                "cyclomatic-complexity-threshold",
                "use of a deprecated field",
                Some("cognitive-complexity-threshold")
            ),
            (Severity::Error, "\"no\"", "expected a boolean", None),
            (
                Severity::Error,
                "5000000000",
                "integer is not within the expected range (0..4294967295)",
                None
            ),
        ]
    );
    assert_eq!(config.integer("too-many-arguments-threshold"), Some(7));
    assert_eq!(config.integer("cognitive-complexity-threshold"), Some(30));
    assert_eq!(config.boolean("avoid-breaking-exported-api"), Some(true));
    assert_eq!(config.integer("const-literal-digits-threshold"), Some(30));
    assert_eq!(config.msrv(), Some([1, 70, 0]));
}

/// The pinned driver stops at an unknown key, a value of the wrong type or a missing key in a table of a list. The rows
/// are its errors for this file. A reader that takes such a table gives findings that the driver does not give.
#[test]
fn table_keys() {
    let text = r#"disallowed-macros = [{ path = "a", recommendation = "x" }, { path = "b", reasn = "x", reason = 1 }, 2]
disallowed-methods = [{ path = "c", reason = "x", replacement = "y", allow-invalid = true }, { allow-invalid = "x" }]
await-holding-invalid-types = [{ path = "d", replacement = "x" }]
enforced-import-renames = [{ path = 1, rename = "e" }]
"#;
    let (_, problems) = ClippyConfig::read(text.as_bytes());
    let rows: Vec<_> = problems
        .iter()
        .map(|p| {
            (
                text.get(p.range.clone()).unwrap_or_default(),
                p.message.as_str(),
                p.suggestion.as_deref(),
            )
        })
        .collect();
    let expected = [
        ("recommendation", "unknown key", None),
        ("reasn", "unknown key", Some("reason")),
        ("1", "expected a string", None),
        ("2", "expected either a string or an inline table", None),
        ("\"x\"", "expected a boolean", None),
        ("{ allow-invalid = \"x\" }", "missing required field `path`", None),
        ("replacement", "unknown key", None),
        ("1", "expected a string", None),
        ("{ path = 1, rename = \"e\" }", "missing required field `path`", None),
    ];
    assert_eq!(rows, expected);
    assert!(problems.iter().all(|p| p.severity == Severity::Error));
}

/// A `".."` item adds the pinned defaults to a list such as `doc-valid-idents`. Without it the list replaces them.
/// A list without defaults keeps `".."` as a value.
#[test]
fn list_defaults() {
    let (extended, _) = ClippyConfig::read(b"doc-valid-idents = [\"ClipPy\", \"..\"]\nallowed-dotfiles = [\"..\"]\n");
    let idents = extended.strings("doc-valid-idents");
    assert_eq!(idents.first(), Some(&"ClipPy"));
    assert!(idents.contains(&"GitHub"));
    assert_eq!(extended.strings("allowed-dotfiles"), [".."]);
    let (replaced, _) = ClippyConfig::read(b"doc-valid-idents = [\"ClipPy\"]\n");
    assert_eq!(replaced.strings("doc-valid-idents"), ["ClipPy"]);
    assert_eq!(
        ClippyConfig::default().strings("disallowed-names"),
        ["foo", "baz", "quux"]
    );
}

/// The driver takes `.clippy.toml` before `clippy.toml` in the first directory that holds one, from the start
/// directory up, and warns that it ignores the second file. A file in a parent directory comes after.
#[test]
fn file_location() {
    let files = [
        Path::new("/w/a/clippy.toml"),
        Path::new("/w/a/.clippy.toml"),
        Path::new("/w/clippy.toml"),
    ];
    let found = locate(Path::new("/w/a/b"), |p| files.contains(&p));
    assert_eq!(
        found,
        Located {
            path: Some(PathBuf::from("/w/a/.clippy.toml")),
            ignored: Some(PathBuf::from("/w/a/clippy.toml")),
        }
    );
    let parent = locate(Path::new("/w/x"), |p| files.contains(&p));
    assert_eq!(parent.path, Some(PathBuf::from("/w/clippy.toml")));
    assert_eq!(locate(Path::new("/z"), |_| false), Located::default());
}

/// A group reads its threshold from the file. matrixmultiply sets `too-many-arguments-threshold = 20`, and the
/// pinned default of 7 gave 9 wrong findings (corpus run 80). The default configuration keeps the pinned limit.
#[test]
fn configured_thresholds() {
    let source = "fn f(a: u8, b: u8, c: u8, d: u8) {}\n";
    let tree = rsc_syntax::parse(source.as_bytes(), rsc_syntax::Edition::E2021);
    let messages = |config: &ClippyConfig| -> Vec<String> {
        check_configured(
            tree.root(),
            Group::Signatures,
            |r| r == "clippy::too_many_arguments",
            None,
            config,
        )
        .expect("valid source")
        .into_iter()
        .map(|hit| hit.finding.message.to_string())
        .collect()
    };
    let (three, _) = ClippyConfig::read(b"too-many-arguments-threshold = 3\n");
    assert_eq!(messages(&three), ["this function has too many arguments (4/3)"]);
    assert_eq!(messages(&ClippyConfig::default()), Vec::<String>::new());
}

/// `msrv` in the file replaces the minimum version that the host passed with the group, as it takes precedence over
/// `rust-version` in the pinned driver. Associated constants such as `u32::MAX` need Rust 1.43.
#[test]
fn configured_minimum_version() {
    let tree = rsc_syntax::parse(b"const M: u32 = std::u32::MAX;\n", rsc_syntax::Edition::E2021);
    let count = |config: &ClippyConfig| {
        check_configured(
            tree.root(),
            Group::Arithmetic(u32::MAX),
            |r| r == "clippy::legacy_numeric_constants",
            None,
            config,
        )
        .expect("valid source")
        .len()
    };
    let (old, _) = ClippyConfig::read(b"msrv = \"1.42\"\n");
    assert_eq!((count(&old), count(&ClippyConfig::default())), (0, 1));
}
