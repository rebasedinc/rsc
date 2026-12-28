//! Lists: their items with comments, the choice of rows and the text.

pub(crate) use crate::TrailingComma as Trailing;
use crate::comments::{block_end, first_width, rows};
use crate::shape::{Indent, Shape};
use crate::text::{P, Text, last_line, pos};
use crate::{Engine, R};
use alloc::vec::Vec;

/// One item of a list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Item {
    /// The comment in front of the item.
    pub(crate) pre: Text,
    /// The comment in front of the item ends on the row of the item.
    pub(crate) same_line: bool,
    /// The item, or nothing when it has no layout.
    pub(crate) text: R,
    /// The comment behind the item. It can start with a line end.
    pub(crate) post: Text,
    /// The place of the separator in `post` when it has comments on both sides of the separator.
    pub(crate) split: usize,
    /// A blank row stands in front of `post`.
    pub(crate) gap: bool,
    /// A blank row follows.
    pub(crate) blank: bool,
}

impl Item {
    pub(crate) fn new(text: R) -> Self {
        Self {
            pre: Text::EMPTY,
            same_line: false,
            text,
            post: Text::EMPTY,
            split: 0,
            gap: false,
            blank: false,
        }
    }

    pub(crate) fn has_comment(&self) -> bool {
        !self.pre.is_empty() || !self.post.is_empty()
    }
}

/// How the items use rows.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Tactic {
    Horizontal,
    Vertical,
    Mixed,
    /// A format macro with this number of arguments in front of the format string.
    Special(usize),
}

/// The wish of the rule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Wish {
    /// One row, or one row for each item.
    HorizontalVertical,
    /// The same with a limit for the one row.
    Limited(usize),
    /// Fill the rows.
    Mixed,
    /// One row for each item.
    Vertical,
    /// One row.
    Horizontal,
}

/// The settings of `write_list`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Format {
    pub(crate) tactic: Tactic,
    pub(crate) sep: &'static str,
    pub(crate) trailing: Trailing,
    pub(crate) ends_with_newline: bool,
    pub(crate) preserve_newline: bool,
    /// The comments behind the items of successive rows start at one column.
    pub(crate) align: bool,
    /// The list has an import with its own list. Such an import, and one with a path, has its own row.
    pub(crate) nested: bool,
    pub(crate) shape: Shape,
}

impl Format {
    pub(crate) fn new(shape: Shape, tactic: Tactic) -> Self {
        Self {
            tactic,
            sep: ",",
            trailing: Trailing::Never,
            ends_with_newline: true,
            preserve_newline: false,
            align: true,
            nested: false,
            shape,
        }
    }

    pub(crate) fn needs_trailing(&self) -> bool {
        match self.trailing {
            Trailing::Always => true,
            Trailing::Never => false,
            Trailing::Vertical => self.tactic == Tactic::Vertical,
        }
    }
}

fn find(s: &[u8], what: &[u8]) -> Option<usize> {
    s.windows(what.len()).position(|w| w == what)
}

/// The first `sep` outside comments.
pub(crate) fn find_uncommented(s: &[u8], sep: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with(b"//") {
            i += s[i..].iter().position(|b| *b == b'\n').unwrap_or(s.len() - i);
        } else if s[i..].starts_with(b"/*") {
            i += block_end(&s[i..]);
        } else if s[i..].starts_with(sep) {
            return Some(i);
        } else {
            i += 1;
        }
    }
    None
}

/// Does the last row end in a line comment? A token behind it is lost.
pub(crate) fn ends_in_line_comment(s: &[u8]) -> bool {
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with(b"//") {
            match s[i..].iter().position(|b| *b == b'\n') {
                Some(n) => i += n,
                None => return true,
            }
        } else if s[i..].starts_with(b"/*") {
            i += block_end(&s[i..]);
        } else {
            i += 1;
        }
    }
    false
}

