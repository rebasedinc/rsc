fn range() {
    if ready {
        let spectre_mitigations_enabled =
            env.isa().flags().enable_table_access_spectre_mitigation()
                && env.clif_memory_traps_enabled();
        let first_hash = hash.hash_one(Entity::from_index(
            EntityIndex::from_raw_u32(first_id).unwrap(),
        )) >> 57;
        let header_extent = i64::from(
            self.env
                .vmoffsets
                .vm_drc_header_next_over_approximated_stack_root(),
        ) + 4;
    }
}
