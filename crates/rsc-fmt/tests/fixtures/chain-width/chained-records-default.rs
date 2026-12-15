fn submit() {
    let current_position = bin_unpacking_buffers
        .bin_unpacking_metadata
        .push(Data { field, item });
    let current_position =
        bin_unpacking_buffers
            .bin_unpacking_metadata
            .push(Data { field, item, idx });
    if build {
        if requested {
            let gpu_bin_unpacking_metadata_index = bin_unpacking_buffers
                .bin_unpacking_metadata
                .push(GpuBinUnpackingMetadata {
                    base_output_work_item_index: metadata.base_output_work_item_index,
                    base_indirect_parameters_index: metadata.base_indirect_parameters_index,
                    binned_mesh_instance_count,
                    pad: [0; _],
                });
        }
    }
}
