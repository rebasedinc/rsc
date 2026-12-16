fn rows() {
    let row = run((layout
        .current_buffer_and_scroll_position_in_display_coordinates
        .row()
        + offset) as usize);
    let size = handler.run(
        workspace_diagnostic_provider_for_the_currently_active_file_and_all_its_includes[index]
            as usize,
    );
    let max = Some(
        MAXIMUM_SUPPORTED_NUMBER_OF_DIAGNOSTICS_FOR_EACH_OPEN_FILE_IN_THE_CURRENT_WORKSPACE_SESSION
            as usize,
    );
}
