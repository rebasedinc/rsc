fn f() {
    wasmtime::component::TypedFunc::<(XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX,), (u32,)>::new_unchecked(
        self.x,
    );
    wasmtime::component::TypedFunc::<
        (XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX,),
        (u32,),
    >::new_unchecked(self.x);
    wasmtime::component::TypedFunc::<(XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX,), (u32,)>(
        self.x,
    );
    fn end() {}
}
