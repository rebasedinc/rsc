//! Accumulate layout bytes only after they differ from the source.

use alloc::{borrow::Cow, vec::Vec};
use core::ops::Deref;

pub(super) enum Output<'s> {
    Source(&'s [u8], usize),
    Edited(Vec<u8>),
}

impl<'s> Output<'s> {
    pub(super) fn new(source: &'s [u8]) -> Self {
        Self::Source(source, 0)
    }

    pub(super) fn extend_from_slice(&mut self, bytes: &[u8]) {
        match self {
            Self::Source(source, end) => {
                if source[*end..].starts_with(bytes) {
                    *end += bytes.len();
                } else {
                    let mut out = Vec::with_capacity((*end + bytes.len()).next_power_of_two());
                    out.extend_from_slice(&source[..*end]);
                    out.extend_from_slice(bytes);
                    *self = Self::Edited(out);
                }
            }
            Self::Edited(out) => out.extend_from_slice(bytes),
        }
    }

    pub(super) fn push(&mut self, byte: u8) {
        self.extend_from_slice(core::slice::from_ref(&byte));
    }

    pub(super) fn spaces(&mut self, mut count: usize) {
        const SPACES: [u8; 64] = [b' '; 64];
        while count != 0 {
            let take = count.min(SPACES.len());
            self.extend_from_slice(&SPACES[..take]);
            count -= take;
        }
    }

    pub(super) fn split_off(&mut self, at: usize) -> Cow<'s, [u8]> {
        match self {
            Self::Source(source, end) => {
                let suffix = &source[at..*end];
                *end = at;
                Cow::Borrowed(suffix)
            }
            Self::Edited(out) => Cow::Owned(out.split_off(at)),
        }
    }

    pub(super) fn finish(self, source: &'s [u8]) -> Cow<'s, [u8]> {
        match self {
            Self::Source(_, end) if end == source.len() => Cow::Borrowed(source),
            Self::Source(_, end) => Cow::Owned(source[..end].to_vec()),
            Self::Edited(out) if out == source => Cow::Borrowed(source),
            Self::Edited(out) => Cow::Owned(out),
        }
    }
}

impl Deref for Output<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Source(source, end) => &source[..*end],
            Self::Edited(out) => out,
        }
    }
}
