fn decode() {
    if failed {
        if active {
            if required {
                return Err(
                    e.context("The decoder returned an error before reading the file header.")
                );
            }
            return Err(e.context(
                "The operation could not finish before the configured timeout had expired.",
            ));
        }
    }
}
