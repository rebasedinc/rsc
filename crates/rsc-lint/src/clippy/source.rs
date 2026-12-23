//! Compare source rules in one preorder walk. The caller supplies active syntax and effective policy.

mod attributes;
pub mod calls;
pub mod casts;
pub mod conversions;
mod expansion;
pub mod expressions;
mod items;
pub mod macros;
mod tokens;
pub mod types;
pub mod verified;

pub use attributes::AttributeChecks;
pub use expansion::{ItemError, ItemMatch, ItemOrigin, SourceItem};
pub use items::{SINGLE_COMPONENT_PATH_IMPORTS, import_deletions};

use std::{borrow::Cow, ops::Range};

use rsc_syntax::{Element, Kind, LiteralExpr, NodeKind as N, SyntaxNode};

use super::{
    NEEDLESS_RAW_STRINGS, NumericMatch, NumericOptions, PatternChecks, PrecedenceMatch, REST_PATTERN_ACCESSIBLE_FIELD,
    RawStringMatch, numeric, raw_string,
};

const MACHINE: &str = "MachineApplicable";
const REVIEW: &str = "MaybeIncorrect";
const UNSPECIFIED: &str = "Unspecified";
const PLACEHOLDERS: &str = "HasPlaceholders";

// Caller-supplied facts cover only complete, active syntax. Never replace invalid bytes with a lossy spelling.
fn text(node: SyntaxNode<'_>) -> Result<&str, Range<usize>> {
    str::from_utf8(node.text()).map_err(|_| node.range())
}

// Rebuilding the expression can erase trivia between the retained operands. Keep the warning.
fn preserve_comments(node: SyntaxNode<'_>, hits: &mut [SourceMatch<'_>]) {
    if !hits.is_empty()
        && node
            .tokens()
            .any(|(kind, _)| matches!(kind, Kind::LineComment(_) | Kind::BlockComment(_)))
    {
        for hit in hits {
            hit.change = Change::None;
        }
    }
}

/// One candidate in the original source. Resolve its own policy before requesting replacements.
#[derive(Debug)]
pub struct SourceMatch<'a> {
    /// Qualified selector in the pinned catalog.
    pub rule: &'static str,
    /// Primary range in original file bytes.
    pub range: Range<usize>,
    /// Resolve policy at this position. A struct can report a problem on a field.
    pub site: usize,
    /// The primary message.
    pub message: Cow<'static, str>,
    /// Report this finding after the early checks on authored and expanded items.
    pub late: bool,
    /// A separate note before the suggested change.
    pub note: Option<&'static str>,
    /// The driver level and text of a note or help message.
    pub advice: Option<(&'static str, Cow<'static, str>)>,
    /// A related range. A second primary range has an empty label.
    pub related: Option<(Range<usize>, &'static str)>,
    change: Change<'a>,
}

