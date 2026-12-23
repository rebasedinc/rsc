use rsc_analysis::{Ty, Typed};

use super::*;

pub(super) fn run(root: Node<'_>, out: &mut Output, minor: u32, exports: Exports<'_>) {
    for f in functions(root) {
        let typed = exports.typed(f);
        let mut grouped = None;
        let mut compound = None;
        let mut test = None;
        for n in f.descendants() {
            match n.kind() {
                N::Aggregate if one(n).is_some() && src(n).starts_with('(') => grouped = Some(n),
                N::Condition => test = Some(n.range()),
                N::Binary => {
                    let Some([a, o, b]) = binary(n) else { continue };
                    let span = grouped.filter(|g| bare(*g).range() == n.range()).unwrap_or(n).range();
                    let (x, y, s) = (src(a), src(b), src(o));
                    if matches!(s, "&" | "|" | "^" | "&=" | "|=" | "^=") {
                        decimal_operand(a, out);
                        decimal_operand(b, out);
                    }
                    match s {
                        "=" => {
                            if assignable(a) && equal::value(a, b) {
                                out.add(
                                    "clippy::self_assignment",
                                    format!("self-assignment of `{y}` to `{x}`"),
                                    span,
                                );
                            } else if let Some((value, sign)) = assigned(typed.as_ref(), (root, f, n), a, b) {
                                out.add(
                                    "clippy::assign_op_pattern",
                                    "manual implementation of an assign operation",
                                    span,
                                )
                                .replace(MACHINE, format!("{x} {sign}= {}", src(value)));
                            } else if let Some(v) = x.strip_prefix('*')
                                && y == "Vec::new()"
                                && ty(f, v).is_some_and(|t| t.starts_with("&mut Vec<"))
                            {
                                out.add("clippy::new_instead_of_clear", "assigning a new empty collection", span)
                                    .replace(REVIEW, format!("{v}.clear()"));
                            }
                        }
                        "+=" | "-=" => {
                            compound = Some(b.range());
                            out.add(
                                "clippy::arithmetic_side_effects",
                                "arithmetic operation that can potentially result in unexpected side-effects",
                                span.clone(),
                            );
                            if let Some([v, sign, _]) = binary(b)
                                && src(v) == x
                                && s.strip_suffix('=') == Some(src(sign))
                            {
                                out.add(
                                    "clippy::misrefactored_assign_op",
                                    "variable appears on both sides of an assignment operation",
                                    span,
                                );
                            }
                        }
                        "+" | "-" | "/" | "%" if compound != Some(n.range()) => {
                            arithmetic((root, f, n), span, minor, exports, out)
                        }
                        "&" | "|" => {
                            // The pinned rule needs Rust 1.97 and a primitive integer that is no reference.
                            if s == "&"
                                && method(b, "wrapping_neg").is_some_and(|v| src(v) == x)
                                && minor >= 97
                                && ty(f, x).is_some_and(integer_type)
                            {
                                out.add(
                                    "clippy::manual_isolate_lowest_one",
                                    "manual implementation of `isolate_lowest_one`",
                                    span,
                                )
                                .replace(MACHINE, format!("{x}.isolate_lowest_one()"));
                            } else if test == Some(n.range()) && ty(f, x) == Some("bool") && s == "&" {
                                out.add(
                                    "clippy::needless_bitwise_bool",
                                    "use of bitwise operator instead of lazy operator between booleans",
                                    span,
                                )
                                .replace(MACHINE, format!("{x} && {y}"));
                            }
                        }
                        "==" | "!=" | ">" | ">=" | "<" | "&&" => comparison(f, n, minor, out),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }
}

// The left side of an assignment is a place. The compiler turns a destructuring assignment such as `(a, b) = (a, b)` or
// `E::V = E::V` into a `let` with a pattern, so the pinned rules see no assignment.
fn assignable(n: Node<'_>) -> bool {
    match n.kind() {
        N::Path => {
            let name = src(n).rsplit("::").next().unwrap_or_default();
            name != "_" && !(name.starts_with(char::is_uppercase) && name.contains(char::is_lowercase))
        }
        N::Postfix => !src(n).ends_with(')'),
        N::Prefix => true,
        _ => bare(n).range() != n.range() && assignable(bare(n)),
    }
}

/// The pinned `decimal_bitwise_operands` reads an operand through parentheses, prefix operators and casts. It reports
/// a decimal integer literal from 10 on that is neither a power of two nor one less, such as `224`, but not `63`.
/// The span is the literal without parentheses.
fn decimal_operand(n: Node<'_>, out: &mut Output) {
    let mut e = n;
    while e.kind() != N::Literal {
        let next = match bare(e) {
            g if g.range() != e.range() => Some(g),
            g if g.kind() == N::Prefix => g.child_nodes().last(),
            g => match binary(g) {
                Some([v, o, _]) if src(o) == "as" => Some(v),
                _ => None,
            },
        };
        let Some(next) = next else { return };
        e = next;
    }
    let text = src(e).replace('_', "");
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let (digits, suffix) = text.split_at(end);
    if text.starts_with("0x")
        || text.starts_with("0o")
        || text.starts_with("0b")
        || !suffix.is_empty() && !integer_type(suffix)
    {
        return;
    }
    if let Ok(value) = digits.parse::<u128>()
        && value > 9
        && !value.is_power_of_two()
        && !value.wrapping_add(1).is_power_of_two()
    {
        out.add(
            "clippy::decimal_bitwise_operands",
            "using decimal literal for bitwise operation",
            e.range(),
        );
    }
}

fn arithmetic<'a>(
    (root, f, n): (Node<'a>, Node<'a>, Node<'a>),
    span: Span,
    minor: u32,
    exports: Exports<'_>,
    out: &mut Output,
) {
    let Some([a, o, b]) = binary(n) else { return };
    let (s, y) = (src(o), src(b));
    let t = ty(f, src(a));
    if matches!(t, Some("f32" | "f64")) {
        out.add("clippy::float_arithmetic", "floating-point arithmetic detected", span);
        return;
    }
    // The pinned rule skips an operation that evaluates at compile time, such as `u64::BITS - 1` (ctutils).
    if (matches!(s, "+" | "-") || integer(b).is_none_or(|v| v == 0)) && !(constant(a) && constant(b)) {
        out.add(
            "clippy::arithmetic_side_effects",
            "arithmetic operation that can potentially result in unexpected side-effects",
            span.clone(),
        );
    }
    if !matches!(s, "/" | "%") {
        return;
    }
    if s == "/"
        && integer(b) == Some(1_000_000)
        && let Some(d) = method(a, "subsec_nanos")
    {
        out.add(
            "clippy::duration_subsec",
            "calling `subsec_millis()` is more concise than this calculation",
            span.clone(),
        )
        .replace(MACHINE, format!("{}.subsec_millis()", src(d)));
    }
    let sum = op(a, "+").filter(|_| s == "/");
    // The pinned rule needs a primitive number: Rust 1.85, and 1.87 for a signed integer.
    if let Some((l, r)) = sum
        && matches!(y, "2" | "2.0")
        && let Some(typ) = ty(f, src(l))
        && ty(f, src(r)) == Some(typ)
        && (integer_type(typ) || matches!(typ, "f32" | "f64"))
        && (minor >= 87 || (minor >= 85 && !typ.starts_with('i')))
    {
        out.add(
            "clippy::manual_midpoint",
            "manual implementation of `midpoint` which can overflow",
            span.clone(),
        )
        .replace(MACHINE, format!("{typ}::midpoint({}, {})", src(l), src(r)));
    }
    // The pinned rule needs two integer operands. Without types, each one is an integer literal or a binding that the
    // function declares as an integer. Another operand stays silent.
    if integral(f, a) && integral(f, b) {
        out.add(
            "clippy::integer_division_remainder_used",
            format!("use of `{s}` has been disallowed in this context"),
            span.clone(),
        );
    }
    // The pinned rule needs Rust 1.73 and an unsigned dividend. A signed one needs an unstable feature. It takes
    // `(x + 7) / 8`, `(x + y - 1) / y` and `(x + (y - 1)) / y`. A cast or a local can state the type (criterion,
    // zune-jpeg). The constant can stand on either side of the sum.
    let raw = sum;
    let sum = sum.map(|(l, r)| if integer(l).is_some() { (r, l) } else { (l, r) });
    let less = |x: Node<'_>| op(x, "-").is_some_and(|(v, w)| src(v) == y && integer(bare(w)) == Some(1));
    let ceil = if let Some((l, r)) = sum
        && integer(r)
            .and_then(|v| v.checked_add(1))
            .is_some_and(|v| Some(v) == integer(b))
    {
        Some(l)
    } else if let Some((l, r)) = raw
        && (less(r) || less(l))
    {
        Some(if less(r) { l } else { r })
    } else if let Some((v, w)) = op(a, "-")
        && s == "/"
        && integer(bare(w)) == Some(1)
        && let Some((x, z)) = op(v, "+")
        && src(z) == y
    {
        Some(x)
    } else {
        None
    };
    let typed = |x: Node<'_>| {
        ty(f, src(x)).is_some_and(|t| unsigned(referent(t).0))
            || matches!(exports.declared(root, f).ty(x), Some(rsc_analysis::Type::Stated(t)) if unsigned(referent(t).0))
    };
    if let Some(l) = ceil
        && minor >= 73
        && typed(l)
    {
        out.add(
            "clippy::manual_div_ceil",
            "manually reimplementing `div_ceil`",
            span.clone(),
        )
        // A cast or an operation needs parentheses before the method (zune-jpeg: `(w as usize).div_ceil(8)`).
        .replace(
            MACHINE,
            if matches!(l.kind(), N::Binary | N::Prefix | N::Range) {
                format!("({}).div_ceil({y})", src(l))
            } else {
                format!("{}.div_ceil({y})", src(l))
            },
        );
    }
    if s == "%" && t.is_some_and(|v| v.starts_with('i')) {
        out.add(
            "clippy::modulo_arithmetic",
            "you are using modulo operator on types that might have different signs",
            span,
        );
    }
}

fn comparison(f: Node<'_>, n: Node<'_>, minor: u32, out: &mut Output) {
    let Some([a, o, b]) = binary(n) else { return };
    let (x, s, y) = (src(a), src(o), src(b));
    if s == "&&" {
        if let (Some((v, l)), Some([w, cmp, r])) = (op(a, "<"), binary(b))
            && v.text() == w.text()
            && integer(l).zip(integer(r)).is_some_and(|(l, r)| l < r)
        {
            match src(cmp) {
                ">" => {
                    out.add(
                        "clippy::impossible_comparisons",
                        "boolean expression will never evaluate to 'true'",
                        n.range(),
                    );
                }
                "<" => {
                    out.add(
                        "clippy::redundant_comparisons",
                        "right-hand side of `&&` operator has no effect",
                        n.range(),
                    )
                    .also(o.range().start..b.range().end);
                }
                _ => {}
            }
        }
        return;
    }
    if matches!(s, ">" | ">=") && ty(f, x).is_some_and(|t| y.strip_suffix("::MAX") == Some(t)) {
        out.add("clippy::absurd_extreme_comparisons", "this comparison involving the minimum or maximum element for this type contains a case that is always true or always false",n.range());
    }
    if s == "<"
        && y.ends_with("::EPSILON")
        && let Some((l, r)) = op(a, "-")
    {
        out.add(
            "clippy::float_equality_without_abs",
            "float equality check without `.abs()`",
            n.range(),
        )
        .edit(a.range(), REVIEW, format!("({} - {}).abs()", src(l), src(r)));
    }
    if s == "==" {
        if let Some(v) = method(a, "to_owned") {
            out.add(
                "clippy::cmp_owned",
                "this creates an owned instance just for comparison",
                a.range(),
            )
            .replace(MACHINE, src(v).to_owned());
        }
        if let (Some(v), Some(w)) = (x.strip_prefix('&'), y.strip_prefix('&')) {
            out.add(
                "clippy::op_ref",
                "needlessly taken reference of both operands",
                n.range(),
            )
            .parts(MACHINE, vec![(a.range(), v.into()), (b.range(), w.into())]);
        }
        if matches!(ty(f, x), Some("f32" | "f64")) {
            if ty(f, y).is_some() {
                out.add("clippy::float_cmp", "strict comparison of `f32` or `f64`", n.range());
            } else if b.kind() == N::Path {
                out.add(
                    "clippy::float_cmp_const",
                    "strict comparison of `f32` or `f64` constant",
                    n.range(),
                );
            }
        }
    }
    // The pinned rule compares `x % d` with zero by `==`, `!=` or `>`, also with zero on the left.
    // It needs Rust 1.87, unsigned operands and a divisor that is no literal.
    // A zero can have a suffix such as `0u32`. An operation on an unsigned parameter has its type.
    let zero = |v: Node<'_>| {
        integer(v) == Some(0)
            || src(v)
                .strip_prefix('0')
                .is_some_and(|t| integer_type(t.trim_start_matches('_')))
    };
    let rem = match s {
        "==" | "!=" | ">" if zero(b) => op(a, "%"),
        "==" | "!=" | "<" if zero(a) => op(b, "%"),
        _ => None,
    };
    if let Some((v, d)) = rem.map(|(v, d)| (v, bare(d)))
        && minor >= 87
        && ty(f, operand(v)).is_some_and(|t| unsigned(referent(t).0))
        && d.kind() != N::Literal
    {
        let hit = out.add(
            "clippy::manual_is_multiple_of",
            "manual implementation of `.is_multiple_of()`",
            n.range(),
        );
        // A reference divisor needs a dereference. The file shows the type of a parameter and of an operation.
        // A local, a constant and a call need their type, so the edit waits for it.
        let refs = if d.kind() == N::Binary {
            Some(0)
        } else {
            ty(f, src(d)).map(|t| referent(t).1)
        };
        if let Some(refs) = refs {
            let not = if s == "==" { "" } else { "!" };
            hit.replace(
                MACHINE,
                format!("{not}{}.is_multiple_of({}{})", src(v), "*".repeat(refs), src(d)),
            );
        }
    }
    if let Some([v, sign, r]) = binary(bare(a))
        && let Some(limit) = integer(b)
    {
        if src(sign) == "as"
            && src(r) == "u32"
            && ty(f, src(v)) == Some("u8")
            && s == ">"
            && limit >= u64::from(u8::MAX)
        {
            out.add(
                "clippy::invalid_upcast_comparisons",
                format!(
                    "because of the numeric bounds on `{}` prior to casting, this expression is always false",
                    src(v)
                ),
                n.range(),
            );
        } else if let Some(mask) = integer(r) {
            match (src(sign), s) {
                ("&", "==") if mask & limit != limit => {
                    out.add("clippy::bad_bit_mask", "this comparison is always false", n.range());
                }
                ("&", "==") if limit == 0 && mask.trailing_ones() >= 8 && mask.count_ones() == mask.trailing_ones() => {
                    out.add(
                        "clippy::verbose_bit_mask",
                        "bit mask could be simplified with a call to `trailing_zeros`",
                        n.range(),
                    )
                    .replace(
                        REVIEW,
                        format!("{}.trailing_zeros() >= {}", src(v), mask.trailing_ones()),
                    );
                }
                // Keep the pinned driver's wording for ordered comparisons.
                ("&", ">") if mask <= limit => {
                    out.add("clippy::bad_bit_mask", "this comparison is always true", n.range());
                }
                ("|", ">") if mask > limit => {
                    out.add("clippy::bad_bit_mask", "this comparison is always false", n.range());
                }
                ("|", ">") if mask == limit && mask.count_ones() == mask.trailing_ones() => {
                    out.add(
                        "clippy::ineffective_bit_mask",
                        "this comparison's result is unaffected by the bitwise operation",
                        n.range(),
                    );
                }
                _ => {}
            }
        }
    }
}

fn unsigned(t: &str) -> bool {
    integer_type(t) && t.starts_with('u')
}
// The type after each reference, and the number of references.
fn referent(mut t: &str) -> (&str, usize) {
    let mut refs = 0;
    while let Some((inner, _)) = target(t) {
        t = inner;
        refs += 1;
    }
    (t, refs)
}
// The parameter that gives an operand its type: the operand itself, or the left side of a parenthesized operation.
fn operand(v: Node<'_>) -> &str {
    match binary(bare(v)) {
        Some([l, o, _]) if matches!(src(o), "+" | "-" | "*" | "/" | "%") && src(v).starts_with('(') => src(l),
        _ => src(v),
    }
}

// The type that the function declares for a binding: a parameter or a `let` with a type, or `i32` for a `let` with
// an integer literal. Another binding has no known type.
fn declared<'a>(f: Node<'a>, name: &str) -> Option<&'a str> {
    ty(f, name).or_else(|| {
        let s = f
            .descendants()
            .filter(|s| s.kind() == N::Statement && word(*s, "let"))
            .find(|s| child(*s, N::Pattern).is_some_and(|p| src(p).trim_start_matches("mut ") == name))?;
        child(s, N::Type)
            .map(src)
            .or_else(|| binding(s).filter(|(_, value)| integer(*value).is_some()).map(|_| "i32"))
    })
}

