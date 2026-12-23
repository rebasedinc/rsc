//! Compare resolved calls from a standard library chain. Written method names alone are insufficient.
//! The caller verifies all selections, simple closure bindings, receiver adjustments and argument types.

use rsc_analysis::method_name;
use rsc_syntax::{Kind, NodeKind as N, SyntaxNode};
use std::ops::Range;

use super::{Change, MACHINE, PLACEHOLDERS, REVIEW, SourceMatch, UNSPECIFIED, text};
use crate::clippy::{binary, iteration::member};

pub mod chains;

type Hit = SourceMatch<'static>;

/// Verified origin of the chain or first argument of a free function.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    /// A nonstandard item, including any shadowed name in the chain.
    Local,
    /// A standard free function with no additional argument properties.
    Standard,
    /// The argument type contains a destructor.
    Drop,
    /// The argument is a shared reference to a reference.
    DoubleRef,
    /// A primitive integer.
    Integer,
    /// A filesystem entry type.
    FileType,
    /// An option with a clonable, non-diverging payload.
    Option,
    /// A result whose payloads implement Debug.
    Result,
    /// A borrowed string.
    Str,
    /// An owned string.
    String,
    /// A character.
    Char,
    /// A vector of strings produced by a standard iterator.
    Strings,
    /// A standard iterator or an iterable collection of copyable elements.
    Sequence,
}

/// Compare a call, or equality involving the first or last character.
/// Use direct paths outside tests, constant contexts and entry points. Resolve competing rules at this call site.
/// The third argument selects rules whose policy can affect another rule's alternatives.
///
/// # Errors
/// Return the malformed range for missing arguments, invalid source bytes or incomplete syntax.
pub fn check(
    node: SyntaxNode<'_>,
    origin: Origin,
    enabled: impl Fn(&'static str) -> bool,
) -> Result<Vec<Hit>, Range<usize>> {
    let mut out = Vec::new();
    if origin == Origin::Local {
        return Ok(out);
    }
    if node.kind() == N::Binary && origin == Origin::Str {
        out.extend(chars(node)?);
    } else if node.kind() == N::Postfix && node.text().ends_with(b")") {
        if let Some(method) = Method::read(node)? {
            match origin {
                Origin::Integer => out.extend(method.endian(&enabled)),
                Origin::FileType if method.name == "is_file" => out.push(method.hit(
                    "clippy::filetype_is_file",
                    "`FileType::is_file()` only covers regular files",
                )),
                Origin::Option | Origin::Result => method.options(origin, &mut out)?,
                Origin::Str | Origin::String | Origin::Char => method.strings(origin, &mut out)?,
                Origin::Sequence | Origin::Strings => out.extend(method.sequence(origin)?),
                _ => {}
            }
        } else {
            out.extend(function(node, origin)?);
        }
    }
    out.retain(|hit| enabled(hit.rule));
    super::preserve_comments(node, &mut out);
    Ok(out)
}

fn function(node: SyntaxNode<'_>, origin: Origin) -> Result<Option<Hit>, Range<usize>> {
    let mut args = node.child_nodes();
    let Some(path) = args.next() else {
        return Err(node.range());
    };
    let name = text(path)?;
    let hit = |rule, message: &'static str| Hit::new(rule, node.range(), message);
    Ok(Some(match name {
        "fs::create_dir" | "std::fs::create_dir" => hit(
            "clippy::create_dir",
            "calling `std::fs::create_dir` where there may be a better way",
        )
        .suggest(path.range().end..path.range().end, REVIEW, "_all"),
        "process::exit" | "std::process::exit" => hit("clippy::exit", "usage of `process::exit`"),
        "mem::forget" | "std::mem::forget" if origin == Origin::Drop => hit(
            "clippy::mem_forget",
            "usage of `mem::forget` on type with `Drop` fields",
        ),
        "mem::size_of_val" | "std::mem::size_of_val" if origin == Origin::DoubleRef => hit(
            "clippy::size_of_ref",
            "argument to `size_of_val()` is a reference to a reference",
        ),
        _ => {
            let (Some(ty), Some(value), Some(radix)) =
                (name.strip_suffix("::from_str_radix"), args.next(), args.next())
            else {
                return Ok(None);
            };
            if radix.text() != b"10" {
                return Ok(None);
            }
            hit(
                "clippy::from_str_radix_10",
                "this call to `from_str_radix` can be replaced with a call to `str::parse`",
            )
            .replace(REVIEW, format!("{}.parse::<{ty}>()", text(value)?))
        }
    }))
}

fn argument(node: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    node.child_nodes().nth(1)
}

fn chars(node: SyntaxNode<'_>) -> Result<Option<Hit>, Range<usize>> {
    let Some([left, op, right]) = binary(node) else {
        return Ok(None);
    };
    let Some(iter) = left.method_receiver() else {
        return Ok(None);
    };
    if op.text() != b"==" || method_name(iter) != Some("chars") || !right.text().starts_with(b"Some(") {
        return Ok(None);
    }
    let Some(value) = argument(right) else { return Ok(None) };
    let (rule, method) = match method_name(left) {
        Some("next") => ("clippy::chars_next_cmp", "starts_with"),
        Some("last") => ("clippy::chars_last_cmp", "ends_with"),
        _ => return Ok(None),
    };
    let source = text(base(iter)?)?;
    Ok(Some(
        Hit::new(rule, node.range(), format!("you should use the `{method}` method"))
            .replace(MACHINE, format!("{source}.{method}({})", text(value)?)),
    ))
}

fn base(call: SyntaxNode<'_>) -> Result<SyntaxNode<'_>, Range<usize>> {
    call.method_receiver().ok_or_else(|| call.range())
}

// Restrict substitutions to a closure with one bare parameter. The caller resolves its use in the body.
fn closure(arg: SyntaxNode<'_>) -> Option<(&str, &str)> {
    let mut parts = arg.child_nodes();
    let (param, body) = (parts.next()?, parts.next()?);
    if arg.kind() != N::Expression || param.single_token() != Some(Kind::Ident) || parts.next().is_some() {
        return None;
    }
    Some((text(param).ok()?, text(body).ok()?))
}

// Restrict rewrites to a parsed comparison with a literal. A helper call on the right can have effects.
fn comparison<'a>(closure_node: SyntaxNode<'a>, derefs: &str, operator: &[u8]) -> Option<(&'a str, &'a str)> {
    let (name, _) = closure(closure_node)?;
    let [left, op, right] = binary(closure_node.child_nodes().nth(1)?)?;
    if op.text() != operator || right.kind() != N::Literal || text(left).ok()?.strip_prefix(derefs)? != name {
        return None;
    }
    let literal = text(right).ok()?;
    literal.parse::<u128>().ok()?;
    Some((name, literal))
}

struct Method<'a> {
    node: SyntaxNode<'a>,
    name: &'a str,
    receiver: SyntaxNode<'a>,
    member: Range<usize>,
}

