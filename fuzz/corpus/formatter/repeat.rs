fn make() {
    consume(Packet { client: 1, request: 3, acknowledgement: 5, retry: 1, missing: false, buffer: Box::new([0; BUFFER_LENGTH]), offset: 0 });
}
