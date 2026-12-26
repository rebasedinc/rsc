//! The types of a crate from its source: what each expression, method and trait selects ([`Typed`], [`Types`]), and the
//! local names of one function ([`Locals`]). A record ([`store::Store`]) holds the definitions of each other crate.
//! [`written`] gives a host the names that the items and the imports bind at a byte, beside the locals.

mod body;
mod coerce;
pub mod draft;
mod locals;
mod lower;
mod method;
mod outline;
mod solve;
pub mod stability;
mod standard;
pub mod store;
mod text;
pub mod typed;

use rsc_syntax::{Element, Kind, SyntaxNode};

pub use locals::{Local, LocalKind, Locals};
pub use lower::integer;
pub use outline::outline;
pub use rsc_resolve::{Written, written};
pub use standard::WRITER;
pub use typed::{
    Expected, INTEGERS, Selection, SelfKind, Size, Source, Ty, Typed, Types, Value, bounds, operation, unescape,
};

/// The written name of a dotted call, without the `r#` of a raw one. This alone gives no method identity.
pub fn method_name(call: SyntaxNode<'_>) -> Option<&str> {
    call.method_receiver()?;
    call.child_nodes().next()?.children().find_map(|child| match child {
        Element::Token(Kind::Ident | Kind::RawIdent, range) => {
            let name = call.slice(range)?;
            Some(name.strip_prefix("r#").unwrap_or(name))
        }
        _ => None,
    })
}
