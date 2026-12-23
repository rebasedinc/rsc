trait SomeRatherLongTraitName<FirstTypeParameter, SecondTypeParameter> where FirstTypeParameter: Clone {}

macro_rules! rows {
    ($value:expr) => {
        let value = $value;
            call(value)
    };
}

macro_rules! kept {
    ($value:expr) => {
          let value = $value ;
          "a text that is so long that the row needs more than the limit of the columns, also in this place"
    };
}

fn comments(values: &[u8]) -> Option<u8> { // The first comment
    call(); /* one
          two */
    another_fn(); // one
          // two
    let list = [
        first_element, // one
        second, /* two
          rows */
        // three

        // four
        // five
        Record { first_field: first_value_with_a_long_name, second_field: second_value_with_a_long_name, third }, /* six
          seven */
        fourth,
        fifth, // A comment with room behind its element, but not behind the longest
        some_longer_element, // six
    ];
    if values.is_empty() {
        one();
	  // Behind the last statement
    } else if values.len() == 1 {
        two();
	// In front of the brace
    } else if values.len() == 2 {
        three();
    // In front of a brace behind a tab
	} else {
        four();
    }
    { one(); /* two
          three */ }
    let total = values
        // Each value.
        .iter().map(|value: &u8| -> u8 { *value }).sum();
    if values.len() > 1 && some_rather_long_condition_name(values) && another_rather_long_condition(values) { one() } // two
    else { two() }
    /* A block
       comment. */
    None
}

fn empty_statements() {
    one();
    // An empty statement
    ;
}

fn item_and_empty_statement() {
    struct Inner; // An empty statement
    ;
}

fn statements(values: &[u8]) -> Option<u8> {
    #[cfg(test)]
    let first = 1;
    #[allow(unused)]
    let second = some_module::another_module::some_function_name(first_argument, second_argument, 1);
    let Some(third) = values.iter().map(|value| some_rather_long_function_name(value)).filter(|value| *value > 1).next() else { return None };
    let Some(fourth) = call(|value| { first(value); second(value) }) else { return None };
    match second {
        #[cfg(test)]
        #[allow(unused)]
        1 => one(), // The first arm
        SomeEnum::FirstVariantWithALongName { first_field: Some(_), .. } | SomeEnum::Second { other: Some(_), .. } => two(),
        _ => if values.is_empty() { three() } else { four(); five() }
    }
    let found = |first_parameter_with_a_long_name: &SomeTypeName, second_parameter_with_a_long_name: usize| 1;
    items! {
        first   {
              second,
	third,
        }
    }
      let kept = rows!(first => second,
                       third => fourth);
	let kept = rows!(first => second,
	                 third => fourth);
    unsafe {
        run(|| { let z = 1; "a text that is so long that the row needs more than the limit of the columns of the row" });
    }
}

mod nested {
    extern "C" { fn foreign(first: usize); static VALUE: usize; }
}
