//! The values of constant expressions, as the pinned `ConstEvalCtxt` of Clippy reads them: literals, arrays, tuples,
//! references, the operators on numbers and on `bool`, an `if` with a constant test, blocks without statements, the
//! constants of the primitive types and the constants of the crate. The numbers whose type the code leaves open.

use super::*;

/// The value of a constant expression.
#[derive(Clone, Debug, PartialEq, PartialOrd)]
pub enum Value {
    /// An integer up to `i128::MAX`.
    Integer(i128),
    /// An integer above `i128::MAX`. Only a comparison reads it.
    Large(u128),
    /// `true` or `false`.
    Truth(bool),
    /// A float. An `f32` has the value of its literal as an `f64`.
    Float(f64),
    /// A character.
    Character(char),
    /// A string.
    Text(String),
    /// The elements of an array or a tuple. `[value; length]` has its value once.
    List(Vec<Self>),
    /// A reference to a value.
    Borrowed(Box<Self>),
}

use Value::{Borrowed, Character, Float, Integer, Large, List, Text, Truth};

impl From<u128> for Value {
    fn from(number: u128) -> Self {
        i128::try_from(number).map_or(Large(number), Integer)
    }
}

impl Value {
    fn literal(source: &str) -> Option<Self> {
        match source.as_bytes().first()? {
            b'0'..=b'9' => integer(source).map(Self::from).or_else(|| {
                let digits = source.replace('_', "");
                let suffix = ["f16", "f32", "f64", "f128"]
                    .iter()
                    .find_map(|s| digits.strip_suffix(s));
                suffix.unwrap_or(&digits).parse().ok().map(Float)
            }),
            b't' | b'f' => Some(Truth(source == "true")),
            b'\'' => unescape(source)?.chars().next().map(Character),
            b'b' if source.starts_with("b'") => {
                let byte = unescape(source.get(1..)?)?.chars().next()?;
                Some(Integer(u32::from(byte).into()))
            }
            b'"' | b'r' => unescape(source).map(Text),
            _ => None,
        }
    }

    /// The value under its references.
    #[must_use]
    pub fn peeled(self) -> Self {
        match self {
            Borrowed(inner) => inner.peeled(),
            value => value,
        }
    }
}

/// A constant item of the crate: the index of its file and its start.
type Item = (usize, usize);

