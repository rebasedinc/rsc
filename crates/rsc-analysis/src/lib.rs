//! Shared method selection for a compiler-validated Rust crate root, the local names of one function ([`Locals`]),
//! the types that its syntax states ([`Declared`]) and the types of its expressions from the crate ([`Typed`]).
//! [`written`] gives a host the names that the items and the imports bind at a byte, beside the locals.
//!
//! The host supplies one complete, active crate with the standard prelude.
//! This comparison covers direct shared calls and range indexing on reference parameters. Other inputs stay incomplete.
//! Results borrow the exact tree. Callers must keep the project inputs separate from lint levels.

mod declared;
mod infer;
mod locals;
mod scope;
mod sequence;
pub mod stability;
mod types;

use std::{
    collections::{BTreeMap, BTreeSet},
    ptr,
};

use rsc_syntax::{Edition, Element, Kind, SyntaxNode, SyntaxTree};

pub use declared::{Declared, INTEGERS, Type};
pub use infer::{Expected, LocalUse, Selection, SelfKind, Size, Ty, Typed, Types, Value, bounds, operation, unescape};
pub use locals::{Local, LocalKind, Locals};
pub use rsc_resolve::{Written, written};
use scope::Scope;
pub use sequence::{Iteration, Sequence};
pub use types::{Base, Receiver};

/// Inputs that identify a single analysis. The host owns the identities and their validation.
#[derive(Clone, Copy, Debug)]
pub struct Input<'a> {
    /// Selected project unit, including target, edition, configuration and features.
    pub unit: &'a [u8],
    /// Exact compiler, sysroot and semantic inputs for this unit. Exclude reporting policy.
    pub context: &'a [u8],
    /// The complete authored source of the crate root.
    pub tree: &'a SyntaxTree<'a>,
}

/// One physical source that the host selected for an external module declaration.
/// The host checks file identity and binds all source digests to the same compiler action.
#[derive(Clone, Copy, Debug)]
pub struct Module<'a> {
    /// Index of the declaring file. The root has index zero. Children follow in input order.
    pub parent: usize,
    /// Start of the module item in the declaring file, in bytes.
    pub declaration: usize,
    /// Complete source of this child, with the same edition as the root.
    pub tree: &'a SyntaxTree<'a>,
}

/// File indices follow declaration links even when two files have the same byte ranges.
struct File<'a> {
    input: Input<'a>,
    links: BTreeMap<usize, usize>,
}

impl<'a> File<'a> {
    fn new(input: Input<'a>) -> Result<Self, Missing> {
        let tree = input.tree;
        if input.unit.is_empty()
            || input.context.is_empty()
            || !matches!(tree.edition(), Edition::E2021 | Edition::E2024)
            || !tree.diagnostics().is_empty()
        {
            return Err(Missing::Input);
        }
        Ok(Self {
            input,
            links: BTreeMap::new(),
        })
    }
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

/// Selected definition. Local identities are byte offsets in the current file.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Owner {
    /// An inherent slice method.
    Slice,
    /// An inherent method of the standard vector.
    Vec,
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

/// The implementation that converts a shared receiver to a slice.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Deref {
    /// The standard vector borrows its elements.
    Vec,
    /// A local implementation can execute arbitrary user code.
    Local(usize),
}

/// Ordered receiver adjustments for a call ending in a shared reference.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Adjustments {
    /// Apply this many built-in dereferences first.
    pub dereferences: u8,
    /// If present, borrow, call this Deref implementation, then dereference its result.
    /// Both paths end with a shared borrow. A slice method on an array also unsizes the reference.
    pub overloaded: Option<Deref>,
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
    minimum: usize,
}

/// Method facts for one project revision. A policy edit can reuse the complete analysis.
#[derive(Debug)]
pub struct Analysis<'a> {
    input: Input<'a>,
    scopes: Vec<Scope<'a>>,
    slices: BTreeMap<(usize, usize), Slice<'a>>,
    iterations: BTreeMap<(usize, usize), Iteration>,
    sites: BTreeMap<(usize, usize), Site<'a>>,
}

