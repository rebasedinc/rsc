fn f() {
    let vertex_layout = layout.0.get_layout(&[
        Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
        ATTRIBUTE_BLEND_COLOR.at_shader_location(1),
    ])?;
    self.block_index.push([
        U32::new(LittleEndian, first_offset),
        U32::new(LittleEndian, block_pos),
    ]);
}
