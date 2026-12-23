//! The values of constant expressions, as the pinned `ConstEvalCtxt` of Clippy reads them: literals, the operators on
//! them, the limits of the integer types and the constants of the crate, also in blocks without statements.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum Value {
    Integer(i128),
    /// An integer above `i128::MAX`, on which no operator works here.
    Large(u128),
    Truth(bool),
}

use Value::{Integer, Large, Truth};

impl Value {
    fn unsigned(number: u128) -> Self {
        i128::try_from(number).map_or(Large(number), Integer)
    }
}

/// A constant item of the crate that holds an expression: the index of its file, its start and its stated type.
type Item = (usize, usize, Ty);

impl<'a> Typed<'_, 'a> {
    /// The value of a constant expression of integers. Another expression has none.
    #[must_use]
    pub fn integer(&self, expr: SyntaxNode<'_>) -> Option<i128> {
        match self.evaluate(self.own(expr)?, None, DEPTH)? {
            Integer(number) => Some(number),
            _ => None,
        }
    }

    /// The value of a constant expression of integers that is not negative.
    #[must_use]
    pub fn value(&self, expr: SyntaxNode<'_>) -> Option<u128> {
        match self.evaluate(self.own(expr)?, None, DEPTH)? {
            Integer(number) => u128::try_from(number).ok(),
            Large(number) => Some(number),
            Truth(_) => None,
        }
    }

    /// The value of a constant expression of type `bool`.
    #[must_use]
    pub fn truth(&self, expr: SyntaxNode<'_>) -> Option<bool> {
        match self.evaluate(self.own(expr)?, None, DEPTH)? {
            Truth(value) => Some(value),
            _ => None,
        }
    }

    /// The least and the greatest value of an integer type. The target gives the size of `isize` and `usize`.
    #[must_use]
    pub fn limits(&self, ty: &Ty) -> Option<(i128, u128)> {
        let Ty::Std(name, _) = ty else { return None };
        let bits = match name.strip_prefix(['i', 'u']).filter(|_| INTEGERS.contains(name))? {
            "size" => u32::try_from(self.types.facts.pointer()?).ok()?,
            bits => bits.parse().ok()?,
        };
        let greatest = u128::MAX.checked_shr(128_u32.checked_sub(bits)?)?;
        Some(if name.starts_with('i') {
            (-i128::try_from(greatest / 2).ok()? - 1, greatest / 2)
        } else {
            (0, greatest)
        })
    }

    // The value in the function, or in a constant item of the crate.
    fn evaluate(&self, expr: SyntaxNode<'a>, item: Option<&Item>, depth: usize) -> Option<Value> {
        let depth = depth.checked_sub(1)?;
        let next = |n| self.evaluate(n, item, depth);
        let limits = || self.limits(&item.map_or_else(|| self.typed(expr, depth), |(_, _, ty)| ty.clone()));
        let parts: Vec<_> = expr.child_nodes().collect();
        match (expr.kind(), parts.as_slice()) {
            (N::Literal, _) => match text(expr) {
                "true" => Some(Truth(true)),
                "false" => Some(Truth(false)),
                number => integer(number).map(Value::unsigned),
            },
            (N::Aggregate, [inner]) if text(expr).starts_with('(') && !has(expr, ",") => next(*inner),
            (N::Expression, [block]) if has(expr, "const") || has(expr, "unsafe") => next(*block),
            (N::Block, [value]) if value.kind() == N::Statement && !has(*value, ";") && !has(*value, "let") => {
                next(value.child_nodes().next()?)
            }
            (N::Path, _) => self.limit(expr, item).or_else(|| {
                let (value, item) = self.initializer(expr, item)?;
                self.evaluate(value, Some(&item), depth)
            }),
            (N::Prefix, [operator, value]) => match (text(*operator), next(*value)?) {
                ("!", Truth(value)) => Some(Truth(!value)),
                ("!", Integer(number)) => match limits()? {
                    (0, greatest) => Some(Value::unsigned(greatest.checked_sub(number.try_into().ok()?)?)),
                    _ => Some(Integer(!number)),
                },
                // The pinned negation of the literal of the least value, as in `-128_i8`, has no value.
                ("-", number) => {
                    let negated = match number {
                        Integer(number) => number.checked_neg()?,
                        Large(number) if number == i128::MIN.unsigned_abs() => i128::MIN,
                        _ => return None,
                    };
                    (limits().is_none_or(|(least, _)| least != negated)).then_some(Integer(negated))
                }
                _ => None,
            },
            (N::Binary, [a, operator, b]) => {
                let (operator, a) = (text(*operator), next(*a)?);
                match (operator, a) {
                    ("&&", Truth(false)) | ("||", Truth(true)) => return Some(a),
                    _ => {}
                }
                let b = next(*b)?;
                let compared = match operator {
                    "==" => a == b,
                    "!=" => a != b,
                    "<" => a < b,
                    "<=" => a <= b,
                    ">" => a > b,
                    ">=" => a >= b,
                    _ => match (a, b) {
                        (Integer(a), Integer(b)) => {
                            let number = operate(operator, a, b)?;
                            let fits = |(least, greatest)| {
                                number >= least && !u128::try_from(number).is_ok_and(|n| n > greatest)
                            };
                            return limits().is_none_or(fits).then_some(Integer(number));
                        }
                        (Truth(a), Truth(b)) => match operator {
                            "&&" | "&" => a & b,
                            "||" | "|" => a | b,
                            "^" => a ^ b,
                            _ => return None,
                        },
                        _ => return None,
                    },
                };
                Some(Truth(compared))
            }
            _ => None,
        }
    }

    // A limit of an integer type, as `u8::MAX`.
    fn limit(&self, path: SyntaxNode<'a>, item: Option<&Item>) -> Option<Value> {
        let (names, None) = segments(path)? else { return None };
        let [owner, name] = names[..] else { return None };
        let at = path.range().start;
        let free = match item {
            Some((file, start, _)) => {
                let named = self.types.facts.named(*file, *start, &[owner], false);
                prelude(named.as_ref(), owner)
            }
            None => self.free(owner, false, at),
        };
        let owner = INTEGERS.iter().find(|i| **i == owner && free)?;
        let (least, greatest) = self.limits(&Ty::std(owner))?;
        match name {
            "MIN" => Some(Integer(least)),
            "MAX" => Some(Value::unsigned(greatest)),
            _ => None,
        }
    }

    // The value of the constant of the crate that a path names, with the item that holds the value. The path stands in
    // the function, or in the constant item `item`.
    fn initializer(&self, path: SyntaxNode<'a>, item: Option<&Item>) -> Option<(SyntaxNode<'a>, Item)> {
        let (names, None) = segments(path)? else { return None };
        let at = path.range().start;
        let (file, start) = match item {
            Some((file, start, _)) => (*file, *start),
            None if self.locals.at(at).is_some() => return None,
            None => (self.scope.file, self.key(at)),
        };
        let Some(Named::Local(file, start)) = self.types.facts.named(file, start, &names, true) else {
            return None;
        };
        let found = *self.types.items.get(&(file, start))?;
        let ty = child(found, N::Type).and_then(|t| INTEGERS.iter().find(|i| **i == text(t)));
        let value = initial(found).filter(|_| has(found, "const"))?;
        Some((value, (file, start, ty.map_or(Ty::Unknown, |t| Ty::std(t)))))
    }
}

fn operate(operator: &str, a: i128, b: i128) -> Option<i128> {
    match operator {
        "+" => a.checked_add(b),
        "-" => a.checked_sub(b),
        "*" => a.checked_mul(b),
        "/" => a.checked_div(b),
        "%" => a.checked_rem(b),
        "<<" => {
            let number = a.checked_shl(u32::try_from(b).ok()?)?;
            (number.checked_shr(u32::try_from(b).ok()?) == Some(a)).then_some(number)
        }
        ">>" => a.checked_shr(u32::try_from(b).ok()?),
        "&" => Some(a & b),
        "|" => Some(a | b),
        "^" => Some(a ^ b),
        _ => None,
    }
}
