//! The `clippy.toml` of a package, read as the pinned driver reads it.
//!
//! The host finds the file with [`locate`] and supplies its bytes, so no rule reads a file. [`ClippyConfig::read`]
//! checks each key against the keys of the pinned driver and gives each problem with its byte range. A rule reads a
//! setting through a typed accessor, which gives the pinned default for a missing or invalid value.

pub mod toml;

use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use toml::{Item, Table, Value};

/// The kind and the default of one key.
#[derive(Clone, Copy, Debug)]
enum Kind {
    Bool(bool),
    Integer { default: Option<u64>, max: u64 },
    Version,
    // A list of strings.
    Strings(&'static [&'static str]),
    // A list of strings whose `".."` item adds the defaults.
    Extendable(&'static [&'static str]),
    // Paths as strings, or as tables with these keys. Each table needs `path`, the first one.
    Paths(&'static [&'static str]),
    // Arrays of two strings.
    Pairs,
    // Tables with these string keys.
    Tables(&'static [&'static str]),
    // One of these strings.
    Choice(&'static [&'static str]),
    // An ordering setting that only the driver reads.
    Structured,
    // A deprecated name of another key.
    Renamed(&'static str),
}

const DISALLOWED: &[&str] = &["path", "reason", "replacement", "allow-invalid"];

/// The default `doc-valid-idents` of the pinned driver.
pub(crate) const DOC_VALID_IDENTS: &[&str] = &[
    "KiB",
    "MiB",
    "GiB",
    "TiB",
    "PiB",
    "EiB",
    "MHz",
    "GHz",
    "THz",
    "AccessKit",
    "CoAP",
    "CoreFoundation",
    "CoreGraphics",
    "CoreText",
    "DevOps",
    "Direct2D",
    "Direct3D",
    "DirectWrite",
    "DirectX",
    "ECMAScript",
    "GPLv2",
    "GPLv3",
    "GitHub",
    "GitLab",
    "IPv4",
    "IPv6",
    "InfiniBand",
    "RoCE",
    "ClojureScript",
    "CoffeeScript",
    "JavaScript",
    "PostScript",
    "PureScript",
    "TypeScript",
    "PowerPC",
    "PowerShell",
    "WebAssembly",
    "NaN",
    "NaNs",
    "OAuth",
    "GraphQL",
    "SQLite",
    "MySQL",
    "PostgreSQL",
    "MariaDB",
    "MongoDB",
    "OCaml",
    "OpenAL",
    "OpenDNS",
    "OpenGL",
    "OpenMP",
    "OpenSSH",
    "OpenSSL",
    "OpenStreetMap",
    "OpenTelemetry",
    "OpenType",
    "WebAuthn",
    "WebGL",
    "WebGL2",
    "WebGPU",
    "WebRTC",
    "WebSocket",
    "WebTransport",
    "WebP",
    "OpenExr",
    "YCbCr",
    "sRGB",
    "TensorFlow",
    "TrueType",
    "iOS",
    "macOS",
    "FreeBSD",
    "NetBSD",
    "OpenBSD",
    "NixOS",
    "TeX",
    "LaTeX",
    "BibTeX",
    "BibLaTeX",
    "MinGW",
    "CamelCase",
    "x86_64",
    "CommonMark",
    "IntelliJ",
];

