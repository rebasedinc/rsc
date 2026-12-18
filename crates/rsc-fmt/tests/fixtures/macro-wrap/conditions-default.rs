fn f() {
    if matches!(
        event,
        EditorEvent::Edited { .. } | EditorEvent::BufferEdited
    ) {
        refresh();
    }
    if !matches!(
        source,
        RequirementSource::GitDirectory { .. } | RequirementSource::GitPath { .. }
    ) && valid
    {
        run();
    }
    match key {
        Some(term) => format!(
            "{term}\t{signature}\t{message}",
            term = self.term,
            message = self.message,
            signature = self.signature
        ),
        None => String::new(),
    };
    text.push_str(&format!(
        "Mode: {}",
        match mode {
            Mode::EnergyConserving => "Energy-conserving",
            Mode::Additive => "Additive",
        }
    ));
}
