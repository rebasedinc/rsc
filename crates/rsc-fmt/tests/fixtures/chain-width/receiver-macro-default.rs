fn render() {
    if connected {
        panel.child(
            ui::components::row::Label::new(format!("{} · {}", audio.participant_id, audio.device))
                .size(LabelSize::Small)
                .color(Color::Muted),
        );
        panel.child(
            ui::components::row::Label::new(format!(
                "{} · {}",
                audio.participant_id, audio.user_id
            ))
            .size(LabelSize::Small)
            .color(Color::Muted),
        );
    }
}
