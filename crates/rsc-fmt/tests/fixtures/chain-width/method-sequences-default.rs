fn update() {
    resources.personal_access_token_expiry_index.insert((
        expiry_at.as_micros(),
        user_id,
        Arc::clone(&name),
    ));
    resources
        .personal_access_token_expiry_index
        .insert((time, id, name));
    render_cache.pending_vertex_buffer_upload.insert(&[
        top_left.position,
        top_right.position,
        bottom_right.position,
    ]);
}
