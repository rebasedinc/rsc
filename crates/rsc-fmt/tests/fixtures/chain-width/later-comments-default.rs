fn build() {
    if enabled {
        for a in items {
            if valid {
                add((
                    sampler(SamplerBindingType::Filtering),
                    mips_storage, // 1
                    mips_storage, // 2
                    texture_storage_2d(target_format, StorageTextureAccess::ReadWrite), // 3
                    mips_storage, // 4
                ));
                add((
                    mips_storage,                                                       // 1
                    mips_storage,                                                       // 2
                    texture_storage_2d(target_format, StorageTextureAccess::ReadWrite), // 3
                    mips_storage,                                                       // 4
                ));
            }
        }
    }
}
