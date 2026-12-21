//! Item declarations, fields, and function signatures.

use super::{E, Mark, N, Parser, Scope, Visibility};
use crate::{Edition, Kind, ParseDiagnostic};
use alloc::vec::Vec;

impl Parser<'_> {
    pub(super) fn items(&mut self, in_body: bool) {
        self.inner_attrs();
        // A missing brace can make later top-level items appear to be members.
        // Keep their placement errors only if this list closes.
        let mut pending = Vec::new();
        while !self.eof() && !(in_body && self.at(b"}")) {
            let before = self.pos;
            if let Some(error) = self.declaration(in_body) {
                super::push_syntax(&mut pending, error);
            }
            if before == self.pos {
                self.recover("item");
            }
        }
        if self.at(b"}") {
            self.tree.errors.extend(pending);
        }
    }

    pub(super) fn declaration(&mut self, in_body: bool) -> Option<ParseDiagnostic> {
        self.record(super::edit::Entry::Declaration(in_body));
        let m = self.mark();
        let attrs = self.attrs();
        self.conflict_marker();
        if self.eof() || in_body && self.at(b"}") || m.token != self.pos && self.at(b";") {
            if let Some(attrs) = attrs {
                self.attribute_error(attrs.last_start, self.end, "item after attribute");
            }
            if self.eat(b";") {
                self.finish(m, N::Error);
            }
            return None;
        }
        if self.token_edition() >= Edition::E2018 && self.at(b"async") && matches!(self.following(), b"pub" | b"const")
        {
            self.bump();
            self.missing("function qualifier order");
        }
        if self.item_starts() || self.at(b"const") {
            return self.item(m);
        } else if self.path_start() {
            let start = self.pos;
            self.path(false);
            // Item macros require a simple path. A generic list is invalid even if a call follows.
            if let Some(angle) = (start..self.end).find(|&i| self.word_at(i) == b"<") {
                self.diagnostic_at(angle, E::Expected("simple macro path"));
            }
            if self.eat(b"!") {
                self.macro_item();
            } else if self.end == start + 1 && self.scope == Scope::Trait && self.eat(b":") {
                self.ty();
                if !self.eat(b",") {
                    self.eat(b";");
                }
                self.diagnostic_span(start, self.end, E::Expected("associated item"));
                self.finish(m, N::Error);
                return None;
            } else if self.end == start + 1 && self.invalid_item_head(start) {
                // Check a lone name only after ruling out a macro invocation.
                self.diagnostic_at(start, E::Expected("item"));
                if matches!(self.word(), b"(" | b"{") {
                    self.token_tree();
                    self.eat(b";");
                }
                self.finish(m, N::Error);
                return None;
            } else if self.eof() && self.end > start {
                let last = if self.end >= 2 && self.word_at(self.end - 1) == b":" && self.word_at(self.end - 2) == b":"
                {
                    self.end - 2
                } else {
                    self.end - 1
                };
                self.diagnostic_span(last, self.end, E::Expected("item"));
                self.finish(m, N::Error);
                return None;
            } else {
                self.missing("item");
            }
            self.finish(m, N::Item);
        } else {
            self.recover("item");
        }
        None
    }

    fn invalid_item_head(&self, start: u32) -> bool {
        let word = self.word_at(start);
        matches!(self.word(), b"(" | b"{" | b"<")
            || matches!(word, b"default" | b"macro_rules" | b"import" | b"require")
            || word == b"async" && matches!(self.word(), b"const" | b"pub")
            || [
                b"pub".as_slice(),
                b"fn",
                b"mod",
                b"use",
                b"type",
                b"const",
                b"static",
                b"struct",
                b"trait",
                b"enum",
                b"impl",
                b"extern",
                b"unsafe",
            ]
            .iter()
            .any(|keyword| word.eq_ignore_ascii_case(keyword))
    }

    pub(super) fn item_starts(&self) -> bool {
        match self.word() {
            b"pub" | b"fn" | b"struct" | b"enum" | b"trait" | b"impl" | b"type" | b"mod" | b"extern" | b"macro" => true,
            b"use" => !matches!(self.following(), b"|"),
            b"static" => !matches!(self.following(), b"|" | b"move" | b"use"),
            b"const" => !matches!(self.following(), b"{" | b"|" | b"move" | b"use"),
            b"reuse" => self.reuse_item(),
            b"gen" if self.token_edition() >= Edition::E2024 => {
                matches!(self.following(), b"fn" | b"unsafe" | b"extern")
            }
            b"async" => {
                matches!(self.following(), b"fn" | b"unsafe" | b"extern")
                    || self.following() == b"gen" && matches!(self.after_next(), b"fn" | b"unsafe" | b"extern")
            }
            b"unsafe" => !matches!(self.following(), b"{" | b"(") && !self.following().starts_with(b"'"),
            b"default" | b"safe" if self.scope == Scope::Block => false,
            b"default" | b"final" => matches!(
                self.following(),
                b"impl" | b"fn" | b"type" | b"const" | b"unsafe" | b"async" | b"extern" | b"reuse" | b"safe" | b"gen"
            ),
            b"safe" => matches!(self.following(), b"fn" | b"extern" | b"static"),
            b"auto" => self.following() == b"trait",
            b"union" => self.name_at(self.significant(self.pos + 1)),
            b"macro_rules" => self.following() == b"!" && !matches!(self.after_next(), b"{" | b"(" | b"["),
            _ => false,
        }
    }

    fn reuse_item(&self) -> bool {
        let next = self.significant(self.pos + 1);
        match self.word_at(next) {
            b"impl" | b"self" | b"Self" | b"super" | b"crate" => true,
            b"const" | b"unsafe" => self.after_next() == b"impl",
            b"<" => {
                let tail = &self.tree.source[self.tree.offset(next)..];
                !tail.starts_with(b"<=") && !tail.starts_with(b"<<=") && !tail.starts_with(b"<-")
            }
            _ => self.name_at(next),
        }
    }

    pub(super) fn item(&mut self, mark: Mark) -> Option<ParseDiagnostic> {
        let mut misplaced = None;
        self.nested(|p| misplaced = p.item_body());
        self.finish(mark, N::Item);
        misplaced
    }

    fn before_trait(&self) -> bool {
        let mut depth = 0u32;
        for i in self.pos + 1..self.len() {
            match self.word_at(i) {
                b"(" => depth += 1,
                b")" if depth == 1 => {
                    return matches!(
                        self.word_at(self.significant(i + 1)),
                        b"trait" | b"unsafe" | b"auto" | b"const"
                    );
                }
                b")" => depth -= 1,
                _ => {}
            }
        }
        false
    }

    fn item_body(&mut self) -> Option<ParseDiagnostic> {
        let start = self.pos;
        let before = self.tree.errors.len();
        self.visibility(Visibility::Item);
        if self.rejected_since(before) && self.word_at(self.end - 1) != b")" {
            return None;
        }
        // An inherent implementation may name a parenthesized path, including (crate::T).
        let restricted =
            self.at(b"impl") && self.following() == b"(" && (self.after_next() == b"in" || self.before_trait());
        if restricted {
            self.unstable("impl_restriction");
            self.bump();
            self.restriction();
        }
        let qualifiers = self.mark();
        let mut last = 0;
        let mut impl_modifier = false;
        let mut alias_modifier = restricted;
        loop {
            let rank = match self.word() {
                b"default" => {
                    self.unstable("specialization");
                    1
                }
                b"final" => {
                    self.unstable("final_associated_functions");
                    1
                }
                b"auto" if self.following() == b"trait" => {
                    alias_modifier = true;
                    self.unstable("auto_traits");
                    self.bump();
                    continue;
                }
                b"gen" if self.token_edition() >= Edition::E2024 => {
                    self.unstable("gen_blocks");
                    self.bump();
                    continue;
                }
                b"const"
                    if matches!(
                        self.following(),
                        b"fn" | b"unsafe" | b"extern" | b"impl" | b"trait" | b"auto" | b"gen" | b"async" if self.following() != b"async" || self.token_edition() >= Edition::E2018
                    ) =>
                {
                    2
                }
                b"async" => {
                    if self.token_edition() == Edition::E2015 {
                        self.diagnostic(E::Expected("Rust 2018 or later for an async function"));
                    }
                    3
                }
                b"unsafe" | b"safe" => 4,
                _ => break,
            };
            if rank <= last {
                self.missing("function qualifier order");
            }
            if self.at(b"const") && matches!(self.following(), b"impl" | b"trait" | b"auto") {
                self.unstable("const_trait_impl");
            }
            last = rank;
            alias_modifier |= self.at(b"unsafe");
            impl_modifier |= matches!(self.word(), b"unsafe" | b"default");
            self.bump();
        }
        if qualifiers.token != self.pos {
            self.check_item_qualifiers(qualifiers);
        }
        let misplaced = self.misplaced_member();
        let previous = self.tree.errors.len();
        self.item_kind(start, alias_modifier, impl_modifier);
        let expected = misplaced?;
        if self.halted || self.rejected_since(previous) {
            return None;
        }
        // A declaration with a body needs only its header. A semicolon belongs to the declaration.
        let mut end = (start..self.end)
            .find(|&token| self.tree.leaves[token as usize].kind == Kind::Punct(b'{'))
            .unwrap_or(self.end);
        if end > start && self.tree.leaves[(end - 1) as usize].kind == Kind::Whitespace {
            end -= 1;
        }
        Some(ParseDiagnostic {
            reason: E::Expected(expected),
            range: self.tree.offset(start)..self.tree.offset(end),
        })
    }

    fn misplaced_member(&self) -> Option<&'static str> {
        let expected = match self.scope {
            Scope::Impl | Scope::Trait => "associated item",
            Scope::Foreign => "foreign item",
            Scope::Block | Scope::File | Scope::Module => return None,
        };
        match self.word() {
            b"struct" | b"enum" | b"union" | b"trait" | b"impl" | b"mod" | b"use" | b"macro" | b"macro_rules" => {
                Some(expected)
            }
            b"const" if self.following() == b"{" => Some(expected),
            b"extern" if matches!(self.following(), b"crate" | b"{") || self.after_next() == b"{" => Some(expected),
            b"reuse" if self.scope == Scope::Foreign => Some(expected),
            _ => None,
        }
    }

    fn item_kind(&mut self, start: u32, alias_modifier: bool, impl_modifier: bool) {
        if self.eat(b"extern") {
            if self.eat(b"crate") {
                let name = self.pos;
                if !self.eat(b"self") && self.take_name() && self.at(b"-") {
                    while self.eat(b"-") {
                        if !self.take_name() {
                            return;
                        }
                    }
                    self.diagnostic_span(name, self.end, E::Expected("crate name without hyphens"));
                }
                self.rename();
                self.expect(";");
                return;
            }
            self.abi_literal();
            if self.at(b"{") {
                self.item_block(Scope::Foreign);
                return;
            }
            if !self.at(b"fn") {
                self.missing("foreign module or function");
            }
        }
        match self.word() {
            b"fn" => self.function(),
            b"struct" | b"enum" | b"union" => self.adt(),
            b"impl" => self.impl_item(impl_modifier),
            b"trait" => self.trait_item(start, alias_modifier),
            b"mod" => {
                self.bump();
                self.take_name();
                if !self.eat(b";") {
                    self.item_block(Scope::Module);
                }
            }
            b"reuse" if self.reuse_item() => self.delegation(),
            b"use" => {
                self.bump();
                self.use_tree();
                self.expect(";");
            }
            b"const" if self.following() == b"{" => {
                self.unstable("const_block_items");
                self.bump();
                self.block_inner(false);
            }
            b"const" | b"static" => {
                let mut previous = self.tree.errors.len();
                let keyword = self.pos;
                let is_const = self.at(b"const");
                self.bump();
                let name = self.pos;
                if !is_const && self.scope == Scope::Block && self.at(b":") {
                    self.diagnostic_at(keyword, E::Expected("static name"));
                }
                if !is_const {
                    self.eat(b"mut");
                } else if self.eat(b"let") {
                    self.diagnostic_span(keyword, self.end, E::Expected("one declaration keyword"));
                } else if self.name() && self.following() == b"(" {
                    self.missing("fn before constant function name");
                }
                if !is_const || !self.eat(b"_") {
                    self.take_name();
                }
                if self.at(b"<") {
                    if is_const {
                        self.unstable("generic_const_items");
                        self.generics(true);
                    } else {
                        self.reject_generics("static without generic parameters");
                    }
                }
                let colon = self.eat(b":");
                if self.eof() && !self.rejected_since(previous) {
                    self.diagnostic_at(self.end - 1, E::Expected(if colon { "type" } else { ":" }));
                    return;
                }
                if (matches!(self.word(), b"=" | b";") || is_const && self.at(b"where"))
                    && !self.rejected_since(previous)
                {
                    self.missing_after(if colon { "type" } else { "type annotation" });
                    previous = self.tree.errors.len();
                } else {
                    if !colon {
                        self.missing(":");
                    }
                    self.ty();
                }
                let clause = self.pos;
                self.where_clause();
                let end = self.end;
                let initialized = self.initializer();
                if initialized {
                    self.expr();
                    self.where_clause();
                }
                if !self.eat(b";") {
                    if self.eof() && !self.rejected_since(previous) {
                        self.diagnostic_at(self.end - 1, E::Expected(";"));
                    } else {
                        self.missing_semicolon(";", previous);
                    }
                } else if !self.rejected_since(previous) {
                    if is_const && self.scope == Scope::Foreign {
                        self.diagnostic_at(name, E::Expected("foreign static"));
                    } else if initialized && end > clause {
                        self.diagnostic_span(clause, end, E::Expected("where clause after const initializer"));
                    } else if !is_const && matches!(self.scope, Scope::Trait | Scope::Impl) {
                        self.diagnostic_span(start, self.end, E::Expected("associated item"));
                    }
                }
            }
            b"type" => {
                if self.scope == Scope::Foreign {
                    self.unstable("extern_types");
                }
                self.bump();
                self.take_name();
                if self.at(b"<") {
                    self.generics(true);
                }
                if self.eat(b":") {
                    self.bounds();
                }
                self.where_clause();
                if self.eat(b"=") {
                    self.ty();
                    self.where_clause();
                }
                self.expect(";");
            }
            b"macro_rules" => {
                if self.word_at(start) == b"pub" {
                    self.diagnostic_span(start, self.end, E::Expected("macro_rules without visibility"));
                }
                self.bump();
                self.expect("!");
                self.take_name();
                self.macro_item();
            }
            b"macro" => {
                self.unstable("decl_macro");
                self.bump();
                self.take_name();
                let short = self.at(b"(");
                if short {
                    self.token_tree();
                }
                if !self.at(b"{") {
                    self.missing(if short { "{" } else { "( or {" });
                }
                if self.group_end().is_some() {
                    self.token_tree();
                }
            }
            _ if self
                .tree
                .nodes
                .last()
                .is_some_and(|n| n.kind == N::Visibility && n.first == start && n.end == self.end) =>
            {
                self.incomplete_visibility(start);
            }
            _ if self.word_at(start) == b"default" => self.diagnostic_at(start, E::Expected("item declaration")),
            _ => self.recover("item declaration"),
        }
    }

    fn incomplete_visibility(&mut self, start: u32) {
        let expected = E::Expected("item declaration");
        let bare = self.end == start + 1;
        if self.at(b"pub") {
            // Let the next declaration keep its visibility.
            self.diagnostic(expected);
        } else if self.at(b"(") {
            if bare {
                self.diagnostic_at(self.significant(self.pos + 1), expected);
            } else {
                self.diagnostic_span(start, self.end, expected);
            }
            self.token_tree();
        } else if self.name() && matches!(self.following(), b"(" | b"{" | b"<") {
            // A name and a parameter list or body suggest a missing item keyword.
            let (first, end) = match (bare, self.scope) {
                (true, _) => (start, self.pos + 1),
                (false, Scope::Block) => (start, self.end),
                _ => (self.pos, self.pos + 1),
            };
            self.diagnostic_span(first, end, expected);
            self.bump();
            if self.at(b"<") {
                self.generics(true);
            }
            if self.at(b"(") {
                self.token_tree();
            }
            if self.at(b"{") {
                self.token_tree();
            } else {
                self.eat(b";");
            }
        } else if self.name() && self.following() != b"!" && !(self.following() == b":" && self.after_next() == b":") {
            let end = self.end;
            self.bump();
            if bare || self.scope == Scope::Block {
                self.diagnostic_span(start, end, expected);
            } else {
                self.diagnostic(expected);
            }
            self.eat(b";");
        } else {
            // Leave closing braces, attributes and macro paths for the enclosing list.
            self.diagnostic_span(start, self.end, expected);
        }
    }

    /// Checks each prefix against the declaration it modifies. An ABI can precede a function or a foreign block.
    fn check_item_qualifiers(&mut self, start: Mark) {
        let mut target = self.word();
        let foreign = target == b"extern";
        if foreign {
            let mut next = self.significant(self.pos + 1);
            if matches!(self.kind_at(next), Some(Kind::Literal(_))) {
                next = self.significant(next + 1);
            }
            target = self.word_at(next);
            if !matches!(target, b"{" | b"crate") {
                return;
            }
        }
        let mut at = start.token;
        while at < self.pos {
            let qualifier = self.word_at(at);
            let allowed = match target {
                b"impl" => matches!(qualifier, b"default" | b"final" | b"const" | b"unsafe"),
                b"trait" => matches!(qualifier, b"const" | b"unsafe" | b"auto"),
                b"type" | b"const" | b"reuse" => matches!(qualifier, b"default" | b"final"),
                b"static" => matches!(qualifier, b"safe" | b"unsafe"),
                b"mod" => qualifier == b"unsafe",
                b"{" if foreign => qualifier == b"unsafe",
                b"crate" if foreign => false,
                b"struct" | b"enum" | b"union" | b"use" | b"macro_rules" | b"macro" => false,
                // A function accepts each prefix. The declaration parser diagnoses a missing item keyword.
                _ => return,
            };
            if !allowed {
                self.diagnostic_at(at, E::Expected("item permitting this qualifier"));
                self.finish(Mark { token: at, ..start }, N::Error);
                return;
            }
            at = self.significant(at + 1);
        }
    }

    fn macro_item(&mut self) {
        let semi = !self.at(b"{");
        let group = self.pos;
        let balanced = self.token_tree();
        if semi && !self.eat(b";") && balanced {
            self.diagnostic_span(group, self.end, E::Expected(";"));
            self.finish(self.mark(), N::Error);
        }
    }

    fn item_block(&mut self, scope: Scope) {
        if self.expect("{") {
            let outer = core::mem::replace(&mut self.scope, scope);
            self.items(true);
            self.scope = outer;
            self.expect("}");
        }
    }

    fn function(&mut self) {
        let keyword = self.pos;
        self.bump();
        let previous = self.tree.errors.len();
        self.take_name();
        let generic = self.at(b"<");
        if generic {
            self.generics(true);
        }
        if self.eat(b"(") {
            let mut first = true;
            self.list(")", |p| {
                p.parameter(first);
                first = false;
            });
        } else if self.rejected_since(previous) || !generic && self.at(b"::") || self.at(b")") {
            self.missing("(");
        } else if self.at(b"for") {
            self.diagnostic_at(keyword, E::Expected("impl before a trait implementation"));
        } else {
            self.missing_after("function parameters");
        }
        if self.eat(b"->") {
            self.ty();
        }
        self.where_clause();
        if self.at(b"->") && self.after_next() == b"{" {
            self.advance(2);
            self.missing("return type");
        }
        if self.at(b"contract_requires") {
            self.unstable("contracts_internals");
            self.bump();
            self.block();
        }
        if self.at(b"contract_ensures") {
            self.unstable("contracts_internals");
            self.bump();
            self.expr();
        }
        if self.at(b"=") && !self.at(b"=>") && !self.at(b"==") {
            let start = self.pos;
            self.bump();
            let previous = self.tree.errors.len();
            self.expr();
            self.eat(b";");
            if !self.rejected_since(previous) {
                self.diagnostic_span(start, self.end, E::Expected("function body"));
            }
        } else if !self.eat(b";") {
            if matches!(self.scope, Scope::Foreign | Scope::Trait) && self.at(b"}") {
                self.missing_semicolon(";", previous);
            } else {
                self.block();
            }
        }
    }

    fn parameter(&mut self, first: bool) {
        let m = self.mark();
        self.attrs();
        self.conflict_marker();
        let constant = self.at(b"const");
        if constant {
            self.unstable("function_arg_const_generics");
            self.bump();
        }
        if !self.variadic() && !self.receiver(first) {
            let anonymous = self.scope == Scope::Trait && self.token_edition() == Edition::E2015;
            if anonymous
                && (self.at(b"[")
                    || self.path_start()
                        && (matches!(self.following(), b"," | b")" | b"<") || self.next_is_path_separator()))
            {
                let start = self.pos;
                self.ty();
                if self.at(b":") {
                    self.diagnostic_span(
                        start,
                        self.end,
                        E::Expected("simple parameter name in a Rust 2015 trait"),
                    );
                    self.bump();
                    self.ty();
                }
            } else {
                let start = self.pos;
                let previous = self.tree.errors.len();
                if anonymous {
                    self.pattern(false);
                } else {
                    self.binding_pattern();
                }
                if anonymous && self.at(b":") && !self.rejected_since(previous) {
                    // Rust 2015 permits one prefix token. The lexer splits a joint && into two leaves.
                    let name = match self.word_at(start) {
                        b"&" if self.word_at(start + 1) == b"&" => self.significant(start + 2),
                        b"&" | b"mut" => self.significant(start + 1),
                        _ => start,
                    };
                    if self.significant(name + 1) != self.pos {
                        self.diagnostic_span(
                            start,
                            self.end,
                            E::Expected("simple parameter name in a Rust 2015 trait"),
                        );
                    }
                }
                if self.eat(b":") {
                    if constant || !self.eat(b"...") {
                        self.ty();
                        if !self.rejected_since(previous) {
                            self.parameter_tail();
                        }
                    }
                } else if !anonymous {
                    self.missing("parameter type");
                }
            }
            self.parameter_default();
        }
        self.finish(m, N::Parameter);
    }

    // An unseparated second operand belongs to this parameter. Keep the error inside it.
    fn parameter_tail(&mut self) {
        let previous = self.tree.errors.len();
        if self.lifetime() {
            self.bump();
        } else if self.name() && self.word_at(self.end - 1).starts_with(b"'") {
            self.path(true);
        } else if self.at(b"&") || self.at(b"[") {
            if self.at(b"&") {
                self.bump();
                self.eat(b"&");
                self.eat(b"mut");
            }
            if self.at(b"*") || self.lifetime() {
                self.missing("parameter type");
                return;
            }
            self.expr();
        } else {
            return;
        }
        if !self.rejected_since(previous) {
            self.missing("parameter separator");
        }
    }

    pub(super) fn receiver(&mut self, first: bool) -> bool {
        if self.at(b"*")
            && (self.following() == b"self"
                || matches!(self.following(), b"mut" | b"const") && self.after_next() == b"self")
        {
            self.bump();
            if !self.at(b"self") {
                self.bump();
            }
            self.recover("receiver without a raw pointer");
            return true;
        }
        if !matches!(self.word(), b"self" | b"&" | b"mut") {
            return false;
        }
        let saved = (self.pos, self.end);
        let reference = self.eat(b"&");
        if reference && self.lifetime() {
            self.bump();
        }
        let diagnostics = self.tree.errors.len();
        self.pin_mut();
        if !self.eat(b"self") || self.at(b"::") {
            self.tree.errors.truncate(diagnostics);
            (self.pos, self.end) = saved;
            return false;
        }
        let mut invalid = (!first).then_some((saved.0, self.end));
        if self.eat(b":") {
            let start = self.pos;
            self.ty();
            if reference {
                invalid = Some((start, self.end));
            }
        }
        if let Some((start, end)) = invalid
            && !self.rejected_since(diagnostics)
        {
            self.diagnostic_span(start, end, E::Expected("unqualified first self parameter"));
        }
        true
    }
    fn adt(&mut self) {
        let keyword = self.pos;
        let kind = self.word();
        self.bump();
        if kind == b"enum" && self.eat(b"struct") {
            self.diagnostic_span(keyword, self.end, E::Expected("one declaration keyword"));
        }
        self.take_name();
        if self.at(b"<") {
            self.generics(true);
        }
        if kind == b"struct" && self.eat(b"(") {
            self.list(")", |p| p.field(false));
            self.where_clause();
            self.expect(";");
            return;
        }
        self.where_before_body(kind == b"struct");
        if kind == b"struct" && self.eat(b";") {
            return;
        }
        if self.expect("{") {
            if kind == b"enum" {
                self.list("}", |p| {
                    let Some(m) = p.field_start(true) else { return };
                    if p.at(b"_") {
                        p.unstable("unnamed_enum_variants");
                        p.bump();
                    } else {
                        p.take_name();
                    }
                    if p.eat(b"(") {
                        p.list(")", |p| p.field(false));
                    } else if p.eat(b"{") {
                        p.list("}", |p| p.field(true));
                    }
                    if p.initializer() {
                        p.expr();
                    }
                    p.finish(m, N::Field);
                });
            } else {
                self.list("}", |p| p.field(true));
            }
        }
    }

    fn field_start(&mut self, named: bool) -> Option<Mark> {
        let m = self.mark();
        if let Some(attrs) = self.attrs()
            && named
            && self.at(b"}")
            && matches!(
                self.tree.leaves[attrs.last_start as usize].kind,
                Kind::LineComment(_) | Kind::BlockComment(_)
            )
        {
            self.attribute_error(attrs.last_start, self.end, "identifier");
            self.finish(m, N::Error);
            return None;
        }
        self.conflict_marker();
        self.visibility(if named {
            Visibility::NamedField
        } else {
            Visibility::TupleField
        });
        Some(m)
    }

    fn field(&mut self, named: bool) {
        let previous = self.tree.errors.len();
        let Some(m) = self.field_start(named) else { return };
        if self.at(b"mut") {
            self.unstable("mut_restriction");
            self.bump();
            self.restriction();
        }
        if named && self.at(b"unsafe") && self.following() != b"fn" {
            self.unstable("unsafe_fields");
            self.bump();
        }
        if named && matches!(self.word(), b"fn" | b"struct") && self.following() != b"(" {
            let start = self.pos;
            if self.at(b"fn") {
                self.function();
            } else {
                self.bump();
                self.take_name();
            }
            self.diagnostic_span(start, self.end, E::Expected("field declaration"));
            self.finish(m, N::Error);
            return;
        }
        if named {
            self.take_name();
            self.expect(":");
        }
        self.ty();
        if self.at(b"=") {
            self.unstable("default_field_values");
            self.bump();
            self.expr();
        }
        if named
            && (self.name() || matches!(self.word(), b"pub" | b"#" | b"fn" | b"struct"))
            && !self.rejected_since(previous)
        {
            if self.token_edition() >= Edition::E2018
                && self.word_at(self.end - 1) == b"dyn"
                && matches!(self.word(), b"fn" | b"struct")
            {
                if self.at(b"fn") && self.following() != b"(" {
                    self.bump();
                    self.missing_after("comma after field");
                }
            } else {
                self.missing_after("comma after field");
            }
        }
        self.finish(m, N::Field);
    }

    fn delegation(&mut self) {
        let start = self.pos;
        self.unstable("fn_delegation");
        self.bump();
        self.eat(b"const");
        self.eat(b"unsafe");
        if self.eat(b"impl") {
            if self.parameter_list_ahead() {
                self.generics(true);
            }
            self.eat(b"!");
            self.cast_type();
            if self.eat(b"for") {
                self.ty();
                self.where_clause();
            } else {
                self.where_clause();
                self.diagnostic_span(start, self.end, E::Expected("trait implementation for delegation"));
            }
        } else {
            self.path_with_suffix(false, true);
            if self.eat(b"::") {
                if !self.eat(b"*") && self.expect("{") {
                    self.list("}", |p| {
                        if matches!(p.word(), b"self" | b"super" | b"crate" | b"Self") {
                            p.bump();
                        } else {
                            p.take_name();
                        }
                        p.rename();
                    });
                }
            } else {
                self.rename();
            }
        }
        if !self.eat(b";") {
            self.block_inner(false);
        }
    }

    fn impl_item(&mut self, modified: bool) {
        self.bump();
        if self.parameter_list_ahead() {
            self.generics(true);
        }
        if self.at(b"const") {
            self.unstable("const_trait_impl");
            self.bump();
        }
        // Before a body or where clause the bang is the entire self type.
        let negative = self.at(b"!") && !matches!(self.following(), b"{" | b"where");
        if negative {
            self.unstable("negative_impls");
            self.bump();
        }
        let start = self.pos;
        let opaque = self.at(b"impl");
        let previous = self.tree.errors.len();
        if self.at(b"for") && self.following() != b"<" {
            self.diagnostic_span(self.end, start, E::Expected("trait before for"));
        } else if self.dyn_type() {
            self.ty();
        } else {
            self.cast_type();
            // A concrete generic type is not a parameter. Leave genuine qualified paths alone.
            if self.word_at(start) == b"<" && self.rejected_since(previous) {
                let first = self.significant(start + 1);
                if self.word_at(self.significant(first + 1)) == b"<"
                    && let Some(ty) = self
                        .tree
                        .nodes
                        .iter()
                        .rev()
                        .take_while(|n| n.first >= start)
                        .find(|n| n.first == first && n.kind == N::Type)
                {
                    self.diagnostic_span(first, ty.end, E::Expected("generic parameter"));
                }
            }
        }
        // A bare trait object is a type in an inherent impl. Only the trait before for must be a single path.
        if self.at(b"+") {
            let path = self
                .tree
                .nodes
                .iter()
                .rev()
                .nth(1)
                .is_some_and(|n| n.kind == N::Path && n.first == start);
            // A missing type already has its own diagnostic at the plus.
            if !path && self.end > start {
                self.diagnostic_span(start, self.end, E::Expected("single trait path before plus"));
            }
            self.bump();
            self.bounds();
            if self.at(b"for") && !self.rejected_since(previous) {
                self.diagnostic_span(start, self.end, E::Expected("single impl trait"));
            }
        }
        if self.eat(b"for") {
            if opaque {
                self.diagnostic_span(
                    start,
                    self.significant(start + 1),
                    E::Expected("trait path in implementation"),
                );
            }
            if !self.eat(b"..") {
                self.ty();
            }
        } else if !self.rejected_since(previous) {
            if self.name() && !self.at(b"where") || self.at(b"..") {
                let next = self.significant(self.pos + 1);
                if self.name_at(next) || self.word_at(next) == b"for" {
                    self.bump();
                } else {
                    self.diagnostic_span(self.end, self.pos, E::Expected("for"));
                }
            } else if negative || modified {
                self.diagnostic_span(start, self.end, E::Expected("trait for modified implementation"));
            }
        }
        self.where_clause();
        self.item_block(Scope::Impl);
    }

    fn trait_item(&mut self, start: u32, modified: bool) {
        self.bump();
        self.take_name();
        if self.at(b"<") {
            self.generics(true);
        }
        let colon = self.pos;
        if self.eat(b":") {
            self.bounds();
        }
        let end = self.end;
        if self.eat(b"=") {
            self.unstable("trait_alias");
            self.bounds();
            self.where_clause();
            if self.expect(";") {
                if end > colon {
                    self.diagnostic_span(colon, end, E::Expected("trait alias without supertraits"));
                } else if modified {
                    self.diagnostic_span(start, self.end, E::Expected("unrestricted safe trait alias"));
                }
            }
        } else {
            self.where_clause();
            self.item_block(Scope::Trait);
        }
    }

    fn rename(&mut self) {
        if self.eat(b"as") && !self.eat(b"_") {
            self.take_name();
        }
    }

    fn use_tree(&mut self) {
        self.conflict_marker();
        self.eat(b"::");
        loop {
            if self.eat(b"{") {
                self.nested(|p| {
                    p.list("}", |p| {
                        p.reject_attrs("import path");
                        p.use_tree();
                    });
                });
                return;
            }
            if self.at(b"*=") {
                self.missing("import path");
                return;
            }
            if self.eat(b"*") {
                return;
            }
            if self.name() || matches!(self.word(), b"self" | b"super" | b"crate" | b"Self") {
                self.bump();
            } else {
                self.missing("import path");
                return;
            }
            if !self.eat(b"::") {
                self.rename();
                return;
            }
        }
    }
}