fn comment_end(post: &[u8], sep: &[u8], term: &[u8], last: bool) -> usize {
    if last {
        // rustfmt finds an empty terminator in front of the comment and loses the comment.
        let end = if term.is_empty() {
            None
        } else {
            find_uncommented(post, term)
        };
        return end.unwrap_or(post.len());
    }
    let mut block = find(post, b"/*");
    if let Some(i) = block {
        match post.iter().position(|b| *b == b'/') {
            Some(j) if j < i => block = None,
            _ if post[..i].ends_with(b"/") => block = None,
            _ => {}
        }
    }
    let newline = post.iter().position(|b| *b == b'\n');
    if let Some(at) = find_uncommented(post, sep) {
        match (block, newline) {
            (Some(i), None) if i > at => at + 1,
            (Some(i), None) => (block_end(&post[i..]) + i).max(at + 1),
            (Some(i), Some(j)) if i < j => (block_end(&post[i..]) + i).max(at + 1),
            (_, Some(j)) if j > at => j + 1,
            _ => post.len(),
        }
    } else {
        newline.map_or(0, |n| n + 1)
    }
}

fn blank_follows(post: &[u8], end: usize) -> bool {
    if post.is_empty() || end == 0 {
        return false;
    }
    let mut last = end - 1;
    while last > 0 && post[last] & 0xC0 == 0x80 {
        last -= 1;
    }
    let s = &post[last..];
    let s = &s[s.iter().position(|b| *b == b'\n').unwrap_or(s.len())..];
    let n = s.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(s.len());
    s[..n].iter().filter(|b| **b == b'\n').count() > 1
}

fn trim_blanks(mut lo: usize, mut hi: usize, s: &[u8]) -> (usize, usize) {
    while lo < hi && matches!(s[lo], b' ' | b'\t') {
        lo += 1;
    }
    while hi > lo && matches!(s[hi - 1], b' ' | b'\t') {
        hi -= 1;
    }
    (lo, hi)
}

fn trim(mut lo: usize, mut hi: usize, s: &[u8]) -> (usize, usize) {
    while lo < hi && s[lo].is_ascii_whitespace() {
        lo += 1;
    }
    while hi > lo && s[hi - 1].is_ascii_whitespace() {
        hi -= 1;
    }
    (lo, hi)
}

/// The range of the comment behind an item in `post[..end]`.
fn post_comment(post: &[u8], end: usize, sep: &[u8], last: bool) -> Option<(usize, usize)> {
    let (lo, hi) = trim(0, end, post);
    let s = &post[lo..hi];
    let line = last_line(s);
    let inline_sep = last && !s.is_empty() && line.ends_with(sep) && line.trim_ascii().starts_with(b"//");
    let (a, b) = if s.starts_with(b",") || s.starts_with(b":") {
        trim_blanks(lo + 1, hi, post)
    } else if !sep.is_empty() && s.starts_with(sep) {
        trim_blanks(lo + sep.len(), hi, post)
    } else if inline_sep {
        trim_blanks(lo, hi, post)
    } else if s.ends_with(sep) && !s.is_empty() && (!s.starts_with(b"//") || s.contains(&b'\n')) {
        // An empty separator also removes one byte in rustfmt. No caller has a comment there.
        trim_blanks(lo, hi - sep.len(), post)
    } else {
        (lo, hi)
    };
    let text = post[a..b].trim_ascii();
    (a < b && (text.starts_with(b"//") || text.starts_with(b"/*"))).then_some((a, b))
}

