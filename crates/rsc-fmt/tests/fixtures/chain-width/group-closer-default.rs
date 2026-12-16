fn example() {
    if ready {
        if ready {
            return Some((
                (store_code.text_range().start
                    + usize::try_from(handler.handler_offset)
                        .expect("module offset exceeds bounds"))
                .raw(),
                frame.fp().wrapping_add_signed(fp_to_sp),
            ));
        }
    }
}