/// The keys of the pinned driver (`clippy_config/src/conf.rs` at rust `61893d5636`) in name order.
const KEYS: &[(&str, Kind)] = &[
    ("absolute-paths-allowed-crates", Kind::Strings(&[])),
    (
        "absolute-paths-max-segments",
        Kind::Integer {
            default: Some(2),
            max: u64::MAX,
        },
    ),
    ("accept-comment-above-attributes", Kind::Bool(true)),
    ("accept-comment-above-statement", Kind::Bool(true)),
    ("allow-comparison-to-zero", Kind::Bool(true)),
    ("allow-dbg-in-tests", Kind::Bool(false)),
    ("allow-exact-repetitions", Kind::Bool(true)),
    ("allow-expect-in-consts", Kind::Bool(true)),
    ("allow-expect-in-tests", Kind::Bool(false)),
    ("allow-indexing-slicing-in-tests", Kind::Bool(false)),
    ("allow-large-stack-frames-in-tests", Kind::Bool(true)),
    ("allow-mixed-uninlined-format-args", Kind::Bool(true)),
    ("allow-one-hash-in-raw-strings", Kind::Bool(false)),
    ("allow-panic-in-tests", Kind::Bool(false)),
    ("allow-print-in-tests", Kind::Bool(false)),
    ("allow-private-module-inception", Kind::Bool(false)),
    (
        "allow-renamed-params-for",
        Kind::Extendable(&["core::convert::From", "core::convert::TryFrom", "core::str::FromStr"]),
    ),
    ("allow-unwrap-in-consts", Kind::Bool(true)),
    ("allow-unwrap-in-tests", Kind::Bool(false)),
    ("allow-unwrap-types", Kind::Strings(&[])),
    ("allow-useless-vec-in-tests", Kind::Bool(false)),
    ("allowed-dotfiles", Kind::Strings(&[])),
    ("allowed-duplicate-crates", Kind::Strings(&[])),
    (
        "allowed-idents-below-min-chars",
        Kind::Extendable(&["i", "j", "x", "y", "z", "w", "n"]),
    ),
    (
        "allowed-prefixes",
        Kind::Extendable(&["to", "as", "into", "from", "try_into", "try_from"]),
    ),
    ("allowed-scripts", Kind::Extendable(&["Latin"])),
    ("allowed-wildcard-imports", Kind::Strings(&[])),
    ("arithmetic-side-effects-allowed", Kind::Strings(&[])),
    ("arithmetic-side-effects-allowed-binary", Kind::Pairs),
    ("arithmetic-side-effects-allowed-unary", Kind::Strings(&[])),
    (
        "array-size-threshold",
        Kind::Integer {
            default: Some(16384),
            max: u64::MAX,
        },
    ),
    ("avoid-breaking-exported-api", Kind::Bool(true)),
    (
        "await-holding-invalid-types",
        Kind::Paths(&["path", "reason", "allow-invalid"]),
    ),
    ("blacklisted-names", Kind::Renamed("disallowed-names")),
    ("cargo-ignore-publish", Kind::Bool(false)),
    ("check-grouped-late-init", Kind::Bool(true)),
    ("check-incompatible-msrv-in-tests", Kind::Bool(false)),
    ("check-inconsistent-struct-field-initializers", Kind::Bool(false)),
    ("check-private-items", Kind::Bool(false)),
    (
        "cognitive-complexity-threshold",
        Kind::Integer {
            default: Some(25),
            max: u64::MAX,
        },
    ),
    (
        "const-literal-digits-threshold",
        Kind::Integer {
            default: Some(30),
            max: 4_294_967_295,
        },
    ),
    (
        "cyclomatic-complexity-threshold",
        Kind::Renamed("cognitive-complexity-threshold"),
    ),
    ("disallowed-fields", Kind::Paths(DISALLOWED)),
    ("disallowed-macros", Kind::Paths(DISALLOWED)),
    ("disallowed-methods", Kind::Paths(DISALLOWED)),
    ("disallowed-names", Kind::Extendable(&["foo", "baz", "quux"])),
    ("disallowed-types", Kind::Paths(DISALLOWED)),
    ("doc-valid-idents", Kind::Extendable(DOC_VALID_IDENTS)),
    ("enable-raw-pointer-heuristic-for-send", Kind::Bool(true)),
    ("enforce-iter-loop-reborrow", Kind::Bool(false)),
    ("enforced-import-renames", Kind::Tables(&["path", "rename"])),
    (
        "enum-variant-name-threshold",
        Kind::Integer {
            default: Some(3),
            max: u64::MAX,
        },
    ),
    (
        "enum-variant-size-threshold",
        Kind::Integer {
            default: Some(200),
            max: u64::MAX,
        },
    ),
    (
        "excessive-nesting-threshold",
        Kind::Integer {
            default: Some(0),
            max: u64::MAX,
        },
    ),
    (
        "future-size-threshold",
        Kind::Integer {
            default: Some(16384),
            max: u64::MAX,
        },
    ),
    ("ignore-interior-mutability", Kind::Extendable(&["bytes::Bytes"])),
    ("inherent-impl-lint-scope", Kind::Choice(&["crate", "file", "module"])),
    ("large-error-ignored", Kind::Strings(&[])),
    (
        "large-error-threshold",
        Kind::Integer {
            default: Some(128),
            max: u64::MAX,
        },
    ),
    ("lint-commented-code", Kind::Bool(false)),
    (
        "lint-inconsistent-struct-field-initializers",
        Kind::Renamed("check-inconsistent-struct-field-initializers"),
    ),
    (
        "literal-representation-threshold",
        Kind::Integer {
            default: Some(16384),
            max: u64::MAX,
        },
    ),
    (
        "matches-for-let-else",
        Kind::Choice(&["AllTypes", "WellKnownTypes", "Never"]),
    ),
    (
        "max-fn-params-bools",
        Kind::Integer {
            default: Some(3),
            max: u64::MAX,
        },
    ),
    (
        "max-include-file-size",
        Kind::Integer {
            default: Some(1000000),
            max: u64::MAX,
        },
    ),
    (
        "max-struct-bools",
        Kind::Integer {
            default: Some(3),
            max: u64::MAX,
        },
    ),
    (
        "max-suggested-slice-pattern-length",
        Kind::Integer {
            default: Some(3),
            max: u64::MAX,
        },
    ),
    (
        "max-trait-bounds",
        Kind::Integer {
            default: Some(3),
            max: u64::MAX,
        },
    ),
    ("may-panic-functions", Kind::Strings(&[])),
    ("min-ident-chars-lint-trait-impl", Kind::Bool(false)),
    (
        "min-ident-chars-threshold",
        Kind::Integer {
            default: Some(1),
            max: u64::MAX,
        },
    ),
    ("missing-docs-allow-unused", Kind::Bool(false)),
    ("missing-docs-in-crate-items", Kind::Bool(false)),
    ("module-item-order-groupings", Kind::Structured),
    ("module-items-ordered-within-groupings", Kind::Structured),
    ("msrv", Kind::Version),
    (
        "pass-by-value-size-limit",
        Kind::Integer {
            default: Some(256),
            max: u64::MAX,
        },
    ),
    (
        "pub-underscore-fields-behavior",
        Kind::Choice(&["PubliclyExported", "AllPubFields"]),
    ),
    ("recursive-self-in-type-definitions", Kind::Bool(true)),
    ("semicolon-inside-block-ignore-singleline", Kind::Bool(false)),
    ("semicolon-outside-block-ignore-multiline", Kind::Bool(false)),
    (
        "single-char-binding-names-threshold",
        Kind::Integer {
            default: Some(4),
            max: u64::MAX,
        },
    ),
    (
        "source-item-ordering",
        Kind::Strings(&["enum", "impl", "module", "struct", "trait"]),
    ),
    (
        "stack-size-threshold",
        Kind::Integer {
            default: Some(512000),
            max: u64::MAX,
        },
    ),
    ("standard-macro-braces", Kind::Tables(&["name", "brace"])),
    (
        "struct-field-name-threshold",
        Kind::Integer {
            default: Some(3),
            max: u64::MAX,
        },
    ),
    ("suppress-restriction-lint-in-const", Kind::Bool(false)),
    (
        "too-large-for-stack",
        Kind::Integer {
            default: Some(200),
            max: u64::MAX,
        },
    ),
    (
        "too-many-arguments-threshold",
        Kind::Integer {
            default: Some(7),
            max: u64::MAX,
        },
    ),
    (
        "too-many-lines-threshold",
        Kind::Integer {
            default: Some(100),
            max: u64::MAX,
        },
    ),
    ("trait-assoc-item-kinds-order", Kind::Structured),
    ("trait-impl-item-order", Kind::Structured),
    (
        "trivial-copy-size-limit",
        Kind::Integer {
            default: None,
            max: u64::MAX,
        },
    ),
    (
        "type-complexity-threshold",
        Kind::Integer {
            default: Some(250),
            max: u64::MAX,
        },
    ),
    (
        "unnecessary-box-size",
        Kind::Integer {
            default: Some(128),
            max: u64::MAX,
        },
    ),
    ("unreadable-literal-lint-fractions", Kind::Bool(true)),
    ("upper-case-acronyms-aggressive", Kind::Bool(false)),
    (
        "vec-box-size-threshold",
        Kind::Integer {
            default: Some(4096),
            max: u64::MAX,
        },
    ),
    (
        "verbose-bit-mask-threshold",
        Kind::Integer {
            default: Some(1),
            max: u64::MAX,
        },
    ),
    ("warn-on-all-wildcard-imports", Kind::Bool(false)),
    ("warn-unsafe-macro-metavars-in-private-macros", Kind::Bool(false)),
];

