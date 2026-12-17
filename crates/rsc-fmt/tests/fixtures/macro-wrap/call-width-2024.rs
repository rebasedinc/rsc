fn f() {
    assert!(matches!(
        sock.remote_address(),
        Err(ErrorCode::InvalidState)
    ));
    assert!(lookup(
        sock.remote_address(),
        Err(ErrorCode::InvalidState),
        other
    ));
    {
        assert!(
            super::can_index_slice(&v, &dim, &strides, CanIndexCheckMode::OwnedMutable).is_ok()
        );
    }
    defer!(abort_on_panic(|| unsafe { ptr::write(guard, self.lock()) }));
    assert!(
        (act.eq_vec(&[
            true, true, true, true, true, false, false, false, false, false
        ]))
    );
    assert_x(
        (act.eq_vec(
            first_value_with_a_long_name,
            second_value_with_a_long_name_too,
        )),
    );
}
