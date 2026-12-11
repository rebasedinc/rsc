/*
 * Heading
 *   Keep the hanging indent.
 */
fn samples() {
    /* prose starts here
    second line
        indented text
    */
    let value = 1; /* a trailing comment
                    * continuation
                    */
    use_it(value);
    /* Stacked
     * nested /* block */
     *
     */
    /* preserve blank lines

       item
          subitem
    */
}
fn inactive() {
    /*   let text = String::from(
            "
    hello
    world
    ",
        ); */
    /* disabled raw string
           let expr = r#"first
     second

    third"#;
       other(); */
}
use a::A;
use z::Z; /* short */
use zz::Last; /* a trailing note
              second
                 third
              */
fn after() {}
