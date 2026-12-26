//! The compiler operation `format_args!`. The syntax crate checks the operands and the format string.
//! The output is an internal form of the compiler, so each operand stays an expression.

use super::assertion::{Part, punct, write};
use super::{Budget, Caller, Contribution::Definition, Error, Expanded, Piece, matcher, origins};
use crate::Input;
use rsc_syntax::stream::Spacing::{Alone, JointHidden};
use rsc_syntax::{Kind, ast::pos};

impl Expanded<'_> {
    /// Write `k#format_args(ARGS, name = name)`. The last arguments are the names that the format string captures.
    pub(super) fn format(
        &self,
        newline: bool,
        args: &[Piece],
        head: &Piece,
        call: &Caller,
        input: &Input<'_>,
        budget: &mut Budget,
    ) -> Result<matcher::Match, Error> {
        // The checks read each character of the format string.
        budget.charge(args.iter().map(|p| p.text().len()).sum())?;
        let parts = origins::buffer(args, input.edition)?
            .format_args()
            .map_err(|e| Error::Syntax(e.reason))?;
        let literal = args.get(parts.template).ok_or(Error::Definition)?;
        // The value has the hygiene of the literal and the place of its name there.
        let start = self.verbatim(literal).then_some(literal.start as usize);
        let mut values = Vec::with_capacity(parts.captures.len());
        for (name, bytes) in parts.captures {
            let mut value = literal.clone();
            value.name(name)?;
            if let Some(start) = start {
                (value.start, value.end) = (pos(start + bytes.start), pos(start + bytes.end));
            }
            values.push(value);
        }
        let operation = if newline { "k#format_args_nl" } else { "k#format_args" };
        let mut template = vec![
            Part::Word(Kind::ForcedKeyword, operation, JointHidden, Definition),
            punct("(", JointHidden),
            Part::Capture(args, "arg", false),
        ];
        // The input can end in a comma.
        let mut separated = args.last().is_some_and(|p| p.text() == ",");
        for value in &values {
            if !std::mem::take(&mut separated) {
                template.push(punct(",", Alone));
            }
            template.extend([
                Part::Word(value.kind, value.text(), Alone, Definition),
                punct("=", Alone),
                Part::Capture(std::slice::from_ref(value), "arg", false),
            ]);
        }
        template.push(punct(")", Alone));
        write(template, head, call, budget)
    }

    // A documentation comment becomes a literal with other bytes. The request holds only the sources of this unit.
    fn verbatim(&self, token: &Piece) -> bool {
        let span = token.span();
        let source = self.path(span.file).and_then(|path| self.source(path));
        span.unit != self.slot() || source.and_then(|s| s.get(span.range.clone())) == Some(token.text().as_bytes())
    }
}
