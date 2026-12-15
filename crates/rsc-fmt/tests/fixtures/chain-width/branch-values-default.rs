fn next() {
    loop {
        index = if should_stop { break } else { index + 1 };
    }
    loop {
        index = if should_retry { continue } else { index + 1 };
    }
}
