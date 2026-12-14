fn read() {
    let ptr = (offset >= 3)
        .then(|| unsafe { at.cast_const().sub(3).cast::<[u8; 3]>().read_at_address() });
}
