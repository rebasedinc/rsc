fn a() {
    if b
    {
        c();
    }
    if b
    {
        c();
    }
    else
    {
        d();
    }
    if b
    {
        c();
    }
    else if e
    {
        d();
    }
    else
    {
        f();
    }
    let g = if b { c } else { d };
    while b
    {
        c();
    }
    'h: loop
    {
        c();
    }
    for i in j
    {
        c();
    }
    match k
    {
        1 =>
        {
            c();
        }
        2 => d,
        _ =>
        {
            let l = 1;
            l
        }
    }
    let Some(m) = n
    else
    {
        return;
    };
    let Some(m) = n
    else
    {
        c();
        return;
    };
    unsafe {
        c();
    }
    {
        c();
    }
    o(|p| {
        c();
        d();
    });
    if b
    {
        c();
    }
    // A comment
    else
    {
        d();
    }
    match q
    {
        r if s =>
        {
            if t
            {
                c();
            }
        }
        _ => a_function_with_a_long_name(an_argument, another_argument, a_third_argument),
    }
}
