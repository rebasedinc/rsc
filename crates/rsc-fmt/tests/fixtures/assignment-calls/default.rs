use std::borrow::Borrow;
use std::cmp::max as largest_component_count_in_entry;
const RESULT_DESCRIPTION_FOR_THE_CALLER: &str =
    "The consumer keeps the original message while the formatter moves this literal.";
fn choose(a: usize, b: usize) -> usize {
    a + b
}
fn add_count(base: usize, value: impl Borrow<usize>) -> usize {
    base + *value.borrow()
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
    let pixels_per_component = 7_u8;
    let sample_count_for_frame = 2_usize;
    let owned = add_count(
        RESULT_DESCRIPTION_FOR_THE_CALLER.len(),
        largest_component_count_in_entry(sample_count_for_frame, usize::from(pixels_per_component)),
    );
    let borrowed = add_count(
        RESULT_DESCRIPTION_FOR_THE_CALLER.len(),
        &largest_component_count_in_entry(
            sample_count_for_frame,
            usize::from(pixels_per_component),
        ),
    );
    assert_eq!(owned, 86);
    assert_eq!(borrowed, owned);
    let mut total_component_count_for_the_frame = 0;
    total_component_count_for_the_frame += first_value_from_the_source_sequence
        + second_value_from_the_source_sequence
        + third_value_from_the_source_sequence;
    assert_eq!(total_component_count_for_the_frame, 10);
    std::hint::black_box(
        first_value_from_the_source_sequence == 2 && second_value_from_the_source_sequence == 3,
    );
    let mut collected_pairs_for_this_frame = [(2_u8, 3_u8)];
    for (first_component_from_the_frame_collection, second_component_from_the_frame_collection) in
        &mut collected_pairs_for_this_frame
    {
        *first_component_from_the_frame_collection += *second_component_from_the_frame_collection;
    }
    assert_eq!(collected_pairs_for_this_frame, [(5, 3)]);
    let mask = first_value_from_the_source_sequence
        | second_value_from_the_source_sequence
        | third_value_from_the_source_sequence;
    assert_eq!(mask, 7);
    println!(
        "{} {} {} {}",
        RESULT_DESCRIPTION_FOR_THE_CALLER.len(),
        first_available_value_with_a_long_descriptive_name,
        collected_values_with_a_long_descriptive_name.len(),
        total
    );
}
