fn check() {
    if let ..=9 = n {
        next();
    }
    let range = |x| x..=end;
    apply(|v| ..v);
    let list = items.iter().map(|x| x + 1).collect();
    let units = items.iter().map(|x| {}).collect();
    apply(|x| {
        {
            /* keep */
            x..end
        }
    });
    apply(|v| if v { left() } else { right() });
    apply(|v| {
        if v {
            left();
        } else {
            right();
        }
    });
    let test =
        |v| v == expected_identifier_for_the_entry_in_the_currently_selected_configuration_group;
    let check = |v| {
        v == required_identifier_for_the_active_entry_in_the_currently_selected_configuration_group
    };
    let typed = |v| -> usize { v + 1 };
    let result = consume(|(k, deps)| {
        (
            k.clone(),
            deps.iter()
                .cloned()
                .filter(|d| dirties.contains(&d))
                .collect(),
        )
    });
}
