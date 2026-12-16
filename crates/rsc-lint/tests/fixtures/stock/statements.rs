#![allow(unused)]
#[must_use = "value"]
fn get()->u32{ 1 }
fn unit() {}
fn take(_:()) {}
fn side()->bool{ true }
fn data(mut a:u32,flag:bool) {
    let delayed;
    if flag { delayed=1; } else { delayed=2; }
    let a = a;
    let a = a + 1;
    let a = 8;
    let _used = a;
    let b = _used + 1;
    let _ = get();
    let _: u32 = 0;
    a;
    let _idle = 4;
    3 + get();
    let nothing = unit();
    unit();
    take(unit());
    take(());
    let _ = unit() == unit();
    flag && side();
    if flag { side(); }
    fn late() {}
    late();
}
fn ret(a:u32)->u32 { return a + 1; }
fn tail(a:u32)->u32 { a + 1 }
fn binding(a:u32)->u32 {
    let value = a + 2;
    value
}
fn same(x:u32) { let x=x; 0; }
