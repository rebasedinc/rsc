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

#[proc_macro_derive(ReadDoc)]
pub fn read_doc(input: TokenStream) -> TokenStream {
    for token in input {
        if let TokenTree::Group(group) = token {
            let mut attr = group.stream().into_iter();
            if matches!(attr.next(), Some(TokenTree::Ident(n)) if n.to_string() == "doc")
                && matches!(attr.next(), Some(TokenTree::Punct(p)) if p.as_char() == '=')
            {
                if let Some(TokenTree::Literal(text)) = attr.next() {
                    return format!("check_doc!({text});").parse().expect("compiler literal");
                }
            }
        }
    }
    "compile_error!(\"expected a documentation attribute\");".parse().expect("fixed diagnostic")
}

#[proc_macro_attribute]
pub fn options(args: TokenStream, item: TokenStream) -> TokenStream {
    if args.into_iter().map(|token| token.to_string()).eq(["first", ",", "second", ","]) {
        item
    } else {
        "compile_error!(\"attribute arguments changed\");".parse().expect("fixed diagnostic")
    }
}

/// Rust passes the remaining derive attributes to the first derive.
#[proc_macro_derive(SeeDerive)]
pub fn see_derive(input: TokenStream) -> TokenStream {
    if input.to_string().contains("#[derive(Clone)]") {
        TokenStream::new()
    } else {
        "compile_error!(\"the first derive lost the following attribute\");".parse().expect("fixed diagnostic")
    }
}

/// An attribute can generate a public API from the declared visibility of an associated type.
#[proc_macro_attribute]
pub fn public_alias(_: TokenStream, item: TokenStream) -> TokenStream {
    let public = item.into_iter().any(|token| match token {
        TokenTree::Group(body) => body.stream().into_iter().take(3).map(|t| t.to_string()).eq(["pub", "type", "Iter"]),
        _ => false,
    });
    if public {
        TokenStream::new()
    } else {
        "compile_error!(\"the associated type lost public visibility\");".parse().expect("fixed diagnostic")
    }
}

/// The expansion contains a field comma and a statement terminator. The last rule has no separator.
#[proc_macro_attribute]
pub fn punctuation(_: TokenStream, item: TokenStream) -> TokenStream {
    fn collect(tokens: TokenStream, output: &mut String) {
        for token in tokens {
            match token {
                TokenTree::Group(g) => collect(g.stream(), output),
                TokenTree::Punct(p) if matches!(p.as_char(), ',' | ';') => output.push(p.as_char()),
                _ => {}
            }
        }
    }
    let mut punctuation = String::new();
    collect(item, &mut punctuation);
    if punctuation == ",;" {
        TokenStream::new()
    } else {
        "compile_error!(\"macro punctuation changed\");".parse().expect("fixed diagnostic")
    }
}
