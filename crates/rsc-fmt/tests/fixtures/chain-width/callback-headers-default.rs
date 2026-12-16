fn modal() {
    let result = Some(Wrapper::SubPage(ProviderSettingsView::new(
        move |window, cx| {
            cx.new(|cx| {
                run(
                    first, second, third, fourth, fifth, sixth, seventh, eighth, ninth, tenth,
                )
            })
        },
    )));
}