impl<'a> Engine<'a> {
    /// `itemize_list`: the items with the comments around them. Each span is the range of one item.
    pub(crate) fn itemize(
        &mut self,
        spans: &[(u32, u32)],
        texts: &[R],
        prev_end: u32,
        end: u32,
        term: &str,
        sep: &str,
    ) -> Vec<Item> {
        let mut items = Vec::with_capacity(spans.len());
        let mut prev = prev_end;
        for (i, (span, text)) in spans.iter().zip(texts).enumerate() {
            let mut item = Item::new(*text);
            if prev < span.0 && self.ast.has_comment(prev, span.0) {
                let pre = self.ast.text(prev, span.0);
                let (mut a, b) = trim(0, pre.len(), pre);
                // The comma of a match arm on the same row. Rustfmt reads it as a part of the comment and writes it twice.
                if pre[a..b].starts_with(b",") {
                    (a, _) = trim(a + 1, b, pre);
                }
                let s = &pre[a..b];
                if s.ends_with(b"*/") || s.starts_with(b"//") || s.starts_with(b"/*") {
                    item.pre = Text::source(prev + pos(a), prev + pos(b));
                    item.same_line = s.ends_with(b"*/") && !pre[b..].contains(&b'\n');
                }
            }
            let last = i + 1 == spans.len();
            let next = if last { end } else { spans[i + 1].0 };
            let post = self.ast.text(span.1, next.max(span.1));
            let stop = comment_end(post, sep.as_bytes(), term.as_bytes(), last);
            item.blank = blank_follows(post, stop);
            if self.ast.has_comment(span.1, next)
                && let Some((mut a, b)) = post_comment(post, stop, sep.as_bytes(), last)
            {
                // A test marker such as `//~^ ERROR` can refer to the row above it, so it keeps its own row. So does a line
                // comment behind the last item when `trailing_comma` puts no comma between them.
                let marker = if last && self.cfg.trailing == Trailing::Never {
                    b"//".as_slice()
                } else {
                    b"//~"
                };
                if post[a..b].starts_with(marker)
                    && let Some(row) = post[..a].iter().rposition(|b| *b == b'\n')
                {
                    a = row;
                }
                item.post = Text::source(span.1 + pos(a), span.1 + pos(b));
                let split = find_uncommented(&post[a..b], sep.as_bytes());
                if sep == "," {
                    item.split = split.unwrap_or(0);
                } else if sep == ";"
                    && let Some(at) = split
                {
                    // Rustfmt keeps this semicolon and writes one more, which is not valid.
                    let (front, back) = (post[a..a + at].trim_ascii_end(), post[a + at + 1..b].trim_ascii_start());
                    item.post = self.buf.bytes(&[front, b"\n", back].concat());
                }
            }
            prev = span.1 + pos(stop);
            items.push(item);
        }
        items
    }

    pub(crate) fn item_multi(&self, item: &Item) -> bool {
        item.text.is_some_and(|t| self.buf.is_multi(t))
            || !item.pre.is_empty() && self.buf.is_multi(item.pre)
            || !item.post.is_empty() && self.buf.is_multi(item.post)
    }

    pub(crate) fn item_width(&self, item: &Item) -> usize {
        let comment = |t: Text| {
            let n = self.buf.get(t).trim_ascii().len();
            if n > 0 { n + 6 } else { 0 }
        };
        let text = item.text.map_or(0, |t| self.buf.width(t));
        if item.has_comment() {
            comment(item.pre) + comment(item.post) + text
        } else {
            text
        }
    }

    /// Does the item need its own row? rustfmt overlooks a line comment behind a block comment.
    fn line_comment(&self, item: &Item) -> bool {
        item.has_comment()
            && [item.pre, item.post].iter().any(|t| {
                let s = self.buf.get(*t).trim_ascii_start();
                s.starts_with(b"//") || ends_in_line_comment(s)
            })
    }

