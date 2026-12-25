fn f() {
    do_thing(x, Bar {
        x: value,
        y: value2_with_a_longer_name,
        z: value3_with_a_longer_name,
        w: value4_with_a_longer,
    });
    do_thing(x, &[
        value_with_longer_name,
        value2_with_longer_name,
        value3_with_longer_name,
        value4_with_longer_name,
    ]);
    do_thing(x, vec![
        value_with_longer_name,
        value2_with_longer_name,
        value3_with_longer_name,
        value4_with_longer,
    ]);
    do_thing(x, match y {
        1 => a,
        _ => b,
    });
    rocket::ignite()
        .mount("/", routes![
            http::auth::login,
            http::auth::logout,
            http::cors::options,
            http::action
        ])
        .launch();
    do_thing(
        x,
        (
            value_with_longer_name,
            value2_with_longer_name,
            value3_with_longer_name,
            value4_with_longer_name,
        ),
    );
}
