fn lookup() {
    let entry = Store::lookup(Entry {
        name: configuration.package.metadata.name.clone(),
        key: previous,
    })
    .unwrap();
    let entry = Store::lookup(Entry { name, key }).unwrap();
}
fn build() {
    let data = topic_header(&topic_with(
        default_topic_configuration_name,
        IggyExpiry::ServerDefault,
    ))
    .expect("topic header builds");
}
fn label() {
    let output = Label::new(format!(
        "{}/{}",
        self.current_signature_position,
        self.signatures.len()
    ))
    .size(LabelSize::Small);
}
