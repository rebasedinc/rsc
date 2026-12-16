fn test() {
    let x = NumberFormat::<{ FORMAT }> {};
    let y = Config {
        value: {
            setup();
            read()
        },
    };
}
