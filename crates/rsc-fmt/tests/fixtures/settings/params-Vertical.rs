fn one(a: u8) {}
fn two(
    a: u8,
    b: u8,
) -> u8 {
}
fn long(
    first_argument: FirstArgument,
    second_argument: SecondArgument,
    third_argument: Third,
) {
}
trait T {
    fn f(
        &self, // first
        a: u8,
    );
    fn g(
        self,
        #[a] b: u8,
        ...
    );
}
fn many(
    first_argument: FirstArgument,
    second_argument: SecondArgument,
    third: Third,
    fourth: Fourth,
    fifth: Fifth,
) {
}
