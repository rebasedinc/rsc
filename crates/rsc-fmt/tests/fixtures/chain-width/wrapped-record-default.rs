fn f() {
    let n = wasip1::fd_read(
        file_fd,
        &[wasip1::Iovec {
            buf: buffer.as_mut_ptr(),
            buf_len: buffer.len(),
        }],
    )
    .expect("reading file content");
    blocking_mode
        .write(
            file_fd,
            &[wasip1::Ciovec {
                buf: content.as_ptr() as *const _,
                buf_len: content.len(),
            }],
        )
        .expect("writing file content");
}
