//! Spelling checks on authored numeric expressions. An integer token can have a float suffix.

use std::{borrow::Cow, ops::Range};

use rsc_syntax::{Kind, Literal, LiteralExpr, SyntaxTree};

/// One candidate on the entire literal. Use the literal's range to resolve source levels.
#[derive(Debug)]
pub struct NumericMatch<'a> {
    /// Qualified Clippy name.
    pub rule: &'static str,
    /// Primary diagnostic text.
    pub message: &'static str,
    change: Change<'a>,
}

#[derive(Debug)]
enum Change<'a> {
    Mixed(&'a str, &'a str),
    Suffix(&'a str, &'a str, bool),
    Decimal(&'a str),
    Group(Number<'a>),
    Hex(u128, &'a str),
}

impl NumericMatch<'_> {
    pub(super) fn advice(&self) -> Cow<'static, str> {
        match self.change {
            Change::Mixed(body, suffix) => {
                let join = if suffix.is_empty() { "" } else { "_" };
                return format!(
                    "consider using `0x{}{join}{suffix}` or `0x{}{join}{suffix}`",
                    body.to_ascii_lowercase(),
                    body.to_ascii_uppercase()
                )
                .into();
            }
            Change::Suffix(_, _, true) => "remove the underscore",
            Change::Suffix(_, _, false) => "add an underscore",
            Change::Decimal(_) => "if you mean to use a decimal constant, remove the `0` to avoid confusion",
            Change::Group(_) if self.rule == "clippy::mistyped_literal_suffixes" => "did you mean to write",
            Change::Group(_) | Change::Hex(..) => "consider",
        }
        .into()
    }

    /// Format up to two alternatives on demand. The applicability is the driver's label for comparison only.
    pub fn suggestions(&self) -> impl Iterator<Item = (&'static str, String)> {
        let mut second = None;
        let maybe = "MaybeIncorrect";
        let first = match self.change {
            Change::Mixed(..) => None,
            Change::Suffix(body, suffix, separated) => {
                let join = if separated { "" } else { "_" };
                Some(("MachineApplicable", format!("{body}{join}{suffix}")))
            }
            Change::Decimal(s) => {
                if !s.contains(['8', '9']) {
                    second = Some((maybe, format!("0o{s}")));
                }
                Some((maybe, s.to_owned()))
            }
            Change::Group(n) => Some((maybe, n.format())),
            Change::Hex(value, suffix) => Some((maybe, Number::new("0x", &format!("{value:X}"), suffix).format())),
        };
        [first, second].into_iter().flatten()
    }
}

#[derive(Clone, Copy, Debug)]
struct Number<'a> {
    prefix: &'a str,
    whole: &'a str,
    fraction: Option<&'a str>,
    exponent: &'a str,
    suffix: &'a str,
}

impl<'a> Number<'a> {
    fn new(prefix: &'a str, digits: &'a str, suffix: &'a str) -> Self {
        let (mantissa, exponent) = if prefix.is_empty()
            && let Some(i) = digits.find(['e', 'E'])
        {
            let (head, _) = digits.split_at(i);
            digits.split_at(head.strip_suffix('_').unwrap_or(head).len())
        } else {
            (digits, "")
        };
        let (whole, fraction) = mantissa.split_once('.').map_or((mantissa, None), |(w, f)| (w, Some(f)));
        Self {
            prefix,
            whole,
            fraction,
            exponent,
            suffix,
        }
    }

    fn format(self) -> String {
        let mut out = String::from(self.prefix);
        group(&mut out, self.whole, self.prefix, false);
        if let Some(frac) = self.fraction {
            out.push('.');
            group(&mut out, frac, "", true);
        }
        if let Some(i) = self.exponent.find(['e', 'E']) {
            let sign = i + 1 + usize::from(self.exponent.as_bytes().get(i + 1) == Some(&b'-'));
            let (prefix, digits) = self.exponent.split_at(sign);
            out.push_str(prefix);
            group(&mut out, digits, "", false);
        }
        if !self.suffix.is_empty() {
            out.push('_');
            out.push_str(self.suffix);
        }
        out
    }

    fn mistyped(mut self) -> Option<Self> {
        if !self.suffix.is_empty() {
            return None;
        }
        if let Some((exp, bits)) = self.exponent.rsplit_once('_') {
            self.suffix = match bits {
                "32" => "f32",
                "64" => "f64",
                _ => return None,
            };
            self.exponent = exp;
        } else {
            if self.fraction.is_some() || !self.exponent.is_empty() {
                return None;
            }
            let (whole, bits) = self.whole.rsplit_once('_')?;
            let (width, signed, unsigned) = match bits {
                "8" => (8, "i8", "u8"),
                "16" => (16, "i16", "u16"),
                "32" => (32, "i32", "u32"),
                "64" => (64, "i64", "u64"),
                _ => return None,
            };
            let value = integer(
                whole,
                match self.prefix {
                    "0x" => 16,
                    "0o" => 8,
                    "0b" => 2,
                    _ => 10,
                },
            )?;
            if value >= 1u128 << width {
                return None;
            }
            self.whole = whole;
            self.suffix = if value < 1u128 << (width - 1) { signed } else { unsigned };
        }
        Some(self)
    }
}

