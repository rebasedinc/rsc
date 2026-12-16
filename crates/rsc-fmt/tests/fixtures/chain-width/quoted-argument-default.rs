fn setup() {
    if ready {
        let on_discard =
            hook_register_function_call(bevy_ecs, quote! {on_discard}, &on_discard_path);
    }
}
