//! The pinned rules on the spelling of a literal. An integer token can have a float suffix.

use super::*;

pub(super) const ROWS: &[Row] = &[
    Row("octal_escapes", Check::Node(&[Form::Literal], octal)),
    Row(
        "needless_raw_string_hashes needless_raw_strings",
        Check::Node(&[Form::Literal], raw),
    ),
    Row(
        "decimal_literal_representation inconsistent_digit_grouping large_digit_groups mistyped_literal_suffixes \
         mixed_case_hex_literals separated_literal_suffix unreadable_literal unseparated_literal_suffix \
         unusual_byte_groupings zero_prefixed_literal",
        Check::Node(&[Form::Literal], number),
    ),
];

// `\012` is a null and two digits. A decoded string loses that spelling, so the rule reads the token.
fn octal<'a>(_: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let text = src(n);
    if !text.starts_with('"') && !text.starts_with("b\"") {
        return;
    }
    let mut bytes = text.bytes().enumerate();
    while let Some((at, _)) = bytes.find(|(_, b)| *b == b'\\') {
        // The byte after a backslash is no backslash of its own.
        if bytes.next().is_none_or(|(_, b)| b != b'0') {
            continue;
        }
        let rest = text.get(at + 2..).unwrap_or_default();
        let width = rest.bytes().take(2).take_while(|b| matches!(b, b'0'..=b'7')).count();
        let digits = rest.get(..width).unwrap_or_default();
        if let Ok(value) = u8::from_str_radix(digits, 8) {
            let start = n.range().start + at;
            let span = start..start + 2 + width;
            let choices = [format!(r"\x{value:02x}"), format!(r"\x00{digits}")];
            out.add(
                "clippy::octal_escapes",
                "octal-looking escape in a literal",
                span.clone(),
            )
            .alternatives(REVIEW, choices.map(|text| (span.clone(), text)).to_vec());
        }
    }
}

fn raw<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let text = src(n);
    let Some(tail) = text.trim_start_matches(['b', 'c']).strip_prefix('r') else {
        return;
    };
    let hashes = tail.len() - tail.trim_start_matches('#').len();
    let (marks, quoted) = tail.split_at(hashes);
    let body = quoted.strip_prefix('"').and_then(|t| t.strip_suffix(marks));
    let Some(body) = body.and_then(|t| t.strip_suffix('"')) else {
        return;
    };
    // Each quote can end the literal with the hashes after it.
    let ends = body
        .split('"')
        .skip(1)
        .map(|part| 1 + part.len() - part.trim_start_matches('#').len());
    let one = cx.config.boolean("allow-one-hash-in-raw-strings") == Some(true);
    let required = ends.max().unwrap_or(0).max(usize::from(one));
    let Span { start, end } = n.range();
    let open = end - tail.len();
    // Where this rule is off, the driver still reports the hashes.
    let plain = !body.contains(['\\', '"']) && cx.on("clippy::needless_raw_strings", start);
    let (rule, message, opening, closing) = if plain {
        let opening = open - 1..open + hashes;
        (
            "clippy::needless_raw_strings",
            "unnecessary raw string literal",
            opening,
            end - hashes..end,
        )
    } else if required < hashes {
        (
            "clippy::needless_raw_string_hashes",
            "unnecessary hashes around raw string literal",
            open + required..open + hashes,
            end - hashes..end - required,
        )
    } else {
        return;
    };
    let parts = [opening, closing].into_iter().filter(|r| !r.is_empty());
    out.add(rule, message, start..end)
        .parts(MACHINE, parts.map(|r| (r, String::new())).collect());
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
            let radix = match self.prefix {
                "0x" => 16,
                "0o" => 8,
                "0b" => 2,
                _ => 10,
            };
            let value = value(whole, radix)?;
            if value >= 1u128 << width {
                return None;
            }
            self.whole = whole;
            self.suffix = if value < 1u128 << (width - 1) { signed } else { unsigned };
        }
        Some(self)
    }
}

/// The text of a rounded float, in groups of three digits.
pub(super) fn integral_float(value: f32) -> String {
    Number::new("", &format!("{value:.1}"), "").format()
}

fn group(out: &mut String, text: &str, prefix: &str, fraction: bool) {
    let width = if matches!(prefix, "0x" | "0b") { 4 } else { 3 };
    let digits = text.chars().filter(|c| *c != '_');
    let len = digits.clone().count();
    let zeros = if prefix == "0x" {
        len.next_multiple_of(4) - len
    } else {
        0
    };
    for (i, c) in std::iter::repeat_n('0', zeros).chain(digits).enumerate() {
        let pos = if fraction { i } else { len + zeros - i };
        if i != 0 && pos.is_multiple_of(width) {
            out.push('_');
        }
        out.push(c);
    }
}