// Keep the decimal grouping rules for a rounded integral float.
pub(super) fn integral_float(value: f32) -> String {
    Number::new("", &format!("{value:.1}"), "").format()
}

fn group(out: &mut String, text: &str, prefix: &str, fraction: bool) {
    let width = if matches!(prefix, "0x" | "0b") { 4 } else { 3 };
    let digits = text.bytes().filter(|&b| b != b'_');
    let len = digits.clone().count();
    let zeros = if prefix == "0x" {
        len.next_multiple_of(4) - len
    } else {
        0
    };
    for (i, b) in std::iter::repeat_n(b'0', zeros).chain(digits).enumerate() {
        let pos = if fraction { i } else { len + zeros - i };
        if i != 0 && pos.is_multiple_of(width) {
            out.push('_');
        }
        out.push(char::from(b));
    }
}

fn integer(text: &str, radix: u32) -> Option<u128> {
    let mut digits = text
        .bytes()
        .filter(|&b| b != b'_')
        .map(|b| char::from(b).to_digit(radix).map(u128::from));
    let first = digits.next()??;
    digits.try_fold(first, |n, d| n.checked_mul(radix.into())?.checked_add(d?))
}

// A short constant must be a power of two or a low-bit mask. Longer ones can use the bottom nibble as flags.
fn hex_preferred(n: u128) -> bool {
    let high = if n < 0x1000 { n } else { n >> 4 };
    if high.is_power_of_two() || high != 0 && high & high.wrapping_add(1) == 0 {
        return true;
    }
    if n < 0x1000 {
        return false;
    }
    // A full-width or signed mask may also select noncontiguous nibbles. Each step removes four bits.
    let mut mask = n;
    while mask > 15 && matches!(mask & 15, 0 | 15) {
        mask >>= 4;
    }
    matches!(mask, 7 | 15)
}

#[derive(Clone, Copy)]
enum Issue {
    Long,
    Large,
    Uneven,
}

// Integer groups run right to left. Fractional groups run left to right.
// Only the group farthest from the decimal point can be short.
fn groups(text: &str, fraction: bool, check_length: bool) -> Result<Option<usize>, Issue> {
    let mut parts = text.split('_').map(str::len);
    let short = if fraction { parts.next_back() } else { parts.next() }.unwrap_or(0);
    let Some(width) = parts.next() else {
        return if check_length && short > 5 {
            Err(Issue::Long)
        } else {
            Ok(None)
        };
    };
    if short > width || parts.any(|n| n != width) {
        return Err(Issue::Uneven);
    }
    Ok(Some(width))
}

fn grouping(n: Number<'_>, lint_fractions: bool) -> Result<(), Issue> {
    // Clippy permits bit fields and the conventional 8-4-4-4-12 spelling of a UUID.
    if n.prefix == "0b" && n.whole.contains('_')
        || n.prefix == "0x" && n.whole.len() == 36 && n.whole.split('_').map(str::len).eq([8, 4, 4, 4, 12])
    {
        return Ok(());
    }
    let whole = groups(n.whole, false, true)?;
    if n.prefix.is_empty() && whole.is_some_and(|w| w > 4) {
        return Err(Issue::Large);
    }
    if matches!(n.prefix, "0x" | "0o") && n.whole.find('_').is_some_and(|i| i > 5) {
        return Err(Issue::Long);
    }
    if let Some(f) = n.fraction {
        let consistent = match (whole, groups(f, true, lint_fractions)?) {
            (_, Some(b)) if b > 4 => return Err(Issue::Large),
            (Some(a), Some(b)) => a == b,
            (Some(a), None) => f.len() <= a,
            (None, Some(b)) => n.whole.len() <= b,
            (None, None) => true,
        };
        if !consistent {
            return Err(Issue::Uneven);
        }
    }
    Ok(())
}

/// Effective settings for the invoking package. Defaults follow the pinned driver.
#[derive(Clone, Copy, Debug)]
pub struct NumericOptions {
    /// Inclusive lower bound for `literal-representation-threshold`.
    pub threshold: u64,
    /// `unreadable-literal-lint-fractions` controls length alone. Grouping still applies.
    pub lint_fractions: bool,
}

impl Default for NumericOptions {
    fn default() -> Self {
        Self {
            threshold: 16_384,
            lint_fractions: true,
        }
    }
}

/// Compare one validated authored literal with the pinned driver. Skip inactive code and macro expansions.
/// Apply source levels to each match.
/// The callback borrows the spelling. No replacement text is built during the scan.
pub fn numeric_literal<'a>(literal: LiteralExpr<'a>, options: NumericOptions, emit: impl FnMut(NumericMatch<'a>)) {
    spelling(literal.text(), false, options, emit);
}

