//! Structural lint rules for a borrowed Rust syntax tree.
//!
//! Compile a request's definitions with [`Rules::compile`]. The caller supplies effective levels.
//! Reuse the compiled rules across source revisions. [`Rules::check`] reads only the supplied tree.
//!
//! ```
//! use rsc_lint::{Limits, RuleFile, Rules};
//! use rsc_syntax::{Edition, parse};
//!
//! let file = RuleFile {
//!     name: "team.rules",
//!     bytes: b"v1 workspace::no_allow attribute allow => Explain the exception.",
//! };
//! let rules = Rules::compile(&[file], |_, default| default).expect("valid team rule");
//! let tree = parse(b"#[allow(dead_code)] fn f() { missing(); }", Edition::E2024);
//! let findings = rules.check(&tree, Limits::default()).expect("complete structural analysis");
//! assert_eq!(findings[0].rule, "workspace::no_allow");
//! assert_eq!(findings[0].range, 0..19);
//! ```

mod attribute;
pub mod catalog;
mod check;
pub mod clippy;
mod definition;
mod revision;

use std::collections::BTreeMap;
use std::ops::Range;

pub use check::modules::{CheckedModules, LinkProblem, ModuleError, ModuleFindings, ModuleRevision, PreparedModule};
pub use check::{CheckError, Limits, RuleLimit};
pub use definition::{DefinitionError, DefinitionProblem, RuleFile};
pub use revision::{CheckedFile, ExampleError, Work};
/// Shared language facts for semantic comparisons.
pub use rsc_analysis as analysis;
/// Module facts for crate-level comparisons.
pub use rsc_resolve as resolve;

/// The built-in finding for an expectation that matched nothing in its scope.
pub const UNFULFILLED_EXPECTATION: &str = "sr::unfulfilled_expectation";
const EXPECTATION_INDEX: usize = 0;

/// A native target outside the supported directive cannot suppress a native finding.
pub const MISPLACED_EXPECTATION: &str = "sr::misplaced_expectation";

/// The caller's effective level for a rule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Level {
    /// Disable evaluation of this rule.
    Allow,
    /// Report a warning.
    Warn,
    /// Report an error.
    Deny,
    /// Report an error and reject attempts to suppress this rule.
    Forbid,
}

/// The source of a rule identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Origin<'a> {
    /// The evaluator supplies this diagnostic.
    BuiltIn,
    /// A captured workspace definition supplies this rule.
    Workspace {
        /// The name of the definition supplied by the caller.
        file: &'a str,
        /// The physical byte range of the rule name.
        range: Range<usize>,
    },
}

/// A validated rule. Its definition supplies the text of its finding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rule<'a> {
    /// The qualified rule name.
    pub name: &'a str,
    /// The finding message.
    pub message: &'a str,
    /// The effective level.
    pub level: Level,
    /// The source of this rule's identity.
    pub origin: Origin<'a>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Predicate {
    Any,
    WithoutReason,
    NativeTarget,
}

