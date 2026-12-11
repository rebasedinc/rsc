fn scan() {
    if manifest.snippets.is_none()
        && let snippets_json_path = extension_path.join("snippets.json")
        && fs.is_file(&snippets_json_path).await
    {
        save();
    }
    if ready && let Some(item) = get() {
        take(item);
    }
    if let Some(item) = get()
        && ready
    {
        take(item);
    }
    if ready
        && let Some(item) = get()
        && item.is_new()
    {
        take(item);
    }
    if ready
        && let Some(item) = a_very_long_function_call_that_returns_an_optional_item(input, option)
    {
        take(item);
    }
}
mod editor {
    impl Model {
        fn select() {
            if mode {
                let original_display_range = original_range.start.to_display_point(&display_map)
                    ..original_range.end.to_display_point(&display_map);
                let original_buffer_range = original_display_range.start.to_point(&display_map)
                    ..=original_display_range.end.to_point(&display_map);
                let edges = (..end, start..);
            }
        }
    }
}
fn update() {
    map.entry(key).and_modify(|value| *value += 1).or_insert(1);
}
