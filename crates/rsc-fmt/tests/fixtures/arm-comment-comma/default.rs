fn select(key: u8, x: u8) -> u8 {
    match key {
        0 => x /* default */,
        1 => x
        /* default */
        ,
        2 => x /* default */ /* optional */,
        3 => x
        // default
        ,
        4 => x
        /* default */
        ,
        _ => x, // default
    }
}
