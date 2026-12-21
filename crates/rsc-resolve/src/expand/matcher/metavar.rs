//! Check template syntax once. Only a selected row has the captures and lengths needed for evaluation.

use super::super::{Contribution, origins::Combination};
use super::{Bindings, Budget, Error, Fragment, Invisible, Kind, Piece, Spec, Template, group_end, word};
use crate::collect::Features;
use rsc_syntax::{Base, Literal, lex, stream::Spacing};
use std::collections::BTreeMap;
use std::sync::Arc;

pub(super) struct Expression {
    pub width: usize,
    op: Op,
}

enum Op {
    Dollar,
    Ignore(Arc<str>),
    Index(usize),
    Len(usize),
    Count(Arc<str>, usize),
    Concat(Vec<Part>),
}

enum Part {
    Text(Arc<str>),
    Variable(Arc<str>),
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

fn variable(tokens: &[Piece]) -> Result<Arc<str>, Error> {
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
                    [p] => Part::Text(Arc::from(atom(p, false)?)),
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

impl Bindings<'_> {
    fn count(&self, levels: &[usize], path: &[usize], depth: usize, budget: &mut Budget<'_>) -> Result<usize, Error> {
        let mut row = path.to_vec();
        // rustc measures the remaining height down the first branch. An empty sequence ends that branch.
        let mut height = 0;
        for &level in levels.get(path.len()..).ok_or(Error::Repetition)? {
            height += 1;
            if self.rows(level, &row) == 0 {
                break;
            }
            row.push(0);
        }
        if depth >= height {
            return Err(Error::Repetition);
        }
        row.truncate(path.len());
        self.sum(&levels[path.len()..path.len() + height - depth], &mut row, budget)
    }

    fn sum(&self, levels: &[usize], row: &mut Vec<usize>, budget: &mut Budget<'_>) -> Result<usize, Error> {
        budget.charge(1)?;
        let (&level, rest) = levels.split_first().ok_or(Error::Repetition)?;
        let rows = self.rows(level, row);
        if rest.is_empty() {
            return Ok(rows);
        }
        let mut count = 0;
        for i in 0..rows {
            row.push(i);
            count += self.sum(rest, row, budget)?;
            row.pop();
        }
        Ok(count)
    }
}

impl Template<'_, '_, '_> {
    pub(super) fn expression(
        &mut self,
        expr: &Expression,
        tokens: &[Piece],
        slot: usize,
        path: &[usize],
    ) -> Result<(), Error> {
        let mut p = tokens[0].clone();
        let end = &tokens[expr.width - 1].span;
        if (p.span.unit, p.span.file, p.span.context) == (end.unit, end.file, end.context)
            && p.span.range.start < end.range.end
        {
            p.span.range.end = end.range.end;
        }
        p.spacing = Spacing::Alone;
        let variable = |name: &str| self.program.variables.get(name).ok_or(Error::Definition);
        let number = match &expr.op {
            Op::Dollar => return self.emit(p, slot, path, None),
            Op::Ignore(name) => {
                variable(name)?;
                return Ok(());
            }
            Op::Index(d) => *path.iter().rev().nth(*d).ok_or(Error::Repetition)?,
            Op::Len(d) => *self.lengths.iter().rev().nth(*d).ok_or(Error::Repetition)?,
            Op::Count(name, d) => self.bindings.count(&variable(name)?.1, path, *d, self.budget)?,
            Op::Concat(parts) => return self.concat(p, parts, slot, path),
        };
        p.kind = Kind::Literal(Literal::Integer(Base::Decimal));
        p.spelling = Arc::from(number.to_string());
        self.emit(p, slot, path, None)
    }

    fn operand(&self, name: &str, path: &[usize]) -> Result<(usize, bool), Error> {
        let (spec, levels) = self.program.variables.get(name).ok_or(Error::Definition)?;
        let literal = match spec {
            Spec::Ident | Spec::Tree => false,
            Spec::Opaque(Fragment::Literal) => true,
            _ => return Err(Error::Definition),
        };
        let range = self.bindings.capture(name, levels.len(), path)?;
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
                        previous: token.combined(self.call.0),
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
        let token = lex(text.as_bytes(), p.span.edition).next().ok_or(Error::Definition)?;
        if token.range.end != text.len() || token.error.is_some() {
            return Err(Error::Definition);
        }
        p.kind = match token.kind {
            Kind::Keyword if !matches!(text.as_str(), "crate" | "self" | "Self" | "super") => {
                text.insert_str(0, "r#");
                Kind::RawIdent
            }
            Kind::Ident | Kind::Keyword | Kind::Punct(b'_') => token.kind,
            _ => return Err(Error::Definition),
        };
        p.spelling = Arc::from(text);
        self.emit(p, slot, path, None)?;
        let step = self
            .output
            .last_mut()
            .and_then(|p| p.step.as_mut())
            .ok_or(Error::Definition)?;
        Arc::make_mut(step).contribution = Contribution::Combined;
        for edge in &mut self.combinations[first..] {
            edge.result = Some(step.clone());
        }
        Ok(())
    }
}
