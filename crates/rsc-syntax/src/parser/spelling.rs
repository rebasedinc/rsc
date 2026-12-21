//! The pinned compiler's text of an assertion condition. The default panic message contains it.
//! Each rule here gives the same line as `rustc_ast_pretty` at the pin. A text above 78 bytes needs
//! the compiler's line breaks. Each other form has no rule here.

use super::stream::{Fragment, Invisible, TokenBuffer};
use crate::{Element, Kind, NodeKind as N, SyntaxNode};
use alloc::string::String;

const MARGIN: usize = 78;
// Rising binding strength. The compiler compares these levels before it writes parentheses.
const RANGE: u8 = 0;
const OR: u8 = 1;
const COMPARE: u8 = 3;
const CAST: u8 = 10;
const PREFIX: u8 = 11;
const UNAMBIGUOUS: u8 = 12;

fn binary(operator: &str) -> Option<u8> {
    Some(match operator {
        "||" => OR,
        "&&" => 2,
        "==" | "!=" | "<" | ">" | "<=" | ">=" => COMPARE,
        "|" => 4,
        "^" => 5,
        "&" => 6,
        "<<" | ">>" => 7,
        "+" | "-" => 8,
        "*" | "/" | "%" => 9,
        "as" => CAST,
        _ => return None,
    })
}

fn text(node: SyntaxNode<'_>) -> Option<&str> {
    core::str::from_utf8(node.text()).ok()
}

fn elements(node: SyntaxNode<'_>) -> impl Iterator<Item = Element<'_>> {
    node.children()
        .filter(|part| !matches!(part, Element::Token(Kind::Whitespace, _)))
}

fn precedence(node: SyntaxNode<'_>) -> Option<u8> {
    Some(match node.kind() {
        N::Binary => binary(text(node.child_nodes().nth(1)?)?)?,
        // An open start changes its level with the position.
        N::Range if matches!(elements(node).next(), Some(Element::Node(start)) if start.kind() != N::Operator) => RANGE,
        N::Prefix => PREFIX,
        N::Literal | N::Path | N::Postfix | N::Aggregate => UNAMBIGUOUS,
        _ => return None,
    })
}

// `a.b` names a field. A call through it needs parentheses.
fn named_field(node: SyntaxNode<'_>) -> bool {
    node.kind() == N::Postfix
        && matches!(
            elements(node).last(),
            Some(Element::Token(Kind::Ident | Kind::RawIdent, _))
        )
}

struct Speller<'a> {
    input: &'a TokenBuffer,
    out: String,
}

