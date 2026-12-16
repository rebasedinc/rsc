fn install() {
    *target = Some(
        write_compressed_buffer
            as unsafe fn(*mut libc::c_void, *mut libc::c_uchar, size_t, *mut size_t) -> libc::c_int,
    );
}