impl Predicate {
    fn matches(self, args: attribute::Arguments) -> bool {
        match self {
            Self::Any => true,
            Self::WithoutReason => !args.reason,
            Self::NativeTarget => args.native_target,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Pattern {
    rule: usize,
    predicate: Predicate,
    including_cfg_attr: bool,
}

// Skip all missing-reason rules together. Only the placement rule also needs a native target.
#[derive(Debug, Default, Eq, PartialEq)]
struct Patterns {
    workspace: usize,
    all: Vec<Pattern>,
    with_reason: Vec<Pattern>,
}

impl Patterns {
    fn select(&self, args: attribute::Arguments) -> impl Iterator<Item = &Pattern> {
        let group = if args.reason { &self.with_reason } else { &self.all };
        group.iter().filter(move |pattern| pattern.predicate.matches(args))
    }
}

/// A use of a name that a syntax pattern selects in the source before expansion.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Form {
    /// A macro invocation, such as `dbg!(x)`. Its range is the path and the `!`.
    Macro,
    /// A method call, such as `x.unwrap()`. Its range is the method name.
    Method,
    /// A call through a path, such as `std::process::exit(1)`. Its range is the path.
    Call,
    /// A written path in a type, an expression, a pattern or a `use` tree. Its range is the path or the leaf.
    Path,
}

impl Form {
    fn read(word: &str) -> Option<Self> {
        match word {
            "macro" => Some(Self::Macro),
            "method" => Some(Self::Method),
            "call" => Some(Self::Call),
            "path" => Some(Self::Path),
            _ => None,
        }
    }
}

/// The enabled syntax patterns by form and last path segment: each rule and its whole path.
type SyntaxPatterns<'a> = BTreeMap<(Form, &'a [u8]), Vec<(usize, &'a str)>>;

/// Compiled rules and dispatch tables for one effective policy.
/// The tables borrow the definitions and allocate no storage per source revision.
#[derive(Debug)]
pub struct Rules<'a> {
    rules: Vec<Rule<'a>>,
    by_name: BTreeMap<(&'a str, &'a str), usize>,
    by_attribute: BTreeMap<&'a [u8], usize>,
    by_payload: BTreeMap<&'a [u8], usize>,
    patterns: Vec<Patterns>,
    by_syntax: SyntaxPatterns<'a>,
}

impl<'a> Rules<'a> {
    fn slot(&self, name: &[u8], conditional: bool) -> Option<usize> {
        let index = if conditional {
            &self.by_payload
        } else {
            &self.by_attribute
        };
        index.get(name).copied()
    }

    /// The enabled rules whose path ends the written segments. A path rule can also end a head of them,
    /// as `std::sync::Mutex` ends a head of `std::sync::Mutex::new`. Each rule occurs once.
    fn syntax<'s>(&'s self, form: Form, words: &'s [&'s [u8]]) -> impl Iterator<Item = usize> + 's {
        let first = if form == Form::Path { 1 } else { words.len() };
        let mut seen = Vec::new();
        (first..=words.len())
            .flat_map(move |end| {
                let head = &words[..end];
                let found = head.last().and_then(|last| self.by_syntax.get(&(form, *last)));
                found.into_iter().flatten().filter_map(move |&(rule, path)| {
                    let mut written = head.iter().rev();
                    path.rsplit("::")
                        .all(|segment| written.next().is_some_and(|w| *w == segment.as_bytes()))
                        .then_some(rule)
                })
            })
            .filter(move |rule| {
                let new = !seen.contains(rule);
                if new {
                    seen.push(*rule);
                }
                new
            })
    }

    /// Whether a rule reads a path that a `use` item can bind. A method name follows no import.
    fn follows_imports(&self) -> bool {
        self.by_syntax.keys().any(|(form, _)| *form != Form::Method)
    }

    /// Whether a policy selects path rules. Paths are the most frequent use, so other policies skip them.
    fn paths(&self) -> bool {
        self.by_syntax
            .last_key_value()
            .is_some_and(|((form, _), _)| *form == Form::Path)
    }

    /// Whether this policy's syntax patterns include each one of `other`. A prepared module records only their uses.
    fn covers(&self, other: &Rules<'_>) -> bool {
        other.by_syntax.iter().all(|(key, rules)| {
            rules.iter().all(|rule| {
                self.by_syntax
                    .iter()
                    .any(|(mine, own)| mine == key && own.iter().any(|r| r.1 == rule.1))
            })
        })
    }

    /// Read the rules in declaration order, including disabled rules.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Rule<'a>> {
        self.rules.iter()
    }

    /// Return whether this selection requires syntax. Callers can skip parsing when this returns false.
    pub fn needs_syntax(&self) -> bool {
        self.rules[EXPECTATION_INDEX].level != Level::Allow
            || !self.by_attribute.is_empty()
            || !self.by_syntax.is_empty()
    }
}

/// A finding on the exact source bytes in the supplied syntax tree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Finding<'a> {
    /// The qualified rule name.
    pub rule: &'a str,
    /// The effective level of this finding.
    pub level: Level,
    /// The message from the validated definition.
    pub message: &'a str,
    /// The original byte range. The end is exclusive.
    pub range: Range<usize>,
    /// The target of an unfulfilled expectation. Ordinary matches have no target rule.
    pub expected_rule: Option<&'a str>,
}
