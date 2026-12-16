//! Measure the flat spelling of Rust types up to the default line limit.

use rsc_syntax::{Children, Element, Kind, NodeKind, SyntaxNode};

use crate::chains;

/// Measure the bounds of an opaque result before the signature chooses a line for its arrow.
/// Only the first line of a multiline result needs space after the parameters.
#[derive(Clone, Copy)]
pub(super) struct ReturnBounds {
    pub(super) open: Option<usize>,
    pub(super) flat_end: usize,
    pub(super) group: Option<usize>,
    pub(super) hanging: usize,
    pub(super) end: usize,
    pub(super) split_params: bool,
    pub(super) split_bounds: bool,
    pub(super) vertical: bool,
}

/// A comma makes this a tuple. Only a grouped opaque type continues its bounds inside the parentheses.
pub(super) fn grouped_result(result: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    if !result.text().starts_with(b"(") {
        return None;
    }
    let mut inner = result
        .children()
        .filter(|c| !matches!(c, Element::Token(Kind::Whitespace, _)));
    inner.next()?;
    let Element::Node(ty) = inner.next()? else { return None };
    (ty.text().starts_with(b"impl")
        && matches!(ty.children().next(), Some(Element::Token(Kind::Keyword, _)))
        && matches!(inner.next(), Some(Element::Token(Kind::Punct(b')'), _))))
    .then_some(ty)
}

