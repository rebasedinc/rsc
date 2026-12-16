fn update() {
    assert_eq!(
        spawner.spawned_dynamic_worlds[&handle.id()].entities_in_world(),
        expected_count
    );
    assert_eq!(
        connection.select_row("SELECT text FROM text;").unwrap()().unwrap(),
        Some(text.to_string())
    );
    assert!(validate_unicode_path_name(b"letters.abc", "İstanbul.abc".as_bytes(), false).is_ok());
    assert!(
        record_table
            .metadata
            .owner_id
            .contains(RegisteredIdentities::MAIN_ACCOUNT),
        "owner missing or absent"
    );
}
