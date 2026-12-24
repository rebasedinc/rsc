extern fn a() {}
extern fn b() {}
extern {
    fn c();
}
extern {
    fn d();
}
type E = unsafe extern fn(u8);
type F = extern fn(u8);
extern "system" fn g() {}
