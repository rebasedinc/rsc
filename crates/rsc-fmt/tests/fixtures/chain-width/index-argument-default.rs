fn position() {
    if enabled {
        *bytemuck::from_bytes::<Vec3>(
            &vertices.reader.get_ref()
                [vertices.position_offset + v as usize * vertices.vertex_stride..][..12],
        );
        *bytemuck::from_bytes::<Vec3>(&vertices.reader.get_ref()[v..][..12]);
    }
}
