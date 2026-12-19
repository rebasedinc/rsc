//! A bounded TOML 1.0 reader for tool configuration files such as `clippy.toml`.
//! It keeps the byte range of each key and value. It reads no date or time, which no configuration key accepts.
//! Each problem names its range, and the reader continues at the next line, so one pass reports each problem.

use std::ops::Range;

/// The largest file that the reader accepts.
pub const MAX_BYTES: usize = 1 << 20;
/// The deepest nesting of arrays and inline tables.
const MAX_DEPTH: usize = 64;

/// A TOML value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// A basic or literal string after its escapes.
    String(String),
    /// A decimal, hexadecimal, octal or binary integer.
    Integer(i64),
    /// A float, also `inf` and `nan`.
    Float(f64),
    /// `true` or `false`.
    Boolean(bool),
    /// An array of values.
    Array(Vec<Item>),
    /// An inline table or a table that a header or a dotted key opens.
    Table(Table),
}

/// A value with the byte range of its text.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// The value.
    pub value: Value,
    /// The byte range of the value text.
    pub range: Range<usize>,
}

/// One key of a table with the range of the key and its value.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The last part of the key.
    pub key: String,
    /// The byte range of the whole key text.
    pub range: Range<usize>,
    /// The value.
    pub item: Item,
}

/// The entries of a table in source order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    /// The entries in source order.
    pub entries: Vec<Entry>,
}

impl Table {
    /// The entry with this key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.key == key)
    }
}

/// A defect of the text and its byte range.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Problem {
    /// The byte range of the defect.
    pub range: Range<usize>,
    /// What is wrong.
    pub message: String,
}

/// Read a document. The table holds each value that the reader could read.
#[must_use]
pub fn parse(text: &str) -> (Table, Vec<Problem>) {
    let mut reader = Reader {
        text,
        at: 0,
        problems: Vec::new(),
    };
    let mut root = Table::default();
    if text.len() > MAX_BYTES {
        reader.fail(0..0, "the file is larger than 1 MiB");
        return (root, reader.problems);
    }
    // The path of the current table header and the paths that headers defined.
    let mut path: Vec<String> = Vec::new();
    let mut headers: Vec<Vec<String>> = Vec::new();
    loop {
        reader.blank();
        let Some(first) = reader.peek() else { break };
        let line = reader.at;
        if first == b'[' {
            let array = reader.rest().starts_with("[[");
            let close = if array { "]]" } else { "]" };
            reader.at += close.len();
            reader.spaces();
            let Some((key, range)) = reader.key() else {
                reader.skip(line, "expected a table name");
                continue;
            };
            reader.spaces();
            if !reader.rest().starts_with(close) {
                reader.skip(line, format!("expected `{close}`"));
                continue;
            }
            reader.at += close.len();
            if !reader.end_line() {
                continue;
            }
            if array {
                reader.append(&mut root, &key, range);
            } else if headers.contains(&key) {
                reader.fail(range, format!("duplicate table `{}`", key.join(".")));
            } else {
                headers.push(key.clone());
                let mut table = Some(&mut root);
                for part in &key {
                    table = table.and_then(|t| reader.child(t, part, range.clone()));
                }
            }
            path = key;
            continue;
        }
        let Some((key, range)) = reader.key() else {
            reader.skip(line, "expected a key");
            continue;
        };
        reader.spaces();
        if !reader.eat(b'=') {
            reader.skip(line, "expected `=` after the key");
            continue;
        }
        reader.spaces();
        let Some(item) = reader.item(0) else {
            reader.skip_line();
            continue;
        };
        if !reader.end_line() {
            continue;
        }
        let mut table = Some(&mut root);
        for part in &path {
            table = table.and_then(|t| reader.child(t, part, range.clone()));
        }
        if let Some(table) = table {
            reader.insert(table, &key, range, item);
        }
    }
    (root, reader.problems)
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
    problems: Vec<Problem>,
}

// A character of a bare key.
fn bare(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')
}

