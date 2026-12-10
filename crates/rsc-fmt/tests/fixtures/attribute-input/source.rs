#[observe::spacing(joint)]
fn joint(a:i32,b:i32)->i32{a+-b}
#[cfg_attr(all(), observe::spacing(alone))]
fn alone(a:i32,b:i32)->i32{a + -b}
#[derive(observe::Observe)]
struct Count([u8; (4i32+-2) as usize]);
#[cfg_attr(all(), observe::spacing(joint))]
mod nested {
    pub fn sum(a:i32,b:i32)->i32{a+-b}
}
