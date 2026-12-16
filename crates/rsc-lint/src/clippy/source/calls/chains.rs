//! Private comparisons for resolved standard chains. Inspect each expression once, outer call first.
//! The caller proves the identity of every selection, constructor, inferred type and captured binding.
//! Use only direct, active source with standard adjustments and the pinned library unless specified.

mod adapters;
mod containers;
mod resources;
mod textual;
mod values;
mod variants;

pub use adapters::Sequence;
pub use containers::Collection;
pub use resources::Resource;
pub use textual::Text;
pub use values::Value;
pub use variants::Variant;

use super::{
    Change, Hit, Kind, MACHINE, Method, N, PLACEHOLDERS, REVIEW, Range, SyntaxNode, UNSPECIFIED, argument, base,
    binary, closure, comparison, member, method_name, text,
};

/// The caller proves these properties of the chain's initial value and its use.
/// Leave unresolved expressions and user implementations out of the comparison.
#[derive(Clone, Copy, Debug)]
pub enum Input<'a> {
    /// Missing proof or a shadowed item.
    Unknown,
    /// An option, result or boolean operation.
    Variant(Variant),
    /// An iteration with known item and closure result types.
    Sequence(Sequence),
    /// A collection operation with known adjustments and element type.
    Collection(Collection),
    /// A string conversion or search.
    Text(Text),
    /// A standard library resource with known usage.
    Resource(Resource<'a>),
    /// A value, conversion, pointer or inherent method.
    Value(Value),
}

/// The use of this expression. Do not propagate the enclosing expression's position to its operands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Position {
    /// An ordinary value, including a wildcard binding.
    Used,
    /// A statement with a discarded result.
    Discarded,
    /// The final expression in a function returning the same option type.
    Tail,
    /// An initializer evaluated in a constant context.
    Constant,
}

/// Check the selected rules for one expression, method definition or comparison.
/// Verify simple substitutions, capture modes, effects, lifetime and availability before supplying inputs.
/// The output compares diagnostics and proposals only. It cannot authorize a source change.
///
/// # Errors
/// Return the range of malformed syntax or inconsistent input spans.
pub fn check(
    node: SyntaxNode<'_>,
    input: Input<'_>,
    position: Position,
    enabled: impl Fn(&'static str) -> bool,
) -> Result<Option<Hit>, Range<usize>> {
    if matches!(input, Input::Unknown) {
        return Ok(None);
    }
    let method = Method::read(node)?;
    let mut hit = match (input, method.as_ref()) {
        (Input::Variant(kind), m) => variants::check(node, m, kind, position)?,
        (Input::Sequence(kind), Some(m)) => adapters::check(m, kind)?,
        (Input::Collection(kind), Some(m)) => containers::check(m, kind, position)?,
        (Input::Text(kind), m) => textual::check(node, m, kind)?,
        (Input::Resource(kind), m) => resources::check(node, m, kind, position)?,
        (Input::Value(kind), m) => values::check(node, m, kind, position)?,
        _ => None,
    }
    .filter(|h| enabled(h.rule));
    super::super::preserve_comments(node, hit.as_mut_slice());
    Ok(hit)
}

type ResultHit = Result<Option<Hit>, Range<usize>>;

fn at(rule: &'static str, message: &'static str, range: Range<usize>) -> Hit {
    Hit::new(rule, range, message)
}

fn parts(mut hit: Hit, mode: &'static str, edits: Vec<(Range<usize>, String)>) -> Hit {
    hit.change = Change::Multipart(mode, edits);
    hit
}

fn related(mut hit: Hit, node: SyntaxNode<'_>, note: &'static str) -> Hit {
    hit.related = Some((node.range(), note));
    hit
}

impl<'a> Method<'a> {
    fn arg(&self) -> Result<SyntaxNode<'a>, Range<usize>> {
        argument(self.node).ok_or_else(|| self.node.range())
    }

    fn suffix(&self) -> Range<usize> {
        self.receiver.range().end..self.node.range().end
    }

    fn chain(&self) -> Result<Range<usize>, Range<usize>> {
        Ok(member(self.receiver).ok_or_else(|| self.receiver.range())?.start..self.node.range().end)
    }
}

fn pair(node: SyntaxNode<'_>) -> Option<[SyntaxNode<'_>; 2]> {
    let mut args = node.child_nodes().skip(1);
    let result = [args.next()?, args.next()?];
    args.next().is_none().then_some(result)
}

fn function(node: SyntaxNode<'_>) -> Option<&str> {
    if node.kind() != N::Postfix || !node.text().ends_with(b")") {
        return None;
    }
    let path = node.child_nodes().next()?;
    (path.kind() == N::Path).then(|| text(path).ok()).flatten()
}

fn unary<'a>(node: SyntaxNode<'a>, path: &str) -> Option<SyntaxNode<'a>> {
    if function(node)? != path || node.child_nodes().nth(2).is_some() {
        return None;
    }
    argument(node)
}

fn body(expr: SyntaxNode<'_>) -> Option<SyntaxNode<'_>> {
    if expr.kind() != N::Expression || !expr.text().starts_with(b"|") {
        return None;
    }
    expr.child_nodes().last().filter(|n| n.kind() != N::Parameter)
}

fn number(node: SyntaxNode<'_>) -> Option<usize> {
    if node.kind() != N::Literal {
        return None;
    }
    text(node).ok()?.parse().ok()
}

fn quoted(node: SyntaxNode<'_>) -> Option<&str> {
    if node.kind() != N::Literal {
        return None;
    }
    let s = text(node).ok()?.strip_prefix('"')?.strip_suffix('"')?;
    (!s.contains(['\\', '"', '\n', '\r'])).then_some(s)
}

fn extension(node: SyntaxNode<'_>) -> Option<&str> {
    let ext = quoted(node)?.strip_prefix('.')?;
    (!ext.is_empty() && ext.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(ext)
}

fn type_argument(node: SyntaxNode<'_>) -> Option<&str> {
    let group = node
        .child_nodes()
        .next()?
        .child_nodes()
        .find(|c| c.kind() == N::Generics)?;
    text(group.child_nodes().next()?).ok()
}

fn two_params(f: SyntaxNode<'_>) -> Option<(&str, &str, SyntaxNode<'_>)> {
    let mut children = f.child_nodes();
    let (a, b) = (children.next()?, children.next()?);
    if a.kind() != N::Parameter
        || b.kind() != N::Parameter
        || a.single_token() != Some(Kind::Ident)
        || b.single_token() != Some(Kind::Ident)
    {
        return None;
    }
    let value = children.next()?;
    children
        .next()
        .is_none()
        .then_some((text(a).ok()?, text(b).ok()?, value))
}

fn array_len(node: SyntaxNode<'_>) -> Option<usize> {
    if node.kind() != N::Aggregate || !node.text().starts_with(b"[") || node.text().contains(&b';') {
        return None;
    }
    Some(node.child_nodes().count())
}
