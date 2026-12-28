//! Chains of method calls, fields, `?` and `.await`.

use crate::comments::rows;
use crate::shape::Shape;
use crate::text::{P, Text, first_line, last_line_extendable};
use crate::{Engine, R, Row};
use alloc::vec::Vec;
use rsc_syntax::ast::{ANGLE, Id, K, NONE};

/// What stands in front of the dot of a tuple field.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Front {
    /// Another tuple field. Style 2024 joins the two numbers.
    Index,
    /// An integer. Without a space, it takes the dot.
    Integer,
    Other,
}

/// The part of a chain.
#[derive(Clone, Copy, Debug)]
enum Part {
    /// The receiver, and whether it gets parentheses.
    Parent(Id, bool),
    Method(Id),
    Field(u32, u32),
    /// The position of a tuple field, and the text in front of its dot.
    Number(u32, u32, Front),
    Await,
    /// A comment, and whether it stays on the row of the part in front of it.
    Comment(Text, bool),
}

#[derive(Clone, Copy, Debug)]
struct Link {
    part: Part,
    tries: usize,
    lo: u32,
    hi: u32,
}

/// `trim_tries`: the rows without `?` outside comments. A blank row stays only in front of the text.
fn without_tries(s: &[u8]) -> Vec<u8> {
    fn end_row(out: &mut Vec<u8>, row: &mut Vec<u8>) {
        if out.is_empty() || !row.trim_ascii().is_empty() {
            out.append(row);
            out.push(b'\n');
        }
        row.clear();
    }
    let mut out = Vec::with_capacity(s.len());
    let mut row = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let rest = &s[i..];
        // A comment keeps its `?`.
        let end = if rest.starts_with(b"//") {
            i + first_line(rest).len()
        } else if rest.starts_with(b"/*") {
            i + crate::comments::block_end(rest)
        } else {
            i + 1
        };
        for &b in &s[i..end] {
            match b {
                b'\n' => end_row(&mut out, &mut row),
                b'?' if end == i + 1 => {}
                _ => row.push(b),
            }
        }
        i = end;
    }
    if !row.trim_ascii().is_empty() {
        out.append(&mut row);
    }
    out
}

impl<'a> Engine<'a> {
    /// Would a dot behind this literal make it another number?
    fn is_integer(&self, id: Id) -> bool {
        self.kind(id) == K::Lit
            && matches!(
                rsc_syntax::lex(self.ast.text(self.ast.get(id).lo, self.ast.get(id).hi), self.edition).next(),
                Some(t) if matches!(t.kind, rsc_syntax::Kind::Literal(rsc_syntax::Literal::Integer(_)))
            )
    }

    /// `should_add_parens`: does the text of this parent end with a dot? A closure or a jump takes the postfix behind a range
    /// without an end. Without the parentheses, rustfmt writes `return ...a()`.
    fn needs_parens(&self, id: Id) -> bool {
        match self.kind(id) {
            K::Closure | K::Ret | K::Break | K::Yield | K::Become => {
                let value = self.ast.kid(id, 0);
                value != NONE && self.kind(value) == K::Range
            }
            _ => self.float_ends_in_dot(id),
        }
    }