/// The deepest directory search, as a bound for a path that the host did not canonicalize.
const MAX_LEVELS: usize = 256;

/// The severity of a configuration problem.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Severity {
    /// The driver stops with an error. The key keeps its default.
    Error,
    /// The driver warns and continues.
    Warning,
}

/// A problem of a configuration file with its byte range.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigProblem {
    /// Whether the driver fails or only warns.
    pub severity: Severity,
    /// The byte range of the key or value.
    pub range: Range<usize>,
    /// What is wrong, in the words of the driver.
    pub message: String,
    /// A replacement for the range, such as the nearest key name.
    pub suggestion: Option<String>,
}

/// An entry of a list such as `disallowed-methods`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Disallowed<'a> {
    /// The path of the item, as the file writes it.
    pub path: &'a str,
    /// Why the package forbids the item.
    pub reason: Option<&'a str>,
    /// The code that replaces a use.
    pub replacement: Option<&'a str>,
}

/// The settings of one `clippy.toml`.
#[derive(Clone, Debug, Default)]
pub struct ClippyConfig {
    // The valid value of each key that the file sets, under its current name.
    values: Vec<(&'static str, Item)>,
}

impl ClippyConfig {
    /// Read the bytes of a configuration file. Each problem has a range in the bytes. A key with an invalid value
    /// keeps its default, as in the driver. Recognizes the pinned keys and the `third-party` table.
    #[must_use]
    pub fn read(bytes: &[u8]) -> (Self, Vec<ConfigProblem>) {
        let mut problems = Vec::new();
        let mut config = Self::default();
        let text = match std::str::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => {
                let at = error.valid_up_to();
                problems.push(problem(Severity::Error, at..at + 1, "the file is not UTF-8".into()));
                return (config, problems);
            }
        };
        let (table, syntax) = toml::parse(text);
        problems.extend(syntax.into_iter().map(|p| problem(Severity::Error, p.range, p.message)));
        for entry in &table.entries {
            if entry.key == "third-party" {
                continue;
            }
            let Some(&(mut name, mut kind)) = KEYS.iter().find(|(name, _)| *name == entry.key) else {
                let mut hit = problem(Severity::Error, entry.range.clone(), "unknown field name".into());
                let current = KEYS.iter().filter(|(_, kind)| !matches!(kind, Kind::Renamed(_)));
                hit.suggestion = closest(&entry.key, current.map(|(name, _)| *name));
                problems.push(hit);
                continue;
            };
            if let Kind::Renamed(current) = kind {
                let mut hit = problem(
                    Severity::Warning,
                    entry.range.clone(),
                    "use of a deprecated field".into(),
                );
                hit.suggestion = Some(current.to_owned());
                problems.push(hit);
                if table.get(current).is_some() {
                    problems.push(problem(
                        Severity::Error,
                        entry.range.clone(),
                        "duplicate key in document root".into(),
                    ));
                    continue;
                }
                let Some(&(next, next_kind)) = KEYS.iter().find(|(name, _)| *name == current) else {
                    continue;
                };
                (name, kind) = (next, next_kind);
            }
            if check(kind, &entry.item, &mut problems) {
                config.values.push((name, entry.item.clone()));
            }
        }
        (config, problems)
    }

