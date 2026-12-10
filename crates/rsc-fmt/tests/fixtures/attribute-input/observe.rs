extern crate proc_macro;

use proc_macro::{Spacing, TokenStream, TokenTree};

fn joint_plus(stream: TokenStream) -> bool {
    stream.into_iter().any(|token| match token {
        TokenTree::Punct(p) => p.as_char() == '+' && p.spacing() == Spacing::Joint,
        TokenTree::Group(g) => joint_plus(g.stream()),
        _ => false,
    })
}

#[proc_macro_attribute]
pub fn spacing(expected: TokenStream, item: TokenStream) -> TokenStream {
    if joint_plus(item.clone()) == (expected.to_string() == "joint") {
        item
    } else {
        "compile_error!(\"attribute punctuation changed\");".parse().expect("fixed diagnostic")
    }
}

#[proc_macro_derive(Observe)]
pub fn derive(input: TokenStream) -> TokenStream {
    if joint_plus(input) {
        TokenStream::new()
    } else {
        "compile_error!(\"derive punctuation changed\");".parse().expect("fixed diagnostic")
    }
}