impl Speller<'_> {
    /// The fragment of a capture whose parentheses exist only in the tree.
    fn captured(&self, node: SyntaxNode<'_>) -> Option<Fragment> {
        let at = node.range().start;
        match self.input.origin(self.input.indices(at..at + 1).next()?)?.invisible? {
            (Invisible::MetaVar(fragment), true) => Some(fragment),
            _ => None,
        }
    }

    // The compiler separates a float such as `0.` from a following dot.
    fn word(&mut self, word: &str) -> Option<()> {
        if self.out.ends_with('.') && word.starts_with('.') {
            return None;
        }
        self.out.push_str(word);
        Some(())
    }

    /// A captured expression has no written parentheses. The compiler adds them by precedence.
    fn operand(&mut self, mut node: SyntaxNode<'_>, needs: impl Fn(SyntaxNode<'_>, u8) -> bool) -> Option<()> {
        let mut capture = false;
        while node.kind() == N::Aggregate
            && let Some(fragment) = self.captured(node)
        {
            if !matches!(fragment, Fragment::Expr | Fragment::Expr2021) {
                return None;
            }
            node = node.child_nodes().next()?;
            capture = true;
        }
        if capture && needs(node, precedence(node)?) {
            self.out.push('(');
            self.expr(node)?;
            self.out.push(')');
            return Some(());
        }
        self.expr(node)
    }

    fn expr(&mut self, node: SyntaxNode<'_>) -> Option<()> {
        let mut nodes = node.child_nodes();
        match node.kind() {
            N::Literal => self.word(text(node)?),
            N::Path => self.sequence(node, elements(node), false),
            N::Prefix => {
                let (operator, operand) = (nodes.next()?, nodes.next()?);
                for part in elements(operator) {
                    let Element::Token(_, range) = part else { return None };
                    match core::str::from_utf8(node.source().get(range)?).ok()? {
                        word @ ("&" | "*" | "-" | "!") => self.word(word)?,
                        word @ ("mut" | "raw" | "const") => {
                            self.word(word)?;
                            self.out.push(' ');
                        }
                        _ => return None,
                    }
                }
                self.operand(operand, |_, level| level < PREFIX)
            }
            N::Binary => {
                let (left, operator, right) = (nodes.next()?, nodes.next()?, nodes.next()?);
                let operator = text(operator)?;
                let own = binary(operator)?;
                self.operand(left, |_, level| {
                    level < own || level == own && own == COMPARE || level == CAST && matches!(operator, "<" | "<<")
                })?;
                self.out.push(' ');
                self.out.push_str(operator);
                self.out.push(' ');
                if own == CAST {
                    self.ty(right)
                } else {
                    self.operand(right, |_, level| level <= own)
                }
            }
            N::Range => {
                for side in nodes {
                    if side.kind() == N::Operator {
                        self.word(text(side)?)?;
                    } else {
                        self.operand(side, |_, level| level < OR)?;
                    }
                }
                Some(())
            }
            N::Postfix => {
                let mut rest = elements(node).peekable();
                let Element::Node(base) = rest.next()? else { return None };
                let call = matches!(rest.peek(), Some(Element::Token(Kind::Punct(b'('), _)));
                self.operand(base, |inner, level| level < UNAMBIGUOUS || call && named_field(inner))?;
                self.sequence(node, rest, false)
            }
            // A struct literal starts with its path.
            N::Aggregate if matches!(elements(node).next(), Some(Element::Token(..))) => {
                self.sequence(node, elements(node), false)
            }
            _ => None,
        }
    }

    fn ty(&mut self, node: SyntaxNode<'_>) -> Option<()> {
        match self.captured(node) {
            Some(Fragment::Ty) => self.ty(node.child_nodes().next()?),
            Some(_) => None,
            None => self.sequence(node, elements(node), true),
        }
    }

    /// The direct tokens and children of one node. Each node kind permits a fixed set of tokens.
    /// A type path has no `::` before its arguments. One space follows each separator.
    fn sequence<'t>(
        &mut self,
        node: SyntaxNode<'t>,
        parts: impl Iterator<Item = Element<'t>>,
        types: bool,
    ) -> Option<()> {
        let kind = node.kind();
        // `(a,)` is a tuple. Each other last comma has no effect.
        let single = node.child_nodes().count() == 1;
        let mut length = false;
        let mut parts = parts.peekable();
        while let Some(part) = parts.next() {
            let (token, range) = match part {
                Element::Token(token, range) => (token, range),
                Element::Node(child) => {
                    match (kind, child.kind()) {
                        (N::Postfix, N::Operator) => self.word(text(child)?)?,
                        (N::Postfix | N::Path, N::Generics) => {
                            if types && self.out.ends_with("::") {
                                self.out.truncate(self.out.len() - 2);
                            }
                            self.sequence(child, elements(child), true)?;
                        }
                        (N::Generics | N::Path, N::Type) => self.ty(child)?,
                        (N::Type, N::Type) if !length => self.ty(child)?,
                        (N::Path, N::Path) => self.sequence(child, elements(child), true)?,
                        (N::Type, N::Path) if !length => {
                            self.sequence(child, elements(child), true)?;
                        }
                        (N::Aggregate | N::Postfix | N::Type, _) => self.operand(child, |_, _| false)?,
                        _ => return None,
                    }
                    continue;
                }
            };
            let word = core::str::from_utf8(node.source().get(range)?).ok()?;
            let close = match parts.peek() {
                Some(Element::Token(Kind::Punct(close @ (b')' | b']' | b'>')), _)) => Some(*close),
                _ => None,
            };
            match (kind, token, word) {
                (_, _, ",") => match close {
                    Some(b')') if single => self.out.push(','),
                    Some(_) => {}
                    None => self.out.push_str(", "),
                },
                (N::Aggregate | N::Type, _, ";") => {
                    length = true;
                    self.out.push_str("; ");
                }
                (N::Type, Kind::Lifetime | Kind::RawLifetime, _) | (N::Type, _, "mut" | "const") => {
                    self.word(word)?;
                    self.out.push(' ');
                }
                (N::Path, _, "as") => self.out.push_str(" as "),
                (N::Aggregate | N::Postfix | N::Type, _, "(" | ")" | "[" | "]")
                | (N::Postfix, Kind::Ident | Kind::RawIdent | Kind::Literal(_), _)
                | (N::Postfix, _, ":" | "await")
                | (N::Generics, Kind::Lifetime | Kind::RawLifetime | Kind::Literal(_), _)
                | (N::Generics | N::Path, _, "<" | ">")
                | (N::Type, _, "&" | "*" | "_" | "!")
                | (N::Path, Kind::Ident | Kind::RawIdent, _)
                | (N::Path, _, ":" | "self" | "Self" | "super" | "crate") => self.word(word)?,
                _ => return None,
            }
        }
        Some(())
    }
}

/// Spell the condition that occupies the first input tokens. Return no text without a checked rule.
pub(super) fn condition(input: &TokenBuffer, node: SyntaxNode<'_>, tokens: usize) -> Option<String> {
    // The tree shows only expression and type captures. A literal or path capture has other compiler rules.
    for index in 0..tokens {
        if !matches!(
            input.origin(index)?.invisible,
            None | Some((
                Invisible::MetaVar(Fragment::Expr | Fragment::Expr2021 | Fragment::Ty),
                _
            ))
        ) {
            return None;
        }
    }
    let mut speller = Speller {
        input,
        out: String::new(),
    };
    speller.operand(node, |_, _| false)?;
    // The compiler reads a carriage return and a line feed as one line feed.
    (speller.out.len() <= MARGIN && !speller.out.contains('\r')).then_some(speller.out)
}
