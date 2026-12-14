fn check() {
    if a {
        if b {
            if c {
                let foreign_keys_enabled: bool =
                    connection.select_row::<i32>("PRAGMA foreign_keys")?()
                        .unwrap_or(None)
                        .map(|enabled| enabled != 0);
                let item = service.open("first")?(other).map(convert);
            }
        }
    }
}
