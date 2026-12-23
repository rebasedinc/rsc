#[flag(
    first_argument,
    second_argument,
    third_argument,
    fourth_argument,
    fifth_flag
)]
fn attribute() {}

type Tuple = (
    FirstElement,
    SecondElement,
    ThirdElement,
    FourthElement,
    TheFifthMember,
);

struct Tuples(
    FirstElement,
    SecondElement,
    ThirdElement,
    FourthElement,
    TheFifthMember,
);

enum Variants {
    One {
        first_field: u8,
        second_field: u8,
        third_field: u8,
        fourth_field: TheFifthMember,
    },
}

fn statements() {
    call(
        first_argument,
        second_argument,
        third_argument,
        fourth_argument,
        finish,
    );
    input!(
        first_argument,
        second_argument,
        third_argument,
        fourth_argument,
        finish
    );
    let tuple = (
        first_element,
        second_element,
        third_element,
        fourth_element,
        last_value,
    );
    let array = [
        first_element,
        second_element,
        third_element,
        fourth_element,
        last_element,
    ];
    input![
        first_argument,
        second_argument,
        third_argument,
        fourth_argument,
        last_one
    ];
    let [
        first_element,
        second_element,
        third_element,
        fourth_element,
        last_element,
    ] = array;
    let a = S {
        first_field,
        second_field,
        third_field: 3,
        fourth_field: 4,
        last_field_of_five,
    };
    let S {
        first_field,
        second_field,
        third_field: 3,
        fourth_field: 4,
        last_field_of_five,
    } = a;
    let chain = receiver
        .second_method()
        .third_method()
        .fourth_method()
        .last_method_of_the_chain();
    receiver
        .second_method()
        .third_method()
        .fourth_method()
        .method_with_rows(|value| {
            first(value);
            second(value)
        });
    let a = if first_condition && second_condition {
        first_value
    } else {
        second_value_of_both
    };
    let Some(value) = receiver.second_field.third_field.last_field_of_all else {
        return;
    };
}