    /// `definitive_tactic`.
    pub(crate) fn tactic(&self, items: &[Item], wish: Wish, sep_len: usize, room: usize) -> Tactic {
        if items.iter().any(|i| self.line_comment(i)) {
            return Tactic::Vertical;
        }
        let limit = match wish {
            Wish::Vertical => return Tactic::Vertical,
            Wish::Horizontal => return Tactic::Horizontal,
            Wish::Limited(limit) => room.min(limit),
            _ => room,
        };
        let total: usize = items.iter().map(|i| self.item_width(i)).sum();
        let real = total + sep_len * items.len().saturating_sub(1);
        if real <= limit && !items.iter().any(|i| self.item_multi(i)) {
            Tactic::Horizontal
        } else if wish == Wish::Mixed {
            Tactic::Mixed
        } else {
            Tactic::Vertical
        }
    }

    fn post_group_width(&self, items: &[Item], overhead: usize) -> usize {
        let mut max = 0;
        for (i, item) in items.iter().enumerate() {
            let w = item.text.map_or(0, |t| self.buf.width(t));
            let other_group = item.text.is_some_and(|t| self.buf.is_multi(t))
                || !item.pre.is_empty()
                || !item.post.is_empty() && self.buf.is_multi(item.post);
            if i > 0 && (other_group || item.post.is_empty() || w + overhead > self.cfg.max) {
                return max;
            }
            max = max.max(w);
            if item.blank {
                return max;
            }
        }
        max
    }

