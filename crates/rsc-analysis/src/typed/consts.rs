//! The values of constant expressions, as the pinned `ConstEvalCtxt` of Clippy reads them: literals, arrays, tuples,
//! references, the operators on numbers and on `bool`, an `if` with a constant test, blocks without statements, the
//! constants of the primitive types and the constants of the crate.

use super::*;

/// The most levels of an expression with the constants that it names.
const DEPTH: usize = 64;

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
    pub(crate) fn literal(source: &str) -> Option<Self> {
        match source.as_bytes().first()? {
            b'0'..=b'9' => match integer(source) {
                Some((number, suffix)) if suffix.is_empty() || INTEGERS.contains(&suffix) => Some(Self::from(number)),
                _ => {
                    let digits = source.replace('_', "");
                    let suffix = ["f16", "f32", "f64", "f128"]
                        .iter()
                        .find_map(|s| digits.strip_suffix(s));
                    suffix.unwrap_or(&digits).parse().ok().map(Float)
                }
            },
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

impl<'a> Typed<'a> {
    /// The value of a constant expression.
    #[must_use]
    pub fn evaluated(&self, expr: SyntaxNode<'_>) -> Option<Value> {
        self.types.evaluate(self.own(expr)?, self.file, DEPTH, false)
    }

    /// The value of a constant expression of integers. Another expression has none.
    #[must_use]
    pub fn integer(&self, expr: SyntaxNode<'_>) -> Option<i128> {
        if let Integer(number) = self.evaluated(expr)? {
            Some(number)
        } else {
            None
        }
    }

    /// The value of a constant expression of integers that is not negative.
    #[must_use]
    pub fn value(&self, expr: SyntaxNode<'_>) -> Option<u128> {
        match self.evaluated(expr)? {
            Integer(number) => u128::try_from(number).ok(),
            Large(number) => Some(number),
            _ => None,
        }
    }

    /// The value of a constant expression of type `bool`.
    #[must_use]
    pub fn truth(&self, expr: SyntaxNode<'_>) -> Option<bool> {
        if let Truth(value) = self.evaluated(expr)? {
            Some(value)
        } else {
            None
        }
    }

    /// Whether an expression alone gives its value: no part of it names a constant of the crate, or one whose value
    /// the target decides.
    #[must_use]
    pub fn fixed(&self, expr: SyntaxNode<'_>) -> bool {
        let sized = |(ty, name): (&str, String)| ty.ends_with("size") && !(ty == "usize" && name == "MIN");
        let mut paths = expr.descendants().filter(|p| p.kind() == N::Path);
        paths.all(|p| self.types.primitive(self.file, p).is_some_and(|c| !sized(c)))
    }

    /// Whether an expression names a constant whose value only the compiler knows.
    #[must_use]
    pub fn opaque(&self, expr: SyntaxNode<'_>) -> bool {
        let mut paths = expr.descendants().filter(|p| p.kind() == N::Path);
        paths.any(|p| {
            let named = self
                .callee(p)
                .is_some_and(|(d, _)| self.types.store().kind(d) == Kind::Const);
            named && self.evaluated(p).is_none()
        })
    }

    /// The least and the greatest value of an integer type. The target gives the size of `isize` and `usize`.
    #[must_use]
    pub fn limits(&self, ty: &Ty) -> Option<(i128, u128)> {
        if let Ty::Std(name, _) = ty {
            self.types.limits(name)
        } else {
            None
        }
    }

    /// The name of the primitive type of a number, also under references.
    #[must_use]
    pub fn number(&self, expr: SyntaxNode<'_>) -> Option<&'static str> {
        self.types.number(self.term(expr)?)
    }
}

impl<'a> Types<'a> {
    fn limits(&self, name: &str) -> Option<(i128, u128)> {
        let bits = match name.strip_prefix(['i', 'u']).filter(|_| INTEGERS.contains(&name))? {
            "size" => u32::try_from(8 * self.facts.pointer()?).ok()?,
            bits => bits.parse().ok()?,
        };
        let greatest = u128::MAX.checked_shr(128_u32.checked_sub(bits)?)?;
        Some(if name.starts_with('i') {
            (-i128::try_from(greatest / 2).ok()? - 1, greatest / 2)
        } else {
            (0, greatest)
        })
    }

    fn number(&self, mut t: T) -> Option<&'static str> {
        let s = self.store();
        while s.t.kind(t) == K::Ref {
            t = s.t.arg(t, 0);
        }
        s.t.number(t)
            .filter(|n| (I8..=F128).contains(n))
            .map(|n| PRIMS[n as usize])
    }

    /// The value of an expression of a file.
    fn evaluate(&self, expr: SyntaxNode<'a>, file: usize, depth: usize, named: bool) -> Option<Value> {
        let depth = depth.checked_sub(1)?;
        let next = |n| self.evaluate(n, file, depth, named);
        let term = || {
            let (f, id) = self.find(file, &expr.range()).filter(|(file, _)| *file != NO)?;
            Some(self.answers.ty[f as usize][id as usize])
        };
        let number = || self.number(term()?);
        let limits = || self.limits(number()?);
        let parts: Vec<_> = expr.child_nodes().collect();
        match (expr.kind(), parts.as_slice()) {
            (N::Literal, _) => Value::literal(text(expr)),
            (N::Aggregate, [inner]) if text(expr).starts_with('(') && !has(expr, ",") => next(*inner),
            (N::Aggregate, [value, _]) if has(expr, ";") => Some(List(vec![next(*value)?])),
            (N::Aggregate, _) if text(expr).starts_with(['(', '[']) => {
                parts.iter().map(|p| next(*p)).collect::<Option<_>>().map(List)
            }
            (N::Expression, [block]) if has(expr, "const") || has(expr, "unsafe") => next(*block),
            (N::Expression, [test, yes, no @ ..]) if test.kind() == N::Condition => {
                match next(test.child_nodes().next()?)? {
                    Truth(true) => next(*yes),
                    Truth(false) => next(*no.first()?),
                    _ => None,
                }
            }
            (N::Block, [value]) if value.kind() == N::Statement && !has(*value, ";") && !has(*value, "let") => {
                next(value.child_nodes().next()?)
            }
            (N::Path, _) => self.known(file, expr).or_else(|| {
                let (d, _) = self.callee(file, &expr.range())?;
                let (file, item) = self.own_item(d, Kind::Const)?;
                self.evaluate(initial(item)?, file, depth, true)
            }),
            // The pinned evaluation reads only the floats of an array, also when each element has the same value.
            (N::Postfix, [array, index]) if has(expr, "[") => {
                let List(values) = next(*array)? else { return None };
                let value = match next(*index) {
                    Some(Integer(index)) => values.get(usize::try_from(index).ok()?),
                    _ => values.first().filter(|first| values.iter().all(|v| v == *first)),
                };
                value.filter(|v| matches!(v, Float(_))).cloned()
            }
            (N::Prefix, [.., value]) => {
                let operator = text(expr).get(..value.range().start - expr.range().start)?.trim();
                match (operator, next(*value)?) {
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
                let (operator, a) = (text(*operator), next(*a)?);
                // The driver reads a named constant after the cast. It does not fold an inline cast.
                if named && operator == "as" {
                    let bits = match a {
                        Integer(n) => n.cast_unsigned(),
                        Large(n) => n,
                        _ => return None,
                    };
                    let cast = self.world.borrow().cast(bits, term()?)?;
                    return Some(if limits()?.0 < 0 {
                        Integer(cast.cast_signed())
                    } else {
                        Value::from(cast)
                    });
                }
                if matches!((operator, &a), ("&&", Truth(false)) | ("||", Truth(true))) {
                    return Some(a);
                }
                match (a, next(*b)?) {
                    (a, b) if matches!(operator, "==" | "!=" | "<" | "<=" | ">" | ">=") => {
                        Some(Truth(match operator {
                            "==" => a == b,
                            "!=" => a != b,
                            "<" => a < b,
                            "<=" => a <= b,
                            ">" => a > b,
                            _ => a >= b,
                        }))
                    }
                    (Integer(a), Integer(b)) => operate(operator, a, b, limits()),
                    // An `f64` cannot hold the result of each `f128`.
                    (Float(_), Float(_)) if matches!(number(), Some("f16" | "f128")) => None,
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

    /// The primitive type and the constant that a path of a file names: `u8` and `MAX` for `u8::MAX` and for the old
    /// `std::u8::MAX`, or `f32` and `consts::PI`.
    fn primitive(&self, file: usize, path: SyntaxNode<'_>) -> Option<(&'static str, String)> {
        let (d, _) = self.callee(file, &path.range())?;
        let s = self.store();
        let up = Some(s.def(d).parent).filter(|up| *up != NO && s.kind(d) == Kind::Const && !s.flag(d, LOCAL))?;
        let module = |d: D| {
            (d != NO && s.kind(d) == Kind::Mod)
                .then(|| primitive(s.text(d)))
                .flatten()
        };
        let (ty, prefix) = match s.kind(up) {
            Kind::Impl => (s.t.number(s.def(up).ty)?, ""),
            _ if s.text(up) == "consts" => (module(s.def(up).parent)?, "consts::"),
            _ => (module(up)?, ""),
        };
        Some((PRIMS[ty as usize], format!("{prefix}{}", s.text(d))))
    }

    /// The value of a constant of a primitive type.
    fn known(&self, file: usize, path: SyntaxNode<'_>) -> Option<Value> {
        let (ty, name) = self.primitive(file, path)?;
        let float = |single: f32, double| Some(Float(if ty == "f32" { single.into() } else { double }));
        match (name.as_str(), self.limits(ty)) {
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
}

/// The value of an operator on two integers of a type with these limits. An overflow has none.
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
