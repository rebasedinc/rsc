fn f() {
    foo(abort_on_panic(|| unsafe { ptr::write(guard, self.lock()) }));
    foo(abort_on_panic(|| unsafe {
        ptr::write(guardx, self.lock())
    }));
    foo(abort_on_panic(|| async { ptr::write(guardx, self.lock()) }));
    foo(abort_on_panic(|| unsafe { ptr::write(guard, self.lock()) }))?;
    f(foo(abort_on_panic(|| unsafe {
        ptr::write(gu, self.lock())
    })));
    foo(abort_on_panic(unsafe { ptr::write(guardxxx, self.lock()) }));
    foo(abort_on_panic(|| unsafe { ptr::write(guard, self.lock()) }))
}