    /// `write_list`.
    pub(crate) fn write_list(&mut self, items: &[Item], f: &Format) -> R {
        if items.iter().any(|i| i.text.is_none()) {
            return None;
        }
        let start = self.buf.out.len();
        let indent = f.shape.indent;
        let sep_len = f.sep.len();
        let mut trailing = f.needs_trailing();
        let mut line_len = 0;
        let mut prev_post = false;
        let mut prev_nested = false;
        let mut group: Option<usize> = None;
        for (i, item) in items.iter().enumerate() {
            let text = item.text?;
            let first = i == 0;
            let last = i + 1 == items.len();
            let mut separate = !last || trailing;
            let item_sep = if separate { sep_len } else { 0 };
            if text.is_empty() && !item.has_comment() {
                continue;
            }
            match f.tactic {
                Tactic::Horizontal if !first => self.buf.push(P::S(" ")),
                Tactic::Special(n) if !first => {
                    self.buf
                        .push(if i == n || i == n + 1 { P::N(indent) } else { P::S(" ") });
                }
                Tactic::Vertical if !first && !text.is_empty() && self.buf.out.len() > start => {
                    self.buf.push(P::N(indent));
                }
                Tactic::Mixed => {
                    let total = self.item_width(item) + item_sep;
                    let path = f.nested && find(self.buf.get(text), b"::").is_some();
                    let own_row = prev_nested || !first && path;
                    prev_nested = path;
                    if line_len > 0 && line_len + 1 + total > f.shape.width || prev_post || own_row {
                        self.buf.push(P::N(indent));
                        line_len = 0;
                        if f.ends_with_newline {
                            trailing = true;
                        }
                    } else if line_len > 0 {
                        self.buf.push(P::S(" "));
                        line_len += 1;
                    }
                    if last && f.ends_with_newline {
                        separate = f.trailing != Trailing::Never;
                    }
                    line_len += total;
                }
                _ => {}
            }
            if !item.pre.is_empty() {
                let same_line = item.same_line && !self.cfg.options.normalize_comments;
                let same_row =
                    f.tactic == Tactic::Horizontal || same_line && self.item_width(item) + item_sep < f.shape.width;
                let comment = rows(
                    self.buf.get(item.pre),
                    !same_row && !text.is_empty(),
                    f.shape.until(self.cfg.comment),
                    self.cfg,
                );
                self.buf.out.extend_from_slice(&comment);
                if !text.is_empty() {
                    if same_row {
                        self.buf.push(P::S(" "));
                    } else {
                        self.buf.push(P::N(indent));
                        line_len = self.buf.width(text);
                    }
                }
                group = None;
            }
            self.buf.push(P::T(text));
            if f.tactic == Tactic::Horizontal && !item.post.is_empty() {
                let comment = rows(
                    self.buf.get(item.post),
                    false,
                    Shape::legacy(f.shape.width, Indent::new(0)),
                    self.cfg,
                );
                self.buf.push(P::S(" "));
                self.buf.out.extend_from_slice(&comment);
                separate &= item.split == 0;
            }
            let mut back = item.post;
            if f.tactic != Tactic::Horizontal && item.split > 0 {
                // rustfmt writes the separator twice.
                let front = rows(&self.buf.get(item.post)[..item.split], false, f.shape, self.cfg);
                self.buf.push(P::S(" "));
                self.buf.out.extend_from_slice(front.trim_ascii_end());
                if ends_in_line_comment(&front) {
                    self.buf.push(P::N(indent));
                }
                back = back.skip(item.split + 1);
                let s = self.buf.get(back);
                back = back.skip(s.iter().take_while(|b| matches!(b, b' ' | b'\t')).count());
                group = None;
            }
            if separate {
                self.buf.push(P::S(f.sep));
            }
            if f.tactic != Tactic::Horizontal && !back.is_empty() {
                let post = self.buf.get(back).to_vec();
                let own_row = post.starts_with(b"\n") || post.starts_with(b"\r\n");
                let so_far = self.buf.row_columns(last_line(&self.buf.out[start..]));
                let multi = self.buf.is_multi(text) || item.split > 0;
                let row = last_line(self.buf.get(text));
                let mut text_last = self.buf.columns(row) + item_sep;
                let mut lead = Vec::new();
                indent.push(&mut lead, self.cfg.hard);
                if multi && row.starts_with(&lead) {
                    text_last -= lead.len();
                }
                let overhead = so_far + first_width(post.trim_ascii());
                let mut cfg = self.cfg;
                // The next format reads a second row of this comment as the comment of the next item.
                cfg.options.wrap_comments &= own_row || post.starts_with(b"/*");
                let ends_row = matches!(f.tactic, Tactic::Vertical | Tactic::Mixed) && (!last || f.ends_with_newline);
                let place = |group: Option<usize>| {
                    let over = if own_row {
                        0
                    } else if let Some(w) = group {
                        w + 2
                    } else {
                        text_last + 1
                    };
                    let room = f.shape.width.saturating_sub(over);
                    let text = post.trim_ascii();
                    // Rustfmt keeps a block comment behind an item when it has more than one row.
                    let ends_row = ends_row && (own_row || !text.contains(&b'\n') && text.len() <= room);
                    rows(&post, ends_row, Shape::legacy(room, indent.plus(over)), cfg)
                };
                if group.is_none() && !last && !multi {
                    group = Some(self.post_group_width(&items[i..], overhead));
                }
                let mut comment = place(group);
                if own_row {
                    if item.gap {
                        self.buf.push(P::S("\n"));
                    }
                    self.buf.push(P::N(indent));
                } else {
                    let w = self.buf.width(text);
                    let mut align = if f.align {
                        group.unwrap_or(0).saturating_sub(w)
                    } else {
                        0
                    };
                    if f.align && first_width(&comment) + so_far + align + 1 > self.cfg.max {
                        group = None;
                        if !last && !multi {
                            group = Some(self.post_group_width(&items[i..], overhead));
                        }
                        comment = place(group);
                        align = group.unwrap_or(0).saturating_sub(w);
                    }
                    for _ in 0..=align {
                        self.buf.push(P::S(" "));
                    }
                    if last && group.is_some() && !separate && !f.sep.is_empty() {
                        self.buf.push(P::S(" "));
                    }
                }
                if comment.contains(&b'\n') {
                    group = None;
                }
                self.buf.out.extend_from_slice(&comment);
            } else {
                group = None;
            }
            if f.preserve_newline && !last && f.tactic == Tactic::Vertical && item.blank {
                group = None;
                self.buf.push(P::S("\n"));
            }
            prev_post = !item.post.is_empty();
        }
        Some(self.buf.since(start))
    }
}
