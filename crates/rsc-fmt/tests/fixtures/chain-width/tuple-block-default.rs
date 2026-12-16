fn f() {
    if ready {
        let activations =
            core::iter::once((stack_chain, last_wasm_exit_pc, last_wasm_exit_fp, unsafe {
                *(*vm_store_context).last_wasm_entry_fp.get()
            }))
            .chain(state.iter().map(|x| x.into()))
            .collect();
    }
}