    fn item(&self, key: &str) -> Option<&Item> {
        self.values.iter().find(|(name, _)| *name == key).map(|(_, item)| item)
    }

    /// Whether the file sets the key with a valid value.
    #[must_use]
    pub fn sets(&self, key: &str) -> bool {
        self.item(key).is_some()
    }

    /// An integer setting such as `too-many-arguments-threshold`, else its pinned default.
    #[must_use]
    pub fn integer(&self, key: &str) -> Option<u64> {
        match self.item(key).map(|i| &i.value) {
            Some(Value::Integer(value)) => u64::try_from(*value).ok(),
            _ => match kind(key) {
                Some(Kind::Integer { default, .. }) => default,
                _ => None,
            },
        }
    }

    /// A boolean setting such as `avoid-breaking-exported-api`, else its pinned default.
    #[must_use]
    pub fn boolean(&self, key: &str) -> Option<bool> {
        match self.item(key).map(|i| &i.value) {
            Some(Value::Boolean(value)) => Some(*value),
            _ => match kind(key) {
                Some(Kind::Bool(default)) => Some(default),
                _ => None,
            },
        }
    }

    /// A list setting such as `doc-valid-idents`. A `".."` item adds the pinned defaults after the listed values.
    #[must_use]
    pub fn strings(&self, key: &str) -> Vec<&str> {
        let defaults = match kind(key) {
            Some(Kind::Extendable(defaults) | Kind::Strings(defaults)) => defaults,
            _ => &[],
        };
        let Some(Value::Array(items)) = self.item(key).map(|i| &i.value) else {
            return defaults.to_vec();
        };
        let extend = matches!(kind(key), Some(Kind::Extendable(_)));
        let mut values: Vec<&str> = items
            .iter()
            .filter_map(|i| match &i.value {
                Value::String(s) if !(extend && s == "..") => Some(s.as_str()),
                _ => None,
            })
            .collect();
        if extend && items.iter().any(|i| matches!(&i.value, Value::String(s) if s == "..")) {
            values.extend_from_slice(defaults);
        }
        values
    }

