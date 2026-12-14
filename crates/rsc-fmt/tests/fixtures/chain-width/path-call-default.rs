fn process() {
    Message::<iggy_binary_protocol::PrepareHeader>::try_from(server_common::iobuf::Owned::<
        { server_common::MESSAGE_ALIGN },
    >::copy_from_slice(
        stored.as_slice()
    ))
    .expect("retains frame");
    let v = server_common::iobuf::Owned::<{ server_common::MESSAGE_ALIGN }>::copy_from_slice(
        stored.as_slice(),
    );
}
fn get() {
    if a {
        if b {
            if c {
                if d {
                    if e {
                        unsafe {
                            wasmtime::component::TypedFunc::<
                                (wasmtime::component::ResourceAny,),
                                (u32,),
                            >::new_unchecked(
                                self.funcs.method_a_method_a
                            )
                        }
                    }
                }
            }
        }
    }
}