fn value(text: &str, radix: u32) -> Option<u128> {
    u128::from_str_radix(&text.replace('_', ""), radix).ok()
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
fn groups(cx: &Cx<'_>, text: &str, fraction: bool) -> Result<Option<usize>, Issue> {
    let mut parts = text.split('_').map(str::len);
    let short = if fraction { parts.next_back() } else { parts.next() }.unwrap_or(0);
    let Some(width) = parts.next() else {
        let read = || !fraction || cx.config.boolean("unreadable-literal-lint-fractions") != Some(false);
        return if short > 5 && read() {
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

fn grouping(cx: &Cx<'_>, n: Number<'_>) -> Result<(), Issue> {
    // Clippy permits bit fields and the conventional 8-4-4-4-12 spelling of a UUID.
    if n.prefix == "0b" && n.whole.contains('_')
        || n.prefix == "0x" && n.whole.len() == 36 && n.whole.split('_').map(str::len).eq([8, 4, 4, 4, 12])
    {
        return Ok(());
    }
    let whole = groups(cx, n.whole, false)?;
    if n.prefix.is_empty() && whole.is_some_and(|w| w > 4) {
        return Err(Issue::Large);
    }
    if matches!(n.prefix, "0x" | "0o") && n.whole.find('_').is_some_and(|i| i > 5) {
        return Err(Issue::Long);
    }
    if let Some(f) = n.fraction {
        let consistent = match (whole, groups(cx, f, true)?) {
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

fn number<'a>(cx: &Cx<'a>, n: Node<'a>, out: &mut Output) {
    let text = src(n);
    // A plain decimal of a few digits gives no finding below the default threshold.
    let threshold = "literal-representation-threshold";
    let short = text.len() < 5 && text.bytes().all(|b| b.is_ascii_digit()) && !text.starts_with('0');
    if !text.starts_with(|c: char| c.is_ascii_digit()) || text == "0" || short && !cx.config.sets(threshold) {
        return;
    }
    let based = ["0x", "0o", "0b"].iter().any(|p| text.starts_with(p));
    let (prefix, digits) = text.split_at(if based { 2 } else { 0 });
    let suffix = digits.find(|c| matches!(c, 'u' | 'i') || c == 'f' && prefix.is_empty());
    let (mut body, suffix) = digits.split_at(suffix.unwrap_or(digits.len()));
    if !suffix.is_empty() {
        let kind = if suffix.starts_with('f') { "float" } else { "integer" };
        let (rule, verb, join) = if let Some(head) = body.strip_suffix('_') {
            body = head;
            ("clippy::separated_literal_suffix", "should not", "")
        } else {
            ("clippy::unseparated_literal_suffix", "should", "_")
        };
        let message = format!("{kind} type suffix {verb} be separated by an underscore");
        out.add(rule, message, n.range())
            .replace(MACHINE, format!("{prefix}{body}{join}{suffix}"));
    }
    let number = Number::new(prefix, body, suffix);
    let float = number.fraction.is_some() || !number.exponent.is_empty() || suffix.starts_with('f');
    let decimal = prefix.is_empty() && !float;
    if decimal && body.starts_with('0') && body.contains(|c| matches!(c, '1'..='9')) {
        let digits = text.trim_start_matches(['0', '_']);
        let mut choices = vec![(n.range(), digits.to_owned())];
        if !digits.contains(['8', '9']) {
            choices.push((n.range(), format!("0o{digits}")));
        }
        out.add("clippy::zero_prefixed_literal", "this is a decimal constant", n.range())
            .alternatives(REVIEW, choices);
    }
    if prefix == "0x"
        && body.contains(|c: char| c.is_ascii_lowercase())
        && body.contains(|c: char| c.is_ascii_uppercase())
    {
        out.add(
            "clippy::mixed_case_hex_literals",
            "inconsistent casing in hexadecimal literal",
            n.range(),
        );
    }
    if let Some(fixed) = number.mistyped() {
        out.add(
            "clippy::mistyped_literal_suffixes",
            "mistyped literal suffix",
            n.range(),
        )
        .replace(REVIEW, fixed.format());
    } else if let Err(issue) = grouping(cx, number) {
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
        let mut grouped = number;
        if matches!(number.exponent, "e0" | "E0" | "_e0" | "_E0") {
            grouped.exponent = "";
            if number.fraction.is_none() && suffix.is_empty() {
                grouped.fraction = Some("0");
            }
        }
        out.add(rule, message, n.range()).replace(REVIEW, grouped.format());
    }
    if decimal
        && let Some(value) = value(body, 10)
        && hex_preferred(value)
        && value >= cx.limit(threshold) as u128
    {
        out.add(
            "clippy::decimal_literal_representation",
            "integer literal has a better hexadecimal representation",
            n.range(),
        )
        .replace(REVIEW, Number::new("0x", &format!("{value:X}"), suffix).format());
    }
}
