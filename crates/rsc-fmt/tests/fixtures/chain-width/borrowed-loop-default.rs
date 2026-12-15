fn encode() {
    self.converter
        .write_frame(frame, buf, &mut move |out| loop {
            if send(out) {
                break;
            }
            next(out);
        })?;
}
