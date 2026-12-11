const RESULT_DESCRIPTION_FOR_THE_CALLER: &str =
    "The consumer keeps the original message while the formatter moves this literal.";
fn choose(a: usize, b: usize) -> usize {
    a + b
}
fn main() {
    let values = [2_usize, 3, 5];
    let Some(first_available_value_with_a_long_descriptive_name) = values.iter().copied().next()
    else {
        return;
    };
    let (
        first_value_from_the_source_sequence,
        second_value_from_the_source_sequence,
        third_value_from_the_source_sequence,
    ) = (2, 3, 5);
    let collected_values_with_a_long_descriptive_name: Vec<_> = values.iter().copied().collect();
    let value = choose(
        first_value_from_the_source_sequence,
        match values.first() {
            Some(n) => *n,
            None => 0,
        },
    );
    let total = choose(
        /* first */ value,
        /* second */ second_value_from_the_source_sequence,
    ) + third_value_from_the_source_sequence;
    let mut flags = vec![false];
    flags.insert(
        0,
        first_value_from_the_source_sequence == 2 && second_value_from_the_source_sequence == 3,
    );
    assert!(flags[0]);
    println!(
        "{} {} {} {}",
        RESULT_DESCRIPTION_FOR_THE_CALLER.len(),
        first_available_value_with_a_long_descriptive_name,
        collected_values_with_a_long_descriptive_name.len(),
        total
    );
}
