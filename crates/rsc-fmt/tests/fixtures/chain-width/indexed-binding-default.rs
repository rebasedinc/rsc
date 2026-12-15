fn read() {
    if ready {
        let value_bytes =
            &cx.memory()[entry_base + usize::try_from(map.value_offset32)?..][..V::SIZE32];
        let bytes = &cx.memory()[entry_base + usize::try_from(map.value_offset32)?..][..V::SIZE32];
    }
}
