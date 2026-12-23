//! A list that needs no memory of its own while it is short.

use alloc::vec::Vec;
use core::ops::{Deref, DerefMut};

/// The values that a list keeps in place.
const FEW: usize = 8;

pub(crate) struct Short<T> {
    few: [T; FEW],
    len: usize,
    /// All values of a list with more than `FEW`.
    many: Vec<T>,
}

impl<T: Copy + Default> Short<T> {
    pub(crate) fn new() -> Self {
        Self {
            few: [T::default(); FEW],
            len: 0,
            many: Vec::new(),
        }
    }

    pub(crate) fn of(values: &[T]) -> Self {
        values.iter().copied().collect()
    }

    pub(crate) fn push(&mut self, value: T) {
        if let Some(place) = self.few.get_mut(self.len) {
            *place = value;
        } else {
            if self.many.is_empty() {
                self.many.extend_from_slice(&self.few);
            }
            self.many.push(value);
        }
        self.len += 1;
    }

    pub(crate) fn extend_from_slice(&mut self, values: &[T]) {
        for value in values {
            self.push(*value);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.len = 0;
        self.many.clear();
    }
}

impl<T: Copy + Default> FromIterator<T> for Short<T> {
    fn from_iter<I: IntoIterator<Item = T>>(values: I) -> Self {
        let mut list = Self::new();
        for value in values {
            list.push(value);
        }
        list
    }
}

impl<T> Deref for Short<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        if self.len <= FEW {
            &self.few[..self.len]
        } else {
            &self.many
        }
    }
}

impl<T> DerefMut for Short<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        if self.len <= FEW {
            &mut self.few[..self.len]
        } else {
            &mut self.many
        }
    }
}
