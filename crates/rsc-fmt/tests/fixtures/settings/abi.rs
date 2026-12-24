extern "C" fn a() {}
extern fn b() {}
extern "C" { fn c(); }
extern { fn d(); }
type E = unsafe extern "C" fn(u8);
type F = extern fn(u8);
extern "system" fn g() {}
