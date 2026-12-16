fn f() {
    if ready {
        let snapshots = detector
            .sealer
            .push_entries([ForegroundJournalEntry::Boundary(
                IntervalBoundary::Presented(PresentedFrame {
                    frame: frame(window_id, presented_at),
                    timing: Timing {
                        window_id,
                        start,
                        end,
                        interval,
                    },
                }),
            )]);
    }
}