    /// The entries of a list of paths such as `disallowed-methods`.
    #[must_use]
    pub fn paths(&self, key: &str) -> Vec<Disallowed<'_>> {
        let Some(Value::Array(items)) = self.item(key).map(|i| &i.value) else {
            return Vec::new();
        };
        let entries = items.iter().filter_map(|i| {
            let text = |key: &str| match &i.value {
                Value::Table(t) => match &t.get(key)?.item.value {
                    Value::String(s) => Some(s.as_str()),
                    _ => None,
                },
                Value::String(s) if key == "path" => Some(s.as_str()),
                _ => None,
            };
            Some(Disallowed {
                path: text("path")?,
                reason: text("reason"),
                replacement: text("replacement"),
            })
        });
        entries.collect()
    }

    /// A list of pairs such as `arithmetic-side-effects-allowed-binary`, or of tables with two strings such as
    /// `enforced-import-renames`.
    #[must_use]
    pub fn pairs(&self, key: &str) -> Vec<[&str; 2]> {
        let Some(Value::Array(items)) = self.item(key).map(|i| &i.value) else {
            return Vec::new();
        };
        let pairs = items.iter().filter_map(|i| {
            let part = |n: usize| {
                let part = match (&i.value, kind(key)) {
                    (Value::Array(pair), _) => pair.get(n)?,
                    (Value::Table(table), Some(Kind::Tables(keys))) => &table.get(keys.get(n)?)?.item,
                    _ => return None,
                };
                match &part.value {
                    Value::String(s) => Some(s.as_str()),
                    _ => None,
                }
            };
            Some([part(0)?, part(1)?])
        });
        pairs.collect()
    }

    /// The minimum Rust version as major, minor and patch. `rust-version` of the package applies when this is none.
    #[must_use]
    pub fn msrv(&self) -> Option<[u64; 3]> {
        match self.item("msrv").map(|i| &i.value) {
            Some(Value::String(text)) => version(text),
            _ => None,
        }
    }
}

