//! Authored standard macros in production code. Inspect parsed arguments, never commas inside their literals.
//! Format comparisons cover single cooked strings with at most one positional substitution.

use rsc_syntax::{Kind, NodeKind as N, SyntaxNode};
use std::ops::Range;

use super::{Change, MACHINE, SourceMatch, text};
use crate::clippy::binary;

type Hit = SourceMatch<'static>;

/// Compare a direct invocation outside tests. Pass true only for a resolved, unaliased standard macro.
/// For assertion changes the caller verifies primitive operands, evaluation order and formatting traits.
///
/// # Errors
/// Return the invalid group or expression range when an argument cannot be parsed.
pub fn check(node: SyntaxNode<'_>, standard: bool) -> Result<Vec<Hit>, Range<usize>> {
    let mut out = Vec::new();
    if !standard || node.kind() != N::Expression {
        return Ok(out);
    }
    let mut children = node.child_nodes();
    let (Some(path), Some(group)) = (children.next(), children.next()) else {
        return Ok(out);
    };
    if path.kind() != N::Path || group.kind() != N::TokenTree || !group.text().starts_with(b"(") {
        return Ok(out);
    }
    let name = text(path)?;
    let range = node.range();
    match name {
        "panic" | "todo" | "unimplemented" => {
            let rule = match name {
                "panic" => "clippy::panic",
                "todo" => "clippy::todo",
                _ => "clippy::unimplemented",
            };
            out.push(Hit::new(
                rule,
                range,
                format!("`{name}` should not be present in production code"),
            ));
        }
        "unreachable" => out.push(Hit::new(
            "clippy::unreachable",
            range,
            "usage of the `unreachable!` macro",
        )),
        "dbg" | "assert" | "assert_eq" | "print" | "eprint" | "println" | "eprintln" | "write" | "writeln"
        | "format" => {
            let tree = group.parse_expression().ok_or_else(|| group.range())?;
            let args: Vec<_> = tree.root().child_nodes().take(4).collect();
            let site = Site {
                name,
                range,
                head: path.range(),
                base: group.range().start,
            };
            match name {
                "dbg" => {
                    let mut hit = Hit::new(
                        "clippy::dbg_macro",
                        site.range,
                        "the `dbg!` macro is intended as a debugging tool",
                    );
                    if let [arg] = args.as_slice()
                        && arg.kind() == N::Path
                    {
                        hit = hit.replace(MACHINE, text(*arg)?.to_owned());
                    }
                    out.push(hit);
                }
                "assert" | "assert_eq" => site.assertions(&args, &mut out)?,
                _ => site.output(&args, &mut out)?,
            }
            super::preserve_comments(node, &mut out);
        }
        _ => {}
    }
    Ok(out)
}

struct Site<'a> {
    name: &'a str,
    range: Range<usize>,
    head: Range<usize>,
    base: usize,
}

