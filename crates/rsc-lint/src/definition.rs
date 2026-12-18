//! Read versioned rule definitions from captured bytes.

use std::{
    collections::{BTreeMap, btree_map::Entry},
    ops::Range,
};

use crate::{Form, Level, MISPLACED_EXPECTATION, Origin, Pattern, Predicate, Rule, Rules, UNFULFILLED_EXPECTATION};

pub(super) const NATIVE_DEFAULT: Level = Level::Warn;

/// The maximum total definition size for one selection.
const MAX_BYTES: usize = 1024 * 1024;
/// The maximum number of definitions and files for one selection.
const MAX_RULES: usize = 1024;

// The workspace budget excludes all built-ins, including disabled ones.
const BUILTINS: &[(&str, &str)] = &[
    (
        UNFULFILLED_EXPECTATION,
        "The expected rule produced no finding in this scope.",
    ),
    (
        MISPLACED_EXPECTATION,
        "This expectation cannot suppress a native lint. Use cfg_attr(any(), expect(...)) with a reason.",
    ),
];

/// The caller's name and captured bytes for a workspace rule file.
#[derive(Clone, Copy, Debug)]
pub struct RuleFile<'a> {
    /// The path or request label to use in diagnostics.
    pub name: &'a str,
    /// UTF-8 rule definitions, one per line.
    pub bytes: &'a [u8],
}

/// A reason that the definition reader rejected a selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DefinitionProblem<'a> {
    /// The selection exceeds the rule-file count, rule count, or byte limit.
    Limit,
    /// The definition contains invalid UTF-8.
    Encoding,
    /// The reader does not implement this version.
    Version,
    /// The rule name does not use the required namespace or identifier syntax.
    Name,
    /// The supplied definitions already contain the same identity.
    Duplicate(Origin<'a>),
    /// The rule requests an unavailable input. The inputs are `attribute`, `macro`, `method` and `call`.
    Input,
    /// The attribute name, the method name or the path is invalid.
    Attribute,
    /// The predicate is invalid or unavailable.
    Predicate,
    /// The rule needs a finding message after the arrow.
    Message,
}

/// A definition error with a physical range in the failing input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DefinitionError<'a> {
    /// The definition file or request label.
    pub file: &'a str,
    /// The rule identity, when the line supplies one.
    pub rule: Option<&'a str>,
    /// The invalid bytes, or an empty range for a missing token.
    pub range: Range<usize>,
    /// The reason for refusal.
    pub problem: DefinitionProblem<'a>,
}

struct Line<'a> {
    rest: &'a str,
    end: usize,
}

impl<'a> Line<'a> {
    fn word(&mut self) -> (&'a str, Range<usize>) {
        self.rest = self.rest.trim_start_matches([' ', '\t']);
        let start = self.end - self.rest.len();
        let (word, rest) = self
            .rest
            .split_at(self.rest.find([' ', '\t']).unwrap_or(self.rest.len()));
        self.rest = rest;
        (word, start..start + word.len())
    }
}

