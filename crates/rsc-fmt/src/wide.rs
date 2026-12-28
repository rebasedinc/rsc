//! Statements that rustfmt gives no layout. It returns their source when a part, such as a name, a literal or a macro
//! call, is too wide in each place. These rules find the place with the fewest columns past the limit.
//!
//! The rules compare the widths of texts in many places. A part that is too wide therefore gets a stand-in with exactly
//! the columns that it has there. The real text returns when the statement is complete.

use crate::comments::{code_rows, has_loose_end, trim_rows};
use crate::engine::Rule;
use crate::shape::{INFINITE, Indent, Shape};
use crate::text::{Text, contains};
use crate::{Cfg, Engine, R};
use alloc::borrow::Cow;
use alloc::vec::Vec;
use rsc_syntax::ast::Id;
use rsc_syntax::{Doc, Edition, Kind, lex};

/// A stand-in is the first byte of the real text, its number in digits, filler, and the last byte.
const FILL: u8 = 0x0F;
const DIGIT: u8 = 0x10;
/// The columns of the shortest stand-in.
const SHORTEST: usize = 8;
/// No part asked for more columns.
const NOTHING: usize = usize::MAX;
/// The cost of a place that a part gets only when no other layout exists.
pub(crate) const LAST: usize = INFINITE / 2;

/// Is the byte a part of a stand-in?
pub(crate) fn is_mark(b: u8) -> bool {
    (FILL..DIGIT + 16).contains(&b)
}

/// The search of one node in one shape.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Wide {
    /// No layout with fewer columns past the limit than this number.
    Next(usize),
    Done(usize, Text),
    Never,
}

impl Wide {
    /// The result of a rule that accepts only rows that fit.
    pub(crate) fn of(r: R) -> Self {
        r.map_or(Self::Never, |t| Self::Done(0, t))
    }

    pub(crate) fn text(self) -> R {
        match self {
            Self::Done(_, t) => Some(t),
            Self::Next(_) | Self::Never => None,
        }
    }
}

/// The spaces and tabs in front of the text of a row, and the text.
pub(crate) fn split_blanks(row: &[u8]) -> (&[u8], &[u8]) {
    let text = row.iter().position(|b| !matches!(b, b' ' | b'\t'));
    row.split_at(text.unwrap_or(row.len()))
}

/// The columns in front of the text of a row. A tab character has the columns of an indentation.
pub(crate) fn blanks(row: &[u8], tab: usize) -> usize {
    let blanks = split_blanks(row).0.iter();
    blanks.map(|b| if *b == b'\t' { tab } else { 1 }).sum()
}

/// Each row of a source, and if it moves with its statement. The first row does not, and a row in a literal or in a
/// documentation comment keeps its bytes.
fn moving_rows(source: &[u8], edition: Edition) -> impl Iterator<Item = (&[u8], bool)> {
    let mut fixed = lex(source, edition)
        .filter(|t| match t.kind {
            Kind::Literal(_) => true,
            Kind::BlockComment(doc) => doc != Doc::None,
            _ => false,
        })
        .map(|t| t.range)
        .peekable();
    let mut at = 0;
    source.split(|b| *b == b'\n').map(move |row| {
        while fixed.next_if(|r| r.end <= at).is_some() {}
        let moves = at > 0 && fixed.peek().is_none_or(|r| r.start >= at);
        at += row.len() + 1;
        (row, moves)
    })
}

/// Write the indentation of a row that moves with its statement from the row `own` to `to`. The blanks of a row can hold
/// tabs. With `hard_tabs`, the blanks behind those of `own` then stay, because they can align a text.
pub(crate) fn shift(out: &mut Vec<u8>, row: &[u8], own: &[u8], to: Indent, cfg: Cfg) {
    let (row, own) = (split_blanks(row).0, split_blanks(own).0);
    match row.strip_prefix(own) {
        Some(rest) if cfg.hard.is_some() && row.contains(&b'\t') => {
            to.push(out, cfg.hard);
            out.extend_from_slice(rest);
        }
        _ => {
            let columns = (blanks(row, cfg.tab) + to.width()).saturating_sub(blanks(own, cfg.tab));
            Indent::of(columns, cfg.hard).push(out, cfg.hard);
        }
    }
}

