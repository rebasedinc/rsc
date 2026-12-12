enum Event {
    Value { n: u8 /* units */ },
}
enum Pair {
    V {
        a: u8,
        /* second field */ b: u8,
    },
}
enum Flag {
    V { enabled: bool /* a */ /* b */ },
}
struct Paths {
    items: Vec<(String, PathBuf, /* trailing separator */ bool)>,
}