#[derive(Debug)]
enum Change<'a> {
    None,
    Replace(&'a str),
    Proposal(&'static str, Cow<'a, str>),
    Suggest(Range<usize>, &'static str, String),
    Remove(Range<usize>),
    Multipart(&'static str, Vec<(Range<usize>, String)>),
    // Each edit is one choice.
    Alternatives(Vec<(Range<usize>, Cow<'static, str>)>),
    Octal(u8),
    Tabs,
    BlankLines(Vec<Range<usize>>),
    Number(NumericMatch<'a>),
    Raw(RawStringMatch, usize),
    Precedence(PrecedenceMatch<'a>, usize),
}

impl<'a> SourceMatch<'a> {
    fn new(rule: &'static str, range: Range<usize>, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            rule,
            site: range.start,
            range,
            message: message.into(),
            late: false,
            note: None,
            advice: None,
            related: None,
            change: Change::None,
        }
    }

    fn advice(mut self, text: impl Into<Cow<'static, str>>) -> Self {
        self.advice = Some(("help", text.into()));
        self
    }

    fn suggest(mut self, range: Range<usize>, mode: &'static str, replacement: impl Into<String>) -> Self {
        self.change = Change::Suggest(range, mode, replacement.into());
        self
    }

    fn replace(mut self, mode: &'static str, replacement: impl Into<Cow<'a, str>>) -> Self {
        self.change = Change::Proposal(mode, replacement.into());
        self
    }

    /// Return the ordered ranges, driver applicability and replacement text for comparison only.
    /// Numeric, byte-order, octal and `single_range_in_vec_init` suggestions are alternatives. Each other rule needs all
    /// its edits together.
    pub fn edits(self) -> Vec<(Range<usize>, &'static str, String)> {
        let automatic = "MachineApplicable";
        match self.change {
            Change::None => Vec::new(),
            Change::Replace(text) => vec![(self.range, automatic, text.to_owned())],
            Change::Proposal(mode, text) => vec![(self.range, mode, text.into_owned())],
            Change::Suggest(range, mode, text) => vec![(range, mode, text)],
            Change::Remove(range) => vec![(range, automatic, String::new())],
            Change::Multipart(mode, parts) => parts.into_iter().map(|(r, text)| (r, mode, text)).collect(),
            Change::Tabs => vec![(self.range.clone(), "MaybeIncorrect", "    ".repeat(self.range.len()))],
            Change::BlankLines(gaps) => gaps.into_iter().map(|r| (r, "MaybeIncorrect", String::new())).collect(),
            Change::Alternatives(values) => values
                .into_iter()
                .map(|(range, value)| (range, REVIEW, value.into_owned()))
                .collect(),
            Change::Octal(value) => {
                // A null escape consumes only `\0`. Preserve the exact number of following digits.
                let width = self.range.len() - 2;
                vec![
                    (self.range.clone(), "MaybeIncorrect", format!(r"\x{value:02x}")),
                    (self.range, "MaybeIncorrect", format!(r"\x00{value:0width$o}")),
                ]
            }
            Change::Number(m) => m.suggestions().map(|(mode, s)| (self.range.clone(), mode, s)).collect(),
            Change::Raw(m, base) => m
                .removals()
                .map(|r| (base + r.start..base + r.end, automatic, String::new()))
                .collect(),
            Change::Precedence(m, base) => m
                .edits()
                .map(|(r, text)| (base + r.start..base + r.end, automatic, text))
                .collect(),
        }
    }
}

/// State for one authored file. Each family sees only its own syntax kinds.
#[derive(Debug)]
pub struct SourceChecks {
    run: Passes,
    items: items::Items,
    patterns: PatternChecks,
    numbers: NumericOptions,
    allow_one_hash: bool,
    /// The minor number of the package's minimum Rust version.
    minor: u32,
}

// Decide once per file. Some predicates return several selectors for the same syntax.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Passes {
    type_names: bool,
    patterns: bool,
    nested: bool,
    environment: bool,
    groupings: bool,
    offsets: bool,
    ranges: bool,
    unit_tail: bool,
    unit_returns: bool,
    raw: bool,
    octal: bool,
    tabs: bool,
    spacing: bool,
    forwarded: bool,
    numbers: bool,
    expanded: bool,
    visibility: bool,
    fields: bool,
    modules: bool,
    exports: bool,
    singles: bool,
    self_imports: bool,
    renames: bool,
    lifetimes: bool,
    bindings: bool,
    static_refs: bool,
    inline_bounds: bool,
    split_bounds: bool,
    receiver: bool,
    precedence: bool,
    operators: bool,
    adjacent: bool,
    arrays: bool,
    branches: bool,
    placeholder: bool,
    assignments: bool,
    parentheses: bool,
    alternatives: bool,
    shorthand: bool,
    rounding: bool,
}

impl Passes {
    fn new(include: impl Fn(&'static str) -> bool) -> Self {
        let unit = include(expressions::UNIT);
        Self {
            type_names: include("clippy::builtin_type_shadow"),
            singles: include(SINGLE_COMPONENT_PATH_IMPORTS),
            patterns: [
                "clippy::redundant_at_rest_pattern",
                "clippy::redundant_pattern",
                "clippy::unneeded_field_pattern",
                "clippy::unneeded_wildcard_pattern",
            ]
            .into_iter()
            .any(&include),
            raw: include(NEEDLESS_RAW_STRINGS) || include("clippy::needless_raw_string_hashes"),
            numbers: [
                "clippy::decimal_literal_representation",
                "clippy::inconsistent_digit_grouping",
                "clippy::large_digit_groups",
                "clippy::mistyped_literal_suffixes",
                "clippy::mixed_case_hex_literals",
                "clippy::separated_literal_suffix",
                "clippy::unreadable_literal",
                "clippy::unseparated_literal_suffix",
                "clippy::unusual_byte_groupings",
                "clippy::zero_prefixed_literal",
            ]
            .into_iter()
            .any(&include),
            precedence: include("clippy::precedence") || include("clippy::precedence_bits"),
            unit_tail: unit,
            unit_returns: unit,
            nested: include(NESTED),
            environment: include(expressions::ENVIRONMENT),
            groupings: include(expressions::GROUPINGS),
            offsets: include(expressions::OFFSET),
            ranges: include(expressions::RANGE),
            octal: include(tokens::OCTAL),
            tabs: include(tokens::TABS),
            spacing: include(items::DOC_GAP) || include(items::ATTRIBUTE_GAP),
            forwarded: false,
            visibility: include("clippy::pub_with_shorthand")
                || include("clippy::pub_without_shorthand")
                || include("clippy::needless_pub_self"),
            fields: include("clippy::field_scoped_visibility_modifiers") || include("clippy::partial_pub_fields"),
            modules: include("clippy::inline_modules"),
            exports: include("clippy::pub_use"),
            self_imports: include("clippy::unnecessary_self_imports"),
            renames: include("clippy::unsafe_removed_from_name"),
            lifetimes: include("clippy::single_char_lifetime_names"),
            bindings: include(items::BINDINGS),
            static_refs: include(items::STATIC_REFS),
            inline_bounds: include(items::INLINE_BOUNDS),
            split_bounds: include(items::SPLIT_BOUNDS),
            receiver: include(items::RECEIVER),
            operators: include("clippy::suspicious_assignment_formatting")
                || include("clippy::suspicious_unary_op_formatting"),
            adjacent: include("clippy::possible_missing_else"),
            arrays: include("clippy::possible_missing_comma"),
            branches: include("clippy::suspicious_else_formatting"),
            placeholder: include("clippy::let_with_type_underscore"),
            assignments: include("clippy::multi_assignments"),
            parentheses: include("clippy::double_parens"),
            alternatives: include("clippy::needless_else") || include("clippy::else_if_without_else"),
            shorthand: include(expressions::SHORTHAND),
            rounding: include(expressions::ROUNDING),
            expanded: false,
        }
    }

    // The pinned rules that need a newer Rust than the package's minimum stay off.
    fn since(&mut self, minor: u32) {
        self.shorthand &= minor >= 17;
        self.static_refs &= minor >= 17;
        self.nested &= minor >= 53;
    }
}

impl Default for SourceChecks {
    fn default() -> Self {
        Self::new(NumericOptions::default(), false, "")
    }
}

impl SourceChecks {
    /// Start a file with the package's literal settings and the directory for its child modules.
    /// Use the same path spelling as the driver. An empty directory names the current directory.
    pub fn new(numbers: NumericOptions, allow_one_hash: bool, directory: &str) -> Self {
        Self::with_passes(Passes::new(|_| true), numbers, allow_one_hash, directory)
    }

    fn with_passes(run: Passes, numbers: NumericOptions, allow_one_hash: bool, directory: &str) -> Self {
        Self {
            run,
            numbers,
            allow_one_hash,
            minor: u32::MAX,
            patterns: PatternChecks::default(),
            items: items::Items::new(directory),
        }
    }

    /// Skip predicates that cannot contribute to this comparison. Call before the first visit.
    /// Include possible source overrides. A shared predicate can still emit a companion rule.
    #[must_use]
    pub fn select(mut self, include: impl Fn(&'static str) -> bool) -> Self {
        self.run = Passes::new(include);
        self.run.since(self.minor);
        self
    }

    /// Read the module facts of the file. The pinned `single_component_path_imports` skips each module below a `mod`
    /// item written `pub`.
    #[must_use]
    pub fn exports(mut self, exports: verified::Exports<'_>) -> Self {
        self.items.public = exports.public_module();
        self
    }

    /// Apply the package's minimum Rust version `1.minor` as the pinned rules do. Without it the newest version applies.
    #[must_use]
    pub fn minimum(mut self, minor: u32) -> Self {
        self.minor = minor;
        self.run.since(minor);
        self
    }

    /// Visit each active node once in preorder. Exclude expansions and unsupported source contexts.
    /// Save late findings until the early findings from all items have been reported.
    /// Use the same effective levels for competing rules and the final decision on each candidate.
    /// For `option_env_unwrap`, enable only calls that resolve to the built-in `option_env!`.
    pub fn visit<'a>(
        &mut self,
        node: SyntaxNode<'a>,
        mut enabled: impl FnMut(&'static str, usize) -> bool,
        mut emit: impl FnMut(SourceMatch<'a>),
    ) {
        let run = &self.run;
        if run.unit_returns
            && (node.kind() == N::Item || node.kind() == N::Path && node.text().ends_with(b")"))
            && let Some(hit) = expressions::unit_return(node)
        {
            emit(hit);
        }
        if run.nested
            && node.kind() == N::Pattern
            && let Some(hit) = nested(node)
        {
            emit(hit);
        }
        if run.ranges
            && matches!(node.kind(), N::Range | N::Pattern)
            && let Some(hit) = expressions::range(node, self.minor >= 26)
        {
            emit(hit);
        }
        match node.kind() {
            // The compiler checks all declared type names before it visits the lifetime parameters.
            N::Generics if run.type_names => {
                for name in node.child_nodes().filter(|n| n.kind() == N::TypeParameter) {
                    self.patterns
                        .visit(name, |_| false, |m| emit(SourceMatch::new(m.rule, m.range, m.message)));
                }
            }
            N::Parameter | N::Pattern if run.patterns => {
                self.patterns.visit(
                    node,
                    |at| !enabled(REST_PATTERN_ACCESSIBLE_FIELD, at),
                    |m| {
                        let mut hit = SourceMatch::new(m.rule, m.range, m.message);
                        hit.advice = m.help.map(|text| ("help", text.into()));
                        if let Some(text) = m.replacement {
                            hit.change = Change::Replace(text);
                        }
                        emit(hit);
                    },
                );
            }
            N::Attribute if run.tabs => tokens::tabs(node, emit),
            N::Literal if run.octal && matches!(node.text(), [b'"', ..] | [b'b', b'"', ..]) => {
                tokens::octal(node, emit);
            }
            N::Literal if run.raw || run.numbers => {
                let lit = LiteralExpr::cast(node).expect("literal node");
                if run.raw
                    && matches!(lit.text(), [b'r', ..] | [b'b' | b'c', b'r', ..])
                    && let Some(m) = raw_string(
                        lit,
                        enabled(NEEDLESS_RAW_STRINGS, lit.range().start),
                        self.allow_one_hash,
                    )
                {
                    let mut hit = SourceMatch::new(m.rule, lit.range(), m.message).advice(m.advice(lit));
                    hit.change = Change::Raw(m, 0);
                    emit(hit);
                    return;
                }
                if run.numbers {
                    numeric::spelling(lit.text(), run.expanded, self.numbers, |m| {
                        let mut hit = SourceMatch::new(m.rule, lit.range(), m.message).advice(m.advice());
                        hit.change = Change::Number(m);
                        emit(hit);
                    });
                }
            }
            N::File if run.singles => self.items.index_imports(node, false),
            N::Item
                if run.visibility
                    || run.spacing
                    || run.fields
                    || run.bindings
                    || run.static_refs
                    || run.inline_bounds
                    || run.split_bounds
                    || run.receiver
                    || run.modules
                    || run.exports
                    || run.singles
                    || run.self_imports
                    || run.renames =>
            {
                self.items.visit(node, run, &mut emit)
            }
            N::LifetimeParameter if run.lifetimes && node.text().len() == 2 => emit(
                SourceMatch::new(
                    "clippy::single_char_lifetime_names",
                    node.range(),
                    "single-character lifetime names are likely uninformative",
                )
                .advice("use a more informative name"),
            ),
            N::Binary | N::Postfix | N::Block | N::Expression | N::Aggregate | N::Statement => {
                if run.bindings && node.kind() == N::Statement {
                    self.items.locals(node, &mut emit);
                }
                expressions::visit(node, run, |hit| {
                    if hit.rule != expressions::ENVIRONMENT || enabled(hit.rule, hit.site) {
                        emit(hit);
                    }
                });
            }
            _ => {}
        }
    }
}

const NESTED: &str = "clippy::unnested_or_patterns";

// Nest only one varying field. Combining two differences would admit new values.
fn nested(node: SyntaxNode<'_>) -> Option<SourceMatch<'_>> {
    if !node
        .children()
        .any(|e| matches!(e, Element::Token(Kind::Punct(b'|'), _)))
    {
        return None;
    }
    let binding = |n: SyntaxNode<'_>| n.children().any(|e| matches!(e, Element::Token(Kind::Punct(b'@'), _)));
    let mut arms = node.child_nodes();
    let first = arms.next()?;
    let mut parts = first.child_nodes();
    let name = parts.next()?;
    let bind = binding(first);
    if name.kind() != N::Path || name.range().start != first.range().start || (!bind && !first.text().ends_with(b")")) {
        return None;
    }
    let fields: Vec<_> = parts.collect();
    let mut changing = None;
    let mut choices = String::new();
    let mut mixed = false;
    for arm in arms {
        let mut parts = arm.child_nodes();
        let other = parts.next()?;
        if other.text() != name.text() || binding(arm) != bind {
            mixed = true;
            continue;
        }
        if other.range().start != arm.range().start || (!bind && !arm.text().ends_with(b")")) {
            return None;
        }
        let mut difference = None;
        for field in &fields {
            let part = parts.next()?;
            if part.kind() != N::Pattern || field.kind() != N::Pattern {
                return None;
            }
            if field.text() != part.text() && difference.replace((field, part)).is_some() {
                return None;
            }
        }
        let (field, part) = difference?;
        if parts.next().is_some() || changing.as_ref().is_some_and(|r| *r != field.range()) {
            return None;
        }
        if changing.is_none() {
            changing = Some(field.range());
            if bind {
                choices.push('(');
            }
            choices.push_str(str::from_utf8(field.text()).ok()?);
        }
        choices.push_str(" | ");
        choices.push_str(str::from_utf8(part.text()).ok()?);
    }
    let field = changing?;
    let mut hit = SourceMatch::new(NESTED, node.range(), "unnested or-patterns");
    // Keep all alternatives in order. A guard can observe their order.
    if !mixed && !node.text().contains(&b'/') {
        if bind {
            choices.push(')');
        }
        let start = first.range().start;
        let mut text = str::from_utf8(first.text()).ok()?.to_owned();
        text.replace_range(field.start - start..field.end - start, &choices);
        hit = hit.advice("nest the patterns");
        hit.change = Change::Proposal("MachineApplicable", text.into());
    }
    Some(hit)
}
