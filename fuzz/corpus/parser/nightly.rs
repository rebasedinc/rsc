pub macro tokens($($t:tt)*) { ($($t)*) }
trait Draw { fn draw(&self); }
struct View;
impl Draw for View { reuse Draw::draw; }
fn value(input: i32) -> i32 { move(input) }
