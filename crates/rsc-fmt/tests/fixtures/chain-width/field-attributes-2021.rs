enum Error {
    #[error(
        "shard count does not fit in this protocol and the client cannot read the given value"
    )]
    TooMany,
    #[error(
        "shard count {count} does not fit in u16; inter-shard frame addressing is u16-indexed"
    )]
    Overflow,
    Other,
}
struct Event {
    #[doc(
        "shard count {count} does not fit in u16; inter-shard frame addressing is u16-indexed!!"
    )]
    count: usize,
}
