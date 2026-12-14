fn visible() {
    if enabled {
        let current_account_subscription =
            cx.try_global::<GlobalSessionAuth>().cloned().map(|auth| {
                cx.subscribe(&auth.0, |_, _, _: &Event, cx| {
                    choose();
                    update()
                })
            });
    }
    let selected = items.iter().find(|item| item.active());
}