    fn links(&self, id: Id) -> (Link, Vec<Link>) {
        let mut rev = Vec::with_capacity(8);
        let mut tries = 0;
        let mut node = id;
        let mut postfix = false;
        loop {
            let n = self.ast.get(node);
            let part = match n.kind {
                K::Try => {
                    tries += 1;
                    postfix = false;
                    node = self.ast.kid(node, 0);
                    continue;
                }
                K::MethodCall => Part::Method(node),
                K::Field => Part::Field(n.a, n.b),
                K::TupleField => {
                    let of = self.ast.kid(node, 0);
                    let front = match self.kind(of) {
                        K::TupleField => Front::Index,
                        K::Lit if self.is_integer(of) => Front::Integer,
                        _ => Front::Other,
                    };
                    Part::Number(n.a, n.b, front)
                }
                K::Await => Part::Await,
                _ => {
                    let parent = Link {
                        part: Part::Parent(node, postfix && self.needs_parens(node)),
                        tries,
                        lo: n.lo,
                        hi: n.hi,
                    };
                    rev.reverse();
                    return (parent, rev);
                }
            };
            let next = self.ast.kid(node, 0);
            let end = self.ast.get(next).hi;
            let has_comment = self.ast.has_comment(end, n.hi);
            rev.push(Link {
                part,
                tries,
                lo: if has_comment {
                    self.after_byte(end, b'.') - 1
                } else {
                    end
                },
                hi: if matches!(part, Part::Field(..) | Part::Number(..)) {
                    n.b
                } else {
                    n.hi
                },
            });
            tries = 0;
            postfix = true;
            node = next;
        }
    }

    /// Put the comments between the parts into the list. A line comment in front of the last `?` goes above its part.
    fn link_comments(&mut self, parent: &Link, links: Vec<Link>, hi: u32) -> Vec<Link> {
        let (end, last) = links.last().map_or((parent.hi, hi), |l| (l.lo, l.hi));
        if !self.ast.has_comment(parent.hi, end) && !self.ast.has_comment(last, hi) {
            return links;
        }
        let comment = |t: Text, same: bool, lo: u32, hi: u32| Link {
            part: Part::Comment(t, same),
            tries: 0,
            lo,
            hi,
        };
        let mut out = Vec::with_capacity(links.len() + 4);
        let mut prev = parent.hi;
        for l in links {
            // A comment on the row of the part in front of it.
            if self.ast.has_comment(prev, l.lo) {
                let s = self.ast.text(prev, l.lo);
                let row = s.iter().position(|b| !matches!(b, b' ' | b'\t'));
                if row.is_none_or(|i| s[i] != b'\n') {
                    let t = without_tries(s);
                    let slash = t.iter().position(|b| *b == b'/');
                    let newline = t.iter().position(|b| *b == b'\n');
                    if let Some(slash) = slash
                        && newline.is_none_or(|n| slash < n)
                    {
                        let t = self.buf.bytes(t.trim_ascii());
                        out.push(comment(t, true, prev, l.lo));
                        prev = l.lo;
                    }
                }
            }
            if self.ast.has_comment(prev, l.lo) {
                let t = without_tries(self.ast.text(prev, l.lo));
                let t = t.trim_ascii();
                if t.ends_with(b"*/") || t.starts_with(b"//") || t.starts_with(b"/*") {
                    let t = self.buf.bytes(t);
                    out.push(comment(t, false, prev, l.lo));
                }
            }
            prev = l.hi;
            out.push(l);
        }
        let t = without_tries(self.ast.text(last, hi));
        let t = t.trim_ascii();
        if t.starts_with(b"//") {
            let t = self.buf.bytes(t);
            out.insert(out.len() - 1, comment(t, false, last, hi));
        }
        out
    }

    fn link(&mut self, l: &Link, shape: Shape) -> R {
        let shape = shape.sub_width(l.tries)?;
        let t = match l.part {
            Part::Parent(id, true) => self.paren_around(id, l.lo, l.hi, shape)?,
            Part::Parent(id, false) => self.expr(id, shape)?,
            Part::Method(id) => self.method(id, shape)?,
            Part::Field(lo, hi) => self.buf.cat(&[P::S("."), P::R(lo, hi)]),
            Part::Number(lo, hi, front) => {
                let space = front == Front::Integer || front == Front::Index && !self.cfg.e24;
                let dot = if space { " ." } else { "." };
                self.buf.cat(&[P::S(dot), P::R(lo, hi)])
            }
            Part::Await => self.buf.cat(&[P::S(".await")]),
            Part::Comment(t, _) => {
                let t = rows(self.buf.get(t), true, shape, self.cfg);
                self.buf.bytes(&t)
            }
        };
        Some(if l.tries == 0 {
            t
        } else {
            self.buf.cat(&[P::T(t), P::S(&"?".repeat(l.tries))])
        })
    }

