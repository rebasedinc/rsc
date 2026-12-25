macro_rules! m { ($a:ident) => { use$a::b; use c::{d, e}; use c::f; }; }
fn f() { let$a = 1; }
