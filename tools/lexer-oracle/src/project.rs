//! Projects pinned compiler tokens into the classes common to both scanners.

use rsc_syntax::{Base, Doc, Edition, Error, Kind, Literal};
use rustc_lexer::{Cursor, DocStyle, FrontmatterAllowed, LiteralKind as L, TokenKind as R};

pub(super) struct Expected {
    pub kind: Kind,
    pub len: usize,
    pub error: Option<Error>,
}

/// Applies the compiler's edition splits before projecting its raw kind.
pub(super) fn next(text: &str, edition: Edition, preamble: bool, indented: bool) -> Expected {
    let allowed = if preamble {
        FrontmatterAllowed::Yes
    } else {
        FrontmatterAllowed::No
    };
    let mut cursor = Cursor::new(text, allowed);
    let token = cursor.advance_token();
    let mut len = token.len as usize;
    let modern = edition >= Edition::E2021;
    let mut error = None;
    let kind = match token.kind {
        R::Whitespace => Kind::Whitespace,
        R::Frontmatter {
            has_invalid_preceding_whitespace: true,
            ..
        } => {
            len = text.len() - text.trim_start_matches(rustc_lexer::is_whitespace).len();
            Kind::Whitespace
        }
        R::Frontmatter { invalid_infostring, .. } => {
            let spelling = &text[..len];
            let open = spelling.bytes().take_while(|&b| b == b'-').count();
            let last = spelling.rsplit_once('\n').map(|(_, line)| line);
            let close = last.unwrap_or_default().trim_matches([' ', '\t']);
            // A missing final newline also sets the raw infostring flag. Test the header with that newline restored.
            let invalid_header = if invalid_infostring && !text.contains('\n') {
                let complete = format!("{text}\n");
                matches!(
                    Cursor::new(&complete, FrontmatterAllowed::Yes).advance_token().kind,
                    R::Frontmatter {
                        invalid_infostring: true,
                        ..
                    }
                )
            } else {
                invalid_infostring
            };
            error = if indented || open > 255 || invalid_header {
                Some(Error::InvalidFrontmatter)
            } else if !close.starts_with("---") {
                Some(Error::UnterminatedFrontmatter)
            } else if last.is_some_and(|s| s.starts_with([' ', '\t']))
                || close.len() != open
                || !close.bytes().all(|b| b == b'-')
            {
                Some(Error::InvalidFrontmatter)
            } else {
                spelling.contains('\r').then_some(Error::ForbiddenCharacter)
            };
            Kind::Frontmatter
        }
        R::LineComment { doc_style } => Kind::LineComment(doc(doc_style)),
        R::BlockComment { doc_style, terminated } => {
            if !terminated {
                error = Some(Error::UnterminatedComment);
            }
            Kind::BlockComment(doc(doc_style))
        }
        R::Ident | R::InvalidIdent | R::UnknownPrefix => {
            if token.kind == R::InvalidIdent {
                error = Some(Error::InvalidIdentifier);
            }
            if token.kind == R::UnknownPrefix && modern {
                error = Some(Error::ReservedPrefix);
            }
            Kind::Ident
        }
        R::RawIdent => {
            error = forbidden_raw(&text[2..len]);
            Kind::RawIdent
        }
        R::ForcedKeywordIdent if modern => Kind::ForcedKeyword,
        R::ForcedKeywordIdent => {
            len = 1;
            Kind::Ident
        }
        R::RawLifetime if modern => {
            error = forbidden_raw(&text[3..len])
                .or_else(|| text[len..].starts_with('\'').then_some(Error::CharacterLength));
            Kind::RawLifetime
        }
        R::RawLifetime => {
            len = 2;
            Kind::Lifetime
        }
        R::UnknownPrefixLifetime => {
            if modern {
                error = Some(Error::ReservedPrefix);
            }
            Kind::Lifetime
        }
        R::Lifetime { starts_with_number } => {
            if starts_with_number {
                error = Some(Error::InvalidLifetime);
            }
            Kind::Lifetime
        }
        R::GuardedStrPrefix if edition < Edition::E2024 => {
            len = 1;
            Kind::Punct(b'#')
        }
        R::GuardedStrPrefix => {
            let mut guarded = Cursor::new(text, FrontmatterAllowed::No);
            let string = guarded.guarded_double_quoted_string();
            len = string.map_or_else(
                || text.bytes().take_while(|&b| b == b'#').count(),
                |g| g.token_len as usize,
            );
            error = Some(if string.is_some_and(|g| !g.terminated) {
                Error::UnterminatedLiteral
            } else {
                Error::ReservedHashes
            });
            Kind::Guarded
        }
        R::Literal {
            kind: L::CStr { .. } | L::RawCStr { .. },
            ..
        } if !modern => {
            len = if text.starts_with("cr") { 2 } else { 1 };
            Kind::Ident
        }
        R::Literal { kind, suffix_start } => {
            error = crate::literal::error(&text[..len], kind, suffix_start as usize);
            Kind::Literal(match kind {
                L::Int { base, .. } => Literal::Integer(match base {
                    rustc_lexer::Base::Binary => Base::Binary,
                    rustc_lexer::Base::Octal => Base::Octal,
                    rustc_lexer::Base::Decimal => Base::Decimal,
                    rustc_lexer::Base::Hexadecimal => Base::Hexadecimal,
                }),
                L::Float { .. } => Literal::Float,
                L::Char { .. } => Literal::Char,
                L::Byte { .. } => Literal::Byte,
                L::Str { .. } => Literal::Str,
                L::ByteStr { .. } => Literal::ByteStr,
                L::CStr { .. } => Literal::CStr,
                L::RawStr { .. } => Literal::RawStr,
                L::RawByteStr { .. } => Literal::RawByteStr,
                L::RawCStr { .. } => Literal::RawCStr,
            })
        }
        R::Unknown => {
            error = Some(Error::UnknownCharacter);
            Kind::Invalid
        }
        R::Semi
        | R::Comma
        | R::Dot
        | R::OpenParen
        | R::CloseParen
        | R::OpenBrace
        | R::CloseBrace
        | R::OpenBracket
        | R::CloseBracket
        | R::At
        | R::Pound
        | R::Tilde
        | R::Question
        | R::Colon
        | R::Dollar
        | R::Eq
        | R::Bang
        | R::Lt
        | R::Gt
        | R::Minus
        | R::And
        | R::Or
        | R::Plus
        | R::Star
        | R::Slash
        | R::Caret
        | R::Percent => Kind::Punct(text.as_bytes()[0]),
        R::Eof => unreachable!("the caller requires a nonempty input"),
    };
    if matches!(
        kind,
        Kind::LineComment(Doc::Inner | Doc::Outer) | Kind::BlockComment(Doc::Inner | Doc::Outer)
    ) && text[..len].contains('\r')
        && error.is_none()
    {
        error = Some(Error::ForbiddenCharacter);
    }
    Expected { kind, len, error }
}

fn doc(style: Option<DocStyle>) -> Doc {
    match style {
        None => Doc::None,
        Some(DocStyle::Inner) => Doc::Inner,
        Some(DocStyle::Outer) => Doc::Outer,
    }
}

fn forbidden_raw(name: &str) -> Option<Error> {
    matches!(name, "_" | "self" | "Self" | "crate" | "super").then_some(Error::ForbiddenRawName)
}
