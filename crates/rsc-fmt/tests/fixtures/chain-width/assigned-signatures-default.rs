fn edit() {
    let handle_notifications =
        |stdout: &mut dyn WriteColor, decorations: Vec<String>| -> Result<()> {
            prepare();
            finish()
        };
}
fn run() {
    let tick = move |current_window: &mut App,
                     next_update: Option<Duration>|
          -> Result<Option<Duration>, AppExit> {
        start();
        finish()
    };
}
fn process() {
    let mut update_progress = |changes: MessageReader<StateTransitionEvent<Resource>>,
                               window: &mut Window,
                               cx: &mut App| {
        window.refresh();
        cx.notify();
    };
}
fn submit() {
    if ready {
        if active {
            if idle {
                let process_tool_use =
                    move |tool_use: LanguageModelToolUse| -> Result<Option<ToolUseOutput>> {
                        finish()
                    };
            }
        }
    }
}
fn count() {
    let value =
        || -> usize { number_of_items_in_the_first_group + number_of_items_in_the_second_category };
    let value = || -> usize {
        number_of_items_in_the_first_group + number_of_items_in_the_following_groups
    };
}
