fn register() {
    self.filters
        .push(Filter::include(ExpansionPredicate::ContainsRule(
            id.to_string(),
        )));
    self.filters
        .push(Filter::include(ExtendedCompilationPredicate::ContainsRule(
            id.to_string(),
        )));
    self.state.display.set(WindowsDisplay::new(
        WindowsDisplay::display_id_for_monitor(monitor),
    )?);
}
