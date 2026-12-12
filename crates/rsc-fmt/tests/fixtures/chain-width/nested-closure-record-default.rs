fn f() {
    actions.extend(
        provider_actions
            .into_iter()
            .map(|action| AvailableCodeAction {
                excerpt_id: newest_selection.start.excerpt_id,
                action,
                provider: provider.clone(),
            }),
    );
}
