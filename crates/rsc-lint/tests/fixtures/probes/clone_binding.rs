//! A clone can become a move only when the same binding has no later use or outstanding loan.
#![warn(clippy::redundant_clone)]
#![allow(unused)]

fn borrowed(value: String) -> (String, usize) {
    let loan = &value;
    let copy = value.clone();
    (copy, loan.len())
}

fn hidden(value: String) -> String {
    let copy = value.clone();
    let value = copy;
    value
}

fn captured(value: String) -> String {
    let copy = value.clone();
    println!("{value}");
    copy
}

fn qualified(value: std::string::String) -> String {
    let copy = value.clone();
    copy
}

fn bytes(value: Vec<u8>) -> Vec<u8> {
    let copy = value.clone();
    copy
}

mod other {
    struct String;
    impl String { fn clone(&self) -> u8 { 1 } }
    fn name(value: String) -> u8 {
        let copy = value.clone();
        copy
    }
}
