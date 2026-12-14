fn selections() {
    if ready {
        if active {
            if use_buffer {
                if open {
                    s.select_ranges(
                        selection_ranges.into_iter().map(|range| {
                            MultiBufferOffset(range.start)..MultiBufferOffset(range.end)
                        }),
                    );
                }
            }
        }
    }
}