impl<'a> Method<'a> {
    fn read(node: SyntaxNode<'a>) -> Result<Option<Self>, Range<usize>> {
        let (Some(name), Some(receiver)) = (method_name(node), node.method_receiver()) else {
            return Ok(None);
        };
        Ok(Some(Self {
            node,
            name,
            receiver,
            member: member(node).ok_or_else(|| node.range())?,
        }))
    }

    fn hit(&self, rule: &'static str, message: &'static str) -> Hit {
        Hit::new(rule, self.node.range(), message)
    }

    fn tail(&self) -> Range<usize> {
        self.member.start..self.node.range().end
    }

    fn endian(&self, enabled: &impl Fn(&'static str) -> bool) -> Option<Hit> {
        let forms = [
            ("to_ne_bytes", "clippy::host_endian_bytes"),
            ("to_le_bytes", "clippy::little_endian_bytes"),
            ("to_be_bytes", "clippy::big_endian_bytes"),
        ];
        let (_, rule) = forms.into_iter().find(|(name, _)| *name == self.name)?;
        let mut hit = Hit::new(rule, self.member.clone(), format!("use of `{}`", self.name));
        hit.change = Change::Alternatives(
            forms
                .into_iter()
                .filter(|(_, other)| rule != *other && !enabled(other))
                .map(|(name, _)| (self.member.clone(), name.into()))
                .collect(),
        );
        Some(hit)
    }

    fn options(&self, origin: Origin, out: &mut Vec<Hit>) -> Result<(), Range<usize>> {
        let name = self.name;
        let input = text(self.receiver)?;
        let inner = method_name(self.receiver);
        let mut args = self.node.child_nodes().skip(1);
        let first = args.next();
        let op = self.tail();
        if origin == Origin::Result && name == "expect" && matches!(inner, Some("ok" | "err")) {
            let start = base(self.receiver)?.range().end;
            if inner == Some("ok") {
                out.push(
                    self.hit("clippy::ok_expect", "called `ok().expect()` on a `Result` value")
                        .suggest(start..self.receiver.range().end, MACHINE, ""),
                );
            } else {
                out.push(
                    Hit::new(
                        "clippy::err_expect",
                        member(self.receiver).ok_or_else(|| self.receiver.range())?.start..self.member.end,
                        "called `.err().expect()` on a `Result` value",
                    )
                    .replace(MACHINE, "expect_err"),
                );
            }
        }
        if name == "unwrap"
            && inner == Some("or")
            && let Some(some) = argument(self.receiver)
            && some.text().starts_with(b"Some(")
            && let Some(value) = argument(some)
        {
            out.push(
                Hit::new(
                    "clippy::or_then_unwrap",
                    member(self.receiver).ok_or_else(|| self.receiver.range())?.start..op.end,
                    "found `.or(Some(…)).unwrap()`",
                )
                .replace(MACHINE, format!("unwrap_or({})", text(value)?)),
            );
        }
        if matches!(name, "unwrap" | "unwrap_err" | "expect" | "expect_err") {
            let rule = if name.starts_with("unwrap") {
                "clippy::unwrap_used"
            } else {
                "clippy::expect_used"
            };
            let ty = if origin == Origin::Option || matches!(inner, Some("ok" | "err")) {
                "an `Option`"
            } else {
                "a `Result`"
            };
            out.push(Hit::new(
                rule,
                self.node.range(),
                format!("used `{name}()` on {ty} value"),
            ));
        }
        if name == "cloned" && inner == Some("as_ref") && origin == Origin::Option {
            out.push(
                Hit::new(
                    "clippy::option_as_ref_cloned",
                    member(self.receiver).ok_or_else(|| self.receiver.range())?.start..self.member.end,
                    "cloning an `Option<_>` using `.as_ref().cloned()`",
                )
                .replace(MACHINE, "clone"),
            );
        }
        if name == "map" && first.and_then(closure).is_some_and(|(id, body)| id == body) {
            out.push(
                Hit::new(
                    "clippy::map_identity",
                    self.receiver.range().end..op.end,
                    "unnecessary map of the identity function",
                )
                .replace(UNSPECIFIED, ""),
            );
        }
        if name == "map_or"
            && let (Some(default), Some(map)) = (first, args.next())
        {
            let default = text(default)?;
            if origin == Origin::Result && default == "None" && map.text() == b"Some" {
                out.push(
                    self.hit(
                        "clippy::result_map_or_into_option",
                        "called `map_or(None, Some)` on a `Result` value",
                    )
                    .replace(MACHINE, format!("{input}.ok()")),
                );
            } else if origin == Origin::Option
                && let Some((id, body)) = closure(map)
            {
                if body == id {
                    out.push(
                        self.hit(
                            "clippy::map_or_identity",
                            "expression can be simplified using `Option::unwrap_or()`",
                        )
                        .suggest(op, MACHINE, format!("unwrap_or({default})")),
                    );
                } else if default == "None" && body == format!("Some({id})") {
                    out.push(
                        self.hit(
                            "clippy::option_map_or_none",
                            "called `map_or(None, ..)` on an `Option` value",
                        )
                        .replace(MACHINE, format!("{input}.map(|{id}| {id})")),
                    );
                }
            }
        }
        Ok(())
    }

    fn strings(&self, origin: Origin, out: &mut Vec<Hit>) -> Result<(), Range<usize>> {
        let receiver = self.receiver;
        let input = text(receiver)?;
        let inner = method_name(receiver);
        let op = self.tail();
        let arg = argument(self.node);
        let value = arg.map(text).transpose()?;
        const LAST: &str =
            "called `Iterator::last` on a `DoubleEndedIterator`; this will needlessly iterate the entire iterator";
        let hit = match (origin, self.name, inner, value) {
            (Origin::Str, "to_string", _, _) => self
                .hit("clippy::str_to_string", "`to_string()` called on a `&str`")
                .replace(MACHINE, format!("{input}.to_owned()")),
            (Origin::Str, "repeat", _, Some("1")) => self
                .hit("clippy::repeat_once", "calling `repeat(1)` on str")
                .replace(MACHINE, format!("{input}.to_string()")),
            (Origin::Str, "split_whitespace", Some("trim"), _) => Hit::new(
                "clippy::trim_split_whitespace",
                member(receiver).ok_or_else(|| receiver.range())?.start..op.start,
                "found call to `str::trim` before `str::split_whitespace`",
            )
            .replace(MACHINE, ""),
            (Origin::Str, "split", Some("trim"), Some("'\\n'")) => self
                .hit(
                    "clippy::str_split_at_newline",
                    "using `str.trim().split()` with hard-coded newlines",
                )
                .suggest(
                    member(receiver).ok_or_else(|| receiver.range())?.start..op.end,
                    REVIEW,
                    "lines()",
                ),
            (Origin::Str, "last", Some("split"), _)
                if argument(receiver).is_some_and(|arg| arg.text().starts_with(b"'")) =>
            {
                self.hit("clippy::double_ended_iterator_last", LAST)
                    .suggest(op, MACHINE, "next_back()")
            }
            (Origin::Char, "is_digit", _, Some("10")) => self
                .hit(
                    "clippy::is_digit_ascii_radix",
                    "use of `char::is_digit` with literal radix of 10",
                )
                .replace(MACHINE, format!("{input}.is_ascii_digit()")),
            (Origin::Char, "is_some", Some("to_digit"), _) => {
                let radix = text(argument(receiver).ok_or_else(|| receiver.range())?)?;
                self.hit("clippy::to_digit_is_some", "use of `.to_digit(..).is_some()`")
                    .replace(MACHINE, format!("{}.is_digit({radix})", text(base(receiver)?)?))
            }
            (Origin::Str, "as_bytes", _, _)
                if receiver.kind() == N::Literal
                    && input.is_ascii()
                    && input.starts_with('"')
                    && !input.contains('\\') =>
            {
                self.hit(
                    "clippy::string_lit_as_bytes",
                    "calling `as_bytes()` on a string literal",
                )
                .replace(MACHINE, format!("b{input}"))
            }
            (Origin::String, "extend", _, _) if arg.and_then(method_name) == Some("chars") => {
                let source = text(base(arg.ok_or_else(|| self.node.range())?)?)?;
                self.hit("clippy::string_extend_chars", "calling `.extend(_.chars())`")
                    .replace(MACHINE, format!("{input}.push_str({source})"))
            }
            (Origin::String, "push_str", _, Some(pattern))
            | (Origin::Str, "replace" | "starts_with" | "ends_with", _, Some(pattern)) => {
                let Some(body) = pattern.strip_prefix('"').and_then(|s| s.strip_suffix('"')) else {
                    return Ok(());
                };
                if self.name == "replace"
                    && self
                        .node
                        .child_nodes()
                        .nth(2)
                        .is_some_and(|v| v.text() == pattern.as_bytes())
                {
                    out.push(self.hit("clippy::no_effect_replace", "replacing text with itself"));
                }
                if body.chars().count() != 1 || body.contains(['\\', '\'', '\n', '\r']) {
                    return Ok(());
                }
                if self.name == "push_str" {
                    self.hit(
                        "clippy::single_char_add_str",
                        "calling `push_str()` using a single-character string literal",
                    )
                    .replace(MACHINE, format!("{input}.push('{body}')"))
                } else {
                    Hit::new(
                        "clippy::single_char_pattern",
                        arg.ok_or_else(|| self.node.range())?.range(),
                        "single-character string constant used as pattern",
                    )
                    .replace(MACHINE, format!("'{body}'"))
                }
            }
            _ => return Ok(()),
        };
        out.push(hit);
        Ok(())
    }

    fn sequence(&self, origin: Origin) -> Result<Option<Hit>, Range<usize>> {
        let receiver = self.receiver;
        let inner = method_name(receiver);
        let op = self.tail();
        let arg = argument(self.node);
        let chained = || {
            member(receiver)
                .map(|m| m.start..op.end)
                .ok_or_else(|| receiver.range())
        };
        let hit = match (self.name, inner) {
            ("collect", Some("cloned"))
                if method_name(base(receiver)?) == Some("iter")
                    && text(self.node)?.ends_with("collect::<Vec<_>>()") =>
            {
                let start = base(base(receiver)?)?.range().end;
                Hit::new(
                    "clippy::iter_cloned_collect",
                    start..op.end,
                    "called `.iter().cloned().collect()` on a slice to create a `Vec`",
                )
                .replace(MACHINE, ".to_vec()")
            }
            ("join", Some("collect"))
                if origin == Origin::Strings
                    && arg.is_some_and(|n| n.text() == b"\"\"")
                    && text(receiver)?.ends_with("collect::<Vec<_>>()") =>
            {
                Hit::new(
                    "clippy::unnecessary_join",
                    chained()?,
                    "called `.collect::<Vec<String>>().join(\"\")` on an iterator",
                )
                .replace(MACHINE, "collect::<String>()")
            }
            ("next", Some("filter_map")) => {
                let predicate = text(argument(receiver).ok_or_else(|| receiver.range())?)?;
                self.hit(
                    "clippy::filter_map_next",
                    "called `filter_map(..).next()` on an `Iterator`",
                )
                .replace(MACHINE, format!("{}.find_map({predicate})", text(base(receiver)?)?))
            }
            ("next", Some("skip_while")) => self.hit(
                "clippy::skip_while_next",
                "called `skip_while(<p>).next()` on an `Iterator`",
            ),
            ("next", Some("rev")) => Hit::new(
                "clippy::manual_next_back",
                base(receiver)?.range().end..op.end,
                "manual backwards iteration",
            )
            .replace(MACHINE, ".next_back()"),
            ("filter_map" | "flat_map", _) if arg.and_then(closure).is_some_and(|(name, body)| name == body) => {
                let rule = if self.name == "filter_map" {
                    "clippy::filter_map_identity"
                } else {
                    "clippy::flat_map_identity"
                };
                Hit::new(rule, op, format!("use of `{}` with an identity function", self.name))
                    .replace(MACHINE, "flatten()")
            }
            ("filter", Some("into_iter")) => match arg.map(|n| n.text()) {
                Some(b"Option::is_some") => Hit::new(
                    "clippy::iter_filter_is_some",
                    op,
                    "`filter` for `is_some` on iterator over `Option`",
                )
                .replace(PLACEHOLDERS, "flatten()"),
                Some(b"Result::is_ok") => Hit::new(
                    "clippy::iter_filter_is_ok",
                    op,
                    "`filter` for `is_ok` on iterator over `Result`s",
                )
                .replace(PLACEHOLDERS, "flatten()"),
                _ => return Ok(None),
            },
            ("map", Some("iter"))
                if arg
                    .and_then(closure)
                    .is_some_and(|(name, body)| body.strip_prefix('*') == Some(name)) =>
            {
                self.hit(
                    "clippy::map_clone",
                    "you are using an explicit closure for copying elements",
                )
                .replace(MACHINE, format!("{}.copied()", text(receiver)?))
            }
            ("is_some", Some("find")) => {
                let Some((param, value)) = argument(receiver).and_then(|c| comparison(c, "**", b"!=")) else {
                    return Ok(None);
                };
                Hit::new(
                    "clippy::search_is_some",
                    chained()?,
                    "called `is_some()` after searching an `Iterator` with `find`",
                )
                .replace(MACHINE, format!("any(|{param}| *{param} != {value})"))
            }
            ("any", Some("iter")) => {
                let Some((_, value)) = arg.and_then(|c| comparison(c, "*", b"==")) else {
                    return Ok(None);
                };
                self.hit(
                    "clippy::manual_contains",
                    "using `contains()` instead of `iter().any()` is more efficient",
                )
                .replace(MACHINE, format!("{}.contains(&{value})", text(base(receiver)?)?))
            }
            _ => return Ok(None),
        };
        Ok(Some(hit))
    }
}
