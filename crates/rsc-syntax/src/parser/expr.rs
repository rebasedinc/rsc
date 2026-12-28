//! Expression precedence, conditions, blocks, and statement boundaries.

use super::{E, Mark, N, Parser, Scope};
use crate::{Edition, Kind};
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Boundary {
    Expression,
    Statement,
    MatchArm,
    ConstArgument,
}

const CAST_POWER: u8 = 12;

impl Parser<'_> {
    /// The result tells if the expression ends a statement without a semicolon.
    pub(super) fn expr(&mut self) -> bool {
        let outer = core::mem::replace(&mut self.in_condition, false);
        let previous = self.tree.errors.len();
        let grouped_let = outer && self.at(b"let");
        let blocklike = if self.depth >= super::FLATTEN_DEPTH && self.at(b"|") {
            // Closure parameters and the body already guard their own recursion.
            let m = self.mark();
            self.closure(true, Boundary::Expression);
            self.finish(m, N::Expression);
            self.expression_tail(m, true, false);
            false
        } else {
            self.binary(1, true, Boundary::Expression)
        };
        if grouped_let && self.at(b")") && self.tree.errors.len() == previous + 1 {
            let end = self.tree.offset(self.end);
            let error = &mut self.tree.errors[previous];
            if error.reason == E::Expected("let expression in a condition") {
                error.range.end = end;
            }
        }
        self.in_condition = outer;
        blocklike
    }

    // Finish the operand after its body has returned. A postfix can introduce another argument list.
    fn expression_tail(&mut self, m: Mark, structs: bool, block: bool) {
        if !self.closing() && !self.at(b",") && !self.at(b";") && !self.eof() {
            self.nested(|p| {
                p.tail(m, 1, structs, Boundary::Expression, block);
            });
        }
    }

    pub(super) fn block(&mut self) {
        self.block_inner(true);
    }

    // A field separator differs from the first colon of a path.
    fn field_head(&self) -> bool {
        self.name() && self.colon_behind(self.pos)
    }

    fn label_body(&self) -> bool {
        matches!(self.after_next(), b"loop" | b"while" | b"for" | b"{")
    }

    pub(super) fn block_inner(&mut self, inner_attributes: bool) {
        if self.lifetime() && self.following() == b":" && self.after_next() == b"{" {
            let label = self.pos;
            self.bump();
            self.bump();
            self.diagnostic_span(label, self.end, E::Expected("label before keyword"));
        }
        self.record(super::edit::Entry::Block(inner_attributes));
        let m = self.mark();
        if self.expect("{") {
            let scope = core::mem::replace(&mut self.scope, Scope::Block);
            if self.field_head() && !self.label_body() {
                self.nested(|p| p.missing_struct_path(m, true));
            } else {
                self.nested(|p| {
                    if inner_attributes {
                        p.inner_attrs();
                    }
                    p.statements();
                });
                self.expect("}");
            }
            self.scope = scope;
        }
        self.finish(m, N::Block);
    }

    pub(super) fn statements(&mut self) {
        while !self.eof() && !self.closing() {
            let before = self.pos;
            self.statement(true);
            if self.pos == before {
                self.recover("statement");
            }
        }
    }

    /// Read a statement. With `closed`, a semicolon must end one that needs it. A capture of a macro has none.
    pub(super) fn statement(&mut self, closed: bool) {
        self.record(super::edit::Entry::Statement);
        let m = self.mark();
        let attrs = self.attrs();
        self.conflict_marker();
        if self.at(b"}") || self.eof() || self.at(b";") && self.pos != m.token {
            if let Some(attrs) = attrs {
                self.attribute_error(attrs.last_start, self.end, "statement after attribute");
            }
            return;
        }
        if self.item_starts() {
            self.item(m);
            return;
        }
        if self.at(b"super") && self.following() == b"let" {
            self.unstable("super_let");
            self.bump();
        }
        let previous = self.tree.errors.len();
        if self.at(b"mut") && self.following() == b"let" {
            let start = self.pos;
            self.bump();
            self.diagnostic_span(start, self.pos + 1, E::Expected("let mut"));
        }
        if self.eat(b"let") {
            self.binding_pattern();
            if self.eat(b":") {
                self.ty();
            }
            let initialized = self.initializer();
            let operand = self.pos;
            if initialized {
                self.expr();
            }
            if self.at(b"else") {
                let expected = "parenthesized let-else initializer";
                if !initialized {
                    self.missing(expected);
                } else if self.word_at(self.end.saturating_sub(1)) == b"}" {
                    self.diagnostic_at(self.end - 1, E::Expected(expected));
                } else if self.tree.nodes.last().is_some_and(|n| n.kind == N::Binary)
                    && self.outer_operator().is_some_and(|op| matches!(op, b"&&" | b"||"))
                {
                    self.diagnostic_span(operand, self.end, E::Expected(expected));
                }
                self.bump();
                self.block();
            }
            if !self.eat(b";") && closed {
                self.missing_semicolon(";", previous);
            }
        } else if self.field_head() && self.label_body() {
            self.diagnostic_at(self.pos, E::Expected("lifetime label"));
            self.bump();
            self.bump();
            self.expr();
            self.eat(b";");
        } else if !self.eat(b";") {
            let start = self.pos;
            let blocklike = self.group_operand(Boundary::Statement);
            if self.at(b"else")
                && self.following() == b"{"
                && self.outer_operator() == Some(b"=")
                && matches!(self.word_at(start), b"&" | b"(" | b"[")
            {
                self.bump();
                self.block();
                self.diagnostic_span(start, self.end, E::Expected("let before destructuring assignment"));
                self.eat(b";");
            } else if !self.eat(b";") && closed && !blocklike && !self.at(b"}") {
                if self.end == start + 1 && self.word_at(start) == b"auto" && self.name() && self.following() == b"=" {
                    self.diagnostic_at(start, E::Expected("let"));
                } else {
                    self.missing_semicolon("semicolon", previous);
                }
            }
        }
        self.finish(m, N::Statement);
    }

    // Keep a comparison or match arrow intact when the grammar requires an initializer.
    pub(super) fn initializer(&mut self) -> bool {
        if self.at(b"==") || self.at(b"=>") {
            self.missing("=");
            self.advance(2);
            true
        } else {
            self.eat(b"=")
        }
    }

    pub(super) fn missing_semicolon(&mut self, expected: &'static str, previous: usize) {
        let gap = &self.tree.source[self.tree.offset(self.end)..self.tree.offset(self.pos)];
        if gap.contains(&b'\n')
            && !self.rejected_since(previous)
            && (self.at(b"}") && self.scope != Scope::File
                || self.at(b"#")
                || self.item_starts()
                || self.expr_starts() && !matches!(self.word(), b"_" | b"$") && !self.at(b"->"))
        {
            self.missing_after(expected);
        } else {
            self.missing(expected);
        }
    }

    // A block or parenthesis already bounds its first path. Calls, operators and nested
    // syntax still enter their own guarded argument, right operand or block.
    fn group_operand(&mut self, boundary: Boundary) -> bool {
        if self.depth >= super::FLATTEN_DEPTH && self.name() {
            self.binary_inner(1, true, boundary)
        } else {
            self.binary(1, true, boundary)
        }
    }

    fn binary(&mut self, min: u8, structs: bool, boundary: Boundary) -> bool {
        let mut blocklike = false;
        self.nested(|p| blocklike = p.binary_inner(min, structs, boundary));
        blocklike
    }

    fn binary_inner(&mut self, min: u8, structs: bool, boundary: Boundary) -> bool {
        let m = self.mark();
        self.attrs();
        let blocklike = if self.depth >= super::FLATTEN_DEPTH && self.simple_call_or_paren() {
            self.parenthesis_chain();
            false
        } else {
            self.prefix(structs, boundary)
        };
        self.tail(m, min, structs, boundary, blocklike)
    }

    pub(super) fn pattern_expression(&mut self, start: Mark) {
        if (matches!(self.word(), b"[" | b"." | b"+" | b"-" | b"*" | b"/" | b"%")
            || self.at(b"&") && !self.at(b"&&")
            || self.at(b">>") && !self.at(b">>=")
            || self.at(b"<<") && !self.at(b"<<="))
            && self.end > start.token
            && matches!(
                self.tree.leaves[(self.end - 1) as usize].kind,
                Kind::Ident | Kind::RawIdent | Kind::Literal(_)
            )
            && self.word_at(start.token) != b"_"
            && !self.at(b"..")
            && !(self.at(b"[") && self.following() == b"]")
        {
            // Keep a following pattern alternative outside this operand.
            let operator = self.pos;
            let previous = self.tree.errors.len();
            let binding = self.at(b".")
                && (0..start.token)
                    .rev()
                    .find(|&i| !Self::trivia(self.tree.leaves[i as usize].kind))
                    .is_some_and(|i| self.word_at(i) == b"let");
            self.tail(start, if binding { 6 } else { 7 }, true, Boundary::Expression, false);
            if self.tree.errors[previous..]
                .iter()
                .any(|d| d.rejects_parse() && d.reason != E::Expected("method call after generic arguments"))
            {
                self.diagnostic_at(operator, E::Expected("pattern"));
            } else {
                self.diagnostic_span(start.token, self.end, E::Expected("pattern"));
            }
        }
    }

    fn simple_call_or_paren(&self) -> bool {
        self.at(b"(") || self.name() && self.following() == b"("
    }

    // Store deeply nested calls and parenthesized expressions on a bounded heap stack.
    fn parenthesis_chain(&mut self) {
        let mut frames = Vec::new();
        while self.simple_call_or_paren() {
            if frames.len() == super::GROUP_LIMIT {
                self.stop_depth();
                break;
            }
            let m = self.mark();
            let kind = if self.name() {
                self.path(false);
                N::Postfix
            } else {
                N::Aggregate
            };
            self.bump();
            frames.push((m, kind));
        }
        if !self.at(b")") && !self.halted {
            let outer = core::mem::replace(&mut self.in_condition, false);
            self.group_operand(Boundary::Expression);
            self.in_condition = outer;
        }
        while let Some((m, kind)) = frames.pop() {
            if self.eat(b",") {
                self.list(")", Self::expr);
            } else {
                self.expect(")");
            }
            self.finish(m, kind);
            if !frames.is_empty() && !self.halted {
                self.tail(m, 1, true, Boundary::Expression, false);
            }
        }
    }

    fn tail(&mut self, m: Mark, min: u8, structs: bool, boundary: Boundary, mut blocklike: bool) -> bool {
        // A bare range completes this expression. An enclosing expression can still take a postfix.
        if self
            .tree
            .nodes
            .last()
            .is_some_and(|n| n.kind == N::Range && n.first == m.token)
        {
            return false;
        }
        let mut comparison = None;
        let mut previous_power = 0;
        loop {
            let before = self.tree.errors.len();
            let end = self.end;
            if self.at(b".") && !self.at(b"..") && self.takes_postfix(previous_power) || self.recover && self.at(b"->")
            {
                blocklike = self.member_access(m);
                if !blocklike && self.eat(b"(") {
                    self.call_arguments(m);
                    self.finish(m, N::Postfix);
                }
            } else if self.at(b"?") && self.takes_postfix(previous_power) {
                blocklike = false;
                let op = self.mark();
                self.bump();
                self.finish(op, N::Operator);
                self.finish(m, N::Postfix);
                if structs
                    && (self.name() && matches!(self.following(), b":" | b"(")
                        || self.literal() && self.following() == b":")
                {
                    self.ternary(op);
                }
            } else if boundary != Boundary::Expression && blocklike {
                break;
            } else if self.eat(b"(") {
                blocklike = false;
                self.call_arguments(m);
                self.finish(m, N::Postfix);
            } else if self.eat(b"[") {
                blocklike = false;
                let open = self.end - 1;
                self.expr();
                if self.at(b",")
                    && !self.rejected_since(before)
                    && self.tree.source[self.tree.offset(end)..self.tree.offset(open)].contains(&b'\n')
                {
                    self.diagnostic_at(open, E::Expected("semicolon before array"));
                }
                self.expect("]");
                self.finish(m, N::Postfix);
            } else {
                let Some((op, power)) = self.infix() else {
                    break;
                };
                if power < min || boundary == Boundary::ConstArgument && op.starts_with(b">") {
                    break;
                }
                if op == b"+" && self.at(b"++") || op == b"-" && self.postfix_decrement() {
                    let start = self.mark();
                    self.advance(2);
                    self.diagnostic_span(start.token, self.end, E::Expected("Rust expression operator"));
                    self.finish(start, N::Error);
                    continue;
                }
                if op == b".." && self.at(b"...") || op == b"<" && self.at(b"<-") {
                    self.missing("Rust expression operator");
                }
                if previous_power == power && power == 5 {
                    if let Some((start, end)) = comparison {
                        self.diagnostic_span(start, end, E::Expected("parentheses around chained operators"));
                    } else {
                        self.missing("parentheses around chained operators");
                    }
                }
                previous_power = power;
                let left_let = self
                    .tree
                    .nodes
                    .last()
                    .copied()
                    .filter(|n| n.first == m.token && matches!(n.kind, N::Let | N::LetChain));
                let op_mark = self.mark();
                self.eat(op);
                if matches!(op, b"==" | b"!=")
                    && self.end == self.pos
                    && self.at(b"=")
                    && !self.at(b"==")
                    && !self.at(b"=>")
                {
                    self.bump();
                    self.diagnostic_span(op_mark.token, self.end, E::Expected("Rust expression operator"));
                }
                let op_end = self.end;
                let previous = self.tree.errors.len();
                self.finish(op_mark, N::Operator);
                if op == b"as" {
                    let ty = self.pos;
                    self.cast_type();
                    if self.at(b"?") && matches!(self.word_at(ty), b"*" | b"&") {
                        previous_power = 0;
                        self.missing("pointer type without try operator");
                    }
                    if self.rejected_since(previous) && self.end > ty {
                        let angle = self.significant(ty + 1);
                        if self.word_at(angle) == b"<"
                            && matches!(
                                self.kind_at(self.significant(angle + 1)),
                                Some(Kind::Literal(_) | Kind::Punct(b'<'))
                            )
                        {
                            let width = 1 + u32::from(self.word_at(angle + 1) == b"<");
                            self.diagnostic_span(
                                angle,
                                angle + width,
                                E::Expected("parenthesized cast before comparison or shift"),
                            );
                        }
                    }
                } else if !matches!(op, b".." | b"..=") || self.expr_starts() && (structs || !self.at(b"{")) {
                    let rhs_boundary = if op.starts_with(b"..") || boundary == Boundary::ConstArgument && power != 1 {
                        boundary
                    } else {
                        Boundary::Expression
                    };
                    let rhs_block = self.binary(power + u8::from(power != 1), structs, rhs_boundary);
                    if rhs_block && rhs_boundary != Boundary::Expression && self.at(b"[") {
                        self.missing("parenthesized range operand");
                    }
                } else if op == b"..=" {
                    self.diagnostic_span(op_mark.token, op_end, E::Expected("range end"));
                }
                comparison = (power == 5 && !self.rejected_since(previous)).then_some((op_mark.token, op_end));
                let right_let = self
                    .tree
                    .nodes
                    .last()
                    .copied()
                    .filter(|n| matches!(n.kind, N::Let | N::LetChain));
                let chain = left_let.is_some() || right_let.is_some();
                if chain && op != b"&&" && !self.rejected_since(previous) {
                    if power == 1
                        && left_let.is_some_and(|n| n.kind == N::LetChain)
                        && let Some(first) = self.tree.nodes[m.node as usize..].iter().find(|n| n.kind == N::Let)
                    {
                        self.diagnostic_span(first.first, first.end, E::Expected("let condition outside assignment"));
                    } else {
                        self.diagnostic_span(op_mark.token, op_end, E::Expected("conjunction in let condition"));
                    }
                } else if chain && op == b"&&" && !self.chain_allowed {
                    // Each previous conjunction has already reported its let operands.
                    for node in [left_let, right_let].into_iter().flatten() {
                        if node.kind == N::Let {
                            self.diagnostic_span(node.first, node.end, E::Expected("Rust 2024 let chain"));
                        }
                    }
                }
                let range = op.starts_with(b"..");
                self.finish(
                    m,
                    if range {
                        N::Range
                    } else if chain {
                        N::LetChain
                    } else {
                        N::Binary
                    },
                );
                if range {
                    return false;
                }
                blocklike = false;
                continue;
            }
            if previous_power == CAST_POWER && !self.rejected_since(before) {
                self.diagnostic_span(m.token, end, E::Expected("parenthesized cast before postfix operator"));
                previous_power = 0;
            }
        }
        blocklike
    }

    // The operand of an operator takes each postfix, so the expression around the operator takes none. Only a range without
    // an end leaves one, and rustc rejects `a = .. .b()`. A postfix behind a cast gets a better error.
    fn takes_postfix(&self, power: u8) -> bool {
        let last = self.tree.nodes.last();
        power == CAST_POWER || !last.is_some_and(|n| matches!(n.kind, N::Prefix | N::Binary | N::Let | N::LetChain))
    }

    // After a try operator, two values separated by a colon need an if expression.
    fn ternary(&mut self, op: Mark) {
        let start = self.pos;
        let line_break = self.tree.source[self.tree.offset(self.end)..self.tree.offset(self.pos)].contains(&b'\n');
        let name = self.name();
        let before = self.tree.errors.len();
        self.expr();
        let colon = self.pos;
        if !self.eat(b":") || !self.expr_starts() {
            if line_break {
                self.diagnostic_span(op.token + 1, op.token + 1, E::Expected("semicolon"));
            } else {
                self.diagnostic_at(start, E::Expected("operator after try expression"));
            }
            return;
        }
        let joint = name && colon == start + 1 && self.pos == colon + 1 && self.name();
        self.expr();
        if joint {
            self.diagnostic_at(colon, E::Expected("path separator"));
        } else if !self.rejected_since(before) {
            self.diagnostic_span(op.token, self.end, E::Expected("if expression"));
        }
    }

    // The grammar can split punctuation. Highlight the operator at the cursor without consuming it.
    pub(super) fn unexpected_punctuation(&self) -> u32 {
        if self.at(b"...") {
            3
        } else if self.at(b"::") || self.at(b"->") || self.at(b"<-") {
            2
        } else {
            self.infix().map_or(1, |(op, _)| self.matched_tokens(op))
        }
    }

    // A joint comparison or assignment cannot split into a prefix and a second operand here.
    pub(super) fn reject_infix(&mut self, expected: &'static str) -> bool {
        let invalid = match self.current() {
            Some(Kind::Punct(b'<')) => self.at(b"<=") || self.at(b"<<=") || self.at(b"<-"),
            Some(Kind::Punct(b'-')) => self.at(b"-=") || self.at(b"->"),
            Some(Kind::Punct(b'!' | b'&' | b'*' | b'|')) => self.word_at(self.pos + 1) == b"=",
            _ => false,
        };
        if invalid {
            let m = self.mark();
            self.advance(self.unexpected_punctuation());
            self.diagnostic_span(m.token, self.end, E::Expected(expected));
            self.finish(m, N::Error);
        }
        invalid
    }

    // A closing angle ends a const argument. An assignment instead takes a complete expression.
    pub(super) fn unbraced_const(&mut self, start: Mark) {
        let previous = self.tree.errors.len();
        if self.at(b"|") {
            if self.at(b"||") && self.after_next() == b">" {
                self.eat(b"||");
            } else {
                self.closure(true, Boundary::ConstArgument);
            }
        } else if self.at(b"..=") {
            self.eat(b"..=");
            self.binary(10, true, Boundary::ConstArgument);
        } else if self.pos == start.token || self.end == start.token + 1 && self.word_at(start.token) == b"-" {
            self.binary(10, true, Boundary::Expression);
        } else {
            self.tail(start, 1, true, Boundary::ConstArgument, false);
        }
        if !self.rejected_since(previous) {
            self.diagnostic_span(start.token, self.end, E::Expected("braced const argument"));
        }
    }

    pub(super) fn infix(&self) -> Option<(&'static [u8], u8)> {
        let Some(Kind::Punct(first)) = self.current() else {
            return (self.word() == b"as").then_some((b"as", CAST_POWER));
        };
        let options: &[(&'static [u8], u8)] = match first {
            b'=' => &[(b"=>", 0), (b"==", 5), (b"=", 1)],
            b'.' => &[(b"..=", 2), (b"..", 2)],
            b'|' => &[(b"||", 3), (b"|=", 1), (b"|", 6)],
            b'&' => &[(b"&&", 4), (b"&=", 1), (b"&", 8)],
            b'!' => &[(b"!=", 5)],
            b'^' => &[(b"^=", 1), (b"^", 7)],
            b'<' => &[(b"<<=", 1), (b"<<", 9), (b"<=", 5), (b"<", 5)],
            b'>' => &[(b">>=", 1), (b">>", 9), (b">=", 5), (b">", 5)],
            b'+' => &[(b"+=", 1), (b"+", 10)],
            b'-' if !self.recover && self.at(b"->") => &[],
            b'-' => &[(b"-=", 1), (b"-", 10)],
            b'*' => &[(b"*=", 1), (b"*", 11)],
            b'/' => &[(b"/=", 1), (b"/", 11)],
            b'%' => &[(b"%=", 1), (b"%", 11)],
            _ => return None,
        };
        options
            .iter()
            .copied()
            .find(|(op, _)| op.len() == 1 || self.joint_tokens(&op[1..]) != 0)
    }

    pub(super) fn expr_starts(&self) -> bool {
        self.path_start()
            || self.at(b"..")
            || self.lifetime()
            || matches!(self.current(), Some(Kind::Literal(_)))
            || matches!(
                self.word(),
                b"(" | b"["
                    | b"{"
                    | b"-"
                    | b"!"
                    | b"*"
                    | b"&"
                    | b"|"
                    | b"<"
                    | b"true"
                    | b"false"
                    | b"if"
                    | b"match"
                    | b"while"
                    | b"for"
                    | b"loop"
                    | b"return"
                    | b"break"
                    | b"continue"
                    | b"yield"
                    | b"move"
                    | b"async"
                    | b"unsafe"
                    | b"const"
                    | b"try"
                    | b"let"
                    | b"gen"
                    | b"do"
                    | b"use"
                    | b"static"
                    | b"_"
            )
    }

    // A second minus can start a valid negative operand, as in x--y.
    fn postfix_decrement(&self) -> bool {
        if !self.at(b"--") {
            return false;
        }
        let next = self.significant(self.pos + 2);
        match self.word_at(next) {
            b"." => self.word_at(next + 1) != b".",
            b"" | b";" | b"," | b")" | b"]" | b"}" | b"+" | b">" | b"?" => true,
            _ => false,
        }
    }

    fn member_access(&mut self, m: Mark) -> bool {
        let op = self.mark();
        if self.eat(b"->") {
            self.diagnostic_span(op.token, self.end, E::Expected("."));
        } else {
            self.bump();
        }
        self.finish(op, N::Operator);
        // The number in `x.0. f()` holds the dot of the next field or method.
        let mut dot = true;
        while dot && matches!(self.current(), Some(Kind::Literal(_))) {
            dot = self.word().ends_with(b".");
            self.tuple_index();
        }
        if !dot {
            self.finish(m, N::Postfix);
            return false;
        }
        if self.at(b"match") {
            self.unstable("postfix_match");
            self.bump();
            self.match_arms();
            self.finish(m, N::Expression);
            return true;
        } else if self.name() || matches!(self.word(), b"await" | b"use" | b"yield") {
            if self.at(b"yield") {
                self.unstable("postfix_yield");
            }
            if self.at(b"use") {
                self.unstable("ergonomic_clones");
            }
            self.bump();
            if self.eat(b"::") {
                let separator = self.end - 2;
                let start = self.pos;
                let before = self.tree.errors.len();
                let displaced = self.name() && self.following() == b"<";
                if displaced {
                    self.bump();
                }
                self.generics(false);
                if displaced && !self.rejected_since(before) {
                    if self.at(b"(") {
                        self.diagnostic_span(start, self.end, E::Expected("angle brackets around generic arguments"));
                    } else {
                        self.diagnostic_span(separator, separator + 2, E::Expected("method call"));
                    }
                } else if !self.at(b"(") && !self.rejected_since(before) {
                    if self.at(b">") {
                        let extra = self.pos;
                        while self.eat(b">") {}
                        self.diagnostic_span(extra, self.end, E::Expected("method call after generic arguments"));
                    } else {
                        self.diagnostic_span(start, self.end, E::Expected("method call after generic arguments"));
                    }
                }
            }
        } else {
            self.missing("field or method");
        }
        self.finish(m, N::Postfix);
        false
    }

    fn prefix_operator(&mut self, structs: bool, boundary: Boundary) {
        let op = self.mark();
        let reference = self.at(b"&");
        self.bump();
        let lifetime = reference && self.lifetime() && self.following() != b":";
        if lifetime {
            self.bump();
        }
        if reference {
            if self.at(b"raw") && matches!(self.following(), b"const" | b"mut") {
                self.bump();
                self.bump();
            } else {
                self.pin_mut();
            }
        }
        self.finish(op, N::Operator);
        let previous = self.tree.errors.len();
        // The block of the operand still ends a statement. A braced macro call does only at the start.
        let inner = match boundary {
            Boundary::Statement | Boundary::MatchArm => Boundary::MatchArm,
            _ => Boundary::Expression,
        };
        let block = self.binary(13, structs, inner);
        if block && inner == Boundary::MatchArm && (self.at(b"(") || self.at(b"[")) {
            self.missing("parenthesized operand");
        }
        if lifetime && !self.rejected_since(previous) {
            self.diagnostic_span(op.token, self.end, E::Expected("borrow without a lifetime"));
        }
    }

    fn if_branches(&mut self, boundary: Boundary) {
        let mut branches = Vec::new();
        loop {
            let keyword = self.end - 1;
            let before = self.tree.errors.len();
            let brace = self.at(b"{");
            self.condition(false);
            if !self.at(b"{") && !self.rejected_since(before) {
                if brace {
                    self.diagnostic_span(keyword + 1, keyword + 1, E::Expected("condition"));
                } else if self.at(b"else") {
                    self.diagnostic_at(keyword, E::Expected("if body"));
                } else if let [.., rhs, head, _] = self.tree.nodes.as_slice()
                    && head.kind == N::Binary
                {
                    if rhs.kind == N::Block {
                        self.diagnostic_at(keyword, E::Expected("if body"));
                    } else if self.word_at(rhs.first) == b"if"
                        && let Some(op) = rhs.edge.checked_sub(1).and_then(|i| self.tree.nodes.get(i as usize))
                        && op.kind == N::Operator
                        && self.word_at(op.first) == b"&"
                    {
                        self.diagnostic_span(
                            op.end,
                            self.significant(rhs.first + 1),
                            E::Expected("condition without a second if"),
                        );
                    }
                }
            }
            // A single name inside the first braces is ambiguous until a second block follows it.
            let shorthand = if boundary == Boundary::Expression && self.at(b"{") && self.after_next() == b"}" {
                let first = self.significant(self.pos + 1);
                self.tree
                    .nodes
                    .iter()
                    .rev()
                    .skip(1)
                    .take(2)
                    .find(|n| n.kind == N::Path && n.end == self.end)
                    .filter(|_| self.name_at(first))
                    .map(|n| n.first)
            } else {
                None
            };
            if self.lifetime() && self.following() == b"{" {
                let start = self.pos;
                self.bump();
                self.block();
                self.diagnostic_span(start, self.end, E::Expected("labeled block"));
            } else {
                self.block();
            }
            if let Some(path) = shorthand
                && self.at(b"{")
                && !self.rejected_since(before)
            {
                self.diagnostic_span(path, self.end, E::Expected("parenthesized struct literal"));
                self.block();
            }
            if !self.eat(b"else") {
                break;
            }
            let branch = self.mark();
            if !self.eat(b"if") {
                self.block();
                break;
            }
            branches.push(branch);
        }
        for branch in branches.into_iter().rev() {
            self.finish(branch, N::Expression);
        }
    }

    fn for_head(&mut self) {
        let start = self.pos;
        let before = self.tree.errors.len();
        self.guard_pattern();
        // A tuple pattern closes before "in". Confirm a misplaced pair only after the iterator.
        let wrapped = self.word_at(start) == b"("
            && self.at(b"in")
            && self.tree.errors[before..]
                .last()
                .is_some_and(|e| e.reason == E::Expected(")"));
        let after_pattern = self.tree.errors.len();
        if !self.eat(b"in") {
            if self.at(b":") || self.rejected_since(before) {
                self.missing("in");
            } else {
                self.diagnostic_span(self.end, self.pos, E::Expected("in"));
            }
        }
        let iterator = self.pos;
        let block = self.binary(1, false, Boundary::Expression);
        if block && self.word_at(iterator) == b"{" && !self.at(b"{") && !self.rejected_since(before) {
            self.diagnostic_span(iterator, iterator, E::Expected("iterator before loop body"));
        }
        if wrapped && !self.rejected_since(after_pattern) && self.eat(b")") {
            self.tree.errors.remove(after_pattern - 1);
            self.diagnostic_at(start, E::Expected("for loop without enclosing parentheses"));
        }
    }

    fn loop_body(&mut self) {
        self.block();
        if self.at(b"else") && matches!(self.following(), b"{" | b"if") {
            let start = self.pos;
            let previous = self.tree.errors.len();
            self.bump();
            if self.eat(b"if") {
                self.if_branches(Boundary::Statement);
            } else {
                self.block();
            }
            if !self.rejected_since(previous) {
                self.diagnostic_span(start, self.end, E::Expected("loop without else"));
            }
        }
    }

    fn prefix_await(&mut self, structs: bool) {
        let start = self.pos;
        self.bump();
        let previous = self.tree.errors.len();
        if self.eat(b"!") {
            if self.expect("(") {
                self.expr();
                self.expect(")");
            }
        } else if self.at(b"{") {
            self.block();
        } else {
            self.eat(b"?");
            self.binary(1, structs, Boundary::Expression);
        }
        if !self.rejected_since(previous) {
            self.diagnostic_span(start, self.end, E::Expected("postfix await"));
        }
    }

    fn call_arguments(&mut self, call: Mark) {
        // Only a path can introduce a struct. Require a complete field list before suggesting braces.
        let mut fields = self
            .tree
            .nodes
            .last()
            .is_some_and(|n| n.kind == N::Path && n.first == call.token);
        let previous = self.tree.errors.len();
        let mut colon = None;
        self.list(")", |p| {
            let start = p.pos;
            let name = fields && p.name();
            let base = fields && p.at(b"..");
            if fields && p.colon_behind(p.pos) {
                if name || matches!(p.current(), Some(Kind::Literal(crate::Literal::Integer(_)))) {
                    p.bump();
                    colon.get_or_insert(p.pos);
                    p.bump();
                    p.expr();
                    return;
                }
                if matches!(p.word(), b"_" | b"self" | b"Self" | b"true" | b"false") {
                    p.missing("field name");
                }
            }
            p.expr();
            if p.name() && p.following() == b"(" && !p.rejected_since(previous) {
                // A second call is missing its separator. A malformed call has its own error.
                let next = p.pos;
                p.expr();
                if !p.rejected_since(previous) {
                    p.diagnostic_at(next, E::Expected("argument separator"));
                }
            }
            if base && p.at(b",") && p.colon_behind(p.significant(p.pos + 1)) {
                p.diagnostic_span(start, p.end, E::Expected("base after struct fields"));
            }
            fields = name && p.end == start + 1 || base && p.at(b")");
            if p.at(b";") && !p.rejected_since(previous) {
                p.closure_statements(start);
            }
        });
        if let Some(first) = colon {
            if fields && !self.rejected_since(previous) && !self.has_damage(call.token, self.end) {
                self.diagnostic_span(call.token, self.end, E::Expected("braces around struct fields"));
            } else {
                self.diagnostic_at(first, E::Expected("positional argument"));
            }
        }
    }

    fn closure_statements(&mut self, start: u32) {
        // The last child of the closure is the body. Its preceding pipe closes the parameter list.
        let [.., body, root] = self.tree.nodes.as_slice() else {
            return;
        };
        let body = if root.kind == N::Aggregate && self.word_at(start) == b"(" && body.kind == N::Expression {
            let Some(body) = self.tree.nodes.iter().rev().nth(2) else {
                return;
            };
            body
        } else if root.kind == N::Expression {
            body
        } else {
            return;
        };
        if root.first != start || body.first <= start {
            return;
        }
        let Some(pipe) = (start..body.first)
            .rev()
            .find(|&i| !Self::trivia(self.tree.leaves[i as usize].kind))
        else {
            return;
        };
        if self.word_at(pipe) != b"|" {
            return;
        }
        let first = if pipe > start && self.word_at(pipe - 1) == b"|" {
            pipe - 1
        } else {
            pipe
        };
        let previous = self.tree.errors.len();
        while self.eat(b";") {
            if self.at(b"let") {
                self.statement(true);
                break;
            }
            if !self.expr_starts() {
                break;
            }
            self.expr();
        }
        if !self.rejected_since(previous) {
            self.diagnostic_span(first, pipe + 1, E::Expected("braces around closure body"));
        }
    }

    // A brace in a condition normally starts a block. A field separator rules that out.
    fn brace_separator(&self, arrays: bool) -> Option<u32> {
        let first = self.significant(self.pos + 1);
        let kind = self.kind_at(first)?;
        let name = matches!(kind, Kind::Ident | Kind::RawIdent);
        let sep = self.significant(first + 1);
        match self.word_at(sep) {
            b":" if name && self.word_at(sep + 1) != b":" => Some(sep),
            b"," if name
                || arrays && matches!(kind, Kind::Literal(_)) && self.word_at(self.significant(sep + 1)) != b"}" =>
            {
                Some(sep)
            }
            _ => None,
        }
    }

    fn missing_struct_path(&mut self, m: Mark, block: bool) {
        let previous = self.tree.errors.len();
        let sep = self.significant(self.pos + 1);
        self.struct_fields();
        if !self.rejected_since(previous) {
            self.diagnostic_span(m.token, self.end, E::Expected("struct path"));
        } else if block {
            self.diagnostic_at(sep, E::Expected("semicolon"));
        }
    }

    fn struct_fields(&mut self) {
        self.list("}", |p| {
            p.attrs();
            p.conflict_marker();
            let start = p.pos;
            if p.at(b"..") {
                if p.at(b"...") || p.at(b"..=") {
                    p.missing("..");
                    p.advance(3);
                } else {
                    p.advance(2);
                }
                let previous = p.tree.errors.len();
                if !p.at(b"}") {
                    p.expr();
                }
                if p.at(b",") && !p.rejected_since(previous) {
                    p.diagnostic_span(start, p.end, E::Expected("closing brace after base expression"));
                }
                return;
            }
            let numeric = matches!(p.current(), Some(Kind::Literal(_)));
            if p.name() || numeric {
                p.bump();
            } else {
                p.missing("field");
            }
            if p.eat(b":") {
                p.expr();
            } else if numeric {
                p.diagnostic_at(start, E::Expected("numeric field initializer"));
            }
        });
    }

    fn expression_path(&mut self) {
        self.path(false);
        if self.at(b"<") {
            let argument = self.significant(self.pos + 1);
            if matches!(self.kind_at(argument), Some(Kind::Lifetime | Kind::RawLifetime)) {
                let after = self.significant(argument + 1);
                let rest = &self.tree.source[self.tree.offset(after)..];
                if rest.starts_with(b",")
                    || rest.starts_with(b">") && !rest.starts_with(b">>") && !rest.starts_with(b">=")
                {
                    self.missing("::");
                    self.generics(false);
                }
            }
        }
        if !self.at(b">") || self.word_at(self.end.saturating_sub(1)) != b">" {
            return;
        }
        // Extra angles before a path separator belong to the same diagnostic, even across trivia.
        let mut next = self.pos;
        let mut end = next;
        while self.word_at(next) == b">" {
            end = next + 1;
            next = self.significant(end);
        }
        if self.tree.source[self.tree.offset(next)..].starts_with(b"::") {
            self.diagnostic_span(self.pos, end, E::Expected("path separator"));
            self.advance(end - self.pos);
            self.path(false);
        } else if self.end == self.pos && self.at(b">>") {
            // Splitting a joint >> to close an argument leaves one >. It cannot join the next token again.
            let closed = self.tree.leaves[..self.end as usize]
                .iter()
                .rev()
                .take_while(|t| t.kind == Kind::Punct(b'>'))
                .count();
            if closed % 2 == 1 {
                self.bump();
                self.missing("expression");
            }
        }
    }

    pub(super) fn decimal_after_dot(&self) -> bool {
        let word = self.word_at(self.pos + 1);
        let digits = word
            .strip_suffix(b"f32")
            .or_else(|| word.strip_suffix(b"f64"))
            .unwrap_or(word);
        digits.first().is_some_and(u8::is_ascii_digit) && digits.iter().all(|c| c.is_ascii_digit() || *c == b'_')
    }

    fn prefix(&mut self, structs: bool, boundary: Boundary) -> bool {
        let m = self.mark();
        let mut blocklike = false;
        if self.reject_infix("expression") {
            return false;
        }
        let role = if self.at(b"..") {
            let mut ranges = Vec::new();
            let (inclusive, last) = loop {
                if self.at(b"...") {
                    self.missing("range expression operator");
                }
                let op = self.mark();
                let inclusive = self.eat(b"..=");
                if !inclusive {
                    self.eat(b"..");
                }
                self.finish(op, N::Operator);
                if op.token != m.token {
                    ranges.push(op);
                }
                if !self.at(b"..") {
                    break (inclusive, op.token);
                }
            };
            if self.expr_starts() && (structs || !self.at(b"{")) {
                let rhs_block = self.binary(3, structs, boundary);
                if rhs_block && boundary != Boundary::Expression && self.at(b"[") {
                    self.missing("parenthesized range operand");
                }
            } else if inclusive {
                self.diagnostic_span(last, self.end, E::Expected("range end"));
            }
            for start in ranges.into_iter().rev() {
                self.finish(start, N::Range);
            }
            N::Range
        } else if self.at(b".") && self.decimal_after_dot() {
            self.advance(2);
            self.diagnostic_span(m.token, self.end, E::Expected("integer part of float"));
            N::Error
        } else if self.at(b"+") && self.following() == b"+" {
            self.bump();
            self.bump();
            let end = self.end;
            let previous = self.tree.errors.len();
            self.binary(13, structs, Boundary::Expression);
            if !self.rejected_since(previous) {
                self.diagnostic_span(m.token, end, E::Expected("Rust expression operator"));
            }
            N::Error
        } else if self.current() == Some(Kind::ForcedKeyword)
            && match self.word() {
                b"offset_of" | b"type_ascribe" | b"gca" | b"raw_handle" | b"wrap_binder" | b"unwrap_binder" => true,
                // The pin rejects this form in source.
                b"format_args" | b"format_args_nl" => self.stream.is_some(),
                _ => false,
            }
        {
            self.internal_syntax();
            N::Expression
        } else if matches!(self.word(), b"-" | b"!" | b"*" | b"&") {
            self.prefix_operator(structs, boundary);
            N::Prefix
        } else if self.literal() {
            self.bump();
            N::Literal
        } else if self.at(b"(") {
            let captured = self.captured();
            self.bump();
            let before = self.tree.errors.len();
            // A captured block ends a statement or a match arm like a written one.
            self.list(")", |p| blocklike = p.expr() && captured);
            if self.at(b"::")
                && !self.rejected_since(before)
                && self.tree.nodes[m.node as usize..].iter().all(|n| match n.kind {
                    N::Path | N::Aggregate | N::Prefix | N::Binary => true,
                    N::Operator => matches!(self.word_at(n.first), b"&" | b"+"),
                    N::Literal => self.word_at(n.first - 1) == b";",
                    _ => false,
                })
            {
                self.diagnostic_span(m.token, self.end, E::Expected("angle brackets around type"));
                self.path(false);
            }
            N::Aggregate
        } else if self.eat(b"[") {
            if !self.eat(b"]") {
                let start = self.pos;
                let previous = self.tree.errors.len();
                self.expr();
                let mut single_type = self
                    .tree
                    .nodes
                    .last()
                    .is_some_and(|n| n.kind == N::Path || n.kind == N::Prefix && self.word_at(start) == b"&")
                    || self.word_at(start) == b"_" && self.end == start + 1;
                if self.eat(b";") {
                    self.expr();
                    self.expect("]");
                } else if self.eat(b",") {
                    single_type &= self.at(b"]");
                    self.list("]", Self::expr);
                } else {
                    self.expect("]");
                }
                if single_type && self.at(b"::") && !self.rejected_since(previous) {
                    self.diagnostic_span(m.token, self.end, E::Expected("angle brackets around type"));
                    self.path(false);
                }
            }
            N::Aggregate
        } else if self.at(b"{") {
            if let Some(sep) = self.brace_separator(true) {
                self.bump();
                if self.word_at(sep) == b"," {
                    let previous = self.tree.errors.len();
                    self.list("}", Self::expr);
                    if !self.rejected_since(previous) {
                        self.diagnostic_span(m.token, self.end, E::Expected("array brackets"));
                    }
                } else {
                    self.missing_struct_path(m, false);
                }
                N::Error
            } else {
                self.block();
                return true;
            }
        } else if self.lifetime() {
            if self.word() == b"'static" || self.word() == b"'_" {
                self.missing("label name");
            }
            self.take_lifetime();
            let colon = !self.at(b"::") && self.eat(b":");
            if !matches!(self.word(), b"while" | b"for" | b"loop" | b"{") {
                if !colon {
                    self.missing(":");
                    self.finish(m, N::Error);
                    return false;
                }
                self.missing("labeled loop or block");
            }
            let previous = self.tree.errors.len();
            let mut block = false;
            self.nested(|p| block = p.prefix(structs, boundary));
            if !colon && !self.rejected_since(previous) {
                self.diagnostic_span(m.token, self.end, E::Expected(":"));
            }
            return block;
        } else if self.eat(b"if") {
            self.if_branches(boundary);
            blocklike = true;
            N::Expression
        } else if self.eat(b"while") {
            self.condition(false);
            self.loop_body();
            blocklike = true;
            N::Expression
        } else if self.at(b"for") && self.following() == b"<" {
            self.unstable("closure_lifetime_binder");
            self.bump();
            self.generics(true);
            self.closure_or_block(structs);
            N::Expression
        } else if self.eat(b"for") {
            if self.at(b"await") && self.token_edition() >= Edition::E2018 {
                self.unstable("async_for_loop");
                self.bump();
            }
            self.for_head();
            self.loop_body();
            blocklike = true;
            N::Expression
        } else if self.eat(b"loop") {
            self.loop_body();
            blocklike = true;
            N::Expression
        } else if self.eat(b"match") {
            self.binary(1, false, Boundary::Expression);
            self.match_arms();
            blocklike = true;
            N::Expression
        } else if self.eat(b"let") {
            if !self.in_condition {
                self.diagnostic_at(m.token, E::Expected("let expression in a condition"));
            }
            self.pattern(true);
            if !self.initializer() {
                self.missing("=");
            }
            self.binary(5, structs, Boundary::Expression);
            N::Let
        } else if self.at(b"await") && self.token_edition() >= Edition::E2018 {
            self.prefix_await(structs);
            N::Error
        } else if self.at(b"do") && self.following() == b"catch" && self.after_next() == b"{" {
            self.bump();
            self.bump();
            self.diagnostic_span(m.token, self.end, E::Expected("try"));
            self.block();
            blocklike = true;
            N::Error
        } else if self.at(b"do") && self.following() == b"yeet" {
            self.unstable("yeet_expr");
            self.bump();
            self.bump();
            if self.expr_starts() && (structs || !self.at(b"{")) {
                self.binary(1, structs, Boundary::Expression);
            }
            N::Expression
        } else if matches!(self.word(), b"break" | b"continue" | b"return" | b"yield" | b"become") {
            let keyword = self.word();
            if keyword == b"yield" {
                self.unstable("yield_expr");
            }
            if keyword == b"become" {
                self.unstable("explicit_tail_calls");
            }
            self.bump();
            let labeled = keyword == b"break" && self.lifetime() && self.following() == b":";
            if matches!(keyword, b"break" | b"continue") && self.lifetime() && !labeled {
                self.bump();
            }
            if keyword != b"continue" && self.expr_starts() && (structs || !self.at(b"{")) {
                let start = self.pos;
                let name = self.name();
                self.binary(1, structs, Boundary::Expression);
                if labeled {
                    self.diagnostic_span(start, self.end, E::Expected("parenthesized labeled expression"));
                } else if keyword == b"break"
                    && name
                    && self.end == start + 1
                    && matches!(self.current(), Some(Kind::Literal(_)))
                {
                    self.diagnostic_at(start, E::Expected("lifetime label"));
                }
            }
            N::Expression
        } else if (self.at(b"async")
            && self.token_edition() == Edition::E2015
            && matches!(self.following(), b"move" | b"use")
            || self.at(b"move") && self.following() == b"async")
            && matches!(self.after_next(), b"{" | b"|")
        {
            self.bump();
            self.bump();
            self.diagnostic_span(m.token, self.end, E::Expected("async qualifiers"));
            if self.at(b"|") {
                self.closure(structs, Boundary::Expression);
            } else {
                self.block();
                blocklike = true;
            }
            N::Error
        } else if self.at(b"move") && self.following() == b"(" {
            self.unstable("move_expr");
            self.bump();
            self.bump();
            self.expr();
            self.expect(")");
            N::Expression
        } else if self.at(b"try")
            && self.token_edition() >= Edition::E2018
            && self.following() == b"!"
            && self.after_next() == b"("
        {
            // The legacy macro takes opaque input. Its trailing operators are separate syntax.
            self.bump();
            self.bump();
            if self.token_tree() {
                self.diagnostic_span(m.token, self.end, E::Expected("expression"));
            }
            N::Error
        } else if self.at(b"try")
            && self.token_edition() >= Edition::E2018
            && matches!(self.following(), b"{" | b"bikeshed")
        {
            let typed = self.following() == b"bikeshed";
            self.unstable(if typed {
                "try_blocks_heterogeneous"
            } else {
                "try_blocks"
            });
            self.bump();
            if typed {
                self.bump();
                self.ty();
            }
            self.block();
            blocklike = true;
            N::Expression
        } else if self.eat(b"unsafe") || self.at(b"const") && self.following() == b"{" && self.eat(b"const") {
            self.block();
            blocklike = true;
            N::Expression
        } else if self.at(b"|")
            || matches!(self.word(), b"move" | b"use" | b"static" | b"const")
            || self.at(b"async") && self.token_edition() >= Edition::E2018
            || self.at(b"gen") && self.token_edition() >= Edition::E2024
        {
            self.closure_or_block(structs);
            N::Expression
        } else if self.eat(b"_") {
            if structs && self.at(b"{") && matches!(self.after_next(), b":" | b",") {
                let previous = self.tree.errors.len();
                self.bump();
                self.struct_fields();
                if !self.rejected_since(previous) {
                    self.diagnostic_at(m.token, E::Expected("struct path"));
                }
            }
            N::Expression
        } else if self.path_start() || self.at(b"<") {
            let qualified = self.at(b"<");
            if self.at(b"$") && self.following() != b"crate" {
                self.missing("expression");
            }
            self.expression_path();
            let path_end = self.end;
            if self.macro_bang() {
                if qualified {
                    self.diagnostic_span(m.token, path_end, E::Expected("unqualified macro path"));
                }
                blocklike = self.at(b"{") && boundary != Boundary::MatchArm;
                self.token_tree();
                N::Expression
            } else if self.at(b"{") {
                let previous = self.tree.errors.len();
                let separator = if structs {
                    None
                } else if let Some(sep) = self.brace_separator(false) {
                    Some(sep)
                } else {
                    return false;
                };
                self.bump();
                self.struct_fields();
                if let Some(sep) = separator {
                    if self.rejected_since(previous) {
                        self.diagnostic_at(sep, E::Expected("block or match arm"));
                    } else {
                        self.diagnostic_span(m.token, self.end, E::Expected("parenthesized struct literal"));
                    }
                }
                N::Aggregate
            } else {
                return false;
            }
        } else {
            self.missing("expression");
            return false;
        };
        self.finish(m, role);
        blocklike
    }

    fn condition(&mut self, structs: bool) {
        let m = self.mark();
        let outer = core::mem::replace(&mut self.in_condition, true);
        let allowed = structs || self.token_edition() >= Edition::E2024;
        let previous = core::mem::replace(&mut self.chain_allowed, allowed);
        self.binary(1, structs, Boundary::Expression);
        self.chain_allowed = previous;
        self.in_condition = outer;
        self.finish(m, N::Condition);
    }

    // A bare cfg_select branch has the same expression and comma boundary as a match arm.
    pub(super) fn cfg_select_expr(&mut self) {
        let block = self.binary(1, true, Boundary::MatchArm);
        if !block && !self.eof() && !self.at(b",") {
            self.missing_after("cfg_select arm comma");
        }
    }

    fn match_arms(&mut self) {
        if !self.expect("{") {
            return;
        }
        self.inner_attrs();
        while !self.eof() && !self.closing() {
            let before = self.pos;
            self.attrs();
            let pattern = self.mark();
            self.pattern(true);
            if self.eat(b"if") {
                self.condition(true);
            }
            // The grammar permits a final pattern without a body. A comma requires a never pattern.
            if self.at(b"}") {
                break;
            }
            if !self.at(b"=>") {
                let never = self.tree.leaves[pattern.token as usize..self.end.max(pattern.token) as usize]
                    .iter()
                    .any(|t| t.kind == Kind::Punct(b'!'));
                if self.at(b",") {
                    if !never {
                        self.missing("match arm body");
                    }
                    self.bump();
                    continue;
                }
                if never && self.pos != before {
                    self.missing_after("match arm comma");
                    continue;
                }
            }
            let arrow = self.expect("=>");
            let body = self.pos;
            let previous = self.tree.errors.len();
            let block = self.binary(1, true, Boundary::MatchArm);
            if !self.eat(b",") && !block && !self.at(b"}") {
                if !arrow || self.at(b"=>") || self.rejected_since(previous) {
                    self.missing("match arm comma");
                } else if self.at(b";") {
                    self.diagnostic_span(body, self.end, E::Expected("match arm comma"));
                    self.bump();
                } else {
                    self.missing_after("match arm comma");
                }
            }
            if self.pos == before {
                self.recover("match arm");
            }
        }
        self.expect("}");
    }

    // An async or gen block is a value. It does not end a statement or a match arm.
    fn closure_or_block(&mut self, structs: bool) {
        if self.at(b"const") {
            self.unstable("const_closures");
            self.bump();
        }
        if self.at(b"static") {
            self.unstable("coroutines");
            self.bump();
        }
        let asynchronous = self.eat(b"async");
        let generator = self.token_edition() >= Edition::E2024 && self.at(b"gen");
        if generator {
            self.unstable("gen_blocks");
            self.bump();
        }
        if self.at(b"use") {
            self.unstable("ergonomic_clones");
            self.bump();
        } else {
            self.eat(b"move");
        }
        if (asynchronous || generator) && self.at(b"{") {
            self.block();
        } else {
            self.closure(structs, Boundary::Expression);
        }
    }

    fn closure(&mut self, structs: bool, boundary: Boundary) {
        if self.expect("|") {
            while !self.eof() && !self.at(b"|") {
                let param = self.mark();
                self.attrs();
                self.pattern(false);
                if self.eat(b":") {
                    self.ty();
                }
                self.finish(param, N::Parameter);
                if !self.eat(b",") {
                    break;
                }
            }
            self.expect("|");
        }
        let mut nested = Vec::new();
        while self.at(b"||") {
            nested.push(self.mark());
            self.eat(b"||");
        }
        if self.eat(b"->") {
            self.ty();
            if self.at(b"|") && self.following() != b";" {
                let before = self.tree.errors.len();
                let start = self.pos;
                self.nested(|p| p.closure(structs, Boundary::Expression));
                if !self.rejected_since(before) || !self.at(b";") {
                    self.diagnostic_at(start, E::Expected("braced closure body"));
                }
            } else {
                self.block();
            }
        } else if self.depth >= super::FLATTEN_DEPTH && self.at(b"{") {
            let body = self.mark();
            self.block();
            self.expression_tail(body, structs, true);
        } else {
            self.binary(1, structs, boundary);
        }
        for mark in nested.into_iter().rev() {
            self.finish(mark, N::Expression);
        }
    }
}
