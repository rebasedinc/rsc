fn handle() {
    if let Ok(agent::ThreadEvent::ToolCallUpdate(acp_thread::ToolCallUpdate::UpdateFields(
        update,
    ))) = event
    {
        run()
    }
    let Ok(agent::ThreadEvent::ToolCallUpdate(acp_thread::ToolCallUpdate::UpdateFields(update))) =
        event
    else {
        return;
    };
    let Ok(service::ThreadMessage::ToolCallUpdate(acp_thread::ToolCallUpdate::UpdateFields(
        update,
    ))) = event
    else {
        return;
    };
}
