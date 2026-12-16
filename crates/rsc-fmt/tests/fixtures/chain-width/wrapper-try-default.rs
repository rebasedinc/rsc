fn f() {
    let empty_module_runtime_metadata = ModuleRuntimeInfo::bare(try_new(
        wasmtime_environ::Module::new(wasmtime_environ::StaticModuleIndex::from_u32(0)),
    )?)?;
}
