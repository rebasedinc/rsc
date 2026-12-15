//! Compare declared type names and destructuring patterns on the original syntax tree.

use std::{borrow::Cow, ops::Range};

use rsc_syntax::{Element, Kind, NodeKind as N, SyntaxNode};

use crate::attribute::trivia;

/// An active policy for accessible fields precludes replacing named wildcard fields with a rest.
pub const REST_PATTERN_ACCESSIBLE_FIELD: &str = "clippy::rest_pattern_accessible_field";

/// One candidate. A replacement covers the entire primary range. An empty replacement deletes that range.
#[derive(Debug)]
pub struct PatternMatch<'a> {
    /// Qualified Clippy name.
    pub rule: &'static str,
    /// Original byte range.
    pub range: Range<usize>,
    /// Primary diagnostic text.
    pub message: Cow<'static, str>,
    /// Manual advice on the last affected field or the whole pattern.
    pub help: Option<String>,
    /// Absent when the edit would lose a comment or needs borrowing facts.
    pub replacement: Option<&'a str>,
}

/// Use one instance per source walk. An enclosing parameter can affect the lifetime of a binding.
#[derive(Debug, Default)]
pub struct PatternChecks {
    parameter_end: usize,
}

impl PatternChecks {
    /// Visit every active authored node in preorder, including parameters. Exclude external expansions.
    /// Ask for the effective level of [`REST_PATTERN_ACCESSIBLE_FIELD`] at the struct only when needed.
    pub fn visit<'a>(
        &mut self,
        node: SyntaxNode<'a>,
        rest_allowed: impl FnOnce(usize) -> bool,
        mut emit: impl FnMut(PatternMatch<'a>),
    ) {
        match node.kind() {
            N::Parameter => self.parameter_end = self.parameter_end.max(node.range().end),
            N::TypeParameter => {
                if let Some(name) = primitive(node.text()) {
                    emit(PatternMatch {
                        rule: "clippy::builtin_type_shadow",
                        range: node.range(),
                        message: format!("this generic shadows the built-in type `{name}`").into(),
                        help: None,
                        replacement: None,
                    });
                }
            }
            N::Pattern => {
                let parameter = node.range().start < self.parameter_end;
                match node.text() {
                    [b'[', .., b']'] => {
                        let mut items = node.child_nodes();
                        if let Some(only) = items.next()
                            && items.next().is_none()
                            && binding(only, b"..").is_some()
                        {
                            emit(PatternMatch {
                                rule: "clippy::redundant_at_rest_pattern",
                                range: node.range(),
                                message: "using a rest pattern to bind an entire slice to a local".into(),
                                help: Some("a direct binding can move a mutable reference".to_owned()),
                                replacement: None,
                            });
                        }
                    }
                    [.., b'_'] => {
                        if let Some((name, binding)) = binding(node, b"_") {
                            let message = if parameter {
                                "removing `@ _` from a parameter requires a borrow check".into()
                            } else {
                                format!("the `{name} @ _` pattern can be written as just `{name}`").into()
                            };
                            let replacement = editable(node.text(), parameter).then_some(binding);
                            emit(PatternMatch {
                                rule: "clippy::redundant_pattern",
                                range: node.range(),
                                message,
                                help: replacement.map(|_| "try".to_owned()),
                                replacement,
                            });
                        }
                    }
                    [.., b')'] => wildcard_runs(node, N::Pattern, parameter, &mut emit),
                    [.., b'}'] => fields(node, parameter, rest_allowed, &mut emit),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

fn primitive(bytes: &[u8]) -> Option<&str> {
    let name = str::from_utf8(bytes.strip_prefix(b"r#").unwrap_or(bytes)).ok()?;
    match name {
        "bool" | "char" | "str" | "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32" | "u64"
        | "u128" | "usize" | "f16" | "f32" | "f64" | "f128" => Some(name),
        _ => None,
    }
}

// Neither a binding nor a wildcard run admits division. A slash in the edited bytes starts a comment.
fn editable(bytes: &[u8], parameter: bool) -> bool {
    !parameter && !bytes.contains(&b'/')
}

fn binding<'a>(node: SyntaxNode<'a>, target: &[u8]) -> Option<(&'a str, &'a str)> {
    let sub = node.child_nodes().find(|n| n.kind() == N::Pattern)?;
    if sub.text() != target {
        return None;
    }
    // The direct pattern must be the right side of `@`. A reference can contain the same subpattern.
    let mut words = node.tokens().filter(|(kind, _)| !trivia(*kind));
    let (_, name) = words.find(|(kind, _)| *kind != Kind::Keyword)?;
    if !matches!(words.next()?, (Kind::Punct(b'@'), _)) {
        return None;
    }
    let source = node.source();
    let keep = str::from_utf8(&source[node.range().start..name.end]).ok()?;
    Some((str::from_utf8(&source[name]).ok()?, keep))
}

fn wildcard(source: &[u8], range: Range<usize>, single: bool, parameter: bool) -> PatternMatch<'static> {
    let message = if single {
        "this pattern is unneeded as the `..` pattern can match that element"
    } else {
        "these patterns are unneeded as the `..` pattern can match those elements"
    };
    let replacement = editable(&source[range.clone()], parameter).then_some("");
    PatternMatch {
        rule: "clippy::unneeded_wildcard_pattern",
        message: message.into(),
        replacement,
        range,
        help: replacement.map(|_| if single { "remove it" } else { "remove them" }.to_owned()),
    }
}

// Tuple rests can have a run on each side. A struct rest can only follow its fields.
fn wildcard_runs<'a>(node: SyntaxNode<'a>, kind: N, parameter: bool, emit: &mut impl FnMut(PatternMatch<'a>)) {
    let mut items = node.child_nodes().filter(|n| n.kind() == kind);
    let mut first = None;
    let mut count = 0usize;
    for item in items.by_ref() {
        match item.text() {
            _ if is_wild(item) => {
                first.get_or_insert_with(|| item.range().start);
                count += 1;
            }
            b".." => {
                let rest = item.range();
                if let Some(start) = first {
                    emit(wildcard(node.source(), start..rest.start, count == 1, parameter));
                }
                let mut right = items.take_while(|n| n.text() == b"_");
                if let Some(next) = right.next() {
                    let last = right.last();
                    emit(wildcard(
                        node.source(),
                        rest.end..last.unwrap_or(next).range().end,
                        last.is_none(),
                        parameter,
                    ));
                }
                return;
            }
            _ => {
                first = None;
                count = 0;
            }
        }
    }
}

fn is_wild(field: SyntaxNode<'_>) -> bool {
    if field.kind() == N::PatternField {
        field.child_nodes().any(|n| n.kind() == N::Pattern && n.text() == b"_")
    } else {
        field.text() == b"_"
    }
}

fn fields<'a>(
    node: SyntaxNode<'a>,
    parameter: bool,
    rest_allowed: impl FnOnce(usize) -> bool,
    emit: &mut impl FnMut(PatternMatch<'a>),
) {
    let Some(path) = node.child_nodes().next().filter(|n| n.kind() == N::Path) else {
        return;
    };
    let fields = || node.child_nodes().filter(|n| n.kind() == N::PatternField);
    let mut wilds = fields().filter(|n| is_wild(*n)).peekable();
    if wilds.peek().is_none() {
        return;
    }
    let Some(name) = path
        .children()
        .filter_map(|child| match child {
            Element::Token(Kind::Ident | Kind::RawIdent | Kind::Keyword, r) => str::from_utf8(&node.source()[r]).ok(),
            _ => None,
        })
        .last()
    else {
        return;
    };
    let mut retained = String::new();
    let mut rest = false;
    for field in fields() {
        if field.text() == b".." {
            rest = true;
        } else if !is_wild(field) {
            let Ok(text) = str::from_utf8(field.text()) else { return };
            retained.push_str(text);
            retained.push_str(", ");
        }
    }
    let rule = "clippy::unneeded_field_pattern";
    if retained.is_empty() {
        emit(PatternMatch {
            rule,
            range: node.range(),
            message: "all the struct fields are matched to a wildcard pattern, consider using `..`".into(),
            help: Some(format!("try with `{name} {{ .. }}` instead")),
            replacement: None,
        });
    } else {
        while let Some(field) = wilds.next() {
            emit(PatternMatch {
                rule,
                range: field.range(),
                message: "you matched a field with a wildcard pattern, consider using `..` instead".into(),
                help: wilds
                    .peek()
                    .is_none()
                    .then(|| format!("try with `{name} {{ {retained}.. }}`")),
                replacement: None,
            });
        }
    }
    if rest && rest_allowed(node.range().start) {
        wildcard_runs(node, N::PatternField, parameter, emit);
    }
}
