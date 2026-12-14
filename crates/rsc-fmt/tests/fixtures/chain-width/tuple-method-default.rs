fn report() {
    if active {
        if ready {
            if cold {
                return errors
                    .fatal((entry_block, format!("entry block cannot be marked as cold")));
            }
        }
    }
}
