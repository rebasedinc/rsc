fn f() {
    if ready {
        if open {
            if loaded {
                if valid {
                    if active {
                        let c = *instance
                            .get_typed_func::<
                                (&str, &str),
                                (wasmtime::component::__internal::String,),
                            >(&mut store, &self.c)?
                            .func();
                    }
                }
            }
        }
    }
}