/// An ASCII Rust identifier, such as a segment of `std::process::exit` or `Instant`.
fn segment(word: &str) -> bool {
    let mut bytes = word.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

pub(super) fn identifier(word: &str) -> bool {
    let mut bytes = word.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

impl<'a> Rules<'a> {
    /// Compile the selected definitions. Call `level` with the rule name and its default level.
    ///
    /// # Errors
    /// Returns the first invalid definition in file and line order. No partial registry is returned.
    pub fn compile(
        files: &[RuleFile<'a>],
        mut level: impl FnMut(&str, Level) -> Level,
    ) -> Result<Self, DefinitionError<'a>> {
        let mut registry = Self {
            rules: Vec::with_capacity(BUILTINS.len()),
            by_name: BTreeMap::new(),
            by_attribute: BTreeMap::new(),
            by_payload: BTreeMap::new(),
            patterns: Vec::new(),
            by_syntax: BTreeMap::new(),
        };
        for &(name, message) in BUILTINS {
            let key = name.split_once("::").expect("qualified built-in name");
            let index = registry.rules.len();
            assert!(registry.by_name.insert(key, index).is_none());
            let selected = level(name, NATIVE_DEFAULT);
            if name == MISPLACED_EXPECTATION && selected != Level::Allow {
                registry.index(
                    b"expect",
                    Pattern {
                        rule: index,
                        predicate: Predicate::NativeTarget,
                        including_cfg_attr: true,
                    },
                );
            }
            registry.rules.push(Rule {
                name,
                level: selected,
                message,
                origin: Origin::BuiltIn,
            });
        }
        assert_eq!(registry.rules[crate::EXPECTATION_INDEX].name, UNFULFILLED_EXPECTATION);
        let mut total = 0usize;
        for (index, &file) in files.iter().enumerate() {
            if index >= MAX_RULES || file.bytes.len() > MAX_BYTES - total {
                return Err(DefinitionError {
                    file: file.name,
                    rule: None,
                    range: 0..0,
                    problem: DefinitionProblem::Limit,
                });
            }
            total += file.bytes.len();
            registry.read(file, &mut level)?;
        }
        Ok(registry)
    }

    fn read(
        &mut self,
        file: RuleFile<'a>,
        level: &mut impl FnMut(&str, Level) -> Level,
    ) -> Result<(), DefinitionError<'a>> {
        let mut offset = 0;
        for bytes in file.bytes.split_inclusive(|&b| b == b'\n') {
            let line = str::from_utf8(bytes).map_err(|err| {
                let start = offset + err.valid_up_to();
                let end = err.error_len().map_or(offset + bytes.len(), |n| start + n);
                let name = bytes
                    .split(|&b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
                    .filter(|word| !word.is_empty())
                    .nth(1)
                    .and_then(|word| str::from_utf8(word).ok());
                DefinitionError {
                    file: file.name,
                    rule: name,
                    range: start..end,
                    problem: DefinitionProblem::Encoding,
                }
            })?;
            let content = line
                .strip_suffix("\r\n")
                .or_else(|| line.strip_suffix('\n'))
                .unwrap_or(line);
            let mut words = Line {
                rest: content,
                end: offset + content.len(),
            };
            offset += line.len();
            let (version, version_range) = words.word();
            if version.is_empty() {
                continue;
            }
            let (name, name_range) = words.word();
            let error = |problem, range| DefinitionError {
                file: file.name,
                rule: (!name.is_empty()).then_some(name),
                range,
                problem,
            };
            if version != "v1" {
                return Err(error(DefinitionProblem::Version, version_range));
            }
            let Some((prefix, local)) = name
                .split_once("::")
                .filter(|(prefix, local)| *prefix == "workspace" && identifier(local))
            else {
                return Err(error(DefinitionProblem::Name, name_range));
            };
            let index = self.rules.len();
            if index - BUILTINS.len() >= MAX_RULES {
                return Err(error(DefinitionProblem::Limit, name_range));
            }
            let (input, input_range) = words.word();
            let form = Form::read(input);
            if form.is_none() && input != "attribute" {
                return Err(error(DefinitionProblem::Input, input_range));
            }
            // An attribute takes its name and options. A method takes its name, a macro or a call its path.
            let (subject, subject_range) = words.word();
            let valid = match form {
                None => identifier(subject),
                Some(Form::Method) => segment(subject),
                Some(Form::Macro | Form::Call | Form::Path) => subject.split("::").all(segment),
            };
            if !valid {
                return Err(error(DefinitionProblem::Attribute, subject_range));
            }
            let (option, span) = words.word();
            let including_cfg_attr = form.is_none() && option == "including(cfg_attr)";
            let (predicate, span) = if including_cfg_attr {
                words.word()
            } else {
                (option, span)
            };
            let without_reason = form.is_none() && predicate == "without(reason)";
            let (arrow, span) = if without_reason {
                words.word()
            } else {
                (predicate, span)
            };
            if arrow != "=>" {
                return Err(error(DefinitionProblem::Predicate, span));
            }
            let text = words.rest.trim_start_matches([' ', '\t']);
            let message = text.trim_end_matches([' ', '\t']);
            if message.is_empty() {
                return Err(error(DefinitionProblem::Message, words.end..words.end));
            }
            if let Some((offset, ch)) = message.char_indices().find(|(_, ch)| ch.is_control()) {
                let start = words.end - text.len() + offset;
                return Err(error(DefinitionProblem::Message, start..start + ch.len_utf8()));
            }
            match self.by_name.entry((prefix, local)) {
                Entry::Occupied(prior) => {
                    let prior = self.rules[*prior.get()].origin.clone();
                    return Err(error(DefinitionProblem::Duplicate(prior), name_range));
                }
                Entry::Vacant(slot) => {
                    slot.insert(index);
                }
            }
            let level = level(name, NATIVE_DEFAULT);
            if level != Level::Allow {
                let predicate = if without_reason {
                    Predicate::WithoutReason
                } else {
                    Predicate::Any
                };
                match form {
                    None => self.index(
                        subject.as_bytes(),
                        Pattern {
                            rule: index,
                            predicate,
                            including_cfg_attr,
                        },
                    ),
                    Some(form) => {
                        let last = subject.rsplit("::").next().unwrap_or(subject);
                        self.by_syntax
                            .entry((form, last.as_bytes()))
                            .or_default()
                            .push((index, subject));
                    }
                }
            }
            self.rules.push(Rule {
                name,
                message,
                level,
                origin: Origin::Workspace {
                    file: file.name,
                    range: name_range,
                },
            });
        }
        Ok(())
    }

    fn index(&mut self, name: &'a [u8], pattern: Pattern) {
        self.add(name, pattern, false);
        if pattern.including_cfg_attr {
            self.add(name, pattern, true);
        }
    }

    fn add(&mut self, name: &'a [u8], pattern: Pattern, conditional: bool) {
        let index = if conditional {
            &mut self.by_payload
        } else {
            &mut self.by_attribute
        };
        let slot = *index.entry(name).or_insert_with(|| {
            self.patterns.push(crate::Patterns::default());
            self.patterns.len() - 1
        });
        let group = &mut self.patterns[slot];
        group.workspace += usize::from(pattern.rule >= BUILTINS.len());
        group.all.push(pattern);
        if pattern.predicate != Predicate::WithoutReason {
            group.with_reason.push(pattern);
        }
    }
}
