//! Shared method selection for a compiler-validated Rust crate root.
//!
//! The host supplies one complete, active, single-file crate with the standard prelude.
//! This comparison covers direct calls on shared reference parameters. Unsupported inputs stay incomplete.
//! Results borrow the exact tree. Callers must keep the project inputs separate from lint levels.

mod scope;
mod types;

use std::{collections::BTreeMap, ptr};

use rsc_syntax::{Edition, Element, Kind, SyntaxNode, SyntaxTree};

use scope::Scope;
pub use types::{Base, Receiver};

/// Inputs that identify a single analysis. The host owns the identities and their validation.
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    /// Selected project unit, including target, edition, configuration and features.
    pub unit: &'a [u8],
    /// Exact compiler, sysroot and semantic inputs for this unit. Exclude reporting policy.
    pub context: &'a [u8],
    /// The complete authored crate root.
    pub tree: &'a SyntaxTree<'a>,
}

/// A missing proof. No variant establishes absence of a method.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Missing {
    /// No identity, unsupported edition or recovered syntax.
    Input,
    /// An import, expansion, conditional item or unsupported declaration can change lookup.
    Scope,
    /// The request refers to another project context or tree.
    Stale,
    /// The expression needs additional binding or type information.
    Receiver,
    /// No unique supported method for this receiver and name.
    Method,
}

/// Selected definition. Local identities are physical byte offsets in the borrowed root.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Owner {
    /// An inherent slice method.
    Slice,
    /// An inherent method of the standard double-ended queue.
    VecDeque,
    /// An inherent method declared in this crate.
    Inherent {
        /// Start of the implementation.
        implementation: usize,
        /// Start of the method item.
        definition: usize,
    },
    /// A local trait method with one concrete implementation.
    Trait {
        /// Start of the implementation.
        implementation: usize,
        /// Start of the method item in the trait.
        definition: usize,
    },
}

/// Ordered receiver adjustments for a call ending in a shared reference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Adjustments {
    /// Apply this many built-in dereferences first.
    pub dereferences: u8,
    /// If present, borrow, call this Deref implementation, then dereference its result.
    /// Both paths end with a shared borrow.
    pub overloaded: Option<usize>,
}

/// One selection for the requested method name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Method<'a> {
    /// The receiver before adjustments.
    pub receiver: Receiver<'a>,
    /// The implementation selected after adjustments.
    pub owner: Owner,
    /// The path from the written receiver to the method's receiver.
    pub adjustments: Adjustments,
}

#[derive(Debug)]
struct Site<'a> {
    scope: usize,
    selected: Method<'a>,
}

/// Method facts for one project revision. A policy edit can reuse the complete analysis.
#[derive(Debug)]
pub struct Analysis<'a> {
    input: Input<'a>,
    scopes: Vec<Scope<'a>>,
    sites: BTreeMap<(usize, usize), Site<'a>>,
}

/// Access to the method facts after checking the requested project and revision.
#[derive(Clone, Copy, Debug)]
pub struct Methods<'a>(&'a Analysis<'a>);

impl<'a> Analysis<'a> {
    /// Collect declarations before resolving calls. A later implementation can change an earlier call.
    ///
    /// # Errors
    /// Reject an unknown input or scope. Individual unsupported receivers remain unresolved.
    pub fn new(input: Input<'a>) -> Result<Self, Missing> {
        let tree = input.tree;
        if input.unit.is_empty()
            || input.context.is_empty()
            || tree.edition() != Edition::E2024
            || !tree.diagnostics().is_empty()
        {
            return Err(Missing::Input);
        }
        let mut result = Self {
            input,
            scopes: Vec::new(),
            sites: BTreeMap::new(),
        };
        scope::collect(tree.root(), &mut result).ok_or(Missing::Scope)?;
        Ok(result)
    }

    /// Use the same facts only under the same semantic inputs.
    ///
    /// # Errors
    /// Reject a changed unit, compiler context or tree, even when the call text matches.
    pub fn methods(&self, input: Input<'_>) -> Result<Methods<'_>, Missing> {
        if self.input.unit != input.unit || self.input.context != input.context || !ptr::eq(self.input.tree, input.tree)
        {
            return Err(Missing::Stale);
        }
        Ok(Methods(self))
    }
}

impl<'a> Methods<'a> {
    fn site(self, call: SyntaxNode<'_>) -> Result<&'a Site<'a>, Missing> {
        if !call.belongs_to(self.0.input.tree) {
            return Err(Missing::Stale);
        }
        if !method_name(call).is_some_and(scope::supported) {
            return Err(Missing::Method);
        }
        let range = call.range();
        self.0.sites.get(&(range.start, range.end)).ok_or(Missing::Receiver)
    }

    /// Read the selected method of the original call.
    /// The supported names are `get`, `first`, `front`, `last`, `back`, `len` and `iter`.
    ///
    /// # Errors
    /// A stale node or an unsupported receiver cannot supply a selection.
    pub fn resolve(self, call: SyntaxNode<'_>) -> Result<Method<'a>, Missing> {
        Ok(self.site(call)?.selected)
    }

    /// Look up a different name on the same receiver in its original scope.
    /// The caller must separately check arguments, effects and the replacement's result type.
    ///
    /// # Errors
    /// Reject a stale node, an unknown receiver or an unsupported selection.
    pub fn replacement(self, call: SyntaxNode<'_>, name: &str) -> Result<Method<'a>, Missing> {
        let site = self.site(call)?;
        self.0.scopes[site.scope]
            .lookup(site.selected.receiver, name)
            .ok_or(Missing::Method)
    }
}

/// Read the written name of a dotted call. This alone gives no method identity.
pub fn method_name(call: SyntaxNode<'_>) -> Option<&str> {
    call.method_receiver()?;
    call.child_nodes().next()?.children().find_map(|child| match child {
        Element::Token(Kind::Ident | Kind::RawIdent, range) => scope::ident(&call.source()[range]),
        _ => None,
    })
}
