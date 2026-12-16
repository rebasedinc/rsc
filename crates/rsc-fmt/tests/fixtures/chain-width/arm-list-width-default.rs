fn measure() {
    match value {
        (true, true) => [
            null_count + true_count + false_count,
            null_count + true_count,
            null_count,
        ],
        (true, false) => [left, right],
        (false, true) => [
            sized_buffer(data_type.primitive_width().unwrap())?,
            MutableBuffer::default(),
        ],
        (false, false) => [
            sized_buffer(mem::size_of::<i32>())?,
            sized_buffer(mem::size_of::<i32>())?,
        ],
    }
}
