fn f() {
    let the_first_name_of_a_long_row_that_ends_near_the_limit_and_leaves_noe =
        Name { a: "éé", b };
    let the_first_name_of_a_long_row_that_ends_near_the_limit_and =
        if a { "éééé" } else { "b" };
    let the_first_name_of_a_long_row_that_ends_near_the_limit_and_leavese =
        unsafe { a("éééé") };
    let the_first_name_of_a_long_row_that_ends_near_the_limit_and_leaves_n =
        vec!["éééé"; count];
    let the_first_name_of_a_long_row_that_ends_near_the_limit_and_leaves(Name {
        a: "éé", ..
    }) = value;
    let the_first_name_of_a_long_row_that_ends_near_the_limit_a =
        value.first(Name { a: "éé" })?;
    let the_first_name_of_a_long_row_that_ends_near_the_limi =
        value.first(|| Name { a: "éé" })?;
    the_first_name_of_a_long_row_that_ends_near_the_limit_and_leaves_no_fre("ééééé", |x| {
        x + 1
    });
}
