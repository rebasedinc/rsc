//! What the records of other crates hold.

use super::{Address, Error, RuleSource, Span, origins};
use crate::collect::{Features, Macro, Transparency};
use rsc_syntax::{Edition, Kind};
use std::{borrow::Cow, rc::Rc};

/// The records of other crates. A path starts with the name of its crate, such as `log::info`.
pub trait Outside {
    /// The `macro_rules!` at a path.
    fn macro_at(&self, path: &str) -> Option<Foreign<'_>>;

    /// Whether a path names a macro and nothing else. Its name can stand beside an item of that name.
    fn only_macro(&self, path: &str) -> bool;
}

/// No records.
impl Outside for () {
    fn macro_at(&self, _: &str) -> Option<Foreign<'_>> {
        None
    }

    fn only_macro(&self, _: &str) -> bool {
        false
    }
}

/// A `macro_rules!` of another crate.
#[derive(Clone, Debug)]
pub struct Foreign<'a> {
    /// The number of its definition. Each path to the macro gives this number.
    pub definition: usize,
    /// The group with its rules.
    pub rules: Cow<'a, str>,
    /// The edition of its crate.
    pub edition: Edition,
    /// The name of its crate in its output, where the rules have `$crate`. It starts with `$`, so no source has it.
    pub root: Rc<str>,
}

/// The unit of each macro of another crate. Only a project has more units than its own one, and it has no such macro.
pub(super) const UNIT: usize = u16::MAX as usize;

impl Foreign<'_> {
    pub(super) fn address(&self) -> Address {
        Address {
            unit: UNIT,
            def: self.definition,
        }
    }

    /// The tokens of its rules, where `$crate` is one name.
    pub(super) fn source(&self) -> Result<(Span, RuleSource), Error> {
        let text = &*self.rules;
        let lexed = rsc_syntax::lex(text.as_bytes(), self.edition).map(|token| (token.kind, token.range));
        let mut tokens = origins::pieces(UNIT, self.definition, self.edition, lexed, |range| text.get(range))?;
        let mut last = "";
        let roots: Vec<bool> = tokens
            .iter()
            .map(|token| std::mem::replace(&mut last, token.text()) == "$" && token.text() == "crate")
            .collect();
        for (token, _) in tokens.iter_mut().zip(&roots).filter(|(_, root)| **root) {
            (token.kind, token.spelling) = (Kind::Ident, self.root.clone());
        }
        let mut next = roots.into_iter().skip(1).chain([false]);
        tokens.retain(|_| next.next() != Some(true));
        let span = Span {
            unit: UNIT,
            file: self.definition,
            range: 0..text.len(),
            context: 0,
            edition: self.edition,
        };
        let kind = Macro {
            legacy: true,
            features: Features::default(),
            transparency: Transparency::SemiOpaque,
            edition_panic: false,
        };
        Ok((span, RuleSource { kind, tokens }))
    }
}