fn problem(severity: Severity, range: Range<usize>, message: String) -> ConfigProblem {
    ConfigProblem {
        severity,
        range,
        message,
        suggestion: None,
    }
}

fn kind(key: &str) -> Option<Kind> {
    KEYS.iter().find(|(name, _)| *name == key).map(|(_, kind)| *kind)
}

// `1.70` or `1.70.0`, as the driver's `parse_version` reads it.
fn version(text: &str) -> Option<[u64; 3]> {
    let mut parts = [0; 3];
    let mut count = 0;
    for part in text.split('.') {
        *parts.get_mut(count)? = part.parse().ok().filter(|_| part.bytes().all(|b| b.is_ascii_digit()))?;
        count += 1;
    }
    (count >= 2).then_some(parts)
}

// The nearest key within an edit distance of 4, with `_` read as `-` and without case.
fn closest<'a>(key: &str, names: impl Iterator<Item = &'a str>) -> Option<String> {
    let key = key.replace('_', "-").to_ascii_lowercase();
    names
        .filter_map(|name| distance(&key, name).filter(|d| *d <= 4).map(|d| (d, name)))
        .min_by_key(|(d, _)| *d)
        .map(|(_, name)| name.to_owned())
}

// The Levenshtein distance of two short keys.
fn distance(a: &str, b: &str) -> Option<usize> {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut previous = *row.first()?;
        *row.first_mut()? = i + 1;
        for (j, y) in b.iter().enumerate() {
            let above = *row.get(j + 1)?;
            let left = *row.get(j)?;
            let cost = previous + usize::from(x != *y);
            *row.get_mut(j + 1)? = cost.min(above + 1).min(left + 1);
            previous = above;
        }
    }
    row.last().copied()
}

// The problems of one element of a list.
fn element(kind: Kind, item: &Item, problems: &mut Vec<ConfigProblem>) {
    let message = match (kind, &item.value) {
        (Kind::Strings(_) | Kind::Extendable(_) | Kind::Paths(_), Value::String(_)) => return,
        (Kind::Pairs, Value::Array(pair))
            if pair.len() == 2 && pair.iter().all(|p| matches!(p.value, Value::String(_))) =>
        {
            return;
        }
        (Kind::Paths(keys), Value::Table(t)) => return fields(t, keys, 1, &item.range, problems),
        (Kind::Tables(keys), Value::Table(t)) => return fields(t, keys, keys.len(), &item.range, problems),
        (Kind::Paths(_), _) => "expected either a string or an inline table",
        (Kind::Pairs, _) => "expected an array of length `2`",
        (Kind::Tables(_), _) => "expected a table",
        _ => "expected a string",
    };
    problems.push(problem(Severity::Error, item.range.clone(), message.into()));
}

