fn declarations() {
    let trace =
        trace::parse_and_install_an_event_with_a_custom_formatter_for_the_default_implementation::<T>(
            first, second,
        );
    let config = load::read_and_initialize_with_environment_variables_and_extra_configuration::<
        Setting,
    >(from)?
    .done();
    let plain = Builder::read::<
        ProjectSettingsForTheCurrentUserIncludingSharedAliasesAndWorkspaceSearchPaths,
    >()?;
    wrap(
        extra,
        Bar::for_settings::<
            ProjectSettingsForTheCurrentUserIncludingSharedAliasesAndWorkspaceSearchPaths,
        >(),
        tail,
    );
    let library = Manager::create(
        crate::commands::LoadAllTheLocalModulesAndResolveAllTheirLinkedLibraryDependencies::<
            Settings,
        >(),
        "The default group",
    )
    .done();
    let y =
        builder
            .add_component::<Make<
                ComponentWithALongNameThatRequiresADifferentLayoutWhenUsedAsAnArgument,
                Other,
                Finish,
            >>(x)
            .go();
}
fn options() {
    let config =
        Parser::read_and_initialize_the_workspace_configuration_from_environment_variables::<Ty>(
            v,
        )?
        .finish();
    wrap(
        Parser::load_metadata_for_the_current_workspace_and_resolve_transitive_dependencies::<Ty>(
            v,
        ),
        other,
    );
    Ok(
        Parser::load_metadata_for_the_current_workspace_and_resolve_transitive_dependencies::<Ty>(
            v,
        ),
    )
}
