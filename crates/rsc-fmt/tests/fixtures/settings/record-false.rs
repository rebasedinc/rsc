fn f() {
    let a = A {
        a: 1,
        b: 2,
    };
    let a = A {
        a,
    };
    let a = A {};
    let a = A {
        ..b
    };
    let A {
        a,
        b,
    } = c;
    let A {
        a, ..
    } = c;
    d(
        A {
            a: 1,
        },
        e,
    );
    match g {
        A {
            a,
            b,
        } => A {
            a,
            b,
        },
        _ => h,
    }
}