impl Site<'_> {
    fn span(&self, node: SyntaxNode<'_>) -> Range<usize> {
        self.base + node.range().start..self.base + node.range().end
    }

    fn assertions(&self, args: &[SyntaxNode<'_>], out: &mut Vec<Hit>) -> Result<(), Range<usize>> {
        let Some(&first) = args.first() else {
            return Err(self.range.clone());
        };
        let plain = self.name == "assert";
        if plain && first.text() == b"true" {
            out.push(Hit::new(
                "clippy::assertions_on_constants",
                self.range.clone(),
                "this assertion is always `true`",
            ));
        }
        if !plain
            && let Some(&rhs) = args.get(1)
            && matches!(rhs.text(), b"true" | b"false")
            && first.kind() == N::Path
        {
            let negate = if rhs.text() == b"false" { "!" } else { "" };
            let mut hit = Hit::new(
                "clippy::bool_assert_comparison",
                self.range.clone(),
                "used `assert_eq!` with a literal bool",
            );
            hit.change = Change::Multipart(
                MACHINE,
                vec![
                    (self.head.clone(), "assert".into()),
                    (self.span(first).end..self.span(rhs).end, String::new()),
                    (self.span(first), format!("{negate}{}", text(first)?)),
                ],
            );
            out.push(hit);
        }
        if args.len() == if plain { 1 } else { 2 } {
            out.push(Hit::new(
                "clippy::missing_assert_message",
                self.range.clone(),
                "assert without any message",
            ));
        }
        if plain
            && let Some([left, op, right]) = binary(first)
            && op.text() == b"=="
        {
            let mut hit = Hit::new(
                "clippy::manual_assert_eq",
                self.range.clone(),
                "used `assert!` with an equality comparison",
            );
            hit.change = Change::Multipart(
                MACHINE,
                vec![
                    (self.head.end..self.head.end, "_eq".into()),
                    (self.span(left).end..self.span(right).start, ", ".into()),
                ],
            );
            out.push(hit);
        }
        Ok(())
    }

    fn output(&self, args: &[SyntaxNode<'_>], out: &mut Vec<Hit>) -> Result<(), Range<usize>> {
        let name = self.name;
        let write = matches!(name, "write" | "writeln");
        let fields = if write {
            args.get(1..).ok_or_else(|| self.range.clone())?
        } else {
            args
        };
        if let [fmt, arg] = fields
            && matches!(fmt.text(), b"\"{}\"" | b"\"{:?}\"")
            && arg.single_token() == Some(Kind::Ident)
        {
            let start = self.span(*fmt).start + 2;
            let mut hit = Hit::new(
                "clippy::uninlined_format_args",
                self.range.clone(),
                "variables can be used directly in the `format!` string",
            );
            hit.change = Change::Multipart(
                MACHINE,
                vec![
                    (start..start, text(*arg)?.to_owned()),
                    (self.span(*fmt).end..self.span(*arg).end, String::new()),
                ],
            );
            out.push(hit);
        }
        if !write && name != "format" {
            let rule = if name.starts_with('e') {
                "clippy::print_stderr"
            } else {
                "clippy::print_stdout"
            };
            out.push(Hit::new(rule, self.range.clone(), format!("use of `{name}!`")));
        }
        let Some(&fmt) = fields.first() else { return Ok(()) };
        let literal = text(fmt)?;
        let Some(body) = literal.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
            return Ok(());
        };
        let span = self.span(fmt);
        let inside = span.start + 1..span.end - 1;
        if name == "format" && fields.len() == 1 && !body.contains(['{', '}']) {
            out.push(
                Hit::new("clippy::useless_format", self.range.clone(), "useless use of `format!`")
                    .replace(MACHINE, format!("{literal}.to_string()")),
            );
        }
        if name.ends_with("ln") && body.is_empty() && fields.len() == 1 {
            let (rule, start) = if write {
                ("clippy::writeln_empty_string", self.span(args[0]).end)
            } else {
                ("clippy::println_empty_string", span.start)
            };
            out.push(
                Hit::new(rule, self.range.clone(), format!("empty string literal in `{name}!`")).suggest(
                    start..span.end,
                    MACHINE,
                    "",
                ),
            );
        }
        if matches!(name, "write" | "print" | "eprint")
            && let Some(prefix) = body.strip_suffix("\\n")
            && !prefix.contains(['\\', '\n', '\r'])
        {
            let rule = if write {
                "clippy::write_with_newline"
            } else {
                "clippy::print_with_newline"
            };
            let mut hit = Hit::new(
                rule,
                self.range.clone(),
                format!("using `{name}!()` with a format string that ends in a single newline"),
            );
            hit.change = Change::Multipart(
                MACHINE,
                vec![
                    (self.head.clone(), format!("{name}ln")),
                    (inside.end - 2..inside.end, String::new()),
                ],
            );
            out.push(hit);
        }
        if body.as_bytes() == b"{:?}" {
            out.push(Hit::new("clippy::use_debug", inside, "use of `Debug`-based formatting"));
        } else if body == "{}"
            && name != "format"
            && let [_, arg] = fields
            && let Some(value) = text(*arg)?.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
            && !value.contains(['{', '}', '\\'])
        {
            let rule = if write {
                "clippy::write_literal"
            } else {
                "clippy::print_literal"
            };
            let mut hit = Hit::new(rule, self.span(*arg), "literal with an empty format string");
            hit.change = Change::Multipart(
                MACHINE,
                vec![
                    (inside, value.to_owned()),
                    (span.end..self.span(*arg).end, String::new()),
                ],
            );
            out.push(hit);
        }
        Ok(())
    }
}
