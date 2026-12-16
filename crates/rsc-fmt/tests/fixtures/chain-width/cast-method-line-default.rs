fn update() {
    let result = Some(
        workspace_diagnostic_provider_for_the_currently_active_file_and_all_its_included_modules
            .count() as usize,
    );
    let size = handler.run(
        workspace_diagnostic_provider_for_the_currently_active_file_and_all_its_includes.count()?
            as usize,
    );
}
