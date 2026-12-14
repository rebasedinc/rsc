fn refresh() {
    if ready {
        self.diagnostic_counts =
            if diagnostic_badges && show_diagnostics_setting != ShowDiagnostics::Off {
                project.fold(HashMap::default(), |mut counts, project_path| {
                    let entry = counts
                        .entry((project_path.worktree_id, project_path.path))
                        .or_default();
                    entry.add();
                    counts
                })
            } else {
                Default::default()
            };
    }
}
