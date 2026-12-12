//! Paths, generic arguments, bounds, types, and patterns.

use alloc::vec::Vec;

use super::{N, Parser};
use crate::Kind;

impl Parser<'_> {
    pub(super) fn path(&mut self, type_context: bool) {
        self.path_with_suffix(type_context, false);
    }

    pub(super) fn path_with_suffix(&mut self, type_context: bool, suffix: bool) {
        let m = self.mark();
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
            let angle_args = type_context && self.at(b"<") && !self.at(b"<=");
            if angle_args {
                self.generics(false);
            }
            if type_context && self.eat(b"(") {
                if angle_args {
                    self.missing("one generic argument list");
                }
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
                self.generics(false);
                if !self.eat(b"::") {
                    break;
                }
            }
        }
        self.finish(m, N::Path);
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
                self.tree.leaves.get(first as usize).map(|l| l.kind),
                Some(Kind::Ident | Kind::RawIdent | Kind::Lifetime | Kind::RawLifetime)
            ) && matches!(self.word_at(second), b">" | b"," | b":" | b"=" | b"?")
                && !self.tree.source[self.tree.offset(second)..].starts_with(b"::")
    }

    fn parenthesized_args(&mut self) {
        if self.at(b"..") {
            self.unstable("return_type_notation");
            self.eat(b"..");
            self.expect(")");
            if self.at(b"->") {
                self.missing("return type notation without an output");
            }
            return;
        }
        self.list(")", |p| {
            if p.attr_start() {
                p.unstable("extended_fn_trait_syntax");
                p.attrs();
            }
            if p.at(b"...") {
                p.unstable("extended_fn_trait_syntax");
                p.eat(b"...");
                return;
            }
            if p.name() && p.following() == b":" && !p.next_is_path_separator() {
                p.unstable("extended_fn_trait_syntax");
                p.bump();
                p.bump();
            }
            p.ty();
        });
        if self.eat(b"->") {
            self.cast_type();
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
                            p.const_arg();
                        }
                    } else {
                        if p.lifetime() {
                            p.take_lifetime();
                        } else {
                            p.take_name();
                        }
                        if p.eat(b":") {
                            p.bounds();
                        }
                        if p.eat(b"=") {
                            p.ty();
                        }
                    }
                } else if p.lifetime() {
                    p.bump();
                } else if matches!(p.word(), b"{" | b"-" | b"true" | b"false" | b"const")
                    || matches!(p.current(), Some(Kind::Literal(_)))
                {
                    p.const_arg();
                } else {
                    let single_segment = p.name()
                        && (!p.next_is_path_separator()
                            || p.word_at(p.significant(p.significant(p.pos + 1) + 2)) == b"<");
                    p.ty();
                    if matches!(p.word(), b"=" | b":") && !single_segment {
                        p.missing("associated item name");
                    }
                    if p.eat(b"=") {
                        if matches!(p.word(), b"{" | b"const" | b"true" | b"false" | b"-")
                            || matches!(p.current(), Some(Kind::Literal(_)))
                        {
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

    fn const_arg(&mut self) {
        if self.at(b"const") {
            self.unstable("min_generic_const_args");
            self.bump();
            if !self.at(b"{") {
                self.missing("const argument block");
            }
        }
        if self.at(b"{") {
            self.block();
        } else if self.eat(b"-")
            || matches!(self.current(), Some(Kind::Literal(_)))
            || matches!(self.word(), b"true" | b"false")
        {
            self.bump();
        } else {
            self.path(false);
        }
    }

    pub(super) fn where_clause(&mut self) {
        if !self.at(b"where") {
            return;
        }
        let m = self.mark();
        self.bump();
        if self.parameter_list_ahead() {
            self.missing("where predicate without a generic parameter list");
        }
        while !self.eof() && !matches!(self.word(), b"{" | b";" | b"=" | b")" | b"}") {
            let before = self.pos;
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
                self.missing("associated type binding");
                self.ty();
            } else {
                self.missing("where predicate");
            }
            if before == self.pos || !self.eat(b",") {
                break;
            }
        }
        self.finish(m, N::Where);
    }

    pub(super) fn bounds(&mut self) -> u32 {
        let mut count = 0;
        loop {
            let paren = self.eat(b"(");
            let binder = self.eat(b"for");
            if binder {
                self.generics(true);
            }
            let modified = self.eat(b"?") || self.eat(b"!");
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
            if self.at(b"async") && self.edition >= crate::Edition::E2018 {
                self.unstable("async_trait_bounds");
                self.bump();
            }
            if self.lifetime() {
                if binder || modified {
                    self.missing("unmodified lifetime bound");
                }
                self.take_lifetime();
            } else if self.at(b"use") {
                if modified || binder {
                    self.missing("unmodified capture bound");
                }
                self.bump();
                self.generics(false);
            } else if self.path_start() || self.at(b"<") {
                self.path(true);
            } else {
                if paren || modified {
                    self.missing("trait bound");
                }
                break;
            }
            count += 1;
            if paren {
                self.expect(")");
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
        self.edition >= crate::Edition::E2018
            || matches!(
                self.tree.leaves.get(next as usize).map(|l| l.kind),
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
        while self
            .tree
            .leaves
            .get(next as usize)
            .is_some_and(|t| matches!(t.kind, Kind::Ident | Kind::RawIdent))
        {
            next = self.significant(next + 1);
            if self.word_at(next) != b"<" {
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
        if count < 2 || !leaf_name {
            return false;
        }
        for _ in 0..count {
            while self.word_at(next) == b"," {
                next = self.significant(next + 1);
                if !matches!(
                    self.tree.leaves.get(next as usize).map(|t| t.kind),
                    Some(Kind::Ident | Kind::RawIdent)
                ) {
                    return false;
                }
                next = self.significant(next + 1);
            }
            if self.word_at(next) != b">" {
                return false;
            }
            next = self.significant(next + 1);
        }
        if matches!(self.word_at(next), b":" | b"(" | b"+" | b"!") {
            return false;
        }
        let mut frames = Vec::with_capacity(count);
        for _ in 0..count {
            let path = self.mark();
            self.bump();
            let args = self.mark();
            self.bump();
            frames.push((path, args));
        }
        self.simple_type_name();
        while let Some((path, args)) = frames.pop() {
            while self.eat(b",") {
                self.simple_type_name();
            }
            self.bump();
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
        if self.depth >= super::FLATTEN_DEPTH && self.name() && self.simple_type_chain() {
            return;
        }
        if self.current() == Some(Kind::ForcedKeyword)
            && matches!(self.word(), b"field_of" | b"gca" | b"pattern_type" | b"view_type")
        {
            self.internal_syntax();
        } else if self.eat(b"&") {
            if self.lifetime() {
                self.take_lifetime();
            }
            self.pin_mut();
            self.cast_type();
        } else if self.eat(b"*") {
            if !self.eat(b"const") {
                self.expect("mut");
            }
            self.cast_type();
        } else if self.eat(b"(") {
            let first = self.pos;
            self.list(")", Self::ty);
            if bounds && self.at(b"+") {
                let close = self.end.saturating_sub(1);
                let path = self.tree.nodes.iter().rev().nth(1);
                if !path.is_some_and(|n| n.kind == N::Path && n.first == first && self.significant(n.end) == close) {
                    self.missing("single trait path before plus");
                }
                self.bump();
                self.bounds();
            }
        } else if self.eat(b"[") {
            self.ty();
            if self.eat(b";") {
                self.expr();
            }
            self.expect("]");
        } else if self.eat(b"for") {
            self.generics(true);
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
            if !self.eat(b"unsafe") {
                self.eat(b"safe");
            }
            self.abi();
            self.expect("fn");
            self.expect("(");
            let mut first = true;
            self.list(")", |p| {
                p.pointer_parameter(first);
                first = false;
            });
            if self.eat(b"->") {
                self.ty();
            }
        } else if self.dyn_type() || self.at(b"impl") {
            self.bump();
            let count = self.bounds();
            if !bounds && count > 1 {
                self.missing("parenthesized type with multiple bounds");
            }
        } else if self.lifetime() || self.at(b"?") {
            if self.lifetime() && self.following() != b"+" {
                self.missing("trait bound after lifetime");
            }
            self.bounds();
        } else if self.eat(b"!") || self.eat(b"_") {
        } else if self.path_start() || self.at(b"<") {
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
    }

    fn pointer_parameter(&mut self, first: bool) {
        self.attrs();
        if self.eat(b"...") || self.receiver(first) {
            return;
        }
        if matches!(self.word(), b"mut" | b"&")
            && self.after_next() == b":"
            && !self.tree.source[self.tree.offset(self.significant(self.significant(self.pos + 1) + 1))..]
                .starts_with(b"::")
        {
            self.pattern(false);
            self.expect(":");
        } else if (self.name() || self.at(b"_")) && self.following() == b":" && !self.next_is_path_separator() {
            self.bump();
            self.bump();
        }
        self.ty();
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

    pub(super) fn pattern(&mut self, alternatives: bool) {
        let m = self.mark();
        if alternatives {
            self.eat(b"|");
        }
        self.nested(|p| {
            p.pattern_one();
            while alternatives && p.eat(b"|") {
                p.pattern_one();
            }
        });
        self.finish(m, N::Pattern);
    }

    fn pattern_one(&mut self) {
        if self.eat(b"&") {
            self.pin_mut();
            let grouped = self.at(b"(");
            let start = self.pos;
            self.pattern(false);
            if !grouped
                && self
                    .tree
                    .leaves
                    .get(start as usize)
                    .is_some_and(|t| matches!(t.kind, Kind::Literal(_)))
                && self.word_at(self.significant(start + 1)) == b"."
                && self.tree.source[self.tree.offset(self.significant(start + 1))..].starts_with(b"..=")
            {
                self.missing("parenthesized range after reference");
            }
            return;
        }
        if self.at(b"box") {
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
            self.take_name();
            if self.eat(b"@") {
                self.pattern(false);
            }
            return;
        }
        if self.eat(b"(") {
            self.list(")", Self::guard_pattern);
            return;
        }
        if self.eat(b"[") {
            self.list("]", |p| p.pattern(true));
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
        if self.eat(b"..=") {
            self.range_bound();
            return;
        }
        if self.eat(b"..") {
            if self.pattern_bound_starts() {
                self.range_bound();
            }
            return;
        }
        if self.at(b"const") && self.following() == b"{" {
            self.missing("pattern outside a const block");
            self.bump();
            self.block();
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
        if self.eat(b"..=") || self.eat(b"...") || self.eat(b"..") && self.pattern_bound_starts() {
            self.range_bound();
        }
    }

    fn guard_pattern(&mut self) {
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
            if matches!(self.current(), Some(Kind::Literal(_))) || matches!(self.word(), b"true" | b"false") {
                let m = self.mark();
                self.bump();
                self.finish(m, N::Literal);
            } else {
                self.missing("range pattern bound");
            }
        }
    }

    fn pattern_field(&mut self) {
        let first = self.pos;
        self.attrs();
        if self.at(b"..") {
            if first != self.pos {
                self.missing("unattributed rest pattern");
            }
            self.eat(b"..");
            if !self.at(b"}") {
                self.missing("closing brace after rest pattern");
            }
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
                self.missing("field pattern after colon");
            }
            self.pattern(true);
        } else if number {
            self.missing("field pattern");
        }
    }

    fn pattern_bound_starts(&self) -> bool {
        self.path_start()
            || matches!(self.current(), Some(Kind::Literal(_)))
            || matches!(self.word(), b"true" | b"false" | b"-")
    }
}