/// The first byte of a stand-in, the bytes behind its filler and their number. The rules look at the last bytes. The
/// quotes that remain start or end a string if the row does.
fn ends(real: &[u8]) -> (u8, [u8; 2], usize) {
    let plain = |b: u8| if matches!(b, b'"' | b'\'') { b'_' } else { b };
    let (first, last) = (plain(real[0]), real[real.len() - 1]);
    let is_escaped = |i: usize| real[..i].iter().rev().take_while(|b| **b == b'\\').count() % 2 == 1;
    let quotes = (0..real.len()).filter(|i| real[*i] == b'"' && !is_escaped(*i)).count();
    match (quotes % 2 == 1, real.ends_with(b"\"#")) {
        (odd, true) => (if odd { first } else { b'"' }, *b"\"#", 2),
        (true, false) if last != b'"' => (first, [b'"', last], 2),
        (true, false) => (first, [b'"', 0], 1),
        (false, false) => (first, [plain(last), 0], 1),
    }
}

impl<'a> Engine<'a> {
    /// Run a rule that accepts only parts that fit.
    pub(crate) fn strictly<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let old = core::mem::replace(&mut self.relaxed, false);
        let r = f(self);
        self.relaxed = old;
        r
    }

    /// Run a rule with the smallest number of columns past the limit that gives a text. The number is at most the one
    /// of the caller.
    pub(crate) fn least(&mut self, f: impl FnMut(&mut Self) -> R) -> Option<(usize, Text)> {
        if !self.relaxed {
            let mut f = f;
            return f(self).map(|t| (0, t));
        }
        match self.least_from(0, f) {
            Wide::Done(n, t) => Some((n, t)),
            Wide::Next(_) | Wide::Never => None,
        }
    }

    fn least_from(&mut self, mut at: usize, mut f: impl FnMut(&mut Self) -> R) -> Wide {
        let limit = self.allow;
        loop {
            if at > limit {
                self.need = self.need.min(at);
                return Wide::Next(at);
            }
            let need = core::mem::replace(&mut self.need, NOTHING);
            self.allow = at;
            let r = f(self);
            self.allow = limit;
            let next = core::mem::replace(&mut self.need, need);
            match r {
                Some(t) => return Wide::Done(at, t),
                None if next == NOTHING || next <= at => return Wide::Never,
                None => at = next,
            }
        }
    }

    /// Run a rule, and tell whether a larger number of columns past the limit can give it a text.
    pub(crate) fn wants<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> (Option<T>, bool) {
        let need = core::mem::replace(&mut self.need, NOTHING);
        let r = f(self);
        let more = self.relaxed && r.is_none() && self.need != NOTHING;
        self.need = self.need.min(need);
        (r, more)
    }

    /// The text of a node with the fewest columns past the limit. The text of the normal rules wins when it fits.
    pub(crate) fn search(&mut self, id: Id, shape: Shape, flags: u8, rule: Rule<'a>) -> R {
        let from = match self.tables.get(id, shape, flags) {
            Some(Wide::Done(n, t)) if n <= self.allow => return Some(t),
            Some(Wide::Done(n, _)) => {
                self.need = self.need.min(n);
                return None;
            }
            Some(Wide::Never) => return None,
            Some(Wide::Next(n)) => n,
            None => {
                if let Some(t) = self.strictly(|e| e.run(id, shape, rule))
                    && self.fits(t, shape)
                {
                    self.tables.insert(id, shape, flags, Wide::Done(0, t));
                    return Some(t);
                }
                0
            }
        };
        let found = self.least_from(from, |e| {
            if let Some(t) = e.run(id, shape, rule)
                && let Some(t) = e.clip(t, shape)
            {
                return Some(t);
            }
            // The node on one row, or the text that the normal rules accept.
            if let Some((t, _, _)) = e.flat_of(id, rule) {
                return e.clip(t, shape);
            }
            let t = e.strictly(|e| e.run(id, shape, rule))?;
            e.clip(t, shape)
        });
        self.tables.insert(id, shape, flags, found);
        found.text()
    }

    /// Run a rule whose caller measures the first row. rustfmt does not measure each part, so a text of the normal rules
    /// stays also when that row is too wide.
    pub(crate) fn unmeasured(&mut self, mut f: impl FnMut(&mut Self) -> R) -> R {
        if self.relaxed
            && let Some(t) = self.strictly(&mut f)
        {
            return Some(self.clip_rows(t));
        }
        f(self)
    }

    /// The same, and then the rule for one row, when the shape has no room for its parts.
    pub(crate) fn or_one_row(&mut self, shape: Shape, mut f: impl FnMut(&mut Self, Shape) -> R) -> R {
        let t = self.unmeasured(|e| f(e, shape));
        if t.is_some() || !self.relaxed {
            return t;
        }
        let t = self.one_row(f)?;
        self.clip(t, shape)
    }

    /// Run a rule for one row without a limit.
    pub(crate) fn one_row(&mut self, mut f: impl FnMut(&mut Self, Shape) -> R) -> R {
        let (mode, slack) = (core::mem::replace(&mut self.flat_mode, true), self.slack);
        let t = self.strictly(|e| f(e, Shape::indented(INFINITE, Indent::new(0))));
        (self.flat_mode, self.slack) = (mode, slack);
        t
    }

    /// Run a rule for a part that has rows of its own. The caller sees rows that fit, because its choices cannot change
    /// them.
    pub(crate) fn freely(&mut self, mut f: impl FnMut(&mut Self) -> R) -> R {
        self.unmeasured(|e| {
            let (limit, need) = (core::mem::replace(&mut e.allow, INFINITE), e.need);
            let t = e.least(&mut f);
            (e.allow, e.need) = (limit, need);
            t.map(|(_, t)| e.fixed_rows(t))
        })
    }

    /// The rows past their limits: the start, the bytes and the limit of each. With them comes the largest number of
    /// columns past a limit.
    pub(crate) fn wide_rows(&self, t: Text, first: usize, last: usize) -> (Vec<(usize, usize, usize)>, usize) {
        let s = self.buf.get(t);
        let rows: Vec<_> = code_rows(s, self.ast.quoted_marks).collect();
        let (mut wide, mut most) = (Vec::new(), 0);
        for (i, row) in rows.iter().enumerate() {
            let limit = match i {
                0 => first,
                _ if i + 1 == rows.len() => last,
                _ => self.cfg.max,
            };
            let over = self.buf.row_columns(row).saturating_sub(limit);
            if over > 0 {
                most = most.max(over);
                wide.push((row.as_ptr() as usize - s.as_ptr() as usize, row.len(), limit));
            }
        }
        (wide, most)
    }

    /// The text with a stand-in for each row that is too wide. Nothing when a row is too wide by more columns than the
    /// caller allows.
    pub(crate) fn clip(&mut self, t: Text, shape: Shape) -> R {
        self.clip_at(t, shape, 0)
    }

    /// The same for a place that costs more than its columns past the limit.
    pub(crate) fn clip_at(&mut self, t: Text, shape: Shape, cost: usize) -> R {
        if self.fits(t, shape) {
            return Some(t);
        }
        let (wide, over) = self.wide_rows(t, shape.width, self.cfg.max.min(shape.used_width() + shape.width));
        let over = over + cost;
        if over > self.allow {
            self.need = self.need.min(over);
            return None;
        }
        self.stand_in(t, &wide)
    }

    /// The text with a stand-in for each row past the limit, for rows that no choice can change.
    pub(crate) fn clip_rows(&mut self, t: Text) -> Text {
        self.clip_rows_to(t, self.cfg.max)
    }

    /// The same when the rules look for the fewest columns past the limit.
    pub(crate) fn fixed_rows(&mut self, t: Text) -> Text {
        if self.relaxed { self.clip_rows(t) } else { t }
    }

    /// The same with another limit for the last row.
    pub(crate) fn clip_rows_to(&mut self, t: Text, last: usize) -> Text {
        let (wide, _) = self.wide_rows(t, usize::MAX, last);
        if wide.is_empty() {
            t
        } else {
            self.stand_in(t, &wide).unwrap_or(t)
        }
    }

    /// Replace rows: the start, the bytes and the new columns of each.
    fn stand_in(&mut self, t: Text, wide: &[(usize, usize, usize)]) -> R {
        let s = self.buf.get(t);
        let mut out = Vec::with_capacity(s.len());
        let mut at = 0;
        let mut found = Vec::with_capacity(wide.len());
        for (lo, len, limit) in wide {
            let row = &s[*lo..lo + len];
            let lead = split_blanks(row).0.len();
            let room = limit
                .checked_sub(blanks(row, self.cfg.tab))
                .filter(|n| *n >= SHORTEST)?;
            let real = &row[lead..];
            out.extend_from_slice(&s[at..lo + lead]);
            let (first, last, tail) = ends(real);
            let start = out.len();
            out.push(first);
            let mut number = self.clips.len() + found.len();
            loop {
                out.push(DIGIT + number.to_le_bytes()[0] % 16);
                number /= 16;
                if number == 0 {
                    break;
                }
            }
            let end = start + room - tail;
            if out.len() >= end {
                return None;
            }
            out.resize(end, FILL);
            out.extend_from_slice(&last[..tail]);
            found.push(t.skip(lo + lead).prefix(len - lead));
            at = lo + len;
        }
        out.extend_from_slice(&s[at..]);
        self.clips.append(&mut found);
        Some(self.buf.bytes(&out))
    }

    /// The bytes with the real text of each stand-in.
    pub(crate) fn real(&self, t: Text) -> Cow<'_, [u8]> {
        let s = self.buf.get(t);
        if self.clips.is_empty() || !s.iter().any(|b| is_mark(*b)) {
            return s.into();
        }
        let mut out = Vec::with_capacity(2 * s.len());
        self.real_into(s, &mut out);
        out.into()
    }

    fn real_into(&self, s: &[u8], out: &mut Vec<u8>) {
        let mut at = 0;
        while let Some(n) = s[at..].iter().position(|b| is_mark(*b)) {
            let mut end = at + n;
            out.extend_from_slice(&s[at..end - 1]);
            let (mut number, mut unit) = (0, 1);
            while s[end] >= DIGIT {
                number += usize::from(s[end] - DIGIT) * unit;
                unit *= 16;
                end += 1;
            }
            while s[end] == FILL {
                end += 1;
            }
            let real = self.buf.get(self.clips[number]);
            self.real_into(real, out);
            at = end + ends(real).2;
        }
        out.extend_from_slice(&s[at..]);
    }

    /// The same as a text.
    pub(crate) fn expand(&mut self, t: Text) -> Text {
        let Cow::Owned(out) = self.real(t) else { return t };
        self.buf.bytes(&out)
    }

    /// Is a name without room for its open delimiter past the limit in each place? The rows behind it then gain nothing.
    pub(crate) fn is_past(&self, name: Text, shape: Shape) -> bool {
        self.relaxed && !self.flat_mode && {
            let name = self.real(name);
            let row = name.rsplit(|b| *b == b'\n').next().unwrap_or_default();
            let start = if row.len() == name.len() { shape.used_width() } else { 0 };
            start + self.buf.row_columns(row) >= self.cfg.max
        }
    }

    /// The columns past the limit in all rows of a text whose first row starts at `indent`.
    fn past_limit(&self, t: Text, indent: usize) -> usize {
        let rows = self.buf.get(t).split(|b| *b == b'\n').map(|row| row.trim_ascii_end());
        rows.enumerate()
            .map(|(i, row)| (self.buf.row_columns(row) + if i == 0 { indent } else { 0 }).saturating_sub(self.cfg.max))
            .sum()
    }

    /// Does each row of a source start at a multiple of `tab_spaces`?
    fn is_neat(&self, source: Text) -> bool {
        moving_rows(self.buf.get(source), self.edition)
            .all(|(row, moves)| !moves || blanks(row, self.cfg.tab).is_multiple_of(self.cfg.tab))
    }

    /// The source `lo..hi` of a statement that keeps it. All rows move with the statement.
    pub(crate) fn unchanged(&mut self, lo: u32, hi: u32, indent: Indent) -> Text {
        let source = Text::source(lo, hi);
        // rustfmt lays out an outer statement when the rows of this one fit where they are.
        let fits = self.measured && !self.kept_by_rustfmt && self.past_limit(source, indent.width()) == 0;
        let own = (!fits).then(|| self.ast.row_front(lo));
        self.moved_rows(lo, hi, own, indent)
    }

    /// The source `lo..hi` with its rows moved from the column of `own` to `indent`. They lose the spaces at their ends, but
    /// a row in a literal or in a documentation comment keeps its bytes. A directive can protect the rows.
    pub(crate) fn moved_rows(&mut self, lo: u32, hi: u32, own: Option<&[u8]>, indent: Indent) -> Text {
        let s = self.ast.text(lo, hi);
        if !s.contains(&b'\n') || !self.skip_macros.is_empty() || contains(s, b"rustfmt") {
            return Text::source(lo, hi);
        }
        let is_there =
            |own| blanks(own, self.cfg.tab) == indent.width() && self.cfg.hard.is_none() && !s.contains(&b'\t');
        let Some(own) = own.filter(|own| !is_there(own)) else {
            return if has_loose_end(s) {
                self.buf.bytes(&trim_rows(s))
            } else {
                Text::source(lo, hi)
            };
        };
        let mut out = Vec::with_capacity(s.len() + 64);
        for (i, (row, moves)) in moving_rows(s, self.edition).enumerate() {
            if i > 0 {
                out.push(b'\n');
            }
            if !moves {
                out.extend_from_slice(row);
            } else if !row.trim_ascii().is_empty() {
                shift(&mut out, row, own, indent, self.cfg);
                out.extend_from_slice(row.trim_ascii_start());
            }
        }
        self.buf.bytes(&if has_loose_end(&out) { trim_rows(&out) } else { out })
    }

    /// Run a rule that counts as rustfmt does.
    fn normally(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let outer = (self.counts_all, self.relaxed);
        (self.counts_all, self.relaxed) = (false, false);
        let t = f(self);
        (self.counts_all, self.relaxed) = outer;
        t
    }

    /// The layout of a part `lo..hi` with its own rows. The rule gets a number of columns that it must leave free.
    ///
    /// When rustfmt has no layout, the part gets the one of the same part with a shorter string or name. So the length of
    /// one string moves no other row.
    pub(crate) fn own_rows(&mut self, lo: u32, hi: u32, indent: Indent, mut f: impl FnMut(&mut Self, usize) -> R) -> R {
        let normal = self.normally(|e| f(e, 0));
        let stays = normal.is_some_and(|t| !self.kept_by_rustfmt || self.past_limit(t, indent.width()) == 0);
        if stays || self.in_definition || self.flat_mode || self.has_marks {
            return normal;
        }
        let source = self.unchanged(lo, hi, indent);
        let indent = indent.width();
        let outer = (
            self.kept_by_rustfmt,
            self.counts_all,
            self.relaxed,
            self.allow,
            self.need,
        );
        (self.kept_by_rustfmt, self.counts_all, self.relaxed) = (true, true, false);
        // rustfmt can measure a part from the indentation of its parent, or without the semicolon behind it. A layout
        // for a few columns less then fits.
        let fitting = (0..=4).find_map(|free| f(self, free).filter(|t| self.past_limit(*t, indent) == 0));
        let mut t = fitting.or(normal);
        if t.is_none() {
            (self.relaxed, self.allow, self.need) = (true, INFINITE, NOTHING);
            t = self.least(|e| f(e, 0)).map(|t| t.1);
        }
        (
            self.kept_by_rustfmt,
            self.counts_all,
            self.relaxed,
            self.allow,
            self.need,
        ) = outer;
        let t = self.expand(t?);
        // A neat source that fits is better than a layout that cannot fit. rustfmt also lays out the statement around a
        // source that fits.
        let keeps =
            !self.kept_by_rustfmt && self.past_limit(source, indent) == 0 && (self.measured || self.is_neat(source));
        (!keeps || self.past_limit(t, indent) == 0).then_some(t)
    }
}