// An integer literal, a limit of a primitive integer such as `u64::BITS`, or arithmetic of such operands.
fn constant(x: Node<'_>) -> bool {
    let x = bare(x);
    integer(x).is_some()
        || src(x)
            .split_once("::")
            .is_some_and(|(t, c)| integer_type(t) && matches!(c, "BITS" | "MAX" | "MIN"))
        || binary(x).is_some_and(|[l, o, r]| matches!(src(o), "+" | "-" | "*") && constant(l) && constant(r))
}

/// A primitive type that has the assign operators: an integer, a float or `bool`, with its name when it is known.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Number<'a> {
    Integer(Option<&'a str>),
    Float(Option<&'a str>),
    Bool,
}

fn number(name: &str) -> Option<Number<'_>> {
    if integer_type(name) {
        Some(Number::Integer(Some(name)))
    } else if matches!(name, "f32" | "f64") {
        Some(Number::Float(Some(name)))
    } else {
        (name == "bool").then_some(Number::Bool)
    }
}

// The primitive number type of an operand: its type, with `shared` also a shared reference to one, a literal without a
// suffix, or the stated type of a binding. A binding with an integer literal and no stated type is an integer of
// unknown width.
fn class<'a>(typed: Option<&Typed<'_, '_>>, f: Node<'a>, e: Node<'a>, shared: bool) -> Option<Number<'a>> {
    let e = bare(e);
    let known = typed.and_then(|t| t.ty(e)).and_then(|t| match t {
        Ty::Ref(false, inner) if shared => match *inner {
            Ty::Std(p, _) => number(p),
            _ => None,
        },
        Ty::Std(p, _) => number(p),
        _ => None,
    });
    if known.is_some() {
        return known;
    }
    if e.kind() == N::Literal && src(e).starts_with(|c: char| c.is_ascii_digit()) {
        let float = src(e).contains(['.', 'e', 'E']) && !src(e).starts_with("0x");
        return Some(if float {
            Number::Float(None)
        } else {
            Number::Integer(None)
        });
    }
    if !identifier(e) {
        return None;
    }
    match ty(f, src(e)) {
        Some(stated) => number(stated),
        None => declared(f, src(e))
            .filter(|t| *t == "i32")
            .map(|_| Number::Integer(None)),
    }
}

