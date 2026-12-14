fn test() {
    context
        .file_update
        .update_at(&context.details.location, |new_test, old_test| {
            for line in old_test {
                let should_color = !candidate.rainbow_exclude
                    && (bracket_match.open_range.len() == 1
                        || bracket_match.close_range.len() == 1);
                if !in_next_function
                    && (line.trim().is_empty()
                        || (line.starts_with(";") && !line.starts_with(";;")))
                {
                    continue;
                }
                let should_color = !candidate.rainbow_exclude
                    && (bracket_match.open_range.len() == 1 || bracket_match.close_rng.len() == 1);
            }
        });
}
