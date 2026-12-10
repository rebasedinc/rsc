macro_rules! three {
    ($a:tt $b:tt $c:tt) => { () };
}
const _: () = three!(###);
