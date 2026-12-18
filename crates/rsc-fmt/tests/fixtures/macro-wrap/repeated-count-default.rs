fn read() {
    let mut buffer = vec![
        0;
        len.try_into()
            .unwrap_or(usize::MAX)
            .min(crate::MAX_READ_SIZE_ALLOC)
    ];
    let array = [0; len
        .try_into()
        .unwrap_or(usize::MAX)
        .min(crate::MAX_READ_SIZE_ALLOC)];
    let values = [#[cfg(unix)]
    2; 32];
    let values = vec![
        #[cfg(unix)]
        2;
        32
    ];
    let short = vec![0; len.min(limit)];
    let other = custom![0; len.try_into().unwrap_or(usize::MAX).min(crate::MAX_READ_SIZE_ALLOC)];
}
