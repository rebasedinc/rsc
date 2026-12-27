//! Check template syntax once. Only a selected row has the captures and lengths needed for evaluation.

use super::super::{Contribution, origins::Combination};
use super::{Bindings, Budget, Error, Fragment, Invisible, Kind, Piece, Spec, Template, group_end, word};
use crate::collect::Features;
use rsc_syntax::{Base, Literal, stream::Spacing};
use std::collections::BTreeMap;
use std::rc::Rc;

pub(super) struct Expression {
    pub width: usize,
    op: Op,
}

enum Op {
    Dollar,
    Ignore(Rc<str>),
    Index(usize),
    Len(usize),
    Count(Rc<str>, usize),
    Concat(Vec<Part>),
}

enum Part {
    Text(Rc<str>),
    Variable(Rc<str>),
}

pub(super) fn compile(tokens: &[Piece], features: Features) -> Result<BTreeMap<usize, Expression>, Error> {
    let mut expressions = BTreeMap::new();
    let mut at = 0;
    while at < tokens.len() {
        if word(tokens, at) != "$" || !matches!(word(tokens, at + 1), "{" | "$") {
            at += 1;
            continue;
        }
        let escaped = word(tokens, at + 1) == "$";
        let name = word(tokens, at + 2);
        if !escaped && name == "concat" {
            if !features.macro_metavar_expr_concat {
                return Err(Error::Feature("macro_metavar_expr_concat"));
            }
        } else if !features.macro_metavar_expr {
            return Err(Error::Feature("macro_metavar_expr"));
        }
        let (op, width) = if escaped {
            (Op::Dollar, 2)
        } else {
            if word(tokens, at + 3) != "(" {
                return Err(Error::Definition);
            }
            let end = group_end(tokens, at + 3)?;
            if word(tokens, end + 1) != "}" {
                return Err(Error::Definition);
            }
            (parse(name, &tokens[at + 4..end])?, end + 2 - at)
        };
        expressions.insert(at, Expression { width, op });
        at += width;
    }
    Ok(expressions)
}

fn variable(tokens: &[Piece]) -> Result<Rc<str>, Error> {
    match tokens {
        [dollar, name, ..]
            if dollar.text() == "$" && matches!(name.kind, Kind::Keyword | Kind::Ident | Kind::RawIdent) =>
        {
            Ok(name.spelling.clone())
        }
        _ => Err(Error::Definition),
    }
}

fn parse(name: &str, args: &[Piece]) -> Result<Op, Error> {
    match (name, args) {
        ("index", []) => Ok(Op::Index(0)),
        ("len", []) => Ok(Op::Len(0)),
        ("index", [p]) => Ok(Op::Index(depth(p)?)),
        ("len", [p]) => Ok(Op::Len(depth(p)?)),
        ("ignore", [_, _]) => Ok(Op::Ignore(variable(args)?)),
        ("count", [_, _]) => Ok(Op::Count(variable(args)?, 0)),
        ("count", [_, _, comma, p]) if comma.text() == "," => Ok(Op::Count(variable(args)?, depth(p)?)),
        ("concat", _) => {
            let mut parts = Vec::new();
            for part in args.split(|p| p.text() == ",") {
                parts.push(match part {
                    [p] => Part::Text(Rc::from(atom(p, false)?)),
                    [_, _] => Part::Variable(variable(part)?),
                    _ => return Err(Error::Definition),
                });
            }
            if parts.len() < 2 {
                return Err(Error::Definition);
            }
            Ok(Op::Concat(parts))
        }
        _ => Err(Error::Definition),
    }
}

fn depth(p: &Piece) -> Result<usize, Error> {
    let Kind::Literal(kind) = p.kind else {
        return Err(Error::Definition);
    };
    let (digits, radix) = kind.integer_digits(p.text()).ok_or(Error::Definition)?;
    digits
        .chars()
        .filter(|&c| c != '_')
        .try_fold(0usize, |n, c| {
            n.checked_mul(radix as usize)?.checked_add(c.to_digit(radix)? as usize)
        })
        .ok_or(Error::Definition)
}

// Concatenation uses the spelling inside ordinary quotes, without decoding string escapes.
fn atom(p: &Piece, literal: bool) -> Result<&str, Error> {
    match p.kind {
        Kind::Ident | Kind::Keyword | Kind::Punct(b'_') if !literal => Ok(p.text()),
        Kind::Literal(Literal::Str) => p
            .text()
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .ok_or(Error::Definition),
        Kind::Literal(kind) if literal && kind.integer_digits(p.text()).is_some() => Ok(p.text()),
        _ => Err(Error::Definition),
    }
}