impl<'a> Reader<'a> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn rest(&self) -> &'a str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn eat(&mut self, c: u8) -> bool {
        let found = self.peek() == Some(c);
        self.at += usize::from(found);
        found
    }

    fn fail(&mut self, range: Range<usize>, message: impl Into<String>) {
        self.problems.push(Problem {
            range,
            message: message.into(),
        });
    }

    // Report a problem from `start` to the end of its line and continue on the next line.
    fn skip(&mut self, start: usize, message: impl Into<String>) {
        self.skip_line();
        self.fail(start..self.at, message);
    }

    fn skip_line(&mut self) {
        while !matches!(self.peek(), None | Some(b'\n')) {
            self.at += 1;
        }
    }

    fn spaces(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.at += 1;
        }
    }

    fn comment(&mut self) {
        if self.peek() == Some(b'#') {
            while !matches!(self.peek(), None | Some(b'\n' | b'\r')) {
                self.at += 1;
            }
        }
    }

    fn newline(&mut self) -> bool {
        if self.rest().starts_with("\r\n") {
            self.at += 2;
            true
        } else {
            self.eat(b'\n')
        }
    }

    // Skip spaces, comments and line breaks.
    fn blank(&mut self) {
        loop {
            self.spaces();
            self.comment();
            if !self.newline() {
                break;
            }
        }
    }

    // The end of a line: spaces, a comment, then a line break or the end of the text.
    fn end_line(&mut self) -> bool {
        self.spaces();
        self.comment();
        if self.peek().is_none() || self.newline() {
            return true;
        }
        let start = self.at;
        self.skip(start, "expected the end of the line");
        false
    }

    // A dotted key and the range of its text.
    fn key(&mut self) -> Option<(Vec<String>, Range<usize>)> {
        let start = self.at;
        let mut parts = Vec::new();
        let mut end;
        loop {
            self.spaces();
            let part_start = self.at;
            let part = match self.peek()? {
                b'"' | b'\'' => {
                    let quote = self.peek()?;
                    if self.rest().starts_with(if quote == b'"' { "\"\"\"" } else { "'''" }) {
                        return None;
                    }
                    self.string()?
                }
                c if bare(c) => {
                    while self.peek().is_some_and(bare) {
                        self.at += 1;
                    }
                    self.text.get(part_start..self.at)?.to_owned()
                }
                _ => return None,
            };
            parts.push(part);
            end = self.at;
            self.spaces();
            if !self.eat(b'.') {
                break;
            }
        }
        self.at = end;
        Some((parts, start..end))
    }

    fn item(&mut self, depth: usize) -> Option<Item> {
        let start = self.at;
        if depth > MAX_DEPTH {
            self.fail(start..start, "the value is nested too deeply");
            return None;
        }
        let value = match self.peek() {
            Some(b'"' | b'\'') => Value::String(self.string()?),
            Some(b'[') => self.array(depth)?,
            Some(b'{') => self.inline(depth)?,
            _ => self.scalar()?,
        };
        Some(Item {
            value,
            range: start..self.at,
        })
    }

    fn array(&mut self, depth: usize) -> Option<Value> {
        let start = self.at;
        self.at += 1;
        let mut items = Vec::new();
        loop {
            self.blank();
            if self.eat(b']') {
                return Some(Value::Array(items));
            }
            if self.peek().is_none() {
                self.fail(start..self.at, "the array has no `]`");
                return None;
            }
            items.push(self.item(depth + 1)?);
            self.blank();
            if self.eat(b']') {
                return Some(Value::Array(items));
            }
            if !self.eat(b',') {
                self.fail(self.at..self.at, "expected `,` or `]`");
                return None;
            }
        }
    }

    fn inline(&mut self, depth: usize) -> Option<Value> {
        self.at += 1;
        let mut table = Table::default();
        self.spaces();
        if self.eat(b'}') {
            return Some(Value::Table(table));
        }
        loop {
            self.spaces();
            let Some((key, range)) = self.key() else {
                self.fail(self.at..self.at, "expected a key");
                return None;
            };
            self.spaces();
            if !self.eat(b'=') {
                self.fail(self.at..self.at, "expected `=` after the key");
                return None;
            }
            self.spaces();
            let item = self.item(depth + 1)?;
            self.insert(&mut table, &key, range, item);
            self.spaces();
            if self.eat(b'}') {
                return Some(Value::Table(table));
            }
            if !self.eat(b',') {
                self.fail(self.at..self.at, "expected `,` or `}`");
                return None;
            }
        }
    }

    // A boolean, an integer or a float.
    fn scalar(&mut self) -> Option<Value> {
        let start = self.at;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'+' | b'-' | b'.' | b':'))
        {
            self.at += 1;
        }
        let word = self.text.get(start..self.at)?;
        let value = match word {
            "true" => Some(Value::Boolean(true)),
            "false" => Some(Value::Boolean(false)),
            "inf" | "+inf" => Some(Value::Float(f64::INFINITY)),
            "-inf" => Some(Value::Float(f64::NEG_INFINITY)),
            "nan" | "+nan" | "-nan" => Some(Value::Float(f64::NAN)),
            _ => integer(word)
                .map(Value::Integer)
                .or_else(|| float(word).map(Value::Float)),
        };
        if value.is_none() {
            let message = if word.contains(':') || word.matches('-').count() > 1 {
                "a date or a time is no configuration value"
            } else {
                "expected a value"
            };
            self.fail(start..self.at.max(start + 1).min(self.text.len()), message);
        }
        value
    }

    // A basic or literal string, on one line or on several.
    fn string(&mut self) -> Option<String> {
        let start = self.at;
        let quote = self.peek()?;
        let delimiter = if quote == b'"' { "\"\"\"" } else { "'''" };
        let multi = self.rest().starts_with(delimiter);
        self.at += if multi { 3 } else { 1 };
        if multi {
            // A line break right after the delimiter is not part of the string.
            self.newline();
        }
        let mut value = String::new();
        loop {
            let Some(c) = self.rest().chars().next() else {
                self.fail(start..self.at, "the string has no end");
                return None;
            };
            if c == char::from(quote) {
                if !multi {
                    self.at += 1;
                    return Some(value);
                }
                let run = self.rest().bytes().take_while(|b| *b == quote).count();
                if run >= 3 {
                    // Up to two quotes before the delimiter belong to the string.
                    for _ in 0..(run - 3).min(2) {
                        value.push(c);
                    }
                    self.at += run.min(5);
                    return Some(value);
                }
                value.push(c);
                self.at += 1;
                continue;
            }
            if c == '\n' || c == '\r' && self.rest().starts_with("\r\n") {
                if !multi {
                    self.fail(start..self.at, "the string has no end on its line");
                    return None;
                }
                self.newline();
                value.push('\n');
                continue;
            }
            if c.is_control() && c != '\t' {
                self.fail(self.at..self.at + c.len_utf8(), "a control character needs an escape");
                self.at += c.len_utf8();
                continue;
            }
            if c == '\\' && quote == b'"' {
                self.escape(multi, &mut value)?;
                continue;
            }
            value.push(c);
            self.at += c.len_utf8();
        }
    }

    fn escape(&mut self, multi: bool, value: &mut String) -> Option<()> {
        let start = self.at;
        self.at += 1;
        let c = self.rest().chars().next()?;
        self.at += c.len_utf8();
        let simple = match c {
            'b' => Some('\u{8}'),
            't' => Some('\t'),
            'n' => Some('\n'),
            'f' => Some('\u{c}'),
            'r' => Some('\r'),
            '"' => Some('"'),
            '\\' => Some('\\'),
            _ => None,
        };
        if let Some(simple) = simple {
            value.push(simple);
            return Some(());
        }
        if c == 'u' || c == 'U' {
            let width = if c == 'u' { 4 } else { 8 };
            let digits = self.rest().get(..width).unwrap_or_default();
            match u32::from_str_radix(digits, 16).ok().and_then(char::from_u32) {
                Some(code) if digits.len() == width => value.push(code),
                _ => self.fail(
                    start..self.at + digits.len(),
                    "the escape names no Unicode scalar value",
                ),
            }
            self.at += digits.len();
            return Some(());
        }
        // In a string on several lines, a backslash at the end of a line removes the line break and the spaces.
        if multi && (c == ' ' || c == '\t' || c == '\n' || c == '\r') {
            self.at -= c.len_utf8();
            self.spaces();
            if self.newline() {
                self.blank_lines();
                return Some(());
            }
        }
        self.fail(start..self.at, "unknown escape");
        Some(())
    }

    fn blank_lines(&mut self) {
        loop {
            self.spaces();
            if !self.newline() {
                break;
            }
        }
    }

    // The table under `key` in `table`, which a header or a dotted key opens. An array of tables gives its last table.
    fn child<'t>(&mut self, table: &'t mut Table, key: &str, range: Range<usize>) -> Option<&'t mut Table> {
        let at = match table.entries.iter().position(|e| e.key == key) {
            Some(at) => at,
            None => {
                table.entries.push(Entry {
                    key: key.to_owned(),
                    range: range.clone(),
                    item: Item {
                        value: Value::Table(Table::default()),
                        range: range.clone(),
                    },
                });
                table.entries.len() - 1
            }
        };
        let entry = table.entries.get_mut(at)?;
        match &mut entry.item.value {
            Value::Table(child) => Some(child),
            Value::Array(items) => match items.last_mut().map(|i| &mut i.value) {
                Some(Value::Table(child)) => Some(child),
                _ => {
                    self.fail(range, format!("`{key}` is no table"));
                    None
                }
            },
            _ => {
                self.fail(range, format!("`{key}` is no table"));
                None
            }
        }
    }

    // Add a table to the array of tables under `key`.
    fn append(&mut self, root: &mut Table, key: &[String], range: Range<usize>) {
        let Some((last, parents)) = key.split_last() else {
            return;
        };
        let mut table = Some(root);
        for part in parents {
            table = table.and_then(|t| self.child(t, part, range.clone()));
        }
        let Some(table) = table else { return };
        let item = Item {
            value: Value::Table(Table::default()),
            range: range.clone(),
        };
        match table.entries.iter_mut().find(|e| e.key == *last) {
            Some(Entry {
                item: Item {
                    value: Value::Array(items),
                    ..
                },
                ..
            }) => items.push(item),
            Some(_) => self.fail(range, format!("`{last}` is no array of tables")),
            None => table.entries.push(Entry {
                key: last.clone(),
                range: range.clone(),
                item: Item {
                    value: Value::Array(vec![item]),
                    range,
                },
            }),
        }
    }

    fn insert(&mut self, table: &mut Table, key: &[String], range: Range<usize>, item: Item) {
        let Some((last, parents)) = key.split_last() else {
            return;
        };
        let mut current = Some(table);
        for part in parents {
            current = current.and_then(|t| self.child(t, part, range.clone()));
        }
        let Some(current) = current else { return };
        if current.get(last).is_some() {
            self.fail(range, format!("duplicate key `{last}`"));
            return;
        }
        current.entries.push(Entry {
            key: last.clone(),
            range,
            item,
        });
    }
}

