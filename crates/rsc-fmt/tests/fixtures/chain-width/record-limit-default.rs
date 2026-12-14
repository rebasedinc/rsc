fn bind() {
    if ready {
        let visibility_buffer_software_raster_indirect_args = render_device
            .create_buffer_with_data(&BufferInitDescriptor {
                label: Some("meshlet_visibility_buffer_software_raster_indirect_args"),
                contents: bytes,
                usage: mode,
            });
        let short = render_device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("meshlet_visibility_buffer_software_raster_indirect_args"),
            contents: bytes,
            usage: mode,
        });
        let visibility_buffer_software_raster_indirect_args =
            render_device.create_buffer_with_data(&BufferInitDescriptor { id });
    }
}
