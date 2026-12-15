fn ranges() {
    let mut per_stripe: Vec<Vec<[(((TransactionId, u32), SlotId), usize); 8]>> =
        (0..self.stripes.len())
            .map(|_| Default::default())
            .collect();
    let chains = (0..self
        .very_long_sequence_of_configurable_assignment_positions
        .len())
        .map(|_| Default::default())
        .collect();
    if enabled {
        if available {
            let Some(start_row) = (node_range.start.row.saturating_sub(rows_remaining)
                ..node_range.start.row)
                .rev()
                .find(|row| {
                    is_line_blank_or_indented_less(indent_level, *row, tab_size, &snapshot.clone())
                })
            else {
                return;
            };
        }
    }
}
