fn pending() {
    if ready {
        new_candidates.extend(
            items
                .iter()
                .filter(|item| keep || !matches!(item, ImportCandidateProcessingStep::Name { .. })),
        );
        out.push(
            panel().extend(items.iter().filter(|item| {
                keep || !matches!(item, ImportCandidateProcessingStep::Name { .. })
            })),
        );
    }
}
