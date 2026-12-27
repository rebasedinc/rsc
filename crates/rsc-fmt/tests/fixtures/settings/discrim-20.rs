enum A {
    B                = 1,
    LongName         = 2,
    C,
    #[a]
    D                = 3,
    /// A text
    AnEvenLongerName = 4,
    ANameWithMoreThanTwentyLetters = 5,
    E(u8)            = 6,
    F {
        a: u8,
    } = 7,
}
enum G {
    H,
    I,
}
