fn status() {
    match request {
        name if name.enabled() /* still eligible */ => {
            queue(name);
        }
        _ => {}
    }
}
