fn choose(x: u8) -> u8 {
    for _ in 0..1 {
        match x {
            0 => return 0,
            1 =>
            // one
            {
                return 1;
            }
            2 =>
            /* next */
            {
                continue;
            }
            3 =>
            // exit
            {
                break;
            }
            4 => {
                break;
            }
            5 => {
                let _ = x;
                return 5;
            }
            6 =>
                // empty
            // still empty
                {}
            7 => { /* nothing */ }
            8 => { // reason
                /* detail */
            }
            9 => {
                /*
                assert_eq!(
                    x,
                    9,
                );
                */
            }
            _ => break,
        }
    }
    9
}
