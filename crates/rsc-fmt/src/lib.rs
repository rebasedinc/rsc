//! Formats a borrowed Rust syntax tree with an explicit style edition.
//!
//! The default profiles are under qualification. The caller retains control of all source edits.
#![no_std]

extern crate alloc;

mod attributes;
mod binary;
mod cfg_select;
mod chains;
mod imports;
mod layout;
mod macro_args;
mod macro_input;
mod observable;
mod output;
mod type_width;

use alloc::borrow::Cow;
use core::ops::Range;
use rsc_syntax::{ParseDiagnostic, SyntaxTree};

/// The rustfmt style edition, independent of the edition used to parse the source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StyleEdition {
    /// Default rustfmt layout for style edition 2021.
    E2021,
    /// Default rustfmt layout for style edition 2024.
    E2024,
}

/// The caller selects the formatting policy for one source revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Options {
    /// The selected style edition.
    pub style_edition: StyleEdition,
}

/// The reason the formatter cannot issue an edit for this file.
#[derive(Debug, Eq, PartialEq)]
pub enum FormatError<'a> {
    /// The input tree contains a syntax error. Its range refers to the original bytes.
    Syntax(&'a ParseDiagnostic),
    /// The formatter lacks a qualified layout for this source range.
    Unqualified(Range<usize>),
}

/// Formats a complete file or returns a reason to retain the original source.
///
/// The caller can share the tree with other readers. An error discards every proposed edit.
/// An unchanged result borrows the original bytes. A changed result is stable: formatting it again returns it unchanged.
pub fn format<'a>(tree: &'a SyntaxTree<'_>, options: Options) -> Result<Cow<'a, [u8]>, FormatError<'a>> {
    if let Some(error) = tree.diagnostics().iter().find(|error| error.rejects_parse()) {
        return Err(FormatError::Syntax(error));
    }
    let mut out = layout::file(tree, options).map_err(FormatError::Unqualified)?;
    // Some layouts read the line breaks of their input. Format a changed output again until it stops changing.
    for _ in 0..3 {
        let Cow::Owned(bytes) = &out else { break };
        match layout::file(&rsc_syntax::parse(bytes, tree.edition()), options) {
            Ok(Cow::Owned(next)) => out = Cow::Owned(next),
            _ => break,
        }
    }
    Ok(out)
}