impl Bindings {
    fn count(&self, levels: &[usize], path: &[usize], depth: usize, budget: &mut Budget<'_>) -> Result<usize, Error> {
        let mut row = path.to_vec();
        // rustc measures the remaining height down the first branch. An empty sequence ends that branch.
        let mut end = path.len();
        while let Some(levels) = levels.get(..=end) {
            end += 1;
            if self.rows(levels, &row).ok_or(Error::Repetition)? == 0 {
                break;
            }
            row.push(0);
        }
        if path.len() + depth >= end {
            return Err(Error::Repetition);
        }
        row.truncate(path.len());
        self.sum(&levels[..end - depth], &mut row, budget)
    }

    // The rows of the last repetition in one row of the others.
    fn sum(&self, levels: &[usize], row: &mut Vec<usize>, budget: &mut Budget<'_>) -> Result<usize, Error> {
        budget.charge(1)?;
        let own = levels.get(..=row.len()).ok_or(Error::Repetition)?;
        let rows = self.rows(own, row).ok_or(Error::Repetition)?;
        if own.len() == levels.len() {
            return Ok(rows);
        }
        let mut count = 0;
        for i in 0..rows {
            row.push(i);
            count += self.sum(levels, row, budget)?;
            row.pop();
        }
        Ok(count)
    }
}

impl Template<'_, '_> {
    pub(super) fn expression(
        &mut self,
        expr: &Expression,
        tokens: &[Piece],
        slot: usize,
        path: &[usize],
    ) -> Result<(), Error> {
        let mut p = tokens[0].clone();
        let end = &tokens[expr.width - 1];
        if (p.unit, p.file, p.context) == (end.unit, end.file, end.context) && p.start < end.end {
            p.end = end.end;
        }
        p.spacing = Spacing::Alone;
        let variable = |name: &str| self.program.variables.get(name).ok_or(Error::Definition);
        let number = match &expr.op {
            Op::Dollar => return self.emit(&p, slot, path, None),
            Op::Ignore(name) => {
                variable(name)?;
                return Ok(());
            }
            Op::Index(d) => *path.iter().rev().nth(*d).ok_or(Error::Repetition)?,
            Op::Len(d) => *self.lengths.iter().rev().nth(*d).ok_or(Error::Repetition)?,
            Op::Count(name, d) => self.bindings.count(&variable(name)?.levels, path, *d, self.budget)?,
            Op::Concat(parts) => return self.concat(p, parts, slot, path),
        };
        p.kind = Kind::Literal(Literal::Integer(Base::Decimal));
        p.spelling = Rc::from(number.to_string());
        self.emit(&p, slot, path, None)
    }

    fn operand(&self, name: &str, path: &[usize]) -> Result<(usize, bool), Error> {
        let variable = self.program.variables.get(name).ok_or(Error::Definition)?;
        let literal = match variable.spec {
            Spec::Ident | Spec::Tree => false,
            Spec::Opaque(Fragment::Literal) => true,
            _ => return Err(Error::Definition),
        };
        let range = self.bindings.capture(variable, path)?;
        let mut input = &self.args[range.clone()];
        // Only a literal capture can look through forwarded literal delimiters.
        while let [first, inner @ .., last] = input {
            if !literal
                || first.invisible != Some((Invisible::MetaVar(Fragment::Literal), true))
                || last.invisible != Some((Invisible::MetaVar(Fragment::Literal), false))
            {
                return Err(Error::Definition);
            }
            input = inner;
        }
        if input.len() != 1 {
            return Err(Error::Definition);
        }
        Ok((range.start + range.len() / 2, literal))
    }

    fn concat(&mut self, mut p: Piece, parts: &[Part], slot: usize, path: &[usize]) -> Result<(), Error> {
        let mut text = String::new();
        let first = self.combinations.len();
        for part in parts {
            let value = match part {
                Part::Text(s) => s.as_ref(),
                Part::Variable(name) => {
                    let (input, literal) = self.operand(name, path)?;
                    let token = &self.args[input];
                    self.combinations.push(Combination {
                        input,
                        previous: token.combined(self.call.unit),
                        result: None,
                    });
                    atom(token, literal)?
                }
            };
            self.budget.charge(value.len() + 1)?;
            if value.len() > self.budget.bytes.saturating_sub(text.len()) {
                return Err(Error::Limit);
            }
            text.push_str(value);
        }
        p.name(text)?;
        self.emit(&p, slot, path, None)?;
        let step = self
            .output
            .last_mut()
            .and_then(|p| p.step.as_mut())
            .ok_or(Error::Definition)?;
        Rc::make_mut(step).contribution = Contribution::Combined;
        for edge in &mut self.combinations[first..] {
            edge.result = Some(step.clone());
        }
        Ok(())
    }
}
