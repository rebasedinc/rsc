fn register() {
    registrator.components.register_non_send_unchecked(
        descriptor.type_id().unwrap(),
        id,
        descriptor,
    );
    self.write_infos().create_loading_handle_untyped(
        loaded_asset.asset_type_id(),
        loaded_asset.asset_type_name(),
    );
    world
        .storages
        .tables
        .move_row::<true>(old_table_id, new_table_id, location.table_row);
}