    /// `.name::<T>(arguments)`.
    fn method(&mut self, id: Id, shape: Shape) -> R {
        let seg = self.ast.get(self.ast.kid(id, 1));
        let ast = self.ast;
        let mut name = self.buf.cat(&[P::S("."), P::R(seg.a, seg.b)]);
        if self.relaxed {
            name = self.callee(shape, |e, at| {
                if name.len() <= at.width {
                    Some(name)
                } else {
                    e.clip(name, at)
                }
            })?;
        }
        if seg.flags & ANGLE != 0 && seg.kids.len > 0 {
            let types = ast.kids(ast.kid(id, 1));
            name = self.buf.cat(&[P::T(name), P::S("::")]);
            let mut joined = |e: &mut Self, at: Shape| {
                let mut texts = Vec::with_capacity(types.len());
                for t in types {
                    texts.push(e.generic_arg(*t, at)?);
                }
                let start = e.buf.out.len();
                e.buf.push(P::T(name));
                for (i, t) in texts.iter().enumerate() {
                    e.buf.push(P::S(if i > 0 { ", " } else { "<" }));
                    e.buf.push(P::T(*t));
                }
                e.buf.push(P::S(">"));
                Some(e.buf.since(start))
            };
            // rustfmt joins the types, and gives up when they do not fit on a row of their own, in front of `()`.
            let own = self
                .cfg
                .max
                .saturating_sub(shape.indent.block_only().width() + self.cfg.tab + 2);
            let fits = !self.counts_all
                || types.len() == 1
                || self.one_row(&mut joined).is_some_and(|t| self.buf.width(t) <= own);
            name = if !fits {
                self.angles(
                    name,
                    types,
                    self.after_byte(seg.b, b'<'),
                    seg.hi,
                    shape.saturating_sub_width(2),
                )?
            } else if self.relaxed {
                let at = shape.offset_left(self.buf.width(name) + 1)?.sub_width(2)?;
                joined(self, at)?
            } else {
                joined(self, shape)?
            };
        }
        self.call(name, id, 2, shape)
    }

