//! The compiler operations `assert!`, `panic!` and `unreachable!`. The syntax crate owns the condition grammar and its text.
//! This owner selects the panic path of the pin. Each input token stays a capture.

use super::observations::quoted;
use super::{Budget, Contribution, Error, Expanded, Piece, matcher, origins};
use crate::Input;
use rsc_syntax::stream::{Fragment, Invisible, Spacing};
use rsc_syntax::{Edition, Kind, Literal};
use std::sync::Arc;

pub(super) enum Part<'a> {
    Word(Kind, &'a str, Spacing, Contribution),
    Capture(&'a [Piece], &'static str, bool),
}

pub(super) fn punct<'a>(c: &'static str, spacing: Spacing) -> Part<'a> {
    Part::Word(Kind::Punct(c.as_bytes()[0]), c, spacing, Contribution::Definition)
}

// `crate::a::b`. The root names the unit of the built-in declaration.
fn path<'a>(declared: usize, names: [&'static str; 2]) -> impl Iterator<Item = Part<'a>> {
    let root = Contribution::CrateRoot(declared);
    let segment = |name| {
        [
            punct(":", Spacing::Joint),
            punct(":", Spacing::JointHidden),
            Part::Word(Kind::Ident, name, Spacing::JointHidden, Contribution::Definition),
        ]
    };
    std::iter::once(Part::Word(Kind::Keyword, "crate", Spacing::JointHidden, root))
        .chain(names.into_iter().flat_map(segment))
}

// Slots follow the template. All tokens of one capture share its slot.
pub(super) fn write(
    template: Vec<Part<'_>>,
    head: &Piece,
    call: (usize, usize),
    budget: &mut Budget,
) -> Result<matcher::Match, Error> {
    let mut output = Vec::new();
    for (slot, part) in template.into_iter().enumerate() {
        let (tokens, name, group) = match part {
            Part::Capture(tokens, name, group) => (tokens, name, group),
            Part::Word(kind, text, spacing, contribution) => {
                let mut piece = Piece {
                    kind,
                    spelling: Arc::from(text),
                    spacing,
                    ..head.clone()
                };
                piece.derive(call, slot, &[], None);
                Arc::make_mut(piece.step.as_mut().ok_or(Error::Definition)?).contribution = contribution;
                budget.emit(&piece)?;
                output.push(piece);
                continue;
            }
        };
        // The negation applies to the whole condition.
        let marker = |open| group.then(|| Piece::marker(head, Invisible::MetaVar(Fragment::Expr), open));
        for mut piece in marker(true)
            .into_iter()
            .chain(tokens.iter().cloned())
            .chain(marker(false))
        {
            piece.derive(call, slot, &[], Some(name));
            budget.emit(&piece)?;
            output.push(piece);
        }
    }
    Ok(matcher::Match {
        observation: None,
        arm: 0,
        captures: Vec::new(),
        combinations: Vec::new(),
        output,
    })
}

/// Write `$crate::panic::NAME!(..)` for `panic!` or `unreachable!`. `declared` is the unit of the declaration.
pub(super) fn panic(
    name: &'static str,
    args: &[Piece],
    head: &Piece,
    call: (usize, usize),
    declared: usize,
    budget: &mut Budget,
) -> Result<matcher::Match, Error> {
    use Spacing::{Alone, JointHidden};
    budget.charge(args.len())?;
    let mut template: Vec<_> = path(declared, ["panic", name]).collect();
    template.extend([
        punct("!", JointHidden),
        punct("(", JointHidden),
        Part::Capture(args, "arg", false),
        punct(")", Alone),
    ]);
    write(template, head, call, budget)
}

impl Expanded<'_> {
    // The first enclosing expansion whose definition lacks `allow_internal_unstable(edition_panic)`
    // selects the panic macro. The root context has the edition of the unit.
    fn panic_2021(&self, head: &Piece, unit: Edition) -> bool {
        let call = |context: usize| self.call(context.checked_sub(1)?);
        // Each step moves to an earlier call.
        let context = head.context as usize;
        std::iter::successors(call(context), |c| call(c.site.context))
            .take(context)
            .find_map(|c| c.edition)
            .unwrap_or(unit)
            >= Edition::E2021
    }

    /// The macro of `core::panic` that `panic!` or `unreachable!` calls. The edition at the call selects it.
    pub(super) fn panic_name(&self, unreachable: bool, head: &Piece, unit: Edition) -> &'static str {
        match (unreachable, self.panic_2021(head, unit)) {
            (false, false) => "panic_2015",
            (false, true) => "panic_2021",
            (true, false) => "unreachable_2015",
            (true, true) => "unreachable_2021",
        }
    }

    /// Write `if !$cond { .. }` with the panic call of the pin. `declared` is the unit of the declaration.
    pub(super) fn assert(
        &self,
        args: &[Piece],
        head: &Piece,
        call: (usize, usize),
        declared: usize,
        input: &Input<'_>,
        budget: &mut Budget,
    ) -> Result<matcher::Match, Error> {
        use Contribution::Definition;
        use Spacing::{Alone, JointHidden};
        budget.charge(args.len())?;
        let parts = origins::buffer(args, input.edition)?
            .assertion()
            .map_err(|e| Error::Syntax(e.reason))?;
        let condition = args.get(..parts.condition).ok_or(Error::Definition)?;
        let message = args.get(parts.condition + 1..).unwrap_or_default();
        // The compiler prints `$crate` of another crate with the name of that crate. The plan has no such name.
        let foreign = |p: &Piece| p.crate_root().is_some_and(|unit| unit != self.slot());
        let text = match parts.spelling {
            Some(text) if !condition.iter().any(foreign) => quoted(&format!("assertion failed: {text}"))?,
            _ if message.is_empty() => return Err(Error::Unsupported("assert".into())),
            _ => String::new(),
        };
        let mut template = vec![
            Part::Word(Kind::Keyword, "if", Alone, Definition),
            punct("!", Alone),
            Part::Capture(condition, "cond", true),
            punct("{", Alone),
        ];
        if message.is_empty() {
            template.extend(path(declared, ["panicking", "panic"]));
        } else if self.panic_2021(head, input.edition) {
            template.extend(path(declared, ["panic", "panic_2021"]));
        } else {
            // An earlier edition calls the `panic!` in scope at the invocation.
            template.push(Part::Word(Kind::Ident, "panic", JointHidden, Definition));
        }
        if message.is_empty() {
            let string = Kind::Literal(Literal::Str);
            template.extend([
                punct("(", JointHidden),
                Part::Word(string, &text, JointHidden, Contribution::Message),
            ]);
        } else {
            template.extend([
                punct("!", JointHidden),
                punct("(", JointHidden),
                Part::Capture(message, "arg", false),
            ]);
        }
        template.extend([punct(")", Alone), punct("}", Alone)]);
        write(template, head, call, budget)
    }
}
