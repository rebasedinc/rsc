fn interpolate() {
    if a {
        if b {
            if c {
                let interpolated =
                    u.iter()
                        .zip(v.iter())
                        .map(move |(x, y)| if s >= 1.0 { y.clone() } else { x.clone() });
            }
        }
    }
}
