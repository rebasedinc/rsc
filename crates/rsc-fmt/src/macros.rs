//! Macro calls. Arguments that are expressions have a layout. Other input keeps its rows.

use crate::comments::{keep_layout, rows};
use crate::expr::{Assign, Rhs};
use crate::lists::{Format, Tactic, Trailing};
use crate::observable::Rebound;
use crate::overflow::{Delimited, What};
use crate::shape::Shape;
use crate::text::{P, Text, contains, last_line};
use crate::tokens::{Tokens, compare, words};
use crate::{ControlBrace, Engine, R, Row};
use alloc::vec::Vec;
use rsc_syntax::ast::{Ast, Form, ITEMS, Id, K, LAZY, NONE, PARSED, REST, SELECT, UNSAFE};
use rsc_syntax::{Edition, Kind};

/// The macros of the prelude that an item of the file binds to another macro.
pub(crate) fn rebound(ast: &Ast<'_>, edition: Edition) -> Rebound {
    let mut found = Rebound::default();
    for it in &ast.items {
        match it.form {
            Form::MacroDef => found.bind(ast.text(it.name.0, it.name.1)),
            Form::Use => {
                found.import(ast.text(ast.get(it.value).lo, ast.get(it.value).hi), edition);
            }
            _ => {}
        }
    }
    found
}

impl<'a> Engine<'a> {
    /// `rewrite_macro`: nothing when the call has no layout in the shape.
    pub(crate) fn mac(&mut self, id: Id, shape: Shape) -> R {
        let nested = self.in_macro;
        self.in_macro = true;
        let t = self.mac_inner(id, shape, nested);
        self.in_macro = nested;
        if t.is_none() && !self.flat_mode && !self.skip_macros.contains(&self.mac_name(id)) {
            self.lost = true;
        }
        t
    }

    /// Move the rows of a source range to the indentation of the shape. Literals keep their rows.
    fn moved(&mut self, lo: u32, hi: u32, shape: Shape) -> Text {
        let s = self.ast.text(lo, hi);
        match keep_layout(s, shape.indent, self.cfg) {
            Some(t) => self.buf.bytes(&t),
            None => Text::source(lo, hi),
        }
    }

