fn check() {
    assert!(
        application
            .get_sorted_records_by_group(group)
            // Check the first group.
            .contains(&expected_record)
    );
    debug_assert!(
        application
            .get_sorted_records_by_group(group)
            .contains(&expected_record)
    );
    assert!(
        application
            .get_sorted_records_by_group(group)
            .contains(&expected_record),
        "record not found"
    );
    assert!(
        application
            .get_sorted_records_by_group(group)
            .first_record_is_current
    );
    assert!(
        application_configuration_for_the_current_deployment_identity
            .get_sorted_records_by_group(group)
            .contains(&expected_record)
    );
}
