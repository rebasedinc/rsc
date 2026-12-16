fn modal() {
    Some(ProviderSettingsView::SubPage(SubPageProviderSettings::new(
        move |window, cx| {
            cx.new(|cx| {
                ApiCompatibleProviderConfigurationView::new(
                    state.clone(),
                    "Custom",
                    API_KEY_PLACEHOLDER,
                    window,
                    cx,
                )
            })
            .into()
        },
    )))
}
