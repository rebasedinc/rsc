macro_rules! m {
    ($token:tt #) => { () };
}
const _: () = m!('🐛#);