// The problems of a table at `range` with these keys, of which it needs the first ones.
fn fields(table: &Table, keys: &[&str], needed: usize, range: &Range<usize>, problems: &mut Vec<ConfigProblem>) {
    for entry in &table.entries {
        let at = &entry.item.range;
        let mut suggestion = None;
        let (range, message) = match (entry.key.as_str(), &entry.item.value) {
            (key, _) if !keys.contains(&key) => {
                suggestion = closest(key, keys.iter().copied());
                (&entry.range, "unknown key")
            }
            ("allow-invalid", Value::Boolean(_)) => continue,
            ("allow-invalid", _) => (at, "expected a boolean"),
            (_, Value::String(_)) => continue,
            _ => (at, "expected a string"),
        };
        problems.push(ConfigProblem {
            suggestion,
            ..problem(Severity::Error, range.clone(), message.into())
        });
    }
    let given = |key: &str| table.get(key).is_some_and(|e| matches!(e.item.value, Value::String(_)));
    if let Some(key) = keys.iter().take(needed).find(|key| !given(key)) {
        let message = format!("missing required field `{key}`");
        problems.push(problem(Severity::Error, range.clone(), message));
    }
}

// Check one value against its kind as the driver's deserializers do. A false result keeps the default.
// A list keeps its valid elements, and each other element is an error, as in the driver.
fn check(kind: Kind, item: &Item, problems: &mut Vec<ConfigProblem>) -> bool {
    let mut fail = |range: &Range<usize>, message: &str| {
        problems.push(problem(Severity::Error, range.clone(), message.to_owned()));
        false
    };
    match (kind, &item.value) {
        (Kind::Bool(_), Value::Boolean(_)) => true,
        (Kind::Bool(_), _) => fail(&item.range, "expected a boolean"),
        (Kind::Integer { max, .. }, Value::Integer(value)) => match u64::try_from(*value) {
            Ok(value) if value <= max => true,
            _ => fail(
                &item.range,
                &format!("integer is not within the expected range (0..{max})"),
            ),
        },
        (Kind::Integer { .. }, _) => fail(&item.range, "expected an integer"),
        (Kind::Version, Value::String(text)) => {
            version(text).is_some() || fail(&item.range, "failed to parse rust version")
        }
        (Kind::Version, _) => fail(&item.range, "expected a version string"),
        (
            Kind::Strings(_) | Kind::Extendable(_) | Kind::Paths(_) | Kind::Pairs | Kind::Tables(_),
            Value::Array(items),
        ) => {
            for i in items {
                element(kind, i, problems);
            }
            if matches!(kind, Kind::Extendable(_))
                && items
                    .iter()
                    .filter(|i| matches!(&i.value, Value::String(s) if s == ".."))
                    .count()
                    > 1
            {
                problems.push(problem(
                    Severity::Warning,
                    item.range.clone(),
                    "duplicate `..` item".into(),
                ));
            }
            true
        }
        (Kind::Strings(_) | Kind::Extendable(_) | Kind::Paths(_) | Kind::Pairs | Kind::Tables(_), _) => {
            fail(&item.range, "expected an array")
        }
        (Kind::Choice(names), Value::String(text)) => {
            names.contains(&text.as_str())
                || fail(
                    &item.range,
                    &format!(
                        "expected one of: {}",
                        names.iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ")
                    ),
                )
        }
        (Kind::Choice(_), _) => fail(&item.range, "expected a string"),
        (Kind::Structured | Kind::Renamed(_), _) => true,
    }
}

/// The configuration file of a package, and a second file in the same directory that the driver ignores.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Located {
    /// The file that applies.
    pub path: Option<PathBuf>,
    /// `clippy.toml` beside a `.clippy.toml`. The driver warns that it ignores this file.
    pub ignored: Option<PathBuf>,
}

/// Find the configuration file as the pinned driver does. Start in `CLIPPY_CONF_DIR`, else in the package directory,
/// and continue in each parent. `.clippy.toml` comes before `clippy.toml` in one directory.
/// `is_file` answers for each candidate path. This function reads no file.
pub fn locate(start: &Path, mut is_file: impl FnMut(&Path) -> bool) -> Located {
    for dir in start.ancestors().take(MAX_LEVELS) {
        let mut found = [".clippy.toml", "clippy.toml"]
            .into_iter()
            .map(|name| dir.join(name))
            .filter(|path| is_file(path));
        if let Some(path) = found.next() {
            return Located {
                path: Some(path),
                ignored: found.next(),
            };
        }
    }
    Located::default()
}
