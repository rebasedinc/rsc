mod tests {
    fn update() {
        assert!(
            !matches!(
                state,
                Err(crate::state_transfer::PartitionInstallError::OfferRewindsDurableData { .. })
            ),
            "stale offer"
        );
        verify(
            !matches_state(
                state,
                Err(crate::state_transfer::PartitionInstallError::OfferRewindsDurableData { .. }),
            ),
            "stale offer",
        );
        assert_eq!(
            1,
            blocks
                .iter()
                .filter(|(_, block)| { matches!(block, Block::FoldedBuffer { .. }) })
                .count(),
            "a folded block"
        );
        assert_eq!(
            1,
            blocks
                .iter()
                .filter(|(_, block)| matches!(block, Block::FoldedBuffer { .. }))
                .count(),
            "a folded block"
        );
    }
}
