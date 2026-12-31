//! An unqualified macro call uses the imported standard library.
#![warn(clippy::macro_use_imports)]
mod imports {
    #[macro_use] use std;
    fn output() { print!("hello"); }
}
