//! Paths, generic arguments, bounds, types, and patterns.

use alloc::vec::Vec;

use super::{E, N, Parser};
use crate::Kind;

impl Parser<'_> {
    pub(super) fn path(&mut self, type_context: bool) {
        self.path_with_suffix(type_context, false);
    }

    pub(super) fn path_with_suffix(&mut self, type_context: bool, suffix: bool) {
        let m = self.mark();
        let owner = self.end;
        if self.eat(b"<") {
            self.ty();
            if self.eat(b"as") {
                self.nested(|p| p.path(true));
            }
            self.expect(">");
            if suffix && self.path_suffix() {
                self.finish(m, N::Path);
                return;
            }
            self.expect("::");
        } else {
            self.eat(b"::");
        }
        loop {
            if self.name() || matches!(self.word(), b"Self" | b"self" | b"super" | b"crate") {
                self.bump();
            } else if self.at(b"try") {
                // The lexer accepts this name in 2015. Later editions require a raw identifier.
                self.recover("path segment");
            } else if self.eat(b"$") {
                if !self.eat(b"crate") {
                    self.take_name();
                }
            } else {
                self.missing("path segment");
                break;
            }
            let args = self.pos;
            let angle_args = type_context
                && self.at(b"<")
                && !self.at(b"<=")
                && !self.at(b"<<=")
                && !(self.at(b"<-") && self.after_next() == b";");
            if angle_args {
                self.generics(false);
            }
            if type_context && self.at(b"(") {
                if angle_args {
                    let previous = self.word_at(owner.saturating_sub(1));
                    if previous == b"as" {
                        break;
                    }
                    if matches!(self.word_at(m.token), b"Fn" | b"FnMut" | b"FnOnce")
                        && self.word_at(self.significant(args + 1)).starts_with(b"'")
                    {
                        self.diagnostic_span(args, self.end, E::Expected("one generic argument list"));
                    } else if matches!(previous, b"impl" | b"dyn" | b"+") {
                        self.bump();
                        self.list(")", Self::ty);
                        self.missing("one generic argument list");
                        break;
                    } else {
                        self.diagnostic_at(self.pos, E::Expected("one generic argument list"));
                    }
                }
                self.bump();
                self.parenthesized_args();
            }
            if !self.at(b"::") || suffix && self.path_suffix() {
                break;
            }
            self.eat(b"::");
            if self.eat(b"(") {
                self.parenthesized_args();
                if !self.eat(b"::") {
                    break;
                }
            }
            if self.at(b"<") {
                let start = self.pos;
                let before = self.tree.errors.len();
                self.generics(false);
                if !type_context && self.tree.errors.len() > before && self.word_at(self.significant(start + 1)) == b"<"
                {
                    self.unmatched_angles(start, before);
                }
                if !self.eat(b"::") {
                    break;
                }
            }
        }
        self.finish(m, N::Path);
    }

    // A second opening angle may start a qualified path. Count only unclosed lists
    // after that path fails. Valid paths need no second scan or speculative parse.
    fn unmatched_angles(&mut self, start: u32, before: usize) {
        let errors = &self.tree.errors[before..];
        if errors[0].reason != E::Expected("::") {
            return;
        }
        if self.at(b"(") && errors[0].range.start == self.tree.offset(self.pos) {
            let count = errors.iter().filter(|e| e.reason == E::Expected(">")).count();
            let offset = self.tree.offset(start);
            let range = offset..offset.saturating_add(count);
            if count > 0
                && self
                    .tree
                    .source
                    .get(range.clone())
                    .is_some_and(|s| s.iter().all(|b| *b == b'<' || b.is_ascii_whitespace()))
            {
                self.tree.errors.push(crate::ParseDiagnostic {
                    range,
                    reason: E::Expected("balanced generic arguments"),
                });
            }
        } else if self.end > start + 2
            && self.word_at(self.end - 1) == b">"
            && self.word_at(self.end - 2) == b">"
            && errors[0].range.start == self.tree.offset(self.end - 1)
        {
            self.diagnostic_span(self.end - 2, self.end, E::Expected("qualified path"));
        }
    }

    fn path_suffix(&self) -> bool {
        self.at(b"::") && matches!(self.word_at(self.significant(self.pos + 2)), b"{" | b"*")
    }

    pub(super) fn parameter_list_ahead(&self) -> bool {
        if !self.at(b"<") || self.at(b"<<") {
            return false;
        }
        let first = self.significant(self.pos + 1);
        let second = self.significant(first.saturating_add(1));
        matches!(self.word_at(first), b"#" | b">" | b"const")
            || matches!(
                self.kind_at(first),
                Some(Kind::Ident | Kind::RawIdent | Kind::Lifetime | Kind::RawLifetime)
            ) && matches!(self.word_at(second), b">" | b"," | b":" | b"=" | b"?")
                && !self.tree.source[self.tree.offset(second)..].starts_with(b"::")
    }

    fn parenthesized_args(&mut self) {
        if self.at(b"..") && !self.at(b"...") {
            self.unstable("return_type_notation");
            self.eat(b"..");
            self.expect(")");
            let arrow = self.pos;
            if self.eat(b"->") {
                self.cast_type();
                self.diagnostic_span(arrow, self.end, E::Expected("return type notation without an output"));
            }
            return;
        }
        let mut first = true;
        self.list(")", |p| {
            p.type_parameter(first, true);
            first = false;
        });
        if self.eat(b"->") {
            self.cast_type();
        }
    }

    // A complete generic list belongs to the diagnostic. Keep a malformed list's own error.
    pub(super) fn reject_generics(&mut self, expected: &'static str) {
        let previous = self.tree.errors.len();
        let start = self.pos;
        self.generics(true);
        if !self.rejected_since(previous) {
            self.diagnostic_span(start, self.end, E::Expected(expected));
        }
    }

    pub(super) fn generics(&mut self, declaration: bool) {
        let m = self.mark();
        self.expect("<");
        self.nested(|p| {
            p.list(">", |p| {
                if declaration {
                    let start = p.pos;
                    if let Some(attrs) = p.attrs()
                        && matches!(p.word(), b">" | b",")
                    {
                        p.attribute_error(start, attrs.first_end, "generic parameter after attribute");
                        return;
                    }
                    if p.eat(b"const") {
                        p.take_name();
                        p.expect(":");
                        p.ty();
                        if p.eat(b"=") {
                            p.attrs();
                            p.const_arg();
                        }
                    } else if p.at(b"<") && !p.at(b"<=") {
                        let previous = p.tree.errors.len();
                        p.ty();
                        if !p.rejected_since(previous) && p.eat(b":") {
                            p.bounds();
                            p.diagnostic_span(start, p.end, E::Expected("bounds in a where clause"));
                        } else {
                            p.diagnostic_at(start, E::Expected("generic parameter"));
                        }
                    } else {
                        let lifetime = p.lifetime();
                        if lifetime {
                            let name = p.mark();
                            p.take_lifetime();
                            p.finish(name, N::LifetimeParameter);
                        } else {
                            if p.word().eq_ignore_ascii_case(b"const") && p.colon_behind(p.significant(p.pos + 1)) {
                                p.recover("const");
                            }
                            let name = p.mark();
                            if p.take_name() {
                                p.finish(name, N::TypeParameter);
                            }
                        }
                        if p.eat(b":") {
                            let outer = core::mem::replace(&mut p.in_generic_bound, true);
                            p.bounds();
                            p.in_generic_bound = outer;
                        }
                        let equals = p.pos;
                        if p.eat(b"=") {
                            if lifetime && p.lifetime() {
                                p.take_lifetime();
                                p.diagnostic_span(equals, p.end, E::Expected("lifetime without a default"));
                            } else {
                                p.ty();
                            }
                        }
                    }
                } else if p.lifetime() {
                    p.bump();
                } else if p.const_arg_ahead() {
                    let start = p.mark();
                    p.const_arg();
                    if !matches!(p.word(), b">" | b"," | b"") && p.infix().is_some() {
                        p.unbraced_const(start);
                    }
                } else if p.at(b"if") || p.at(b"|") && !p.at(b"|=") || p.at(b"..=") || p.call_argument_ahead() {
                    p.unbraced_const(p.mark());
                } else {
                    let item = p.pos;
                    let single_segment = p.name()
                        && (!p.next_is_path_separator()
                            || p.word_at(p.significant(p.significant(p.pos + 1) + 2)) == b"<");
                    p.ty();
                    if matches!(p.word(), b"=" | b":") && !single_segment {
                        if p.word_at(item) == b"for" && p.end > item {
                            p.diagnostic_span(item, p.end, E::Expected("associated item name"));
                        } else {
                            p.missing("associated item name");
                        }
                    }
                    if p.at(b"=>") {
                        p.diagnostic(E::Expected("associated type equality"));
                    } else if (p.at(b"==") || p.at(b"!=") || p.at(b"<=")) && p.after_next() == b";" {
                        p.diagnostic_at(m.token, E::Expected("generic arguments"));
                    } else if p.at(b"=") && p.word_at(p.end - 1) == b"+" {
                        p.diagnostic_span(item, p.end, E::Expected("associated item name"));
                    }
                    if p.at(b"==") {
                        p.diagnostic(E::Expected("associated type equality"));
                        p.bump();
                    }
                    if p.eat(b"=") {
                        if matches!(p.word(), b">" | b"type") {
                            p.diagnostic_span(p.end, p.pos, E::Expected("associated type"));
                        } else if p.const_arg_ahead() {
                            p.const_arg();
                        } else {
                            p.ty();
                        }
                    } else if p.eat(b":") {
                        p.bounds();
                    }
                }
            })
        });
        self.finish(m, N::Generics);
    }

    // A type argument can be a misplaced call. A literal or struct argument cannot be a type.
    fn call_argument_ahead(&self) -> bool {
        if !self.in_generic_bound || !self.name() || self.following() != b"(" {
            return false;
        }
        let first = self.significant(self.significant(self.pos + 1) + 1);
        matches!(
            self.tree.leaves.get(first as usize).map(|leaf| leaf.kind),
            Some(Kind::Literal(_))
        ) || self.word_at(self.significant(first + 1)) == b"{"
    }

    fn const_arg_ahead(&self) -> bool {
        matches!(self.word(), b"{" | b"-" | b"true" | b"false" | b"const")
            || matches!(self.current(), Some(Kind::Literal(_)))
            || self.at(b"(") && self.captured()
    }

    fn const_arg(&mut self) {
        if self.at(b"const") {
            self.unstable("min_generic_const_args");
            self.bump();
            if !self.at(b"{") {
                let keyword = self.end - 1;
                if self.name() && self.colon_behind(self.pos) {
                    self.bump();
                    self.bump();
                    self.ty();
                    self.diagnostic_span(keyword, self.end, E::Expected("const argument"));
                    return;
                }
                self.diagnostic_at(keyword, E::Expected("const argument block"));
            }
        }
        if self.at(b"{") {
            self.block();
            return;
        }
        let start = self.mark();
        if self.captured() && self.eat(b"(") {
            self.expr();
            self.expect(")");
            self.finish(start, N::Aggregate);
            return;
        }
        let negative = self.eat(b"-");
        if self.literal() {
            self.bump();
        } else if !negative {
            self.path(false);
        } else if self.expr_starts() {
            self.unbraced_const(start);
        } else {
            self.missing("literal after minus");
        }
    }

    pub(super) fn where_clause(&mut self) {
        self.where_before_body(false);
    }

    pub(super) fn where_before_body(&mut self, tuple: bool) {
        if !self.at(b"where") {
            return;
        }
        let m = self.mark();
        self.bump();
        if self.parameter_list_ahead() {
            self.reject_generics("where predicate without a generic parameter list");
        }
        while !self.eof() && !matches!(self.word(), b"{" | b";" | b"=" | b")" | b"}") {
            let before = self.pos;
            let clause_end = self.end;
            if self.attr_start() {
                self.unstable("where_clause_attrs");
                if let Some(attrs) = self.attrs()
                    && matches!(self.word(), b"{" | b";" | b"=" | b")" | b"}" | b",")
                {
                    self.attribute_error(attrs.last_start, self.end, "where predicate after attribute");
                    break;
                }
            }
            if self.eat(b"for") {
                self.generics(true);
            }
            if self.lifetime() {
                self.take_lifetime();
            } else {
                self.ty();
            }
            if self.eat(b":") {
                self.bounds();
            } else if self.eat(b"=") {
                self.eat(b"=");
                self.ty();
                self.diagnostic_span(before, self.end, E::Expected("associated type binding"));
            } else if tuple
                && self.word_at(before) == b"("
                && (self.at(b";") || self.eof())
                && self.word_at(self.end - 1) == b")"
            {
                self.diagnostic_span(m.token, clause_end, E::Expected("where clause after tuple fields"));
            } else if (before..self.end.saturating_sub(2)).any(|i| {
                self.word_at(i) == b":" && self.word_at(i + 1) == b":" && self.kind_at(i + 2) == Some(Kind::Whitespace)
            }) {
                self.missing_after("where predicate");
            } else {
                self.missing("where predicate");
            }
            if self.eat(b"where") {
                self.missing("one where clause");
            } else if before == self.pos || !self.eat(b",") {
                break;
            }
        }
        self.finish(m, N::Where);
    }

    pub(super) fn bounds(&mut self) -> u32 {
        let mut count = 0;
        let owner = self.word_at(self.end.saturating_sub(1));
        loop {
            let start = self.pos;
            let paren = self.eat(b"(");
            let binder = self.eat(b"for");
            let parameters = self.pos;
            if binder {
                self.generics(true);
            }
            let modifier = self.pos;
            let modified = self.eat(b"?") || self.eat(b"!");
            if modified && self.at(b"?") {
                let extra = self.pos;
                self.bump();
                self.path(true);
                self.diagnostic_span(extra, self.end, E::Expected("one bound modifier"));
                break;
            }
            if binder && modified {
                self.diagnostic_at(modifier, E::Expected("bound modifier before lifetime binder"));
            }
            if modified && self.at(b"for") && self.following() == b"<" {
                self.bump();
                self.reject_generics("binder before bound modifier");
            }
            if self.at(b"~") {
                self.unstable("const_trait_impl");
                self.bump();
                self.expect("const");
            }
            if self.at(b"[") && self.following() == b"const" {
                self.unstable("const_trait_impl");
                self.bump();
                self.bump();
                self.expect("]");
            } else if self.at(b"const") {
                self.unstable("const_trait_impl");
                self.bump();
            }
            if self.at(b"async") {
                if self.token_edition() >= crate::Edition::E2018 {
                    self.unstable("async_trait_bounds");
                    self.bump();
                } else if self.name_at(self.significant(self.pos + 1)) {
                    self.recover("Rust 2018 or later for an async trait bound");
                }
            }
            let bare = self.lifetime() || self.at(b"use");
            if self.lifetime() {
                if modified {
                    self.diagnostic_at(modifier, E::Expected("unmodified lifetime bound"));
                } else if binder {
                    self.diagnostic_span(parameters, self.end, E::Expected("unmodified lifetime bound"));
                }
                self.take_lifetime();
                if owner == b"impl" && count == 0 && self.name() {
                    self.diagnostic_at(start, E::Expected("+ after lifetime bound"));
                    self.path(true);
                }
            } else if self.at(b"use") {
                if modified || binder {
                    self.missing("unmodified capture bound");
                }
                self.bump();
                self.generics(false);
            } else if self.path_start() || self.at(b"<") {
                self.path(true);
            } else if matches!(self.word(), b"&" | b"*" | b"[" | b"impl") || !paren && self.at(b"(") {
                let ty = self.pos;
                let previous = self.tree.errors.len();
                self.ty();
                if !self.rejected_since(previous) {
                    self.diagnostic_span(ty, self.end, E::Expected("trait bound"));
                }
            } else {
                if self.pos != start {
                    self.missing("trait bound");
                }
                break;
            }
            count += 1;
            if paren {
                if self.at(b"+") {
                    self.diagnostic_at(
                        if owner == b"dyn" { start } else { self.pos },
                        E::Expected("single trait bound"),
                    );
                    self.bump();
                    self.nested(|p| {
                        p.bounds();
                    });
                }
                if self.expect(")") && bare && !modified {
                    self.diagnostic_span(
                        start,
                        self.end,
                        E::Expected("unparenthesized lifetime or capture bound"),
                    );
                }
            }
            if !self.eat(b"+") {
                break;
            }
        }
        count
    }

    pub(super) fn ty(&mut self) {
        let m = self.mark();
        self.nested(|p| p.type_body(true));
        self.finish(m, N::Type);
    }

    pub(super) fn cast_type(&mut self) {
        let m = self.mark();
        self.nested(|p| p.type_body(false));
        self.finish(m, N::Type);
    }

    pub(super) fn dyn_type(&self) -> bool {
        if !self.at(b"dyn") {
            return false;
        }
        let next = self.significant(self.pos + 1);
        self.token_edition() >= crate::Edition::E2018
            || matches!(
                self.kind_at(next),
                Some(Kind::Ident | Kind::RawIdent | Kind::Lifetime | Kind::RawLifetime)
            )
            || matches!(
                self.word_at(next),
                b"(" | b"?" | b"for" | b"self" | b"Self" | b"crate" | b"super" | b"$"
            )
    }

    // Flatten a chain of first type arguments. Its remaining arguments must be simple names.
    fn simple_type_chain(&mut self) -> bool {
        let mut next = self.pos;
        let mut count = 0;
        let mut leaf_name = false;
        let mut explicit = false;
        while self.name_at(next) {
            next = self.significant(next + 1);
            explicit = self.tree.source[self.tree.offset(next)..].starts_with(b"::");
            if explicit {
                next = self.significant(next + 2);
            }
            if self.word_at(next) != b"<" {
                if explicit {
                    return false;
                }
                leaf_name = true;
                break;
            }
            count += 1;
            if count == super::GROUP_LIMIT {
                self.stop_depth();
                return true;
            }
            next = self.significant(next + 1);
        }
        if count < 2 || !leaf_name && self.word_at(next) != b">" {
            return false;
        }
        for i in 0..count {
            // A call cannot close the remaining lists after an explicit argument list.
            if i == 1 && explicit && self.word_at(next) == b"(" {
                break;
            }
            while self.word_at(next) == b"," {
                next = self.significant(next + 1);
                if self.word_at(next) == b">" {
                    break;
                }
                if !self.name_at(next) {
                    return false;
                }
                next = self.significant(next + 1);
            }
            if self.word_at(next) != b">" {
                return false;
            }
            next = self.significant(next + 1);
        }
        if matches!(self.word_at(next), b":" | b"+" | b"!") || self.word_at(next) == b"(" && !explicit {
            return false;
        }
        let mut frames = Vec::with_capacity(count);
        for _ in 0..count {
            let path = self.mark();
            self.bump();
            self.eat(b"::");
            let args = self.mark();
            self.bump();
            frames.push((path, args));
        }
        if leaf_name {
            self.simple_type_name();
        }
        while let Some((path, args)) = frames.pop() {
            while self.eat(b",") && !self.at(b">") {
                self.simple_type_name();
            }
            self.expect(">");
            self.finish(args, N::Generics);
            self.finish(path, N::Path);
            if !frames.is_empty() {
                self.finish(path, N::Type);
            }
        }
        true
    }

    fn simple_type_name(&mut self) {
        let name = self.mark();
        self.bump();
        self.finish(name, N::Path);
        self.finish(name, N::Type);
    }

    fn type_body(&mut self, bounds: bool) {
        if self.attr_start() {
            self.reject_attrs("type");
        }
        if self.at(b"=>") && self.word_at(self.end.saturating_sub(1)) == b"<" {
            self.diagnostic_at(self.pos, E::Expected("type"));
            return;
        }
        if !self.at(b"<") && self.reject_infix("type") {
            return;
        }
        if self.depth >= super::FLATTEN_DEPTH && self.name() && self.simple_type_chain() {
            return;
        }
        let start = self.pos;
        if self.current() == Some(Kind::ForcedKeyword)
            && matches!(self.word(), b"field_of" | b"gca" | b"pattern_type" | b"view_type")
        {
            self.internal_syntax();
        } else if self.at(b"&") || self.at(b"*") {
            if self.eat(b"&") {
                if self.lifetime() {
                    self.take_lifetime();
                }
                self.pin_mut();
                if self.lifetime() && self.word_at(self.end - 1) == b"mut" {
                    self.take_lifetime();
                    self.diagnostic_span(start, self.end, E::Expected("lifetime before mut"));
                }
            } else {
                self.bump();
                if !self.eat(b"const") && !self.eat(b"mut") {
                    self.diagnostic_at(start, E::Expected("pointer mutability"));
                }
            }
            let previous = self.tree.errors.len();
            if self.at(b"dyn") && self.following() == b"mut" {
                self.bump();
                self.bump();
                self.diagnostic_span(start, self.end, E::Expected("mut before dyn"));
            }
            self.cast_type();
            if bounds && self.at(b"+") && !self.rejected_since(previous) {
                self.diagnostic_span(start, self.end, E::Expected("parenthesized trait object"));
                self.bump();
                self.bounds();
            }
        } else if self.eat(b"(") {
            let first = self.pos;
            let previous = self.tree.errors.len();
            self.list(")", Self::ty);
            if bounds && self.at(b"+") && !self.rejected_since(previous) {
                let close = self.end.saturating_sub(1);
                let path = self.tree.nodes.iter().rev().nth(1);
                if !path.is_some_and(|n| n.kind == N::Path && n.first == first && self.significant(n.end) == close) {
                    self.diagnostic_span(start, self.end, E::Expected("single trait path before plus"));
                }
                self.bump();
                self.bounds();
            }
        } else if self.eat(b"[") {
            if self.at(b"const") && self.following() == b"]" {
                self.bump();
            }
            self.ty();
            if self.eat(b";") {
                self.expr();
            }
            self.expect("]");
        } else if self.at(b"typeof") && self.following() == b"(" {
            self.bump();
            self.token_tree();
            self.diagnostic_span(start, self.end, E::Expected("type"));
        } else if self.eat(b"for") {
            self.generics(true);
            if self.at(b"?") || self.at(b"!") && self.following() != b"(" {
                self.missing("trait path after lifetime binder");
            }
            if self.dyn_type() || self.at(b"impl") {
                self.missing("trait path or function type");
            }
            if bounds {
                self.ty();
            } else {
                self.cast_type();
            }
        } else if self.at(b"unsafe") && self.following() == b"<" {
            self.unstable("unsafe_binders");
            self.bump();
            self.generics(true);
            self.ty();
        } else if matches!(self.word(), b"fn" | b"unsafe" | b"extern")
            || self.at(b"safe") && matches!(self.following(), b"fn" | b"extern")
        {
            let qualifier = self.pos;
            if !self.eat(b"unsafe") {
                self.eat(b"safe");
            }
            self.abi();
            if !self.eat(b"fn") {
                self.diagnostic_at(qualifier, E::Expected("function pointer type"));
                return;
            }
            if self.at(b"<") {
                self.reject_generics("function pointer without generic parameters");
            }
            if !self.eat(b"(") {
                self.missing_after("function parameters");
                return;
            }
            let mut first = true;
            self.list(")", |p| {
                p.type_parameter(first, false);
                first = false;
            });
            if self.eat(b"->") {
                self.cast_type();
            }
        } else if self.dyn_type() || self.at(b"impl") {
            let start = self.pos;
            self.bump();
            let previous = self.tree.errors.len();
            let count = self.bounds();
            if count == 0 && self.at(b"+") && !self.rejected_since(previous) {
                self.diagnostic_at(start, E::Expected("trait before plus"));
            }
            if !bounds && (count > 1 || self.word_at(self.end - 1) == b"+") && !self.rejected_since(previous) {
                self.diagnostic_span(start, self.end, E::Expected("parenthesized type with multiple bounds"));
            }
        } else if self.token_edition() >= crate::Edition::E2018
            && self.at(b"async")
            && matches!(self.following(), b"(" | b";")
        {
            self.bump();
            let at = self.pos;
            if self.at(b"(") {
                self.ty();
                self.diagnostic_span(at, self.end, E::Expected("async trait path"));
            } else {
                self.missing("async trait path");
            }
        } else if self.lifetime() || self.at(b"?") || self.at(b"use") && self.following() == b"<" {
            if self.lifetime()
                && self.following() != b"+"
                && (self.token_edition() == crate::Edition::E2015 || !self.following().starts_with(b"'"))
            {
                self.missing("trait bound after lifetime");
            }
            self.bounds();
        } else if self.eat(b"!") || self.eat(b"_") {
        } else if self.path_start() || self.at(b"<") {
            if self.at(b"$") {
                self.missing("type");
            }
            self.path(true);
            if self.macro_bang() {
                self.token_tree();
            }
            if bounds && self.eat(b"+") {
                self.bounds();
            }
        } else {
            self.missing("type");
        }
        if bounds && self.at(b"+") && self.word_at(start) == b"fn" {
            self.diagnostic_span(start, self.end, E::Expected("single trait path before plus"));
        }
        if bounds && self.at(b"::") && matches!(self.word_at(start), b"[" | b"(" | b"fn") {
            self.diagnostic_span(start, self.end, E::Expected("qualified type path"));
            self.path(true);
        }
    }

    pub(super) fn variadic(&mut self) -> bool {
        let start = self.pos;
        if !self.eat(b"...") {
            return false;
        }
        if self.at(b":") && !self.at(b"::") {
            self.diagnostic_span(start, self.end, E::Expected("parameter name"));
            self.bump();
            if !self.eat(b"...") {
                self.ty();
            }
        }
        true
    }

    pub(super) fn parameter_default(&mut self) {
        if !self.at(b"=") || self.at(b"==") || self.at(b"=>") {
            return;
        }
        let start = self.pos;
        let previous = self.tree.errors.len();
        self.bump();
        self.expr();
        let end = if self.rejected_since(previous) {
            start + 1
        } else {
            self.end
        };
        self.diagnostic_span(start, end, E::Expected("parameter without a default"));
    }

    fn type_parameter(&mut self, first: bool, trait_arg: bool) {
        if trait_arg && self.attr_start() {
            self.unstable("extended_fn_trait_syntax");
        }
        self.attrs();
        if self.at(b"const") && self.after_next() == b":" {
            self.bump();
            self.take_name();
            self.missing("parameter type without const");
            self.bump();
            self.ty();
            return;
        }
        let named = self.named_parameter();
        if trait_arg && (named || self.at(b"...")) {
            self.unstable("extended_fn_trait_syntax");
        }
        if self.variadic() || self.receiver(first) {
            return;
        }
        if named {
            if matches!(self.word(), b"mut" | b"&") {
                self.pattern(false);
            } else {
                self.bump();
            }
            self.expect(":");
            if !self.eat(b"...") {
                self.ty();
            }
        } else if trait_arg && self.in_generic_bound {
            // Direct bounds stop at the invalid type token before pattern recovery.
            self.ty();
        } else {
            self.unnamed_parameter();
        }
        self.parameter_default();
    }

    /// As rustc, a parameter has a name when a colon follows its first word, or the word behind one `&`, `&&` or `mut`.
    pub(super) fn named_parameter(&self) -> bool {
        let name = match self.word() {
            // The lexer splits a joint && into two leaves.
            b"&" if self.at(b"&&") => self.significant(self.pos + 2),
            b"&" | b"mut" => self.significant(self.pos + 1),
            _ => self.pos,
        };
        let pattern = matches!(
            self.word_at(name),
            b"_" | b"true" | b"false" | b"Self" | b"crate" | b"super"
        );
        (pattern || self.name_at(name)) && self.colon_behind(name)
    }

    /// The type of a parameter without a name, in a function pointer, a function trait or a method of a Rust 2015 trait.
    pub(super) fn unnamed_parameter(&mut self) {
        let start = self.pos;
        let previous = self.tree.errors.len();
        let qualified = self.name() && self.next_is_path_separator();
        if matches!(self.current(), Some(Kind::Literal(_)))
            || self.at(b"ref")
            || self.name() && matches!(self.following(), b"{" | b"@")
        {
            self.pattern(false);
            if !self.at(b":") && !self.rejected_since(previous) {
                self.diagnostic_at(start, E::Expected("type"));
            }
        } else {
            self.ty();
            if qualified && self.eat(b"{") {
                self.list("}", Self::pattern_field);
            }
        }
        if self.at(b":") && !self.at(b"::") {
            if !self.rejected_since(previous) || qualified && self.word_at(self.end - 1) == b")" {
                self.diagnostic_span(start, self.end, E::Expected("simple parameter name"));
            }
            self.bump();
            self.ty();
        }
    }

    pub(super) fn abi(&mut self) {
        if self.eat(b"extern") {
            self.abi_literal();
        }
    }

    pub(super) fn next_is_path_separator(&self) -> bool {
        let next = self.significant(self.pos + 1);
        self.tree.source[self.tree.offset(next)..].starts_with(b"::")
    }

    /// Does a colon that starts no `::` follow the token `at`?
    pub(super) fn colon_behind(&self, at: u32) -> bool {
        let text = &self.tree.source[self.tree.offset(self.significant(at + 1))..];
        text.starts_with(b":") && !text.starts_with(b"::")
    }

    // A binding can contain nested alternatives. A top-level alternative needs parentheses.
    pub(super) fn binding_pattern(&mut self) {
        let start = self.pos;
        let leading = self.at(b"|") && !self.at(b"|=");
        let before = self.tree.errors.len();
        self.pattern(leading);
        if !leading {
            if !self.at(b"|") || self.at(b"|=") {
                return;
            }
            self.pattern(true);
        }
        if !self.rejected_since(before) {
            self.diagnostic_span(start, self.end, E::Expected("parenthesized alternative pattern"));
        }
    }

    fn pattern_separator(&mut self) -> bool {
        if self.at(b"|=") {
            return false;
        }
        if self.at(b"||") {
            self.diagnostic(E::Expected("one pattern separator"));
            self.bump();
        }
        self.eat(b"|")
    }

    pub(super) fn pattern(&mut self, alternatives: bool) {
        self.pattern_inner(alternatives, false);
    }

    fn pattern_inner(&mut self, alternatives: bool, reference: bool) {
        let m = self.mark();
        let leading = alternatives && self.pattern_separator();
        self.nested(|p| {
            let first = p.mark();
            p.pattern_one(reference);
            if !reference {
                if p.eat(b"@") {
                    p.pattern(false);
                    p.diagnostic_span(m.token, p.end, E::Expected("binding before @"));
                }
                p.pattern_expression(m);
            }
            // Keep each alternative separate. A binding or a rest belongs to one branch only.
            if leading || alternatives && p.at(b"|") && !p.at(b"|=") {
                p.finish(first, N::Pattern);
            }
            while alternatives && p.pattern_separator() {
                if p.at(b"if") {
                    p.diagnostic_at(p.end - 1, E::Expected("pattern before guard"));
                    break;
                }
                let part = p.mark();
                p.pattern_one(false);
                p.pattern_expression(part);
                p.finish(part, N::Pattern);
            }
        });
        self.finish(m, N::Pattern);
    }

    fn pattern_one(&mut self, reference: bool) {
        if self.reject_infix("pattern") {
            return;
        }
        let first = self.pos;
        if self.eat(b"&") {
            self.pin_mut();
            self.pattern_inner(false, true);
            return;
        }
        if self.at(b".") && self.decimal_after_dot() {
            self.advance(2);
            self.diagnostic_span(first, self.end, E::Expected("integer part of float"));
            return;
        }
        if self.at(b"box") {
            if self.following() == b"=" {
                self.bump();
                self.missing("pattern");
                return;
            }
            self.recover("pattern");
            self.pattern(false);
            return;
        }
        if self.at(b"ref") || self.at(b"mut") {
            let mutable_ref = self.at(b"mut") && self.following() == b"ref";
            if mutable_ref {
                self.unstable("mut_ref");
                self.bump();
            }
            self.eat(b"ref");
            self.pin_mut();
            if self.at(b"_") {
                self.diagnostic_span(first, self.pos, E::Expected("binding name"));
                self.bump();
            } else if self.at(b"&") {
                self.pattern(false);
                self.diagnostic_span(first, self.end, E::Expected("binding name"));
            } else if self.take_name() && self.at(b"(") {
                self.diagnostic_at(self.end - 1, E::Expected("binding name"));
            }
            if self.eat(b"@") {
                self.pattern(false);
            }
            return;
        }
        if self.eat(b"(") {
            self.list(")", Self::tuple_pattern);
            return;
        }
        if self.eat(b"[") {
            self.list("]", |p| p.pattern(true));
            if self.at(b"::") {
                self.diagnostic_span(first, self.end, E::Expected("qualified type path"));
                self.path(false);
            }
            return;
        }
        if self.eat(b"_") {
            return;
        }
        if self.at(b"...") {
            self.missing("inclusive range-to pattern with ..=");
            self.eat(b"...");
            self.range_bound();
            return;
        }
        if self.at(b"..") {
            self.range_pattern(first, reference);
            return;
        }
        if self.at(b"const") && self.following() == b"{" {
            self.bump();
            let block = self.pos;
            self.block();
            self.diagnostic_span(block, self.end, E::Expected("pattern outside a const block"));
        } else if self.path_start() || self.at(b"<") {
            let start = self.pos;
            let binding = self.name();
            self.path(false);
            if self.macro_bang() {
                self.token_tree();
                return;
            }
            if self.eat(b"(") {
                self.list(")", Self::guard_pattern);
                return;
            }
            if self.eat(b"{") {
                self.list("}", Self::pattern_field);
                return;
            }
            if binding && self.end == start + 1 && self.eat(b"@") {
                self.pattern(false);
                return;
            }
        } else if self.pattern_bound_starts() {
            self.range_bound();
        } else if self.eat(b"!") {
            self.unstable("never_patterns");
            return;
        } else {
            self.missing("pattern");
            return;
        }
        if self.at(b"..") {
            self.range_pattern(first, reference);
        }
    }

    fn range_pattern(&mut self, first: u32, reference: bool) {
        let operator = self.pos;
        let legacy = self.eat(b"...");
        if legacy || self.eat(b"..=") || self.eat(b"..") && self.pattern_bound_starts() {
            if first != operator && self.at(b"=") {
                let end = self.end + u32::from(self.pos == self.end && !self.at(b"=>"));
                self.diagnostic_span(operator, end, E::Expected("range pattern bound"));
            } else {
                let end = self.mark();
                self.range_bound();
                self.pattern_expression(end);
            }
        } else if first == operator {
            return; // A bare .. is a rest pattern.
        }
        if reference && !legacy {
            self.diagnostic_span(first, self.end, E::Expected("parenthesized range after reference"));
        }
    }

    fn tuple_pattern(&mut self) {
        self.guard_pattern();
        if self.at(b":") && !self.at(b"::") {
            let start = self.pos;
            let previous = self.tree.errors.len();
            self.bump();
            self.ty();
            if self.at(b"|") && !self.at(b"||") {
                self.missing("tuple pattern separator");
            } else if self.at(b",") && self.following() == b"," {
                self.diagnostic_at(self.significant(self.pos + 1), E::Expected("tuple pattern"));
            } else if !self.rejected_since(previous) && (self.at(b")") || self.at(b",")) {
                self.diagnostic_span(start, self.end, E::Expected("tuple pattern without a type"));
            } else {
                self.diagnostic_at(start, E::Expected(")"));
            }
        }
    }

    pub(super) fn guard_pattern(&mut self) {
        self.pattern(true);
        if self.at(b"if") {
            self.unstable("guard_patterns");
            self.bump();
            self.expr();
        }
    }

    fn range_bound(&mut self) {
        if self.path_start() || self.at(b"<") {
            self.path(false);
        } else if self.eat(b"const") {
            self.block();
        } else {
            self.eat(b"-");
            if self.literal() {
                let m = self.mark();
                self.bump();
                self.finish(m, N::Literal);
            } else {
                self.missing("range pattern bound");
            }
        }
    }

    fn pattern_field(&mut self) {
        let field = self.mark();
        let first = self.pos;
        self.attrs();
        if self.at(b"..") {
            if first != self.pos {
                self.missing("unattributed rest pattern");
            }
            let start = self.pos;
            if self.eat(b"...") {
                self.diagnostic_span(start, self.end, E::Expected("rest pattern"));
            } else {
                self.eat(b"..");
            }
            if !self.at(b"}") {
                self.missing("closing brace after rest pattern");
            }
            self.finish(field, N::PatternField);
            return;
        }
        let before = self.pos;
        if self.at(b"mut") && self.following() == b"ref" {
            self.unstable("mut_ref");
            self.bump();
        }
        self.eat(b"ref");
        self.pin_mut();
        let modified = before != self.pos;
        let number = matches!(self.current(), Some(Kind::Literal(_)));
        if number {
            self.bump();
        } else {
            self.take_name();
        }
        if self.eat(b":") {
            if modified {
                self.diagnostic_at(self.end - 1, E::Expected("field pattern after colon"));
            }
            self.pattern(true);
        } else if self.eat(b"@") {
            self.diagnostic_span(before, self.end, E::Expected("field binding after colon"));
            self.pattern(true);
        } else if number {
            self.diagnostic_at(before, E::Expected("field pattern"));
        }
        self.finish(field, N::PatternField);
    }

    fn pattern_bound_starts(&self) -> bool {
        self.path_start()
            || matches!(self.current(), Some(Kind::Literal(_)))
            || matches!(self.word(), b"true" | b"false" | b"-")
    }
}