impl<'a> Typed<'_, 'a> {
    /// The value of a constant expression. `ty` names the primitive type that the code around the expression gives it.
    #[must_use]
    pub fn evaluated(&self, expr: SyntaxNode<'_>, ty: Option<&'static str>) -> Option<Value> {
        self.evaluate(self.own(expr)?, None, ty, DEPTH)
    }

    /// The value of a constant expression of integers. Another expression has none.
    #[must_use]
    pub fn integer(&self, expr: SyntaxNode<'_>) -> Option<i128> {
        match self.evaluated(expr, None)? {
            Integer(number) => Some(number),
            _ => None,
        }
    }

    /// The value of a constant expression of integers that is not negative.
    #[must_use]
    pub fn value(&self, expr: SyntaxNode<'_>) -> Option<u128> {
        match self.evaluated(expr, None)? {
            Integer(number) => u128::try_from(number).ok(),
            Large(number) => Some(number),
            _ => None,
        }
    }

    /// The value of a constant expression of type `bool`.
    #[must_use]
    pub fn truth(&self, expr: SyntaxNode<'_>) -> Option<bool> {
        match self.evaluated(expr, None)? {
            Truth(value) => Some(value),
            _ => None,
        }
    }

    /// Whether an expression alone gives its value: no part of it names a constant of the crate, or one whose value
    /// the target decides.
    #[must_use]
    pub fn fixed(&self, expr: SyntaxNode<'_>) -> bool {
        let sized = |(ty, name): (&str, String)| ty.ends_with("size") && !(ty == "usize" && name == "MIN");
        let mut paths = self
            .own(expr)
            .into_iter()
            .flat_map(|e| e.descendants().filter(|p| p.kind() == N::Path));
        paths.all(|p| self.primitive(p, None).is_some_and(|c| !sized(c)))
    }

    /// The least and the greatest value of an integer type. The target gives the size of `isize` and `usize`.
    #[must_use]
    pub fn limits(&self, ty: &Ty) -> Option<(i128, u128)> {
        let Ty::Std(name, _) = ty else { return None };
        let bits = match name.strip_prefix(['i', 'u']).filter(|_| INTEGERS.contains(name))? {
            "size" => u32::try_from(8 * self.types.facts.pointer()?).ok()?,
            bits => bits.parse().ok()?,
        };
        let greatest = u128::MAX.checked_shr(128_u32.checked_sub(bits)?)?;
        Some(if name.starts_with('i') {
            (-i128::try_from(greatest / 2).ok()? - 1, greatest / 2)
        } else {
            (0, greatest)
        })
    }

    /// The name of the primitive type of a number, also under references. A number whose type the code around it
    /// decides, such as a literal without a suffix, has the name `{integer}` or `{float}`, as rustc prints it.
    #[must_use]
    pub fn number(&self, expr: SyntaxNode<'_>) -> Option<&'static str> {
        self.numbered(self.own(expr)?, DEPTH)
    }

    fn numbered(&self, expr: SyntaxNode<'a>, depth: usize) -> Option<&'static str> {
        let depth = depth.checked_sub(1)?;
        match self.typed(expr, depth).peeled() {
            Ty::Std(name, _) if PRIMITIVES.contains(name) && !matches!(*name, "bool" | "char" | "str") => {
                return Some(name);
            }
            Ty::Unknown => {}
            _ => return None,
        }
        let next = |n| self.numbered(n, depth);
        // A type that the code states wins over an open one.
        let any = |all: Vec<SyntaxNode<'a>>| {
            let found: Vec<_> = all.into_iter().filter_map(next).collect();
            found
                .iter()
                .find(|t| !t.starts_with('{'))
                .or_else(|| found.first())
                .copied()
        };
        let parts: Vec<_> = expr.child_nodes().collect();
        match (expr.kind(), parts.as_slice()) {
            (N::Literal, _) if unsuffixed(expr) => Some(match Value::literal(text(expr))? {
                Float(_) => "{float}",
                _ => "{integer}",
            }),
            (N::Path, _) => {
                let local = self.locals.get(self.locals.at(expr.range().start)?)?;
                next(self.node(local.value.as_ref().filter(|_| local.ty.is_none())?, None)?)
            }
            (N::Aggregate, [inner]) if text(expr).starts_with('(') && !has(expr, ",") => next(*inner),
            (N::Prefix, [.., inner]) => next(*inner),
            (N::Binary, [a, operator, b]) => match text(*operator) {
                "+" | "-" | "*" | "/" | "%" | "&" | "|" | "^" => {
                    next(*a).zip(next(*b))?;
                    any(vec![*a, *b])
                }
                "<<" | ">>" => next(*a),
                _ => None,
            },
            // A method such as `abs` gives a number of the type of its receiver.
            (N::Postfix, _) => {
                let (name, open) = (crate::method_name(expr)?, next(expr.method_receiver()?)?);
                let own = Ty::std(if open == "{float}" { "f64" } else { "i32" });
                self.select(&own, name, depth).filter(|m| m.result == own).map(|_| open)
            }
            (N::Block, _) => next(
                self.tail(&parts)
                    .filter(|s| !text(*s).ends_with(';'))?
                    .child_nodes()
                    .last()?,
            ),
            (N::Expression, [block]) if has(expr, "const") || has(expr, "unsafe") => next(*block),
            (N::Expression, _) if has(expr, "match") || has(expr, "if") => any(branches(expr).collect()),
            // The value of the first `break` of a loop that holds no other loop and no closure.
            (N::Expression, _) if has(expr, "loop") => {
                let inner = |n: &SyntaxNode<'a>| {
                    n.kind() == N::Expression && ["loop", "while", "for", "|", "async"].iter().any(|w| has(*n, w))
                };
                let mut breaks = expr
                    .descendants()
                    .filter(|n| n.kind() == N::Expression && has(*n, "break"));
                next(
                    breaks
                        .next()
                        .filter(|_| expr.descendants().filter(inner).nth(1).is_none())?
                        .child_nodes()
                        .last()?,
                )
            }
            _ => None,
        }
    }

    // The value in the function, or in the constant item `item` of the crate, of an expression of the primitive type
    // `ty`.
    fn evaluate(
        &self,
        expr: SyntaxNode<'a>,
        item: Option<Item>,
        ty: Option<&'static str>,
        depth: usize,
    ) -> Option<Value> {
        let depth = depth.checked_sub(1)?;
        let next = |n, ty| self.evaluate(n, item, ty, depth);
        // The function says nothing about the types in another item.
        let number = |n| self.numbered(n, depth).filter(|_| item.is_none());
        let limits = || self.limits(&Ty::std(ty.or_else(|| number(expr))?));
        let parts: Vec<_> = expr.child_nodes().collect();
        match (expr.kind(), parts.as_slice()) {
            (N::Literal, _) => Value::literal(text(expr)),
            (N::Aggregate, [inner]) if text(expr).starts_with('(') && !has(expr, ",") => next(*inner, ty),
            (N::Aggregate, [value, _]) if has(expr, ";") => Some(List(vec![next(*value, None)?])),
            (N::Aggregate, _) if text(expr).starts_with(['(', '[']) => {
                let values: Option<_> = parts.iter().map(|p| next(*p, None)).collect();
                values.map(List)
            }
            (N::Expression, [block]) if has(expr, "const") || has(expr, "unsafe") => next(*block, ty),
            (N::Expression, [test, yes, no @ ..]) if test.kind() == N::Condition => {
                match next(test.child_nodes().next()?, None)? {
                    Truth(true) => next(*yes, ty),
                    Truth(false) => next(*no.first()?, ty),
                    _ => None,
                }
            }
            (N::Block, [value]) if value.kind() == N::Statement && !has(*value, ";") && !has(*value, "let") => {
                next(value.child_nodes().next()?, ty)
            }
            (N::Path, _) => self.known(expr, item).or_else(|| {
                let (value, item, ty) = self.initializer(expr, item)?;
                self.evaluate(value, Some(item), ty, depth)
            }),
            // The pinned evaluation reads only the floats of an array, also when each element has the same value.
            (N::Postfix, [array, index]) if has(expr, "[") => {
                let List(values) = next(*array, None)? else { return None };
                let value = match next(*index, None) {
                    Some(Integer(index)) => values.get(usize::try_from(index).ok()?),
                    _ => values.first().filter(|first| values.iter().all(|v| v == *first)),
                };
                value.filter(|v| matches!(v, Float(_))).cloned()
            }
            (N::Prefix, [.., value]) => {
                let operator = text(expr).get(..value.range().start - expr.range().start)?.trim();
                match (operator, next(*value, ty.filter(|_| matches!(operator, "!" | "-")))?) {
                    ("&" | "&mut", value) => Some(Borrowed(Box::new(value))),
                    ("*", Borrowed(value)) => Some(*value),
                    ("*", value) => Some(value),
                    ("!", Truth(value)) => Some(Truth(!value)),
                    ("!", Integer(number)) => match limits()? {
                        (0, greatest) => Some(Value::from(greatest.checked_sub(number.try_into().ok()?)?)),
                        _ => Some(Integer(!number)),
                    },
                    ("-", Float(number)) => Some(Float(-number)),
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
                }
            }
            (N::Binary, [a, operator, b]) => {
                let operator = text(*operator);
                let compares = matches!(operator, "==" | "!=" | "<" | "<=" | ">" | ">=");
                let closed = |n| number(n).filter(|t| !t.starts_with('{'));
                let ty = if compares {
                    closed(*a).or_else(|| closed(*b))
                } else {
                    ty
                };
                let a = next(*a, ty)?;
                if matches!((operator, &a), ("&&", Truth(false)) | ("||", Truth(true))) {
                    return Some(a);
                }
                match (a, next(*b, ty.filter(|_| !matches!(operator, "<<" | ">>")))?) {
                    (a, b) if compares => Some(Truth(match operator {
                        "==" => a == b,
                        "!=" => a != b,
                        "<" => a < b,
                        "<=" => a <= b,
                        ">" => a > b,
                        _ => a >= b,
                    })),
                    (Integer(a), Integer(b)) => operate(operator, a, b, limits()),
                    // An `f64` cannot hold the result of each `f128`.
                    (Float(_), Float(_)) if matches!(ty.or_else(|| number(expr)), Some("f16" | "f128")) => None,
                    (Float(a), Float(b)) => Some(Float(match operator {
                        "+" => a + b,
                        "-" => a - b,
                        "*" => a * b,
                        "/" => a / b,
                        "%" => a % b,
                        _ => return None,
                    })),
                    (Truth(a), Truth(b)) => Some(Truth(match operator {
                        "&&" | "&" => a & b,
                        "||" | "|" => a | b,
                        "^" => a ^ b,
                        _ => return None,
                    })),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    // The primitive type and the constant that a path names: `u8` and `MAX` for `u8::MAX` and for the old
    // `std::u8::MAX`, or `f32` and `consts::PI`. The path stands in the function, or in the constant item `item`.
    pub(super) fn primitive(&self, path: SyntaxNode<'a>, item: Option<Item>) -> Option<(&'static str, String)> {
        let (names, None) = segments(path)? else { return None };
        let whole = match names[..] {
            [owner, _] if prelude(self.find(path, item, &[owner], false).as_ref(), owner) => names.join("::"),
            _ => match self.find(path, item, &names, true)? {
                Named::Foreign(whole) => whole.split_once("::")?.1.to_owned(),
                _ => return None,
            },
        };
        let (owner, name) = whole.split_once("::")?;
        let owner = PRIMITIVES.iter().find(|p| **p == owner)?;
        Some((owner, name.to_owned()))
    }

    // What names name in the scope of a path of the function or of the constant item `item`.
    fn find(&self, path: SyntaxNode<'a>, item: Option<Item>, names: &[&str], value: bool) -> Option<Named> {
        let at = path.range().start;
        let (file, start) = match item {
            Some(item) => item,
            None if self.locals.at(at).is_some() => return None,
            None => (self.scope.file, self.key(at)),
        };
        self.types.facts.named(file, start, names, value)
    }

    // The value of a constant of a primitive type.
    fn known(&self, path: SyntaxNode<'a>, item: Option<Item>) -> Option<Value> {
        let (ty, name) = self.primitive(path, item)?;
        let limits = self.limits(&Ty::std(ty));
        let float = |single: f32, double| Some(Float(if ty == "f32" { single.into() } else { double }));
        match (name.as_str(), limits) {
            ("MIN", Some((least, _))) => Some(Integer(least)),
            ("MAX", Some((_, greatest))) => Some(Value::from(greatest)),
            ("BITS", Some((least, greatest))) => Some(Integer((greatest.count_ones() + u32::from(least < 0)).into())),
            _ if !ty.starts_with('f') => None,
            ("MIN", _) => float(f32::MIN, f64::MIN),
            ("MAX", _) => float(f32::MAX, f64::MAX),
            ("EPSILON", _) => float(f32::EPSILON, f64::EPSILON),
            ("MIN_POSITIVE", _) => float(f32::MIN_POSITIVE, f64::MIN_POSITIVE),
            ("INFINITY", _) => Some(Float(f64::INFINITY)),
            ("NEG_INFINITY", _) => Some(Float(f64::NEG_INFINITY)),
            ("NAN", _) => Some(Float(f64::NAN)),
            ("consts::PI", _) => Some(Float(core::f64::consts::PI)),
            ("consts::E", _) => Some(Float(core::f64::consts::E)),
            _ => None,
        }
    }

    // The value of the constant of the crate that a path names, with its item and its primitive type.
    fn initializer(
        &self,
        path: SyntaxNode<'a>,
        item: Option<Item>,
    ) -> Option<(SyntaxNode<'a>, Item, Option<&'static str>)> {
        let (names, None) = segments(path)? else { return None };
        let (file, start) = match self.find(path, item, &names, true) {
            Some(Named::Local(file, start)) => (file, start),
            None if item.is_none() => {
                let found = self.member_constant(path.range().start, &names)?;
                (found.scope.file, found.item.range().start)
            }
            _ => return None,
        };
        let found = *self.types.items.get(&(file, start))?;
        let ty = child(found, N::Type).and_then(|t| INTEGERS.iter().find(|i| **i == text(t)));
        let value = initial(found).filter(|_| has(found, "const"))?;
        Some((value, (file, start), ty.copied()))
    }
}

// The value of an operator on two integers of a type with these limits. An overflow has none.
fn operate(operator: &str, a: i128, b: i128, limits: Option<(i128, u128)>) -> Option<Value> {
    let bits = limits.map_or(128, |(least, greatest)| greatest.count_ones() + u32::from(least < 0));
    let amount = || u32::try_from(b).ok().filter(|b| *b < bits);
    let number = match operator {
        "+" => a.checked_add(b)?,
        "-" => a.checked_sub(b)?,
        "*" => a.checked_mul(b)?,
        "/" => a.checked_div(b)?,
        "%" => a.checked_rem(b)?,
        "&" => a & b,
        "|" => a | b,
        "^" => a ^ b,
        ">>" => a >> amount()?,
        // The type drops the bits above its size.
        "<<" => match limits {
            Some((0, greatest)) => return Some(Value::from((a.cast_unsigned() << amount()?) & greatest)),
            Some(_) => (a << amount()? << (128 - bits)) >> (128 - bits),
            None => Some(a << amount()?).filter(|n| n >> b == a)?,
        },
        _ => return None,
    };
    let fits = |(least, greatest)| number >= least && !u128::try_from(number).is_ok_and(|n| n > greatest);
    limits.is_none_or(fits).then_some(Integer(number))
}

/// The value of a string or character literal, or none for an escape that the rules do not read. Rust reads a CRLF line
/// break in the source as `\n`. A `\` before a line break removes the break and the whitespace after it.
#[must_use]
pub fn unescape(literal: &str) -> Option<String> {
    let quote = if literal.starts_with('\'') { '\'' } else { '"' };
    let open = literal.find(quote)?;
    let body = literal
        .get(open + 1..)?
        .trim_end_matches('#')
        .strip_suffix(quote)?
        .replace("\r\n", "\n");
    if open > 0 {
        return Some(body);
    }
    let mut value = String::with_capacity(body.len());
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            value.push(c);
            continue;
        }
        match chars.next()? {
            'n' => value.push('\n'),
            'r' => value.push('\r'),
            't' => value.push('\t'),
            '0' => value.push('\0'),
            e @ ('\\' | '"' | '\'') => value.push(e),
            'x' => {
                let digits: String = chars.by_ref().take(2).collect();
                value.push(char::from(u8::from_str_radix(&digits, 16).ok()?));
            }
            'u' => {
                let rest = chars.as_str();
                let close = rest.find('}')?;
                let digits = rest.get(1..close)?.replace('_', "");
                value.push(char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?);
                chars = rest.get(close + 1..)?.chars();
            }
            '\n' => chars = chars.as_str().trim_start_matches([' ', '\t', '\n', '\r']).chars(),
            _ => return None,
        }
    }
    Some(value)
}
