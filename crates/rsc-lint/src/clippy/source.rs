//! Compare source rules in one preorder walk. The caller supplies active syntax and effective policy.

use std::{borrow::Cow, ops::Range};

use rsc_syntax::{LiteralExpr, NodeKind as N, SyntaxNode};

use super::{
    NEEDLESS_RAW_STRINGS, NumericMatch, NumericOptions, PatternChecks, PrecedenceMatch, REST_PATTERN_ACCESSIBLE_FIELD,
    RawStringMatch, formatting, item_visibility, numeric_literal, precedence, raw_string,
};

/// One candidate in the original source. Resolve its own policy before requesting replacements.
#[derive(Debug)]
pub struct SourceMatch<'a> {
    /// Qualified selector in the pinned catalog.
    pub rule: &'static str,
    /// Primary range in original file bytes.
    pub range: Range<usize>,
    /// The primary message.
    pub message: Cow<'static, str>,
    /// Additional advice when the check supplies it.
    pub help: Option<String>,
    change: Change<'a>,
}

#[derive(Debug)]
enum Change<'a> {
    None,
    Replace(&'a str),
    Number(NumericMatch<'a>),
    Raw(RawStringMatch),
    Precedence(PrecedenceMatch<'a>),
}

impl<'a> SourceMatch<'a> {
    fn new(rule: &'static str, range: Range<usize>, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            rule,
            range,
            message: message.into(),
            help: None,
            change: Change::None,
        }
    }

    /// Return the ordered ranges, driver applicability and replacement text for comparison only.
    /// Numeric suggestions are alternatives. Each other rule needs all its edits together.
    pub fn edits(self) -> Vec<(Range<usize>, &'static str, String)> {
        let automatic = "MachineApplicable";
        match self.change {
            Change::None => Vec::new(),
            Change::Replace(text) => vec![(self.range, automatic, text.to_owned())],
            Change::Number(m) => m.suggestions().map(|(mode, s)| (self.range.clone(), mode, s)).collect(),
            Change::Raw(m) => m.removals().map(|r| (r, automatic, String::new())).collect(),
            Change::Precedence(m) => m.edits().map(|(r, text)| (r, automatic, text)).collect(),
        }
    }
}

/// State for one authored file. Each family sees only its own syntax kinds.
#[derive(Debug, Default)]
pub struct SourceChecks {
    patterns: PatternChecks,
    numbers: NumericOptions,
    allow_one_hash: bool,
}

impl SourceChecks {
    /// Start a new file with the invoking package's literal settings.
    pub fn new(numbers: NumericOptions, allow_one_hash: bool) -> Self {
        Self {
            numbers,
            allow_one_hash,
            ..Self::default()
        }
    }

    /// Visit each active node once in preorder. Exclude expansions and unsupported source contexts.
    /// Use the same effective levels for competing rules and the final decision on each candidate.
    pub fn visit<'a>(
        &mut self,
        node: SyntaxNode<'a>,
        enabled: impl Fn(&'static str, usize) -> bool,
        mut emit: impl FnMut(SourceMatch<'a>),
    ) {
        match node.kind() {
            N::Parameter | N::TypeParameter | N::Pattern => {
                self.patterns.visit(
                    node,
                    |at| !enabled(REST_PATTERN_ACCESSIBLE_FIELD, at),
                    |m| {
                        let mut hit = SourceMatch::new(m.rule, m.range, m.message);
                        hit.help = m.help;
                        if let Some(text) = m.replacement {
                            hit.change = Change::Replace(text);
                        }
                        emit(hit);
                    },
                );
            }
            N::Literal => {
                let lit = LiteralExpr::cast(node).expect("literal node");
                let plain = enabled(NEEDLESS_RAW_STRINGS, lit.range().start);
                if let Some(m) = raw_string(lit, plain, self.allow_one_hash) {
                    let mut hit = SourceMatch::new(m.rule, lit.range(), m.message);
                    hit.change = Change::Raw(m);
                    emit(hit);
                }
                numeric_literal(lit, self.numbers, |m| {
                    let mut hit = SourceMatch::new(m.rule, lit.range(), m.message);
                    hit.change = Change::Number(m);
                    emit(hit);
                });
            }
            N::Item => item_visibility(node, |m| {
                let mut hit = SourceMatch::new(m.rule, m.range, m.message);
                if let Some((_, text)) = m.suggestion {
                    hit.change = Change::Replace(text);
                }
                emit(hit);
            }),
            N::Binary | N::Postfix | N::Block | N::Expression | N::Aggregate => {
                if let Some(m) = precedence(node) {
                    let mut hit = SourceMatch::new(m.rule, node.range(), m.message);
                    hit.change = Change::Precedence(m);
                    emit(hit);
                }
                formatting(node, |m| emit(SourceMatch::new(m.rule, m.range, m.message)));
            }
            _ => {}
        }
    }
}
