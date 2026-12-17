fn configure() {
    let result_for_the_caller =
        workspace::settings::resolve_the_matching_project_configuration_file(
            first_long_argument,
            second_long_argument,
            third,
        )?;
    let result_for_the_caller =
        workspace::settings::resolve_the_matching_project_configuration_filename(
            first_long_argument,
            second_long_argument,
            third,
        );
    let result_for_the_caller =
        workspace::settings::ConfigurationFileForALocalLanguageServerSession {
            first_name: value,
            second: other,
        };
    let result_for_the_caller = &[
        workspace::settings::ConfigurationFileForALocalLanguageServerSession {
            first_name: value,
            second: other,
        },
    ];
}
const CONFIGURATION_VALIDATION_DIAGNOSTICS: &[ConfigurationValidationDiagnostic] =
    &[ConfigurationValidationDiagnostic {
        required_error_substrings: &[
            "cannot open configuration file",
            "check configuration permissions",
        ],
        message: configuration_access_problem,
    }];
fn check_limits() {
    if !*max_pending_changes_warning_emitted
        && pending_requests.iter().any(|(_, _, request, _)| {
            request.configuration.constraints.len() > MAX_CONSTRAINTS_PER_REQUEST
        })
    {
        warn!();
    }
}
fn nested() {
    let mut available_system_state_and_resources = SystemState::<(
        Res<WorkspaceConfiguration>,
        Res<DefaultProjectEditorConfiguration>,
    )>::new(world);
}
async fn receiver() {
    let x = configuration::project::validate_and_update_default_editor_and_workspace_settings_xxx(
        a, b,
    )?;
    let x = configuration::project::validate_and_update_default_editor_and_workspace_settings_xxxx(
        a, b,
    )
    .await?;
    let x =
        configuration::project::validate_and_update_default_editor_and_workspace_settings_xxxxxxxxx(
            a, b,
        )??;
}
