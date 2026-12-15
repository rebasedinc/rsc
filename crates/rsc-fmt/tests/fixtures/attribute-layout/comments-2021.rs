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
mod names {
    #[derive(
        /*
            Some names apply only to the public type.
        */
        Debug,
        Clone,
        /* old */ Eq,
        PartialEq,
    )]
    struct Example;
    #[derive(
        Debug, // show the original value
        /* Use the implementation from the library for copies of the public type. */
        library::Clone,
        Eq, /* compare */ /* all fields */
    )]
    struct Public;
    #[derive(
        Debug /* This name supplies a debug view for the developer console here. */, Clone, Eq,
    )]
    struct View;
}
#[doc = "参考"] // one
                // two
fn item() {
    #[allow(unused)] // local
    // note
    let local = 0;
}
