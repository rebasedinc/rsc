fn example() {
    let visibility_for_render_resources =
        visibility.hygienic_quote(&quote! { #render_path::render_resource });
}
