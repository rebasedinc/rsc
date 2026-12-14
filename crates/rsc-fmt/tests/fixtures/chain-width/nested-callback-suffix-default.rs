fn extend() {
    if active {
        if ready {
            if enabled {
                list.extend(values.into_iter().map(|v| {
                    entries_that_require_a_second_pass_over_their_individual_values.map(|x| x + v)
                }));
            }
        }
    }
}
