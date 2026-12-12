fn f() {
    let value = quote!(const #name;);
    let other = quote!(static #ident: T = #value;);
}
