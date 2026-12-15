fn rewrite() {
    if enabled {
        for i in targets {
            dfg.insts[inst]
                .branch_destination_mut(&mut dfg.jump_tables, &mut dfg.exception_tables)[i] =
                new_block_call;
            dfg.insts[inst].destination_mut(&mut dfg.jump_tables, &mut dfg.exception_tables)[i] =
                new_block_call;
        }
    }
}
