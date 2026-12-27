fn f() {
    a_call(
        if b {
            c();
            d()
        } else {
            e()
        },
    );
    a_call(match b {
        1 => c,
        _ => {
            d();
            e()
        }
    });
    a_call(
        loop {
            c();
            d();
        },
    );
    a_call(
        for b in c {
            d();
        },
    );
    a_call(
        while b {
            d();
        },
    );
    a_call(|b| {
        c();
        d()
    });
    a_call(if b { c } else { d });
    a_call(
        &if b {
            c();
            d()
        } else {
            e()
        },
    );
    a_call({
        c();
        d()
    });
}