    /// `rewrite_chain`.
    pub(crate) fn chain(&mut self, id: Id, shape: Shape) -> R {
        let (parent, links) = self.links(id);
        if links.is_empty() {
            return self.link(&parent, shape);
        }
        let last_tries = links[links.len() - 1].tries;
        if self.flat_mode {
            let end = links[links.len() - 1].lo;
            if self.ast.has_comment(parent.hi, end) {
                return None;
            }
            let mut texts = Vec::with_capacity(links.len() + 1);
            texts.push(self.link(&parent, shape)?);
            for (i, l) in links.iter().enumerate() {
                let slack = core::mem::replace(&mut self.slack, 0);
                texts.push(self.link(l, shape)?);
                // The last part leaves the columns of its `?` free twice.
                let free = if i + 1 == links.len() { 2 * last_tries } else { 0 };
                self.slack = slack.max(self.slack + free);
            }
            let start = self.buf.out.len();
            for t in &texts {
                self.buf.push(P::T(*t));
            }
            let t = self.buf.since(start);
            let total = self.buf.width(t);
            if links.len() > 1 && total + last_tries > self.cfg.row(Row::Chain) {
                return None;
            }
            self.slack = self.slack.max((self.cfg.tab + last_tries).saturating_sub(total));
            return Some(t);
        }
        let links = self.link_comments(&parent, links, self.ast.get(id).hi);
        let child_count = links.len();
        // rustfmt keeps the source of a chain with a call that has only comments between its parentheses.
        let only_comments = links.iter().any(|l| {
            matches!(l.part, Part::Method(id) if self.ast.get(id).kids.len == 2) && self.ast.has_comment(l.lo, l.hi)
        });
        let mut links = &links[..];
        let max = self.cfg.max;

        // The receiver takes parts while it is not wider than one indentation.
        let Part::Parent(parent_id, _) = parent.part else {
            return None;
        };
        self.receiver = parent_id;
        let mut root = self.link(&parent, shape)?;
        let mut block_end = self.is_block_like(parent_id, root);
        let tab = self.cfg.tab.saturating_sub(shape.offset);
        while root.len() <= tab && !self.buf.is_multi(root) {
            let item = &links[0];
            if matches!(item.part, Part::Comment(..)) {
                break;
            }
            let at = shape.offset_left(root.len())?;
            let (t, more) = self.wants(|e| e.link(item, at));
            if more {
                // The part is not further left on its own row.
                return None;
            }
            let Some(t) = t else { break };
            root = self.buf.cat(&[P::T(root), P::T(t)]);
            block_end = last_line_extendable(self.buf.get(root));
            links = &links[1..];
            if links.is_empty() {
                break;
            }
        }
        let Some((last, front)) = links.split_last() else {
            return self.wrap(root, shape);
        };
        let child = shape
            .block_indent(if block_end { 0 } else { self.cfg.tab })
            .with_max_width(max);
        let mut texts = Vec::with_capacity(links.len() + 1);
        texts.push(root);
        for l in front {
            texts.push(self.link(l, child)?);
        }

        // `format_last_child`.
        let extendable = last_line_extendable(self.buf.get(root));
        let almost = last.tries
            + if extendable {
                self.buf.last_width(root)
            } else {
                texts.iter().map(|t| self.buf.width(*t)).sum()
            };
        let budget = if child_count == 1 || only_comments {
            shape.width
        } else {
            shape.width.min(self.cfg.row(Row::Chain))
        }
        .saturating_sub(almost);
        let all_one = !links.iter().any(|l| matches!(l.part, Part::Comment(..)))
            && texts.iter().all(|t| !self.buf.is_multi(*t))
            && budget > 0;
        let overhead = shape.rhs_overhead(max) + last.tries;
        let last_shape = if all_one {
            shape.sub_width(last.tries)?
        } else if extendable {
            child.sub_width(last.tries)?
        } else {
            child.sub_width(overhead)?
        };
        let mut chosen = None;
        let mut fits = false;
        if (all_one || extendable)
            && let Some(at) = last_shape.offset_left(almost)
            && let Some((cost, t)) = self.least(|e| e.link(last, at))
        {
            let count = self.buf.lines(t);
            let could = self.buf.first_width(t) <= budget;
            let long = could && count >= 5;
            let other = if long && cost == 0 {
                None
            } else {
                let row = child.sub_width(overhead)?;
                self.least(|e| e.link(last, row))
            };
            match other {
                Some((n, new)) if n < cost || n == cost && !long && (!could || self.buf.lines(new) < count) => {
                    chosen = Some(new);
                }
                // The text has the indentation of the receiver. rustfmt puts such a text also on a row of its own.
                _ if self.kept_by_rustfmt && all_one && !could => {}
                _ => {
                    chosen = Some(t);
                    fits = could && all_one;
                }
            }
        }
        if !self.kept_by_rustfmt || chosen.is_none() {
            // rustfmt measures the part from the indentation of its receiver.
            let at = if self.kept_by_rustfmt {
                child.sub_width(overhead)?
            } else {
                last_shape
            };
            let own = self.link(last, at)?;
            chosen = chosen.or(Some(own));
        }
        texts.push(chosen?);

        // `join_rewrites`.
        if !fits && self.one_line_chain {
            return None;
        }
        let start = self.buf.out.len();
        self.buf.push(P::T(texts[0]));
        let indent = child.start();
        for (t, l) in texts[1..].iter().zip(links) {
            if let Part::Comment(_, true) = l.part {
                self.buf.push(P::S(" "));
            } else if !fits {
                self.buf.push(P::N(indent));
            }
            self.buf.push(P::T(*t));
        }
        let t = self.buf.since(start);
        self.wrap(t, shape)
    }
}
