//! The record of the standard library.

use std::sync::OnceLock;

use crate::store::Store;

/// The files of a program that writes the record of the standard library of its toolchain: each path beside the root of
/// that program, and its text. The program links the compiler, and it has the modules `store` and `record`.
pub const WRITER: [(&str, &str); 3] = [
    ("store.rs", include_str!("store.rs")),
    ("store/record.rs", include_str!("store/record.rs")),
    ("record.rs", include_str!("../rustc/record.rs")),
];

impl Store {
    /// The store of the standard library of the pinned toolchain for one target (`cargo xtask std-types`), so each host
    /// gives the same answers. Its copies share its rows.
    ///
    /// # Panics
    /// The record of this crate is not complete.
    #[must_use]
    pub fn standard() -> Self {
        static STORE: OnceLock<Store> = OnceLock::new();
        let read = || Self::read(include_bytes!("std.types")).expect("the record of this crate is complete");
        STORE.get_or_init(read).clone()
    }
}
