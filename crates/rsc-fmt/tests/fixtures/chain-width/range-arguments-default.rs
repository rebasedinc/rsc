fn select() {
    handler.set_selected_text_range(
        alignment + element_start as usize..alignment + element_end as usize,
    );
    handler.set_selected_text_range(
        first_visible_character_in_paragraph..=last_character_in_paragraph,
    )?;
    f(first_visible_character_in_the_current_paragraph
        ..last_visible_character_in_the_current_paragraph);
    let boundary = buffer.clip_offset(
        rng.random_range(MultiBufferOffset(0)..=buffer.maximum_offset()),
        Right,
    );
}
