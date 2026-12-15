fn create() {
    if a {
        if b {
            if c {
                many_boxes
                    .boxes
                    .push(builder.add_labeled_asset_with_new_handle(
                        index.to_string(),
                        SavedAsset::from_asset(one_box),
                    ));
                many_boxes.boxes.push(
                    builder.add_labeled_asset(index.to_string(), SavedAsset::from_asset(one_box)),
                );
                cells
                    .items
                    .push(Builder::new(handle, flag).add_labeled_asset_with_handle(
                        index.to_string(),
                        SavedAsset::from_asset(one_box),
                    ));
            }
        }
    }
}
