fn layout() {
    Some(
        format!(
            "Buffer Diagnostics - {}",
            self.project_path.path.display(path_style)
        )
        .into(),
    );
}
fn push() {
    map.push(
        quote!(Self::#ident {#(#field_members: #field_idents,)* ..} => {
            #(#field_idents.map_entities(mapper);)*
        }),
    );
}