/// A built-in slice or array parameter indexed by a range. The lower bound applies before indexing.
#[derive(Clone, Copy, Debug)]
pub struct Slice<'a> {
    scope: usize,
    receiver: Receiver<'a>,
    /// Minimum number of elements on every path to this expression.
    pub minimum: usize,
    /// Whether the receiver is an exclusive reference.
    pub mutable: bool,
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
        let file = File::new(input)?;
        let exports = scope::exports(std::slice::from_ref(&file), &|_| None).ok_or(Missing::Scope)?;
        Self::build(file, &exports)
    }

    /// Check the complete module set before exposing any method. Each callback borrows one physical file.
    /// The host supplies parents before children. Never combine selections from different revisions.
    /// For each `cfg` on an import, `active` must give the same answer for the whole action.
    /// Return `None` for an unknown condition. A missing answer must never select a fallback binding.
    ///
    /// # Errors
    /// Reject a repeated tree, a missing or extra link, or a scope that can change selection.
    pub fn linked(
        input: Input<'a>,
        modules: &[Module<'a>],
        active: impl Fn(SyntaxNode<'a>) -> Option<bool>,
        mut visit: impl FnMut(usize, SyntaxNode<'_>, Methods<'_>),
    ) -> Result<(), Missing> {
        let mut files = vec![File::new(input)?];
        let mut seen = BTreeSet::from([ptr::from_ref(input.tree)]);
        for &Module {
            parent,
            declaration,
            tree,
        } in modules
        {
            let child = File::new(Input { tree, ..input })?;
            if tree.edition() != input.tree.edition() || !seen.insert(ptr::from_ref(tree)) {
                return Err(Missing::Input);
            }
            let index = files.len();
            let file = files.get_mut(parent).ok_or(Missing::Scope)?;
            if file.links.insert(declaration, index).is_some() {
                return Err(Missing::Scope);
            }
            files.push(child);
        }
        let exports = scope::exports(&files, &active).ok_or(Missing::Scope)?;
        let analyses = files
            .into_iter()
            .map(|file| Self::build(file, &exports))
            .collect::<Result<Vec<_>, _>>()?;
        for (index, analysis) in analyses.iter().enumerate() {
            visit(index, analysis.input.tree.root(), Methods(analysis));
        }
        Ok(())
    }

    fn build(file: File<'a>, exports: &types::Exports<'a, '_>) -> Result<Self, Missing> {
        let input = file.input;
        let mut result = Self {
            input,
            scopes: Vec::new(),
            slices: BTreeMap::new(),
            sites: BTreeMap::new(),
            iterations: BTreeMap::new(),
        };
        scope::collect(input.tree.root(), &mut result, exports, file.links).ok_or(Missing::Scope)?;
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

    /// Lower bound on the length of a standard sequence at a direct method call.
    ///
    /// # Errors
    /// Reject an unsupported call or a receiver that can execute user code.
    pub fn minimum_len(self, call: SyntaxNode<'_>) -> Result<usize, Missing> {
        let site = self.site(call)?;
        if !matches!(site.selected.owner, Owner::Slice | Owner::VecDeque)
            || site.selected.adjustments.overloaded.is_some()
        {
            return Err(Missing::Receiver);
        }
        Ok(site.minimum)
    }

    /// Resolve a range index on a parameter. Only built-in slice and array indexing qualifies.
    ///
    /// # Errors
    /// Reject a stale node, a different expression or a missing receiver.
    pub fn indexed(self, index: SyntaxNode<'_>) -> Result<Slice<'a>, Missing> {
        if !index.belongs_to(self.0.input.tree) {
            return Err(Missing::Stale);
        }
        let r = index.range();
        self.0.slices.get(&(r.start, r.end)).copied().ok_or(Missing::Receiver)
    }

    /// Select a method on the array or slice parameter before indexing.
    ///
    /// # Errors
    /// Refuse a missing receiver or an unknown method.
    pub fn before_index(self, index: SyntaxNode<'_>, name: &str) -> Result<Owner, Missing> {
        let slice = self.indexed(index)?;
        let scope = &self.0.scopes[slice.scope];
        // Only an exclusive parameter with no competing traits can reborrow the slice mutably.
        // An array unsizes after the reborrow. Neither adjustment runs user code.
        if matches!(name, "first_mut" | "get_mut") {
            return (slice.mutable && scope.traits.is_empty())
                .then_some(Owner::Slice)
                .ok_or(Missing::Method);
        }
        scope
            .lookup(slice.receiver, name)
            .map(|m| m.owner)
            .ok_or(Missing::Method)
    }

    /// Read the selected method of the original call.
    /// The supported names are `get`, `first`, `front`, `last`, `back`, `len`, `is_empty` and `iter`.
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
