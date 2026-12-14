fn buttons() {
    ToggleButtonGroup::single_row(
        "tabs",
        [
            Button::new(
                "A",
                cx.listener(|ctx| {
                    update();
                    render();
                }),
            ),
            Button::new(
                "B",
                cx.listener(|ctx| {
                    update();
                    render();
                }),
            ),
        ],
    );
}
fn tabs() {
    menu.single_row("tabs", [toggle(|x| x), toggle(|y| y)]);
}
fn aliases() {
    menu.single_row(
        "tabs",
        [
            toggle(|x| x),
            toggle(|active_workspace_configuration_override| {
                active_workspace_configuration_override
            }),
        ],
    );
}
