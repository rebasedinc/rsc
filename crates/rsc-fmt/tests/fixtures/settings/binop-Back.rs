fn f() {
    if first_condition_with_a_long_name(argument) && second_condition_with_a_long_name ||
        third_condition_with_a_name
    {}
    let a = first_operand_with_a_long_name +
        second_operand_with_a_long_name * third_operand_with_a_long_name -
        fourth;
    let b = first_bound_of_the_range_with_a_very_long_name_for_it..=
        second_bound_of_the_range_with_a_very_long_name;
    match a {
        First::LongNameOfAPattern(b) |
        Second::LongNameOfAPattern(b) |
        Third::LongNameOfAPattern(b, c, d) => {}
    }
}