// The pinned `assign_op_pattern` on the assignment `n` of `a = b` in function `f`: `b` is `a op r`, or `r op a` with a
// commutative operator. The value holds `a` once, outside closures and macro groups, and `a` has no side effect. The
// native check takes primitive numbers, whose assign operators exist for the same type, a reference to it and a
// literal, and for each integer on the right of a shift. The driver skips a constant context, because the assign
// operators are not `const`, and the method of the assign operator itself.
fn assigned<'a>(
    typed: Option<&Typed<'_, '_>>,
    (root, f, n): (Node<'a>, Node<'a>, Node<'a>),
    a: Node<'a>,
    b: Node<'a>,
) -> Option<(Node<'a>, &'a str)> {
    let value = bare(b);
    let [l, o, r] = binary(value)?;
    let sign = src(o);
    let trait_name = match sign {
        "+" => "AddAssign",
        "-" => "SubAssign",
        "*" => "MulAssign",
        "/" => "DivAssign",
        "%" => "RemAssign",
        "&" => "BitAndAssign",
        "|" => "BitOrAssign",
        "^" => "BitXorAssign",
        "<<" => "ShlAssign",
        ">>" => "ShrAssign",
        _ => return None,
    };
    let call = |d: Node<'_>| {
        d.kind() == N::TokenTree
            || d.kind() == N::Postfix
                && first(d).is_some_and(|c| slice(d, c.range().end..d.range().end).trim_start().starts_with('('))
    };
    if a.descendants().any(call) || ancestors(f, n).iter().any(|p| const_context(*p)) {
        return None;
    }
    let own = root
        .descendants()
        .find(|i| i.kind() == N::Item && word(*i, "impl") && i.child_nodes().any(|m| m.range() == f.range()));
    if own
        .and_then(|i| child(i, N::Type))
        .is_some_and(|t| src(t).split('<').next().and_then(|p| p.trim().rsplit("::").next()) == Some(trait_name))
    {
        return None;
    }
    // Each expression of the value outside closures that equals the target, and each opaque macro group that names it.
    let key: String = src(a).split_whitespace().collect();
    let closures: Vec<Span> = nodes(value, N::Expression)
        .filter(|c| closure(*c))
        .map(|c| c.range())
        .collect();
    let open = |d: &Node<'_>| {
        !closures
            .iter()
            .any(|c| c.start < d.range().start && d.range().end <= c.end)
    };
    let uses = value
        .descendants()
        .filter(|d| open(d) && src(*d).split_whitespace().collect::<String>() == key)
        .count();
    let base = a
        .tokens()
        .find(|(k, _)| matches!(k, Kind::Ident | Kind::Keyword))
        .map(|(_, t)| slice(a, t))?;
    let grouped = nodes(value, N::TokenTree).filter(|g| opaque(*g)).any(|g| {
        g.tokens()
            .any(|(k, t)| matches!(k, Kind::Ident | Kind::Keyword) && slice(g, t) == base)
    });
    if uses != 1 || grouped {
        return None;
    }
    let target = class(typed, f, a, false)?;
    let shift = matches!(sign, "<<" | ">>");
    let fits = |e: Node<'a>| match (target, class(typed, f, e, true)) {
        (Number::Integer(_), Some(Number::Integer(_))) if shift => true,
        (Number::Integer(t), Some(Number::Integer(o))) | (Number::Float(t), Some(Number::Float(o))) => {
            !shift
                && (t.is_none() || o.is_none() || t == o)
                && (matches!(target, Number::Integer(_)) || !matches!(sign, "&" | "|" | "^"))
        }
        (Number::Bool, Some(Number::Bool)) => matches!(sign, "&" | "|" | "^"),
        _ => false,
    };
    let same = |e: Node<'_>| src(e).split_whitespace().collect::<String>() == key;
    if same(l) && fits(r) {
        Some((r, sign))
    } else if same(r) && matches!(sign, "+" | "*" | "&" | "|" | "^") && fits(l) {
        Some((l, sign))
    } else {
        None
    }
}

// An integer literal, a binding that the function declares as an integer, or arithmetic of such operands.
fn integral(f: Node<'_>, x: Node<'_>) -> bool {
    let x = bare(x);
    integer(x).is_some()
        || declared(f, src(x)).is_some_and(integer_type)
        || binary(x)
            .is_some_and(|[l, o, r]| matches!(src(o), "+" | "-" | "*" | "/" | "%") && integral(f, l) && integral(f, r))
}
