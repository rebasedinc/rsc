fn render() {
    let parts = transport::request::Payload::from_parts(
        &runtime::buffers::ByteBuffer::new_from_slice(image_buffer.into_inner().as_bytes()).into(),
    );
}