/// Check one compiler-selected number in an expression or pattern. Exclude the unary minus.
/// Set `expanded` for a token from a local expansion. An authored macro argument can keep its original context.
/// A macro can consume a number as data. Only pass active numeric ranges from this revision.
///
/// # Errors
///
/// Return the input range if it does not identify one complete number, including its suffix.
pub fn numeric_token<'a>(
    tree: &SyntaxTree<'a>,
    range: Range<usize>,
    expanded: bool,
    options: NumericOptions,
    emit: impl FnMut(NumericMatch<'a>),
) -> Result<(), Range<usize>> {
    if !matches!(
        tree.token_kind(&range),
        Some(Kind::Literal(Literal::Integer(_) | Literal::Float))
    ) {
        return Err(range);
    }
    spelling(&tree.source()[range], expanded, options, emit);
    Ok(())
}

pub(super) fn spelling<'a>(
    bytes: &'a [u8],
    expanded: bool,
    options: NumericOptions,
    mut emit: impl FnMut(NumericMatch<'a>),
) {
    // Plain short decimals cannot trigger a spelling check or reach the default threshold.
    if !bytes.first().is_some_and(u8::is_ascii_digit)
        || bytes == b"0"
        || bytes.len() < 5 && options.threshold >= 10_000 && bytes[0] != b'0' && bytes.iter().all(u8::is_ascii_digit)
    {
        return;
    }
    let Ok(text) = str::from_utf8(bytes) else { return };
    let (prefix, digits) = text.split_at(if matches!(bytes, [b'0', b'x' | b'o' | b'b', ..]) {
        2
    } else {
        0
    });
    let suffix_at = digits
        .find(|c| matches!(c, 'u' | 'i') || c == 'f' && prefix.is_empty())
        .unwrap_or(digits.len());
    let (mut body, suffix) = digits.split_at(suffix_at);
    let mut report = |rule, message, change| emit(NumericMatch { rule, message, change });
    if !suffix.is_empty() {
        let tail = body.strip_suffix('_');
        let separated = tail.is_some();
        body = tail.unwrap_or(body);
        let float = suffix.starts_with('f');
        let (rule, message) = match (separated, float) {
            (true, false) => (
                "clippy::separated_literal_suffix",
                "integer type suffix should not be separated by an underscore",
            ),
            (true, true) => (
                "clippy::separated_literal_suffix",
                "float type suffix should not be separated by an underscore",
            ),
            (false, false) => (
                "clippy::unseparated_literal_suffix",
                "integer type suffix should be separated by an underscore",
            ),
            (false, true) => (
                "clippy::unseparated_literal_suffix",
                "float type suffix should be separated by an underscore",
            ),
        };
        report(
            rule,
            message,
            Change::Suffix(text.split_at(prefix.len() + body.len()).0, suffix, separated),
        );
    }
    let n = Number::new(prefix, body, suffix);
    let decimal = prefix.is_empty() && n.fraction.is_none() && n.exponent.is_empty() && !suffix.starts_with('f');
    if decimal && body.starts_with('0') && body.bytes().any(|b| matches!(b, b'1'..=b'9')) {
        report(
            "clippy::zero_prefixed_literal",
            "this is a decimal constant",
            Change::Decimal(text.trim_start_matches(['0', '_'])),
        );
    }
    if prefix == "0x" && body.bytes().any(|b| b.is_ascii_lowercase()) && body.bytes().any(|b| b.is_ascii_uppercase()) {
        report(
            "clippy::mixed_case_hex_literals",
            "inconsistent casing in hexadecimal literal",
            Change::Mixed(body, suffix),
        );
    }
    if let Some(fixed) = n.mistyped() {
        report(
            "clippy::mistyped_literal_suffixes",
            "mistyped literal suffix",
            Change::Group(fixed),
        );
    } else if !expanded && let Err(issue) = grouping(n, options.lint_fractions) {
        let (rule, message) = match issue {
            Issue::Large => ("clippy::large_digit_groups", "digit groups should be smaller"),
            Issue::Long => ("clippy::unreadable_literal", "long literal lacking separators"),
            Issue::Uneven if prefix.is_empty() => (
                "clippy::inconsistent_digit_grouping",
                "digits grouped inconsistently by underscores",
            ),
            Issue::Uneven => (
                "clippy::unusual_byte_groupings",
                "digits of hex, binary or octal literal not in groups of equal size",
            ),
        };
        // A zero exponent can disappear only if the replacement keeps its floating-point type.
        let mut grouped = n;
        if matches!(n.exponent, "e0" | "E0" | "_e0" | "_E0") {
            grouped.exponent = "";
            if n.fraction.is_none() && suffix.is_empty() {
                grouped.fraction = Some("0");
            }
        }
        report(rule, message, Change::Group(grouped));
    }
    if decimal
        && let Some(value) = integer(body, 10)
        && value >= u128::from(options.threshold)
        && hex_preferred(value)
    {
        report(
            "clippy::decimal_literal_representation",
            "integer literal has a better hexadecimal representation",
            Change::Hex(value, suffix),
        );
    }
}