impl ReturnBounds {
    pub(super) fn read(signature: SyntaxNode<'_>, indent: usize, after_params: usize, legacy: bool) -> Option<Self> {
        let result = signature.child_nodes().find(|&n| n.kind() == NodeKind::Type)?;
        let inner = grouped_result(result);
        let grouped = inner.is_some();
        let ty = inner.unwrap_or(result);
        let mut children = ty.children();
        let Element::Token(Kind::Keyword, head) = children.next()? else {
            return None;
        };
        if !ty.text().starts_with(b"impl") {
            return None;
        }
        let mut plus = None;
        let mut list = None;
        let mut capture = false;
        let mut open = None;
        for child in children {
            match child {
                Element::Token(Kind::Punct(b'+'), r) if plus.is_none() => plus = Some(r.start),
                Element::Token(Kind::Keyword, r) => {
                    capture = &ty.text()[r.start - head.start..r.end - head.start] == b"use";
                }
                Element::Node(n) if capture && n.kind() == NodeKind::Generics => list = Some(n),
                Element::Node(n) if plus.is_none() && n.kind() == NodeKind::Path => {
                    open = trait_arguments(n);
                }
                _ => {}
            }
        }
        let bounds = usize::from(flat(ty, head.end)?);
        let Some(list) = list else {
            // Measure the arrow and both parentheses before moving a grouped result to its own line.
            let prefix = 3 + 2 * usize::from(grouped);
            let vertical_group = grouped && !legacy && indent + prefix + bounds > 100;
            let base = if vertical_group { 4 } else { prefix };
            let split_bounds = plus.is_some() && indent + base + bounds > 100;
            let hanging = if legacy { 7 + usize::from(grouped) } else { 0 };
            // A split parameter list leaves its closing parenthesis and a space before the arrow.
            let offset = if legacy && plus.is_some() {
                hanging
            } else if split_bounds && !vertical_group && after_params == indent + 1 {
                base + after_params + 1
            } else {
                base
            };
            let first_width = match plus {
                Some(end) => usize::from(flat_until(ty, head.end, end)?),
                None => bounds,
            };
            let vertical = open.is_some() && indent + offset + first_width > 100;
            let line = if vertical {
                usize::from(flat_until(ty, head.end, open? + 1)?)
            } else if split_bounds {
                first_width
            } else {
                bounds
            };
            // A closing parenthesis on a later line does not contribute to the signature width.
            let close = usize::from(grouped && (split_bounds || vertical));
            return Some(Self {
                open,
                flat_end: if vertical {
                    0
                } else {
                    plus.unwrap_or_else(|| ty.range().end)
                },
                group: vertical_group.then_some(result.range().start),
                hanging,
                end: result.range().end,
                split_params: !vertical_group && after_params + prefix + 5 + line > 100 + close,
                split_bounds,
                vertical,
            });
        };
        let open = list.range().start;
        let width = 3 + usize::from(flat(list, open)?); // use<...>
        // The reference measures the bounds without "impl ". The arrow consumes three columns.
        let split_bounds = indent + 3 + bounds > 100;
        let hanging = legacy && plus.is_some();
        let available = 100usize.saturating_sub(indent + 3 + 4 * usize::from(hanging));
        let first_line = 3 + if !split_bounds {
            5 + bounds
        } else if let Some(at) = plus.filter(|&at| at < open) {
            usize::from(flat_until(ty, head.start, at)?)
        } else if width > available {
            9 // impl use<
        } else {
            5 + width
        };
        let split_params = after_params + first_line > 100;
        let offset = if hanging {
            4
        } else if split_params {
            indent
        } else {
            after_params + 1
        };
        // Exclude the arrow when the capture list moves below the first bound.
        let bound_indent = if legacy { indent + 2 } else { 2 * indent };
        Some(Self {
            open: Some(open),
            flat_end: plus
                .filter(|&at| at < open && bound_indent + first_line - 3 <= 100)
                .unwrap_or(0),
            group: None,
            hanging: if legacy { 7 } else { 0 },
            end: ty.range().end,
            split_params,
            split_bounds,
            vertical: split_bounds && indent + offset + 3 + width > 100,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Group {
    pub(super) close: u8,
    pub(super) width: u8,
    pub(super) inner_prefix: Option<u8>,
    pub(super) pattern_suffix: Option<u8>,
    pub(super) pattern_list: bool,
    pub(super) method_type: Option<u8>,
    pub(super) singleton: bool,
    pub(super) multiline: bool,
    pub(super) trailing_comma: bool,
    pub(super) result: Option<u8>,
}

/// Rustfmt formats each method type separately before it joins them inside the angle brackets.
pub(super) fn method_type(args: SyntaxNode<'_>) -> u8 {
    args.children()
        .filter_map(|child| match child {
            Element::Node(ty) if ty.kind() == NodeKind::Type && ty.text().contains(&b'<') => flat(ty, ty.range().start),
            _ => None,
        })
        .max()
        .unwrap_or(0)
}

impl Group {
    pub(super) fn read(node: SyntaxNode<'_>, start: usize, close: u8, method: bool) -> Self {
        let mut children = node.child_nodes().filter(|&n| n.kind() == NodeKind::Type).peekable();
        let first = children.next();
        let multiple = children.peek().is_some();
        let singleton = close == b')'
            && node.kind() == NodeKind::Type
            && first.is_some()
            && !multiple
            && node
                .children()
                .any(|c| matches!(c, Element::Token(Kind::Punct(b','), _)));
        // Lifetime arguments are tokens. They still prevent a tuple from being the only argument.
        let lone = !multiple
            && !(close == b'>'
                && node
                    .children()
                    .any(|c| matches!(c, Element::Token(Kind::Lifetime | Kind::RawLifetime, _))));
        // A method can break inside the first wide tuple, even when another type follows it.
        let inner_prefix = first
            .into_iter()
            .chain(children)
            .find(|n| {
                n.text().starts_with(b"(")
                    && (lone && (close == b'>' || singleton)
                        || method && flat(*n, n.range().start).is_none_or(|w| w > 62))
            })
            .and_then(|n| flat_until(node, start, n.range().start));
        let width = flat(node, start).unwrap_or(0);
        Self {
            close,
            method_type: method.then(|| method_type(node)),
            pattern_suffix: None,
            pattern_list: false,
            width,
            multiline: multiple && close == b')' && node.kind() == NodeKind::Type && width > 62
                || close == b'>' && inner_prefix.is_none() && !method && width > 60 && breaks_tuple(node),
            inner_prefix,
            singleton,
            trailing_comma: true,
            result: None,
        }
    }

    /// A pattern can contain several groups. Stop at the closer of this tuple, constructor or slice.
    pub(super) fn pattern(
        children: Children<'_>,
        named: bool,
        arm: bool,
        close: u8,
        style: crate::StyleEdition,
    ) -> Self {
        let slice = close == b']';
        let legacy = style == crate::StyleEdition::E2021;
        let mut count = 0;
        let mut comma = false;
        let mut inner_prefix = None;
        let mut rest = false;
        let mut multiline = false;
        let mut vertical = false;
        let mut alternatives = false;
        let mut width = Some(2u8);
        for child in children {
            match child {
                Element::Token(Kind::Punct(b), _) if b == close => break,
                Element::Token(Kind::Punct(b','), _) => comma = true,
                Element::Token(Kind::Whitespace, _) => {}
                Element::Node(n) => {
                    let record = crate::layout::multiline_record_pattern(n);
                    multiline |= record;
                    alternatives |= n.text().contains(&b'|');
                    let child_width = flat(n, n.range().start);
                    width = width
                        .and_then(|w| child_width.map(|v| w.saturating_add(v).saturating_add(2 * u8::from(count > 0))));
                    // A constructor cannot share its first line with a split slice pattern.
                    if !legacy && n.text().starts_with(b"[") {
                        vertical |= record || child_width.is_some_and(|w| w > 62) && n.child_nodes().nth(1).is_some();
                    }
                    // A binding cannot put the record header beside the constructor.
                    vertical |=
                        named && record && n.children().any(|c| matches!(c, Element::Token(Kind::Punct(b'@'), _)));
                    if count == 0 && !slice {
                        inner_prefix = if n.text().starts_with(b"(") {
                            Some(3)
                        } else if named && n.children().any(|c| matches!(c, Element::Token(Kind::Punct(b'|'), _))) {
                            // Only alternatives at this level can separate the constructor from its argument.
                            None
                        } else if named && n.text().ends_with(b"}") {
                            // A record pattern can move its fields below the constructor.
                            n.children().find_map(|c| match c {
                                Element::Token(Kind::Punct(b'{'), r) => {
                                    flat_until(n, n.range().start, r.start).map(|prefix| prefix.saturating_add(4))
                                }
                                _ => None,
                            })
                        } else if named && n.text().ends_with(b")") {
                            // Count the outer parentheses and the opening one of the nested pattern.
                            n.children().find_map(|c| match c {
                                Element::Token(Kind::Punct(b'('), r) => {
                                    flat_until(n, n.range().start, r.start).map(|prefix| prefix.saturating_add(3))
                                }
                                _ => None,
                            })
                        } else {
                            None
                        };
                    }
                    rest = n.text() == b"..";
                    count += 1;
                }
                Element::Token(Kind::LineComment(_), _) => vertical = true,
                _ => width = None,
            }
        }
        let singleton = !slice && !named && count == 1 && comma && !rest;
        // Style 2021 joins slice elements even when their combined width exceeds the margin.
        let width = if slice && legacy { 0 } else { width.unwrap_or(0) };
        Self {
            close,
            width: width.saturating_add(u8::from(singleton)),
            pattern_suffix: arm.then_some(4),
            method_type: None,
            pattern_list: slice || !named && count > 1 || alternatives,
            multiline: vertical
                || if slice {
                    !legacy && (multiline || count > 1 && width > 62)
                } else {
                    count > 1 && multiline
                },
            inner_prefix: match count {
                1 if !slice && !named && !comma => Some(1),
                1 => inner_prefix,
                _ => None,
            },
            singleton,
            trailing_comma: slice || named || comma,
            result: None,
        }
    }

    /// The result type shares the line budget with the inputs of a function pointer.
    pub(super) fn function(node: SyntaxNode<'_>, start: usize) -> Self {
        let width = flat(node, start).unwrap_or(0);
        let mut multiline = width > 60 && breaks_tuple(node);
        let mut variadic = false;
        let mut attribute = false;
        let mut after_inputs = false;
        let mut result = None;
        for child in node.children() {
            match child {
                Element::Token(Kind::Punct(b','), _) => attribute = false,
                Element::Token(Kind::Punct(b'.'), _) => variadic = true,
                Element::Token(Kind::Punct(b')'), _) => after_inputs = true,
                Element::Node(n) if after_inputs && n.kind() == NodeKind::Type => {
                    result = flat(n, n.range().start).filter(|&w| w <= 60 || !breaks_tuple(n));
                }
                Element::Token(Kind::LineComment(_), _) => multiline = true,
                Element::Node(n) if n.kind() == NodeKind::Attribute => {
                    multiline |= attribute || !n.text().starts_with(b"#[");
                    attribute = true;
                }
                _ => {}
            }
        }
        Self {
            close: b')',
            pattern_suffix: None,
            method_type: None,
            pattern_list: false,
            width,
            inner_prefix: None,
            singleton: false,
            multiline,
            trailing_comma: !variadic,
            result,
        }
    }
}

/// A named parameter can put its attribute on a separate line if the type cannot fit.
pub(super) fn parameter(node: SyntaxNode<'_>) -> Option<(u8, u8)> {
    let mut parts = node.children().filter_map(|c| match c {
        Element::Node(n) if n.kind() == NodeKind::Pattern => flat(n, n.range().start),
        Element::Node(n) if n.kind() == NodeKind::Type => {
            // Generic arguments can wrap below the attribute.
            let r = n.range();
            let end = n
                .text()
                .iter()
                .position(|&b| b == b'<')
                .map_or(r.end, |i| r.start + i + 1);
            flat_until(n, r.start, end)
        }
        _ => None,
    });
    Some((parts.next()?, parts.next()?))
}

/// Function pointer parameters share one parent. Each comma ends the attributes of one parameter.
pub(super) fn single_attribute(node: SyntaxNode<'_>, at: usize) -> bool {
    let mut count = 0;
    for child in node.children() {
        match child {
            Element::Token(Kind::Punct(b','), r) if r.start < at => count = 0,
            Element::Token(Kind::Punct(b','), _) => break,
            Element::Node(n) if n.kind() == NodeKind::Attribute => count += 1,
            _ => {}
        }
    }
    count == 1
}

/// Measure from the first plus sign to the end of this list. The initializer has a separate budget.
pub(super) fn bounds_tail(node: SyntaxNode<'_>, start: usize) -> (usize, usize) {
    let end = node
        .children()
        .find_map(|child| match child {
            Element::Token(Kind::Punct(b'=' | b';'), r) if r.start > start => Some(r.start),
            Element::Node(n) if n.kind() == NodeKind::Where && n.range().start > start => Some(n.range().start),
            _ => None,
        })
        .unwrap_or_else(|| node.range().end);
    let width = flat_until(node, start, end).map_or(101, usize::from);
    (end, width)
}

/// Measure one where predicate with its keyword. An optional trailing comma consumes no space.
pub(super) fn single_where(node: SyntaxNode<'_>, observed: bool) -> Option<u8> {
    let range = node.range();
    let comma = node.children().find_map(|c| match c {
        Element::Token(Kind::Punct(b','), r) => Some(r),
        _ => None,
    });
    let end = if let Some(comma) = comma {
        if !node.text()[comma.end - range.start..].trim_ascii().is_empty() {
            return None;
        }
        comma.start
    } else {
        range.end
    };
    measure(node, range.start, end, (!observed).then_some(node)).filter(|&width| width <= 60 || !breaks_tuple(node))
}

/// A trait alias can put the entire where clause after the equals sign.
pub(super) fn alias_width(item: SyntaxNode<'_>, start: usize, observed: bool) -> Option<u8> {
    let clause = item.child_nodes().find(|&n| !observed && n.kind() == NodeKind::Where);
    measure(item, start, item.range().end - 1, clause)
}

pub(super) fn empty_angles(node: SyntaxNode<'_>) -> bool {
    node.text()
        .strip_prefix(b"<")
        .and_then(|t| t.strip_suffix(b">"))
        .is_some_and(|t| t.trim_ascii().is_empty())
}

pub(super) fn trait_arguments(path: SyntaxNode<'_>) -> Option<usize> {
    path.children().find_map(|child| match child {
        Element::Token(Kind::Punct(b'('), r) => Some(r.start),
        Element::Node(args) if args.kind() == NodeKind::Generics => Some(args.range().start),
        _ => None,
    })
}

pub(super) struct WhereBounds {
    pub(super) first: u8,
    pub(super) width: u8,
    pub(super) break_until: usize,
    pub(super) first_inputs: Option<usize>,
}

/// A trait path follows its binder directly. A binder on the predicate itself precedes a type instead.
pub(super) fn after_empty_binder(mut children: Children<'_>) -> Option<Children<'_>> {
    let significant = |c: &Element<'_>| !matches!(c, Element::Token(Kind::Whitespace, _));
    let Element::Node(args) = children.find(significant)? else {
        return None;
    };
    if args.kind() != NodeKind::Generics || !empty_angles(args) {
        return None;
    }
    matches!(children.clone().find(significant), Some(Element::Node(n)) if n.kind() == NodeKind::Path)
        .then_some(children)
}

/// Measure the first bound and all bounds of one predicate. Stop at its comma.
pub(super) fn where_bounds(
    mut children: Children<'_>,
    source: &[u8],
    observed: bool,
    style: crate::StyleEdition,
) -> Option<WhereBounds> {
    let mut width = 0u8;
    let mut first = None;
    let mut first_lifetime = None;
    let mut multiple_inputs = false;
    let mut inputs = None;
    let mut last_trait = 0;
    while let Some(child) = children.next() {
        let size = match child {
            Element::Token(Kind::Whitespace, _) => continue,
            Element::Token(Kind::Punct(b',' | b'>'), _) => break,
            Element::Token(Kind::Punct(b'+'), _) => {
                first.get_or_insert(width);
                3
            }
            Element::Token(Kind::Punct(b'?'), _) => 1,
            Element::Token(Kind::Lifetime | Kind::RawLifetime, r) if source[r.clone()].is_ascii() => {
                first_lifetime.get_or_insert(r.start);
                u8::try_from(r.len()).unwrap_or(101)
            }
            // Count the space after the binder with the keyword. Its generic parameters have their own width.
            Element::Token(Kind::Keyword, r) if &source[r.clone()] == b"for" => {
                if !observed && let Some(rest) = after_empty_binder(children.clone()) {
                    children = rest;
                    continue;
                }
                4
            }
            Element::Node(n) if matches!(n.kind(), NodeKind::Path | NodeKind::Generics) => {
                last_trait = n.range().start;
                // A trait can split its arguments while its name stays beside the colon.
                if first.is_none()
                    && n.kind() == NodeKind::Path
                    && let Some(open) = trait_arguments(n)
                {
                    // One generic argument stays at the predicate indentation, even if its own arguments split.
                    multiple_inputs = style == crate::StyleEdition::E2024
                        && n.child_nodes().any(|list| {
                            list.kind() == NodeKind::Generics
                                && list.range().start == open
                                && list.children().any(|child| {
                                    matches!(child, Element::Token(Kind::Punct(b','), r)
                                if !source[r.end..list.range().end].trim_ascii_start().starts_with(b">"))
                                })
                        });
                    inputs = Some((open, width.saturating_add(flat_until(n, last_trait, open + 1)?)));
                }
                flat(n, last_trait)?
            }
            _ => return None,
        };
        width = width.saturating_add(size);
    }
    Some(WhereBounds {
        first: inputs.map(|(_, prefix)| prefix).or(first).unwrap_or(width),
        first_inputs: inputs
            .filter(|_| first.is_some() || multiple_inputs)
            .map(|(open, _)| open),
        width,
        // Only group lifetime bounds when every trait comes before them.
        break_until: first_lifetime.filter(|&at| at > last_trait).unwrap_or(source.len()),
    })
}

/// Return the flat width of a parameter or tuple field. A multiline type also splits the enclosing list.
pub(super) fn field(node: SyntaxNode<'_>) -> Option<u8> {
    let mut attributes = node.child_nodes().filter(|&n| n.kind() == NodeKind::Attribute);
    if let Some(attr) = attributes.next()
        && (!attr.text().starts_with(b"#[") || attributes.next().is_some())
    {
        return Some(101);
    }
    // A parameter can contain a record pattern. Its braces do not enclose a const expression.
    let width = if let Some(pattern) = node.children().find_map(|child| match child {
        Element::Node(n) if n.kind() == NodeKind::Pattern && n.text().contains(&b'{') => Some(n),
        _ => None,
    }) {
        let span = pattern.range();
        if pattern
            .tokens()
            .find(|(k, _)| *k == Kind::Punct(b'{'))
            .is_some_and(|(_, r)| crate::layout::wide_fields(pattern, r.end))
        {
            return Some(101);
        }
        flat_until(node, node.range().start, span.start)?
            .saturating_add(flat(pattern, span.start)?)
            .saturating_add(flat(node, span.end)?)
    } else {
        flat(node, node.range().start)?
    };
    if width > 60 && breaks_tuple(node) {
        Some(101)
    } else {
        Some(width)
    }
}

fn fields(node: SyntaxNode<'_>) -> impl Iterator<Item = SyntaxNode<'_>> {
    node.child_nodes().filter(|&n| n.kind() == NodeKind::Field)
}

fn attributed(node: SyntaxNode<'_>) -> bool {
    node.child_nodes().any(|n| n.kind() == NodeKind::Attribute)
}

pub(super) fn variant_width(variant: SyntaxNode<'_>) -> Option<usize> {
    let mut width = 0;
    let mut count = 0;
    let mut comments = 0;
    for child in variant.children() {
        match child {
            Element::Node(f) if f.kind() == NodeKind::Field => {
                if attributed(f) {
                    return None;
                }
                width += usize::from(field(f)?);
                count += 1;
            }
            Element::Token(Kind::LineComment(_), _) => return None,
            Element::Token(Kind::BlockComment(_), r) => {
                let before = &variant.text()[..r.start - variant.range().start];
                let field = before.trim_ascii_end();
                if field.ends_with(b",") && before[field.len()..].contains(&b'\n') {
                    return None;
                }
                width += r.len() + 2;
                comments += 1;
            }
            _ => {}
        }
    }
    // A list of fields reserves two bytes per separator and four more per block comment.
    if count > 1 {
        width += 2 * (count - 1) + 4 * comments;
    }
    Some(width)
}

/// A mix of single-line and multiline variants expands all named field lists.
pub(super) fn compact_variants(item: SyntaxNode<'_>) -> bool {
    let mut first = None;
    fields(item).all(|v| {
        let multiline = attributed(v)
            || variant_width(v).is_none_or(|width| {
                if v.children().any(|c| matches!(c, Element::Token(Kind::Punct(b'{'), _))) {
                    width > 35
                } else {
                    width > 60 && (fields(v).nth(1).is_some() || flat(v, v.range().start).is_none_or(|w| w > 95))
                }
            });
        *first.get_or_insert(multiline) == multiline
    })
}

/// A plain path has no internal break. Count a leading borrow with its type.
pub(super) fn path_overflows(ty: SyntaxNode<'_>, used: usize) -> bool {
    ty.range().len() + used > 100
        && ty.tokens().all(|(k, _)| {
            matches!(
                k,
                Kind::Ident | Kind::RawIdent | Kind::Keyword | Kind::Punct(b':' | b'&')
            )
        })
        && flat(ty, ty.range().start).is_some_and(|width| usize::from(width) + used > 100)
}

/// Each nested list adds one indent and reserves a comma. The margin limits recursion to 25 levels.
pub(super) fn type_overflows(ty: SyntaxNode<'_>, indent: usize, reserve: usize) -> bool {
    path_overflows(ty, indent + reserve)
        || indent < 100
            && ty.range().len() + indent > 95
            && ty
                .descendants_pruned(|kind| kind == NodeKind::Generics)
                .flat_map(SyntaxNode::child_nodes)
                .filter(|n| n.kind() == NodeKind::Generics && n.range().len() + indent > 95)
                .any(|list| {
                    list.child_nodes()
                        .any(|arg| arg.kind() == NodeKind::Type && type_overflows(arg, indent + 4, 1))
                })
}

/// Rustfmt retains a declaration if a default type cannot start beside its parameter bounds.
pub(super) fn default_overflows(item: SyntaxNode<'_>, indent: usize) -> bool {
    let Some(params) = item.child_nodes().find(|&n| n.kind() == NodeKind::Generics) else {
        return false;
    };
    if !params.text().contains(&b'=') {
        return false;
    }
    let mut start = params.range().start + 1;
    let mut default = false;
    for child in params.children() {
        match child {
            Element::Token(Kind::Punct(b','), comma) => {
                start = comma.end;
                default = false;
            }
            Element::Token(Kind::Punct(b'='), _) => default = true,
            Element::Node(ty) if default && ty.kind() == NodeKind::Type => {
                // Reserve one column for the opening angle bracket or the parameter comma.
                let end = ty
                    .descendants()
                    .find(|n| n.kind() == NodeKind::Generics)
                    .map_or_else(|| ty.range().end, |args| args.range().start);
                if flat_until(params, start, end).is_some_and(|width| indent + usize::from(width) + 1 > 100) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

pub(super) fn breaks_tuple(node: SyntaxNode<'_>) -> bool {
    tuple_break(node).is_some()
}

/// Returns the byte after the first tuple opening that requires a new line.
pub(super) fn tuple_break(node: SyntaxNode<'_>) -> Option<usize> {
    node.descendants()
        .find(|n| {
            n.kind() == NodeKind::Type
                && n.text().starts_with(b"(")
                && n.range().len() >= 20
                && Group::read(*n, n.range().start, b')', false).multiline
        })
        .map(|n| n.range().start + 1)
}

/// Measure the expression between the braces of a const argument or default.
pub(super) fn const_tail(block: SyntaxNode<'_>) -> Option<u8> {
    let width = chains::operand_width(chains::block_tail(block)?)?;
    u8::try_from(width.min(101)).ok()
}

/// Keep the beginning of a constant's type beside its name when the type can break inside its delimiters.
pub(super) fn inner_break(ty: SyntaxNode<'_>, room: usize) -> Option<usize> {
    let at = ty.children().find_map(|child| match child {
        Element::Token(Kind::Punct(b';'), r) => Some(r.start),
        Element::Node(path) if path.kind() == NodeKind::Path => path.children().find_map(|child| match child {
            Element::Node(args) if args.kind() == NodeKind::Generics => Some(args.range().start),
            _ => None,
        }),
        _ => None,
    })?;
    let prefix = flat_until(ty, ty.range().start, at)?;
    (usize::from(prefix) < room).then_some(at)
}

/// A restricted visibility ends in a closing parenthesis before a tuple field type.
pub(super) fn separate_prefix(previous: &[u8]) -> bool {
    previous.starts_with(b"'") || matches!(previous, b"mut" | b"const" | b"impl" | b"dyn" | b"for" | b"pub" | b")")
}

/// A width above 100 has the same layout decision as 101. Each step consumes a physical token.
pub(super) fn flat(node: SyntaxNode<'_>, start: usize) -> Option<u8> {
    flat_until(node, start, node.range().end)
}

pub(super) fn flat_until(node: SyntaxNode<'_>, start: usize, end: usize) -> Option<u8> {
    measure(node, start, end, None)
}

fn measure(node: SyntaxNode<'_>, start: usize, end: usize, clause: Option<SyntaxNode<'_>>) -> Option<u8> {
    let mut tokens = node
        .tokens()
        .take_while(|(_, r)| r.start < end)
        .filter(|(k, r)| r.start >= start && *k != Kind::Whitespace)
        .peekable();
    let bytes = node.text();
    let base = node.range().start;
    let mut width: usize = 0;
    let mut previous: &[u8] = b"";
    let mut word = false;
    let mut blocks = node.descendants().filter(|n| n.kind() == NodeKind::Block);
    while let Some((kind, r)) = tokens.next() {
        let text = &bytes[r.start - base..r.end - base];
        // Count the same binder spelling as the predicate renderer. A nested function type has its own binder.
        if text == b"for"
            && let Some(predicate) = clause
        {
            let mut children = predicate.children();
            if children.any(|c| matches!(c, Element::Token(Kind::Keyword, span) if span == r))
                && after_empty_binder(children).is_some()
            {
                tokens.nth(1);
                continue;
            }
        }
        let next_word = chains::is_word(kind);
        if next_word {
            width += chains::token_width(text)?
                + usize::from(text == b"as" || word || matches!(previous, b">" | b")" | b"]"));
        } else if kind == Kind::Punct(b'{') && node.kind() == NodeKind::Pattern {
            width += if tokens.peek().is_some_and(|(k, _)| *k == Kind::Punct(b'}')) {
                2
            } else {
                3
            };
        } else if kind == Kind::Punct(b'{') {
            let block = blocks.find(|n| n.range().start >= r.start)?;
            if block.range().start != r.start || block.range().end > end {
                return None;
            }
            width += 4 + usize::from(const_tail(block).unwrap_or(101));
            while tokens.next_if(|(_, r)| r.start < block.range().end).is_some() {}
        } else if text == b":"
            && tokens
                .next_if(|(k, s)| *k == Kind::Punct(b':') && r.end == s.start)
                .is_some()
        {
            width += 2 + usize::from(matches!(previous, b"impl" | b"dyn" | b"mut" | b"const" | b"as"));
        } else if text == b"-"
            && tokens
                .next_if(|(k, s)| *k == Kind::Punct(b'>') && r.end == s.start)
                .is_some()
        {
            width += 4;
        } else {
            width += match kind {
                Kind::Punct(b'}') if node.kind() == NodeKind::Pattern => 1 + usize::from(previous != b"{"),
                Kind::Punct(b'|' | b'@') if node.kind() == NodeKind::Pattern => 3,
                Kind::LineComment(_) if matches!(node.kind(), NodeKind::Generics | NodeKind::Path)
                    || node.kind() == NodeKind::Type && bytes.starts_with(b"(") => return Some(101),
                Kind::BlockComment(_) if previous == b"("
                    && let Some((Kind::BlockComment(_), next)) = tokens.peek()
                    && bytes[r.end - base..next.start - base].contains(&b'\n') => return Some(101),
                Kind::BlockComment(_) if previous == b"(" && tokens.peek().is_some_and(|(k, _)| *k == Kind::Punct(b')')) => {
                    if node.kind() == NodeKind::Type && text.contains(&b'\n') {
                        return None;
                    }
                    chains::token_width(text).unwrap_or(101)
                }
                Kind::BlockComment(_) if node.kind() == NodeKind::Generics => chains::token_width(text).unwrap_or(101) + 1,
                Kind::BlockComment(_) if node.kind() == NodeKind::Type && bytes.starts_with(b"(") && previous == b"," =>
                    chains::token_width(text)? + 1,
                Kind::BlockComment(_) if bytes[start - base] == b'+' => {
                    // Standalone comments force a break. Ignore newlines between ordinary bounds.
                    let before = &bytes[..r.start - base];
                    let after = &bytes[r.end - base..];
                    if before[before.trim_ascii_end().len()..].contains(&b'\n')
                        || after[..after.len() - after.trim_ascii_start().len()].contains(&b'\n')
                    {
                        return None;
                    }
                    chains::token_width(text)? + 1
                }
                Kind::Punct(b'?') if matches!(node.kind(), NodeKind::Where | NodeKind::Type | NodeKind::Item) => 1,
                Kind::Punct(b'=') if node.kind() == NodeKind::Pattern && previous == b"." => 1,
                Kind::Punct(b'=' | b'+') => 3,
                Kind::Punct(b',')
                    if let Some((Kind::Punct(close @ (b'>' | b')' | b']' | b'}')), end)) = tokens.peek() =>
                {
                    usize::from(
                        *close == b')'
                            && node.descendants().take_while(|n| n.range().start <= r.start).any(|n| {
                                n.range().end == end.end
                                    && matches!(n.kind(), NodeKind::Type | NodeKind::Pattern)
                                    && n.text().starts_with(b"(")
                                    && n.child_nodes().take(2).count() == 1
                            }),
                    )
                }
                Kind::Punct(b',' | b';' | b':') => 2,
                Kind::Punct(b'(') if previous == b"pub" && node.children().any(|c|
                    matches!(c, Element::Node(n) if n.kind() == NodeKind::Visibility && n.range().contains(&r.start))) => 1,
                Kind::Punct(b'[' | b'(' | b'&' | b'*') => 1 + usize::from(matches!(previous, b">" | b"]") || separate_prefix(previous)),
                Kind::Punct(b'<') => 1 + usize::from(separate_prefix(previous) && !matches!(previous, b"impl" | b"for")),
                Kind::Punct(b'#' | b'.') => 1,
                Kind::Punct(b'>' | b']' | b')' | b'!') => 1,
                _ => return None,
            };
        }
        if width > 100 {
            return Some(101);
        }
        previous = text;
        word = next_word;
    }
    u8::try_from(width).ok()
}
