fn install() {
    let pipeline = Module::Builder::create()
        .with_postprocessor(Module::WorkspaceMetadataProcessor::strip_existing_important());
}
