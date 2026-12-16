fn update() {
    if active {
        if let Ok(agent::ThreadEvent::ToolCallUpdate(acp_thread::ToolCallUpdate::UpdateFields(
            update,
        ))) = event
        {
            run()
        }
    }
}
fn get() {
    if let Some(Message::Text(MessageText::Some(data))) = event {
        run()
    }
}
