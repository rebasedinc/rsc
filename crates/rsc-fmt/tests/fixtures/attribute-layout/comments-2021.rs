#[derive(/*Debug, */ Clone, /* Old, */ PartialEq, Eq /*, Hash*/)]
#[custom(/*foo,*/Bar)]
struct X;
fn check() {
    test(); // first
            // second
    run();
    let x = value; // trailing
                   // more
}
