fn choose(value: u8, ready: bool) -> u8 {
    match value {
        0 =>
        // default
        {
            match ready {
                true => 1,
                false => 2,
            }
        }
        1 =>
        /* check */ /* flag */
        {
            if ready {
                3
            } else {
                4
            }
        }
        2 =>
        /* unchanged */
        {
            value
        }
        3 =>
        // use value
        // in this arm
        {
            value.wrapping_add(1)
        }
        _ => 5,
    }
}