    fn mac_name(&self, id: Id) -> &'a [u8] {
        let n = self.ast.get(id);
        self.ast.text(n.lo, n.b)
    }

    fn mac_inner(&mut self, id: Id, shape: Shape, nested: bool) -> R {
        let n = self.ast.get(id);
        let src = self.ast.src;
        let open = src[n.a as usize];
        let commented = self.ast.has_comment(n.lo, n.hi);
        let name = self.mac_name(id);
        let ident = if src[n.b as usize] == b'!' && !name.iter().any(u8::is_ascii_whitespace) {
            Text::source(n.lo, n.b + 1)
        } else if name.contains(&b'<') {
            // Rustc rejects a type or an argument in the path of a macro.
            return self.unparsed(id, shape);
        } else {
            let name: Vec<u8> = name.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
            let name = self.buf.bytes(&name);
            self.buf.cat(&[P::T(name), P::S("!")])
        };
        if self.skip_macros.contains(&name) {
            return None;
        }
        if commented && self.ast.has_comment(n.lo, n.a) {
            // rustfmt removes a comment behind the name.
            let rows = self.ast.text(n.lo, n.hi).contains(&b'\n');
            return (!rows && !self.flat_mode).then(|| self.source(id));
        }
        // Another macro with this name can read the delimiters of `vec!( .. )`.
        let is_vec = name.ends_with(b"::vec") && !nested && !self.exact && self.rebound.standard_call(name);
        let style = if is_vec { b'[' } else { open };
        if !commented && self.ast.text(n.a + 1, n.hi - 1).trim_ascii().is_empty() {
            let end = match style {
                b'(' => "()",
                b'[' => "[]",
                _ => " {}",
            };
            return Some(self.buf.cat(&[P::T(ident), P::S(end)]));
        }
        if style == b'{' && n.flags & (LAZY | SELECT) == 0 {
            // The path keeps its place, and the body moves.
            let body = if !self.ast.text(n.a, n.hi).contains(&b'\n') {
                Text::source(n.a, n.hi)
            } else if self.flat_mode {
                return None;
            } else {
                self.moved(n.a, n.hi, shape)
            };
            let t = self.buf.cat(&[P::T(ident), P::S(" "), P::T(body)]);
            return Some(self.fixed_rows(t));
        }
        if n.flags & (PARSED | LAZY | SELECT | ITEMS) == 0 {
            self.lost = true;
            return self.unparsed(id, shape);
        }
        if n.flags & SELECT != 0 && (self.rebound.select || self.exact) {
            return self.unparsed(id, shape);
        }
        if name
            .rsplit(|b| *b == b':')
            .next()
            .is_some_and(|n| n == b"stringify" || n == b"r#stringify")
        {
            // The spaces between the tokens are a part of the result.
            return self.unparsed(id, shape);
        }
        // A top-level `vec![...]` uses array layout even when the macro can observe the last comma.
        let compact = nested || style != b'[' || name != b"vec";
        let t = self.mac_layout(id, ident, style, is_vec, compact, shape)?;
        if self.rebound.standard_call(name) && !self.exact && self.reads_as_rust(id, name.ends_with(b"matches")) {
            return Some(t);
        }
        // The caller restores the marks of `cfg_select!`.
        if n.flags & SELECT != 0 {
            return Some(t);
        }
        let real = self.expand(t);
        let input = self.ast.text(n.a, n.hi);
        let brackets;
        let input = if style == open {
            input
        } else {
            // `vec!( .. )` gets brackets for each input.
            brackets = [b"[", &input[1..input.len() - 1], b"]"].concat();
            &brackets
        };
        match compare(input, &self.buf.get(real)[ident.len()..], self.edition) {
            Tokens::Same => Some(t),
            _ if self.flat_mode => None,
            Tokens::Restored(rest) => {
                let rest = self.buf.bytes(&rest);
                let t = self.buf.cat(&[P::T(ident), P::T(rest)]);
                if self.fits(t, shape) {
                    Some(t)
                } else {
                    self.unparsed(id, shape)
                }
            }
            // The rules that change no token keep the braces of an arm, for example.
            Tokens::Other if !self.exact => self.exactly(|e| e.mac_inner(id, shape, nested)),
            Tokens::Other => self.unparsed(id, shape),
        }
    }

    /// Do the arguments have the form that a standard macro reads? `matches!` reads an expression and a pattern, and
    /// the others read expressions. Rustc rejects another form, and its layout can lose a token.
    fn reads_as_rust(&self, id: Id, is_matches: bool) -> bool {
        let value = |k: &Id| match self.kind(*k) {
            K::ArgType | K::ArgPat | K::ArgItem => false,
            K::ArgWord => {
                let n = self.ast.get(*k);
                let word = self.ast.text(n.lo, n.hi);
                matches!(
                    word,
                    b"self" | b"Self" | b"true" | b"false" | b"return" | b"break" | b"continue"
                )
            }
            _ => true,
        };
        match self.ast.kids(id) {
            [x, pattern] if is_matches => {
                let is_pattern = matches!(self.kind(*pattern), K::ArgPat | K::ArgWord);
                value(x) && (is_pattern || value(pattern) && !self.reads_as_closure(*pattern))
            }
            _ if is_matches => false,
            kids => kids.iter().all(value),
        }
    }

    /// A pattern can start with a bar. Then it reads as a closure, and a new block around its body is no pattern.
    fn reads_as_closure(&self, id: Id) -> bool {
        let mut stack = Vec::from([id]);
        while let Some(id) = stack.pop() {
            if self.ast.get(id).kind == K::Closure {
                return true;
            }
            stack.extend(self.ast.kids(id).iter().filter(|k| **k != NONE));
        }
        false
    }

    /// The source of a call that has no layout. Its rows move when only delimiters stand on the last one.
    fn unparsed(&mut self, id: Id, shape: Shape) -> R {
        let t = self.unparsed_rows(id, shape)?;
        Some(self.fixed_rows(t))
    }

    fn unparsed_rows(&mut self, id: Id, shape: Shape) -> R {
        let n = self.ast.get(id);
        let s = self.ast.text(n.lo, n.hi);
        if !s.contains(&b'\n') {
            return Some(self.source(id));
        }
        if self.flat_mode {
            return None;
        }
        let last = last_line(s).trim_ascii();
        if last.iter().all(|b| matches!(b, b'}' | b')' | b']')) {
            return Some(self.moved(n.lo, n.hi, shape));
        }
        Some(self.source(id))
    }

    /// The layout of a call as Rust. It can change commas, and other tokens in rare cases.
    fn mac_layout(&mut self, id: Id, ident: Text, style: u8, is_vec: bool, compact: bool, shape: Shape) -> R {
        let n = self.ast.get(id);
        if n.flags & (LAZY | SELECT | ITEMS) != 0 {
            if self.flat_mode {
                return None;
            }
            return match n.flags & (LAZY | SELECT) {
                LAZY => self.lazy_static(id, shape),
                SELECT => self.cfg_select(id, ident, shape),
                _ => self.mac_items(id, ident, style, shape),
            };
        }
        let open = self.ast.src[n.a as usize];
        if n.flags & REST != 0 {
            let [x, len] = [self.ast.kid(id, 0), self.ast.kid(id, 1)];
            let (open, close) = if style == b'(' { ("(", ")") } else { ("[", "]") };
            if self.flat_mode && self.ast.has_comment(n.lo, n.hi) {
                return None;
            }
            let at = shape.offset_left(ident.len())?.block_indent(self.cfg.tab);
            let lhs = self.expr(x, at)?;
            let rhs = self.expr(len, at)?;
            let multi = self.buf.is_multi(lhs) || self.buf.is_multi(rhs);
            let columns = lhs.len() + rhs.len() + 8;
            if !multi && columns <= shape.width {
                let parts = [P::T(ident), P::S(open), P::T(lhs), P::S("; "), P::T(rhs), P::S(close)];
                let t = self.buf.cat(&parts);
                self.slack = self.slack.max(columns.saturating_sub(self.buf.width(t)));
                return Some(t);
            }
            if self.flat_mode {
                return None;
            }
            return Some(self.buf.cat(&[
                P::T(ident),
                P::S(open),
                P::N(at.indent),
                P::T(lhs),
                P::S(";"),
                P::N(at.indent),
                P::T(rhs),
                P::N(shape.indent),
                P::S(close),
            ]));
        }
        let ast = self.ast;
        let mut force = self.macro_trailing(n.a + 1, n.hi - 1);
        let term = match open {
            b'(' => ")",
            b'[' => "]",
            _ => "}",
        };
        let (open, close) = if style == b'(' { ("(", ")") } else { ("[", "]") };
        if is_vec {
            self.in_macro = false;
            force = Trailing::Vertical;
        }
        self.delimited_layout(
            &Delimited {
                ident,
                items: ast.kids(id),
                what: What::MacroExpr,
                open,
                close,
                limit: self.cfg.row(if open == "[" { Row::Array } else { Row::Call }),
                lo: n.a + 1,
                hi: n.hi,
                force: Some(force),
                term,
            },
            shape,
            compact && self.in_macro,
        )
    }

    /// One argument of a macro call.
    pub(crate) fn macro_arg(&mut self, id: Id, shape: Shape) -> R {
        match self.kind(id) {
            K::ArgType => self.ty(self.ast.kid(id, 0), shape),
            K::ArgPat => self.pat(self.ast.kid(id, 0), shape),
            K::ArgWord => Some(self.source(id)),
            K::ArgItem if self.flat_mode => None,
            K::ArgItem => {
                let mut out = Vec::new();
                let mut last = self.ast.get(id).lo;
                self.visitor(|e| e.visit_item(&mut out, &mut last, e.ast.kid(id, 0), shape.indent, false));
                Some(self.buf.bytes(&out))
            }
            _ => self.expr(id, shape),
        }
    }

    /// Run a rule that is not inside a macro call.
    fn outside<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let old = (self.in_macro, self.one_line_chain);
        (self.in_macro, self.one_line_chain) = (false, false);
        let r = f(self);
        (self.in_macro, self.one_line_chain) = old;
        r
    }

    /// Run a rule with a new visitor. The visitor of a macro definition adds no semicolon behind a jump.
    pub(crate) fn visitor<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        let old = core::mem::replace(&mut self.definition, false);
        let r = self.strictly(|e| e.outside(f));
        self.definition = old;
        r
    }

    /// `rewrite_macro_with_items`.
    fn mac_items(&mut self, id: Id, ident: Text, style: u8, shape: Shape) -> R {
        let ast = self.ast;
        let n = ast.get(id);
        let kids = ast.kids(id);
        if ast.has_comment(ast.get(kids[kids.len() - 1]).hi, n.hi) {
            return None;
        }
        let indent = shape.indent.deeper(self.cfg.tab);
        let mut out = Vec::new();
        let mut last = n.a + 1;
        self.visitor(|e| {
            for item in kids {
                e.visit_item(&mut out, &mut last, ast.kid(*item, 0), indent, false);
            }
        });
        let (open, close) = if style == b'(' { ("(", ")") } else { ("[", "]") };
        let list = self.buf.bytes(out.trim_ascii());
        let list = self.fixed_rows(list);
        Some(self.buf.cat(&[
            P::T(ident),
            P::S(open),
            P::N(indent),
            P::T(list),
            P::N(shape.indent),
            P::S(close),
        ]))
    }

    /// `format_lazy_static`.
    fn lazy_static(&mut self, id: Id, shape: Shape) -> R {
        let ast = self.ast;
        let nested = shape.block_indent(self.cfg.tab).with_max_width(self.cfg.max);
        let mut texts = Vec::with_capacity(2 * ast.kids(id).len());
        for kid in ast.kids(id) {
            let n = ast.get(*kid);
            let [vis, ty, value] = [0, 1, 2].map(|i| ast.kid(*kid, i));
            let vis = if vis == NONE {
                Text::EMPTY
            } else {
                self.vis((ast.get(vis).lo, ast.get(vis).hi))
            };
            let ty = self.ty(ty, nested)?;
            let lhs = self.buf.cat(&[
                P::T(vis),
                P::S("static ref "),
                P::R(n.a, n.b),
                P::S(": "),
                P::T(ty),
                P::S(" ="),
            ]);
            let rhs = self.assign_rhs(lhs, Rhs::Expr(value), nested.sub_width(1)?, Assign::Default)?;
            texts.push((lhs, rhs));
        }
        let (open, close) = self.delimiters(ast.get(id).a);
        let start = self.buf.out.len();
        self.buf.push(P::S("lazy_static!"));
        self.buf.push(P::S(open));
        for (lhs, rhs) in texts {
            self.buf.push(P::N(nested.indent));
            self.buf.push(P::T(lhs));
            self.buf.push(P::T(rhs));
            self.buf.push(P::S(";"));
        }
        self.buf.push(P::N(shape.indent));
        self.buf.push(P::S(close));
        Some(self.buf.since(start))
    }

    /// The delimiters of a macro call with items. rustfmt writes braces and keeps the semicolon behind them.
    fn delimiters(&self, open: u32) -> (&'static str, &'static str) {
        match self.ast.src[open as usize] {
            b'(' => ("(", ")"),
            b'[' => ("[", "]"),
            _ => (" {", "}"),
        }
    }

    /// `format_cfg_select`.
    fn cfg_select(&mut self, id: Id, ident: Text, shape: Shape) -> R {
        let ast = self.ast;
        let n = ast.get(id);
        let (open, close) = self.delimiters(n.a);
        let kids = ast.kids(id);
        if kids.is_empty() {
            return Some(self.empty_body(n.a + 1, n.hi - 1, shape.indent, ident, open, close));
        }
        let nested = Shape::indented(self.cfg.max, shape.indent.deeper(self.cfg.tab));
        let list = self.outside(|e| {
            let texts: Vec<R> = kids.iter().map(|k| e.freely(|e| e.select_arm(*k, nested))).collect();
            let spans: Vec<(u32, u32)> = kids.iter().map(|k| (ast.get(*k).lo, ast.get(*k).hi)).collect();
            let items = e.itemize(&spans, &texts, n.a + 1, n.hi, close, "}");
            let mut f = Format::new(nested, Tactic::Vertical);
            f.sep = "";
            f.align = false;
            f.preserve_newline = true;
            e.write_list(&items, &f)
        })?;
        Some(self.buf.cat(&[
            P::T(ident),
            P::S(open),
            P::N(nested.indent),
            P::T(list),
            P::N(shape.indent),
            P::S(close),
        ]))
    }

    fn select_arm(&mut self, id: Id, shape: Shape) -> R {
        let ast = self.ast;
        let n = ast.get(id);
        let [predicate, body] = [ast.kid(id, 0), ast.kid(id, 1)];
        let mut lhs = self.buf.cat(&[P::S("_")]);
        let mut end = n.lo + 1;
        if predicate != NONE {
            lhs = self.meta(predicate, shape)?;
            end = ast.get(predicate).hi;
        }
        if ast.has_comment(end, n.a) {
            if contains(last_line(ast.text(end, n.a).trim_ascii_end()), b"//") {
                return Some(self.source(id));
            }
            lhs = self.combine(lhs, Text::EMPTY, end, n.a, shape, true)?;
        }
        let t = match self.double_block(body) {
            Some(inner) => {
                let lo = ast.get(body).lo;
                let comment = rows(ast.text(n.a + 2, lo).trim_ascii(), true, shape, self.cfg);
                let comma = if n.b == 0 { "" } else { "," };
                let own_row =
                    !comment.is_empty() || self.cfg.options.control_brace_style == ControlBrace::AlwaysNextLine;
                let front = if own_row { 0 } else { self.extra_offset(lhs, shape) + 4 };
                let at = shape.offset_left(front + 1)?.sub_width(1 + comma.len())?;
                let t = self.expr(inner, at)?;
                let row = P::N(shape.indent);
                let comment = self.buf.bytes(&comment);
                let gap = if own_row { row } else { P::S(" ") };
                let next = if comment.is_empty() { P::S("") } else { row };
                // rustfmt writes `{unsafe { x }}`. The spaces of the source stay in front of a word.
                let joined = self.buf.get(t).starts_with(b"{") || ast.get(inner).lo == lo + 1;
                let (open, close) = if joined { ("{", "}") } else { ("{ ", " }") };
                self.buf.cat(&[
                    P::T(lhs),
                    P::S(" =>"),
                    gap,
                    P::T(comment),
                    next,
                    P::S(open),
                    P::T(t),
                    P::S(close),
                    P::S(comma),
                ])
            }
            None => self.arm_body(body, lhs, shape, false, false, n.a + 2)?,
        };
        let t = match self.branch_text(id, t) {
            Some(t) => Some(t),
            None => {
                let t = self.braced_arm(body, lhs, n.b != 0, shape);
                t.and_then(|t| self.branch_text(id, t))
            }
        };
        let t = t.filter(|t| self.keeps_comments(n.lo, n.hi, *t));
        Some(t.unwrap_or_else(|| self.source(id)))
    }

    /// The text of a branch with the braces and the comma of its source, because a macro with this name in another
    /// file can need them.
    fn branch_text(&mut self, id: Id, t: Text) -> R {
        let n = self.ast.get(id);
        let (old, new) = (
            self.branch_marks(self.ast.text(n.lo, n.hi)),
            self.branch_marks(&self.real(t)),
        );
        if old.0 != new.0 {
            return None;
        }
        Some(match (old.1, new.1) {
            (true, false) => self.buf.cat(&[P::T(t), P::S(",")]),
            (false, true) => t.cut(1),
            _ => t,
        })
    }

    /// Does a brace follow the first arrow, which is the arrow of the branch, and does a comma end the branch?
    fn branch_marks(&self, s: &[u8]) -> (bool, bool) {
        let (mut arrow, mut brace, mut last) = (false, None, Kind::Whitespace);
        for (kind, _) in words(s, self.edition) {
            if arrow && brace.is_none() {
                brace = Some(kind == Kind::Punct(b'{'));
            }
            arrow = last == Kind::Punct(b'=') && kind == Kind::Punct(b'>');
            last = kind;
        }
        (brace == Some(true), last == Kind::Punct(b','))
    }

    /// `lhs => { x }` for a block with one expression.
    fn braced_arm(&mut self, body: Id, lhs: Text, comma: bool, shape: Shape) -> R {
        let ast = self.ast;
        let b = ast.get(body);
        if b.kind != K::Block || b.kids.len != 1 || self.kind(ast.kid(body, 0)) != K::StExpr {
            return None;
        }
        let x = ast.kid(ast.kid(body, 0), 0);
        let comma = if comma { "," } else { "" };
        let front = self.extra_offset(lhs, shape) + 6;
        if let Some(at) = shape.offset_left(front).and_then(|s| s.sub_width(2 + comma.len()))
            && let Some(t) = self.expr(x, at)
            && !self.buf.is_multi(t)
        {
            return Some(
                self.buf
                    .cat(&[P::T(lhs), P::S(" => { "), P::T(t), P::S(" }"), P::S(comma)]),
            );
        }
        let nested = Shape::indented(self.cfg.max, shape.indent.deeper(self.cfg.tab));
        let t = self.expr(x, nested)?;
        Some(self.buf.cat(&[
            P::T(lhs),
            P::S(" => {"),
            P::N(nested.indent),
            P::T(t),
            P::N(shape.indent),
            P::S("}"),
            P::S(comma),
        ]))
    }

    /// The block that is the only statement of a plain block.
    fn double_block(&self, id: Id) -> Option<Id> {
        let n = self.ast.get(id);
        if n.kind != K::Block || n.flags != 0 || n.b != 0 || !self.ast.attrs(id).is_empty() || n.kids.len != 1 {
            return None;
        }
        let st = self.ast.get(self.ast.kid(id, 0));
        if st.kind != K::StExpr || st.flags != 0 {
            return None;
        }
        let inner = self.ast.kid(self.ast.kid(id, 0), 0);
        let i = self.ast.get(inner);
        let block = i.kind == K::Block && i.flags & !UNSAFE == 0 && !self.ast.has_outer_attr(inner);
        (block && !self.ast.has_comment(n.lo, i.lo) && !self.ast.has_comment(i.hi, n.hi)).then_some(inner)
    }
}