// A decimal, hexadecimal, octal or binary integer. An underscore stands between two digits.
fn integer(word: &str) -> Option<i64> {
    let (radix, digits, sign) = if let Some(rest) = word.strip_prefix("0x") {
        (16, rest, 1)
    } else if let Some(rest) = word.strip_prefix("0o") {
        (8, rest, 1)
    } else if let Some(rest) = word.strip_prefix("0b") {
        (2, rest, 1)
    } else if let Some(rest) = word.strip_prefix('-') {
        (10, rest, -1)
    } else {
        (10, word.strip_prefix('+').unwrap_or(word), 1)
    };
    let valid = !digits.is_empty()
        && !digits.starts_with('_')
        && !digits.ends_with('_')
        && !digits.contains("__")
        && digits.chars().all(|c| c == '_' || c.is_digit(radix))
        && !(radix == 10 && digits.len() > 1 && digits.starts_with('0'));
    if !valid {
        return None;
    }
    let value = i64::from_str_radix(&digits.replace('_', ""), radix).ok()?;
    value.checked_mul(sign)
}

// A float with digits on both sides of its point and an optional exponent.
fn float(word: &str) -> Option<f64> {
    if word.starts_with('_') || word.ends_with('_') || word.contains("__") {
        return None;
    }
    let clean = word.replace('_', "");
    let body = clean.trim_start_matches(['+', '-']);
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(at) => (body.get(..at)?, Some(body.get(at + 1..)?)),
        None => (body, None),
    };
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let mantissa_ok = match mantissa.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(mantissa),
    };
    let exponent_ok = exponent.is_none_or(|e| digits(e.trim_start_matches(['+', '-'])));
    // A float needs a fraction or an exponent. Without both it is an integer.
    let fractional = mantissa.contains('.') || exponent.is_some();
    if !mantissa_ok || !exponent_ok || !fractional {
        return None;
    }
    clean.parse().ok()
}
